//! AppKit presentation of an Editor Window, independent of retained evidence.

use block2::RcBlock;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSEvent, NSScreen, NSWindow,
    NSWindowAnimationBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// How far the web document's own top edge sits below the Window's top edge.
///
/// A Window with a visible AppKit title bar puts its document under that band,
/// so this is the title height; a fused Window — ADR-0126's Editor Window, and
/// the Workspace owner before it — spans its content view over the whole frame,
/// so its document starts at the frame's top and this is zero. Measured from the
/// content view rather than from `contentLayoutRect`, which still subtracts
/// AppKit's title band for a full-size content view and would therefore lift a
/// fused Window by a band its document does not have.
pub(crate) fn document_top_offset(window: &NSWindow) -> f64 {
    match window.contentView() {
        Some(content) => window.frame().size.height - content.frame().size.height,
        None => 0.0,
    }
}

/// Where inside an Editor Window's document its first Tab sits, measured in the
/// Browser Mock Editor Window on 2026-09-11 at two window sizes:
/// `document.querySelector('[data-workspace-tab]').getBoundingClientRect()`
/// reported `{ x: 9, y: 40 }` at both 1080x665 and 760x520. The left offset is
/// the Workbench shell's 4-point left padding, the editor host's 1-point
/// border and the Tab strip's 4-point left padding; the top offset is the
/// 35-point HTML title row (`--titlebar-height`), that same 1-point border and
/// the Tab list's 4-point top padding. That last padding is below the Tab as
/// well as above it, and is what closes the band the released Tab occupies.
pub(crate) const STRIP_LEFT: f64 = 9.0;
pub(crate) const STRIP_TOP: f64 = 40.0;
pub(crate) const STRIP_BOTTOM: f64 = 4.0;

/// How long the released Tab takes to become its window. Short enough to read
/// as one continuous movement from the ghost, and AppKit's own default timing
/// curve carries it: a custom one would need `CAMediaTimingFunction`, which is
/// a dependency this shell does not otherwise have (ADR-0125).
const REVEAL_GROWTH_SECONDS: f64 = 0.18;

/// Where the reader took hold of the dragged Tab, and how big that Tab was:
/// CSS pixels right and down from the Tab element's top-left corner, the same
/// offset the drag image hangs from, plus the element's own measured size. Not
/// AppKit points: the offset's Y grows downward (ADR-0125).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TabGrabOffset {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// Prepare an independent native presentation for a logically owned Window.
/// All coordinates here are AppKit points (bottom-left origin), never WebKit
/// `screenX` or Tauri's monitor-scaled physical positions.
pub(crate) fn prepare_editor_window_presentation(
    owner: &NSWindow,
    child: &NSWindow,
    pointer: Option<NSPoint>,
    tab_offset: Option<TabGrabOffset>,
    visible_frame: NSRect,
) {
    crate::native_window_management::prepare_independent_window(child);
    let frame = child.frame();
    let top_left = match pointer {
        Some(pointer) => {
            // The document's top is followed by the HTML title row and then the
            // Tab strip, so the window's own top edge is that much higher than
            // the Tab — the whole distance for a fused Window, and one title
            // band more for a Window that still has one. With a grab point the
            // released ghost decides where the Tab lands; without one — the Tab
            // menu, or the Browser Mock — the pointer keeps landing 17 points
            // into the strip.
            let document_top = document_top_offset(child);
            match tab_offset {
                Some(grab) => NSPoint::new(
                    pointer.x - grab.x - STRIP_LEFT,
                    pointer.y + grab.y + STRIP_TOP + document_top,
                ),
                None => NSPoint::new(pointer.x - 80.0, pointer.y + document_top + 52.0),
            }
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

/// The frame a torn-off Editor Window grows *from*: the same top-left as the
/// prepared frame, and just the band the released Tab occupied — the Tab strip's
/// left padding on either side of the Tab, and whatever sits above the document
/// plus the HTML title row, with the Tab list's own padding below. Never larger
/// than the prepared frame in either dimension, so a window whose final size is
/// already tiny simply does not grow. Pure, so the arithmetic can be read and
/// tested without a window (ADR-0125).
pub(crate) fn tab_band_start_frame(
    frame: NSRect,
    grab: TabGrabOffset,
    document_top: f64,
) -> NSRect {
    let width = (STRIP_LEFT + grab.width + STRIP_LEFT).min(frame.size.width);
    let height = (document_top + STRIP_TOP + grab.height + STRIP_BOTTOM).min(frame.size.height);
    NSRect::new(
        NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height - height),
        NSSize::new(width, height),
    )
}

/// Put the prepared Window at the band its Tab was released in, ready to be
/// ordered front there. AppKit's own document-window materialisation would
/// fight the growth that follows, so it is suspended until the growth ends.
/// A programmatic frame is not subject to the Window's minimum size, which is
/// what a reader's own resize is bounded by; the window harness proves that on
/// a real Window whose minimum is larger than the band.
pub(crate) fn begin_editor_window_growth(child: &NSWindow, start: NSRect) {
    child.setAnimationBehavior(NSWindowAnimationBehavior::None);
    child.setFrame_display(start, false);
}

/// Grow the ordered-front Window from that band into its prepared frame, and
/// let it leave the way every document window does once it has arrived.
pub(crate) fn finish_editor_window_growth(child: &NSWindow, frame: NSRect) {
    let animated = child.retain();
    let settled = child.retain();
    let changes = RcBlock::new(move |context: std::ptr::NonNull<NSAnimationContext>| {
        // Safety: AppKit hands the grouping context to this block on the main
        // thread and keeps it alive for the duration of the call.
        unsafe { context.as_ref() }.setDuration(REVEAL_GROWTH_SECONDS);
        animated.animator().setFrame_display(frame, true);
    });
    let completion = RcBlock::new(move || {
        settled.setAnimationBehavior(NSWindowAnimationBehavior::DocumentWindow);
    });
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&completion));
}

/// The plain reveal, used when the Window could not be ordered front at the
/// band: the prepared frame at once, and no suspended animation left behind.
pub(crate) fn cancel_editor_window_growth(child: &NSWindow, frame: NSRect) {
    child.setFrame_display(frame, false);
    child.setAnimationBehavior(NSWindowAnimationBehavior::DocumentWindow);
}

pub(crate) fn native_pointer() -> NSPoint {
    NSEvent::mouseLocation()
}

/// Whether a release at this AppKit screen point lands on one of these window
/// frames: the rule `get_workspace_window_geometry` projects for the host,
/// which is the one that decides inside-versus-outside. ADR-0125's third pass
/// withdrew the native slide-back's geometry gate — during a drag AppKit's own
/// drag-image window is an application window under the pointer — so nothing in
/// the shell reads this any more. It stays because the projection it describes
/// is still what the host applies to real prepared frames, which the window
/// harness and the release-rule unit test both exercise.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn point_within_any_frame(
    frames: impl IntoIterator<Item = NSRect>,
    point: NSPoint,
) -> bool {
    frames.into_iter().any(|frame| {
        point.x >= frame.origin.x
            && point.x <= frame.origin.x + frame.size.width
            && point.y >= frame.origin.y
            && point.y <= frame.origin.y + frame.size.height
    })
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
