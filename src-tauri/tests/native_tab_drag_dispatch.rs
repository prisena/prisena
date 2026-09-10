//! Main-thread native dispatch regression, not a physical mouse gesture test.
//! It sends an in-memory drag descriptor to the real Wry WKWebView subclass
//! and spies at its WebKit superclass boundary. No input event is posted and
//! no user's pasteboard, source, session or visible window is touched.

#[cfg(target_os = "macos")]
#[path = "../src/workspace_webview.rs"]
mod workspace_webview;

#[cfg(target_os = "macos")]
mod native {
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use objc2::{
        ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool, Imp, Method, NSObject, Sel},
        sel,
    };
    use objc2_app_kit::{NSDragOperation, NSPasteboard};
    use objc2_foundation::{NSObjectProtocol, NSPoint};
    use objc2_web_kit::WKWebView;
    use tauri::{WebviewUrl, WebviewWindow};

    static ENTERED: AtomicUsize = AtomicUsize::new(0);
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    static FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct DragDescriptor;
        unsafe impl NSObjectProtocol for DragDescriptor {}
        impl DragDescriptor {
            #[unsafe(method_id(draggingPasteboard))]
            fn pasteboard(&self) -> Retained<NSPasteboard> {
                // A private, empty pasteboard models an application Tab token:
                // it has no native file-list payload for Wry to collect.
                NSPasteboard::pasteboardWithUniqueName()
            }
            #[unsafe(method(draggingLocation))]
            fn location(&self) -> NSPoint {
                NSPoint::new(100.0, 100.0)
            }
        }
    );

    unsafe extern "C-unwind" fn entered(_: &AnyObject, _: Sel, _: &AnyObject) -> NSDragOperation {
        ENTERED.fetch_add(1, Ordering::SeqCst);
        NSDragOperation::Move
    }

    unsafe extern "C-unwind" fn dropped(_: &AnyObject, _: Sel, _: &AnyObject) -> Bool {
        DROPPED.fetch_add(1, Ordering::SeqCst);
        Bool::YES
    }

    struct MethodRestore {
        method: &'static Method,
        original: Imp,
    }

    impl Drop for MethodRestore {
        fn drop(&mut self) {
            // Each replacement is process-local, main-thread-only and restored
            // before closing the test WebView, even when the assertion fails.
            unsafe { self.method.set_implementation(self.original) };
        }
    }

    fn dispatch(window: &WebviewWindow, expect_webkit: bool) {
        window.with_webview(move |webview| unsafe {
            let mtm = MainThreadMarker::new().expect("native dispatch runs on main thread");
            let object = &*webview.inner().cast::<AnyObject>();
            assert_ne!(object.class(), WKWebView::class(), "exercise Wry's real subclass");
            let enter_method = WKWebView::class()
                .instance_method(sel!(draggingEntered:))
                .expect("WebKit is a native drag destination");
            let drop_method = WKWebView::class()
                .instance_method(sel!(performDragOperation:))
                .expect("WebKit is a native drop destination");
            let _enter_restore = MethodRestore {
                method: enter_method,
                original: enter_method.set_implementation(std::mem::transmute::<
                    unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSDragOperation,
                    Imp,
                >(entered)),
            };
            let _drop_restore = MethodRestore {
                method: drop_method,
                original: drop_method.set_implementation(std::mem::transmute::<
                    unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> Bool,
                    Imp,
                >(dropped)),
            };
            ENTERED.store(0, Ordering::SeqCst);
            DROPPED.store(0, Ordering::SeqCst);
            let descriptor: Retained<DragDescriptor> = msg_send![DragDescriptor::alloc(mtm), init];
            let operation: NSDragOperation = msg_send![object, draggingEntered: &*descriptor];
            let accepted: Bool = msg_send![object, performDragOperation: &*descriptor];
            let expected_operation = if expect_webkit { NSDragOperation::Move } else { NSDragOperation::Copy };
            let expected_count = usize::from(expect_webkit);
            let entered = ENTERED.load(Ordering::SeqCst);
            let dropped = DROPPED.load(Ordering::SeqCst);
            if accepted.as_bool() && entered == expected_count && dropped == expected_count && operation == expected_operation {
                println!("PASS: real Wry drag dispatch forwards to WebKit = {expect_webkit}");
            } else {
                FAILURES.lock().unwrap().push(format!(
                    "Tab drag/drop must reach WebKit = {expect_webkit}; actual superclass calls: enter={entered}, drop={dropped}; operation={operation:?}, accepted={accepted:?}"
                ));
            }
        }).expect("inspect real native WebView");
    }

    pub fn run() {
        let app = tauri::Builder::default()
            .setup(|app| {
                let url = || WebviewUrl::External("about:blank".parse().unwrap());
                // Baseline demonstrates the default native handler's swallowed
                // Enter and Drop; the production builder must take the other path.
                let baseline = tauri::WebviewWindowBuilder::new(app, "native-default", url())
                    .visible(false)
                    .build()?;
                dispatch(&baseline, false);
                let workspace =
                    super::workspace_webview::workspace_webview_builder(app, "main", url())
                        .visible(false)
                        .build()?;
                dispatch(&workspace, true);
                let editor = super::workspace_webview::workspace_webview_builder(
                    app,
                    "prisena-editor-1",
                    url(),
                )
                .visible(false)
                .build()?;
                dispatch(&editor, true);
                app.handle().exit(0);
                Ok(())
            })
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("build isolated native test app");
        app.run_return(|_, _| {});
        let failures = FAILURES.lock().unwrap();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

#[cfg(target_os = "macos")]
fn main() {
    native::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("SKIP: native Tab drag dispatch is macOS-only");
}
