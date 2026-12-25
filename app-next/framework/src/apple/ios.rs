use super::*;
use objc2::{define_class, ClassType, MainThreadOnly};
use objc2_foundation::{ns_string, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::*;
pub(super) type Window = UIWindow;

define_class!(
    #[unsafe(super(UIView))]
    #[name = "RustFrameView"]
    pub(super) struct View;
    impl View {
        #[unsafe(method(layoutSubviews))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layoutSubviews]; }
            event(Event::Resize);
        }
        #[unsafe(method(touchesEnded:withEvent:))]
        fn tap(&self, _: &AnyObject, _: Option<&AnyObject>) {
            event(Event::Select)
        }
        #[unsafe(method(accessibilityActivate))]
        fn press(&self) -> bool {
            event(Event::Select);
            true
        }
    }
);
define_class!(
    #[unsafe(super(UIViewController))]
    #[name = "RustFrameController"]
    struct Controller;
    impl Controller {
        #[unsafe(method(prefersStatusBarHidden))]
        fn hide_status(&self) -> bool { true }
        #[unsafe(method(prefersHomeIndicatorAutoHidden))]
        fn hide_indicator(&self) -> bool { true }
        #[unsafe(method(didReceiveMemoryWarning))]
        fn low(&self) {
            unsafe { let _: () = msg_send![super(self), didReceiveMemoryWarning]; }
            event(Event::LowMemory);
        }
    }
);
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustFrameApp"]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UIApplicationDelegate for Delegate {}
);
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustFrameScene"]
    struct Scene;
    unsafe impl NSObjectProtocol for Scene {}
    unsafe impl UISceneDelegate for Scene {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connect(&self, scene: &UIScene, _: &UISceneSession, _: &UISceneConnectionOptions) {
            let Some(scene) = scene.downcast_ref::<UIWindowScene>() else {
                return;
            };
            let mtm = self.mtm();
            let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
            let view: Retained<View> =
                unsafe { msg_send![View::alloc(mtm),initWithFrame:window.bounds()] };
            let controller: Retained<Controller> =
                unsafe { msg_send![Controller::alloc(mtm), init] };
            controller.setView(Some(&view));
            window.setRootViewController(Some(&controller));
            window.makeKeyAndVisible();
            install(window, view);
        }
        #[unsafe(method(sceneDidBecomeActive:))]
        fn foreground(&self, _: &UIScene) {
            event(Event::Active(true))
        }
        #[unsafe(method(sceneWillResignActive:))]
        fn suspend(&self, _: &UIScene) {
            event(Event::Active(false))
        }
        #[unsafe(method(sceneDidDisconnect:))]
        fn disconnect(&self, _: &UIScene) {
            UIApplication::sharedApplication(self.mtm()).setIdleTimerDisabled(false);
            SESSION.with(|s| s.replace(None));
        }
    }
    unsafe impl UIWindowSceneDelegate for Scene {}
);
pub(super) fn run(mtm: MainThreadMarker) {
    // UIKit discovers both classes by name, after Rust registers them.
    Delegate::class();
    Scene::class();
    UIApplication::main(None, Some(ns_string!("RustFrameApp")), mtm);
}
pub(super) fn geometry(_: &Window, view: &View) -> (f32, Rect) {
    let scale = view.contentScaleFactor();
    let size = view.bounds().size;
    let safe = view.safeAreaInsets();
    let d = scale as f32;
    (
        d,
        Rect(
            safe.left as f32 * d,
            safe.top as f32 * d,
            (size.width - safe.left - safe.right) as f32 * d,
            (size.height - safe.top - safe.bottom) as f32 * d,
        ),
    )
}
pub(super) fn announce(view: &View, text: &str, media: bool) {
    UIApplication::sharedApplication(view.mtm()).setIdleTimerDisabled(media);
    unsafe {
        let _: () = msg_send![view,setIsAccessibilityElement:true];
        let _: () = msg_send![view,setAccessibilityTraits:1u64];
        let _: () = msg_send![view,setAccessibilityLabel:&*NSString::from_str(text)];
        let hint = if media {
            "Activate once to show the arrow, then again to skip."
        } else {
            ""
        };
        let _: () = msg_send![view,setAccessibilityHint:&*NSString::from_str(hint)];
    }
}
