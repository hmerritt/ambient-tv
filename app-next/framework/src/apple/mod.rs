//! The native Apple runtime uses one Metal renderer on iOS and macOS.
mod bitmap;
mod render;
mod video;
pub use bitmap::Bitmap;
pub use render::Renderer;

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod platform;
mod services;
use crate::{Event, Rect, Wait};
use dispatch2::{DispatchQueue, DispatchTime};
use foreign_types::ForeignType;
use objc2::{
    class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::AnyObject,
    MainThreadMarker,
};
use objc2_foundation::NSRect;
pub use services::{library, resources, Context};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

pub trait App {
    fn event(&mut self, e: Event, now: u64);
    fn draw(&mut self, surface: &mut Renderer, now: u64) -> Wait;
}
pub type Factory = fn(Context) -> Box<dyn App>;
thread_local! {
    static SESSION:RefCell<Option<Session>>=const { RefCell::new(None) };
    static START:RefCell<Option<(Factory,bool)>>=const {RefCell::new(None)};
}
pub fn run(factory: Factory, location: bool) {
    let mtm = MainThreadMarker::new().expect("Start the app on the main thread");
    START.with(|s| s.replace(Some((factory, location))));
    autoreleasepool(|_| platform::run(mtm))
}
struct Session {
    window: Retained<platform::Window>,
    view: Retained<platform::View>,
    app: Box<dyn App>,
    renderer: Renderer,
    _services: services::Services,
    start: Instant,
    generation: u64,
    active: bool,
}
fn install(window: Retained<platform::Window>, view: Retained<platform::View>) {
    let (factory, location) = START.with(|s| s.borrow().unwrap());
    let renderer = Renderer::new(resources()).expect("Initialize Metal");
    unsafe {
        let parent: Retained<AnyObject> = msg_send![&*view, layer];
        let layer = renderer.layer.as_ptr() as *mut AnyObject;
        let _: () = msg_send![&*parent,addSublayer:layer];
    }
    let (services, ctx) = services::Services::start(location);
    let app = factory(ctx);
    SESSION.with(|s| {
        s.replace(Some(Session {
            window,
            view,
            app,
            renderer,
            _services: services,
            start: Instant::now(),
            generation: 0,
            active: false,
        }))
    });
    // UIKit activates a scene separately, sometimes after a permission dialog.
    #[cfg(target_os = "macos")]
    event(Event::Active(true));
}
fn event(e: Event) {
    DispatchQueue::main().exec_async(move || {
        with_session(|s| {
            if let Event::Active(active) = e {
                if s.active == active {
                    return;
                }
                s.active = active;
                if !active {
                    s.renderer.suspend();
                }
            }
            s.app.event(e, s.now());
            s.draw();
        })
    })
}
fn with_session(f: impl FnOnce(&mut Session)) {
    autoreleasepool(|_| {
        SESSION.with(|s| {
            if let Some(session) = s.borrow_mut().as_mut() {
                f(session)
            }
        })
    });
}
impl Session {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn draw(&mut self) {
        self.generation += 1;
        if !self.active {
            return;
        }
        let bounds: NSRect = self.view.bounds();
        if bounds.size.width < 1. || bounds.size.height < 1. {
            return;
        }
        let (scale, safe) = platform::geometry(&self.window, &self.view);
        let w = (bounds.size.width as f32 * scale).round();
        let h = (bounds.size.height as f32 * scale).round();
        unsafe {
            let layer = self.renderer.layer.as_ptr() as *mut AnyObject;
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction),setDisableActions:true];
            let _: () = msg_send![layer,setFrame:bounds];
            self.renderer.resize(w, h, scale, safe);
            let _: () = msg_send![class!(CATransaction), commit];
        }
        let now = self.now();
        let wait = self.app.draw(&mut self.renderer, now);
        let retry = !matches!(wait, Wait::DeferUntil(_)) && !self.renderer.present();
        let delay = if retry {
            100
        } else if self.renderer.playing() || wait == Wait::Frame {
            16u64.saturating_sub(self.now() - now).max(1)
        } else {
            match wait {
                Wait::Until(time) | Wait::DeferUntil(time) => {
                    time.saturating_sub(self.now()).max(1)
                }
                _ => return,
            }
        };
        // Superseded timers cannot restart a suspended or idle render loop.
        let generation = self.generation;
        if let Ok(when) = DispatchTime::try_from(Duration::from_millis(delay)) {
            let _ = DispatchQueue::main().after(when, move || {
                with_session(|s| {
                    if s.generation == generation {
                        s.draw()
                    }
                })
            });
        }
    }
}
