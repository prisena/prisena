//! A Tab drag ends where the reader let go, never back at the Tab it left.
//!
//! WebKit runs a Tab drag as an `NSDraggingSession` whose
//! `animatesToStartingPositionsOnCancelOrFail` defaults to true. A release that
//! no drop target accepted therefore slides the drag image back to the source
//! Tab first, and only afterwards delivers
//! `draggingSession:endedAtPoint:operation:`, from which WebKit fires
//! `dragend`. Prisena's whole release path begins at `dragend`, so the Editor
//! Window would appear only once the ghost had already flown home.
//!
//! `WebViewImpl::startDrag` begins that session on the WKWebView itself, with
//! the WKWebView as its source. The shell therefore adds five drag-source
//! methods to the class of the live instance — Wry's subclass, not `WKWebView`
//! — and every one of them decides the same way: a drag whose pasteboard
//! declares none of AppKit's content types is released in place, and one that
//! carries content keeps AppKit's default. At the two begin overrides WebKit's
//! pasteboard still holds only the placeholder item it hands the dragging-item
//! initializer, so every drag WebKit starts decides "in place" there;
//! `draggingSession:movedToPoint:` runs after WebKit has restored the real
//! types and is what hands a content drag its slide-back back. Whichever moment
//! AppKit samples the flag, a Tab is released where the reader let go and
//! `dragend` follows at once (ADR-0125).
//!
//! The shipping WebKit reaches none of those four for an ordinary page drag.
//! `WebViewImpl::startDrag` begins a session with items only for a promised
//! attachment; every other drag writes `WebDummyPboardType` to the drag
//! pasteboard and calls the deprecated
//! `dragImage:at:offset:event:pasteboard:source:slideBack:` with `YES`. That
//! `NSView` method takes the slide-back as a plain argument and AppKit never
//! asks the source about it, so the fifth added method is the only place a Tab
//! drag on this system can be released in place: it forwards every argument
//! unchanged except the slide-back, which becomes false unless the supplied
//! pasteboard advertises content. A caller's own false is never turned into
//! true.
//!
//! The geometry gate the earlier passes used is withdrawn. During a drag
//! AppKit's own drag-image window is an application window under the pointer,
//! so "the release point lies inside one of our windows" is not a fact this
//! code can read.

use std::ffi::{CStr, CString};
use std::sync::Once;
use std::sync::atomic::{AtomicU8, Ordering};

use objc2::encode::Encode;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSDraggingSession, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeHTML,
    NSPasteboardTypePNG, NSPasteboardTypeRTF, NSPasteboardTypeString, NSPasteboardTypeTIFF,
    NSPasteboardTypeURL,
};
use objc2_foundation::{NSPoint, NSSize};
use tauri::{Runtime, WebviewWindow};

static INSTALLED: Once = Once::new();

/// What `draggingSession:movedToPoint:` last reported: 0 before a session has
/// decided anything, 1 for a ghost released in place and 2 for AppKit's
/// slide-back. AppKit reports every mouse move, so only a change is a line
/// worth printing; the three start-time hooks clear it, which makes the first
/// move of each session report again.
static TRACED_MOVE: AtomicU8 = AtomicU8::new(0);

/// One of the two drag-source callbacks: a session and a screen point.
type SessionImplementation =
    unsafe extern "C-unwind" fn(&AnyObject, Sel, &NSDraggingSession, NSPoint);

/// One of the two session-begin overrides: three objects in, the session out.
/// Raw pointers throughout, so nothing here owns, retains or releases what
/// AppKit hands over or returns.
type BeginImplementation = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    *mut AnyObject,
    *mut AnyObject,
    *mut AnyObject,
) -> *mut AnyObject;

/// The legacy `NSView` entry the shipping WebKit begins an ordinary page drag
/// with: the drag image and where it hangs, the mouse-down event, the drag
/// pasteboard, the source, and the slide-back as a plain argument. Raw pointers
/// again, so nothing here owns what AppKit is handed — the pasteboard is
/// borrowed from its pointer where the rule needs to read it.
type DragImageImplementation = unsafe extern "C-unwind" fn(
    &AnyObject,
    Sel,
    *mut AnyObject,
    NSPoint,
    NSSize,
    *mut AnyObject,
    *mut AnyObject,
    *mut AnyObject,
    Bool,
);

/// One line per hook, printed only by a debug build whose environment carries
/// `PRISENA_TRACE_TEAR_OFF` at the moment of the call, so a bundle started from
/// a terminal shows exactly which hooks a real gesture reached. A release build
/// compiles the body away and the variable does nothing there; the line is
/// built lazily, so an untraced run formats nothing (ADR-0125).
pub(crate) fn trace_tear_off(line: impl FnOnce() -> String) {
    #[cfg(not(debug_assertions))]
    let _ = line;
    #[cfg(debug_assertions)]
    if std::env::var_os("PRISENA_TRACE_TEAR_OFF").is_some() {
        eprintln!("prisena tear-off: {}", line());
    }
}

// The three items below report a *Window* event rather than a drag-source
// callback, so the two drag harnesses that include this file reach none of
// them. They are allowed to be dead there and nowhere else, which is how the
// drag hooks themselves stay covered by those harnesses.

/// How often at most one Window's movement is reported. AppKit delivers a
/// `Moved` event for every step of a drag, so a single gesture would otherwise
/// fill the terminal the trace is being read in.
#[cfg_attr(test, allow(dead_code))]
#[cfg(debug_assertions)]
const MOVED_TRACE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

/// When each Window last had a movement line printed. Keyed by native label, so
/// two Windows moved in turn each report; debug-only, like the trace itself.
#[cfg_attr(test, allow(dead_code))]
#[cfg(debug_assertions)]
static TRACED_MOVES: std::sync::LazyLock<
    std::sync::Mutex<std::collections::BTreeMap<String, std::time::Instant>>,
> = std::sync::LazyLock::new(std::sync::Mutex::default);

/// One line for a native `Moved` event on an Editor Window, in the same
/// debug-only, environment-gated form as the drag hooks above. ADR-0126 gives
/// the child the Workspace window's fused chrome and the one permission its
/// drag region invokes; this is how a bundle started from a terminal shows
/// whether that gesture reaches AppKit at all.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn trace_editor_window_moved(label: &str, position: tauri::PhysicalPosition<i32>) {
    #[cfg(not(debug_assertions))]
    let _ = (label, position);
    #[cfg(debug_assertions)]
    {
        if std::env::var_os("PRISENA_TRACE_TEAR_OFF").is_none() {
            return;
        }
        let now = std::time::Instant::now();
        let Ok(mut reported) = TRACED_MOVES.lock() else {
            return;
        };
        if reported
            .get(label)
            .is_some_and(|last| now.duration_since(*last) < MOVED_TRACE_INTERVAL)
        {
            return;
        }
        reported.insert(label.to_owned(), now);
        drop(reported);
        trace_tear_off(|| format!("moved {label} to ({}, {})", position.x, position.y));
    }
}

/// The added move method. `screen_point` no longer decides anything: what a
/// session carries is the rule, and it is re-read on every move because WebKit
/// restores its own pasteboard types only after the session has begun.
unsafe extern "C-unwind" fn dragging_session_moved_to_point(
    this: &AnyObject,
    command: Sel,
    session: &NSDraggingSession,
    screen_point: NSPoint,
) {
    if let Some(superclass) = forwarding_superclass(this, command)
        && superclass.instance_method(command).is_some()
    {
        // Safety: this method was added to a subclass of the forwarding class,
        // so `this` is one of its instances, and the forwarded signature is the
        // one AppKit declares for the selector. A future macOS may implement
        // it; whatever it does with the move stays in place.
        unsafe {
            let _: () = msg_send![
                super(this, superclass),
                draggingSession: session,
                movedToPoint: screen_point,
            ];
        }
    }
    let carries_content = session_carries_content(session);
    session.setAnimatesToStartingPositionsOnCancelOrFail(carries_content);
    let reported = u8::from(carries_content) + 1;
    if TRACED_MOVE.swap(reported, Ordering::Relaxed) != reported {
        trace_tear_off(|| describe(command, session, carries_content));
    }
}

/// The added method AppKit calls once, as the session starts. `screen_point`
/// is unused: where a session is going does not decide the slide-back, and what
/// it carries is fixed until WebKit restores its own types a moment later.
unsafe extern "C-unwind" fn dragging_session_will_begin_at_point(
    this: &AnyObject,
    command: Sel,
    session: &NSDraggingSession,
    screen_point: NSPoint,
) {
    if let Some(superclass) = forwarding_superclass(this, command)
        && superclass.instance_method(command).is_some()
    {
        // Safety: as above — an instance of a subclass of the forwarding class,
        // and the signature AppKit declares for this selector.
        unsafe {
            let _: () = msg_send![
                super(this, superclass),
                draggingSession: session,
                willBeginAtPoint: screen_point,
            ];
        }
    }
    release_in_place_unless_it_carries_content(command, session);
}

/// The added override of the session WebKit begins for an ordinary page drag.
unsafe extern "C-unwind" fn begin_dragging_session_with_items_event_source(
    this: &AnyObject,
    command: Sel,
    items: *mut AnyObject,
    event: *mut AnyObject,
    source: *mut AnyObject,
) -> *mut AnyObject {
    let Some(superclass) = forwarding_superclass(this, command) else {
        return std::ptr::null_mut();
    };
    if superclass.instance_method(command).is_none() {
        return std::ptr::null_mut();
    }
    // Safety: the forwarding class declares this selector with exactly these
    // three object arguments and an `NSDraggingSession` result. The arguments
    // are handed straight through and the +0 session AppKit returns is passed
    // straight back, so nothing here owns either side.
    let session: *mut AnyObject = unsafe {
        msg_send![
            super(this, superclass),
            beginDraggingSessionWithItems: items,
            event: event,
            source: source,
        ]
    };
    decide_started_session(command, session);
    session
}

/// The same override for the gesture-driven variant WebKit uses where AppKit
/// has gesture support. An `NSView` that does not declare it is never asked for
/// it by WebKit either, so the added method returns nil rather than forwarding
/// a selector its superclass has no implementation for.
unsafe extern "C-unwind" fn begin_dragging_session_with_items_gesture_source(
    this: &AnyObject,
    command: Sel,
    items: *mut AnyObject,
    gesture: *mut AnyObject,
    source: *mut AnyObject,
) -> *mut AnyObject {
    let Some(superclass) = forwarding_superclass(this, command) else {
        return std::ptr::null_mut();
    };
    if superclass.instance_method(command).is_none() {
        return std::ptr::null_mut();
    }
    // Safety: as above, with the gesture recognizer in the event's place.
    let session: *mut AnyObject = unsafe {
        msg_send![
            super(this, superclass),
            beginDraggingSessionWithItems: items,
            gesture: gesture,
            source: source,
        ]
    };
    decide_started_session(command, session);
    session
}

/// The added override of the legacy entry the shipping WebKit begins every
/// ordinary page drag with. The slide-back is an argument of this method rather
/// than something AppKit asks the source for, so it is decided here and nowhere
/// else: false unless the supplied pasteboard advertises content, and never a
/// caller's false turned into true. Everything else is handed on untouched.
///
/// The forward runs AppKit's own drag loop until the reader lets go, so the
/// decision and its trace are made before it rather than after, unlike the four
/// session hooks, which forward first.
#[allow(clippy::too_many_arguments)]
unsafe extern "C-unwind" fn drag_image_at_offset_event_pasteboard_source_slide_back(
    this: &AnyObject,
    command: Sel,
    image: *mut AnyObject,
    view_location: NSPoint,
    initial_offset: NSSize,
    event: *mut AnyObject,
    pasteboard: *mut AnyObject,
    source: *mut AnyObject,
    slide_back: Bool,
) {
    let Some(superclass) = forwarding_superclass(this, command) else {
        return;
    };
    if superclass.instance_method(command).is_none() {
        return;
    }
    // Safety: WebKit passes its own retained drag pasteboard, which outlives
    // this call, and the borrow does not escape it. A nil pasteboard is not a
    // case WebKit produces; it declares nothing, which is not content.
    let carried = unsafe { pasteboard.cast::<NSPasteboard>().as_ref() };
    let slide = slide_back.as_bool() && carried.is_some_and(pasteboard_carries_content);
    // A drag is starting: let the first move of its session report again.
    TRACED_MOVE.store(0, Ordering::Relaxed);
    trace_tear_off(|| {
        let types = carried.map(advertised_types).unwrap_or_default().join(", ");
        format!("{command} types=[{types}] slideBack={slide}")
    });
    // Safety: this method was added to a subclass of the forwarding class, so
    // `this` is one of its instances, and the forwarded signature is the one
    // `NSView` declares for the selector. Every argument goes straight through;
    // only the slide-back was decided.
    unsafe {
        let _: () = msg_send![
            super(this, superclass),
            dragImage: image,
            at: view_location,
            offset: initial_offset,
            event: event,
            pasteboard: pasteboard,
            source: source,
            slideBack: slide,
        ];
    }
}

/// Decide for the session one of the begin overrides just started, if it
/// started one at all. A refused begin returns nil and WebKit cancels the drag.
fn decide_started_session(command: Sel, session: *mut AnyObject) {
    if session.is_null() {
        return;
    }
    // Safety: `beginDraggingSessionWithItems:…` returns an autoreleased
    // `NSDraggingSession` that outlives this call; the borrow does not escape
    // it and nothing here retains or releases the session.
    let session: &NSDraggingSession = unsafe { &*session.cast() };
    release_in_place_unless_it_carries_content(command, session);
}

/// The one rule, stated at the start of a session. A drag carrying content
/// keeps AppKit's slide-back; every other drag — which is every drag WebKit
/// begins, because its pasteboard still holds only the placeholder here — is
/// released where the reader let go.
fn release_in_place_unless_it_carries_content(command: Sel, session: &NSDraggingSession) {
    let carries_content = session_carries_content(session);
    if !carries_content {
        session.setAnimatesToStartingPositionsOnCancelOrFail(false);
    }
    // A session is starting: let its first move report its decision again.
    TRACED_MOVE.store(0, Ordering::Relaxed);
    trace_tear_off(|| describe(command, session, carries_content));
}

/// One trace line: which hook ran, what the pasteboard declares at that moment,
/// and what was decided from it.
fn describe(command: Sel, session: &NSDraggingSession, carries_content: bool) -> String {
    let types = advertised_types(&session.draggingPasteboard()).join(", ");
    format!("{command} types=[{types}] animatesToStartingPositions={carries_content}")
}

/// What a session carries, read from the pasteboard it drags. Neither
/// `NSDraggingSession` nor `NSPasteboard` is main-thread-only, and AppKit
/// delivers drag-source callbacks on the main thread anyway, so no marker is
/// taken here.
fn session_carries_content(session: &NSDraggingSession) -> bool {
    pasteboard_carries_content(&session.draggingPasteboard())
}

/// AppKit's own drag content types, against one pasteboard. The four session
/// hooks reach this through the session they are given; the legacy entry is
/// handed the pasteboard itself.
fn pasteboard_carries_content(pasteboard: &NSPasteboard) -> bool {
    // Safety: the framework's pasteboard type constants are immutable for the
    // lifetime of the process.
    let content = unsafe {
        [
            NSPasteboardTypeFileURL,
            NSPasteboardTypeString,
            NSPasteboardTypeURL,
            NSPasteboardTypeHTML,
            NSPasteboardTypeRTF,
            NSPasteboardTypeTIFF,
            NSPasteboardTypePNG,
        ]
    };
    let content: Vec<String> = content.iter().map(|value| value.to_string()).collect();
    advertises_content(
        advertised_types(pasteboard),
        &content.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

/// What a pasteboard says it holds. An empty declaration is not content.
fn advertised_types(pasteboard: &NSPasteboard) -> Vec<String> {
    pasteboard
        .types()
        .map(|types| types.iter().map(|value| value.to_string()).collect())
        .unwrap_or_default()
}

/// Whether a dragging session carries something AppKit itself knows how to
/// drop. Pure, so the rule that decides the slide-back can be read and tested
/// without a session, a pasteboard or a gesture.
pub(crate) fn advertises_content(advertised: Vec<String>, content: &[&str]) -> bool {
    advertised
        .iter()
        .any(|offered| content.contains(&offered.as_str()))
}

/// Where an added method forwards: the superclass of the class it was added to,
/// which is what `super` compiles to for a method defined there. That class is
/// found by walking up from the receiver's own class to the deepest one that
/// declares `selector` itself instead of inheriting it — the runtime answers an
/// inherited lookup with the very same `Method`, so the two differ exactly
/// where an implementation is declared. Whatever is executing this code is that
/// deepest declaration, so the walk finds the class this module installed on:
/// under a runtime subclass, which KVO mints, as well as in the dispatch
/// harness, whose own installed class has a recorder for a superclass.
fn forwarding_superclass(this: &AnyObject, selector: Sel) -> Option<&AnyClass> {
    let mut class = this.class();
    loop {
        let superclass = class.superclass()?;
        let declared = class.instance_method(selector)?;
        if !superclass
            .instance_method(selector)
            .is_some_and(|inherited| std::ptr::eq(declared, inherited))
        {
            return Some(superclass);
        }
        class = superclass;
    }
}

/// The added implementations as the runtime stores them. Both signatures are
/// stated beside the encoding where the methods are added, and every call back
/// through one of these pointers goes through that declared signature.
fn erase_session(implementation: SessionImplementation) -> Imp {
    // Safety: `Imp` is the runtime's untyped function pointer; the encoding
    // added with it describes exactly this signature.
    unsafe { std::mem::transmute::<SessionImplementation, Imp>(implementation) }
}

fn erase_begin(implementation: BeginImplementation) -> Imp {
    // Safety: as above, for the three-object begin signature.
    unsafe { std::mem::transmute::<BeginImplementation, Imp>(implementation) }
}

fn erase_drag_image(implementation: DragImageImplementation) -> Imp {
    // Safety: as above, for the legacy image-drag signature.
    unsafe { std::mem::transmute::<DragImageImplementation, Imp>(implementation) }
}

/// Add one drag-source method. The implementation must have the signature
/// AppKit calls `selector` with, which is also the one `types` describes, and
/// `class` must be live and owned on the main thread by whoever installs it.
fn add_drag_method(class: &AnyClass, selector: Sel, implementation: Imp, types: &CStr) -> bool {
    // Safety: each implementation installed below is erased from a signature
    // that matches both the selector AppKit declares and the encoding stated
    // beside it.
    unsafe {
        objc2::ffi::class_addMethod(
            (class as *const AnyClass).cast_mut(),
            selector,
            implementation,
            types.as_ptr(),
        )
    }
    .as_bool()
}

/// Add all five drag-source methods to one live class. `class_addMethod`
/// refuses a class that already declares a selector, so this can neither
/// replace an implementation nor install a second one, and it answers true only
/// when every one of the five was added.
pub(crate) fn add_drag_source_methods(class: &AnyClass) -> bool {
    // The session callbacks take one object and one point and return nothing;
    // the begin overrides take three objects and return the session; the legacy
    // entry takes an image, a point, a size, three more objects and the
    // slide-back, and returns nothing.
    let session_types = CString::new(format!("v@:@{}", NSPoint::ENCODING))
        .expect("the method type encoding contains no interior nul");
    let drag_image_types = CString::new(format!(
        "v@:@{}{}@@@{}",
        NSPoint::ENCODING,
        NSSize::ENCODING,
        Bool::ENCODING
    ))
    .expect("the method type encoding contains no interior nul");
    let moved = add_drag_method(
        class,
        sel!(draggingSession:movedToPoint:),
        erase_session(dragging_session_moved_to_point),
        &session_types,
    );
    let began = add_drag_method(
        class,
        sel!(draggingSession:willBeginAtPoint:),
        erase_session(dragging_session_will_begin_at_point),
        &session_types,
    );
    let with_event = add_drag_method(
        class,
        sel!(beginDraggingSessionWithItems:event:source:),
        erase_begin(begin_dragging_session_with_items_event_source),
        c"@@:@@@",
    );
    let with_gesture = add_drag_method(
        class,
        sel!(beginDraggingSessionWithItems:gesture:source:),
        erase_begin(begin_dragging_session_with_items_gesture_source),
        c"@@:@@@",
    );
    let dragged_image = add_drag_method(
        class,
        sel!(dragImage:at:offset:event:pasteboard:source:slideBack:),
        erase_drag_image(drag_image_at_offset_event_pasteboard_source_slide_back),
        &drag_image_types,
    );
    moved && began && with_event && with_gesture && dragged_image
}

/// Add the methods to the class of the actual WKWebView instance — Wry's live
/// subclass, not `WKWebView` itself — once per process.
pub(crate) fn install_on_class(class: &AnyClass) -> bool {
    let mut added = false;
    INSTALLED.call_once(|| added = add_drag_source_methods(class));
    added
}

/// Install from the Workspace owner's WebView. Tauri runs this callback on the
/// AppKit main thread; the mock runtime never runs it at all.
pub(crate) fn install<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.with_webview(|webview| {
        if MainThreadMarker::new().is_none() {
            return;
        }
        // Safety: Tauri owns this live WKWebView for the duration of the
        // callback and hands it over on the AppKit main thread.
        let object = unsafe { &*webview.inner().cast::<AnyObject>() };
        install_on_class(object.class());
    });
}

// Everything this module tests lives inside the test function: the two drag
// harnesses include this file with `cfg(test)` set but without a test harness,
// which strips `#[test]` items and would leave anything beside them unused.
#[cfg(test)]
mod tests {
    /// S1's rule, read without a session, a pasteboard or a gesture.
    #[test]
    fn only_a_drag_carrying_an_appkit_content_type_keeps_the_slide_back() {
        // AppKit's own names, as `NSPasteboard` declares them.
        let content = [
            "public.file-url",
            "public.utf8-plain-text",
            "public.url",
            "public.html",
            "public.rtf",
            "public.tiff",
            "public.png",
        ];
        let advertised = |types: &[&str]| {
            types
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        };
        // What WebKit puts on the pasteboard for a Tab's own data transfer.
        assert!(!super::advertises_content(
            advertised(&[
                "com.apple.WebKit.custom-pasteboard-data",
                "application/x-prisena-workspace-tab",
            ]),
            &content,
        ));
        // What it puts there while a session begins: the placeholder item the
        // dragging-item initializer needs, before WebKit restores its types.
        assert!(!super::advertises_content(
            advertised(&["public.data"]),
            &content
        ));
        // What it writes immediately before the legacy `dragImage:…` entry.
        assert!(!super::advertises_content(
            advertised(&[
                "com.apple.WebKit.custom-pasteboard-data",
                "Apple WebKit dummy pasteboard type",
            ]),
            &content,
        ));
        assert!(!super::advertises_content(advertised(&[]), &content));
        for offered in content {
            assert!(
                super::advertises_content(
                    advertised(&["com.apple.WebKit.custom-pasteboard-data", offered]),
                    &content,
                ),
                "{offered} is one of AppKit's content types"
            );
        }
    }
}
