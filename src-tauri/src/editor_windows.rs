//! Editor Windows: independent native presentations of one Workspace owner's
//! Tabs (ADR-0119, ADR-0125, ADR-0126, ADR-0127).
//!
//! An Editor Window is a WebKit popup the owner's document opens. It owns no
//! Workbench, Root, Session or Job: WebKit routes every `invoke` from the
//! popup through its opener, so a command always arrives from the Workspace
//! owner, and the directory below only records which popups belong to which
//! owner. Nothing here selects a Workbench from a renderer-supplied label.

use crate::workspace_webview::workspace_webview_builder;
use prisena_core::host_api::{
    EditorWindowScreenPoint, EditorWindowTabOffset, FocusWorkspaceWindowRequest, WorkspacePointer,
    WorkspaceWindowEvent, WorkspaceWindowEventKind, WorkspaceWindowGeometry, WorkspaceWindowRect,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
#[cfg(target_os = "macos")]
use tauri::{LogicalPosition, TitleBarStyle};

/// The fixed native label namespace of ADR-0119's Editor Windows. The
/// `editor-window` capability globs on the same prefix, so one string decides
/// both which Windows the popup handler mints and which chrome they may use.
const EDITOR_WINDOW_LABEL_PREFIX: &str = "prisena-editor-";

/// The smallest content size any Prisena window takes, Workspace owner and
/// Editor Window alike: Code-OSS's `WindowMinimumSize` (400x270). The Tool
/// Dock yields Regions as a window narrows, so the Editor keeps its own
/// minimum down to here (ADR-0174).
const WINDOW_MINIMUM_SIZE: (f64, f64) = (400.0, 270.0);

/// Where every Prisena window insets its macOS traffic lights: the close
/// button's left edge on the Activity Bar's icon column, and the 14pt circles
/// centred on the 35-point HTML title row's mid-line, as the app name and the
/// Command Center are.
///
/// tao does not read `y` as the buttons' top. It makes AppKit's title-bar
/// container `button height + y` tall and keeps AppKit's own 9pt offset of the
/// buttons from that container's bottom edge (macOS 26 and later lay 14pt
/// buttons out in a 32pt bar), so a button's top is `y - 9`: 19.5 draws the
/// circles at 10.5–24.5, centred on 17.5.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_POSITION: LogicalPosition<f64> = LogicalPosition::new(14.0, 19.5);

/// True for a Window that is an Editor Window rather than a Workspace owner.
pub(crate) fn is_editor_window_label(label: &str) -> bool {
    label.starts_with(EDITOR_WINDOW_LABEL_PREFIX)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditorWindowPlacement {
    Warm,
    Cascade,
    CurrentPointer,
    ScreenPoint { x: f64, y: f64 },
}

fn editor_window_request_at_pointer(
    owner: &tauri::Url,
    requested: &tauri::Url,
) -> Option<EditorWindowPlacement> {
    // A custom-protocol URL has an opaque origin in `url`; comparing two
    // freshly produced origins would reject even the same tauri:// page.
    let mut expected = owner.clone();
    expected.set_fragment(requested.fragment());
    if expected != *requested {
        return None;
    }
    let sequence = requested
        .fragment()?
        .strip_prefix("editor-window=editor-")?;
    let (sequence, placement) = if let Some(sequence) = sequence.strip_suffix("&warm") {
        (sequence, EditorWindowPlacement::Warm)
    } else if let Some((sequence, point)) = sequence.split_once("&at-pointer=") {
        let (x, y) = point.split_once(',')?;
        let x: f64 = x.parse().ok()?;
        let y: f64 = y.parse().ok()?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        (sequence, EditorWindowPlacement::ScreenPoint { x, y })
    } else if let Some(sequence) = sequence.strip_suffix("&at-pointer") {
        (sequence, EditorWindowPlacement::CurrentPointer)
    } else {
        (sequence, EditorWindowPlacement::Cascade)
    };
    (!sequence.is_empty() && sequence.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(placement)
}

#[cfg(test)]
fn is_editor_window_url(owner: &tauri::Url, requested: &tauri::Url) -> bool {
    editor_window_request_at_pointer(owner, requested).is_some()
}

/// Which Window a native Open picker is presented on.
///
/// An Editor Window's Command Center invokes the action closures its Workspace
/// owner holds, so the picker command always arrives from the owner even when
/// the reader is looking at the child. The requested label is honoured only
/// when the registry maps it to exactly this caller; every other value means
/// "present on the owner". A wrong label is a presentation mistake, never a
/// refused Open.
pub(crate) fn presenting_window_label(
    caller_label: &str,
    requested: Option<&str>,
    registered_owner: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let requested = requested?;
    (registered_owner(requested).as_deref() == Some(caller_label)).then(|| requested.to_owned())
}

/// The Workspace owner's window: the fused chrome, the popup handler that
/// mints Editor Windows for it, and the native drag-source reveal.
pub(crate) fn owner_window_builder<'a, R: Runtime>(
    app: &'a AppHandle<R>,
    label: &str,
    title: &str,
) -> WebviewWindowBuilder<'a, R, AppHandle<R>> {
    let popup_app = app.clone();
    let owner_label = label.to_owned();
    let popup_title = title.to_owned();
    let builder = workspace_webview_builder(app, label, WebviewUrl::default())
        .on_page_load(|window, payload| observe_owner_page_load(&window, payload.event()))
        .on_new_window(move |url, features| {
            let Some(owner) = popup_app.get_webview_window(&owner_label) else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            let Ok(owner_url) = owner.url() else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            let Some(placement) = editor_window_request_at_pointer(&owner_url, &url) else {
                return tauri::webview::NewWindowResponse::Deny;
            };
            #[cfg(not(target_os = "macos"))]
            let _ = placement;
            #[cfg(target_os = "macos")]
            {
                let Some(main_thread) = objc2::MainThreadMarker::new() else {
                    return tauri::webview::NewWindowResponse::Deny;
                };
                crate::editor_window_configuration::prepare_editor_window_configuration(
                    &features.opener().target_configuration,
                    main_thread,
                );
            }
            let directory = popup_app.state::<EditorWindowDirectory>();
            let warm = placement == EditorWindowPlacement::Warm;
            if warm && !directory.can_register_warm_editor_window(&owner_label) {
                return tauri::webview::NewWindowResponse::Deny;
            }
            let child_label = format!(
                "{EDITOR_WINDOW_LABEL_PREFIX}{}",
                directory.next_native_window_label()
            );
            let admitted_url = url.clone();
            let child = workspace_webview_builder(
                &popup_app,
                &child_label,
                WebviewUrl::External("about:blank".parse().expect("static URL")),
            )
            .window_features(features)
            .title(&popup_title)
            .inner_size(1080.0, 700.0)
            .min_inner_size(WINDOW_MINIMUM_SIZE.0, WINDOW_MINIMUM_SIZE.1)
            .visible(false)
            .focused(false)
            .resizable(true)
            .minimizable(true)
            .maximizable(true)
            .closable(true)
            .always_on_top(false)
            .decorations(true);
            // ADR-0126: the same fused chrome the Workspace owner is built with
            // below, because the two windows present the same Workspace and
            // should read as the same kind of window.
            #[cfg(target_os = "macos")]
            let child = child
                .title_bar_style(TitleBarStyle::Overlay)
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
                .hidden_title(true)
                .traffic_light_position(TRAFFIC_LIGHT_POSITION);
            let result = child
                .on_navigation(move |next| next.as_str() == "about:blank" || next == &admitted_url)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .on_document_title_changed(|window, title| {
                    let _ = window.set_title(&title);
                })
                .build();
            match result {
                Ok(window) => {
                    #[cfg(target_os = "macos")]
                    {
                        let prepared = (|| {
                            let main_thread = objc2::MainThreadMarker::new()?;
                            let owner_pointer = owner.ns_window().ok()?;
                            let child_pointer = window.ns_window().ok()?;
                            if owner_pointer.is_null() || child_pointer.is_null() {
                                return None;
                            }
                            // Safety: Tauri owns both NSWindows for this callback
                            // and the callback runs on the AppKit main thread.
                            let (native_owner, native_child) = unsafe {
                                (
                                    &*owner_pointer.cast::<objc2_app_kit::NSWindow>(),
                                    &*child_pointer.cast::<objc2_app_kit::NSWindow>(),
                                )
                            };
                            let pointer = match placement {
                                EditorWindowPlacement::Warm | EditorWindowPlacement::Cascade => {
                                    None
                                }
                                EditorWindowPlacement::CurrentPointer => {
                                    Some(crate::editor_window_presentation::native_pointer())
                                }
                                EditorWindowPlacement::ScreenPoint { x, y } => {
                                    let desktop_top =
                                        crate::editor_window_presentation::desktop_top(
                                            main_thread,
                                        )?;
                                    Some(objc2_foundation::NSPoint::new(x, desktop_top - y))
                                }
                            };
                            let anchor = pointer.unwrap_or_else(|| native_owner.frame().origin);
                            let visible_frame =
                                crate::editor_window_presentation::visible_frame_at(
                                    main_thread,
                                    anchor,
                                )?;
                            crate::editor_window_presentation::prepare_editor_window_presentation(
                                native_owner,
                                native_child,
                                pointer,
                                // The admitted URL carries a release point but
                                // no grab point; placement keeps its cascade
                                // and pointer offsets here.
                                None,
                                visible_frame,
                            );
                            if warm {
                                crate::native_window_management::prepare_hidden_editor_window(
                                    native_child,
                                );
                            }
                            install_native_focus_observer(&window, native_child);
                            Some(())
                        })();
                        if prepared.is_none() {
                            let _ = window.destroy();
                            return tauri::webview::NewWindowResponse::Deny;
                        }
                    }
                    if warm {
                        if !directory.register_warm_editor_window(child_label, owner_label.clone())
                        {
                            let _ = window.destroy();
                            return tauri::webview::NewWindowResponse::Deny;
                        }
                    } else {
                        directory.register_editor_window(child_label, owner_label.clone());
                    }
                    if !warm && window.show().and_then(|()| window.set_focus()).is_err() {
                        directory.forget_editor_window(window.label());
                        let _ = window.destroy();
                        return tauri::webview::NewWindowResponse::Deny;
                    }
                    tauri::webview::NewWindowResponse::Create { window }
                }
                Err(_) => tauri::webview::NewWindowResponse::Deny,
            }
        })
        .title(title)
        .inner_size(1440.0, 920.0)
        .min_inner_size(WINDOW_MINIMUM_SIZE.0, WINDOW_MINIMUM_SIZE.1)
        .resizable(true)
        .decorations(true);
    // ADR-0055's overlay title bar and inset traffic lights, offered by Tauri
    // only on macOS.
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(TitleBarStyle::Overlay)
        // The Workspace renderer still owns the one live controller when an
        // independent Editor Window is used while this window is minimized.
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .hidden_title(true)
        .traffic_light_position(TRAFFIC_LIGHT_POSITION);
    builder
}

/// A replacement owner document has no connection to the old popup realms.
/// Its beforeunload IPC may never finish, so the native load boundary must
/// release those presentations before the new document prepares its warm slot.
/// Wry's Cocoa Started event is didCommitNavigation, not provisional start:
/// canceled navigations cannot retire the still-current document's Editors.
fn observe_owner_page_load<R: Runtime>(
    window: &WebviewWindow<R>,
    event: tauri::webview::PageLoadEvent,
) {
    if !matches!(event, tauri::webview::PageLoadEvent::Started)
        || is_editor_window_label(window.label())
    {
        return;
    }
    let directory = window.state::<EditorWindowDirectory>();
    directory.close_editor_windows(window.app_handle(), window.label());
}

/// The native preparation of a freshly built Workspace owner: the shared drag
/// source reveal and AppKit's independent-window policy.
pub(crate) fn prepare_owner_window<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        // Wry's WKWebView subclass is shared by every presentation, so the one
        // added drag-source method belongs to the class rather than to this
        // Window. Installing it here means it exists before any Tab can be
        // dragged out of a Workspace (ADR-0125).
        crate::native_tab_drag_reveal::install(window);
        let native_window = window.clone();
        window.run_on_main_thread(move || {
            // The real runtime dispatches onto AppKit's main thread. Tauri's
            // MockRuntime executes inline and exposes a dangling native handle,
            // so never even ask it for an NSWindow outside that thread.
            let Some(_main_thread) = objc2::MainThreadMarker::new() else {
                return;
            };
            if let Ok(pointer) = native_window.ns_window()
                && !pointer.is_null()
            {
                // Safety: this callback runs on the main thread and Tauri
                // keeps the Window alive for the duration of the callback.
                let native = unsafe { &*pointer.cast::<objc2_app_kit::NSWindow>() };
                crate::native_window_management::prepare_independent_window(native);
                if native_window.label()
                    == crate::native_window_management::REMEMBERED_FRAME_WINDOW_LABEL
                {
                    crate::native_window_management::remember_window_frame(native);
                }
                install_native_focus_observer(&native_window, native);
            }
        })?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
    Ok(())
}

// Tao 0.35 queues WindowEvent::Focused after windowDidBecomeKey returns.
// Observe the AppKit notification itself so origin is captured synchronously
// with show/set_focus; nil NSOperationQueue executes on the posting thread.
#[cfg(target_os = "macos")]
struct NativeFocusObserver(
    objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>,
);

#[cfg(target_os = "macos")]
impl Drop for NativeFocusObserver {
    fn drop(&mut self) {
        // Safety: the opaque token came from this notification center and is
        // stored/released only on the AppKit main thread.
        let observer: &objc2::runtime::AnyObject = (*self.0).as_ref();
        unsafe {
            objc2_foundation::NSNotificationCenter::defaultCenter().removeObserver(observer);
        }
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static NATIVE_FOCUS_OBSERVERS: std::cell::RefCell<BTreeMap<String, NativeFocusObserver>> =
        const { std::cell::RefCell::new(BTreeMap::new()) };
}

#[cfg(target_os = "macos")]
fn install_native_focus_observer<R: Runtime>(
    window: &WebviewWindow<R>,
    native: &objc2_app_kit::NSWindow,
) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let app = window.app_handle().clone();
    let directory = app.state::<EditorWindowDirectory>().inner().clone();
    let label = window.label().to_owned();
    if lock(&directory.native_focus_observers).contains(&label) {
        return;
    }
    let notification_label = label.clone();
    let notification_directory = directory.clone();
    let callback = block2::RcBlock::new(
        move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
            notification_directory.emit_workspace_window_event(
                &app,
                &notification_label,
                WorkspaceWindowEventKind::Focused,
            );
        },
    );
    // Safety: native is this live NSWindow on the main thread. A nil queue
    // invokes the sendable captured AppHandle/directory block synchronously.
    let token = unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(objc2_app_kit::NSWindowDidBecomeKeyNotification),
                Some(native),
                None,
                &callback,
            )
    };
    NATIVE_FOCUS_OBSERVERS.with(|observers| {
        observers
            .borrow_mut()
            .insert(label.clone(), NativeFocusObserver(token));
    });
    lock(&directory.native_focus_observers).insert(label.clone());
    // An owner's initial show can precede observer installation. Keep native
    // menu routing truthful without inventing a new user navigation event.
    if native.isKeyWindow() && !directory.is_warm_editor_window(&label) {
        *lock(&directory.focused_native_window) = Some(label);
    }
}

#[cfg(target_os = "macos")]
fn remove_native_focus_observer<R: Runtime>(
    app: &AppHandle<R>,
    directory: &EditorWindowDirectory,
    label: &str,
) {
    let label = label.to_owned();
    let directory = directory.clone();
    let remove = move || {
        NATIVE_FOCUS_OBSERVERS.with(|observers| {
            observers.borrow_mut().remove(&label);
        });
        lock(&directory.native_focus_observers).remove(&label);
    };
    if objc2::MainThreadMarker::new().is_some() {
        remove();
    } else {
        let _ = app.run_on_main_thread(remove);
    }
}

/// Which Editor Windows belong to which Workspace owner, which of them are
/// still warm (built but not yet presenting a Tab), which are closing, and
/// which native presentation was focused last.
#[derive(Clone, Default)]
pub(crate) struct EditorWindowDirectory {
    editor_windows: Arc<Mutex<BTreeMap<String, String>>>,
    warm_editor_windows: Arc<Mutex<BTreeSet<String>>>,
    closing_editor_windows: Arc<Mutex<BTreeSet<String>>>,
    closing_owners: Arc<Mutex<BTreeSet<String>>>,
    focused_native_window: Arc<Mutex<Option<String>>>,
    programmatic_focus: Arc<Mutex<BTreeMap<String, Vec<ProgrammaticFocus>>>>,
    next_focus_scope: Arc<AtomicU64>,
    #[cfg(target_os = "macos")]
    native_focus_observers: Arc<Mutex<BTreeSet<String>>>,
    next_window_sequence: Arc<AtomicU64>,
}

#[derive(Clone, Debug)]
struct ProgrammaticFocus {
    scope: u64,
    owner: String,
    request_id: Option<String>,
}

/// No lock spans an AppKit call: its notification can re-enter the directory.
/// Drop removes precisely this scope on success, Result error, or unwind.
struct ProgrammaticFocusScope {
    directory: EditorWindowDirectory,
    native_label: String,
    scope: u64,
}

impl Drop for ProgrammaticFocusScope {
    fn drop(&mut self) {
        let mut scopes = lock(&self.directory.programmatic_focus);
        if let Some(entries) = scopes.get_mut(&self.native_label) {
            entries.retain(|entry| entry.scope != self.scope);
            if entries.is_empty() {
                scopes.remove(&self.native_label);
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl EditorWindowDirectory {
    fn programmatic_focus_scope(
        &self,
        owner: &str,
        native_label: &str,
        request_id: Option<String>,
    ) -> Option<ProgrammaticFocusScope> {
        if !self.can_manage_window(owner, native_label, true) {
            return None;
        }
        let scope = self.next_focus_scope.fetch_add(1, Ordering::AcqRel) + 1;
        lock(&self.programmatic_focus)
            .entry(native_label.to_owned())
            .or_default()
            .push(ProgrammaticFocus {
                scope,
                owner: owner.to_owned(),
                request_id,
            });
        Some(ProgrammaticFocusScope {
            directory: self.clone(),
            native_label: native_label.to_owned(),
            scope,
        })
    }

    fn focus_request_id(
        &self,
        owner: &str,
        native_label: &str,
        kind: WorkspaceWindowEventKind,
    ) -> Option<String> {
        if kind != WorkspaceWindowEventKind::Focused {
            return None;
        }
        lock(&self.programmatic_focus)
            .get(native_label)
            .and_then(|entries| entries.last())
            .filter(|entry| entry.owner == owner)
            .and_then(|entry| entry.request_id.clone())
    }

    fn next_native_window_label(&self) -> u64 {
        self.next_window_sequence.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn is_warm_editor_window(&self, label: &str) -> bool {
        lock(&self.warm_editor_windows).contains(label)
    }

    fn can_register_warm_editor_window(&self, owner: &str) -> bool {
        let closing = lock(&self.closing_editor_windows).clone();
        let editors = lock(&self.editor_windows);
        !lock(&self.warm_editor_windows).iter().any(|label| {
            !closing.contains(label)
                && editors
                    .get(label)
                    .is_some_and(|registered| registered == owner)
        })
    }

    /// Capacity is per Workspace, not per gesture. A warm document is only a
    /// retained presentation slot; registering it never resolves a Workbench.
    fn register_warm_editor_window(&self, label: String, owner: String) -> bool {
        debug_assert!(is_editor_window_label(&label));
        debug_assert!(!is_editor_window_label(&owner));
        let closing = lock(&self.closing_editor_windows).clone();
        let mut editors = lock(&self.editor_windows);
        let mut warm = lock(&self.warm_editor_windows);
        if editors.contains_key(&label)
            || warm.iter().any(|label| {
                !closing.contains(label)
                    && editors
                        .get(label)
                        .is_some_and(|registered| registered == &owner)
            })
        {
            return false;
        }
        editors.insert(label.clone(), owner);
        warm.insert(label);
        true
    }

    fn can_present_editor_window(&self, owner: &str, label: &str) -> bool {
        self.is_warm_editor_window(label)
            && self.can_manage_window(owner, label, false)
            && !lock(&self.closing_owners).contains(owner)
    }

    fn finish_editor_presentation(&self, label: &str) {
        lock(&self.warm_editor_windows).remove(label);
    }

    fn register_editor_window(&self, label: String, owner: String) {
        debug_assert!(is_editor_window_label(&label));
        debug_assert!(!is_editor_window_label(&owner));
        lock(&self.editor_windows).insert(label, owner);
    }

    /// The system menu temporarily owns focus. Keep the last native focused
    /// presentation, then require it to remain live and logically registered.
    pub(crate) fn focused_window_menu_target<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Option<(String, String)> {
        let native_label = lock(&self.focused_native_window).clone()?;
        app.get_webview_window(&native_label)?;
        let owner = if is_editor_window_label(&native_label) {
            self.editor_window_owner(&native_label)?
        } else {
            native_label.clone()
        };
        self.can_manage_window(&owner, &native_label, true)
            .then_some((native_label, owner))
    }

    fn can_manage_window(&self, owner: &str, target: &str, allow_owner: bool) -> bool {
        let closing = lock(&self.closing_editor_windows).contains(target);
        !closing
            && (!allow_owner || !self.is_warm_editor_window(target))
            && ((allow_owner && owner == target)
                || self.editor_window_owner(target).as_deref() == Some(owner))
    }

    fn claim_editor_close(&self, label: &str) -> bool {
        lock(&self.closing_editor_windows).insert(label.to_owned())
    }

    fn release_editor_close(&self, label: &str) {
        lock(&self.closing_editor_windows).remove(label);
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn is_owner_closing(&self, owner: &str) -> bool {
        lock(&self.closing_owners).contains(owner)
    }

    /// An owner that is shutting down presents nothing new.
    pub(crate) fn begin_owner_close(&self, owner: &str) {
        lock(&self.closing_owners).insert(owner.to_owned());
    }

    /// Native focus and destruction are authoritative even when a minimized
    /// or background WebView does not dispatch a corresponding DOM event.
    pub(crate) fn emit_workspace_window_event<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        native_label: &str,
        kind: WorkspaceWindowEventKind,
    ) {
        self.schedule_workspace_window_event(app, native_label, kind, |deliver| {
            // AppKit can report key-window focus inside Wry's close/focus
            // mutation. Inline emission re-enters its borrowed window map.
            // run_on_main_thread may run inline, so use the FIFO main queue.
            #[cfg(target_os = "macos")]
            if objc2::MainThreadMarker::new().is_some() {
                dispatch2::DispatchQueue::main().exec_async(deliver);
                return;
            }
            // Off-main emission already goes through Wry's event proxy.
            deliver();
        });
    }

    fn schedule_workspace_window_event<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        native_label: &str,
        kind: WorkspaceWindowEventKind,
        schedule: impl FnOnce(Box<dyn FnOnce() + Send>),
    ) {
        if matches!(kind, WorkspaceWindowEventKind::Focused)
            && self.is_warm_editor_window(native_label)
        {
            return;
        }
        let owner = if is_editor_window_label(native_label) {
            let Some(owner) = self.editor_window_owner(native_label) else {
                return;
            };
            owner
        } else {
            native_label.to_owned()
        };
        {
            let mut focused = lock(&self.focused_native_window);
            match kind {
                WorkspaceWindowEventKind::Focused => *focused = Some(native_label.to_owned()),
                WorkspaceWindowEventKind::Closed if focused.as_deref() == Some(native_label) => {
                    *focused = None;
                }
                WorkspaceWindowEventKind::Closed => {}
            }
        }
        // Copy the origin while the synchronous native notification is in the
        // focus operation's dynamic scope; later WebView delivery owns the copy.
        let focus_request_id = self.focus_request_id(&owner, native_label, kind);
        let event = WorkspaceWindowEvent {
            kind,
            native_label: native_label.to_owned(),
            focus_request_id,
        };
        let app = app.clone();
        schedule(Box::new(move || {
            let _ = app.emit_to(owner, "prisena:workspace-window-event", event);
        }));
    }

    #[cfg(target_os = "macos")]
    fn workspace_window_labels(&self, owner: &str) -> Vec<String> {
        let mut labels: Vec<_> = lock(&self.editor_windows)
            .iter()
            .filter(|(_, parent)| parent.as_str() == owner)
            .map(|(label, _)| label.clone())
            .collect();
        // This is an ownership inventory, never stacking order. Geometry
        // sorts these independent windows by AppKit's actual front-to-back list.
        labels.push(owner.to_owned());
        labels
    }

    /// The Workspace owner has accepted closure. A child cannot outlive it;
    /// there is no independent Session to negotiate here.
    pub(crate) fn close_editor_windows<R: Runtime>(&self, app: &AppHandle<R>, owner: &str) {
        for label in self.take_editor_windows(owner) {
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.destroy();
            }
        }
        lock(&self.closing_owners).remove(owner);
    }

    fn take_editor_windows(&self, owner: &str) -> Vec<String> {
        let mut editor_windows = lock(&self.editor_windows);
        let labels: Vec<_> = editor_windows
            .iter()
            .filter(|(_, parent)| parent.as_str() == owner)
            .map(|(label, _)| label.clone())
            .collect();
        for label in &labels {
            editor_windows.remove(label);
        }
        drop(editor_windows);
        for label in &labels {
            self.release_editor_close(label);
            self.finish_editor_presentation(label);
        }
        labels
    }

    /// Drops one closed Editor Window's own registry entry. Forgetting a
    /// Workspace owner's label is a no-op.
    pub(crate) fn forget_editor_window(&self, label: &str) {
        lock(&self.editor_windows).remove(label);
        self.release_editor_close(label);
        self.finish_editor_presentation(label);
        let mut focused = lock(&self.focused_native_window);
        if focused.as_deref() == Some(label) {
            *focused = None;
        }
    }

    /// The Workspace owner that opened one registered Editor Window, or `None`
    /// for any other label. Reads only, so it never mints a relationship.
    pub(crate) fn editor_window_owner(&self, label: &str) -> Option<String> {
        lock(&self.editor_windows).get(label).cloned()
    }

    #[cfg(test)]
    fn window_count(&self) -> usize {
        lock(&self.editor_windows).len()
    }
}

/// The caller of a window-management command must be a Workspace owner: an
/// Editor Window's own `invoke` arrives as its opener, so this only refuses a
/// label the popup handler would never have produced a command from.
fn owner_label<R: Runtime>(window: &WebviewWindow<R>) -> Result<String, String> {
    let label = window.label().to_owned();
    if is_editor_window_label(&label) {
        return Err(
            "An Editor Window owns no Workbench; call this through its Workspace owner".into(),
        );
    }
    Ok(label)
}

/// Read only this Workspace's native presentation rectangles. Editor Windows
/// call the owner's closure, so inherited child IPC never chooses an owner or
/// grants access to another Workspace's windows.
#[tauri::command]
pub(crate) async fn get_workspace_window_geometry<R: Runtime>(
    owner_window: WebviewWindow<R>,
    directory: tauri::State<'_, EditorWindowDirectory>,
) -> Result<WorkspaceWindowGeometry, String> {
    let owner_native_label = owner_label(&owner_window)?;
    #[cfg(target_os = "macos")]
    {
        let labels = directory.workspace_window_labels(&owner_native_label);
        let app = owner_window.app_handle().clone();
        let (send, receive) = tokio::sync::oneshot::channel();
        owner_window
            .run_on_main_thread(move || {
                let result = (|| {
                    let main_thread = objc2::MainThreadMarker::new()?;
                    let desktop_top = crate::editor_window_presentation::desktop_top(main_thread)?;
                    let pointer = crate::editor_window_presentation::native_pointer();
                    let front_to_back =
                        objc2_app_kit::NSApplication::sharedApplication(main_thread)
                            .orderedWindows();
                    let mut windows = Vec::with_capacity(labels.len());
                    for native_label in labels {
                        let Some(window) = app.get_webview_window(&native_label) else {
                            continue;
                        };
                        let Ok(pointer) = window.ns_window() else {
                            continue;
                        };
                        if pointer.is_null() {
                            continue;
                        }
                        // Safety: Tauri owns this live NSWindow and this
                        // closure is executing on the AppKit main thread.
                        let native = unsafe { &*pointer.cast::<objc2_app_kit::NSWindow>() };
                        if !native.isVisible() || native.isMiniaturized() {
                            continue;
                        }
                        let (screen_x, screen_y, outer_width, outer_height) =
                            crate::editor_window_presentation::screen_rect(
                                native.frame(),
                                desktop_top,
                            );
                        let order = front_to_back
                            .iter()
                            .position(|window| window.windowNumber() == native.windowNumber())
                            .unwrap_or(usize::MAX);
                        windows.push((
                            order,
                            WorkspaceWindowRect {
                                native_label,
                                screen_x,
                                screen_y,
                                outer_width,
                                outer_height,
                            },
                        ));
                    }
                    windows.sort_by_key(|(order, _)| *order);
                    Some(WorkspaceWindowGeometry {
                        owner_native_label,
                        pointer: WorkspacePointer {
                            screen_x: pointer.x,
                            screen_y: desktop_top - pointer.y,
                            primary_button_down: objc2_app_kit::NSEvent::pressedMouseButtons() & 1
                                != 0,
                        },
                        windows: windows.into_iter().map(|(_, window)| window).collect(),
                    })
                })();
                let _ = send.send(result);
            })
            .map_err(|_| "Could not read this Workspace's window positions".to_owned())?;
        receive
            .await
            .ok()
            .flatten()
            .ok_or_else(|| "Could not read this Workspace's window positions".to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = directory;
        Err("Native Editor Window geometry is not available on this platform".to_owned())
    }
}

/// The Workspace has committed its existing Tab into a connected, hidden
/// document. Present that one document without creating a WebView, reloading
/// it or changing the source Session. Ownership and warm state are rechecked
/// on AppKit's thread immediately before changing any native presentation.
#[tauri::command]
pub(crate) async fn present_editor_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    directory: tauri::State<'_, EditorWindowDirectory>,
    native_label: String,
    screen_point: Option<EditorWindowScreenPoint>,
    tab_offset: Option<EditorWindowTabOffset>,
) -> Result<bool, String> {
    let owner_label = owner_label(&owner_window)?;
    if !directory.can_present_editor_window(&owner_label, &native_label) {
        return Ok(false);
    }
    if screen_point.is_some_and(|point| !point.screen_x.is_finite() || !point.screen_y.is_finite())
    {
        return Err("The Editor Window position must contain finite coordinates".to_owned());
    }
    if tab_offset.is_some_and(|offset| !offset.is_admissible()) {
        return Err("The Editor Window Tab offset must be a bounded grab point".to_owned());
    }
    #[cfg(target_os = "macos")]
    {
        let app = owner_window.app_handle().clone();
        let directory = directory.inner().clone();
        let (send, receive) = tokio::sync::oneshot::channel();
        owner_window
            .run_on_main_thread(move || {
                let result = (|| {
                    if !directory.can_present_editor_window(&owner_label, &native_label) {
                        return Ok(false);
                    }
                    let Some(owner) = app.get_webview_window(&owner_label) else {
                        return Ok(false);
                    };
                    let Some(window) = app.get_webview_window(&native_label) else {
                        return Ok(false);
                    };
                    let failure = || "Could not present this Workspace's Editor Window".to_owned();
                    let main_thread = objc2::MainThreadMarker::new().ok_or_else(failure)?;
                    let owner_pointer = owner.ns_window().map_err(|_| failure())?;
                    let child_pointer = window.ns_window().map_err(|_| failure())?;
                    if owner_pointer.is_null() || child_pointer.is_null() {
                        return Err(failure());
                    }
                    // Safety: both Windows remain owned by Tauri throughout this
                    // main-thread callback; no native handle crosses that boundary.
                    let (native_owner, native_child) = unsafe {
                        (
                            &*owner_pointer.cast::<objc2_app_kit::NSWindow>(),
                            &*child_pointer.cast::<objc2_app_kit::NSWindow>(),
                        )
                    };
                    let desktop_top = crate::editor_window_presentation::desktop_top(main_thread)
                        .ok_or_else(failure)?;
                    let pointer = screen_point.map(|point| {
                        objc2_foundation::NSPoint::new(point.screen_x, desktop_top - point.screen_y)
                    });
                    let anchor = pointer.unwrap_or_else(|| native_owner.frame().origin);
                    let visible_frame =
                        crate::editor_window_presentation::visible_frame_at(main_thread, anchor)
                            .ok_or_else(failure)?;
                    let grab =
                        tab_offset.map(|offset| crate::editor_window_presentation::TabGrabOffset {
                            x: offset.x,
                            y: offset.y,
                            width: offset.width,
                            height: offset.height,
                        });
                    crate::editor_window_presentation::prepare_editor_window_presentation(
                        native_owner,
                        native_child,
                        pointer,
                        grab,
                        visible_frame,
                    );
                    // The released Tab expands into its Window: order the
                    // prepared Window front at the band that Tab occupied and
                    // let AppKit grow it into the frame just prepared (ADR-0125).
                    let prepared = native_child.frame();
                    let start = grab.map(|grab| {
                        crate::editor_window_presentation::tab_band_start_frame(
                            prepared,
                            grab,
                            crate::editor_window_presentation::document_top_offset(native_child),
                        )
                    });
                    crate::native_tab_drag_reveal::trace_tear_off(|| match start {
                        Some(start) => format!(
                            "present_editor_window {native_label} grows {start:?} into {prepared:?}"
                        ),
                        None => format!(
                            "present_editor_window {native_label} plain reveal at {prepared:?}"
                        ),
                    });
                    if let Some(start) = start {
                        crate::editor_window_presentation::begin_editor_window_growth(
                            native_child,
                            start,
                        );
                    }
                    if window.show().and_then(|()| window.set_focus()).is_err() {
                        if start.is_some() {
                            crate::editor_window_presentation::cancel_editor_window_growth(
                                native_child,
                                prepared,
                            );
                        }
                        let _ = window.hide();
                        crate::native_window_management::prepare_hidden_editor_window(native_child);
                        return Err(failure());
                    }
                    if start.is_some() {
                        crate::editor_window_presentation::finish_editor_window_growth(
                            native_child,
                            prepared,
                        );
                    }
                    directory.finish_editor_presentation(&native_label);
                    // A synchronous AppKit focus callback was intentionally ignored
                    // while the slot remained warm. Publish the successful focus now.
                    directory.emit_workspace_window_event(
                        &app,
                        &native_label,
                        WorkspaceWindowEventKind::Focused,
                    );
                    Ok(true)
                })();
                let _ = send.send(result);
            })
            .map_err(|_| "Could not present this Workspace's Editor Window".to_owned())?;
        receive
            .await
            .map_err(|_| "Could not present this Workspace's Editor Window".to_owned())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = owner_window;
        Err("Native Editor Window presentation is not available on this platform".to_owned())
    }
}

/// Focus the native presentation belonging to this Workspace. A hidden spare
/// can be shown only through the explicit retained-Tab presentation handshake.
#[tauri::command]
pub(crate) async fn focus_workspace_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    directory: tauri::State<'_, EditorWindowDirectory>,
    request: FocusWorkspaceWindowRequest,
) -> Result<bool, String> {
    let owner_label = owner_label(&owner_window)?;
    if !directory.can_manage_window(&owner_label, &request.native_label, true) {
        return Ok(false);
    }
    let app = owner_window.app_handle().clone();
    let directory = directory.inner().clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    owner_window
        .run_on_main_thread(move || {
            let result = (|| {
                if !directory.can_manage_window(&owner_label, &request.native_label, true) {
                    return Ok(false);
                }
                let Some(window) = app.get_webview_window(&request.native_label) else {
                    return Ok(false);
                };
                let failure = || "Could not focus this Workspace's window".to_owned();
                #[cfg(target_os = "macos")]
                {
                    // This application supports macOS. A correlated focus must use
                    // the synchronous AppKit observer; Tauri's Focused event is queued.
                    let _main_thread = objc2::MainThreadMarker::new().ok_or_else(failure)?;
                    if !lock(&directory.native_focus_observers).contains(&request.native_label) {
                        let pointer = window.ns_window().map_err(|_| failure())?;
                        if pointer.is_null() {
                            return Err(failure());
                        }
                        // Safety: Tauri retains this NSWindow throughout the AppKit callback.
                        let native = unsafe { &*pointer.cast::<objc2_app_kit::NSWindow>() };
                        install_native_focus_observer(&window, native);
                    }
                    if !lock(&directory.native_focus_observers).contains(&request.native_label) {
                        return Err(failure());
                    }
                }
                #[cfg(not(target_os = "macos"))]
                if request.focus_request_id.is_some() {
                    return Err(
                        "Correlated native focus is not available on this platform".to_owned()
                    );
                }
                let Some(_scope) = directory.programmatic_focus_scope(
                    &owner_label,
                    &request.native_label,
                    request.focus_request_id,
                ) else {
                    return Ok(false);
                };
                window
                    .unminimize()
                    .and_then(|()| window.show())
                    .and_then(|()| window.set_focus())
                    .map_err(|_| failure())?;
                Ok(true)
            })();
            let _ = send.send(result);
        })
        .map_err(|_| "Could not schedule focus for this Workspace's window".to_owned())?;
    receive
        .await
        .map_err(|_| "Could not focus this Workspace's window".to_owned())?
}

/// The owner has already returned or withdrawn the Tab projection. Destroy
/// only that registered presentation; it has no Session lifetime to release.
#[tauri::command]
pub(crate) fn close_editor_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    directory: tauri::State<'_, EditorWindowDirectory>,
    native_label: String,
) -> Result<bool, String> {
    let owner_label = owner_label(&owner_window)?;
    if !directory.can_manage_window(&owner_label, &native_label, false) {
        return Ok(false);
    }
    if !directory.claim_editor_close(&native_label) {
        return Ok(false);
    }
    let Some(window) = owner_window.app_handle().get_webview_window(&native_label) else {
        directory.forget_editor_window(&native_label);
        return Ok(false);
    };
    // Keep the relationship until Destroyed publishes the terminal native
    // event. A repeated or late close is harmless once that event forgets it.
    if window.destroy().is_err() {
        directory.release_editor_close(&native_label);
        return Err("Could not close this Workspace's Editor Window".to_owned());
    }
    Ok(true)
}

/// One native window event, routed by the label it happened to.
pub(crate) fn observe_window_event<R: Runtime>(
    app: &AppHandle<R>,
    directory: &EditorWindowDirectory,
    label: &str,
    event: &tauri::WindowEvent,
) {
    match event {
        tauri::WindowEvent::Focused(true) => {
            // A native observer already emitted this focus with its exact
            // origin. Tao's delayed duplicate must never become a fresh visit.
            #[cfg(target_os = "macos")]
            if lock(&directory.native_focus_observers).contains(label) {
                return;
            }
            directory.emit_workspace_window_event(app, label, WorkspaceWindowEventKind::Focused);
        }
        tauri::WindowEvent::Destroyed => {
            #[cfg(target_os = "macos")]
            remove_native_focus_observer(app, directory, label);
            if is_editor_window_label(label) {
                directory.emit_workspace_window_event(app, label, WorkspaceWindowEventKind::Closed);
                directory.forget_editor_window(label);
            } else {
                directory.begin_owner_close(label);
                directory.close_editor_windows(app, label);
            }
        }
        #[cfg(target_os = "macos")]
        tauri::WindowEvent::Moved(position) if is_editor_window_label(label) => {
            crate::native_tab_drag_reveal::trace_editor_window_moved(label, *position);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::host_api::MAX_TAB_GRAB_OFFSET;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_release_beyond_every_window_frame_is_outside_the_application() {
        use crate::editor_window_presentation::point_within_any_frame as inside;
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let frame = |x: f64, y: f64, width: f64, height: f64| {
            NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
        };
        // A second display left of and above the primary one keeps negative
        // AppKit coordinates, exactly as the geometry projection reports them.
        let windows = [
            frame(0.0, 0.0, 1440.0, 900.0),
            frame(-1600.0, 200.0, 800.0, 600.0),
        ];
        assert!(inside(windows, NSPoint::new(720.0, 450.0)));
        assert!(inside(windows, NSPoint::new(-1200.0, 300.0)));
        // An edge belongs to its window, matching the frontend's own test.
        assert!(inside(windows, NSPoint::new(1440.0, 900.0)));
        assert!(!inside(windows, NSPoint::new(1441.0, 450.0)));
        assert!(!inside(windows, NSPoint::new(-1601.0, 300.0)));
        assert!(!inside(windows, NSPoint::new(720.0, -1.0)));
        assert!(!inside([] as [NSRect; 0], NSPoint::new(0.0, 0.0)));
    }

    #[test]
    fn warm_popup_requests_have_one_exact_fragment_without_a_stale_placement() {
        let owner: tauri::Url = "tauri://localhost/".parse().unwrap();
        assert_eq!(
            editor_window_request_at_pointer(
                &owner,
                &"tauri://localhost/#editor-window=editor-1&warm"
                    .parse()
                    .unwrap(),
            ),
            Some(EditorWindowPlacement::Warm)
        );
        for suffix in [
            "&warm&warm",
            "&warm=1",
            "&warm&at-pointer",
            "&at-pointer&warm",
            "&warm&at-pointer=1,2",
        ] {
            let url = format!("tauri://localhost/#editor-window=editor-1{suffix}")
                .parse()
                .unwrap();
            assert!(!is_editor_window_url(&owner, &url));
        }
    }

    #[test]
    fn hidden_editor_slots_are_bounded_unfocusable_and_owned_until_presentation_or_close() {
        let directory = EditorWindowDirectory::default();
        assert!(directory.register_warm_editor_window("prisena-editor-1".into(), "main".into()));
        assert!(!directory.register_warm_editor_window("prisena-editor-2".into(), "main".into()));
        assert!(directory.register_warm_editor_window("prisena-editor-3".into(), "other".into()));
        assert!(!directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(directory.can_manage_window("main", "prisena-editor-1", false));
        assert!(directory.can_present_editor_window("main", "prisena-editor-1"));
        assert!(!directory.can_present_editor_window("other", "prisena-editor-1"));
        directory.finish_editor_presentation("prisena-editor-1");
        assert!(directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(!directory.can_present_editor_window("main", "prisena-editor-1"));
        assert!(directory.register_warm_editor_window("prisena-editor-4".into(), "main".into()));
        directory.begin_owner_close("main");
        assert!(!directory.can_present_editor_window("main", "prisena-editor-4"));
    }

    #[test]
    fn reloading_owner_releases_old_warm_slot_before_replacement_document_prepares() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::webview::PageLoadEvent;

        let directory = EditorWindowDirectory::default();
        let app = mock_builder()
            .manage(directory.clone())
            .build(mock_context(noop_assets()))
            .unwrap();
        let owner = owner_window_builder(app.handle(), "main", "test owner")
            .build()
            .unwrap();
        assert!(
            directory.register_warm_editor_window("prisena-editor-old-warm".into(), "main".into())
        );
        directory.register_editor_window("prisena-editor-old-visible".into(), "main".into());
        assert!(
            directory
                .register_warm_editor_window("prisena-editor-other-warm".into(), "other".into())
        );
        for label in [
            "prisena-editor-old-warm",
            "prisena-editor-old-visible",
            "prisena-editor-other-warm",
        ] {
            WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap();
        }
        assert!(!directory.can_register_warm_editor_window("main"));

        // The old renderer may lose its asynchronous IPC cleanup during reload.
        // Drive the same native page-load callback installed on every owner.
        observe_owner_page_load(&owner, PageLoadEvent::Started);
        assert!(directory.can_register_warm_editor_window("main"));
        assert_eq!(
            directory.editor_window_owner("prisena-editor-old-warm"),
            None
        );
        assert_eq!(
            directory.editor_window_owner("prisena-editor-old-visible"),
            None
        );
        assert_eq!(
            directory
                .editor_window_owner("prisena-editor-other-warm")
                .as_deref(),
            Some("other")
        );
        assert!(
            directory
                .register_warm_editor_window("prisena-editor-replacement".into(), "main".into())
        );
        assert!(directory.can_present_editor_window("main", "prisena-editor-replacement"));

        // Finishing the new document must not destroy the warm popup it opened.
        observe_owner_page_load(&owner, PageLoadEvent::Finished);
        assert!(directory.can_present_editor_window("main", "prisena-editor-replacement"));
    }

    #[test]
    fn initial_and_child_page_loads_do_not_retire_another_documents_editors() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::webview::PageLoadEvent;

        let directory = EditorWindowDirectory::default();
        let app = mock_builder()
            .manage(directory.clone())
            .build(mock_context(noop_assets()))
            .unwrap();
        let owner = owner_window_builder(app.handle(), "main", "test owner")
            .build()
            .unwrap();
        observe_owner_page_load(&owner, PageLoadEvent::Started);
        observe_owner_page_load(&owner, PageLoadEvent::Started);
        assert!(directory.register_warm_editor_window("prisena-editor-1".into(), "main".into()));
        let editor = WebviewWindowBuilder::new(&app, "prisena-editor-1", WebviewUrl::default())
            .build()
            .unwrap();
        observe_owner_page_load(&editor, PageLoadEvent::Started);
        observe_owner_page_load(&owner, PageLoadEvent::Finished);
        assert!(directory.can_present_editor_window("main", "prisena-editor-1"));
        assert!(!directory.can_register_warm_editor_window("main"));
    }

    #[test]
    fn editor_popups_admit_only_the_owners_exact_application_page() {
        for base in ["http://localhost:1420/", "tauri://localhost/"] {
            let owner: tauri::Url = base.parse().unwrap();
            let approved: tauri::Url = format!("{base}#editor-window=editor-1").parse().unwrap();
            assert!(is_editor_window_url(&owner, &approved));
            assert_eq!(
                editor_window_request_at_pointer(&owner, &approved),
                Some(EditorWindowPlacement::Cascade)
            );
            let pointer_url = format!("{base}#editor-window=editor-1&at-pointer")
                .parse()
                .unwrap();
            assert_eq!(
                editor_window_request_at_pointer(&owner, &pointer_url),
                Some(EditorWindowPlacement::CurrentPointer)
            );
            let frozen_point = format!("{base}#editor-window=editor-1&at-pointer=-800.5,240.25")
                .parse()
                .unwrap();
            assert_eq!(
                editor_window_request_at_pointer(&owner, &frozen_point),
                Some(EditorWindowPlacement::ScreenPoint {
                    x: -800.5,
                    y: 240.25
                })
            );
            for rejected in [
                format!("{base}#editor-window=editor-"),
                format!("{base}#editor-window=editor-../main"),
                format!("{base}#editor-window=editor-1&at-pointer&other"),
                format!("{base}#editor-window=editor-1&at-pointer=NaN,10"),
                format!("{base}#editor-window=editor-1&at-pointer=10,inf"),
                format!("{base}#editor-window=editor-1&at-pointer=10,20&other"),
                format!("{base}#editor-window=editor-1&at-pointer=10"),
                format!("{base}#editor-window=editor-1&at-pointer=10,20,30"),
                format!("{base}#editor-window=editor-1&x=123"),
                format!("{base}other#editor-window=editor-1"),
                format!("{base}?source=other#editor-window=editor-1"),
                "https://example.com/#editor-window=editor-1".to_owned(),
                "about:blank".to_owned(),
            ] {
                assert!(!is_editor_window_url(&owner, &rejected.parse().unwrap()));
            }
        }
    }

    #[test]
    fn management_can_only_focus_own_presentations_and_close_own_editors() {
        let directory = EditorWindowDirectory::default();
        lock(&directory.editor_windows).extend([
            ("prisena-editor-1".to_owned(), "main".to_owned()),
            ("prisena-editor-2".to_owned(), "other".to_owned()),
        ]);
        assert!(directory.can_manage_window("main", "main", true));
        assert!(!directory.can_manage_window("main", "main", false));
        assert!(directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(directory.can_manage_window("main", "prisena-editor-1", false));
        for target in ["other", "prisena-editor-2", "prisena-editor-stale"] {
            assert!(!directory.can_manage_window("main", target, true));
            assert!(!directory.can_manage_window("main", target, false));
        }
        directory.forget_editor_window("prisena-editor-1");
        assert!(!directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(!directory.can_manage_window("main", "prisena-editor-1", false));
        assert_eq!(directory.window_count(), 1);
    }

    #[test]
    fn focus_origin_is_scoped_to_the_registered_owner_and_target() {
        let directory = EditorWindowDirectory::default();
        directory.register_editor_window("prisena-editor-1".into(), "main".into());
        directory.register_editor_window("prisena-editor-2".into(), "other".into());
        assert!(
            directory
                .programmatic_focus_scope("main", "prisena-editor-2", Some("foreign".into()),)
                .is_none()
        );
        assert!(
            directory
                .focus_request_id(
                    "main",
                    "prisena-editor-1",
                    WorkspaceWindowEventKind::Focused
                )
                .is_none()
        );
        {
            let _scope = directory
                .programmatic_focus_scope(
                    "main",
                    "prisena-editor-1",
                    Some("navfocus-request-1".into()),
                )
                .unwrap();
            assert_eq!(
                directory
                    .focus_request_id(
                        "main",
                        "prisena-editor-1",
                        WorkspaceWindowEventKind::Focused
                    )
                    .as_deref(),
                Some("navfocus-request-1")
            );
            assert!(
                directory
                    .focus_request_id(
                        "other",
                        "prisena-editor-1",
                        WorkspaceWindowEventKind::Focused
                    )
                    .is_none()
            );
            assert!(
                directory
                    .focus_request_id("main", "main", WorkspaceWindowEventKind::Focused)
                    .is_none()
            );
            assert!(
                directory
                    .focus_request_id("main", "prisena-editor-1", WorkspaceWindowEventKind::Closed)
                    .is_none()
            );
        }
        assert!(
            directory
                .focus_request_id(
                    "main",
                    "prisena-editor-1",
                    WorkspaceWindowEventKind::Focused
                )
                .is_none()
        );
        assert!(lock(&directory.programmatic_focus).is_empty());
    }

    #[test]
    fn repeated_and_nested_native_focus_scopes_keep_their_own_origin() {
        let directory = EditorWindowDirectory::default();
        let focused = WorkspaceWindowEventKind::Focused;
        for request in ["navfocus-first", "navfocus-second"] {
            let outer = directory
                .programmatic_focus_scope("main", "main", Some(request.into()))
                .unwrap();
            assert_eq!(
                directory
                    .focus_request_id("main", "main", focused)
                    .as_deref(),
                Some(request)
            );
            {
                let _legacy = directory
                    .programmatic_focus_scope("main", "main", None)
                    .unwrap();
                assert!(
                    directory
                        .focus_request_id("main", "main", focused)
                        .is_none()
                );
            }
            assert_eq!(
                directory
                    .focus_request_id("main", "main", focused)
                    .as_deref(),
                Some(request)
            );
            drop(outer);
            assert!(
                directory
                    .focus_request_id("main", "main", focused)
                    .is_none()
            );
        }
        assert!(lock(&directory.programmatic_focus).is_empty());
    }

    #[test]
    fn native_focus_errors_and_unwind_cannot_tag_a_later_user_focus() {
        let directory = EditorWindowDirectory::default();
        let failed = (|| -> Result<(), &'static str> {
            let _scope = directory
                .programmatic_focus_scope("main", "main", Some("failed".into()))
                .unwrap();
            Err("native focus failed")?;
            Ok(())
        })();
        assert!(failed.is_err());
        assert!(
            directory
                .focus_request_id("main", "main", WorkspaceWindowEventKind::Focused)
                .is_none()
        );
        let panicked = std::panic::catch_unwind(|| {
            let _scope = directory
                .programmatic_focus_scope("main", "main", Some("unwinding".into()))
                .unwrap();
            panic!("native focus operation unwound");
        });
        assert!(panicked.is_err());
        assert!(lock(&directory.programmatic_focus).is_empty());
        assert!(
            directory
                .focus_request_id("main", "main", WorkspaceWindowEventKind::Focused)
                .is_none()
        );
    }

    #[test]
    fn deferred_focus_delivery_keeps_capture_order_and_origin_after_scope_retirement() {
        use tauri::Listener;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let directory = EditorWindowDirectory::default();
        lock(&directory.editor_windows).insert("prisena-editor-1".into(), "main".into());
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let owner = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let observed = events.clone();
        owner.listen("prisena:workspace-window-event", move |event| {
            lock(&observed).push(event.payload().to_owned());
        });
        let mut queued: Vec<Box<dyn FnOnce() + Send>> = Vec::new();
        {
            let _scope = directory
                .programmatic_focus_scope(
                    "main",
                    "prisena-editor-1",
                    Some("deferred-origin".into()),
                )
                .unwrap();
            directory.schedule_workspace_window_event(
                app.handle(),
                "prisena-editor-1",
                WorkspaceWindowEventKind::Focused,
                |deliver| queued.push(deliver),
            );
        }
        directory.schedule_workspace_window_event(
            app.handle(),
            "main",
            WorkspaceWindowEventKind::Focused,
            |deliver| queued.push(deliver),
        );
        directory.schedule_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Closed,
            |deliver| queued.push(deliver),
        );
        directory.forget_editor_window("prisena-editor-1");
        assert!(lock(&events).is_empty());
        for deliver in queued {
            deliver();
        }
        assert_eq!(
            lock(&events).as_slice(),
            [
                r#"{"kind":"focused","nativeLabel":"prisena-editor-1","focusRequestId":"deferred-origin"}"#,
                r#"{"kind":"focused","nativeLabel":"main"}"#,
                r#"{"kind":"closed","nativeLabel":"prisena-editor-1"}"#,
            ]
        );
    }

    #[test]
    fn native_window_events_reach_only_the_logical_workspace_owner() {
        use tauri::Listener;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let directory = EditorWindowDirectory::default();
        lock(&directory.editor_windows).insert("prisena-editor-1".to_owned(), "main".to_owned());
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let owner = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let foreign = WebviewWindowBuilder::new(&app, "other", WebviewUrl::default())
            .build()
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let owner_events = events.clone();
        owner.listen("prisena:workspace-window-event", move |event| {
            lock(&owner_events).push(event.payload().to_owned());
        });
        let foreign_events = Arc::new(Mutex::new(Vec::new()));
        let captured_foreign = foreign_events.clone();
        foreign.listen("prisena:workspace-window-event", move |event| {
            lock(&captured_foreign).push(event.payload().to_owned());
        });
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        {
            let _scope = directory
                .programmatic_focus_scope("main", "prisena-editor-1", Some("navfocus-copy".into()))
                .unwrap();
            directory.emit_workspace_window_event(
                app.handle(),
                "prisena-editor-1",
                WorkspaceWindowEventKind::Focused,
            );
            // Closure never carries an origin, even while a focus is active.
            directory.emit_workspace_window_event(
                app.handle(),
                "prisena-editor-1",
                WorkspaceWindowEventKind::Closed,
            );
        }
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        directory.forget_editor_window("prisena-editor-1");
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        assert_eq!(
            lock(&events).as_slice(),
            [
                r#"{"kind":"focused","nativeLabel":"prisena-editor-1"}"#,
                r#"{"kind":"focused","nativeLabel":"prisena-editor-1","focusRequestId":"navfocus-copy"}"#,
                r#"{"kind":"closed","nativeLabel":"prisena-editor-1"}"#,
                r#"{"kind":"focused","nativeLabel":"prisena-editor-1"}"#,
            ]
        );
        assert!(lock(&foreign_events).is_empty());
        assert_eq!(directory.window_count(), 0);
    }

    /// Only the namespace the popup handler mints is an Editor Window. A
    /// Workspace owner that merely mentions the prefix stays an owner.
    #[test]
    fn only_the_minted_namespace_counts_as_an_editor_window_label() {
        assert!(is_editor_window_label(&format!(
            "{EDITOR_WINDOW_LABEL_PREFIX}prisena-window-1"
        )));
        assert!(is_editor_window_label("prisena-editor-1"));
        for owner in [
            "",
            "main",
            "prisena-window-1",
            "prisena-editor",
            "prisena-window-prisena-editor-1",
        ] {
            assert!(!is_editor_window_label(owner));
        }
    }

    #[test]
    fn forgetting_one_editor_window_keeps_its_owner_and_siblings() {
        let directory = EditorWindowDirectory::default();
        {
            let mut editor_windows = lock(&directory.editor_windows);
            editor_windows.insert("prisena-editor-1".to_owned(), "main".to_owned());
            editor_windows.insert("prisena-editor-2".to_owned(), "main".to_owned());
        }
        directory.forget_editor_window("prisena-editor-1");
        directory.forget_editor_window("main");
        let editor_windows = lock(&directory.editor_windows);
        assert_eq!(editor_windows.len(), 1);
        assert_eq!(
            editor_windows.get("prisena-editor-2").map(String::as_str),
            Some("main")
        );
    }

    #[test]
    fn accepting_workspace_close_releases_only_its_children_before_destruction() {
        let directory = EditorWindowDirectory::default();
        {
            let mut editors = lock(&directory.editor_windows);
            editors.insert("prisena-editor-1".to_owned(), "main".to_owned());
            editors.insert("prisena-editor-2".to_owned(), "main".to_owned());
            editors.insert("prisena-editor-3".to_owned(), "prisena-window-1".to_owned());
        }
        assert_eq!(
            directory.take_editor_windows("main"),
            ["prisena-editor-1", "prisena-editor-2"]
        );
        assert!(directory.take_editor_windows("main").is_empty());
        assert_eq!(directory.editor_window_owner("prisena-editor-1"), None);
        assert_eq!(
            directory.editor_window_owner("prisena-editor-3").as_deref(),
            Some("prisena-window-1")
        );
        assert_eq!(directory.window_count(), 1);
    }

    #[test]
    fn a_picker_is_presented_only_on_the_callers_own_editor_window() {
        let registry = BTreeMap::from([
            ("prisena-editor-1".to_owned(), "main".to_owned()),
            ("prisena-editor-2".to_owned(), "prisena-window-1".to_owned()),
        ]);
        let owner = |label: &str| registry.get(label).cloned();
        assert_eq!(
            presenting_window_label("main", Some("prisena-editor-1"), owner),
            Some("prisena-editor-1".to_owned()),
        );
        for requested in [
            Some("prisena-editor-2"),
            Some("prisena-editor-9"),
            Some("prisena-window-1"),
            Some("main"),
            Some(""),
            None,
        ] {
            assert_eq!(presenting_window_label("main", requested, owner), None);
        }
    }

    #[test]
    fn the_tab_grab_offset_admits_only_a_bounded_point_inside_a_measured_tab() {
        let admissible = EditorWindowTabOffset {
            x: 12.0,
            y: 8.0,
            width: 160.0,
            height: 28.0,
        };
        assert!(admissible.is_admissible());
        for rejected in [
            EditorWindowTabOffset {
                x: -1.0,
                ..admissible
            },
            EditorWindowTabOffset {
                y: f64::NAN,
                ..admissible
            },
            EditorWindowTabOffset {
                width: 0.0,
                ..admissible
            },
            EditorWindowTabOffset {
                height: f64::INFINITY,
                ..admissible
            },
            EditorWindowTabOffset {
                x: MAX_TAB_GRAB_OFFSET + 1.0,
                ..admissible
            },
        ] {
            assert!(!rejected.is_admissible());
        }
    }
}
