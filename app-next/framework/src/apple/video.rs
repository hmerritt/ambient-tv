//! AVFoundation decodes the MP4. A custom URL prevents the system from
//! opening a second network connection outside the application's range cache.
use crate::backend::{Source, Status};
use core_foundation::base::CFRelease;
use dispatch2::{DispatchQueue, DispatchRetained};
use foreign_types::{ForeignType, ForeignTypeRef};
use metal::{Device, MTLPixelFormat, TextureRef};
use objc2::{
    define_class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message,
};
use objc2_av_foundation::*;
use objc2_core_media::CMTime;
use objc2_core_video::*;
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL,
};
use std::{ffi::c_void, ptr, sync::Arc, time::Instant};

struct LoaderState {
    stream: Arc<dyn Source>,
    queue: DispatchRetained<DispatchQueue>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustFrameResourceLoader"]
    #[ivars = Arc<LoaderState>]
    struct Loader;
    unsafe impl NSObjectProtocol for Loader {}
    unsafe impl AVAssetResourceLoaderDelegate for Loader {
        #[unsafe(method(resourceLoader:shouldWaitForLoadingOfRequestedResource:))]
        unsafe fn load(
            &self, _: &AVAssetResourceLoader, request: &AVAssetResourceLoadingRequest
        ) -> bool {
            let read = Read { state: self.ivars().clone(), request: request.retain() };
            read.enqueue();
            true
        }
    }
);

struct Read {
    state: Arc<LoaderState>,
    request: Retained<AVAssetResourceLoadingRequest>,
}
// SAFETY: AVFoundation hands us requests on this loader's serial queue. Only
// that queue ever dereferences or releases the retained request, including
// continuations. Cancellation on the UI thread only touches the Rust source.
unsafe impl Send for Read {}
impl Read {
    fn enqueue(self) {
        let queue = self.state.queue.clone();
        queue.exec_async(move || {
            autoreleasepool(|_| unsafe {
                if self.request.isCancelled() {
                    return;
                }
                match self.chunk() {
                    Some(true) => self.enqueue(),
                    Some(false) => self.request.finishLoading(),
                    None if self.request.isCancelled() => (),
                    None => {
                        let err = NSError::errorWithDomain_code_userInfo(
                            &NSString::from_str("RustFrame.Stream"),
                            -1,
                            None,
                        );
                        self.request.finishLoadingWithError(Some(&err));
                    }
                }
            })
        });
    }

    // Yield between pages so seeks and cancellation can overtake a long read.
    unsafe fn chunk(&self) -> Option<bool> {
        let source = &self.state.stream;
        if let Some(info) = self.request.contentInformationRequest() {
            info.setContentType(Some(&NSString::from_str("public.mpeg-4")));
            info.setContentLength(source.size()?.try_into().ok()?);
            info.setByteRangeAccessSupported(true);
        }
        let Some(data) = self.request.dataRequest() else {
            return Some(false);
        };
        let offset = data.currentOffset().max(data.requestedOffset());
        let end = if data.requestsAllDataToEndOfResource() {
            i64::MAX
        } else {
            data.requestedOffset()
                .checked_add(data.requestedLength() as i64)?
        };
        if offset >= end {
            return Some(false);
        }
        let mut bytes = vec![
            0;
            usize::try_from(end.checked_sub(offset)?)
                .ok()?
                .min(256 * 1024)
        ];
        let n = source.read_at(offset.try_into().ok()?, &mut bytes)?;
        if n == 0 || self.request.isCancelled() {
            return Some(false);
        }
        data.respondWithData(&NSData::with_bytes(&bytes[..n]));
        Some(offset + (n as i64) < end)
    }
}

pub(super) struct Player {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    loader: Retained<Loader>,
    last: Instant,
}
impl Player {
    pub fn new(stream: Arc<dyn Source>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let url = NSURL::URLWithString(&NSString::from_str("rustframe://stream/clip.mp4"))?;
        let queue = DispatchQueue::new("dev.rustframe.media", None);
        // All player operations and output sampling run on the main thread.
        unsafe {
            let loader = Loader::alloc().set_ivars(Arc::new(LoaderState { stream, queue }));
            let loader: Retained<Loader> = msg_send![super(loader), init];
            let asset = AVURLAsset::initWithURL_options(AVURLAsset::alloc(), &url, None);
            asset.resourceLoader().setDelegate_queue(
                Some(ProtocolObject::from_ref(&*loader)),
                Some(&loader.ivars().queue),
            );
            let item = AVPlayerItem::initWithAsset(AVPlayerItem::alloc(mtm), &asset);
            // The Core Video keys are toll-free bridged CFStrings.
            let keys: [&NSString; 2] = [
                &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString),
                &*(kCVPixelBufferMetalCompatibilityKey as *const _ as *const NSString),
            ];
            let values = NSDictionary::<NSString, AnyObject>::from_slices(
                &keys,
                &[
                    &NSNumber::new_u32(u32::from_be_bytes(*b"BGRA")),
                    &NSNumber::new_bool(true),
                ],
            );
            let output = AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
                AVPlayerItemVideoOutput::alloc(),
                Some(&values),
            );
            item.addOutput(&output);
            let player = AVPlayer::playerWithPlayerItem(Some(&item), mtm);
            player.setMuted(true);
            player.setAutomaticallyWaitsToMinimizeStalling(false);
            player.play();
            Some(Self {
                player,
                item,
                output,
                loader,
                last: Instant::now(),
            })
        }
    }
    pub fn frame(&mut self, cache: &TextureCache) -> Result<Option<VideoFrame>, Status> {
        unsafe {
            if self.item.status() == AVPlayerItemStatus::Failed
                || self.player.status() == AVPlayerStatus::Failed
            {
                let error = self.item.error();
                eprintln!("Video failed: {error:?}");
                return Err(if error.is_some_and(|e| e.code() == -11839) {
                    Status::CodecUnavailable
                } else {
                    Status::Failed
                });
            }
            if self.last.elapsed().as_secs() > 15 {
                return Err(Status::Failed);
            }
            let time = self.item.currentTime();
            if self.player.rate() == 0. && self.item.status() == AVPlayerItemStatus::ReadyToPlay {
                let duration = self.item.duration().seconds();
                if duration.is_finite() && time.seconds() + 0.02 >= duration {
                    self.player.seekToTime(CMTime::new(0, 1));
                }
                self.player.play();
            }
            if !self.output.hasNewPixelBufferForItemTime(time) {
                return Ok(None);
            }
            let Some(pixel) = self
                .output
                .copyPixelBufferForItemTime_itemTimeForDisplay(time, ptr::null_mut())
            else {
                return Ok(None);
            };
            self.last = Instant::now();
            cache.frame(&pixel).map(Some).ok_or(Status::Failed)
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.loader.ivars().stream.cancel();
        unsafe {
            self.player.pause();
            self.player.replaceCurrentItemWithPlayerItem(None);
            self.item.removeOutput(&self.output);
        }
    }
}

// Core Video retains the underlying IOSurface until the CVMetalTexture is released.
type Handle = *const c_void;
#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    fn CVMetalTextureCacheCreate(
        allocator: Handle,
        attrs: Handle,
        device: Handle,
        options: Handle,
        cache: *mut Handle,
    ) -> i32;
    fn CVMetalTextureCacheCreateTextureFromImage(
        allocator: Handle,
        cache: Handle,
        image: Handle,
        attrs: Handle,
        format: usize,
        w: usize,
        h: usize,
        plane: usize,
        out: *mut Handle,
    ) -> i32;
    fn CVMetalTextureGetTexture(frame: Handle) -> *mut metal::MTLTexture;
}
pub(super) struct TextureCache(Handle);
pub(super) struct VideoFrame(Handle);
impl TextureCache {
    pub fn new(device: &Device) -> Option<Self> {
        let mut cache = ptr::null();
        let status = unsafe {
            CVMetalTextureCacheCreate(
                ptr::null(),
                ptr::null(),
                device.as_ptr().cast(),
                ptr::null(),
                &mut cache,
            )
        };
        if status != 0 || cache.is_null() {
            None
        } else {
            Some(Self(cache))
        }
    }
    fn frame(&self, pixel: &CVPixelBuffer) -> Option<VideoFrame> {
        let mut out = ptr::null();
        let result = unsafe {
            CVMetalTextureCacheCreateTextureFromImage(
                ptr::null(),
                self.0,
                (pixel as *const CVPixelBuffer).cast(),
                ptr::null(),
                MTLPixelFormat::BGRA8Unorm as usize,
                CVPixelBufferGetWidth(pixel),
                CVPixelBufferGetHeight(pixel),
                0,
                &mut out,
            )
        };
        if result != 0 || out.is_null() {
            return None;
        }
        let frame = VideoFrame(out);
        if unsafe { CVMetalTextureGetTexture(out) }.is_null() {
            return None;
        }
        Some(frame)
    }
}
impl VideoFrame {
    pub fn texture(&self) -> &TextureRef {
        unsafe { TextureRef::from_ptr(CVMetalTextureGetTexture(self.0)) }
    }
}
impl Drop for VideoFrame {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
impl Drop for TextureCache {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
