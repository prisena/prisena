//! Native-only whole-source and explicit root-plus-metadata selection.
//! Dialog paths never become authority in an adapter payload or WebView request.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use prisena_core::host_api::{
    LocalOpenSourceRequest, LocalOpenSourceResponse, LocalPickKind, LocalSourceSelectionKind,
};
use prisena_core::workspace_root::{WorkspaceFormatRecognition, WorkspaceFormatRecognizer};
use prisena_core::{LocalSourceSelection, Workbench, WorkspaceSourceSelection};
use prisena_format_plugin_host::contract::{InspectionTargetShapeV1, function_format};
use prisena_format_plugin_host::open_without_links;
use tauri::{AppHandle, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::{format_plugin_runtime::FormatPluginRuntime, native_shell_copy};

const MAX_PENDING_PICKERS: usize = 64;
const MAX_EARLY_CANCELLATIONS: usize = 64;
const MAX_COMPLETED_PICKERS: usize = 64;
type PickerKey = (String, String);
type PickerState = Arc<Mutex<bool>>;
#[derive(Default)]
struct PickerRegistry {
    pending: BTreeMap<PickerKey, PickerState>,
    early_cancellations: BTreeSet<PickerKey>,
    completed: VecDeque<PickerKey>,
    overflowed: bool,
}
impl PickerRegistry {
    fn completed(&mut self, key: &PickerKey) {
        if !self.completed.contains(key) {
            if self.completed.len() == MAX_COMPLETED_PICKERS {
                self.completed.pop_front();
            }
            self.completed.push_back(key.clone());
        }
    }
}
static PICKERS: LazyLock<Mutex<PickerRegistry>> =
    LazyLock::new(|| Mutex::new(PickerRegistry::default()));

pub(crate) struct PickerGuard {
    key: PickerKey,
    state: PickerState,
}
impl PickerGuard {
    pub(crate) fn reserve(workbench: &Workbench, request: &str) -> Result<Self, String> {
        if !prisena_format_plugin_host::contract::grpc::valid_wire_id(request, 96) {
            return Err(r#"{"code":"invalidIdentity","subject":"open-request"}"#.into());
        }
        let key = (workbench.window_id().to_owned(), request.to_owned());
        let mut pickers = PICKERS.lock().map_err(|_| "localPickerStateUnavailable")?;
        // Retirement fences the Workbench before taking this registry lock.
        // Checking while locked prevents registration after owner retirement.
        if workbench
            .opening_dispatch_started(request)
            .map_err(super::host::command_error)?
        {
            return Err("localPickerRequestConflict".into());
        }
        if pickers.pending.contains_key(&key) || pickers.completed.contains(&key) {
            return Err("localPickerRequestConflict".into());
        }
        if pickers.early_cancellations.remove(&key) {
            pickers.completed(&key);
            return Ok(Self {
                key,
                state: Arc::new(Mutex::new(true)),
            });
        }
        if pickers.overflowed {
            return Err(native_shell_copy::PICKER_RESTART_REQUIRED.into());
        }
        if pickers.pending.len() >= MAX_PENDING_PICKERS
            || pickers.early_cancellations.len() >= MAX_EARLY_CANCELLATIONS
        {
            return Err("localPickerCapacityExceeded".into());
        }
        let state = Arc::new(Mutex::new(false));
        pickers.pending.insert(key.clone(), Arc::clone(&state));
        Ok(Self { key, state })
    }
    pub(crate) fn canceled(&self) -> Result<bool, String> {
        self.state
            .lock()
            .map(|state| *state)
            .map_err(|_| "localPickerStateUnavailable".into())
    }
    /// Serialize every pre-dispatch source installation with cancellation.
    /// The guard also spans asynchronous preparation; it carries no authority.
    pub(crate) fn accept_source<T>(
        &self,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let canceled = self
            .state
            .lock()
            .map_err(|_| "localPickerStateUnavailable")?;
        if *canceled {
            return Err("localSourceAcceptanceCanceled".into());
        }
        action()
    }
    fn accept(
        &self,
        action: impl FnOnce() -> Result<LocalOpenSourceResponse, String>,
    ) -> Result<LocalOpenSourceResponse, String> {
        let canceled = self
            .state
            .lock()
            .map_err(|_| "localPickerStateUnavailable")?;
        if *canceled {
            return Ok(LocalOpenSourceResponse::Canceled);
        }
        action()
    }
}
impl Drop for PickerGuard {
    fn drop(&mut self) {
        if let Ok(mut pickers) = PICKERS.lock()
            && pickers
                .pending
                .get(&self.key)
                .is_some_and(|state| Arc::ptr_eq(state, &self.state))
        {
            pickers.pending.remove(&self.key);
            pickers.completed(&self.key);
        }
    }
}

/// Owner retirement follows Workbench.fence, so no late source can install.
pub(crate) fn retire_owner(window: &str) {
    let states = if let Ok(mut registry) = PICKERS.lock() {
        let states = registry
            .pending
            .iter()
            .filter(|(key, _)| key.0 == window)
            .map(|(_, state)| Arc::clone(state))
            .collect::<Vec<_>>();
        registry.pending.retain(|key, _| key.0 != window);
        registry.early_cancellations.retain(|key| key.0 != window);
        registry.completed.retain(|key| key.0 != window);
        states
    } else {
        Vec::new()
    };
    for state in states {
        if let Ok(mut canceled) = state.lock() {
            *canceled = true;
        }
    }
}

/// Called only after the native host has fenced and shut down every Workbench.
/// A Window retirement does not reset the process-wide overflow latch.
pub(crate) fn shutdown() {
    let states = if let Ok(mut registry) = PICKERS.lock() {
        std::mem::take(&mut *registry)
            .pending
            .into_values()
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    for state in states {
        if let Ok(mut canceled) = state.lock() {
            *canceled = true;
        }
    }
}

/// Serializes the unit tests that depend on the process-wide `PICKERS`
/// registry or reset it. `shutdown` resets the registry for the whole process,
/// and a Host test that shuts a `SelectedHostState` down reaches it without
/// owning a picker, so it must hold this guard too: a reset between a picker
/// test's `reserve` and `accept` cancels that test's own guard. A failed test
/// must not fail the rest, so the lock is poison-tolerant.
#[cfg(test)]
pub(crate) fn serial_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn cancel(workbench: &Workbench, request: &str) -> Result<bool, String> {
    let key = (workbench.window_id().to_owned(), request.to_owned());
    let state = {
        let mut registry = PICKERS.lock().map_err(|_| "localPickerStateUnavailable")?;
        if let Some(state) = registry.pending.get(&key) {
            Some(Arc::clone(state))
        } else {
            let disposed = workbench
                .close_pending_opening(request)
                .map_err(super::host::command_error)?;
            if disposed || registry.completed.contains(&key) {
                return Ok(disposed);
            }
            if workbench
                .opening_dispatch_started(request)
                .map_err(super::host::command_error)?
            {
                return Ok(false);
            }
            if registry.overflowed {
                return Err(native_shell_copy::PICKER_RESTART_REQUIRED.into());
            }
            if registry.early_cancellations.len() >= MAX_EARLY_CANCELLATIONS
                && !registry.early_cancellations.contains(&key)
            {
                registry.overflowed = true;
                return Err(native_shell_copy::PICKER_RESTART_REQUIRED.into());
            }
            registry.early_cancellations.insert(key);
            return Ok(true);
        }
    };
    if let Some(state) = state {
        let mut canceled = state.lock().map_err(|_| "localPickerStateUnavailable")?;
        *canceled = true;
        workbench
            .close_pending_opening(request)
            .map_err(super::host::command_error)?;
        Ok(true)
    } else {
        unreachable!("missing picker returns while registry is locked")
    }
}

/// The WebView's source form must match this exact admitted local Open.
/// Remote selection retains its existing Session Source Authority policy.
pub(crate) fn validate_workspace_source_shape(
    selection: &WorkspaceSourceSelection,
    validate: impl FnOnce(InspectionTargetShapeV1) -> Result<(), String>,
) -> Result<(), String> {
    let shape = match selection {
        WorkspaceSourceSelection::StandaloneFile { .. } => InspectionTargetShapeV1::File,
        WorkspaceSourceSelection::TableRoot { .. }
        | WorkspaceSourceSelection::TableRootWithMetadata { .. } => {
            InspectionTargetShapeV1::Directory
        }
    };
    validate(shape)
}

struct ChosenRoot {
    path: PathBuf,
    descriptor: File,
    directory: bool,
}
impl ChosenRoot {
    fn observe(path: &Path, directory: bool) -> Result<Self, String> {
        if !directory {
            let (path, descriptor) =
                prisena_format_plugin_host::open_selected_standalone_file(path)
                    .map_err(|_| "openPickerUnavailable")?;
            return Ok(Self {
                path,
                descriptor,
                directory,
            });
        }
        let observed = std::fs::symlink_metadata(path).map_err(|_| "openPickerUnavailable")?;
        if observed.file_type().is_symlink()
            || observed.is_dir() != directory
            || (!directory && !observed.is_file())
        {
            return Err("openPickerUnavailable".into());
        }
        let path = path.canonicalize().map_err(|_| "openPickerUnavailable")?;
        let descriptor =
            open_without_links(&path, directory).map_err(|_| "openPickerUnavailable")?;
        Ok(Self {
            path,
            descriptor,
            directory,
        })
    }
    fn validate(&self, metadata: Option<&Path>) -> Result<(), String> {
        let expected = self
            .descriptor
            .metadata()
            .map_err(|_| "openPickerSourceChanged")?;
        let current = open_without_links(&self.path, self.directory)
            .and_then(|f| f.metadata())
            .map_err(|_| "openPickerSourceChanged")?;
        if expected.dev() != current.dev() || expected.ino() != current.ino() {
            return Err("openPickerSourceChanged".into());
        }
        if let Some(metadata) = metadata {
            if !self.directory || metadata == self.path || !metadata.starts_with(&self.path) {
                return Err("metadataOutsideSelectedRoot".into());
            }
            open_without_links(metadata, false).map_err(|_| "metadataOutsideSelectedRoot")?;
        }
        let after = open_without_links(&self.path, self.directory)
            .and_then(|f| f.metadata())
            .map_err(|_| "openPickerSourceChanged")?;
        if after.dev() != expected.dev() || after.ino() != expected.ino() {
            return Err("openPickerSourceChanged".into());
        }
        Ok(())
    }
}

struct ChosenPaths {
    root: ChosenRoot,
    metadata: Option<PathBuf>,
}
fn choose_paths(
    kind: LocalPickKind,
    workspace_root: Option<PathBuf>,
    mut directory: impl FnMut(bool) -> Result<Option<PathBuf>, String>,
    mut file: impl FnMut(Option<&Path>) -> Result<Option<PathBuf>, String>,
) -> Result<Option<ChosenPaths>, String> {
    if workspace_root.is_some() && kind != LocalPickKind::TableWithMetadata {
        return Err("invalidMetadataWorkspaceSelection".into());
    }
    let path = match kind {
        LocalPickKind::File => file(None)?,
        LocalPickKind::Directory => directory(false)?,
        LocalPickKind::TableWithMetadata => match workspace_root {
            Some(root) => Some(root),
            None => directory(true)?,
        },
    };
    let Some(path) = path else {
        return Ok(None);
    };
    let root = ChosenRoot::observe(&path, kind != LocalPickKind::File)?;
    let metadata = if kind == LocalPickKind::TableWithMetadata {
        let Some(metadata) = file(Some(&root.path))? else {
            return Ok(None);
        };
        Some(metadata)
    } else {
        None
    };
    Ok(Some(ChosenPaths { root, metadata }))
}

pub(crate) async fn pick<R: Runtime>(
    app: AppHandle<R>,
    parent: WebviewWindow<R>,
    workbench: Arc<Workbench>,
    recognizer: FormatPluginRuntime,
    request: LocalOpenSourceRequest,
) -> Result<LocalOpenSourceResponse, String> {
    let guard = PickerGuard::reserve(&workbench, &request.open_request_id)?;
    if guard.canceled()? {
        return Ok(LocalOpenSourceResponse::Canceled);
    }
    tokio::task::spawn_blocking(move || {
        if request.workspace_entry.is_some() && request.kind != LocalPickKind::TableWithMetadata {
            return Err("invalidMetadataWorkspaceSelection".into());
        }
        let workspace_root = request
            .workspace_entry
            .as_ref()
            .map(|entry| {
                workbench
                    .workspace()
                    .resolve_local_picker_directory(
                        &entry.root_id,
                        &entry.entry_id,
                        entry.generation,
                    )
                    .map_err(super::host::command_error)
            })
            .transpose()?;
        let selected = choose_paths(
            request.kind,
            workspace_root,
            |metadata| {
                if guard.canceled()? {
                    return Ok(None);
                }
                app.dialog()
                    .file()
                    .set_parent(&parent)
                    .set_title(if metadata {
                        native_shell_copy::OPEN_TABLE_ROOT
                    } else {
                        native_shell_copy::OPEN_FOLDER
                    })
                    .blocking_pick_folder()
                    .map(|p| p.into_path().map_err(|_| "openPickerNonLocal".into()))
                    .transpose()
            },
            |root| {
                if guard.canceled()? {
                    return Ok(None);
                }
                let dialog = app.dialog().file().set_parent(&parent);
                let dialog = if let Some(root) = root {
                    dialog
                        .set_directory(root)
                        .set_title(native_shell_copy::OPEN_TABLE_METADATA)
                } else {
                    dialog.set_title(native_shell_copy::OPEN_FILE)
                };
                dialog
                    .blocking_pick_file()
                    .map(|p| p.into_path().map_err(|_| "openPickerNonLocal".into()))
                    .transpose()
            },
        )?;
        let Some(selected) = selected else {
            return Ok(LocalOpenSourceResponse::Canceled);
        };
        guard.accept(|| {
            if let Some(entry) = &request.workspace_entry {
                let current = workbench
                    .workspace()
                    .resolve_local_picker_directory(
                        &entry.root_id,
                        &entry.entry_id,
                        entry.generation,
                    )
                    .map_err(super::host::command_error)?;
                if current != selected.root.path {
                    return Err("openPickerSourceChanged".into());
                }
            }
            accept(&workbench, &recognizer, &request, &selected)
        })
    })
    .await
    .map_err(|_| "openPickerFailed".to_owned())?
}

fn accept(
    workbench: &Workbench,
    recognizer: &FormatPluginRuntime,
    request: &LocalOpenSourceRequest,
    selected: &ChosenPaths,
) -> Result<LocalOpenSourceResponse, String> {
    selected.root.validate(selected.metadata.as_deref())?;
    let canonical = &selected.root.path;
    let display_path = canonical.to_string_lossy().into_owned();
    let (Some(parent), Some(name)) = (canonical.parent(), canonical.file_name()) else {
        return Ok(LocalOpenSourceResponse::NotRecognized { display_path });
    };
    let format_id = if request.kind == LocalPickKind::TableWithMetadata {
        // Explicit format/root/file intent supports nonconventional layouts.
        // No marker, filename order or metadata content chooses an authority.
        if request.operation_keys.len() != 1 {
            return Err("ambiguousMetadataPluginSelection".into());
        }
        request.operation_keys.keys().next().unwrap().clone()
    } else {
        let bound = recognizer
            .bind_local_root(parent)
            .map_err(|_| "formatPluginRecognizerUnavailable")?;
        match bound.recognize(Path::new(name)) {
            WorkspaceFormatRecognition::NotTarget => {
                return Ok(LocalOpenSourceResponse::NotRecognized { display_path });
            }
            WorkspaceFormatRecognition::Unavailable { code, retryable } => {
                return Ok(LocalOpenSourceResponse::Unavailable {
                    display_path,
                    code,
                    retryable,
                });
            }
            WorkspaceFormatRecognition::Candidate { format_id } => format_id,
        }
    };
    let operation = request
        .operation_keys
        .get(&format_id)
        .ok_or("formatPluginOperationUnavailable")?;
    let implementation = recognizer.select_operation(
        operation,
        request.worker_group_ids.get(&format_id).map(String::as_str),
    )?;
    if function_format(implementation.function_id()) != Some(format_id.as_str()) {
        return Err("formatPluginSourceSelectionMismatch".into());
    }
    recognizer.validate_local_source_shape(
        &implementation,
        if selected.root.directory {
            InspectionTargetShapeV1::Directory
        } else {
            InspectionTargetShapeV1::File
        },
    )?;
    let (selection, selection_kind) = match selected.metadata.as_deref() {
        Some(metadata) => (
            LocalSourceSelection::TableRootWithMetadata {
                root: canonical,
                metadata,
            },
            LocalSourceSelectionKind::TableRootWithMetadata,
        ),
        None if selected.root.directory => (
            LocalSourceSelection::TableRoot(canonical),
            LocalSourceSelectionKind::TableRoot,
        ),
        None => (
            LocalSourceSelection::StandaloneFile(canonical),
            LocalSourceSelectionKind::StandaloneFile,
        ),
    };
    let reference = workbench
        .accept_local_source_qualified(&implementation, &request.open_request_id, selection)
        .map_err(super::host::command_error)?;
    Ok(LocalOpenSourceResponse::Accepted {
        source_reference: reference,
        format_id,
        selection: selection_kind,
        display_name: name.to_string_lossy().into_owned(),
        display_path,
        // The exact metadata path travels only in native SourceAuthority.
        metadata_relative_path: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_chooser_cancel_does_not_return_any_source_tuple() {
        let temp = tempfile::tempdir().unwrap();
        let mut second = 0;
        let result = choose_paths(
            LocalPickKind::TableWithMetadata,
            None,
            |_| Ok(Some(temp.path().to_owned())),
            |root| {
                assert!(root.is_some());
                second += 1;
                Ok(None)
            },
        )
        .unwrap();
        assert!(result.is_none());
        assert_eq!(second, 1);
        let first = choose_paths(
            LocalPickKind::TableWithMetadata,
            None,
            |_| Ok(None),
            |_| panic!("no file picker after canceled root"),
        )
        .unwrap();
        assert!(first.is_none());
    }
    #[test]
    fn explicit_metadata_is_regular_contained_and_never_infers_a_parent_root() {
        let temp = tempfile::tempdir().unwrap();
        let root_path = temp.path().canonicalize().unwrap();
        std::fs::create_dir(root_path.join("metadata")).unwrap();
        let file = root_path.join("metadata/current.json");
        std::fs::write(&file, b"{}").unwrap();
        let root = ChosenRoot::observe(&root_path, true).unwrap();
        root.validate(Some(&file)).unwrap();
        assert!(root.validate(Some(&root_path)).is_err());
        let metadata_root = ChosenRoot::observe(&root_path.join("metadata"), true).unwrap();
        assert!(
            metadata_root
                .validate(Some(&root_path.join("outside.json")))
                .is_err()
        );
        let outside = tempfile::NamedTempFile::new().unwrap();
        assert!(root.validate(Some(outside.path())).is_err());
        std::os::unix::fs::symlink(&file, root_path.join("link.json")).unwrap();
        assert!(root.validate(Some(&root_path.join("link.json"))).is_err());
        std::os::unix::fs::symlink(root_path.join("metadata"), root_path.join("linked")).unwrap();
        assert!(
            root.validate(Some(&root_path.join("linked/current.json")))
                .is_err()
        );
    }
    #[test]
    fn a_root_changed_while_metadata_is_chosen_cannot_be_accepted() {
        let temp = tempfile::tempdir().unwrap();
        let root_path = temp.path().join("table");
        std::fs::create_dir(&root_path).unwrap();
        let root = ChosenRoot::observe(&root_path, true).unwrap();
        std::fs::rename(&root_path, temp.path().join("old")).unwrap();
        std::fs::create_dir(&root_path).unwrap();
        assert!(root.validate(None).is_err());
    }
    #[test]
    fn explorer_root_context_skips_root_chooser_and_does_not_fabricate_an_entry() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let metadata = root.join("metadata.json");
        std::fs::write(&metadata, b"{}").unwrap();
        let selected = choose_paths(
            LocalPickKind::TableWithMetadata,
            Some(root.clone()),
            |_| panic!("already selected root"),
            |_| Ok(Some(metadata.clone())),
        )
        .unwrap()
        .unwrap();
        assert_eq!(selected.root.path, root);
        assert_eq!(selected.metadata, Some(metadata));
    }
    #[test]
    fn cancel_fences_acceptance_and_releases_only_undispatched_sources() {
        let _serial = serial_test_guard();
        let workbench = Arc::new(prisena_core::ProcessWorkbenchRuntime::default())
            .create_workbench("picker-test-window")
            .unwrap();
        let guard = PickerGuard::reserve(&workbench, "picker-test-open").unwrap();
        assert!(cancel(&workbench, "picker-test-open").unwrap());
        assert!(matches!(
            guard
                .accept(|| panic!("canceled picker cannot install a source"))
                .unwrap(),
            LocalOpenSourceResponse::Canceled
        ));
        drop(guard);
        assert!(!cancel(&workbench, "picker-test-open").unwrap());
    }
    #[test]
    fn picker_registry_is_bounded_and_drop_releases_its_reservation() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("bounded-picker-window").unwrap();
        let mut guards = Vec::new();
        for index in 0..MAX_PENDING_PICKERS {
            // Other tests may own one request concurrently; a capacity refusal
            // is legitimate at the fixed global ceiling.
            match PickerGuard::reserve(&workbench, &format!("request-{index}")) {
                Ok(guard) => guards.push(guard),
                Err(error) => {
                    assert_eq!(error, "localPickerCapacityExceeded");
                    break;
                }
            }
        }
        assert!(PickerGuard::reserve(&workbench, "past-capacity").is_err());
        drop(guards);
        let restored = PickerGuard::reserve(&workbench, "after-drop").unwrap();
        drop(restored);
    }

    #[test]
    fn owner_close_and_cancel_after_acceptance_leave_no_pending_source() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("closed-picker-window").unwrap();
        let temp = tempfile::tempdir().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "pending-source",
                LocalSourceSelection::TableRoot(temp.path()),
            )
            .unwrap();
        assert!(cancel(&workbench, "pending-source").unwrap());
        assert!(!workbench.close_pending_opening("pending-source").unwrap());
        let guard = PickerGuard::reserve(&workbench, "closed-source").unwrap();
        workbench.fence();
        retire_owner(workbench.window_id());
        assert!(matches!(
            guard
                .accept(|| panic!("retired owner cannot accept a tuple"))
                .unwrap(),
            LocalOpenSourceResponse::Canceled
        ));
        assert!(PickerGuard::reserve(&workbench, "late-source").is_err());
        workbench.shutdown().unwrap();
    }

    #[test]
    fn cancel_racing_acceptance_closes_the_installed_tuple_before_returning() {
        use std::cell::Cell;
        use std::time::Duration;

        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = Arc::new(process.create_workbench("accept-race-window").unwrap());
        let guard = PickerGuard::reserve(&workbench, "accept-race").unwrap();
        let temp = tempfile::tempdir().unwrap();
        let (entered, start) = std::sync::mpsc::channel();
        let other = Arc::clone(&workbench);
        let canceler = std::thread::spawn(move || {
            // The acceptance closure owns `entered`. `accept` drops the closure
            // unrun when the guard is already canceled, which disconnects this
            // wait at once instead of leaving the test blocked in `join` while
            // it holds the serial lock; the timeout only bounds a closure that
            // never finishes starting.
            start
                .recv_timeout(Duration::from_secs(10))
                .map(|()| cancel(&other, "accept-race").unwrap())
        });
        let ran = Cell::new(false);
        let (ran_in, installing, root) = (&ran, &*workbench, temp.path());
        let accepted = guard.accept(move || {
            ran_in.set(true);
            entered.send(()).unwrap();
            installing
                .accept_local_source(
                    "lifecycle.open",
                    "accept-race",
                    LocalSourceSelection::TableRoot(root),
                )
                .map_err(super::super::host::command_error)?;
            Ok(LocalOpenSourceResponse::Canceled)
        });
        let canceled = canceler.join().unwrap();
        assert!(
            ran.get(),
            "accept skipped its closure: the guard was canceled before acceptance ({canceled:?})"
        );
        accepted.unwrap();
        assert!(canceled.expect("the canceler never saw the acceptance start"));
        assert!(!workbench.close_pending_opening("accept-race").unwrap());
    }
    #[test]
    fn cancel_before_native_reservation_prevents_dialog_and_source_acceptance() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("early-picker-window").unwrap();
        assert!(cancel(&workbench, "early-picker-open").unwrap());
        let guard = PickerGuard::reserve(&workbench, "early-picker-open").unwrap();
        assert!(guard.canceled().unwrap());
        assert!(matches!(
            guard
                .accept(|| panic!("early cancellation must never acquire a source"))
                .unwrap(),
            LocalOpenSourceResponse::Canceled
        ));
        assert!(
            !workbench
                .close_pending_opening("early-picker-open")
                .unwrap()
        );
        drop(guard);
        assert!(PickerGuard::reserve(&workbench, "early-picker-open").is_err());
        retire_owner("early-picker-window");
    }

    #[test]
    fn all_pending_source_acceptance_paths_consume_an_early_cancellation() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("direct-source-window").unwrap();
        for request in ["workspace-source", "reopen-source", "published-source"] {
            assert!(cancel(&workbench, request).unwrap());
            let guard = PickerGuard::reserve(&workbench, request).unwrap();
            assert_eq!(
                guard
                    .accept_source::<String>(|| panic!("canceled acquisition cannot install"))
                    .unwrap_err(),
                "localSourceAcceptanceCanceled"
            );
            assert!(!workbench.close_pending_opening(request).unwrap());
        }
        workbench.fence();
        retire_owner(workbench.window_id());
        assert!(PickerGuard::reserve(&workbench, "new-after-owner-close").is_err());
    }

    #[test]
    fn failed_source_preparation_completes_the_invocation_without_an_early_fence() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process
            .create_workbench("failed-preparation-window")
            .unwrap();
        let guard = PickerGuard::reserve(&workbench, "failed-preparation").unwrap();
        assert_eq!(
            guard
                .accept_source::<String>(|| Err("operation-unavailable".into()))
                .unwrap_err(),
            "operation-unavailable"
        );
        drop(guard);
        assert!(!cancel(&workbench, "failed-preparation").unwrap());
        let registry = PICKERS.lock().unwrap();
        let key = (
            workbench.window_id().to_owned(),
            "failed-preparation".into(),
        );
        assert!(registry.completed.contains(&key));
        assert!(!registry.early_cancellations.contains(&key));
        drop(registry);
        retire_owner(workbench.window_id());
    }

    #[test]
    fn cancellation_during_non_picker_source_acceptance_releases_the_new_source() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = Arc::new(process.create_workbench("direct-race-window").unwrap());
        let guard = PickerGuard::reserve(&workbench, "direct-race").unwrap();
        let temp = tempfile::tempdir().unwrap();
        let (entered, start) = std::sync::mpsc::channel();
        let other = Arc::clone(&workbench);
        let canceler = std::thread::spawn(move || {
            start.recv().unwrap();
            cancel(&other, "direct-race").unwrap()
        });
        guard
            .accept_source(|| {
                entered.send(()).unwrap();
                workbench
                    .accept_local_source(
                        "lifecycle.open",
                        "direct-race",
                        LocalSourceSelection::TableRoot(temp.path()),
                    )
                    .map_err(super::super::host::command_error)
            })
            .unwrap();
        assert!(canceler.join().unwrap());
        assert!(!workbench.close_pending_opening("direct-race").unwrap());
        drop(guard);
        retire_owner(workbench.window_id());
    }

    #[test]
    fn workspace_source_shape_is_validated_before_any_source_installation() {
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("shape-test-window").unwrap();
        let temp = tempfile::tempdir().unwrap();
        for (selection, admitted_shape) in [
            (
                WorkspaceSourceSelection::TableRoot {
                    root_id: "root".into(),
                    entry_id: "table".into(),
                },
                InspectionTargetShapeV1::File,
            ),
            (
                WorkspaceSourceSelection::TableRootWithMetadata {
                    root_id: "root".into(),
                    root_entry_id: "table".into(),
                    metadata_entry_id: "metadata".into(),
                },
                InspectionTargetShapeV1::File,
            ),
            (
                WorkspaceSourceSelection::StandaloneFile {
                    root_id: "root".into(),
                    entry_id: "file".into(),
                },
                InspectionTargetShapeV1::Directory,
            ),
        ] {
            let result = (|| {
                validate_workspace_source_shape(&selection, |requested| {
                    if requested == admitted_shape {
                        Ok(())
                    } else {
                        Err("source-shape-mismatch".into())
                    }
                })?;
                workbench
                    .accept_local_source(
                        "lifecycle.open",
                        "shape-refusal",
                        LocalSourceSelection::TableRoot(temp.path()),
                    )
                    .map_err(super::super::host::command_error)
            })();
            assert_eq!(result.unwrap_err(), "source-shape-mismatch");
            assert!(!workbench.close_pending_opening("shape-refusal").unwrap());
        }
    }

    #[test]
    fn early_cancellation_overflow_stays_fenced_after_slots_free_and_owner_close() {
        let _serial = serial_test_guard();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("fenced-picker-window").unwrap();
        for index in 0..MAX_EARLY_CANCELLATIONS {
            assert!(cancel(&workbench, &format!("early-{index}")).unwrap());
        }
        let error = cancel(&workbench, "unrecordable-x").unwrap_err();
        assert_eq!(error, native_shell_copy::PICKER_RESTART_REQUIRED);
        let consumed = PickerGuard::reserve(&workbench, "early-0").unwrap();
        assert!(consumed.canceled().unwrap());
        drop(consumed);
        assert!(PickerGuard::reserve(&workbench, "unrecordable-x").is_err());
        assert!(PickerGuard::reserve(&workbench, "unfenced-request").is_err());
        retire_owner("unrelated-picker-window");
        let still_canceled = PickerGuard::reserve(&workbench, "early-1").unwrap();
        assert!(still_canceled.canceled().unwrap());
        drop(still_canceled);
        let other = process.create_workbench("overflow-other-window").unwrap();
        workbench.fence();
        retire_owner(workbench.window_id());
        assert!(PickerGuard::reserve(&other, "after-owner-close").is_err());
        // Simulate complete host retirement before the explicit safe reset.
        workbench.shutdown().unwrap();
        other.shutdown().unwrap();
        process.shutdown();
        shutdown();
        let fresh_process = Arc::new(prisena_core::ProcessWorkbenchRuntime::default());
        let fresh = fresh_process
            .create_workbench("fresh-picker-process")
            .unwrap();
        let restored = PickerGuard::reserve(&fresh, "after-safe-reset").unwrap();
        assert!(!restored.canceled().unwrap());
        drop(restored);
        retire_owner(fresh.window_id());
    }
}
