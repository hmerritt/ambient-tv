use super::{platform, with_session, Session};
use dispatch2::DispatchQueue;
use objc2::{
    class, define_class, msg_send, rc::Retained, runtime::ProtocolObject, AnyThread, DefinedClass,
};
use objc2_core_location::*;
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString};
use std::{
    ffi::c_void,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

pub fn library() -> PathBuf {
    // On iPhone use the application container. The Mac demo can choose a
    // temporary HOME to keep its synthetic cache and history isolated.
    #[cfg(target_os = "ios")]
    let home = PathBuf::from(objc2_foundation::NSHomeDirectory().to_string());
    #[cfg(target_os = "macos")]
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(objc2_foundation::NSHomeDirectory().to_string()));
    home.join("Library")
}

pub fn resources() -> PathBuf {
    unsafe {
        let bundle: Retained<NSObject> = msg_send![class!(NSBundle), mainBundle];
        let path: Retained<NSString> = msg_send![&*bundle, resourcePath];
        PathBuf::from(path.to_string())
    }
}
#[derive(Clone, Default)]
pub struct Context {
    location: Arc<Mutex<String>>,
    unmetered: Arc<AtomicBool>,
}
impl Context {
    pub fn redraw(&self) {
        DispatchQueue::main().exec_async(|| with_session(Session::draw));
    }
    pub fn location(&self) -> String {
        self.location.lock().unwrap().clone()
    }
    pub fn unmetered(&self) -> bool {
        self.unmetered.load(Ordering::Relaxed)
    }
    pub fn clock(&self) -> String {
        unsafe {
            let time = libc::time(std::ptr::null_mut());
            let mut tm = std::mem::zeroed();
            libc::localtime_r(&time, &mut tm);
            format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
        }
    }
    pub fn scene_changed(&self, text: String, media: bool) {
        DispatchQueue::main().exec_async(move || {
            with_session(|s| platform::announce(&s.view, &text, media && s.active))
        });
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustFrameLocation"]
    #[ivars = Context]
    struct Location;
    unsafe impl NSObjectProtocol for Location {}
    unsafe impl CLLocationManagerDelegate for Location {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        unsafe fn changed(&self, m: &CLLocationManager) {
            match m.authorizationStatus() {
                CLAuthorizationStatus::AuthorizedAlways
                | CLAuthorizationStatus::AuthorizedWhenInUse => m.requestLocation(),
                _ => self.ivars().location.lock().unwrap().clear(),
            }
        }
        #[unsafe(method(locationManager:didUpdateLocations:))]
        unsafe fn update(&self, _: &CLLocationManager, locations: &NSArray<CLLocation>) {
            if let Some(point) = locations.lastObject() {
                let c = point.coordinate();
                *self.ivars().location.lock().unwrap() =
                    format!("{:.2},{:.2}", c.latitude, c.longitude);
                super::event(crate::Event::LocationChanged);
            }
        }
        #[unsafe(method(locationManager:didFailWithError:))]
        unsafe fn failed(&self, _: &CLLocationManager, _: &NSError) {}
    }
);
type Path = *mut c_void;
#[link(name = "Network", kind = "framework")]
extern "C" {
    fn nw_path_monitor_create() -> Path;
    fn nw_path_monitor_set_queue(m: Path, queue: *const DispatchQueue);
    fn nw_path_monitor_set_update_handler(m: Path, handler: &block2::Block<dyn Fn(Path)>);
    fn nw_path_monitor_start(m: Path);
    fn nw_path_monitor_cancel(m: Path);
    fn nw_path_get_status(p: Path) -> i32;
    fn nw_path_is_expensive(p: Path) -> bool;
    fn nw_path_is_constrained(p: Path) -> bool;
}
pub(super) struct Services {
    monitor: Path,
    _weather: Option<(Retained<CLLocationManager>, Retained<Location>)>,
}
impl Services {
    pub fn start(weather: bool) -> (Self, Context) {
        let ctx = Context::default();
        unsafe {
            let monitor = nw_path_monitor_create();
            let allowed = ctx.unmetered.clone();
            let block = block2::RcBlock::new(move |path: Path| {
                let permitted = nw_path_get_status(path) == 1
                    && !nw_path_is_expensive(path)
                    && !nw_path_is_constrained(path);
                allowed.store(permitted, Ordering::Relaxed);
            });
            nw_path_monitor_set_queue(monitor, DispatchQueue::main());
            nw_path_monitor_set_update_handler(monitor, &block);
            nw_path_monitor_start(monitor);
            let _weather = weather.then(|| {
                let delegate = Location::alloc().set_ivars(ctx.clone());
                let delegate: Retained<Location> = msg_send![super(delegate), init];
                let manager = CLLocationManager::new();
                manager.setDesiredAccuracy(3000.);
                manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                if manager.authorizationStatus() == CLAuthorizationStatus::NotDetermined {
                    manager.requestWhenInUseAuthorization();
                }
                (manager, delegate)
            });
            (Self { monitor, _weather }, ctx)
        }
    }
}
impl Drop for Services {
    fn drop(&mut self) {
        unsafe {
            nw_path_monitor_cancel(self.monitor);
            // nw_path_monitor_create follows the OS_object create rule.
            drop(Retained::<objc2::runtime::AnyObject>::from_raw(
                self.monitor.cast(),
            ));
        }
    }
}
