//! A main-thread WebKit regression test. No windows or web processes are opened.
//! Run with `cargo test -p prisena --test editor_window_configuration --locked`.

#[cfg(target_os = "macos")]
#[path = "../src/editor_window_configuration.rs"]
mod editor_window_configuration;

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
    use objc2_foundation::{NSCopying, ns_string};
    use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime, WKWebViewConfiguration};

    fn same<T: objc2::Message>(a: &Retained<T>, b: &Retained<T>) -> bool {
        Retained::as_ptr(a) == Retained::as_ptr(b)
    }

    let mtm = MainThreadMarker::new().expect("test must run on the process main thread");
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
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("SKIP: native Editor Window configuration is macOS-only");
}
