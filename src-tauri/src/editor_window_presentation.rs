//! AppKit presentation of an Editor Window, independent of retained evidence.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect};

/// Prepare an independent native presentation for a logically owned Window.
/// All coordinates here are AppKit points (bottom-left origin), never WebKit
/// `screenX` or Tauri's monitor-scaled physical positions.
pub(crate) fn prepare_editor_window_presentation(
    owner: &NSWindow,
    child: &NSWindow,
    pointer: Option<NSPoint>,
    visible_frame: NSRect,
) {
    crate::native_window_management::prepare_independent_window(child);
    let frame = child.frame();
    let top_left = match pointer {
        Some(pointer) => {
            // The visible native title bar is followed by the 35-point HTML
            // toolbar, then the Tab strip. Place the pointer 17 points into it.
            let title_height = frame.size.height - child.contentLayoutRect().size.height;
            NSPoint::new(pointer.x - 80.0, pointer.y + title_height + 52.0)
        }
        None => {
            let owner_frame = owner.frame();
            NSPoint::new(
                owner_frame.origin.x + 80.0,
                owner_frame.origin.y + owner_frame.size.height - 80.0,
            )
        }
    };
    let min_x = visible_frame.origin.x;
    let max_x = (visible_frame.origin.x + visible_frame.size.width - frame.size.width).max(min_x);
    let max_y = visible_frame.origin.y + visible_frame.size.height;
    let min_y = (visible_frame.origin.y + frame.size.height).min(max_y);
    child.setFrameTopLeftPoint(NSPoint::new(
        top_left.x.clamp(min_x, max_x),
        top_left.y.clamp(min_y, max_y),
    ));
}

pub(crate) fn native_pointer() -> NSPoint {
    NSEvent::mouseLocation()
}

/// A fixed desktop origin: the first screen owns the menu bar, whereas
/// `mainScreen` follows the key Window and changes when a child gets focus.
pub(crate) fn desktop_top(main_thread: MainThreadMarker) -> Option<f64> {
    NSScreen::screens(main_thread)
        .firstObject()
        .map(|screen| screen.frame().origin.y + screen.frame().size.height)
}

pub(crate) fn visible_frame_at(main_thread: MainThreadMarker, point: NSPoint) -> Option<NSRect> {
    let screens = NSScreen::screens(main_thread);
    screens
        .iter()
        .find(|screen| {
            let frame = screen.frame();
            point.x >= frame.origin.x
                && point.x < frame.origin.x + frame.size.width
                && point.y >= frame.origin.y
                && point.y < frame.origin.y + frame.size.height
        })
        .or_else(|| screens.firstObject())
        .map(|screen| screen.visibleFrame())
}

/// Frame and pointer projections share logical points even when displays use
/// different scale factors, sit above the primary display, or have negative X.
pub(crate) fn screen_rect(frame: NSRect, desktop_top: f64) -> (f64, f64, f64, f64) {
    (
        frame.origin.x,
        desktop_top - frame.origin.y - frame.size.height,
        frame.size.width,
        frame.size.height,
    )
}
