//! macOS window management policy shared by Workspace and Editor Windows.
//!
//! Workspace ownership is an application relationship. AppKit must see each
//! presentation as an ordinary top-level window, like VS Code's auxiliary
//! BrowserWindows, so moving, minimizing or arranging one never moves another.

use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSNormalWindowLevel, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowTabbingMode,
};

pub(crate) fn prepare_independent_window(window: &NSWindow) {
    // WebKit's opener and the native Workspace directory retain the logical
    // lifetime. An AppKit child instead follows its parent in position, order
    // and Spaces, which is the wrong ownership for an Editor Window.
    if let Some(parent) = window.parentWindow() {
        parent.removeChildWindow(window);
    }
    window.setLevel(NSNormalWindowLevel);
    // AppKit's Default behaviour infers an animation from the window's apparent
    // type. Both presentations are ordinary documents, so state it: the reveal
    // of a torn-off Editor Window and the departure of an emptied one are the
    // same system zoom and fade every other Mac document window gets (ADR-0125).
    window.setAnimationBehavior(NSWindowAnimationBehavior::DocumentWindow);
    window.setMovable(true);
    window.setHidesOnDeactivate(false);
    window.setCanHide(true);
    window.setExcludedFromWindowsMenu(false);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::Managed
            | NSWindowCollectionBehavior::ParticipatesInCycle
            | NSWindowCollectionBehavior::FullScreenPrimary
            | NSWindowCollectionBehavior::FullScreenAllowsTiling,
    );
    // VS Code opts into native tabs only for an explicit nativeTabs setting.
    // Prisena's tabs belong to its Workspace; macOS must not merge the native
    // presentation windows according to the global "Prefer tabs" preference.
    NSWindow::setAllowsAutomaticWindowTabbing(false, window.mtm());
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
}

/// A bounded spare has no Tab yet. It must not take part in macOS window
/// selection until the Workspace has committed the retained Tab projection.
pub(crate) fn prepare_hidden_editor_window(window: &NSWindow) {
    window.setExcludedFromWindowsMenu(true);
    window.setCollectionBehavior(
        (window.collectionBehavior() & !NSWindowCollectionBehavior::ParticipatesInCycle)
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}
