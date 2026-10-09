//! macOS window management policy shared by Workspace and Editor Windows.
//!
//! Workspace ownership is an application relationship. AppKit must see each
//! presentation as an ordinary top-level window, like VS Code's auxiliary
//! BrowserWindows, so moving, minimizing or arranging one never moves another.

use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSNormalWindowLevel, NSScreen, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowTabbingMode,
};
use objc2_foundation::{NSRect, NSString};

/// The one Workspace window whose frame is kept across launches (ADR-0173):
/// the window the application creates at startup (ADR-0122).
pub(crate) const REMEMBERED_FRAME_WINDOW_LABEL: &str = "main";
/// AppKit's defaults key is `NSWindow Frame <name>`.
const FRAME_AUTOSAVE_NAME: &str = "PrisenaWorkspaceWindow";
/// How much of a restored frame must remain on some screen's visible area for
/// the reader to reach its title bar; anything less recentres the window.
const MINIMUM_VISIBLE_WIDTH: f64 = 120.0;
const MINIMUM_VISIBLE_HEIGHT: f64 = 40.0;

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

/// Reopen the window where the reader left it and keep its frame from now on.
///
/// AppKit owns the record: `setFrameUsingName:` applies the saved frame within
/// the window's size limits, and `setFrameAutosaveName:` rewrites it in the
/// application's defaults whenever the window moves or resizes. Only one window
/// can hold a name, so further Workspace windows open at the default frame. A
/// saved frame stranded on a screen that is no longer attached is recentred.
/// Called before the window first draws, so a restored frame never jumps.
pub(crate) fn remember_window_frame(window: &NSWindow) {
    let name = NSString::from_str(FRAME_AUTOSAVE_NAME);
    if window.setFrameUsingName(&name) && !frame_is_reachable(window) {
        window.center();
    }
    let _ = window.setFrameAutosaveName(&name);
}

fn frame_is_reachable(window: &NSWindow) -> bool {
    let frame = window.frame();
    NSScreen::screens(window.mtm())
        .iter()
        .any(|screen| visible_overlap(frame, screen.visibleFrame()))
}

fn visible_overlap(frame: NSRect, visible: NSRect) -> bool {
    let width = (frame.origin.x + frame.size.width).min(visible.origin.x + visible.size.width)
        - frame.origin.x.max(visible.origin.x);
    let height = (frame.origin.y + frame.size.height).min(visible.origin.y + visible.size.height)
        - frame.origin.y.max(visible.origin.y);
    width >= MINIMUM_VISIBLE_WIDTH && height >= MINIMUM_VISIBLE_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    #[test]
    fn a_frame_is_reachable_only_while_enough_of_it_is_on_screen() {
        let screen = rect(0.0, 0.0, 1512.0, 944.0);
        assert!(visible_overlap(rect(100.0, 100.0, 1440.0, 920.0), screen));
        assert!(visible_overlap(rect(1392.0, 0.0, 1440.0, 920.0), screen));
        assert!(!visible_overlap(rect(1400.0, 0.0, 1440.0, 920.0), screen));
        assert!(!visible_overlap(
            rect(-3000.0, 200.0, 1440.0, 920.0),
            screen
        ));
        assert!(!visible_overlap(rect(100.0, 910.0, 1440.0, 920.0), screen));
    }
}
