//! Draw in physical pixels. Each Canvas and all of its GL resources belong to one window.
mod gl;
use crate::{android::Context, crop, Rect};
use gl::{Device, Texture};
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
fn upload(env: &mut jni::JNIEnv, bmp: &JObject) -> Option<Texture> {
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
        let texture = Texture::pixels(info.width as i32, info.height as i32, pixels);
        AndroidBitmap_unlockPixels(env.get_raw(), bmp.as_raw());
        let _ = env.call_method(bmp, "recycle", "()V", &[]);
        texture
    }
}
impl Canvas {
    pub(crate) unsafe fn new(window: *mut ANativeWindow, ctx: Context) -> Option<Self> {
        let device = Device::new(window.cast())?;
        let mut c = Self {
            width: 0.,
            height: 0.,
            density: ctx.float("density"),
            text_scale: ctx.float("textScale"),
            ctx,
            white: Texture::pixels(1, 1, [255u8; 4].as_ptr().cast())?,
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
        gl::glViewport(0, 0, w, h);
        true
    }
    pub(crate) fn reset(&mut self) {
        #[cfg(feature = "media-codec")]
        self.videos.clear();
        self.images.clear();
        self.labels.clear();
    }
    pub(crate) fn present(&mut self) -> bool {
        self.frame += 1;
        if self.labels.len() > 32 {
            self.labels.retain(|_, (_, age)| self.frame - *age < 3);
        }
        self.device.present()
    }
    pub fn screen(&self) -> Rect {
        Rect(0., 0., self.width, self.height)
    }
    pub fn clear(&self, rgb: u32) {
        gl::clear(rgb)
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
        if let Some(tex) = self.ctx.with_env(|e| Ok(upload(e, bmp.as_obj()))).flatten() {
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
                Ok(upload(env, &bmp))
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
                crop(t.w, t.h, dest),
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
                        Ok(upload(env, &bmp))
                    })
                    .flatten();
                let Some(tex) = tex else { return (0., 0.) };
                v.insert((tex, self.frame))
            }
        };
        entry.1 = self.frame;
        let t = &entry.0;
        let rect = Rect(
            (pos.0 - anchor.0 * t.w).round(),
            (pos.1 - anchor.1 * t.h).round(),
            t.w,
            t.h,
        );
        self.device
            .quad(t, rect, ALL, rgb, alpha, alpha, [self.width, self.height]);
        (t.w, t.h)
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
        if !self.device.video() {
            return false;
        }
        let tex = unsafe { Texture::empty(gl::EXTERNAL, 1, 1) };
        let Some(p) = crate::media::Player::start(self.ctx.clone(), tex.id, src, after) else {
            return false;
        };
        self.videos.insert(id, p);
        self.images.insert(id, tex);
        true
    }
    pub fn video_status(&mut self, id: u64) -> crate::media::Status {
        match (self.videos.get_mut(&id), self.images.get_mut(&id)) {
            (Some(p), Some(t)) => p.update(&mut t.transform, &mut t.w, &mut t.h),
            _ => crate::media::Status::Failed,
        }
    }
    /// Call immediately after drawing the video, before compositing any overlays.
    pub fn freeze(&mut self, id: u64) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        let frame = unsafe { Texture::snapshot(self.width as i32, self.height as i32) }?;
        let released = self.videos.remove(&id)?.released();
        self.images.insert(id, frame);
        Some(released)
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
