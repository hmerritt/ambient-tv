use super::*;
use objc2::{define_class, runtime::ProtocolObject, sel, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{
    ns_string, NSActivityOptions, NSNotification, NSObject, NSObjectProtocol, NSPoint,
    NSProcessInfo, NSSize, NSString,
};

pub(super) type Window = NSWindow;
define_class!(
    #[unsafe(super(NSView))]
    #[name = "RustFrameView"]
    pub(super) struct View;
    impl View {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool { true }
        #[unsafe(method(mouseDown:))]
        fn click(&self, _: &NSEvent) {
            event(Event::Select)
        }
        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) {
            match e.keyCode() {
                36 | 49 | 124 => event(Event::Select),
                _ => unsafe { let _: () = msg_send![super(self), keyDown: e]; }
            }
        }
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            event(Event::Select);
            true
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustFrameDelegate"]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn ready(&self, _: &NSNotification) {
            let mtm = self.mtm();
            let app = NSApplication::sharedApplication(mtm);
            unsafe {
                let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1024., 576.));
                let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    frame,
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Miniaturizable
                        | NSWindowStyleMask::Resizable,
                    NSBackingStoreType::Buffered,
                    false,
                );
                window.setReleasedWhenClosed(false);
                window.setTitle(ns_string!("Ambient TV"));
                window.setContentMinSize(NSSize::new(320., 240.));
                window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
                if !window.setFrameUsingName(ns_string!("AmbientTV")) {
                    window.center()
                }
                window.setFrameAutosaveName(ns_string!("AmbientTV"));
                let view: Retained<View> = msg_send![View::alloc(mtm),initWithFrame:frame];
                view.setWantsLayer(true);
                window.setContentView(Some(&view));
                window.setDelegate(Some(ProtocolObject::from_ref(self)));
                window.makeFirstResponder(Some(&view));
                window.makeKeyAndOrderFront(None);
                install(window, view);
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
            }
        }
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn terminate(&self, _: &NSApplication) -> bool {
            true
        }
    }
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowDidResize:))]
        fn resize(&self, _: &NSNotification) {
            event(Event::Resize)
        }
        #[unsafe(method(windowDidChangeBackingProperties:))]
        fn scale(&self, _: &NSNotification) {
            event(Event::Resize)
        }
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn visible(&self, _: &NSNotification) {
            DispatchQueue::main().exec_async(|| {
                with_session(|s| {
                    event(Event::Active(
                        s.window
                            .occlusionState()
                            .contains(NSWindowOcclusionState::Visible),
                    ))
                })
            });
        }
        #[unsafe(method(windowWillClose:))]
        fn close(&self, _: &NSNotification) {
            event(Event::Active(false))
        }
    }
);
pub(super) fn run(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let bar = NSMenu::new(mtm);
    let submenu = |title: &NSString| {
        let item = NSMenuItem::new(mtm);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), title);
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
        menu
    };
    unsafe {
        let main = submenu(ns_string!("Ambient TV"));
        main.addItemWithTitle_action_keyEquivalent(
            ns_string!("Hide Ambient TV"),
            Some(sel!(hide:)),
            ns_string!("h"),
        );
        main.addItemWithTitle_action_keyEquivalent(
            ns_string!("Quit Ambient TV"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        );
        let window = submenu(ns_string!("Window"));
        window.addItemWithTitle_action_keyEquivalent(
            ns_string!("Close"),
            Some(sel!(performClose:)),
            ns_string!("w"),
        );
        window.addItemWithTitle_action_keyEquivalent(
            ns_string!("Minimize"),
            Some(sel!(performMiniaturize:)),
            ns_string!("m"),
        );
        let full = window.addItemWithTitle_action_keyEquivalent(
            ns_string!("Toggle Full Screen"),
            Some(sel!(toggleFullScreen:)),
            ns_string!("f"),
        );
        full.setKeyEquivalentModifierMask(
            NSEventModifierFlags::Command | NSEventModifierFlags::Control,
        );
    }
    app.setMainMenu(Some(&bar));
    app.run();
}
pub(super) fn geometry(window: &Window, view: &View) -> (f32, Rect) {
    let d = window.backingScaleFactor() as f32;
    let size = view.bounds().size;
    (
        d,
        Rect(0., 0., size.width as f32 * d, size.height as f32 * d),
    )
}
pub(super) fn announce(view: &View, text: &str, media: bool) {
    // The app owns a single window. Release the activity as soon as it is
    // covered, minimized or hidden, even if a video is still buffered.
    thread_local! {
        static DISPLAY: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
            const { RefCell::new(None) };
    }
    DISPLAY.with_borrow_mut(|activity| {
        let process = NSProcessInfo::processInfo();
        if media && activity.is_none() {
            *activity = Some(process.beginActivityWithOptions_reason(
                NSActivityOptions::IdleDisplaySleepDisabled,
                ns_string!("Showing Ambient TV backgrounds"),
            ));
        } else if !media {
            if let Some(token) = activity.take() {
                // This exact token came from beginActivity on the same process.
                unsafe { process.endActivity(&token) };
            }
        }
    });
    unsafe {
        let _: () = msg_send![view,setAccessibilityElement:true];
        let _: () = msg_send![view,setAccessibilityRole:ns_string!("AXButton")];
        let _: () = msg_send![view,setAccessibilityLabel:&*NSString::from_str(text)];
        let hint = if media {
            "Press once to show the arrow, then again to skip."
        } else {
            ""
        };
        let _: () = msg_send![view,setAccessibilityHelp:&*NSString::from_str(hint)];
    }
}
