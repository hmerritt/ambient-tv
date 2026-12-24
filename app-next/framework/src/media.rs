//! Decoder output goes directly to a SurfaceTexture or ImageReader. No decoded pixels cross JNI.
use crate::android::{log, Context};
use crate::playback::{PlaybackClock, Presentation};
use jni::{
    objects::{GlobalRef, JClass, JFloatArray},
    JNIEnv,
};
use ndk_sys::*;
use std::{
    ffi::CString,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering::*},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicI64 = AtomicI64::new(1);
#[cfg(feature = "vulkan")]
pub(crate) mod reader;
mod source;
pub use source::Source;
use source::SIGNALS;
static LIVE: AtomicUsize = AtomicUsize::new(0);

#[no_mangle]
pub extern "system" fn Java_dev_rustframe_media_Clip_ready(_: JNIEnv, _: JClass, token: i64) {
    notify(token);
}
fn notify(token: i64) {
    if let Some((w, _)) = SIGNALS
        .get()
        .and_then(|m| m.lock().ok()?.get(&token).cloned())
    {
        w.redraw();
    }
}

#[derive(PartialEq, Eq, Debug)]
pub enum Status {
    Waiting,
    Playing,
    CodecUnavailable,
    Failed,
}
struct Decoder(*mut AMediaCodec);
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            AMediaCodec_stop(self.0);
            AMediaCodec_delete(self.0);
            log(&format!("Decoders live={}", LIVE.fetch_sub(1, SeqCst) - 1));
        }
    }
}
struct Worker {
    #[cfg(feature = "vulkan")]
    reader: Option<(i64, std::sync::OnceLock<Arc<reader::Reader>>)>,
    ctx: Context,
    clip: GlobalRef,
    stop: AtomicBool,
    failed: AtomicBool,
    codec_unavailable: AtomicBool,
    released: Arc<AtomicBool>,
}
impl Worker {
    fn call(&self, method: &str) -> Option<()> {
        self.ctx
            .with_env(|e| e.call_method(&self.clip, method, "()V", &[])?.v())
    }
    // Each codec, demuxer and all its direct buffer borrows stay on this thread.
    unsafe fn play(&self) -> Option<()> {
        self.call("open")?;
        if self.stop.load(Acquire) {
            return Some(());
        }
        let (mime, w, h, rotation, frame_rate, duration_us, csd) = self.ctx.with_env(|e| {
            let s = e
                .get_field(&self.clip, "mime", "Ljava/lang/String;")?
                .l()?
                .into();
            let mime: String = e.get_string(&s)?.into();
            let mut csd = Vec::new();
            for index in 0i32..3 {
                let b = e
                    .call_method(&self.clip, "csd", "(I)[B", &[index.into()])?
                    .l()?;
                csd.push(e.convert_byte_array(jni::objects::JByteArray::from(b))?);
            }

            Ok((
                mime,
                e.get_field(&self.clip, "width", "I")?.i()?,
                e.get_field(&self.clip, "height", "I")?.i()?,
                e.get_field(&self.clip, "rotation", "I")?.i()?,
                e.get_field(&self.clip, "frameRate", "F")?.f()?,
                e.get_field(&self.clip, "durationUs", "J")?.j()?,
                csd,
            ))
        })?;
        let mime = CString::new(mime).ok()?;
        let codec = AMediaCodec_createDecoderByType(mime.as_ptr());
        if codec.is_null() {
            self.codec_unavailable.store(true, Release);
            return None;
        }
        let _decoder = Decoder(codec);
        log(&format!("Decoders live={}", LIVE.fetch_add(1, SeqCst) + 1));
        let window = || {
            self.ctx.with_env(|e| {
                let surface = e
                    .get_field(&self.clip, "surface", "Landroid/view/Surface;")?
                    .l()?;
                Ok(ANativeWindow_fromSurface(e.get_raw(), surface.as_raw()))
            })
        };
        #[cfg(feature = "vulkan")]
        let win = if let Some((token, slot)) = &self.reader {
            let (reader, win) = reader::Reader::create(w, h, rotation, *token)?;
            slot.set(reader).ok()?;
            win
        } else {
            window()?
        };
        #[cfg(not(feature = "vulkan"))]
        let win = window()?;
        if win.is_null() {
            return None;
        }
        let fmt = AMediaFormat_new();
        if fmt.is_null() {
            ANativeWindow_release(win);
            return None;
        }
        AMediaFormat_setString(fmt, c"mime".as_ptr(), mime.as_ptr());
        AMediaFormat_setInt32(fmt, c"width".as_ptr(), w);
        AMediaFormat_setInt32(fmt, c"height".as_ptr(), h);
        // The nominal rate is a resource hint. Only decoded PTS drives playback.
        if frame_rate.is_finite() && frame_rate > 0.0 {
            AMediaFormat_setFloat(fmt, c"frame-rate".as_ptr(), frame_rate);
            AMediaFormat_setInt32(fmt, c"priority".as_ptr(), 0);
        }
        #[cfg(feature = "vulkan")]
        let rotation = if self.reader.is_some() { 0 } else { rotation };
        AMediaFormat_setInt32(fmt, c"rotation-degrees".as_ptr(), rotation);
        for (key, bytes) in [c"csd-0", c"csd-1", c"csd-2"].iter().zip(&csd) {
            if !bytes.is_empty() {
                AMediaFormat_setBuffer(fmt, key.as_ptr(), bytes.as_ptr().cast(), bytes.len())
            }
        }
        let cfg = AMediaCodec_configure(codec, fmt, win, ptr::null_mut(), 0);
        AMediaFormat_delete(fmt);
        ANativeWindow_release(win);
        if cfg.0 != 0 || AMediaCodec_start(codec).0 != 0 {
            self.codec_unavailable.store(true, Release);
            return None;
        }
        let mut first_release: Option<Instant> = None;
        let mut clock = PlaybackClock::default();
        #[cfg(feature = "frame-stats")]
        let mut stats = VideoStats::default();
        let mut eof = false;
        let mut output = false;
        let mut last_frame = Instant::now();
        while !self.stop.load(Acquire) {
            if last_frame.elapsed() > Duration::from_secs(15) {
                return None;
            }
            if !eof {
                let i = AMediaCodec_dequeueInputBuffer(codec, 0);
                if i >= 0 {
                    let mut cap = 0;
                    let buf = AMediaCodec_getInputBuffer(codec, i as usize, &mut cap);
                    if buf.is_null() {
                        return None;
                    }
                    let (size, pts) = self.ctx.with_env(|e| {
                        let b = e.new_direct_byte_buffer(buf, cap)?;
                        let n = e
                            .call_method(
                                &self.clip,
                                "read",
                                "(Ljava/nio/ByteBuffer;)I",
                                &[(&b).into()],
                            )?
                            .i()?;
                        Ok((n, e.get_field(&self.clip, "pts", "J")?.j()?))
                    })?;
                    eof = size < 0;
                    if AMediaCodec_queueInputBuffer(
                        codec,
                        i as usize,
                        0,
                        size.max(0) as usize,
                        pts.max(0) as u64,
                        if eof { 4 } else { 0 },
                    )
                    .0 != 0
                    {
                        return None;
                    }
                } else if i != -1 {
                    return None;
                }
            }
            let mut info = std::mem::zeroed::<AMediaCodecBufferInfo>();
            let index = AMediaCodec_dequeueOutputBuffer(codec, &mut info, 3000);
            if index < 0 {
                if index < -3 {
                    return None;
                }
                continue;
            }
            let mut show = false;
            if info.size > 0 && info.flags & AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG == 0 {
                // Timestamp the first decoded picture before pacing or surface handoff.
                // This marker must not reset on loop.
                if first_release.is_none() {
                    log("First decoded video frame");
                }
                let elapsed = first_release
                    .as_ref()
                    .map_or(Duration::ZERO, Instant::elapsed);
                if let Presentation::At(deadline) =
                    clock.schedule(info.presentationTimeUs, elapsed)?
                {
                    while let Some(left) =
                        first_release.and_then(|t| deadline.checked_sub(t.elapsed()))
                    {
                        if self.stop.load(Acquire) {
                            return Some(());
                        }
                        thread::sleep(left.min(Duration::from_millis(12)));
                    }
                    show = true;
                }
                last_frame = Instant::now();
                output = true;
            }
            if AMediaCodec_releaseOutputBuffer(codec, index as usize, show).0 != 0 {
                return None;
            }
            if show {
                // The first handoff can block while Android initializes the surface.
                first_release.get_or_insert_with(Instant::now);
                #[cfg(feature = "frame-stats")]
                stats.released(info.presentationTimeUs, Instant::now());
            }
            if info.flags & 4 != 0 {
                if !output || AMediaCodec_flush(codec).0 != 0 {
                    return None;
                }
                self.call("rewind")?;
                eof = false;
                clock.rewind(duration_us);
                #[cfg(feature = "frame-stats")]
                {
                    stats = VideoStats::default();
                }
                output = false;
            }
        }
        Some(())
    }
}

// Compare source time with elapsed time at the codec's surface handoff.
// Renderer submissions can include repeated frames during overlay animations.
#[cfg(feature = "frame-stats")]
#[derive(Default)]
struct VideoStats {
    first: Option<(i64, Instant)>,
    source_us: i64,
    elapsed: Duration,
    frames: u64,
}
#[cfg(feature = "frame-stats")]
impl VideoStats {
    fn released(&mut self, pts: i64, now: Instant) {
        let (first, time) = *self.first.get_or_insert((pts, now));
        self.source_us = pts.saturating_sub(first);
        self.elapsed = now - time;
        self.frames += 1;
    }
}
#[cfg(feature = "frame-stats")]
impl Drop for VideoStats {
    fn drop(&mut self) {
        if self.frames > 0 {
            log(&format!(
                "VideoTiming frames={} source_us={} elapsed_us={}",
                self.frames,
                self.source_us,
                self.elapsed.as_micros()
            ));
        }
    }
}

pub struct Player {
    worker: Arc<Worker>,
    token: i64,
    playing: bool,
}
impl Player {
    pub(crate) fn start(
        ctx: Context,
        tex: u32,
        src: Arc<dyn Source>,
        after: Option<Arc<AtomicBool>>,
    ) -> Option<Self> {
        let token = NEXT.fetch_add(1, Relaxed);
        let clip = ctx.with_env(|e| {
            let clip = e
                .call_method(
                    &ctx.host,
                    "createVideo",
                    "(IJ)Ldev/rustframe/media/Clip;",
                    &[(tex as i32).into(), token.into()],
                )?
                .l()?;
            e.new_global_ref(clip)
        })?;
        SIGNALS
            .get_or_init(Default::default)
            .lock()
            .ok()?
            .insert(token, (ctx.wake.clone(), src));
        let worker = Arc::new(Worker {
            #[cfg(feature = "vulkan")]
            reader: (tex == 0).then(|| (token, Default::default())),
            ctx,
            clip,
            stop: false.into(),
            failed: false.into(),
            codec_unavailable: false.into(),
            released: Arc::new(false.into()),
        });
        let player = Self {
            worker: worker.clone(),
            token,
            playing: false,
        };
        thread::Builder::new()
            .name("Media".into())
            .spawn(move || {
                let _guard = worker.ctx.vm.attach_current_thread_permanently();
                if let Some(flag) = after {
                    while !flag.load(Acquire) && !worker.stop.load(Acquire) {
                        thread::sleep(Duration::from_millis(8))
                    }
                }
                if !worker.stop.load(Acquire)
                    && unsafe { worker.play() }.is_none()
                    && !worker.stop.load(Acquire)
                {
                    log("Video unavailable");
                    worker.failed.store(true, Release);
                    worker.ctx.wake.redraw();
                }
                worker.released.store(true, Release);
                worker.call("closeReader");
            })
            .ok()?;
        Some(player)
    }
    pub fn released(&self) -> Arc<AtomicBool> {
        self.worker.released.clone()
    }
    pub(crate) fn failure(&self) -> Option<Status> {
        self.worker.failed.load(Acquire).then(|| {
            if self.worker.codec_unavailable.load(Acquire) {
                Status::CodecUnavailable
            } else {
                Status::Failed
            }
        })
    }
    #[cfg(feature = "vulkan")]
    pub(crate) fn latest(&self) -> Result<Option<reader::Image>, ()> {
        let (_, slot) = self.worker.reader.as_ref().ok_or(())?;
        match slot.get() {
            Some(r) => r.latest(),
            None => Ok(None),
        }
    }
    pub(crate) fn update(
        &mut self,
        transform: &mut [f32; 16],
        width: &mut f32,
        height: &mut f32,
    ) -> Status {
        let w = &self.worker;
        let changed = w.ctx.with_env(|e| {
            if !e.call_method(&w.clip, "latch", "()Z", &[])?.z()? {
                return Ok(false);
            }
            let m = JFloatArray::from(e.get_field(&w.clip, "matrix", "[F")?.l()?);
            e.get_float_array_region(m, 0, transform)?;
            // Canvas UVs start at the top, while SurfaceTexture expects GL bottom-left
            // UVs. Precompose a vertical flip before the producer crop and rotation.
            crate::surface_uv(transform);
            if !self.playing {
                *width = e.get_field(&w.clip, "width", "I")?.i()? as f32;
                *height = e.get_field(&w.clip, "height", "I")?.i()? as f32;
                if e.get_field(&w.clip, "rotation", "I")?.i()? % 180 != 0 {
                    std::mem::swap(width, height)
                }
            }
            Ok(true)
        });
        match changed {
            Some(true) => self.playing = true,
            None => return Status::Failed,
            _ => {}
        }
        if self.playing {
            Status::Playing
        } else {
            Status::Waiting
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.worker.stop.store(true, Release);
        if let Some(m) = SIGNALS.get() {
            let pair = m.lock().unwrap().remove(&self.token);
            if let Some((_, src)) = pair {
                src.cancel();
            }
        }
        self.worker.call("releaseTexture");
    }
}
