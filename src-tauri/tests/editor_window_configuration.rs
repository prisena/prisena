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
        NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask,
        NSWindowTabbingMode, NSWindowTitleVisibility,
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

        let window = |fused: bool| {
            let mut style = NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable;
            if fused {
                style |= NSWindowStyleMask::FullSizeContentView;
            }
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(120.0, 80.0), NSSize::new(720.0, 500.0)),
                style,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            if fused {
                // ADR-0126's chrome, as Tauri's `TitleBarStyle::Overlay` with
                // `hidden_title` builds it: the content view spans the whole
                // frame and the title band is drawn through it.
                window.setTitlebarAppearsTransparent(true);
                window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
            }
            window
        };
        let workspace = window(false);
        let editor = window(false);
        let pointer = NSPoint::new(640.0, 680.0);
        let visible_frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1800.0, 1200.0));
        native_window_management::prepare_independent_window(&workspace);
        native_window_management::prepare_independent_window(&editor);
        // ADR-0125: both presentations arrive and leave with the system's
        // document-window animation rather than AppKit's inferred default.
        assert_eq!(
            workspace.animationBehavior(),
            NSWindowAnimationBehavior::DocumentWindow
        );
        assert_eq!(
            editor.animationBehavior(),
            NSWindowAnimationBehavior::DocumentWindow
        );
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
            None,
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
        let document_top = editor_window_presentation::document_top_offset(&editor);
        assert_eq!(frame.origin.x + 80.0, pointer.x);
        assert_eq!(
            frame.origin.y + frame.size.height - document_top - 52.0,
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
            None,
            visible_frame,
        );
        let edge_frame = editor.frame();
        assert_eq!(edge_frame.origin.x + edge_frame.size.width, 1800.0);
        assert_eq!(edge_frame.origin.y, 0.0);

        // ADR-0125: with a grab point the new Window's first Tab lands exactly
        // where the released ghost was — its top-left at `pointer - grab`,
        // where the grab's Y is measured downward from the Tab's own top edge.
        // Whole points, because AppKit snaps a fractional frame origin.
        // ADR-0126: the same arithmetic serves either chrome, because what it
        // measures is the document's own top edge and not a title bar.
        let grab = editor_window_presentation::TabGrabOffset {
            x: 96.0,
            y: 13.0,
            width: 150.0,
            height: 35.0,
        };
        let land_and_grow = |child: &NSWindow| -> f64 {
            editor_window_presentation::prepare_editor_window_presentation(
                &workspace,
                child,
                Some(pointer),
                Some(grab),
                visible_frame,
            );
            let grabbed = child.frame();
            let document_top = editor_window_presentation::document_top_offset(child);
            assert_eq!(
                grabbed.origin.x + editor_window_presentation::STRIP_LEFT,
                pointer.x - grab.x
            );
            assert_eq!(
                grabbed.origin.y + grabbed.size.height
                    - document_top
                    - editor_window_presentation::STRIP_TOP,
                pointer.y + grab.y
            );

            // ADR-0125: that prepared frame is what the released Tab grows into.
            // The Window is ordered front as the band the Tab occupied — same
            // top-left, the strip's padding either side of the Tab and whatever
            // stands above the document, with the HTML title row and the list's
            // padding around it — with AppKit's own materialisation suspended,
            // and it is a document window again once it has arrived.
            let band =
                editor_window_presentation::tab_band_start_frame(grabbed, grab, document_top);
            assert_eq!(
                band.size.width,
                editor_window_presentation::STRIP_LEFT * 2.0 + grab.width
            );
            assert_eq!(
                band.size.height,
                document_top
                    + editor_window_presentation::STRIP_TOP
                    + grab.height
                    + editor_window_presentation::STRIP_BOTTOM
            );
            assert_eq!(band.origin.x, grabbed.origin.x);
            assert_eq!(
                band.origin.y + band.size.height,
                grabbed.origin.y + grabbed.size.height,
            );
            // An Editor Window is built with a minimum a reader may not resize
            // below. The reveal's own frame is not subject to it.
            child.setContentMinSize(NSSize::new(720.0, 500.0));
            assert!(child.minSize().width > band.size.width);
            assert!(child.minSize().height > band.size.height);
            editor_window_presentation::begin_editor_window_growth(child, band);
            assert_eq!(child.animationBehavior(), NSWindowAnimationBehavior::None);
            assert_eq!(
                child.frame(),
                band,
                "a programmatic frame is not bounded by the Window's minimum size",
            );
            child.orderFrontRegardless();
            editor_window_presentation::finish_editor_window_growth(child, grabbed);
            settle_window_transition(|| child.frame() == grabbed);
            settle_window_transition(|| {
                child.animationBehavior() == NSWindowAnimationBehavior::DocumentWindow
            });
            assert_eq!(
                child.frame(),
                grabbed,
                "the grown Window ends at exactly the prepared frame",
            );
            // The fallback, for a Window that could not be ordered front at the
            // band: the prepared frame at once, and no suspended animation left
            // behind, rather than a Window stranded at the size of one Tab.
            editor_window_presentation::begin_editor_window_growth(child, band);
            assert_eq!(child.frame(), band);
            editor_window_presentation::cancel_editor_window_growth(child, grabbed);
            assert_eq!(child.frame(), grabbed);
            assert_eq!(
                child.animationBehavior(),
                NSWindowAnimationBehavior::DocumentWindow
            );
            child.setContentMinSize(NSSize::new(0.0, 0.0));
            document_top
        };

        // ADR-0120's chrome: the document begins below AppKit's own title band,
        // and placement lifts the Window by exactly that band.
        let titled_top = land_and_grow(&editor);
        assert!(titled_top > 0.0);
        assert_eq!(
            titled_top,
            editor.frame().size.height - editor.contentLayoutRect().size.height,
        );

        // ADR-0126's chrome: the content view spans the whole frame, so the
        // document's top edge *is* the Window's and nothing is lifted. This is
        // what `contentLayoutRect` cannot answer — it still subtracts a title
        // band from a full-size content view, and would have lifted a fused
        // Window by a band its document does not have.
        let fused = window(true);
        let fused_layout_gap = fused.frame().size.height - fused.contentLayoutRect().size.height;
        assert_eq!(editor_window_presentation::document_top_offset(&fused), 0.0);
        assert_eq!(
            fused_layout_gap, titled_top,
            "the withdrawn measure still reports a title band for a fused Window",
        );
        assert_eq!(land_and_grow(&fused), 0.0);
        fused.close();
        println!(
            "PASS: the released Tab lands at `pointer - grab` and grows out of its band for both chromes; document top is {titled_top} for a titled Window and 0 for a fused one, whose contentLayoutRect still subtracts {fused_layout_gap}"
        );

        // The destination display still wins over the released ghost.
        editor_window_presentation::prepare_editor_window_presentation(
            &workspace,
            &editor,
            Some(NSPoint::new(4.0, 1198.0)),
            Some(grab),
            visible_frame,
        );
        let clamped = editor.frame();
        assert_eq!(clamped.origin.x, 0.0);
        assert_eq!(clamped.origin.y + clamped.size.height, 1200.0);
        // The same geometry that decides the release also decides whether the
        // drag ghost slides home, now against a real prepared window frame.
        let frames = [workspace.frame(), clamped];
        assert!(editor_window_presentation::point_within_any_frame(
            frames,
            NSPoint::new(
                clamped.origin.x + clamped.size.width / 2.0,
                clamped.origin.y + clamped.size.height / 2.0,
            ),
        ));
        assert!(!editor_window_presentation::point_within_any_frame(
            frames,
            NSPoint::new(-90_000.0, -90_000.0),
        ));

        editor_window_presentation::prepare_editor_window_presentation(
            &workspace,
            &editor,
            None,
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
