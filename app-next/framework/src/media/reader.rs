//! AImageReader is a MediaCodec output target. The GPU owns the acquired image
//! until its submission fence signals, so the decoder cannot recycle it early.
use ndk_sys::*;
use std::{
    ffi::c_void,
    os::fd::{FromRawFd, OwnedFd},
    ptr,
    sync::{Arc, OnceLock},
};

struct Api {
    new: unsafe extern "C" fn(i32, i32, i32, u64, i32, *mut *mut AImageReader) -> media_status_t,
    acquire: unsafe extern "C" fn(*mut AImageReader, *mut *mut AImage, *mut i32) -> media_status_t,
    buffer: unsafe extern "C" fn(*const AImage, *mut *mut AHardwareBuffer) -> media_status_t,
    describe: unsafe extern "C" fn(*const AHardwareBuffer, *mut AHardwareBuffer_Desc),
}
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        // Keep the libraries loaded for the lifetime of these function pointers.
        // No API 26 symbol is resolved by the OS loader on a Nougat device.
        let media = libc::dlopen(c"libmediandk.so".as_ptr(), libc::RTLD_NOW);
        let android = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
        if media.is_null() || android.is_null() {
            return None;
        }
        macro_rules! sym {
            ($lib:ident,$name:literal) => {{
                let p = libc::dlsym($lib, $name.as_ptr());
                if p.is_null() {
                    return None;
                }
                #[allow(clippy::missing_transmute_annotations)]
                std::mem::transmute(p)
            }};
        }
        Some(Api {
            new: sym!(media, c"AImageReader_newWithUsage"),
            acquire: sym!(media, c"AImageReader_acquireLatestImageAsync"),
            buffer: sym!(media, c"AImage_getHardwareBuffer"),
            describe: sym!(android, c"AHardwareBuffer_describe"),
        })
    })
    .as_ref()
}
pub fn available() -> bool {
    api().is_some()
}

pub struct Reader {
    raw: *mut AImageReader,
    rotation: i32,
}
// AImageReader permits cross-thread acquisition. The worker creates the reader,
// only the graphics thread acquires, and the last owner performs deletion.
unsafe impl Send for Reader {}
unsafe impl Sync for Reader {}
unsafe extern "C" fn signal(context: *mut c_void, _: *mut AImageReader) {
    super::notify(context as usize as i64);
}
impl Reader {
    pub unsafe fn create(
        w: i32,
        h: i32,
        rotation: i32,
        token: i64,
    ) -> Option<(Arc<Self>, *mut ANativeWindow)> {
        let mut raw = ptr::null_mut();
        // AIMAGE_FORMAT_PRIVATE, AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE
        if (api()?.new)(w, h, 0x22, 256, 5, &mut raw).0 != 0 {
            return None;
        }
        let reader = Arc::new(Self { raw, rotation });
        let mut win = ptr::null_mut();
        let mut listener = AImageReader_ImageListener {
            context: token as usize as _,
            onImageAvailable: Some(signal),
        };
        if AImageReader_getWindow(raw, &mut win).0 != 0
            || win.is_null()
            || AImageReader_setImageListener(raw, &mut listener).0 != 0
        {
            return None;
        }
        ANativeWindow_acquire(win);
        Some((reader, win))
    }
    pub fn latest(self: &Arc<Self>) -> Result<Option<Image>, ()> {
        unsafe {
            let api = api().ok_or(())?;
            let mut image = ptr::null_mut();
            let mut fd = -1;
            let result = (api.acquire)(self.raw, &mut image, &mut fd).0;
            if result == media_status_t::AMEDIA_IMGREADER_NO_BUFFER_AVAILABLE.0 {
                return Ok(None);
            }
            if result != 0 || image.is_null() {
                return Err(());
            }
            let mut frame = Image {
                raw: image,
                _reader: self.clone(),
                buffer: ptr::null_mut(),
                desc: std::mem::zeroed(),
                crop: std::mem::zeroed(),
                rotation: self.rotation,
                fd: (fd >= 0).then(|| OwnedFd::from_raw_fd(fd)),
            };
            if (api.buffer)(image, &mut frame.buffer).0 != 0
                || frame.buffer.is_null()
                || AImage_getCropRect(image, &mut frame.crop).0 != 0
            {
                return Err(());
            }
            (api.describe)(frame.buffer, &mut frame.desc);
            Ok(Some(frame))
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { AImageReader_delete(self.raw) }
    }
}
pub struct Image {
    raw: *mut AImage,
    _reader: Arc<Reader>,
    pub buffer: *mut AHardwareBuffer,
    pub desc: AHardwareBuffer_Desc,
    pub crop: AImageCropRect,
    pub rotation: i32,
    pub fd: Option<OwnedFd>,
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { AImage_delete(self.raw) }
    }
}
