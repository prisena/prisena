use objc2::MainThreadMarker;
use objc2_web_kit::{WKUserContentController, WKWebViewConfiguration};

/// Prepare WebKit's supplied popup configuration without breaking its opener.
pub(crate) fn prepare_editor_window_configuration(
    configuration: &WKWebViewConfiguration,
    main_thread: MainThreadMarker,
) {
    // WebKit supplies the target configuration required to retain window.opener,
    // but its controller still holds the parent's scripts and named IPC handler.
    // Wry otherwise attempts to register another "ipc" handler on that same
    // controller and swallows the duplicate-registration exception. Replace only
    // this property, before Wry installs the child's own bootstrap and handler.
    // WebKit does not permit replacing an inherited URL-scheme handler. Window
    // movement therefore belongs to AppKit's native title bar, without IPC.
    // Safety: these public WebKit operations run on the supplied main thread.
    unsafe {
        configuration.setUserContentController(&WKUserContentController::new(main_thread));
    }
}
