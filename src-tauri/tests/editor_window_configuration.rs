//! Main-thread WebKit and AppKit regression tests. Short-lived native test
//! windows exercise window management; no web process or source is opened.
//! Run with `cargo test -p prisena --test editor_window_configuration --locked`.

#[cfg(target_os = "macos")]
#[path = "../src/editor_window_configuration.rs"]
mod editor_window_configuration;

#[cfg(target_os = "macos")]
#[path = "../src/editor_window_presentation.rs"]
mod editor_window_presentation;

#[cfg(target_os = "macos")]
#[path = "../src/native_window_management.rs"]
mod native_window_management;

#[cfg(target_os = "macos")]
mod scheme_probe {
    use objc2::{
        MainThreadOnly, define_class,
        runtime::{NSObject, ProtocolObject},
    };
    use objc2_foundation::NSObjectProtocol;
    use objc2_web_kit::{WKURLSchemeHandler, WKURLSchemeTask, WKWebView};

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        pub struct SchemeProbe;
        unsafe impl NSObjectProtocol for SchemeProbe {}
        unsafe impl WKURLSchemeHandler for SchemeProbe {
            #[unsafe(method(webView:startURLSchemeTask:))]
            unsafe fn start(&self, _: &WKWebView, _: &ProtocolObject<dyn WKURLSchemeTask>) {}
            #[unsafe(method(webView:stopURLSchemeTask:))]
            unsafe fn stop(&self, _: &WKWebView, _: &ProtocolObject<dyn WKURLSchemeTask>) {}
        }
    );
}

#[cfg(target_os = "macos")]
fn main() {
    use objc2::{
        MainThreadMarker, MainThreadOnly, msg_send, rc::Retained, runtime::ProtocolObject,
    };
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSNormalWindowLevel,
        NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWindowTabbingMode,
    };
    use objc2_foundation::{NSCopying, ns_string};
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime, WKWebViewConfiguration};

    fn same<T: objc2::Message>(a: &Retained<T>, b: &Retained<T>) -> bool {
        Retained::as_ptr(a) == Retained::as_ptr(b)
    }

    fn settle_window_transition(ready: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !ready() && std::time::Instant::now() < deadline {
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
        }
        assert!(ready(), "native window transition did not complete");
    }

    let mtm = MainThreadMarker::new().expect("test must run on the process main thread");
    let application = NSApplication::sharedApplication(mtm);
    application.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    application.finishLaunching();
    // These public WebKit operations require the main thread. No script is
    // executed; the source marks the owner's already-installed bootstrap.
    unsafe {
        let owner = WKWebViewConfiguration::new(mtm);
        let handler: Retained<scheme_probe::SchemeProbe> =
            msg_send![scheme_probe::SchemeProbe::alloc(mtm), init];
        let handler = ProtocolObject::from_ref(&*handler);
        owner.setURLSchemeHandler_forURLScheme(Some(handler), ns_string!("ipc"));
        owner.setURLSchemeHandler_forURLScheme(Some(handler), ns_string!("tauri"));
        let owner_controller = owner.userContentController();
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
            WKUserScript::alloc(mtm),
            ns_string!("/* owner Window bootstrap and IPC */"),
            WKUserScriptInjectionTime::AtDocumentStart,
            true,
        );
        owner_controller.addUserScript(&script);
        let target = owner.copy();
        assert!(same(&owner_controller, &target.userContentController()));
        let store = target.websiteDataStore();

        editor_window_configuration::prepare_editor_window_configuration(&target, mtm);
        // WebKit keeps registered URL handlers. AppKit owns window movement,
        // so dragging never depends on the inherited IPC transport.
        assert!(
            target
                .urlSchemeHandlerForURLScheme(ns_string!("ipc"))
                .is_some()
        );
        assert!(
            owner
                .urlSchemeHandlerForURLScheme(ns_string!("ipc"))
                .is_some()
        );
        assert!(
            target
                .urlSchemeHandlerForURLScheme(ns_string!("tauri"))
                .is_some()
        );
        assert!(
            !same(&owner_controller, &target.userContentController()),
            "Editor Window must not reuse its owner's script/IPC controller"
        );
        assert_eq!(target.userContentController().userScripts().len(), 0);
        assert_eq!(owner_controller.userScripts().len(), 1);
        assert!(same(&owner_controller, &owner.userContentController()));
        assert!(same(&store, &target.websiteDataStore()));
        target.userContentController().addUserScript(&script);
        let sibling = owner.copy();
        editor_window_configuration::prepare_editor_window_configuration(&sibling, mtm);
        assert!(!same(
            &target.userContentController(),
            &sibling.userContentController()
        ));
        assert_eq!(sibling.userContentController().userScripts().len(), 0);
        assert_eq!(target.userContentController().userScripts().len(), 1);
        assert_eq!(owner_controller.userScripts().len(), 1);
        println!(
            "PASS: popup owns its script/IPC controller; owner and opener state are preserved"
        );

        let window = || {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(120.0, 80.0), NSSize::new(720.0, 500.0)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        let workspace = window();
        let editor = window();
        let pointer = NSPoint::new(640.0, 680.0);
        let visible_frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1800.0, 1200.0));
        native_window_management::prepare_independent_window(&editor);
        native_window_management::prepare_hidden_editor_window(&editor);
        assert!(!editor.isVisible());
        assert!(!editor.isKeyWindow());
        assert!(editor.isExcludedFromWindowsMenu());
        assert!(
            editor
                .collectionBehavior()
                .contains(NSWindowCollectionBehavior::IgnoresCycle)
        );
        assert!(
            !editor
                .collectionBehavior()
                .contains(NSWindowCollectionBehavior::ParticipatesInCycle)
        );
        // Publishing the already-connected document restores its ordinary
        // system controls and applies the current drop point before showing it.
        editor_window_presentation::prepare_editor_window_presentation(
            &workspace,
            &editor,
            Some(pointer),
            visible_frame,
        );
        assert!(
            editor.parentWindow().is_none(),
            "An Editor Window is a standalone macOS window; Workspace ownership must not attach an AppKit parent",
        );
        assert!(
            workspace
                .childWindows()
                .is_none_or(|windows| windows.is_empty())
        );
        workspace.orderFrontRegardless();
        editor.orderFrontRegardless();
        assert_ne!(workspace.windowNumber(), editor.windowNumber());
        assert_eq!(editor.level(), NSNormalWindowLevel);
        assert!(!editor.isExcludedFromWindowsMenu());
        assert!(
            !editor
                .collectionBehavior()
                .contains(NSWindowCollectionBehavior::IgnoresCycle)
        );
        assert!(!editor.hidesOnDeactivate());
        assert!(editor.isMovable());
        assert!(editor.canBecomeKeyWindow());
        assert!(editor.canBecomeMainWindow());
        assert_eq!(editor.tabbingMode(), NSWindowTabbingMode::Disallowed);
        let behavior = editor.collectionBehavior();
        assert!(behavior.contains(NSWindowCollectionBehavior::Managed));
        assert!(behavior.contains(NSWindowCollectionBehavior::ParticipatesInCycle));
        assert!(behavior.contains(NSWindowCollectionBehavior::FullScreenPrimary));
        assert!(behavior.contains(NSWindowCollectionBehavior::FullScreenAllowsTiling));
        assert!(!behavior.intersects(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle
        ));
        let frame = editor.frame();
        let native_title_height = frame.size.height - editor.contentLayoutRect().size.height;
        assert_eq!(frame.origin.x + 80.0, pointer.x);
        assert_eq!(
            frame.origin.y + frame.size.height - native_title_height - 52.0,
            pointer.y
        );

        // Exercise actual NSWindow operations, not just configuration readback:
        // translating/resizing either presentation must leave the other alone.
        let editor_frame = editor.frame();
        workspace.setFrameOrigin(NSPoint::new(190.0, 145.0));
        workspace.setContentSize(NSSize::new(760.0, 540.0));
        assert_eq!(editor.frame(), editor_frame);
        let workspace_frame = workspace.frame();
        editor.setFrameOrigin(NSPoint::new(450.0, 300.0));
        editor.setContentSize(NSSize::new(820.0, 580.0));
        assert_eq!(workspace.frame(), workspace_frame);
        workspace.miniaturize(None);
        settle_window_transition(|| workspace.isMiniaturized());
        assert!(workspace.isMiniaturized());
        assert!(!editor.isMiniaturized());
        workspace.deminiaturize(None);
        settle_window_transition(|| !workspace.isMiniaturized());
        editor.miniaturize(None);
        settle_window_transition(|| editor.isMiniaturized());
        assert!(editor.isMiniaturized());
        assert!(!workspace.isMiniaturized());
        editor.deminiaturize(None);
        settle_window_transition(|| !editor.isMiniaturized());
        assert_eq!(
            editor_window_presentation::screen_rect(
                NSRect::new(NSPoint::new(-900.0, 1320.0), NSSize::new(720.0, 540.0)),
                1080.0,
            ),
            (-900.0, -780.0, 720.0, 540.0),
            "a display above/left of primary keeps negative logical coordinates",
        );
        editor_window_presentation::prepare_editor_window_presentation(
            &workspace,
            &editor,
            Some(NSPoint::new(1795.0, 5.0)),
            visible_frame,
        );
        let edge_frame = editor.frame();
        assert_eq!(edge_frame.origin.x + edge_frame.size.width, 1800.0);
        assert_eq!(edge_frame.origin.y, 0.0);
        editor_window_presentation::prepare_editor_window_presentation(
            &workspace,
            &editor,
            None,
            visible_frame,
        );
        assert_eq!(editor.frame().origin.x, workspace.frame().origin.x + 80.0);
        let native_pointer = editor_window_presentation::native_pointer();
        assert!(editor_window_presentation::desktop_top(mtm).is_some());
        assert!(editor_window_presentation::visible_frame_at(mtm, native_pointer).is_some());
        editor.close();
        assert_eq!(workspace.frame(), workspace_frame);
        assert!(!workspace.isMiniaturized());
        workspace.close();
        println!(
            "PASS: distinct top-level native windows move, resize, minimize and close independently; placement and native management policy pass"
        );
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("SKIP: native Editor Window configuration is macOS-only");
}
