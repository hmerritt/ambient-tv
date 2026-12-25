//! Draw in physical pixels. Each Canvas and all of its GPU resources belong to one window.
mod gl;
use crate::{android::Context, crop, Rect};
#[cfg(feature = "vulkan")]
mod vk;
enum Texture {
    Gl(gl::Texture),
    #[cfg(feature = "vulkan")]
    Vulkan(std::rc::Rc<vk::Texture>),
}
impl Texture {
    fn size(&self) -> [f32; 2] {
        match self {
            Self::Gl(t) => [t.w, t.h],
            #[cfg(feature = "vulkan")]
            Self::Vulkan(t) => t.extent,
        }
    }
}
enum Device {
    Gl(gl::Device),
    #[cfg(feature = "vulkan")]
    Vulkan(Box<vk::Device>),
}
impl Device {
    unsafe fn new(window: *mut ANativeWindow, _ctx: &Context) -> Option<Self> {
        #[cfg(feature = "vulkan")]
        if _ctx.string("renderer") == "vulkan" {
            match vk::Device::new(window) {
                Ok(d) => {
                    crate::android::log("Renderer=vulkan");
                    return Some(Self::Vulkan(Box::new(d)));
                }
                Err(err) => crate::android::log(&format!("Vulkan unavailable ({})", err.as_raw())),
            }
        }
        let d = gl::Device::new(window.cast())?;
        crate::android::log("Renderer=gles");
        Some(Self::Gl(d))
    }
    unsafe fn pixels(&self, w: i32, h: i32, p: *const std::ffi::c_void) -> Option<Texture> {
        match self {
            Self::Gl(_) => gl::Texture::pixels(w, h, p).map(Texture::Gl),
            #[cfg(feature = "vulkan")]
            Self::Vulkan(d) => d.pixels(w, h, p).ok().map(Texture::Vulkan),
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn quad(
        &self,
        t: &Texture,
        r: Rect,
        uv: Rect,
        rgb: u32,
        top: f32,
        bottom: f32,
        screen: [f32; 2],
    ) {
        match (self, t) {
            (Self::Gl(d), Texture::Gl(t)) => d.quad(t, r, uv, rgb, top, bottom, screen),
            #[cfg(feature = "vulkan")]
            (Self::Vulkan(d), Texture::Vulkan(t)) => d.quad(t, r, uv, rgb, top, bottom, screen),
            #[cfg(feature = "vulkan")]
            _ => unreachable!("texture belongs to another canvas"),
        }
    }
}
use jni::objects::{GlobalRef, JObject};
use ndk_sys::*;
use std::{collections::HashMap, ptr};
const ALL: Rect = Rect(0., 0., 1., 1.);
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    pub density: f32,
    pub text_scale: f32,
    ctx: Context,
    white: Texture,
    labels: HashMap<(String, i32, i32), (Texture, u64)>,
    images: HashMap<u64, Texture>,
    #[cfg(feature = "media-codec")]
    videos: HashMap<u64, crate::media::Player>,
    frame: u64,
    // Drop the device last, after textures are released.
    device: Device,
}
fn upload(device: &Device, env: &mut jni::JNIEnv, bmp: &JObject) -> Option<Texture> {
    if bmp.is_null() {
        return None;
    }
    unsafe {
        let mut info = std::mem::zeroed::<AndroidBitmapInfo>();
        if AndroidBitmap_getInfo(env.get_raw(), bmp.as_raw(), &mut info) != 0
            || info.format != 1
            || info.stride != info.width * 4
        {
            return None;
        }
        let mut pixels = ptr::null_mut();
        if AndroidBitmap_lockPixels(env.get_raw(), bmp.as_raw(), &mut pixels) != 0 {
            return None;
        }
        let texture = device.pixels(info.width as i32, info.height as i32, pixels);
        AndroidBitmap_unlockPixels(env.get_raw(), bmp.as_raw());
        let _ = env.call_method(bmp, "recycle", "()V", &[]);
        texture
    }
}
impl Canvas {
    pub(crate) unsafe fn new(window: *mut ANativeWindow, ctx: Context) -> Option<Self> {
        let device = Device::new(window, &ctx)?;
        let mut c = Self {
            width: 0.,
            height: 0.,
            density: ctx.float("density"),
            text_scale: ctx.float("textScale"),
            ctx,
            white: device.pixels(1, 1, [255u8; 4].as_ptr().cast())?,
            labels: HashMap::new(),
            images: HashMap::new(),
            #[cfg(feature = "media-codec")]
            videos: HashMap::new(),
            frame: 0,
            device,
        };
        c.resize(window);
        Some(c)
    }
    pub(crate) unsafe fn resize(&mut self, window: *mut ANativeWindow) -> bool {
        let (w, h) = (
            ANativeWindow_getWidth(window),
            ANativeWindow_getHeight(window),
        );
        if w <= 0 || h <= 0 || (w as f32 == self.width && h as f32 == self.height) {
            return false;
        }
        self.width = w as f32;
        self.height = h as f32;
        match &mut self.device {
            Device::Gl(_) => gl::glViewport(0, 0, w, h),
            #[cfg(feature = "vulkan")]
            Device::Vulkan(d) => d.resize(w, h),
        }
        true
    }
    pub(crate) fn reset(&mut self) {
        #[cfg(feature = "media-codec")]
        self.videos.clear();
        #[cfg(feature = "vulkan")]
        if let Device::Vulkan(d) = &mut self.device {
            d.reset()
        }
        self.images.clear();
        self.labels.clear();
    }
    pub(crate) fn present(&mut self) -> bool {
        self.frame += 1;
        if self.labels.len() > 32 {
            self.labels.retain(|_, (_, age)| self.frame - *age < 3);
        }
        match &mut self.device {
            Device::Gl(d) => d.present(),
            #[cfg(feature = "vulkan")]
            Device::Vulkan(d) => unsafe {
                match d.present() {
                    Ok(true) => true,
                    Ok(false) => {
                        self.ctx.wake.redraw();
                        true
                    }
                    Err(e) => {
                        crate::android::log(&format!("Vulkan present failed ({})", e.as_raw()));
                        false
                    }
                }
            },
        }
    }
    pub fn screen(&self) -> Rect {
        Rect(0., 0., self.width, self.height)
    }
    pub fn clear(&self, rgb: u32) {
        match &self.device {
            Device::Gl(_) => gl::clear(rgb),
            #[cfg(feature = "vulkan")]
            Device::Vulkan(d) => d.clear(rgb),
        }
    }
    pub fn fill(&self, r: Rect, color: u32, top: f32, bottom: f32) {
        self.device.quad(
            &self.white,
            r,
            ALL,
            color,
            top,
            bottom,
            [self.width, self.height],
        );
    }
    pub fn upload(&mut self, id: u64, bmp: GlobalRef) -> bool {
        if let Some(tex) = self
            .ctx
            .with_env(|e| Ok(upload(&self.device, e, bmp.as_obj())))
            .flatten()
        {
            self.images.insert(id, tex);
            true
        } else {
            false
        }
    }
    pub fn icon(&mut self, id: u64, path: &str) -> bool {
        if self.images.contains_key(&id) {
            return true;
        }
        let tex = self
            .ctx
            .with_env(|env| {
                let asset = env.new_string(path)?;
                let bmp = env
                    .call_method(
                        &self.ctx.host,
                        "icon",
                        "(Ljava/lang/String;)Landroid/graphics/Bitmap;",
                        &[(&asset).into()],
                    )?
                    .l()?;
                Ok(upload(&self.device, env, &bmp))
            })
            .flatten();
        if let Some(tex) = tex {
            self.images.insert(id, tex);
            true
        } else {
            false
        }
    }
    pub fn remove(&mut self, id: u64) {
        #[cfg(feature = "media-codec")]
        self.videos.remove(&id);
        self.images.remove(&id);
    }
    pub fn image(&self, id: u64, dest: Rect, alpha: f32) {
        if let Some(t) = self.images.get(&id) {
            self.device.quad(
                t,
                dest,
                crop(t.size()[0], t.size()[1], dest),
                0xffffff,
                alpha,
                alpha,
                [self.width, self.height],
            )
        }
    }
    /// Anchor is a fraction of the text bounds, e.g. (1,1) puts the bottom right at pos.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        value: &str,
        size: f32,
        limit: f32,
        pos: (f32, f32),
        anchor: (f32, f32),
        rgb: u32,
        alpha: f32,
    ) -> (f32, f32) {
        if value.is_empty() {
            return (0., 0.);
        }
        let key = (value.to_owned(), size.round() as i32, limit.round() as i32);
        let entry = match self.labels.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                let tex = self
                    .ctx
                    .with_env(|env| {
                        let txt = env.new_string(value)?;
                        let bmp = env
                            .call_method(
                                &self.ctx.host,
                                "text",
                                "(Ljava/lang/String;FI)Landroid/graphics/Bitmap;",
                                &[
                                    (&txt).into(),
                                    size.round().into(),
                                    (limit.round() as i32).into(),
                                ],
                            )?
                            .l()?;
                        Ok(upload(&self.device, env, &bmp))
                    })
                    .flatten();
                let Some(tex) = tex else { return (0., 0.) };
                v.insert((tex, self.frame))
            }
        };
        entry.1 = self.frame;
        let t = &entry.0;
        let [w, h] = t.size();
        let rect = Rect(
            (pos.0 - anchor.0 * w).round(),
            (pos.1 - anchor.1 * h).round(),
            w,
            h,
        );
        self.device
            .quad(t, rect, ALL, rgb, alpha, alpha, [self.width, self.height]);
        (w, h)
    }
}

#[cfg(feature = "media-codec")]
impl Canvas {
    pub fn play(
        &mut self,
        id: u64,
        src: std::sync::Arc<dyn crate::media::Source>,
        after: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> bool {
        let tex = match &self.device {
            Device::Gl(d) if d.video() => Some(unsafe { gl::Texture::empty(gl::EXTERNAL, 1, 1) }),
            Device::Gl(_) => return false,
            #[cfg(feature = "vulkan")]
            Device::Vulkan(_) => None,
        };
        let Some(p) = crate::media::Player::start(
            self.ctx.clone(),
            tex.as_ref().map_or(0, |t| t.id),
            src,
            after,
        ) else {
            return false;
        };
        self.videos.insert(id, p);
        self.images.remove(&id);
        if let Some(t) = tex {
            self.images.insert(id, Texture::Gl(t));
        }
        true
    }
    pub fn video_status(&mut self, id: u64) -> crate::media::Status {
        use crate::media::Status;
        let Some(p) = self.videos.get_mut(&id) else {
            return Status::Failed;
        };
        if let Some(error) = p.failure() {
            return error;
        }
        match &self.device {
            Device::Gl(_) => match self.images.get_mut(&id) {
                Some(Texture::Gl(t)) => p.update(&mut t.transform, &mut t.w, &mut t.h),
                _ => Status::Failed,
            },
            #[cfg(feature = "vulkan")]
            Device::Vulkan(d) => match p.latest() {
                Ok(Some(image)) => match unsafe { d.import(image) } {
                    Ok(t) => {
                        self.images.insert(id, Texture::Vulkan(t));
                        Status::Playing
                    }
                    Err(e) => {
                        crate::android::log(&format!("Vulkan import failed ({})", e.as_raw()));
                        Status::Failed
                    }
                },
                Ok(None) if self.images.contains_key(&id) => Status::Playing,
                Ok(None) => Status::Waiting,
                Err(()) => Status::Failed,
            },
        }
    }
    /// Call immediately after drawing the video, before compositing any overlays.
    pub fn freeze(&mut self, id: u64) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        if !self.images.contains_key(&id) {
            return None;
        }
        match &self.device {
            Device::Gl(_) => {
                let frame =
                    unsafe { gl::Texture::snapshot(self.width as i32, self.height as i32) }?;
                self.images.insert(id, Texture::Gl(frame));
            }
            // The imported AImage remains leased even after the player stops.
            #[cfg(feature = "vulkan")]
            Device::Vulkan(_) => {}
        }
        Some(self.videos.remove(&id)?.released())
    }
}

impl crate::Draw for Canvas {
    fn fill(&mut self, r: Rect, color: u32, top: f32, bottom: f32) {
        Canvas::fill(self, r, color, top, bottom)
    }
    fn image(&mut self, id: u64, dest: Rect, alpha: f32) {
        Canvas::image(self, id, dest, alpha)
    }
    fn text(
        &mut self,
        value: &str,
        size: f32,
        limit: f32,
        pos: (f32, f32),
        anchor: (f32, f32),
        rgb: u32,
        alpha: f32,
    ) -> (f32, f32) {
        Canvas::text(self, value, size, limit, pos, anchor, rgb, alpha)
    }
}

#[cfg(feature = "media-codec")]
impl crate::backend::Canvas for Canvas {
    type Photo = GlobalRef;
    fn screen(&self) -> Rect {
        Canvas::screen(self)
    }
    fn scale(&self) -> (f32, f32) {
        (self.density, self.text_scale)
    }
    fn clear(&mut self, rgb: u32) {
        Canvas::clear(self, rgb)
    }
    fn icon(&mut self, id: u64, path: &str) {
        Canvas::icon(self, id, path);
    }
    fn upload(&mut self, id: u64, photo: GlobalRef) -> bool {
        Canvas::upload(self, id, photo)
    }
    fn remove(&mut self, id: u64) {
        Canvas::remove(self, id)
    }
    fn play(
        &mut self,
        id: u64,
        src: std::sync::Arc<dyn crate::backend::Source>,
        after: Option<crate::backend::Release>,
    ) -> bool {
        Canvas::play(self, id, src, after)
    }
    fn video_status(&mut self, id: u64) -> crate::backend::Status {
        Canvas::video_status(self, id)
    }
    fn freeze(&mut self, id: u64) -> Option<crate::backend::Release> {
        Canvas::freeze(self, id)
    }
}
