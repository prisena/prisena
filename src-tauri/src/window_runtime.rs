//! Native Window to Workbench and one-path ownership directory.
//!
//! Tauri injects the invoking Window, so command payloads never select a
//! Workbench or cross a Window boundary with a renderer-supplied identifier.

use crate::workspace_webview::workspace_webview_builder;
use prisena_core::model::OpenBudgetPolicy;
use prisena_core::workspace_root::{
    LocalWorkspaceRoot, LocalWorkspaceRootIdentity, MountedWorkspaceRootIdentity,
    PreparedLocalWorkspaceRoot, PreparedMountedWorkspaceRoot, WorkspaceFormatRecognizer,
};
use prisena_core::{CommandResult, ProcessWorkbenchRuntime, Workbench};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
#[cfg(test)]
use tauri::WebviewWindowBuilder;
use tauri::ipc::{CommandArg, CommandItem, InvokeError};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow};
#[cfg(target_os = "macos")]
use tauri::{LogicalPosition, TitleBarStyle};

/// The fixed native label namespace of ADR-0119's Editor Windows. The
/// `editor-window` capability globs on the same prefix, so one string decides
/// both which Windows the popup handler mints and which chrome they may use.
const EDITOR_WINDOW_LABEL_PREFIX: &str = "prisena-editor-";

/// True for a Window that is an Editor Window rather than a Workspace owner.
/// An Editor Window owns no native Workbench, Root, Session or Open budget:
/// it reads projections and calls action closures held by its opener, so its
/// label must never resolve to a Workbench of its own.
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

pub(crate) fn build_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
) -> tauri::Result<WebviewWindow<R>> {
    let popup_app = app.clone();
    let owner_label = label.to_owned();
    let owner = workspace_webview_builder(app, label, WebviewUrl::default())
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
            let directory = popup_app.state::<NativeWindowDirectory>();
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
            .title("Prisena — Prototype")
            .inner_size(1080.0, 700.0)
            .min_inner_size(720.0, 500.0)
            .visible(false)
            .focused(false)
            .resizable(true)
            .minimizable(true)
            .maximizable(true)
            .closable(true)
            .always_on_top(false)
            .decorations(true);
            // ADR-0126: the same fused chrome the Workspace owner is built with
            // below — one HTML title row with AppKit's traffic lights inset into
            // it — because the two windows present the same Workspace and should
            // read as the same kind of window. These are AppKit concepts and
            // Tauri only offers the builder steps on macOS, so the gate carries
            // the chrome and nothing else; the Window is otherwise identical.
            #[cfg(target_os = "macos")]
            let child = child
                .title_bar_style(TitleBarStyle::Overlay)
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
                .hidden_title(true)
                .traffic_light_position(LogicalPosition::new(14.0, 17.0));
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
        .title("Prisena — Prototype")
        .inner_size(1440.0, 920.0)
        .min_inner_size(1080.0, 700.0)
        .decorations(true);
    // ADR-0055's overlay title bar and inset traffic lights, likewise offered
    // by Tauri only on macOS.
    #[cfg(target_os = "macos")]
    let owner = owner
        .title_bar_style(TitleBarStyle::Overlay)
        // The Workspace renderer still owns the one live controller when an
        // independent Editor Window is used while this window is minimized.
        // WebKit exposes this policy on macOS 14 and later.
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .hidden_title(true)
        .traffic_light_position(LogicalPosition::new(14.0, 17.0));
    let window = owner.build()?;
    #[cfg(target_os = "macos")]
    {
        // Wry's WKWebView subclass is shared by every presentation, so the one
        // added drag-source method belongs to the class rather than to this
        // Window. Installing it here means it exists before any Tab can be
        // dragged out of a Workspace (ADR-0125).
        crate::native_tab_drag_reveal::install(&window);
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
            }
        })?;
    }
    Ok(window)
}

#[derive(Clone)]
pub(crate) struct NativeWindowDirectory {
    editor_windows: Arc<Mutex<BTreeMap<String, String>>>,
    warm_editor_windows: Arc<Mutex<BTreeSet<String>>>,
    closing_editor_windows: Arc<Mutex<BTreeSet<String>>>,
    focused_native_window: Arc<Mutex<Option<String>>>,
    process_runtime: ProcessWorkbenchRuntime,
    format_recognizer: Arc<Mutex<Option<Arc<dyn WorkspaceFormatRecognizer>>>>,
    generator: prisena_core::generator::GeneratorRuntime,
    closing_generators: Arc<Mutex<BTreeSet<String>>>,
    closing_opens: Arc<Mutex<BTreeSet<String>>>,
    open_shutdown_started: Arc<AtomicBool>,
    workbenches: Arc<Mutex<BTreeMap<String, Arc<Workbench>>>>,
    root_owners: Arc<tokio::sync::Mutex<RootOwners>>,
    next_window_sequence: Arc<AtomicU64>,
    /// The committed Open budget policy a newly created Window adopts, so a
    /// Window opened after a settings change does not start on the defaults.
    open_budget_policy: Arc<Mutex<OpenBudgetPolicy>>,
}

#[derive(Default)]
struct RootOwners {
    by_identity: BTreeMap<WorkspaceRootIdentity, String>,
    by_window: BTreeMap<String, WorkspaceRootIdentity>,
}

// Mounted Roots exist only where the Connection registry does, so off macOS
// this variant, the disposition it is chosen with, and the directory methods
// below are compiled but never reached. They stay in one place rather than
// behind a second set of platform gates.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
enum WorkspaceRootIdentity {
    Local(LocalWorkspaceRootIdentity),
    Mounted(MountedWorkspaceRootIdentity),
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum OpenRootDisposition {
    FocusOrOpen,
    NewWindow,
}

pub(crate) enum OpenRootOutcome {
    BoundCaller {
        root: LocalWorkspaceRoot,
    },
    FocusedExisting {
        window_id: String,
    },
    OpenedWindow {
        window_id: String,
        root: LocalWorkspaceRoot,
    },
}

/// Command extractor that derives one Workbench from the invoking native
/// WebView. It is impossible to construct from a payload field, and it is the
/// only way a command reaches a Workbench: [`NativeWindowDirectory`] exposes
/// no get-or-create lookup that takes a Window.
///
/// It also carries the checked label, so a command that needs to name its own
/// Window in the directory does not have to take the `WebviewWindow` as well.
pub(crate) struct CallerWorkbench {
    label: String,
    workbench: Arc<Workbench>,
}

impl CallerWorkbench {
    pub(crate) fn inner(&self) -> &Workbench {
        &self.workbench
    }

    /// The invoking Window's label, already checked to be a Workspace owner.
    pub(crate) fn label(&self) -> &str {
        &self.label
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for CallerWorkbench {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let directory = command
            .message
            .state_ref()
            .try_get::<NativeWindowDirectory>()
            .ok_or_else(|| InvokeError::from("native Window directory is unavailable"))?;
        let owner_label = command.message.webview().window().label().to_owned();
        // `workbench_for_label` is get-or-create, so an Editor Window invoking
        // one of these commands would silently gain an empty native Workbench
        // that owns no Root and no Session. Refusing the label keeps ADR-0119's
        // single Session owner instead of materialising a second one.
        if is_editor_window_label(&owner_label) {
            return Err(InvokeError::from(
                "An Editor Window owns no Workbench; call this through its Workspace owner",
            ));
        }
        let workbench = directory.workbench_for_label(&owner_label);
        Ok(Self {
            label: owner_label,
            workbench,
        })
    }
}

/// Chooses which Window a native Open picker is presented on.
///
/// An Editor Window's Command Center invokes the action closures its Workspace
/// owner holds, so the picker command always arrives from the owner even when
/// the reader is looking at the child. The requested label is honoured only
/// when the Editor Window registry maps it to exactly this caller, which keeps
/// the choice inside ADR-0119's trusted owner/child pair. Every other value —
/// a stale label, another Window's child, a Workspace owner label, nothing at
/// all — returns `None`, meaning "present on the owner". A wrong label is a
/// presentation mistake, never a refused Open.
pub(crate) fn presenting_window_label(
    caller_label: &str,
    requested: Option<&str>,
    registered_owner: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let requested = requested?;
    (registered_owner(requested).as_deref() == Some(caller_label)).then(|| requested.to_owned())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkspaceWindowGeometry {
    owner_native_label: String,
    pointer: WorkspacePointer,
    windows: Vec<WorkspaceWindowRect>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspacePointer {
    screen_x: f64,
    screen_y: f64,
    primary_button_down: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceWindowRect {
    native_label: String,
    screen_x: f64,
    screen_y: f64,
    outer_width: f64,
    outer_height: f64,
}

/// Read only this Workspace's native presentation rectangles. Editor Windows
/// call the owner's closure, so inherited child IPC never chooses an owner or
/// grants access to another Workspace's windows.
#[tauri::command]
pub(crate) async fn get_workspace_window_geometry<R: Runtime>(
    owner_window: WebviewWindow<R>,
    caller: CallerWorkbench,
    directory: tauri::State<'_, NativeWindowDirectory>,
) -> CommandResult<WorkspaceWindowGeometry> {
    #[cfg(target_os = "macos")]
    {
        let labels = directory.workspace_window_labels(caller.label());
        let owner_native_label = caller.label().to_owned();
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
        let _ = (owner_window, caller, directory);
        Err("Native Editor Window geometry is not available on this platform".to_owned())
    }
}

/// The admitted drop point in logical desktop coordinates with a top-left
/// origin, matching this Workspace's native geometry projection.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EditorWindowScreenPoint {
    screen_x: f64,
    screen_y: f64,
}

/// Where the reader held the dragged Tab and how big that Tab is, in CSS pixels
/// right and down from the Tab element's own top-left corner. The drag image
/// hangs from the offset, so it decides where the new Window's first Tab must
/// land; the size is the band that Window grows out of (ADR-0125).
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EditorWindowTabOffset {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// A grab point lies inside the dragged Tab, and a Tab is never wider than the
/// display its strip is on: its title is not truncated, so a long name makes a
/// wide Tab rather than a clipped one. The bound therefore refuses only values
/// no Tab element can produce, not a long name held near its right edge.
const MAX_TAB_GRAB_OFFSET: f64 = 4096.0;

impl EditorWindowTabOffset {
    fn is_admissible(&self) -> bool {
        [self.x, self.y]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0 && *value <= MAX_TAB_GRAB_OFFSET)
            // A Tab that measured zero in either dimension is not a Tab the
            // reader can have taken hold of, and a window may not grow from it.
            && [self.width, self.height]
                .iter()
                .all(|value| value.is_finite() && *value > 0.0 && *value <= MAX_TAB_GRAB_OFFSET)
    }
}

/// The Workspace has committed its existing Tab into a connected, hidden
/// document. Present that one document without creating a WebView, reloading
/// it or changing the source Session. Ownership and warm state are rechecked
/// on AppKit's thread immediately before changing any native presentation.
#[tauri::command]
pub(crate) async fn present_editor_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    caller: CallerWorkbench,
    directory: tauri::State<'_, NativeWindowDirectory>,
    native_label: String,
    screen_point: Option<EditorWindowScreenPoint>,
    tab_offset: Option<EditorWindowTabOffset>,
) -> CommandResult<bool> {
    if !directory.can_present_editor_window(caller.label(), &native_label) {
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
        let owner_label = caller.label().to_owned();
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
                    // MockRuntime executes inline without AppKit handles. Refuse
                    // before asking for one if this is not the process main thread.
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
                    // let AppKit grow it into the frame just prepared. Without a
                    // grab point — the Tab menu, the Browser Mock — there is no
                    // ghost to grow out of and the reveal stays D2's plain
                    // document-window materialisation (ADR-0125).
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
pub(crate) fn focus_workspace_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    caller: CallerWorkbench,
    directory: tauri::State<'_, NativeWindowDirectory>,
    native_label: String,
) -> CommandResult<bool> {
    if !directory.can_manage_window(caller.label(), &native_label, true) {
        return Ok(false);
    }
    let Some(window) = owner_window.app_handle().get_webview_window(&native_label) else {
        return Ok(false);
    };
    window
        .unminimize()
        .and_then(|()| window.show())
        .and_then(|()| window.set_focus())
        .map_err(|_| "Could not focus this Workspace's window".to_owned())?;
    Ok(true)
}

/// The owner has already returned or withdrawn the Tab projection. Destroy
/// only that registered presentation; it has no Session lifetime to release.
#[tauri::command]
pub(crate) fn close_editor_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    caller: CallerWorkbench,
    directory: tauri::State<'_, NativeWindowDirectory>,
    native_label: String,
) -> CommandResult<bool> {
    if !directory.can_manage_window(caller.label(), &native_label, false) {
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

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum WorkspaceWindowEventKind {
    Focused,
    Closed,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceWindowEvent {
    kind: WorkspaceWindowEventKind,
    native_label: String,
}

impl Default for NativeWindowDirectory {
    fn default() -> Self {
        Self {
            editor_windows: Arc::new(Mutex::new(BTreeMap::new())),
            warm_editor_windows: Arc::new(Mutex::new(BTreeSet::new())),
            closing_editor_windows: Arc::new(Mutex::new(BTreeSet::new())),
            focused_native_window: Arc::new(Mutex::new(None)),
            process_runtime: ProcessWorkbenchRuntime::default(),
            format_recognizer: Arc::new(Mutex::new(None)),
            generator: prisena_core::generator::GeneratorRuntime::default(),
            closing_generators: Arc::new(Mutex::new(BTreeSet::new())),
            closing_opens: Arc::new(Mutex::new(BTreeSet::new())),
            open_shutdown_started: Arc::new(AtomicBool::new(false)),
            workbenches: Arc::new(Mutex::new(BTreeMap::new())),
            root_owners: Arc::new(tokio::sync::Mutex::new(RootOwners::default())),
            next_window_sequence: Arc::new(AtomicU64::new(0)),
            open_budget_policy: Arc::new(Mutex::new(OpenBudgetPolicy::default())),
        }
    }
}

impl NativeWindowDirectory {
    pub(crate) fn install_format_recognizer(&self, recognizer: Arc<dyn WorkspaceFormatRecognizer>) {
        assert!(
            self.lock_workbenches().is_empty(),
            "format recognition must be installed before a Workbench exists"
        );
        let mut slot = self
            .format_recognizer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            slot.replace(recognizer).is_none(),
            "format recognizer installed twice"
        );
    }

    fn is_warm_editor_window(&self, label: &str) -> bool {
        self.warm_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(label)
    }

    fn can_register_warm_editor_window(&self, owner: &str) -> bool {
        let closing = self
            .closing_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let editors = self
            .editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !self
            .warm_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|label| {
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
        let closing = self
            .closing_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut editors = self
            .editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut warm = self
            .warm_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
            && !self
                .closing_opens
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains(owner)
            && !self
                .closing_generators
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains(owner)
            && !self.open_shutdown_started.load(Ordering::Acquire)
    }

    fn finish_editor_presentation(&self, label: &str) {
        self.warm_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(label);
    }

    pub(crate) fn register_editor_window(&self, label: String, owner: String) {
        debug_assert!(is_editor_window_label(&label));
        debug_assert!(!is_editor_window_label(&owner));
        self.editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(label, owner);
    }

    /// The system menu temporarily owns focus. Keep the last native focused
    /// presentation, then require it to remain live and logically registered.
    /// Returning its Workspace label does not resolve or allocate a Workbench.
    pub(crate) fn focused_window_menu_target<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Option<(String, String)> {
        let native_label = self
            .focused_native_window
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()?;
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
        let closing = self
            .closing_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(target);
        !closing
            && (!allow_owner || !self.is_warm_editor_window(target))
            && ((allow_owner && owner == target)
                || self.editor_window_owner(target).as_deref() == Some(owner))
    }

    fn claim_editor_close(&self, label: &str) -> bool {
        self.closing_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(label.to_owned())
    }

    fn release_editor_close(&self, label: &str) {
        self.closing_editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(label);
    }

    /// Native focus and destruction are authoritative even when a minimized
    /// or background WebView does not dispatch a corresponding DOM event.
    pub(crate) fn emit_workspace_window_event<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        native_label: &str,
        kind: WorkspaceWindowEventKind,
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
            let mut focused = self
                .focused_native_window
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match kind {
                WorkspaceWindowEventKind::Focused => *focused = Some(native_label.to_owned()),
                WorkspaceWindowEventKind::Closed if focused.as_deref() == Some(native_label) => {
                    *focused = None;
                }
                WorkspaceWindowEventKind::Closed => {}
            }
        }
        let _ = app.emit_to(
            owner,
            "prisena:workspace-window-event",
            WorkspaceWindowEvent {
                kind,
                native_label: native_label.to_owned(),
            },
        );
    }

    #[cfg(target_os = "macos")]
    fn workspace_window_labels(&self, owner: &str) -> Vec<String> {
        let mut labels: Vec<_> = self
            .editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(_, parent)| parent.as_str() == owner)
            .map(|(label, _)| label.clone())
            .collect();
        // This is an ownership inventory, never stacking order. Geometry
        // sorts these independent windows by AppKit's actual front-to-back list.
        labels.push(owner.to_owned());
        labels
    }

    pub(crate) fn close_editor_windows<R: Runtime>(&self, app: &AppHandle<R>, owner: &str) {
        let labels = self.take_editor_windows(owner);
        for label in labels {
            if let Some(window) = app.get_webview_window(&label) {
                // The Workspace owner has accepted closure after draining its
                // work. A child cannot outlive it through a renderer close
                // handler; there is no independent Session to negotiate here.
                let _ = window.destroy();
            }
        }
    }

    fn take_editor_windows(&self, owner: &str) -> Vec<String> {
        let mut editor_windows = self
            .editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    /// Drops one closed Editor Window's own registry entry. The map is keyed
    /// child label to owner label, so this forgets the entry belonging to
    /// `label` itself; the owner side is [`Self::close_editor_windows`], which
    /// closes each child and lets that child's own destruction land here.
    /// Forgetting a Workspace owner's label is a no-op, and neither direction
    /// resolves a Workbench.
    pub(crate) fn forget_editor_window(&self, label: &str) {
        self.editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(label);
        self.release_editor_close(label);
        self.finish_editor_presentation(label);
        let mut focused = self
            .focused_native_window
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if focused.as_deref() == Some(label) {
            *focused = None;
        }
    }

    /// The Workspace owner that opened one registered Editor Window, or `None`
    /// for any other label. Reads only, so it never mints a relationship.
    pub(crate) fn editor_window_owner(&self, label: &str) -> Option<String> {
        self.editor_windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(label)
            .cloned()
    }

    /// Reads an already existing Workbench, so a Window that never resolved
    /// one — an Editor Window in particular — is not given one while closing.
    pub(crate) fn pending_open_workbench(&self, label: &str) -> Option<Arc<Workbench>> {
        self.lock_workbenches()
            .get(label)
            .filter(|workbench| workbench.has_pending_opens())
            .cloned()
    }
    pub(crate) fn claim_open_close(&self, label: &str) -> bool {
        self.closing_opens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(label.to_owned())
    }
    pub(crate) fn has_pending_opens(&self) -> bool {
        self.lock_workbenches()
            .values()
            .any(|w| w.has_pending_opens())
    }
    pub(crate) fn claim_open_shutdown(&self) -> bool {
        !self.open_shutdown_started.swap(true, Ordering::AcqRel)
    }
    pub(crate) async fn shutdown_opens(&self) {
        let workbenches: Vec<_> = self.lock_workbenches().values().cloned().collect();
        for workbench in &workbenches {
            workbench.stop_open_admission();
        }
        for workbench in workbenches {
            workbench.shutdown_opens().await;
        }
    }
    pub(crate) fn generator(&self) -> &prisena_core::generator::GeneratorRuntime {
        &self.generator
    }

    pub(crate) fn claim_generator_close(&self, owner: &str) -> bool {
        self.closing_generators
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(owner.to_owned())
    }

    /// Get-or-create, and therefore Workspace-owner-only. Every caller must
    /// pass a label the shell itself minted for a Workspace owner (`main` or
    /// `prisena-window-*`) or a caller label [`CallerWorkbench`] already
    /// checked. An Editor Window label reaching here would fabricate the empty
    /// Workbench ADR-0122 exists to prevent, so it is a programming error
    /// rather than a runtime outcome.
    pub(crate) fn workbench_for_label(&self, owner_window_label: &str) -> Arc<Workbench> {
        debug_assert!(
            !is_editor_window_label(owner_window_label),
            "an Editor Window label must never reach the get-or-create Workbench lookup",
        );
        let policy = self
            .open_budget_policy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let format_recognizer = self
            .format_recognizer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut workbenches = self.lock_workbenches();
        Arc::clone(
            workbenches
                .entry(owner_window_label.to_owned())
                .or_insert_with(|| {
                    let workbench = match format_recognizer {
                        Some(recognizer) => self
                            .process_runtime
                            .new_window_workbench_with_policy_and_format_recognizer(
                                policy,
                                Arc::clone(&recognizer),
                            )
                            .unwrap_or_else(|_| {
                                self.process_runtime
                                    .new_window_workbench_with_policy_and_format_recognizer(
                                        OpenBudgetPolicy::default(),
                                        recognizer,
                                    )
                                    .expect("default Open policy with recognizer must be valid")
                            }),
                        None => self
                            .process_runtime
                            .new_window_workbench_with_policy(policy)
                            .unwrap_or_else(|_| self.process_runtime.new_window_workbench()),
                    };
                    Arc::new(workbench)
                }),
        )
    }

    /// Releases only one Window's Roots, Sessions, attempts, and registries.
    /// Application-wide Connection settings live under a separate owner. Every
    /// lookup below reads or removes, so closing a Window that owns no
    /// Workbench — an Editor Window — leaves the directory unchanged.
    pub(crate) async fn close_window(&self, owner_window_label: &str) -> bool {
        // Twice, and both are load-bearing. This one drains before the Roots,
        // generator and registries this Window owns are released, so a reader
        // still in flight is not left holding a Root that has gone. The one
        // after the map removal covers work admitted while that release ran.
        // `Workbench::shutdown_opens` closes its own admission first and is
        // idempotent, so the second call is free when the first already drained.
        if let Some(workbench) = self.pending_open_workbench(owner_window_label) {
            workbench.shutdown_opens().await;
        }
        self.closing_opens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(owner_window_label);
        let generator = self.generator.clone();
        let owner = owner_window_label.to_owned();
        let _ = tokio::task::spawn_blocking(move || generator.drain_window(&owner)).await;
        self.closing_generators
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(owner_window_label);
        self.release_root_ownership(owner_window_label).await;
        let workbench = self.lock_workbenches().remove(owner_window_label);
        if let Some(workbench) = &workbench {
            workbench.shutdown_opens().await;
        }
        workbench.is_some()
    }

    pub(crate) fn next_native_window_label(&self) -> String {
        let sequence = self
            .next_window_sequence
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        format!("prisena-window-{sequence}")
    }

    /// Focuses an existing path owner, binds a truly blank caller, or creates
    /// a new native Window. The canonical identity and owner map never cross
    /// IPC, and one identity decision is serialized through this method.
    pub(crate) async fn open_local_root<R: Runtime>(
        &self,
        caller: &WebviewWindow<R>,
        caller_workbench: &CallerWorkbench,
        prepared: &PreparedLocalWorkspaceRoot,
    ) -> CommandResult<OpenRootOutcome> {
        let identity = WorkspaceRootIdentity::Local(prepared.identity());
        let caller_label = caller.label().to_owned();
        debug_assert_eq!(caller_label, caller_workbench.label());
        let mut owners = self.root_owners.lock().await;

        if let Some(owner_label) = owners.by_identity.get(&identity).cloned() {
            if owner_label == caller_label {
                let root = prisena_core::current_workspace_root(caller_workbench.inner())
                    .await
                    .ok_or_else(|| "The caller Window lost its local Root binding".to_owned())?;
                return Ok(OpenRootOutcome::BoundCaller { root });
            }
            if let Some(owner_window) = caller.app_handle().get_webview_window(&owner_label) {
                owner_window
                    .set_focus()
                    .map_err(|_| "Could not focus the Window that owns this path".to_owned())?;
                return Ok(OpenRootOutcome::FocusedExisting {
                    window_id: owner_label,
                });
            }

            // A missing native Window cannot retain authority. Remove the
            // stale directory entry before making the fresh decision.
            owners.by_identity.remove(&identity);
            owners.by_window.remove(&owner_label);
            self.lock_workbenches().remove(&owner_label);
        }

        if let Some(root) = prisena_core::bind_prepared_local_workspace_root_if_blank(
            caller_workbench.inner(),
            prepared,
        )
        .await?
        {
            owners
                .by_identity
                .insert(identity.clone(), caller_label.clone());
            owners.by_window.insert(caller_label, identity);
            return Ok(OpenRootOutcome::BoundCaller { root });
        }

        // A label this directory just minted for a Workspace owner, so the
        // get-or-create lookup is the intended one.
        let window_id = self.next_native_window_label();
        let workbench = self.workbench_for_label(&window_id);
        let root = prisena_core::bind_prepared_local_workspace_root_if_blank(&workbench, prepared)
            .await?
            .ok_or_else(|| "A newly created Window was not empty".to_owned())?;
        let new_window = build_workbench_window(caller.app_handle(), &window_id);
        if new_window.is_err() {
            self.lock_workbenches().remove(&window_id);
            return Err("Could not create a Window for the selected path".to_owned());
        }
        owners
            .by_identity
            .insert(identity.clone(), window_id.clone());
        owners.by_window.insert(window_id.clone(), identity);
        Ok(OpenRootOutcome::OpenedWindow { window_id, root })
    }

    /// Applies the same one-path ownership rule to one committed Mounted Root.
    /// `newWindow` skips blank-caller binding, but an already owned Mount still
    /// focuses its sole owner rather than creating duplicate authority.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) async fn open_mounted_root<R: Runtime>(
        &self,
        caller: &WebviewWindow<R>,
        caller_workbench: &CallerWorkbench,
        prepared: &PreparedMountedWorkspaceRoot,
        disposition: OpenRootDisposition,
    ) -> CommandResult<OpenRootOutcome> {
        let identity = WorkspaceRootIdentity::Mounted(prepared.identity());
        let caller_label = caller.label().to_owned();
        debug_assert_eq!(caller_label, caller_workbench.label());
        let mut owners = self.root_owners.lock().await;

        if let Some(owner_label) = owners.by_identity.get(&identity).cloned() {
            if owner_label == caller_label {
                let root = prisena_core::current_workspace_root(caller_workbench.inner())
                    .await
                    .ok_or_else(|| "The caller Window lost its Mounted Root binding".to_owned())?;
                return Ok(OpenRootOutcome::BoundCaller { root });
            }
            if let Some(owner_window) = caller.app_handle().get_webview_window(&owner_label) {
                owner_window.set_focus().map_err(|_| {
                    "Could not focus the Window that owns this Mounted Root".to_owned()
                })?;
                return Ok(OpenRootOutcome::FocusedExisting {
                    window_id: owner_label,
                });
            }
            owners.by_identity.remove(&identity);
            owners.by_window.remove(&owner_label);
            self.lock_workbenches().remove(&owner_label);
        }

        if matches!(disposition, OpenRootDisposition::FocusOrOpen)
            && let Some(root) = prisena_core::bind_prepared_mounted_workspace_root_if_blank(
                caller_workbench.inner(),
                prepared,
            )
            .await?
        {
            owners
                .by_identity
                .insert(identity.clone(), caller_label.clone());
            owners.by_window.insert(caller_label, identity);
            return Ok(OpenRootOutcome::BoundCaller { root });
        }

        // Another shell-minted Workspace owner label.
        let window_id = self.next_native_window_label();
        let workbench = self.workbench_for_label(&window_id);
        let root =
            prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, prepared)
                .await?
                .ok_or_else(|| "A newly created Window was not empty".to_owned())?;
        let new_window = build_workbench_window(caller.app_handle(), &window_id);
        if new_window.is_err() {
            self.lock_workbenches().remove(&window_id);
            return Err("Could not create a Window for the Mounted Root".to_owned());
        }
        owners
            .by_identity
            .insert(identity.clone(), window_id.clone());
        owners.by_window.insert(window_id.clone(), identity);
        Ok(OpenRootOutcome::OpenedWindow { window_id, root })
    }

    pub(crate) async fn close_workspace_path(&self, caller: &CallerWorkbench) -> bool {
        let mut owners = self.root_owners.lock().await;
        if let Some(identity) = owners.by_window.remove(caller.label()) {
            owners.by_identity.remove(&identity);
        }
        prisena_core::close_workspace_path(caller.inner()).await
    }

    pub(crate) async fn remove_workspace_root(
        &self,
        caller: &CallerWorkbench,
        root_id: String,
    ) -> CommandResult<bool> {
        let mut owners = self.root_owners.lock().await;
        let removed = prisena_core::remove_workspace_root(caller.inner(), root_id).await?;
        if removed && let Some(identity) = owners.by_window.remove(caller.label()) {
            owners.by_identity.remove(&identity);
        }
        Ok(removed)
    }

    pub(crate) async fn release_root_ownership(&self, owner_window_label: &str) {
        let mut owners = self.root_owners.lock().await;
        if let Some(identity) = owners.by_window.remove(owner_window_label) {
            owners.by_identity.remove(&identity);
        }
    }

    /// Unbinds every Window whose runtime Root came from one of the changed or
    /// forgotten application-wide Mount specifications. Existing Sessions and
    /// retained evidence remain in those Window Workbenches.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) async fn invalidate_mounted_roots(&self, mount_ids: &[String]) -> usize {
        if mount_ids.is_empty() {
            return 0;
        }
        let owner_labels = {
            let mut owners = self.root_owners.lock().await;
            let identities = owners
                .by_identity
                .keys()
                .filter(|identity| {
                    matches!(
                        identity,
                        WorkspaceRootIdentity::Mounted(mounted)
                            if mount_ids.iter().any(|mount_id| mounted.matches_mount_id(mount_id))
                    )
                })
                .cloned()
                .collect::<Vec<_>>();
            let mut labels = Vec::with_capacity(identities.len());
            for identity in identities {
                if let Some(label) = owners.by_identity.remove(&identity) {
                    owners.by_window.remove(&label);
                    labels.push(label);
                }
            }
            labels
        };
        // Only a Window that bound a Root is in `by_window`, and a Root is
        // bound solely for a caller this directory checked or for a label it
        // minted itself, so every label here is a Workspace owner.
        for label in &owner_labels {
            let workbench = self.workbench_for_label(label);
            prisena_core::close_workspace_path(&workbench).await;
        }
        owner_labels.len()
    }

    /// Test-only stand-in for the command extractor, so a directory test can
    /// pass the same already-checked caller the IPC path produces.
    #[cfg(test)]
    pub(crate) fn caller_workbench_for_test(&self, owner_window_label: &str) -> CallerWorkbench {
        CallerWorkbench {
            label: owner_window_label.to_owned(),
            workbench: self.workbench_for_label(owner_window_label),
        }
    }

    #[cfg(test)]
    pub(crate) fn window_count(&self) -> usize {
        self.lock_workbenches().len()
    }

    fn lock_workbenches(&self) -> MutexGuard<'_, BTreeMap<String, Arc<Workbench>>> {
        self.workbenches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Routes one committed Open budget policy to every Window. Replacement
    /// affects later Open Attempts only, so an attempt already running and a
    /// published Session keep the policy version they froze.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) async fn replace_open_budget_policy(&self, policy: &OpenBudgetPolicy) {
        let workbenches: Vec<Arc<Workbench>> = {
            *self
                .open_budget_policy
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = policy.clone();
            self.lock_workbenches().values().map(Arc::clone).collect()
        };
        for workbench in workbenches {
            // A refused policy leaves that Window on its previous one rather
            // than failing the commit the user already made.
            let _ = workbench.replace_open_budget_policy(policy.clone()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_presentation_decodes_only_position_not_the_geometry_button_state() {
        // Geometry carries release evidence as well as placement. The frontend
        // must project its position before sending the presentation command.
        let geometry_pointer = serde_json::json!({
            "screenX": 1534.0,
            "screenY": 820.0,
            "primaryButtonDown": false,
        });
        let rejection = serde_json::from_value::<EditorWindowScreenPoint>(geometry_pointer)
            .err()
            .expect("an unprojected geometry pointer must not enter the strict position DTO");
        assert_eq!(
            rejection.to_string(),
            "unknown field `primaryButtonDown`, expected `screenX` or `screenY`"
        );
        println!("Rejected unprojected native geometry pointer: {rejection}");
        let position = serde_json::from_value::<EditorWindowScreenPoint>(serde_json::json!({
            "screenX": 1534.0,
            "screenY": 820.0,
        }))
        .expect("the projected position retains the admitted release coordinates");
        assert_eq!(position.screen_x, 1534.0);
        assert_eq!(position.screen_y, 820.0);
    }

    #[test]
    fn the_tab_grab_offset_admits_only_a_bounded_point_inside_a_measured_tab() {
        let rejection = serde_json::from_value::<EditorWindowTabOffset>(serde_json::json!({
            "x": 24.0,
            "y": 11.0,
            "width": 150.0,
            "height": 35.0,
            "tabId": "retained-tab",
        }))
        .err()
        .expect("the grab point carries no Tab, Session or gesture identity");
        assert_eq!(
            rejection.to_string(),
            "unknown field `tabId`, expected one of `x`, `y`, `width`, `height`"
        );
        let offset = serde_json::from_value::<EditorWindowTabOffset>(serde_json::json!({
            "x": 96.5,
            "y": 13.0,
            "width": 150.0,
            "height": 35.0,
        }))
        .expect("the projected grab point retains the drag image's offset and the Tab's size");
        assert_eq!(
            (offset.x, offset.y, offset.width, offset.height),
            (96.5, 13.0, 150.0, 35.0)
        );
        assert!(offset.is_admissible());
        for refused in [
            (-1.0, 13.0, 150.0, 35.0),
            (96.5, -0.5, 150.0, 35.0),
            (MAX_TAB_GRAB_OFFSET + 1.0, 13.0, 150.0, 35.0),
            (96.5, MAX_TAB_GRAB_OFFSET + 1.0, 150.0, 35.0),
            (f64::NAN, 13.0, 150.0, 35.0),
            (96.5, f64::INFINITY, 150.0, 35.0),
            // A Tab with no measured extent is not one a window can grow from.
            (96.5, 13.0, 0.0, 35.0),
            (96.5, 13.0, 150.0, 0.0),
            (96.5, 13.0, -150.0, 35.0),
            (96.5, 13.0, 150.0, f64::NAN),
            (96.5, 13.0, MAX_TAB_GRAB_OFFSET + 1.0, 35.0),
            (96.5, 13.0, 150.0, MAX_TAB_GRAB_OFFSET + 1.0),
        ] {
            assert!(
                !EditorWindowTabOffset {
                    x: refused.0,
                    y: refused.1,
                    width: refused.2,
                    height: refused.3,
                }
                .is_admissible(),
                "a grab outside a measured Tab must not place a Window: {refused:?}"
            );
        }
        assert!(
            EditorWindowTabOffset {
                x: 0.0,
                y: MAX_TAB_GRAB_OFFSET,
                width: MAX_TAB_GRAB_OFFSET,
                height: MAX_TAB_GRAB_OFFSET,
            }
            .is_admissible()
        );
    }

    /// ADR-0125's band: the window a released Tab grows out of is that Tab plus
    /// the chrome around it, hung from the prepared frame's own top-left.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_torn_off_window_grows_from_the_band_its_released_tab_occupied() {
        use crate::editor_window_presentation::{
            STRIP_BOTTOM, STRIP_LEFT, STRIP_TOP, TabGrabOffset, tab_band_start_frame,
        };
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let prepared = NSRect::new(NSPoint::new(448.0, 520.0), NSSize::new(1080.0, 700.0));
        let grab = TabGrabOffset {
            x: 96.0,
            y: 13.0,
            width: 150.0,
            height: 35.0,
        };
        let start = tab_band_start_frame(prepared, grab, 28.0);
        assert_eq!(start.size.width, STRIP_LEFT + 150.0 + STRIP_LEFT);
        assert_eq!(start.size.height, 28.0 + STRIP_TOP + 35.0 + STRIP_BOTTOM);
        // The same top-left, so the Tab does not move while the window grows.
        assert_eq!(start.origin.x, prepared.origin.x);
        assert_eq!(
            start.origin.y + start.size.height,
            prepared.origin.y + prepared.size.height
        );
        // ADR-0126: a fused Window's document starts at the frame's own top, so
        // the same band simply has no title band above it.
        let fused = tab_band_start_frame(prepared, grab, 0.0);
        assert_eq!(fused.size.width, start.size.width);
        assert_eq!(fused.size.height, STRIP_TOP + 35.0 + STRIP_BOTTOM);
        assert_eq!(fused.origin.x, prepared.origin.x);
        assert_eq!(
            fused.origin.y + fused.size.height,
            prepared.origin.y + prepared.size.height
        );
        // A prepared frame no larger than the band is not grown into.
        let narrow = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(40.0, 32.0));
        assert_eq!(
            tab_band_start_frame(narrow, grab, 28.0),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(40.0, 32.0))
        );
    }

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
        let directory = NativeWindowDirectory::default();
        assert!(directory.register_warm_editor_window("prisena-editor-1".into(), "main".into()));
        assert!(!directory.register_warm_editor_window("prisena-editor-2".into(), "main".into()));
        assert!(directory.register_warm_editor_window("prisena-editor-3".into(), "other".into()));
        assert!(!directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(directory.can_manage_window("main", "prisena-editor-1", false));
        assert!(directory.can_present_editor_window("main", "prisena-editor-1"));
        assert!(!directory.can_present_editor_window("other", "prisena-editor-1"));
        assert!(!directory.can_present_editor_window("main", "main"));
        assert_eq!(directory.window_count(), 0);

        directory.finish_editor_presentation("prisena-editor-1");
        assert!(directory.can_manage_window("main", "prisena-editor-1", true));
        assert!(!directory.can_present_editor_window("main", "prisena-editor-1"));
        assert!(directory.register_warm_editor_window("prisena-editor-2".into(), "main".into()));
        directory.claim_editor_close("prisena-editor-2");
        assert!(!directory.can_present_editor_window("main", "prisena-editor-2"));
        assert!(directory.register_warm_editor_window("prisena-editor-4".into(), "main".into()));
        assert_eq!(
            directory.take_editor_windows("main"),
            ["prisena-editor-1", "prisena-editor-2", "prisena-editor-4"]
        );
        assert!(!directory.is_warm_editor_window("prisena-editor-2"));
        assert!(!directory.is_warm_editor_window("prisena-editor-4"));
        assert!(directory.is_warm_editor_window("prisena-editor-3"));
        directory.forget_editor_window("prisena-editor-3");
        assert!(!directory.is_warm_editor_window("prisena-editor-3"));
        assert_eq!(directory.window_count(), 0);
    }

    #[test]
    fn owner_shutdown_revokes_a_hidden_windows_presentation_before_native_dispatch() {
        for closes in ["open", "generator", "process"] {
            let directory = NativeWindowDirectory::default();
            assert!(
                directory.register_warm_editor_window("prisena-editor-1".into(), "main".into())
            );
            assert!(directory.can_present_editor_window("main", "prisena-editor-1"));
            match closes {
                "open" => {
                    directory.claim_open_close("main");
                }
                "generator" => {
                    directory.claim_generator_close("main");
                }
                _ => {
                    directory.claim_open_shutdown();
                }
            }
            assert!(!directory.can_present_editor_window("main", "prisena-editor-1"));
            assert!(directory.is_warm_editor_window("prisena-editor-1"));
            assert_eq!(directory.window_count(), 0);
        }
    }

    #[test]
    fn hidden_editor_focus_cannot_change_the_native_menu_target() {
        use tauri::Listener;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let directory = NativeWindowDirectory::default();
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let owner = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let collected = events.clone();
        owner.listen("prisena:workspace-window-event", move |event| {
            collected.lock().unwrap().push(event.payload().to_owned());
        });
        assert!(directory.register_warm_editor_window("prisena-editor-1".into(), "main".into()));
        *directory.focused_native_window.lock().unwrap() = Some("main".into());
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        assert!(events.lock().unwrap().is_empty());
        assert_eq!(
            directory.focused_window_menu_target(app.handle()),
            Some(("main".into(), "main".into()))
        );
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Closed,
        );
        assert_eq!(
            events.lock().unwrap().as_slice(),
            [r#"{"kind":"closed","nativeLabel":"prisena-editor-1"}"#]
        );
        assert_eq!(directory.window_count(), 0);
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
        let directory = NativeWindowDirectory::default();
        directory.editor_windows.lock().unwrap().extend([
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
        assert_eq!(directory.window_count(), 0);
    }

    #[tokio::test]
    async fn native_management_commands_route_without_allocating_another_workbench() {
        use serde_json::json;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
        use tauri::webview::InvokeRequest;

        let directory = NativeWindowDirectory::default();
        let retained_workbench = directory.workbench_for_label("main");
        directory.editor_windows.lock().unwrap().extend([
            ("prisena-editor-1".to_owned(), "main".to_owned()),
            ("prisena-editor-2".to_owned(), "other".to_owned()),
        ]);
        let app = mock_builder()
            .manage(directory.clone())
            .invoke_handler(tauri::generate_handler![
                present_editor_window,
                focus_workspace_window,
                close_editor_window
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        let owner = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let _editor = WebviewWindowBuilder::new(&app, "prisena-editor-1", WebviewUrl::default())
            .build()
            .unwrap();
        let _foreign = WebviewWindowBuilder::new(&app, "prisena-editor-2", WebviewUrl::default())
            .build()
            .unwrap();
        let invoke = |command: &str, target: &str| {
            get_ipc_response(
                &owner,
                InvokeRequest {
                    cmd: command.to_owned(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: InvokeBody::Json(json!({ "nativeLabel": target })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.to_owned(),
                },
            )
            .unwrap()
            .deserialize::<bool>()
            .unwrap()
        };
        assert!(invoke("focus_workspace_window", "main"));
        assert!(invoke("focus_workspace_window", "prisena-editor-1"));
        assert!(!invoke("present_editor_window", "main"));
        assert!(!invoke("present_editor_window", "prisena-editor-1"));
        assert!(!invoke("present_editor_window", "prisena-editor-2"));
        assert!(directory.register_warm_editor_window("prisena-editor-warm".into(), "main".into()));
        assert!(!invoke("focus_workspace_window", "prisena-editor-warm"));
        assert!(!invoke("present_editor_window", "prisena-editor-warm"));
        assert!(directory.is_warm_editor_window("prisena-editor-warm"));
        assert!(!invoke("focus_workspace_window", "prisena-editor-2"));
        assert!(!invoke("close_editor_window", "main"));
        assert!(!invoke("close_editor_window", "prisena-editor-2"));
        assert!(!invoke("close_editor_window", "prisena-editor-stale"));
        assert!(invoke("close_editor_window", "prisena-editor-1"));
        assert!(!invoke("close_editor_window", "prisena-editor-1"));
        assert!(app.get_webview_window("main").is_some());
        assert!(app.get_webview_window("prisena-editor-2").is_some());
        assert_eq!(directory.window_count(), 1);
        assert!(Arc::ptr_eq(
            &retained_workbench,
            &directory.workbench_for_label("main")
        ));
    }

    #[test]
    fn native_window_events_reach_only_the_logical_workspace_owner() {
        use tauri::Listener;
        use tauri::test::{mock_builder, mock_context, noop_assets};

        let directory = NativeWindowDirectory::default();
        directory
            .editor_windows
            .lock()
            .unwrap()
            .insert("prisena-editor-1".to_owned(), "main".to_owned());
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
            owner_events
                .lock()
                .unwrap()
                .push(event.payload().to_owned());
        });
        let foreign_events = Arc::new(Mutex::new(Vec::new()));
        let captured_foreign = foreign_events.clone();
        foreign.listen("prisena:workspace-window-event", move |event| {
            captured_foreign
                .lock()
                .unwrap()
                .push(event.payload().to_owned());
        });
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Closed,
        );
        directory.forget_editor_window("prisena-editor-1");
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        assert_eq!(
            events.lock().unwrap().as_slice(),
            [
                r#"{"kind":"focused","nativeLabel":"prisena-editor-1"}"#,
                r#"{"kind":"closed","nativeLabel":"prisena-editor-1"}"#,
            ]
        );
        assert!(foreign_events.lock().unwrap().is_empty());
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

    /// An Editor Window owns no Workbench, so closing one must not create the
    /// empty Workbench that a get-or-create lookup would leave behind.
    #[tokio::test]
    async fn closing_an_editor_window_does_not_grow_a_workbench() {
        let directory = NativeWindowDirectory::default();
        directory.workbench_for_label("main");
        let child = format!("{EDITOR_WINDOW_LABEL_PREFIX}prisena-window-1");
        directory
            .editor_windows
            .lock()
            .unwrap()
            .insert(child.clone(), "main".to_owned());

        assert!(!directory.close_window(&child).await);
        directory.forget_editor_window(&child);

        assert_eq!(directory.window_count(), 1);
        assert!(directory.editor_windows.lock().unwrap().is_empty());
    }

    /// Forgetting the child leaves the owner's own Workbench and the entries
    /// of its remaining children alone.
    #[test]
    fn forgetting_one_editor_window_keeps_its_owner_and_siblings() {
        let directory = NativeWindowDirectory::default();
        let owner = directory.workbench_for_label("main");
        {
            let mut editor_windows = directory.editor_windows.lock().unwrap();
            editor_windows.insert("prisena-editor-1".to_owned(), "main".to_owned());
            editor_windows.insert("prisena-editor-2".to_owned(), "main".to_owned());
        }

        directory.forget_editor_window("prisena-editor-1");
        directory.forget_editor_window("main");

        let editor_windows = directory.editor_windows.lock().unwrap();
        assert_eq!(editor_windows.len(), 1);
        assert_eq!(
            editor_windows.get("prisena-editor-2").map(String::as_str),
            Some("main")
        );
        drop(editor_windows);
        assert!(Arc::ptr_eq(&owner, &directory.workbench_for_label("main")));
        assert_eq!(directory.window_count(), 1);
    }

    #[test]
    fn accepting_workspace_close_releases_only_its_children_before_destruction() {
        let directory = NativeWindowDirectory::default();
        {
            let mut editors = directory.editor_windows.lock().unwrap();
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
        assert_eq!(directory.window_count(), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_geometry_labels_never_include_another_workspace() {
        let directory = NativeWindowDirectory::default();
        {
            let mut editors = directory.editor_windows.lock().unwrap();
            editors.insert("prisena-editor-1".to_owned(), "main".to_owned());
            editors.insert("prisena-editor-2".to_owned(), "prisena-window-1".to_owned());
        }
        assert_eq!(
            directory.workspace_window_labels("main"),
            ["prisena-editor-1", "main"]
        );
        assert_eq!(directory.window_count(), 0);
    }

    /// The requested Window is honoured only for the caller's own registered
    /// child; anything else presents on the owner instead of failing the Open.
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
            // Another Workspace owner's child.
            Some("prisena-editor-2"),
            // Never registered, or already forgotten when its Window closed.
            Some("prisena-editor-9"),
            // A Workspace owner label, including the caller's own.
            Some("prisena-window-1"),
            Some("main"),
            Some(""),
            // The Window that asked was the owner itself.
            None,
        ] {
            assert_eq!(presenting_window_label("main", requested, owner), None);
        }
    }

    /// A child never invokes these commands, but the owner of one child must
    /// not be able to present on a sibling Workspace owner's child either.
    #[test]
    fn presentation_follows_the_registry_rather_than_the_requested_namespace() {
        let registry =
            BTreeMap::from([("prisena-editor-2".to_owned(), "prisena-window-1".to_owned())]);
        let owner = |label: &str| registry.get(label).cloned();
        assert_eq!(
            presenting_window_label("prisena-window-1", Some("prisena-editor-2"), owner),
            Some("prisena-editor-2".to_owned()),
        );
        assert_eq!(
            presenting_window_label("main", Some("prisena-editor-2"), owner),
            None,
        );
    }

    use prisena_core::application_preferences::EffectiveOpenBudget;
    use prisena_core::open_budget_config::open_budget_policy;

    const MEBIBYTE: u64 = 1024 * 1024;

    fn committed_policy(process_sessions: u32) -> OpenBudgetPolicy {
        open_budget_policy(EffectiveOpenBudget {
            session_retained_mib: 192,
            process_retained_mib: 512,
            process_sessions,
            open_deadline_seconds: 45,
        })
    }

    /// Opening & Resources applies natively rather than in the WebView, so a
    /// commit has to reach every Window that already exists.
    #[tokio::test]
    async fn a_committed_policy_reaches_every_open_window() {
        let directory = NativeWindowDirectory::default();
        let first = directory.workbench_for_label("window-1");
        let second = directory.workbench_for_label("window-2");
        assert_eq!(first.open_budget_policy().await.process.sessions, 32);
        assert_eq!(second.open_budget_policy().await.process.sessions, 32);

        directory
            .replace_open_budget_policy(&committed_policy(8))
            .await;

        for workbench in [&first, &second] {
            let policy = workbench.open_budget_policy().await;
            assert_eq!(policy.process.sessions, 8);
            assert_eq!(policy.common.session_retained_bytes, 192 * MEBIBYTE);
            assert_eq!(policy.common.deadline_millis, 45_000);
        }
    }

    /// A Window opened after the commit must not start on the defaults.
    #[tokio::test]
    async fn a_window_opened_later_adopts_the_committed_policy() {
        let directory = NativeWindowDirectory::default();
        directory
            .replace_open_budget_policy(&committed_policy(4))
            .await;

        let opened_later = directory.workbench_for_label("window-late");
        assert_eq!(opened_later.open_budget_policy().await.process.sessions, 4);
    }

    /// Closing one Window releases only its own Workbench; the rest keep the
    /// policy they adopted.
    #[tokio::test]
    async fn closing_one_window_leaves_the_others_on_the_committed_policy() {
        let directory = NativeWindowDirectory::default();
        let kept = directory.workbench_for_label("window-kept");
        directory.workbench_for_label("window-closed");
        directory
            .replace_open_budget_policy(&committed_policy(6))
            .await;

        assert!(directory.close_window("window-closed").await);
        assert_eq!(kept.open_budget_policy().await.process.sessions, 6);

        // Reopening that label gets a fresh Workbench on the committed policy.
        let reopened = directory.workbench_for_label("window-closed");
        assert_eq!(reopened.open_budget_policy().await.process.sessions, 6);
    }
}
