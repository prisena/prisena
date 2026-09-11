//! Main-thread native dispatch regression, not a physical mouse gesture test.
//! It sends an in-memory drag descriptor to the real Wry WKWebView subclass
//! and spies at its WebKit superclass boundary. No input event is posted and
//! no user's pasteboard, source, session or visible window is touched.

#[cfg(target_os = "macos")]
#[path = "../src/workspace_webview.rs"]
mod workspace_webview;

// Shared with the production build and the window-configuration harness. This
// binary exercises only the drag-source reveal path through them, so the rest
// of each file is deliberately unused here.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../src/native_window_management.rs"]
mod native_window_management;

#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../src/editor_window_presentation.rs"]
mod editor_window_presentation;

#[cfg(target_os = "macos")]
#[path = "../src/native_tab_drag_reveal.rs"]
mod native_tab_drag_reveal;

#[cfg(target_os = "macos")]
mod native {
    use std::cell::{Cell, RefCell};
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    use objc2::{
        ClassType, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Imp, Method, NSObject, Sel},
        sel,
    };
    use objc2_app_kit::{
        NSBackingStoreType, NSDragOperation, NSPasteboard, NSPasteboardTypeString, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
    use objc2_web_kit::WKWebView;
    use tauri::{WebviewUrl, WebviewWindow};

    static ENTERED: AtomicUsize = AtomicUsize::new(0);
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    /// The mock session's one property. AppKit's own default is `true`.
    static ANIMATES: AtomicBool = AtomicBool::new(true);
    static FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    thread_local! {
        /// What the probe session says it carries. Main-thread-only, like every
        /// other object here, so a thread-local holds it rather than a lock.
        static CARRIED: RefCell<Option<Retained<NSPasteboard>>> = const { RefCell::new(None) };
        /// The session the recorder superclass answers a begin with.
        static ANSWERED: RefCell<Option<Retained<SessionProbe>>> = const { RefCell::new(None) };
        /// The three arguments that recorder was handed, by address.
        static SEEN: Cell<(usize, usize, usize)> = const { Cell::new((0, 0, 0)) };
        /// What the legacy recorder was handed, or nothing if it never ran.
        static DRAGGED: Cell<Option<DragImageCall>> = const { Cell::new(None) };
    }

    /// One call of the legacy `dragImage:…slideBack:` entry as its recorder saw
    /// it: the three objects by address, the geometry by value, and the
    /// slide-back the override decided to hand on.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct DragImageCall {
        image: usize,
        at: NSPoint,
        offset: NSSize,
        event: usize,
        pasteboard: usize,
        source: usize,
        slide_back: bool,
    }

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

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct SessionProbe;
        unsafe impl NSObjectProtocol for SessionProbe {}
        impl SessionProbe {
            // The two parts of NSDraggingSession the added methods touch. An
            // in-memory stand-in keeps this a dispatch check: no real drag is
            // started and no source or pointer is involved.
            #[unsafe(method(animatesToStartingPositionsOnCancelOrFail))]
            fn animates(&self) -> Bool {
                Bool::new(ANIMATES.load(Ordering::SeqCst))
            }
            #[unsafe(method(setAnimatesToStartingPositionsOnCancelOrFail:))]
            fn set_animates(&self, value: Bool) {
                ANIMATES.store(value.as_bool(), Ordering::SeqCst);
            }
            #[unsafe(method_id(draggingPasteboard))]
            fn pasteboard(&self) -> Retained<NSPasteboard> {
                CARRIED
                    .with_borrow(|carried| carried.clone())
                    .expect("each check states what its session carries")
            }
        }
    );

    define_class!(
        // What `NSView` is to Wry's class: the superclass the two added begin
        // overrides forward to. It records exactly the three arguments it was
        // handed and answers with the probe, so the override's own decision is
        // read from a session it did not create. No real drag is begun.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct BeginRecorder;
        unsafe impl NSObjectProtocol for BeginRecorder {}
        impl BeginRecorder {
            #[unsafe(method_id(beginDraggingSessionWithItems:event:source:))]
            fn begin_with_event(
                &self,
                items: &AnyObject,
                event: &AnyObject,
                source: &AnyObject,
            ) -> Retained<SessionProbe> {
                record(items, event, source)
            }
            #[unsafe(method_id(beginDraggingSessionWithItems:gesture:source:))]
            fn begin_with_gesture(
                &self,
                items: &AnyObject,
                gesture: &AnyObject,
                source: &AnyObject,
            ) -> Retained<SessionProbe> {
                record(items, gesture, source)
            }
        }
    );

    define_class!(
        // What `NSView` is to Wry's class for the legacy entry — except that
        // `NSView`'s own implementation would begin a real drag from a real
        // view and run AppKit's drag loop, so this stands in its place and only
        // writes down what it was handed. Deriving from `NSObject` is what
        // makes that safe: there is no inherited `dragImage:…` below it.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        struct DragImageRecorder;
        unsafe impl NSObjectProtocol for DragImageRecorder {}
        #[allow(clippy::too_many_arguments)]
        impl DragImageRecorder {
            #[unsafe(method(dragImage:at:offset:event:pasteboard:source:slideBack:))]
            fn drag_image(
                &self,
                image: *mut AnyObject,
                at: NSPoint,
                offset: NSSize,
                event: *mut AnyObject,
                pasteboard: *mut AnyObject,
                source: *mut AnyObject,
                slide_back: Bool,
            ) {
                DRAGGED.with(|dragged| {
                    dragged.set(Some(DragImageCall {
                        image: image.addr(),
                        at,
                        offset,
                        event: event.addr(),
                        pasteboard: pasteboard.addr(),
                        source: source.addr(),
                        slide_back: slide_back.as_bool(),
                    }))
                });
            }
        }
    );

    fn record(items: &AnyObject, middle: &AnyObject, source: &AnyObject) -> Retained<SessionProbe> {
        SEEN.with(|seen| {
            seen.set((
                std::ptr::from_ref(items).addr(),
                std::ptr::from_ref(middle).addr(),
                std::ptr::from_ref(source).addr(),
            ))
        });
        ANSWERED
            .with_borrow(|probe| probe.clone())
            .expect("each begin check states which session its superclass returns")
    }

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

    fn check(condition: bool, description: &str) {
        if condition {
            println!("PASS: {description}");
        } else {
            FAILURES.lock().unwrap().push(description.to_owned());
        }
    }

    /// Move a session carrying exactly `carried` to a point and read back what
    /// it decided. A `true` result keeps AppKit's slide-back; `false` ends the
    /// drag where the reader let go, which is what reveals the Editor Window
    /// there. The session is seeded with the opposite value first, so a method
    /// that never ran cannot be mistaken for one that decided.
    unsafe fn moved_to(
        object: &AnyObject,
        probe: &SessionProbe,
        carried: &NSPasteboard,
        point: NSPoint,
        seed: bool,
    ) -> bool {
        CARRIED.with_borrow_mut(|value| *value = Some(carried.retain()));
        ANIMATES.store(seed, Ordering::SeqCst);
        unsafe {
            let _: () = msg_send![object, draggingSession: probe, movedToPoint: point];
        }
        ANIMATES.load(Ordering::SeqCst)
    }

    /// Begin a session carrying exactly `carried` and read back what it decided.
    /// The point is irrelevant to this method; only the pasteboard is read.
    unsafe fn will_begin(
        object: &AnyObject,
        probe: &SessionProbe,
        carried: &NSPasteboard,
        seed: bool,
    ) -> bool {
        CARRIED.with_borrow_mut(|value| *value = Some(carried.retain()));
        ANIMATES.store(seed, Ordering::SeqCst);
        unsafe {
            let _: () =
                msg_send![object, draggingSession: probe, willBeginAtPoint: NSPoint::new(0.0, 0.0)];
        }
        ANIMATES.load(Ordering::SeqCst)
    }

    /// Send one of the two added begin overrides three fresh objects and read
    /// back both halves of its contract: that its superclass was handed exactly
    /// those objects and its session came back, and what that session decided.
    unsafe fn began(
        object: &AnyObject,
        probe: &SessionProbe,
        carried: &NSPasteboard,
        seed: bool,
        gesture: bool,
    ) -> (bool, bool) {
        CARRIED.with_borrow_mut(|value| *value = Some(carried.retain()));
        ANSWERED.with_borrow_mut(|value| *value = Some(probe.retain()));
        ANIMATES.store(seed, Ordering::SeqCst);
        SEEN.with(|seen| seen.set((0, 0, 0)));
        let items = NSObject::new();
        let middle = NSObject::new();
        let source = NSObject::new();
        let session: *mut AnyObject = unsafe {
            if gesture {
                msg_send![
                    object,
                    beginDraggingSessionWithItems: &*items,
                    gesture: &*middle,
                    source: &*source,
                ]
            } else {
                msg_send![
                    object,
                    beginDraggingSessionWithItems: &*items,
                    event: &*middle,
                    source: &*source,
                ]
            }
        };
        let forwarded = SEEN.with(Cell::get)
            == (
                Retained::as_ptr(&items).addr(),
                Retained::as_ptr(&middle).addr(),
                Retained::as_ptr(&source).addr(),
            )
            && session.addr() == std::ptr::from_ref(probe).addr();
        (forwarded, ANIMATES.load(Ordering::SeqCst))
    }

    /// Send the added legacy override one image drag the way the shipping
    /// WebKit does — a pasteboard it has just written its own types to, and a
    /// requested slide-back — and read back both halves of its contract: that
    /// its superclass was handed everything else unchanged, and what slide-back
    /// it was handed on. A nil image and a nil event are what a recorder can be
    /// given without a window server; neither is read by the rule.
    unsafe fn drag_image(
        object: &AnyObject,
        carried: &NSPasteboard,
        slide_back: bool,
    ) -> (bool, bool) {
        DRAGGED.with(|dragged| dragged.set(None));
        let source = NSObject::new();
        // Four distinct numbers rather than WebKit's own point and `NSZeroSize`:
        // a point and a size that crossed would still arrive here unnoticed.
        let at = NSPoint::new(12.0, 34.0);
        let offset = NSSize::new(56.0, 78.0);
        // Safety: the added override answers this selector, and the recorder
        // superclass it forwards to declares exactly this signature.
        unsafe {
            let _: () = msg_send![
                object,
                dragImage: std::ptr::null_mut::<AnyObject>(),
                at: at,
                offset: offset,
                event: std::ptr::null_mut::<AnyObject>(),
                pasteboard: carried,
                source: &*source,
                slideBack: slide_back,
            ];
        }
        let call = DRAGGED.with(Cell::get);
        let forwarded = call.is_some_and(|call| {
            (
                call.image,
                call.at,
                call.offset,
                call.event,
                call.pasteboard,
                call.source,
            ) == (
                0,
                at,
                offset,
                0,
                std::ptr::from_ref(carried).addr(),
                Retained::as_ptr(&source).addr(),
            )
        });
        (forwarded, call.is_some_and(|call| call.slide_back))
    }

    /// A pasteboard declaring exactly these types and nothing else.
    ///
    /// # Safety
    ///
    /// The declaration takes no owner, so nothing is promised lazily and there
    /// is no owner for AppKit to call back into.
    unsafe fn declaring(types: &[&NSString]) -> Retained<NSPasteboard> {
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        // Safety: the caller's contract — no owner is declared, so AppKit never
        // calls back for a lazily promised type.
        unsafe { pasteboard.declareTypes_owner(&NSArray::from_slice(types), None) };
        pasteboard
    }

    fn reveal(window: &WebviewWindow) {
        super::native_tab_drag_reveal::install(window);
        window
            .with_webview(move |webview| unsafe {
                let mtm = MainThreadMarker::new().expect("native dispatch runs on main thread");
                let object = &*webview.inner().cast::<AnyObject>();
                // WebKit answers several of these five selectors from `NSView`
                // — the legacy `dragImage:…` entry among them — so "the class
                // responds" would prove nothing. What must be true is that the
                // live class answers with an implementation of its own rather
                // than with the one it inherits.
                let overridden = |selector: Sel| {
                    let declared =
                        |class: &AnyClass| class.instance_method(selector).map(std::ptr::from_ref);
                    declared(object.class()) != declared(WKWebView::class())
                };
                for selector in [
                    sel!(draggingSession:movedToPoint:),
                    sel!(draggingSession:willBeginAtPoint:),
                    sel!(beginDraggingSessionWithItems:event:source:),
                    sel!(beginDraggingSessionWithItems:gesture:source:),
                    sel!(dragImage:at:offset:event:pasteboard:source:slideBack:),
                ] {
                    check(
                        overridden(selector),
                        &format!("the live Wry WebView class answers {selector} with its own implementation"),
                    );
                }
                check(
                    !super::native_tab_drag_reveal::install_on_class(object.class()),
                    "a repeated installation adds no second implementation",
                );
                // A visible window of this application, ordered front so
                // NSApplication reports it, plus a point far beyond every one.
                // The decision no longer reads either of them: what the session
                // carries is the whole rule, and during a drag AppKit's own
                // drag-image window is an application window under the pointer.
                let host = NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    NSRect::new(NSPoint::new(220.0, 180.0), NSSize::new(640.0, 420.0)),
                    NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                    NSBackingStoreType::Buffered,
                    false,
                );
                host.setReleasedWhenClosed(false);
                host.orderFrontRegardless();
                let probe: Retained<SessionProbe> = msg_send![SessionProbe::alloc(mtm), init];
                let frame = host.frame();
                let inside = NSPoint::new(
                    frame.origin.x + frame.size.width / 2.0,
                    frame.origin.y + frame.size.height / 2.0,
                );
                let beyond = NSPoint::new(-90_000.0, -90_000.0);
                // What WebKit puts on the pasteboard for a Tab's own transfer,
                // what it puts there while a session begins, and a real content
                // drag.
                let tab = declaring(&[&NSString::from_str("com.apple.WebKit.custom-pasteboard-data")]);
                let placeholder = declaring(&[&NSString::from_str("public.data")]);
                // What it writes immediately before the legacy entry. The
                // spelling is WebKit's own, read from this system's shared
                // cache; only its being a custom type is load-bearing here.
                let dummy = declaring(&[&NSString::from_str("Apple WebKit dummy pasteboard type")]);
                let carried = declaring(&[NSPasteboardTypeString]);
                carried.setString_forType(
                    &NSString::from_str("a dragged word"),
                    NSPasteboardTypeString,
                );
                check(
                    !moved_to(object, &probe, &tab, inside, true),
                    "a Tab's drag is released in place even while the pointer is inside a visible window",
                );
                check(
                    moved_to(object, &probe, &carried, beyond, false),
                    "a content drag keeps AppKit's slide-back even beyond every window",
                );
                // Whichever moment AppKit samples the flag, a Tab drag — which
                // advertises only WebKit's custom data — must end where it was
                // let go, and a drag carrying content must keep its default.
                check(
                    !will_begin(object, &probe, &tab, true),
                    "a session carrying no AppKit content type begins without the slide-back",
                );
                check(
                    will_begin(object, &probe, &carried, true),
                    "a session carrying content keeps AppKit's slide-back",
                );
                begins(&probe, &placeholder, &carried);
                drags(&tab, &dummy, &carried);
                CARRIED.with_borrow_mut(|value| *value = None);
                ANSWERED.with_borrow_mut(|value| *value = None);
                host.close();
            })
            .expect("inspect real native WebView");
    }

    /// The two begin overrides, installed on a class of this test's own whose
    /// superclass records the forward. Wry's live class is not asked to begin a
    /// session: forwarding one there would start a real drag from a real
    /// WebView, which this file exists to avoid.
    fn begins(probe: &SessionProbe, placeholder: &NSPasteboard, carried: &NSPasteboard) {
        // Whether WebKit's gesture path exists here at all decides which of the
        // two overrides a real gesture reaches; both are installed either way.
        println!(
            "NOTE: this system's WKWebView {} beginDraggingSessionWithItems:gesture:source:",
            match WKWebView::class()
                .instance_method(sel!(beginDraggingSessionWithItems:gesture:source:))
            {
                Some(_) => "inherits",
                None => "does not declare",
            }
        );
        let under_test =
            ClassBuilder::new(c"PrisenaTabDragSourceUnderTest", BeginRecorder::class())
                .expect("the test class name is unused in this process")
                .register();
        check(
            super::native_tab_drag_reveal::add_drag_source_methods(under_test),
            "the same five implementations install on a class whose superclass records a begin",
        );
        // Safety: `new` is NSObject's, the class was just registered, and every
        // object here is main-thread-only and stays on this thread.
        let object: Retained<AnyObject> = unsafe { msg_send![under_test, new] };
        for gesture in [false, true] {
            let variant = if gesture { "gesture" } else { "event" };
            // Safety: the added override is what answers the selector, and the
            // recorder superclass it forwards to takes exactly three objects.
            let (forwarded, animates) =
                unsafe { began(&object, probe, placeholder, true, gesture) };
            check(
                forwarded,
                &format!(
                    "the {variant} override hands its superclass the same items, {variant} and source, and returns its session"
                ),
            );
            check(
                !animates,
                &format!(
                    "a session begun with WebKit's placeholder pasteboard is released in place ({variant})"
                ),
            );
            // Safety: as above.
            let (forwarded, animates) = unsafe { began(&object, probe, carried, true, gesture) };
            check(
                forwarded && animates,
                &format!("a session begun with content keeps AppKit's slide-back ({variant})"),
            );
        }
    }

    /// The legacy entry the shipping WebKit begins every ordinary page drag
    /// with, on a class of this test's own whose superclass records the forward
    /// instead of dragging anything. Wry's live class is not asked to drag an
    /// image: forwarding one there would reach `NSView` and start a real drag
    /// from a real WebView, which this file exists to avoid.
    fn drags(tab: &NSPasteboard, dummy: &NSPasteboard, carried: &NSPasteboard) {
        let under_test =
            ClassBuilder::new(c"PrisenaTabDragImageUnderTest", DragImageRecorder::class())
                .expect("the test class name is unused in this process")
                .register();
        check(
            super::native_tab_drag_reveal::add_drag_source_methods(under_test),
            "the same five implementations install on a class whose superclass records the legacy drag",
        );
        // Safety: `new` is NSObject's, the class was just registered, and every
        // object here is main-thread-only and stays on this thread.
        let object: Retained<AnyObject> = unsafe { msg_send![under_test, new] };
        for (what, pasteboard, requested, expected) in [
            ("a Tab's own custom data", tab, true, false),
            ("WebKit's dummy pasteboard type", dummy, true, false),
            ("a pasteboard carrying a string", carried, true, true),
            ("a caller that asked for none", carried, false, false),
        ] {
            // Safety: the added override is what answers the selector, and the
            // recorder superclass it forwards to declares that signature.
            let (forwarded, slide_back) = unsafe { drag_image(&object, pasteboard, requested) };
            check(
                forwarded,
                &format!(
                    "the legacy override hands its superclass the same image, point, offset, event, pasteboard and source ({what})"
                ),
            );
            check(
                forwarded && slide_back == expected,
                &format!("{what} is dragged with slideBack={expected}"),
            );
        }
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
                reveal(&workspace);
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
