//! NativeActivity and SurfaceHolder callbacks both feed the same session loop.
use crate::{render::Canvas, Event, SurfaceRetry, Wait};
pub use jni;
use jni::{
    objects::{GlobalRef, JObject},
    JNIEnv, JavaVM,
};
pub use ndk_sys;
use ndk_sys::*;
use std::{
    ptr,
    sync::{
        mpsc::{self, Sender, SyncSender},
        Arc,
    },
    time::Instant,
};
#[cfg(feature = "frame-stats")]
mod stats;
pub trait App {
    fn event(&mut self, event: Event, now: u64);
    fn draw(&mut self, canvas: &mut Canvas, now: u64) -> Wait;
}

pub fn log(msg: &str) {
    if let Ok(txt) = std::ffi::CString::new(msg) {
        unsafe {
            __android_log_write(4, c"RustFrame".as_ptr(), txt.as_ptr());
        }
    }
}

#[derive(Clone)]
pub struct Context {
    pub vm: Arc<JavaVM>,
    pub host: GlobalRef,
    pub dream: bool,
    pub wake: Wake,
}
impl Context {
    pub fn string(&self, name: &str) -> String {
        self.with_env(|env| {
            let s = env
                .call_method(&self.host, name, "()Ljava/lang/String;", &[])?
                .l()?
                .into();
            let val: String = env.get_string(&s)?.into();
            Ok(val)
        })
        .unwrap_or_default()
    }
    pub fn float(&self, name: &str) -> f32 {
        self.with_env(|env| env.call_method(&self.host, name, "()F", &[])?.f())
            .unwrap_or(1.)
    }
    /// Keep local references scoped even on permanent native worker threads.
    pub fn with_env<T>(&self, f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Option<T> {
        let mut env = self.vm.attach_current_thread().ok()?;
        match env.with_local_frame(32, f) {
            Ok(v) => Some(v),
            Err(err) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                log(&format!("Android adapter failed: {err}"));
                None
            }
        }
    }
    pub fn photo(&self, path: &str, w: i32, h: i32) -> Option<GlobalRef> {
        self.with_env(|env| {
            let p = env.new_string(path)?;
            let bmp = env
                .call_method(
                    &self.host,
                    "photo",
                    "(Ljava/lang/String;II)Landroid/graphics/Bitmap;",
                    &[(&p).into(), w.into(), h.into()],
                )?
                .l()?;
            env.new_global_ref(bmp)
        })
    }
}
type Factory = fn(Context) -> Box<dyn App>;
enum Msg {
    Window(usize),
    Queue(usize),
    Focus(bool),
    Resume(bool),
    Redraw,
    Low,
    End,
}
struct Request(Msg, Option<SyncSender<()>>);
struct Loop {
    addr: usize,
    tx: Sender<Request>,
}
impl Drop for Loop {
    fn drop(&mut self) {
        unsafe { ALooper_release(self.addr as _) }
    }
}
#[derive(Clone)]
pub struct Wake(Arc<Loop>);
impl Wake {
    fn post(&self, msg: Msg, sync: bool) {
        let (ack, done) = if sync {
            let (tx, rx) = mpsc::sync_channel(1);
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        if self.0.tx.send(Request(msg, ack)).is_ok() {
            // ALooper_wake is thread safe. The Arc holds an acquired looper reference.
            unsafe {
                ALooper_wake(self.0.addr as _);
            }
            if let Some(rx) = done {
                let _ = rx.recv();
            }
        }
    }
    pub fn redraw(&self) {
        self.post(Msg::Redraw, false);
    }
}
struct Session {
    wake: Wake,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.wake.post(Msg::End, true)
    }
}
impl Session {
    fn create(env: &mut JNIEnv, host: &JObject, dream: bool, create: Factory) -> Box<Self> {
        let vm = Arc::new(env.get_java_vm().expect("JavaVM"));
        let host = env.new_global_ref(host).expect("Host");
        let (tx, rx) = mpsc::channel();
        let (ready, init) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Frame".into())
            .spawn(move || unsafe {
                let looper = ALooper_prepare(1);
                ALooper_acquire(looper);
                let wake = Wake(Arc::new(Loop {
                    tx,
                    addr: looper as usize,
                }));
                let _ = ready.send(wake.clone());
                let _attach = vm.attach_current_thread_permanently().unwrap();
                let ctx = Context {
                    vm: vm.clone(),
                    host,
                    dream,
                    wake,
                };
                let mut app = create(ctx.clone());
                let start = Instant::now();
                #[cfg(feature = "frame-stats")]
                let mut measurements = stats::Stats::new();
                let mut canvas: Option<Canvas> = None;
                let mut queue: *mut AInputQueue = ptr::null_mut();
                let (mut resumed, mut focused, mut active) = (dream, dream, false);
                let mut wait = Wait::Idle;
                let mut dirty = false;
                let mut window: *mut ANativeWindow = ptr::null_mut();
                let mut retry = SurfaceRetry::default();
                let mut submitted = 0u64;
                loop {
                    let now = start.elapsed().as_millis() as u64;
                    let timeout = if !active {
                        retry
                            .wait(resumed && focused && !window.is_null())
                            .timeout(now)
                    } else if dirty {
                        0
                    } else {
                        wait.timeout(now)
                    };
                    let result = ALooper_pollOnce(
                        timeout,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                    );
                    let now = start.elapsed().as_millis() as u64;
                    while let Ok(Request(msg, ack)) = rx.try_recv() {
                        match msg {
                            Msg::End => {
                                if active {
                                    app.event(Event::Active(false), now);
                                }
                                if !queue.is_null() {
                                    AInputQueue_detachLooper(queue);
                                }
                                #[cfg(feature = "frame-stats")]
                                measurements.flush();
                                drop(canvas.take());
                                log(&format!("Session ended, submitted {submitted} frames"));
                                drop(ack);
                                return;
                            }
                            Msg::Window(addr) => {
                                if active {
                                    app.event(Event::Active(false), now);
                                    active = false;
                                }
                                drop(canvas.take());
                                window = addr as _;
                                retry = SurfaceRetry::default();
                                if !window.is_null() {
                                    canvas = Canvas::new(window, ctx.clone());
                                    if canvas.is_none() {
                                        log("Failed to initialize graphics");
                                        retry.failed(now);
                                    }
                                }
                            }
                            Msg::Queue(addr) => {
                                if !queue.is_null() {
                                    AInputQueue_detachLooper(queue);
                                }
                                queue = addr as _;
                                if !queue.is_null() {
                                    AInputQueue_attachLooper(
                                        queue,
                                        looper,
                                        1,
                                        None,
                                        ptr::null_mut(),
                                    );
                                }
                            }
                            Msg::Focus(v) => focused = v,
                            Msg::Resume(v) => resumed = v,
                            Msg::Low => app.event(Event::LowMemory, now),
                            Msg::Redraw => {}
                        }
                        let visible = resumed && focused && canvas.is_some();
                        if active != visible {
                            active = visible;
                            app.event(Event::Active(active), now);
                            if !active {
                                #[cfg(feature = "frame-stats")]
                                measurements.flush();
                                if let Some(c) = &mut canvas {
                                    c.reset();
                                }
                            }
                        }
                        dirty = true;
                        if let Some(done) = ack {
                            let _ = done.send(());
                        }
                    }
                    // Drain lifecycle messages first: a destroyed window cannot
                    // be accessed after acknowledging the UI thread's detach.
                    if canvas.is_none()
                        && retry
                            .wait(resumed && focused && !window.is_null())
                            .timeout(now)
                            == 0
                    {
                        canvas = Canvas::new(window, ctx.clone());
                        if canvas.is_some() {
                            active = true;
                            app.event(Event::Active(true), now);
                            dirty = true;
                            log("Graphics restored");
                        } else {
                            retry.failed(now);
                        }
                    }
                    if result == 1 && !queue.is_null() {
                        dirty |= input(queue, active, &mut *app, now);
                    }
                    if !active || (!dirty && wait.timeout(now) != 0) {
                        continue;
                    }
                    dirty = false;
                    if let Some(c) = &mut canvas {
                        if c.resize(window) {
                            app.event(Event::Resize, now);
                        }
                        #[cfg(feature = "frame-stats")]
                        let sample = measurements.begin();
                        wait = app.draw(c, now);
                        if matches!(wait, Wait::DeferUntil(_)) {
                            continue;
                        }
                        submitted += 1;
                        let ok = c.present();
                        #[cfg(feature = "frame-stats")]
                        measurements.end(now, sample);
                        if !ok {
                            log("Surface lost");
                            app.event(Event::Active(false), now);
                            active = false;
                            canvas = None;
                            retry.failed(now);
                        } else {
                            retry = SurfaceRetry::default();
                        }
                    }
                }
            })
            .expect("render thread");
        Box::new(Session {
            wake: init.recv().expect("looper"),
        })
    }
}
// All queue access is on the looper thread, and detach is acknowledged synchronously.
unsafe fn input(q: *mut AInputQueue, active: bool, app: &mut dyn App, now: u64) -> bool {
    let mut ev = ptr::null_mut();
    let mut dirty = false;
    while AInputQueue_getEvent(q, &mut ev) >= 0 {
        if AInputQueue_preDispatchEvent(q, ev) != 0 {
            continue;
        }
        let handled = match AInputEvent_getType(ev) {
            1 => {
                let code = AKeyEvent_getKeyCode(ev);
                let select = matches!(code, 23 | 62 | 66 | 96 | 160);
                if active && AKeyEvent_getAction(ev) == 1 && AKeyEvent_getFlags(ev) & 32 == 0 {
                    app.event(
                        if select {
                            Event::Select
                        } else {
                            Event::Key(code)
                        },
                        now,
                    );
                    dirty = true;
                }
                select
            }
            2 => {
                if active && AMotionEvent_getAction(ev) == 1 {
                    app.event(
                        Event::Tap {
                            x: AMotionEvent_getX(ev, 0),
                            y: AMotionEvent_getY(ev, 0),
                        },
                        now,
                    );
                    dirty = true;
                }
                true
            }
            _ => false,
        };
        AInputQueue_finishEvent(q, ev, handled as i32);
    }
    dirty
}

type Activity = *mut ANativeActivity;
unsafe fn send(a: Activity, msg: Msg, sync: bool) {
    (*((*a).instance as *mut Session)).wake.post(msg, sync)
}
unsafe extern "C" fn destroyed(a: Activity) {
    drop(Box::from_raw((*a).instance as *mut Session));
    (*a).instance = ptr::null_mut();
}
unsafe extern "C" fn resumed(a: Activity) {
    send(a, Msg::Resume(true), false)
}
unsafe extern "C" fn paused(a: Activity) {
    send(a, Msg::Resume(false), false)
}
unsafe extern "C" fn focus(a: Activity, v: i32) {
    send(a, Msg::Focus(v != 0), false)
}
unsafe extern "C" fn window(a: Activity, w: *mut ANativeWindow) {
    send(a, Msg::Window(w as usize), false)
}
unsafe extern "C" fn lost(a: Activity, _: *mut ANativeWindow) {
    send(a, Msg::Window(0), true)
}
unsafe extern "C" fn redraw(a: Activity, _: *mut ANativeWindow) {
    send(a, Msg::Redraw, false)
}
unsafe extern "C" fn queue(a: Activity, q: *mut AInputQueue) {
    send(a, Msg::Queue(q as usize), true)
}
unsafe extern "C" fn detach(a: Activity, _: *mut AInputQueue) {
    send(a, Msg::Queue(0), true)
}
unsafe extern "C" fn low(a: Activity) {
    send(a, Msg::Low, false)
}
/// # Safety
/// Called once on the UI thread from NativeActivity with a valid NDK activity.
pub unsafe fn start(a: Activity, f: Factory) {
    let mut env = JNIEnv::from_raw((*a).env).unwrap();
    let activity = JObject::from_raw((*a).clazz);
    let host = env
        .get_field(&activity, "runtime", "Ldev/rustframe/host/Host;")
        .unwrap()
        .l()
        .unwrap();
    (*a).instance = Box::into_raw(Session::create(&mut env, &host, false, f)).cast();
    let cb = &mut *(*a).callbacks;
    cb.onDestroy = Some(destroyed);
    cb.onResume = Some(resumed);
    cb.onPause = Some(paused);
    cb.onWindowFocusChanged = Some(focus);
    cb.onNativeWindowCreated = Some(window);
    cb.onNativeWindowDestroyed = Some(lost);
    cb.onNativeWindowRedrawNeeded = Some(redraw);
    cb.onNativeWindowResized = Some(redraw);
    cb.onInputQueueCreated = Some(queue);
    cb.onInputQueueDestroyed = Some(detach);
    cb.onLowMemory = Some(low);
}
struct Surface {
    session: Box<Session>,
    window: *mut ANativeWindow,
}
pub fn attach(mut env: JNIEnv, host: JObject, surface: JObject, f: Factory) -> i64 {
    unsafe {
        let w = ANativeWindow_fromSurface(env.get_raw(), surface.as_raw());
        if w.is_null() {
            return 0;
        }
        let session = Session::create(&mut env, &host, true, f);
        session.wake.post(Msg::Window(w as usize), false);
        Box::into_raw(Box::new(Surface { session, window: w })) as i64
    }
}
/// # Safety
/// Only the owning UI thread may pass a live attach token. Release it exactly once.
pub unsafe fn service(token: i64, release: bool) {
    if token == 0 {
        return;
    }
    let p = token as *mut Surface;
    if release {
        let state = Box::from_raw(p);
        let w = state.window;
        drop(state);
        ANativeWindow_release(w);
    } else {
        (*p).session.wake.redraw()
    }
}

#[macro_export]
macro_rules! android_app {
    ($create:path) => {
        use $crate::android::{jni as frame_jni, ndk_sys as frame_ndk};
        #[no_mangle]
        pub unsafe extern "C" fn ANativeActivity_onCreate(
            activity: *mut frame_ndk::ANativeActivity,
            _: *mut std::ffi::c_void,
            _: usize,
        ) {
            $crate::android::start(activity, $create)
        }
        #[no_mangle]
        pub extern "system" fn JNI_OnLoad(_: frame_jni::JavaVM, _: *mut std::ffi::c_void) -> i32 {
            frame_jni::sys::JNI_VERSION_1_6
        }
        #[no_mangle]
        pub extern "system" fn Java_dev_rustframe_host_Host_attach(
            env: frame_jni::JNIEnv,
            host: frame_jni::objects::JObject,
            surface: frame_jni::objects::JObject,
        ) -> i64 {
            $crate::android::attach(env, host, surface, $create)
        }
        #[no_mangle]
        pub unsafe extern "system" fn Java_dev_rustframe_host_Host_detach(
            _: frame_jni::JNIEnv,
            _: frame_jni::objects::JClass,
            token: i64,
        ) {
            $crate::android::service(token, true)
        }
        #[no_mangle]
        pub unsafe extern "system" fn Java_dev_rustframe_host_Host_redraw(
            _: frame_jni::JNIEnv,
            _: frame_jni::objects::JClass,
            token: i64,
        ) {
            $crate::android::service(token, false)
        }
    };
}
