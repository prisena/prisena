//! The Tauri shell: Window creation, native pickers, the application menu and
//! the command facade over the format-neutral host in `prisena-core`.

use crate::{
    connection_runtime, editor_windows, format_plugin_runtime, native_shell_copy, remote_roots,
};
use prisena_core::remote_discovery::S3DiscoveryClient;
use prisena_core::workspace_root::RemoteRootFacts;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use prisena_core::application_preferences::{
    EffectiveQueryEngine, WorkerJobApplicationProjection, WorkerJobCatalogState,
    WorkerJobPolicyConstraint, WorkerJobPolicyState,
};
use prisena_core::workspace_root::{
    SelectedWorkspaceRegistry, WorkspaceEntryPage, WorkspaceEntryRecognitionBatch,
    WorkspaceFormatRecognition, WorkspaceFormatRecognizer, WorkspaceRootSummary,
};
use prisena_core::{
    FormatJobTarget, GenerationDirectorySelection, HostSessionAttachment, LocalSourceSelection,
    PrivateFormatPayload, ProcessWorkbenchRuntime, PublishedGenerationBinding,
    SelectedGenerationDestination, SelectedHostError, SessionPresentationState,
    SessionReferenceKind, Workbench, WorkerPresentationBinding, WorkspaceSourceSelection,
};
#[cfg(test)]
use prisena_format_plugin_host::contract::WorkerJobSettingsV1;
use prisena_format_plugin_host::contract::grpc::valid_wire_id;
use prisena_format_plugin_host::contract::grpc_wire::{
    AckDisposition, GenerationOutputDisposition, JobState, ResultDisposition, ResultReference,
    SubmissionDisposition,
};
use prisena_format_plugin_host::contract::{
    QueryImplementationDeclarationV1, QuerySettingDescriptorV1, QuerySettingValueV1,
    QuerySettingsSnapshotV1, validate_query_settings_v1,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{IsMenuItem, Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const NEW_WINDOW_MENU_ID: &str = "prisena.file.new-window";
const OPEN_SETTINGS_MENU_ID: &str = "prisena.app.settings";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";
const OPEN_SETTINGS_EVENT: &str = "prisena://native-menu/open-settings";

#[derive(Clone)]
pub(crate) struct SelectedHostState {
    inner: Arc<SelectedHostStateInner>,
}

struct SelectedHostStateInner {
    process: Arc<ProcessWorkbenchRuntime>,
    windows: Mutex<SelectedWindowRegistry>,
    next_window: AtomicU64,
    catalog_verified: AtomicBool,
}

#[derive(Default)]
struct SelectedWindowRegistry {
    workbenches: BTreeMap<String, Arc<Workbench>>,
    workspace_paths: BTreeMap<PathBuf, String>,
    /// Mounted Root owners by Mount id, the object-store twin of the paths.
    mounted_owners: BTreeMap<String, String>,
}

impl Default for SelectedHostState {
    fn default() -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(false),
            }),
        }
    }
}

/// Everything one object-store mount needs to become a Workspace Root: the
/// non-secret facts, the display identities, and the engine-free client.
pub(crate) struct RemoteWorkspaceBinding {
    pub(crate) facts: RemoteRootFacts,
    pub(crate) display_name: String,
    pub(crate) display_path: String,
    pub(crate) client: Arc<S3DiscoveryClient>,
    pub(crate) recognition: prisena_core::workspace_root::RemoteRecognition,
}

impl SelectedHostState {
    #[cfg(test)]
    fn with_catalog_verified(catalog_verified: bool) -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(catalog_verified),
            }),
        }
    }

    async fn register_worker_connections(
        &self,
        connections: Vec<(
            String,
            String,
            String,
            Arc<prisena_format_plugin_host::WorkerConnection>,
        )>,
    ) -> Result<(), String> {
        let state = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            for (worker_group_id, entry_reference, epoch_reference, connection) in connections {
                state
                    .inner
                    .process
                    .worker_registry()
                    .register_connection(
                        worker_group_id,
                        entry_reference,
                        epoch_reference,
                        connection,
                    )
                    .map_err(command_error)?;
                state.inner.catalog_verified.store(true, Ordering::Release);
            }
            Ok(())
        })
        .await
        .map_err(|_| "formatPluginRegistrationFailed".to_owned())?
    }

    fn workbench(&self, window_id: &str) -> Result<Arc<Workbench>, String> {
        // An Editor Window's own invoke arrives as its opener (ADR-0120); a
        // label from the minted popup namespace must never grow a Workbench.
        if editor_windows::is_editor_window_label(window_id) {
            return Err(r#"{"code":"invalidAuthority","subject":"editor-window"}"#.to_owned());
        }
        let mut windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(workbench) = windows.workbenches.get(window_id) {
            return Ok(Arc::clone(workbench));
        }
        let workbench = Arc::new(
            self.inner
                .process
                .create_workbench(window_id)
                .map_err(command_error)?,
        );
        windows
            .workbenches
            .insert(window_id.into(), Arc::clone(&workbench));
        Ok(workbench)
    }

    pub(crate) async fn apply_worker_job_settings(
        &self,
        document_revision: u64,
        settings: prisena_format_plugin_host::contract::WorkerJobSettingsV1,
    ) -> Result<(), String> {
        let process = Arc::clone(&self.inner.process);
        tauri::async_runtime::spawn_blocking(move || {
            process
                .worker_registry()
                .apply_worker_job_settings(document_revision, settings)
                .map_err(command_error)
        })
        .await
        .map_err(|_| "formatPluginPolicyApplicationFailed".to_owned())?
    }

    pub(crate) fn install_worker_revision_fences(
        &self,
        revisions: &[String],
    ) -> Result<(), String> {
        let workbenches = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?
            .workbenches
            .values()
            .cloned()
            .collect::<Vec<_>>();
        let mut first_error = None;
        for revision in revisions {
            for workbench in &workbenches {
                if let Err(error) = workbench.revoke_connection_revision(revision)
                    && first_error.is_none()
                {
                    first_error = Some(command_error(error));
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    pub(crate) fn worker_job_application_projection(&self) -> WorkerJobApplicationProjection {
        if !self.inner.catalog_verified.load(Ordering::Acquire) {
            return WorkerJobApplicationProjection::default();
        }
        let Ok(status) = self.inner.process.worker_registry().worker_policy_status() else {
            return WorkerJobApplicationProjection {
                catalog_state: WorkerJobCatalogState::Verified,
                policy_state: WorkerJobPolicyState::Pending,
                applied_document_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerProtocolFailed),
            };
        };
        WorkerJobApplicationProjection {
            catalog_state: WorkerJobCatalogState::Verified,
            policy_state: if status.applied_revision == Some(status.committed_revision)
                && status.constraint.is_none()
            {
                WorkerJobPolicyState::Applied
            } else {
                WorkerJobPolicyState::Pending
            },
            applied_document_revision: status.applied_revision,
            constraint: status.constraint,
        }
    }

    fn retire_window(&self, window_id: &str) {
        let workbench = self.inner.windows.lock().ok().and_then(|mut windows| {
            windows
                .workspace_paths
                .retain(|_, owner| owner != window_id);
            if let Some(workbench) = windows.workbenches.get(window_id) {
                workbench.fence();
            }
            windows.workbenches.remove(window_id)
        });
        if let Some(workbench) = workbench {
            tauri::async_runtime::spawn_blocking(move || {
                let _ = workbench.shutdown();
            });
        }
    }

    fn shutdown(&self) {
        self.inner.process.shutdown();
        let workbenches = self
            .inner
            .windows
            .lock()
            .map(|mut windows| {
                windows.workspace_paths.clear();
                std::mem::take(&mut windows.workbenches)
                    .into_values()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for workbench in workbenches {
            let _ = workbench.shutdown();
        }
    }

    fn release_workspace(&self, window_id: &str) {
        if let Ok(mut windows) = self.inner.windows.lock() {
            windows
                .workspace_paths
                .retain(|_, owner| owner != window_id);
            windows.mounted_owners.retain(|_, owner| owner != window_id);
        }
    }

    /// Mount one object-store Root with the local picker's ownership policy.
    pub(crate) fn bind_remote_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        disposition: remote_roots::OpenRootDisposition,
        binding: RemoteWorkspaceBinding,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let RemoteWorkspaceBinding {
            facts,
            display_name,
            display_path,
            client,
            recognition,
        } = binding;
        let mut windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(owner) = windows.mounted_owners.get(&facts.mount_id).cloned() {
            let owner_window = app
                .get_webview_window(&owner)
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            owner_window
                .set_focus()
                .map_err(|_| "selectedWorkspaceFocusFailed".to_owned())?;
            return Ok(PickWorkspaceRootResponse::FocusedExisting { window_id: owner });
        }
        let caller = windows
            .workbenches
            .get(caller_window_id)
            .cloned()
            .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
        let bind_here = matches!(disposition, remote_roots::OpenRootDisposition::FocusOrOpen)
            && caller
                .workspace()
                .current()
                .map_err(command_error)?
                .is_none();
        if bind_here {
            let root = caller
                .workspace()
                .bind_remote(
                    facts.clone(),
                    display_name,
                    display_path,
                    client,
                    recognition,
                )
                .map_err(command_error)?;
            windows
                .mounted_owners
                .insert(facts.mount_id, caller_window_id.into());
            return Ok(PickWorkspaceRootResponse::BoundCaller { root });
        }
        let window_id = self.next_window_label()?;
        let window = build_workbench_window(app, &window_id)
            .map_err(|_| "selectedWindowCreateFailed".to_owned())?;
        let workbench = match self.inner.process.create_workbench(&window_id) {
            Ok(workbench) => Arc::new(workbench),
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(command_error(error));
            }
        };
        let root = match workbench
            .workspace()
            .bind_remote(
                facts.clone(),
                display_name,
                display_path,
                client,
                recognition,
            )
            .map_err(command_error)
        {
            Ok(root) => root,
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(error);
            }
        };
        windows.workbenches.insert(window_id.clone(), workbench);
        windows
            .mounted_owners
            .insert(facts.mount_id, window_id.clone());
        Ok(PickWorkspaceRootResponse::OpenedWindow { window_id, root })
    }

    fn bind_local_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let canonical = SelectedWorkspaceRegistry::canonical_local_path(&selected_path)
            .map_err(command_error)?;
        let mut windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(owner) = windows.workspace_paths.get(&canonical).cloned() {
            let owner_window = app
                .get_webview_window(&owner)
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            owner_window
                .set_focus()
                .map_err(|_| "selectedWorkspaceFocusFailed".to_owned())?;
            return Ok(PickWorkspaceRootResponse::FocusedExisting { window_id: owner });
        }
        let caller = windows
            .workbenches
            .get(caller_window_id)
            .cloned()
            .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
        if caller
            .workspace()
            .current()
            .map_err(command_error)?
            .is_none()
        {
            let root = caller
                .workspace()
                .bind_local(canonical.clone(), recognizer)
                .map_err(command_error)?;
            windows
                .workspace_paths
                .insert(canonical, caller_window_id.into());
            return Ok(PickWorkspaceRootResponse::BoundCaller { root });
        }

        let window_id = self.next_window_label()?;
        let window = build_workbench_window(app, &window_id)
            .map_err(|_| "selectedWindowCreateFailed".to_owned())?;
        let workbench = match self.inner.process.create_workbench(&window_id) {
            Ok(workbench) => Arc::new(workbench),
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(command_error(error));
            }
        };
        let root = match workbench
            .workspace()
            .bind_local(canonical.clone(), recognizer)
            .map_err(command_error)
        {
            Ok(root) => root,
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(error);
            }
        };
        windows.workbenches.insert(window_id.clone(), workbench);
        windows.workspace_paths.insert(canonical, window_id.clone());
        Ok(PickWorkspaceRootResponse::OpenedWindow { window_id, root })
    }

    fn next_window_label(&self) -> Result<String, String> {
        let sequence = self
            .inner
            .next_window
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| "selectedWindowIdentityExhausted".to_owned())?;
        Ok(format!("prisena-window-{sequence}"))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatOperationCommandRequest {
    operation_key: String,
    target: FormatJobTarget,
    private_payload_json: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatQueryCommandRequest {
    function_id: String,
    session_handle: String,
    private_payload_json: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatGenerationCommandRequest {
    #[serde(default)]
    worker_group_id: Option<String>,
    operation_key: String,
    generation_id: String,
    destination: SelectedGenerationDestination,
    directory_name: String,
    private_payload_json: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishedGenerationOutputRequest {
    #[serde(default)]
    worker_group_id: Option<String>,
    operation_key: String,
    output_reference: String,
    open_request_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishedGenerationDirectoryRequest {
    generation_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatOperationCommandResponse {
    submission_sequence: u64,
    disposition: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatJobPollResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<String>,
    state: &'static str,
    result_disposition: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    acknowledged_rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed_outputs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_outputs: Option<u32>,
    generation_output_disposition: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_code: Option<String>,
    result_available: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatJobResultResponse {
    /// Verified by core against the Host Job's frozen producer/epoch mapping.
    /// Private evidence keeps this worker-local identity; IPC Job IDs do not.
    worker_job_id: String,
    /// A JSON private result, validated as JSON text.
    #[serde(skip_serializing_if = "Option::is_none")]
    private_payload_json: Option<String>,
    /// The exact length of a binary private result (a tabular frame), whose
    /// bytes `fetch_format_job_result_payload` returns without JSON encoding.
    #[serde(skip_serializing_if = "Option::is_none")]
    private_payload_bytes: Option<u64>,
    publishes_session: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    query_run: Option<prisena_format_plugin_host::contract::QueryRunEnvelopeV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_result: Option<prisena_format_plugin_host::contract::GenerationResultEnvelopeV1>,
}

fn fetched_worker_job_id(reference: &ResultReference) -> Result<String, &'static str> {
    reference
        .job
        .as_ref()
        .and_then(|job| job.job_id.as_deref())
        .filter(|job_id| valid_wire_id(job_id, 96))
        .map(str::to_owned)
        .ok_or("formatPluginPrivateResponseInvalid")
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatJobAckResponse {
    disposition: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachment: Option<HostSessionAttachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    published_generation: Option<PublishedGenerationBinding>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatJobIdRequest {
    job_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatJobResultRequest {
    job_id: String,
    /// The caller decodes this result as a binary tabular frame (a Query Run
    /// or a Data Preview window) and reads its bytes through
    /// `fetch_format_job_result_payload`; the envelope then omits the JSON
    /// text and states the byte length instead.
    #[serde(default)]
    binary_payload: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatSubmissionRequest {
    submission_sequence: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RetainedProjectionCommandRequest {
    operation_key: String,
    session_handle: String,
    private_payload_json: String,
}

#[tauri::command]
async fn lookup_format_submission<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatSubmissionRequest,
) -> Result<FormatJobPollResponse, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench
            .lookup_submission(request.submission_sequence)
            .map_err(command_error)
            .and_then(project_job_snapshot)
    })
    .await
    .map_err(|_| "formatPluginLookupFailed".to_owned())?
}

#[tauri::command]
async fn retry_format_submission<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatSubmissionRequest,
) -> Result<FormatOperationCommandResponse, String> {
    let workbench = state.workbench(window.label())?;
    let submission = tauri::async_runtime::spawn_blocking(move || {
        workbench.submit_prepared(request.submission_sequence)
    })
    .await
    .map_err(|_| "formatPluginRetryFailed".to_owned())?
    .map_err(command_error)?;
    Ok(FormatOperationCommandResponse {
        submission_sequence: submission.sequence,
        disposition: submission_disposition_name(submission.disposition),
        job_id: submission.job_id,
    })
}

#[tauri::command]
async fn cancel_format_submission<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatSubmissionRequest,
) -> Result<FormatJobAckResponse, String> {
    let workbench = state.workbench(window.label())?;
    let disposition = tauri::async_runtime::spawn_blocking(move || {
        workbench.cancel_submission(request.submission_sequence)
    })
    .await
    .map_err(|_| "formatPluginCancelFailed".to_owned())?
    .map_err(command_error)?;
    Ok(FormatJobAckResponse {
        disposition: ack_disposition_name(disposition),
        attachment: None,
        published_generation: None,
    })
}

#[tauri::command]
async fn retire_format_submissions<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatSubmissionRequest,
) -> Result<FormatJobAckResponse, String> {
    let workbench = state.workbench(window.label())?;
    let disposition = tauri::async_runtime::spawn_blocking(move || {
        workbench.retire_submissions(request.submission_sequence)
    })
    .await
    .map_err(|_| "formatPluginRetirementFailed".to_owned())?
    .map_err(command_error)?;
    Ok(FormatJobAckResponse {
        disposition: ack_disposition_name(disposition),
        attachment: None,
        published_generation: None,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RetainedProjectionCommandResponse {
    private_payload_json: String,
}

#[tauri::command]
async fn dispatch_format_operation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatOperationCommandRequest,
) -> Result<FormatOperationCommandResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_operation = match &request.target {
        FormatJobTarget::Opening { .. } => "open",
        _ => "job",
    };
    let workbench = state.workbench(window.label())?;
    serde_json::from_str::<serde_json::Value>(&request.private_payload_json)
        .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    let payload = PrivateFormatPayload::new(request.private_payload_json.into_bytes())
        .map_err(command_error)?;
    let policy = settings.frozen_worker_job_policy().await?;
    let operation_key = request.operation_key;
    let target = request.target;
    if workbench
        .target_requires_vault(&target)
        .map_err(command_error)?
    {
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        if !vault.ensure_ready(&window).await? {
            return Err("vaultCanceled".to_owned());
        }
    }
    let availability = format_plugins.inner().clone();
    let selection = match workbench
        .accepted_operation_selection(&operation_key, &target)
        .map_err(command_error)?
    {
        Some(selected) => selected,
        None => {
            let worker_group_id = workbench
                .operation_provider(&operation_key, &target)
                .map_err(command_error)?;
            availability.select_operation(&operation_key, Some(&worker_group_id))?
        }
    };
    let owner = window.label().to_owned();
    let ready = tauri::async_runtime::spawn_blocking(move || {
        availability.acquire_operation(&selection, &owner)
    })
    .await
    .map_err(|_| "formatPluginAvailabilityFailed".to_owned())??;
    state
        .register_worker_connections(vec![(
            ready.worker_group_id,
            ready.entry_reference,
            ready.epoch_reference,
            ready.connection,
        )])
        .await?;
    let dispatch_workbench = Arc::clone(&workbench);
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = dispatch_workbench.prepare_job(&operation_key, &target, payload, policy)?;
        match dispatch_workbench.submit_prepared(sequence) {
            Ok(submission) => Ok(FormatOperationCommandResponse {
                submission_sequence: submission.sequence,
                disposition: submission_disposition_name(submission.disposition),
                job_id: submission.job_id,
            }),
            Err(error) if error.code == prisena_core::SelectedHostErrorCode::OperationInFlight => {
                Ok(FormatOperationCommandResponse {
                    submission_sequence: sequence,
                    disposition: "uncertain",
                    job_id: None,
                })
            }
            Err(error) => Err(error),
        }
    })
    .await
    .map_err(|_| "formatPluginDispatchFailed".to_owned())?
    .map_err(command_error)?;
    crate::plugin_performance::observe(
        diagnostic_started,
        diagnostic_operation,
        "nativeDispatch",
        response.job_id.as_deref(),
        None,
        "observed",
    );
    Ok(response)
}

#[tauri::command]
async fn dispatch_format_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatGenerationCommandRequest,
) -> Result<FormatOperationCommandResponse, String> {
    serde_json::from_str::<serde_json::Value>(&request.private_payload_json)
        .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    let payload = PrivateFormatPayload::new(request.private_payload_json.into_bytes())
        .map_err(command_error)?;
    let policy = settings.frozen_worker_job_policy().await?;
    let workbench = state.workbench(window.label())?;
    let operation_key = request.operation_key;
    let availability = format_plugins.inner().clone();
    let selection =
        availability.select_operation(&operation_key, request.worker_group_id.as_deref())?;
    let acquire_selection = selection.clone();
    let owner = window.label().to_owned();
    let ready = tauri::async_runtime::spawn_blocking(move || {
        availability.acquire_operation(&acquire_selection, &owner)
    })
    .await
    .map_err(|_| "formatPluginAvailabilityFailed".to_owned())??;
    state
        .register_worker_connections(vec![(
            ready.worker_group_id,
            ready.entry_reference,
            ready.epoch_reference,
            ready.connection,
        )])
        .await?;
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = workbench.prepare_generation_qualified(
            &selection,
            &request.generation_id,
            &request.destination,
            &request.directory_name,
            payload,
            policy,
        )?;
        match workbench.submit_prepared(sequence) {
            Ok(submission) => Ok(FormatOperationCommandResponse {
                submission_sequence: submission.sequence,
                disposition: submission_disposition_name(submission.disposition),
                job_id: submission.job_id,
            }),
            Err(error) if error.code == prisena_core::SelectedHostErrorCode::OperationInFlight => {
                Ok(FormatOperationCommandResponse {
                    submission_sequence: sequence,
                    disposition: "uncertain",
                    job_id: None,
                })
            }
            Err(error) => Err(error),
        }
    })
    .await
    .map_err(|_| "formatPluginGenerationDispatchFailed".to_owned())?
    .map_err(command_error)?;
    Ok(response)
}

#[tauri::command]
async fn dispatch_format_query<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatQueryCommandRequest,
) -> Result<FormatOperationCommandResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let workbench = state.workbench(window.label())?;
    serde_json::from_str::<serde_json::Value>(&request.private_payload_json)
        .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    let payload = PrivateFormatPayload::new(request.private_payload_json.into_bytes())
        .map_err(command_error)?;
    let declaration = workbench
        .session_query_declaration(&request.function_id, &request.session_handle)
        .map_err(command_error)?;
    if workbench
        .target_requires_vault(&FormatJobTarget::Session {
            session_handle: request.session_handle.clone(),
        })
        .map_err(command_error)?
    {
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        if !vault.ensure_ready(&window).await? {
            return Err("vaultCanceled".to_owned());
        }
    }
    let (effective_settings, policy) = settings.frozen_query_configuration().await?;
    let query_settings = freeze_query_settings(&declaration, effective_settings)?;
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = workbench.prepare_session_query_with_settings(
            &request.function_id,
            &request.session_handle,
            payload,
            query_settings,
            policy,
        )?;
        match workbench.submit_prepared(sequence) {
            Ok(submission) => Ok(FormatOperationCommandResponse {
                submission_sequence: submission.sequence,
                disposition: submission_disposition_name(submission.disposition),
                job_id: submission.job_id,
            }),
            Err(error) if error.code == prisena_core::SelectedHostErrorCode::OperationInFlight => {
                Ok(FormatOperationCommandResponse {
                    submission_sequence: sequence,
                    disposition: "uncertain",
                    job_id: None,
                })
            }
            Err(error) => Err(error),
        }
    })
    .await
    .map_err(|_| "formatPluginQueryDispatchFailed".to_owned())?
    .map_err(command_error)?;
    crate::plugin_performance::observe(
        diagnostic_started,
        "query",
        "nativeDispatch",
        response.job_id.as_deref(),
        None,
        "observed",
    );
    Ok(response)
}

fn freeze_query_settings(
    declaration: &QueryImplementationDeclarationV1,
    effective: EffectiveQueryEngine,
) -> Result<QuerySettingsSnapshotV1, String> {
    let mut values = Vec::with_capacity(declaration.settings.len());
    for descriptor in &declaration.settings {
        let value = match (descriptor.key(), descriptor) {
            ("queryEngine.memoryLimitMib", QuerySettingDescriptorV1::NullableInteger { .. }) => {
                QuerySettingValueV1::NullableInteger {
                    key: descriptor.key().into(),
                    value: effective
                        .memory_limit_mib
                        .map(i64::try_from)
                        .transpose()
                        .map_err(|_| "queryEngineSettingsInvalid".to_owned())?,
                }
            }
            ("queryEngine.diskSpill", QuerySettingDescriptorV1::Boolean { .. }) => {
                QuerySettingValueV1::Boolean {
                    key: descriptor.key().into(),
                    value: effective.disk_spill,
                }
            }
            ("queryEngine.targetPartitions", QuerySettingDescriptorV1::Integer { .. }) => {
                QuerySettingValueV1::Integer {
                    key: descriptor.key().into(),
                    value: i64::from(effective.target_partitions),
                }
            }
            ("queryEngine.batchSize", QuerySettingDescriptorV1::Integer { .. }) => {
                QuerySettingValueV1::Integer {
                    key: descriptor.key().into(),
                    value: i64::from(effective.batch_size),
                }
            }
            ("queryEngine.parquetPushdownFilters", QuerySettingDescriptorV1::Boolean { .. }) => {
                QuerySettingValueV1::Boolean {
                    key: descriptor.key().into(),
                    value: effective.parquet_pushdown_filters,
                }
            }
            _ => return Err("queryEngineSettingsProfileUnsupported".into()),
        };
        values.push(value);
    }
    let snapshot = QuerySettingsSnapshotV1 {
        schema: declaration.settings_schema.clone(),
        values,
    };
    validate_query_settings_v1(declaration, &snapshot)
        .map_err(|_| "queryEngineSettingsInvalid".to_owned())?;
    Ok(snapshot)
}

#[tauri::command]
async fn poll_format_job<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatJobIdRequest,
) -> Result<Option<FormatJobPollResponse>, String> {
    let workbench = state.workbench(window.label())?;
    let credential_workbench = Arc::clone(&workbench);
    let credential_job_id = request.job_id.clone();
    let pending = tauri::async_runtime::spawn_blocking(move || {
        credential_workbench.begin_credential_resolution(&credential_job_id)
    })
    .await
    .map_err(|_| "formatPluginCredentialReadinessFailed".to_owned())?
    .map_err(command_error)?;
    if let Some(pending) = pending {
        let resolution = settings
            .resolve_worker_job_credentials(pending.intent())
            .await;
        let supply_workbench = Arc::clone(&workbench);
        tauri::async_runtime::spawn_blocking(move || match resolution {
            Ok(lease) => supply_workbench.supply_resolved_credentials(pending, lease),
            Err(code) => supply_workbench.supply_unavailable_credentials(pending, code),
        })
        .await
        .map_err(|_| "formatPluginCredentialSupplyFailed".to_owned())?
        .map_err(command_error)?;
    }
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_job_id = request.job_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let snapshot = workbench.poll_job(&request.job_id).map_err(command_error)?;
        if let Some(snapshot) = &snapshot {
            crate::plugin_performance::observe_worker_timing(snapshot, &request.job_id);
            if snapshot.worker_timing.is_some()
                && let Ok(Some((provider, counts))) = workbench.wire_counts_for_job(&request.job_id)
            {
                crate::plugin_performance::observe_wire_counts(&provider, &request.job_id, counts);
            }
        }
        snapshot.map(project_job_snapshot).transpose()
    })
    .await
    .map_err(|_| "formatPluginPollFailed".to_owned())?;
    crate::plugin_performance::observe(
        diagnostic_started,
        "job",
        "nativePoll",
        Some(&diagnostic_job_id),
        None,
        if result.is_ok() { "observed" } else { "failed" },
    );
    result
}

#[tauri::command]
async fn cancel_format_job<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobAckResponse, String> {
    let workbench = state.workbench(window.label())?;
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_job_id = request.job_id.clone();
    let disposition =
        tauri::async_runtime::spawn_blocking(move || workbench.cancel_job(&request.job_id))
            .await
            .map_err(|_| "formatPluginCancelFailed".to_owned())?
            .map_err(command_error)?;
    crate::plugin_performance::observe(
        diagnostic_started,
        "job",
        "nativeCancel",
        Some(&diagnostic_job_id),
        None,
        "observed",
    );
    Ok(FormatJobAckResponse {
        disposition: ack_disposition_name(disposition),
        attachment: None,
        published_generation: None,
    })
}

#[tauri::command]
async fn fetch_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobResultRequest,
) -> Result<Option<FormatJobResultResponse>, String> {
    let workbench = state.workbench(window.label())?;
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_job_id = request.job_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let Some(result) = workbench
            .fetch_result(&request.job_id)
            .map_err(command_error)?
        else {
            return Ok(None);
        };
        let worker_job_id = match fetched_worker_job_id(&result.reference) {
            Ok(job_id) => job_id,
            Err(code) => {
                // The result may have expired since fetch. Discard is best
                // effort; neither absence nor expiry licenses another ID.
                let _ = workbench.discard_result(&request.job_id, result.reference);
                return Err(code.to_owned());
            }
        };
        let publishes_session = result.reference.published_session.is_some();
        let (private_payload_json, private_payload_bytes) = if request.binary_payload {
            (None, Some(result.private_result.len() as u64))
        } else {
            let json = String::from_utf8(result.private_result)
                .ok()
                .filter(|payload| serde_json::from_str::<serde_json::Value>(payload).is_ok())
                .ok_or_else(|| {
                    let _ = workbench.discard_result(&request.job_id, result.reference);
                    "formatPluginPrivateResponseInvalid".to_owned()
                })?;
            (Some(json), None)
        };
        Ok(Some(FormatJobResultResponse {
            worker_job_id,
            private_payload_json,
            private_payload_bytes,
            publishes_session,
            query_run: result.query_run,
            generation_result: result.generation_result,
        }))
    })
    .await
    .map_err(|_| "formatPluginFetchFailed".to_owned())?;
    let bytes = result
        .as_ref()
        .ok()
        .and_then(|value: &Option<FormatJobResultResponse>| {
            value.as_ref().map(|response| {
                response.private_payload_bytes.unwrap_or_else(|| {
                    response
                        .private_payload_json
                        .as_ref()
                        .map_or(0, |json| json.len() as u64)
                })
            })
        });
    crate::plugin_performance::observe(
        diagnostic_started,
        "job",
        "nativeFetch",
        Some(&diagnostic_job_id),
        bytes,
        if result.is_ok() { "observed" } else { "failed" },
    );
    result
}

/// The raw bytes of one fetched private result, for binary tabular frames
/// (`[u32 BE header length][JSON header][Arrow IPC stream]`). The WebView
/// receives them as an `ArrayBuffer`, never as JSON text. Open and metadata
/// results keep the JSON command.
#[tauri::command]
async fn fetch_format_job_result_payload<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<tauri::ipc::Response, String> {
    let workbench = state.workbench(window.label())?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        workbench
            .fetch_result(&request.job_id)
            .map_err(command_error)?
            .map(|result| result.private_result)
            .ok_or_else(|| "formatPluginResultUnavailable".to_owned())
    })
    .await
    .map_err(|_| "formatPluginFetchFailed".to_owned())??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn acknowledge_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobAckResponse, String> {
    change_format_job_result(window, state, request, true).await
}

#[tauri::command]
async fn discard_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobAckResponse, String> {
    change_format_job_result(window, state, request, false).await
}

async fn change_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
    acknowledge: bool,
) -> Result<FormatJobAckResponse, String> {
    let workbench = state.workbench(window.label())?;
    let receipt = tauri::async_runtime::spawn_blocking(move || {
        let snapshot = workbench
            .poll_job(&request.job_id)
            .map_err(command_error)?
            .ok_or_else(|| "formatPluginJobUnavailable".to_owned())?;
        let reference = snapshot
            .result
            .ok_or_else(|| "formatPluginResultUnavailable".to_owned())?;
        if acknowledge {
            workbench.accept_decoded_result(&request.job_id, reference)
        } else {
            workbench
                .discard_result(&request.job_id, reference)
                .map(|disposition| prisena_core::FormatResultReceipt {
                    disposition,
                    attachment: None,
                    published_generation: None,
                })
        }
        .map_err(command_error)
    })
    .await
    .map_err(|_| "formatPluginReceiptFailed".to_owned())??;
    Ok(FormatJobAckResponse {
        disposition: ack_disposition_name(receipt.disposition),
        attachment: receipt.attachment,
        published_generation: receipt.published_generation,
    })
}

#[tauri::command]
async fn project_retained_format_evidence<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: RetainedProjectionCommandRequest,
) -> Result<RetainedProjectionCommandResponse, String> {
    serde_json::from_str::<serde_json::Value>(&request.private_payload_json)
        .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    let workbench = state.workbench(window.label())?;
    let private_payload = PrivateFormatPayload::new(request.private_payload_json.into_bytes())
        .map_err(command_error)?;
    let private_payload_json = tauri::async_runtime::spawn_blocking(move || {
        workbench.project_retained(
            &request.operation_key,
            &request.session_handle,
            private_payload,
        )
    })
    .await
    .map_err(|_| "formatPluginProjectionFailed".to_owned())?
    .map_err(command_error)?
    .into_bytes();
    let private_payload_json = String::from_utf8(private_payload_json)
        .ok()
        .filter(|payload| serde_json::from_str::<serde_json::Value>(payload).is_ok())
        .ok_or_else(|| "formatPluginPrivateResponseInvalid".to_owned())?;
    Ok(RetainedProjectionCommandResponse {
        private_payload_json,
    })
}

#[tauri::command]
async fn close_format_session<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_handle: String,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench.release_session_reference(&session_handle, SessionReferenceKind::File)
    })
    .await
    .map_err(|_| "formatPluginSessionCloseFailed".to_owned())?
    .map_err(command_error)
}

#[tauri::command]
async fn close_inspection_session<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_handle: String,
) -> Result<bool, String> {
    close_format_session(window, state, session_handle).await
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum PickWorkspaceRootResponse {
    Canceled,
    BoundCaller {
        root: WorkspaceRootSummary,
    },
    FocusedExisting {
        window_id: String,
    },
    OpenedWindow {
        window_id: String,
        root: WorkspaceRootSummary,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum PickGenerationDirectoryResponse {
    Canceled,
    Selected {
        directory: GenerationDirectorySelection,
    },
}

#[tauri::command]
async fn pick_local_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
) -> Result<PickWorkspaceRootResponse, String> {
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title(native_shell_copy::OPEN_WORKSPACE_ROOT)
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| "workspacePickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(PickWorkspaceRootResponse::Canceled);
    };
    let path = path
        .into_path()
        .map_err(|_| "workspacePickerNonLocal".to_owned())?;
    state.bind_local_workspace(
        window.app_handle(),
        window.label(),
        path,
        format_plugins.inner(),
    )
}

#[tauri::command]
async fn pick_generation_directory<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<PickGenerationDirectoryResponse, String> {
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title("Select Generation Output Folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| "generationPickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(PickGenerationDirectoryResponse::Canceled);
    };
    let path = path
        .into_path()
        .map_err(|_| "generationPickerNonLocal".to_owned())?;
    let workbench = state.workbench(window.label())?;
    let directory =
        tauri::async_runtime::spawn_blocking(move || workbench.select_generation_directory(path))
            .await
            .map_err(|_| "generationPickerFailed".to_owned())?
            .map_err(command_error)?;
    Ok(PickGenerationDirectoryResponse::Selected { directory })
}

#[tauri::command]
fn get_current_published_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<Option<PublishedGenerationBinding>, String> {
    Ok(state
        .workbench(window.label())?
        .current_published_generation())
}

#[tauri::command]
fn accept_published_generation_output<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: PublishedGenerationOutputRequest,
) -> Result<String, String> {
    let selected = format_plugins
        .select_operation(&request.operation_key, request.worker_group_id.as_deref())?;
    state
        .workbench(window.label())?
        .accept_published_output_source_qualified(
            &selected,
            &request.open_request_id,
            &request.output_reference,
        )
        .map_err(command_error)
}

#[tauri::command]
async fn reveal_published_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: PublishedGenerationDirectoryRequest,
) -> Result<(), String> {
    let workbench = state.workbench(window.label())?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        workbench.resolve_published_generation_directory(&request.generation_id)
    })
    .await
    .map_err(|_| "generationRevealFailed".to_owned())?
    .map_err(command_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|_| "generationRevealFailed".to_owned())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "generationRevealFailed".to_owned())
    })
    .await
    .map_err(|_| "generationRevealFailed".to_owned())?
}

#[tauri::command]
fn get_window_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<Option<WorkspaceRootSummary>, String> {
    state
        .workbench(window.label())?
        .workspace()
        .current()
        .map_err(command_error)
}

/// Listing and recognition may perform bounded remote requests for an
/// object-store Root, so both run off the async runtime's worker threads.
#[tauri::command]
async fn list_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> Result<WorkspaceEntryPage, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench
            .workspace()
            .list(
                &root_id,
                parent_entry_id.as_deref(),
                cursor.as_deref(),
                limit,
            )
            .map_err(command_error)
    })
    .await
    .map_err(|_| "workspaceListingFailed".to_owned())?
}

#[tauri::command]
async fn recognize_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    generation: u64,
    limit: Option<usize>,
) -> Result<WorkspaceEntryRecognitionBatch, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench
            .workspace()
            .recognize(&root_id, generation, limit)
            .map_err(command_error)
    })
    .await
    .map_err(|_| "workspaceRecognitionFailed".to_owned())?
}

#[tauri::command]
fn remove_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
) -> Result<bool, String> {
    let removed = state
        .workbench(window.label())?
        .workspace()
        .remove(&root_id)
        .map_err(command_error)?;
    if removed {
        state.release_workspace(window.label());
    }
    Ok(removed)
}

#[tauri::command]
fn close_workspace_path<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    let Some(root) = workbench.workspace().current().map_err(command_error)? else {
        return Ok(false);
    };
    let removed = workbench
        .workspace()
        .remove(&root.root_id)
        .map_err(command_error)?;
    if removed {
        state.release_workspace(window.label());
    }
    Ok(removed)
}

/// One Explorer entry (or entry pair) accepted as an Open source. The
/// frontend chooses the Open operation from the live capability directory;
/// the host resolves the entry to its canonical path and installs the source.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceSourceCommandRequest {
    #[serde(default)]
    worker_group_id: Option<String>,
    operation_key: String,
    open_request_id: String,
    selection: WorkspaceSourceSelection,
}

#[tauri::command]
async fn accept_workspace_entry_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    request: WorkspaceSourceCommandRequest,
) -> Result<String, String> {
    let selected = format_plugins
        .select_operation(&request.operation_key, request.worker_group_id.as_deref())?;
    let workbench = state.workbench(window.label())?;
    let root_id = match &request.selection {
        WorkspaceSourceSelection::StandaloneFile { root_id, .. }
        | WorkspaceSourceSelection::TableRoot { root_id, .. }
        | WorkspaceSourceSelection::TableRootWithMetadata { root_id, .. } => root_id.clone(),
    };
    // An object-store Root's entries are opened under the Session Source
    // Authority of its Mount; the Worker resolves the credential itself when
    // the Job runs (ADR-0140).
    let remote_authority = match workbench
        .workspace()
        .remote_root(&root_id)
        .map_err(command_error)?
    {
        Some(facts) => Some(
            registry
                .bind_worker_session_source(prisena_core::connection_registry::AccessIntent {
                    connection_id: facts.connection_id,
                    connection_revision: facts.connection_revision,
                    target: prisena_core::connection_registry::RegistryDerivedTarget::MountedRoot {
                        mount_id: facts.mount_id,
                    },
                })
                .await?,
        ),
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || {
        workbench.accept_workspace_source_qualified(
            &selected,
            &request.open_request_id,
            request.selection,
            remote_authority,
        )
    })
    .await
    .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?
    .map_err(command_error)
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LocalPickKind {
    File,
    Directory,
}

/// A native picker followed by host recognition and source installation. The
/// map names the Open operation the frontend selected for each format it can
/// currently request; an unrequestable format is refused before the picker
/// result becomes authority.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LocalOpenSourceCommandRequest {
    #[serde(default)]
    worker_group_ids: BTreeMap<String, String>,
    open_request_id: String,
    kind: LocalPickKind,
    operation_keys: BTreeMap<String, String>,
    /// The Editor Window the reader asked from, when one did (ADR-0121); the
    /// picker sheet is presented on it only if it is this owner's own child.
    #[serde(default)]
    presenting_window: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum LocalSourceSelectionKind {
    StandaloneFile,
    TableRoot,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum NewPluginOperationKind {
    Open,
    Generate,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewPluginOperationSelection {
    plugin_id: String,
    worker_group_id: String,
    function_id: String,
    operation_key: String,
}

/// Resolve the plugin for new independent work on `format_id` once, before any
/// picker, startup or queue wait: its only described plugin, otherwise the
/// Settings default. The frontend retains this immutable request choice and
/// all later source / Job commands independently validate its qualified
/// provider. This conveys no source authority and never launches a process.
#[tauri::command]
async fn resolve_new_plugin_operation(
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    format_id: String,
    kind: NewPluginOperationKind,
) -> Result<NewPluginOperationSelection, String> {
    let settings_default = registry.plugin_default(&format_id).await?;
    let plugin_id = format_plugins.default_plugin(&format_id, settings_default.as_deref())?;
    let function_id = match kind {
        NewPluginOperationKind::Open => format!("{format_id}.open"),
        NewPluginOperationKind::Generate => format!("{format_id}.generate"),
    };
    let selected = format_plugins.select_plugin_function(&plugin_id, &function_id)?;
    Ok(NewPluginOperationSelection {
        plugin_id,
        worker_group_id: selected.worker_group_id().into(),
        function_id: selected.function_id().into(),
        operation_key: selected.operation_key().into(),
    })
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum LocalOpenSourceResponse {
    Canceled,
    NotRecognized {
        display_path: String,
    },
    Unavailable {
        display_path: String,
        code: String,
        retryable: bool,
    },
    Accepted {
        source_reference: String,
        format_id: String,
        selection: LocalSourceSelectionKind,
        display_name: String,
        display_path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata_relative_path: Option<String>,
    },
}

#[tauri::command]
async fn pick_local_open_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: LocalOpenSourceCommandRequest,
) -> Result<LocalOpenSourceResponse, String> {
    if !valid_wire_id(&request.open_request_id, 96) {
        return Err(r#"{"code":"invalidIdentity","subject":"open-request"}"#.to_owned());
    }
    let app = window.app_handle().clone();
    let presenting = {
        let directory = app.state::<editor_windows::EditorWindowDirectory>();
        editor_windows::presenting_window_label(
            window.label(),
            request.presenting_window.as_deref(),
            |label| directory.editor_window_owner(label),
        )
    };
    let parent = presenting
        .and_then(|label| app.get_webview_window(&label))
        .unwrap_or_else(|| window.clone());
    let kind = request.kind;
    let selected = tokio::task::spawn_blocking(move || {
        let dialog = app.dialog().file().set_parent(&parent);
        match kind {
            LocalPickKind::File => dialog
                .set_title(native_shell_copy::OPEN_FILE)
                .blocking_pick_file(),
            LocalPickKind::Directory => dialog
                .set_title(native_shell_copy::OPEN_FOLDER)
                .blocking_pick_folder(),
        }
    })
    .await
    .map_err(|_| "openPickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(LocalOpenSourceResponse::Canceled);
    };
    let path = path
        .into_path()
        .map_err(|_| "openPickerNonLocal".to_owned())?;
    let workbench = state.workbench(window.label())?;
    let recognizer = format_plugins.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        accept_picked_path(&workbench, &recognizer, &request, &path)
    })
    .await
    .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?
}

fn accept_picked_path(
    workbench: &Workbench,
    recognizer: &format_plugin_runtime::FormatPluginRuntime,
    request: &LocalOpenSourceCommandRequest,
    path: &std::path::Path,
) -> Result<LocalOpenSourceResponse, String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "openPickerUnavailable".to_owned())?;
    if metadata.file_type().is_symlink() || !(metadata.is_file() || metadata.is_dir()) {
        return Err("openPickerUnavailable".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| "openPickerUnavailable".to_owned())?;
    let display_path = canonical.to_string_lossy().into_owned();
    let (Some(parent), Some(name)) = (canonical.parent(), canonical.file_name()) else {
        return Ok(LocalOpenSourceResponse::NotRecognized { display_path });
    };
    let display_name = name.to_string_lossy().into_owned();
    let bound = recognizer
        .bind_local_root(parent)
        .map_err(|_| "formatPluginRecognizerUnavailable".to_owned())?;
    let format_id = match bound.recognize(std::path::Path::new(name)) {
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
    };
    let Some(operation_key) = request.operation_keys.get(&format_id) else {
        return Err("formatPluginOperationUnavailable".to_owned());
    };
    let selected = recognizer.select_operation(
        operation_key,
        request.worker_group_ids.get(&format_id).map(String::as_str),
    )?;
    let (selection, selection_kind, metadata_relative_path) = if metadata.is_dir() {
        (
            LocalSourceSelection::TableRoot(&canonical),
            LocalSourceSelectionKind::TableRoot,
            None,
        )
    } else {
        (
            LocalSourceSelection::StandaloneFile(&canonical),
            LocalSourceSelectionKind::StandaloneFile,
            None,
        )
    };
    let source_reference = workbench
        .accept_local_source_qualified(&selected, &request.open_request_id, selection)
        .map_err(command_error)?;
    Ok(LocalOpenSourceResponse::Accepted {
        source_reference,
        format_id,
        selection: selection_kind,
        display_name,
        display_path,
        metadata_relative_path,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionPresentationResponse {
    state: SessionPresentationState,
    worker: WorkerPresentationBinding,
    source_reference: String,
    file_references: u32,
    run_references: u32,
    sql_draft: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    validated_route_intent_json: Option<String>,
}

fn private_payload_json(payload: PrivateFormatPayload) -> Result<String, String> {
    String::from_utf8(payload.into_bytes())
        .map_err(|_| "formatPluginPrivateResponseInvalid".to_owned())
}

fn private_payload_from_json(json: Option<String>) -> Result<Option<PrivateFormatPayload>, String> {
    json.map(|json| {
        serde_json::from_str::<serde_json::Value>(&json)
            .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
        PrivateFormatPayload::new(json.into_bytes()).map_err(command_error)
    })
    .transpose()
}

#[tauri::command]
fn read_session_presentation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_handle: String,
) -> Result<SessionPresentationResponse, String> {
    let workbench = state.workbench(window.label())?;
    let record = workbench
        .session_presentation(&session_handle)
        .map_err(command_error)?;
    Ok(SessionPresentationResponse {
        state: record.state,
        worker: record.attachment.worker,
        source_reference: record.attachment.source_reference,
        file_references: record.file_references,
        run_references: record.run_references,
        sql_draft: record.sql_draft,
        latest_run_id: record.latest_run_id,
        validated_route_intent_json: record
            .validated_route_intent
            .map(private_payload_json)
            .transpose()?,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionPresentationUpdateRequest {
    session_handle: String,
    sql_draft: String,
    #[serde(default)]
    validated_route_intent_json: Option<String>,
    #[serde(default)]
    latest_run_id: Option<String>,
}

#[tauri::command]
fn update_session_presentation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: SessionPresentationUpdateRequest,
) -> Result<(), String> {
    let workbench = state.workbench(window.label())?;
    let route_intent = private_payload_from_json(request.validated_route_intent_json)?;
    workbench
        .update_session_presentation(
            &request.session_handle,
            request.sql_draft,
            route_intent,
            request.latest_run_id,
        )
        .map_err(command_error)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionReferenceRequest {
    session_handle: String,
    kind: SessionReferenceKind,
}

#[tauri::command]
fn retain_session_reference<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: SessionReferenceRequest,
) -> Result<(), String> {
    let workbench = state.workbench(window.label())?;
    workbench
        .retain_session_reference(&request.session_handle, request.kind)
        .map_err(command_error)
}

#[tauri::command]
async fn release_session_reference<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: SessionReferenceRequest,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench.release_session_reference(&request.session_handle, request.kind)
    })
    .await
    .map_err(|_| "formatPluginSessionCloseFailed".to_owned())?
    .map_err(command_error)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionReopenRequest {
    failed_session_handle: String,
    open_request_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionReopenResponse {
    open_request_id: String,
    source_reference: String,
    sql_draft: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    requested_route_intent_json: Option<String>,
}

#[tauri::command]
fn begin_session_reopen<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: SessionReopenRequest,
) -> Result<SessionReopenResponse, String> {
    let workbench = state.workbench(window.label())?;
    let seed = workbench
        .begin_reopen(&request.failed_session_handle, &request.open_request_id)
        .map_err(command_error)?;
    Ok(SessionReopenResponse {
        open_request_id: seed.open_request_id,
        source_reference: seed.source_reference,
        sql_draft: seed.sql_draft,
        requested_route_intent_json: seed
            .requested_route_intent
            .map(private_payload_json)
            .transpose()?,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionSourceReopenRequest {
    #[serde(default)]
    worker_group_id: Option<String>,
    session_handle: String,
    open_request_id: String,
    #[serde(default)]
    operation_key: Option<String>,
}

/// Install one attached Session's source under a new Opening: the Session's
/// own Open operation for Open Latest Revision, or a file-format Open
/// operation that reads one member of the table source. Returns the new
/// source reference.
#[tauri::command]
fn reopen_session_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: SessionSourceReopenRequest,
) -> Result<String, String> {
    if !valid_wire_id(&request.open_request_id, 96) {
        return Err(r#"{"code":"invalidIdentity","subject":"open-request"}"#.to_owned());
    }
    let workbench = state.workbench(window.label())?;
    match request.operation_key.as_deref() {
        Some(operation_key) => {
            let selected = format_plugins
                .select_operation(operation_key, request.worker_group_id.as_deref())?;
            workbench.reopen_session_source_qualified(
                &request.session_handle,
                &request.open_request_id,
                &selected,
            )
        }
        None if request.worker_group_id.is_none() => {
            workbench.reopen_session_source(&request.session_handle, &request.open_request_id, None)
        }
        None => return Err("formatPluginProviderSelectionMismatch".to_owned()),
    }
    .map_err(command_error)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReopenedRouteRequest {
    session_handle: String,
    #[serde(default)]
    route_intent_json: Option<String>,
}

#[tauri::command]
fn validate_reopened_route<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: ReopenedRouteRequest,
) -> Result<(), String> {
    let workbench = state.workbench(window.label())?;
    let route_intent = private_payload_from_json(request.route_intent_json)?;
    workbench
        .validate_reopened_route(&request.session_handle, route_intent)
        .map_err(command_error)
}

#[tauri::command]
fn new_workbench_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, SelectedHostState>,
) -> Result<String, String> {
    let label = state.next_window_label()?;
    let window = build_workbench_window(&app, &label)
        .map_err(|_| "selectedWindowCreateFailed".to_owned())?;
    if let Err(error) = state.workbench(&label) {
        let _ = window.close();
        return Err(error);
    }
    Ok(label)
}

#[tauri::command]
fn close_workbench_window<R: Runtime>(
    window: WebviewWindow<R>,
    _state: State<'_, SelectedHostState>,
) -> Result<(), String> {
    window
        .close()
        .map_err(|_| "selectedWindowCloseFailed".to_owned())
}

fn command_error(error: SelectedHostError) -> String {
    serde_json::to_string(&error).unwrap_or_else(|_| "selectedHostFailure".into())
}

fn project_job_snapshot(
    snapshot: prisena_format_plugin_host::contract::grpc_wire::SubmissionSnapshot,
) -> Result<FormatJobPollResponse, String> {
    let state =
        JobState::try_from(snapshot.state).map_err(|_| "formatPluginJobStateInvalid".to_owned())?;
    let result_disposition = ResultDisposition::try_from(snapshot.result_disposition)
        .map_err(|_| "formatPluginResultStateInvalid".to_owned())?;
    let generation_output_disposition =
        GenerationOutputDisposition::try_from(snapshot.generation_output_disposition)
            .map_err(|_| "formatPluginGenerationStateInvalid".to_owned())?;
    let progress = snapshot.progress;
    Ok(FormatJobPollResponse {
        job_id: snapshot.job.and_then(|job| job.job_id),
        state: job_state_name(state),
        result_disposition: result_disposition_name(result_disposition),
        phase: progress
            .as_ref()
            .and_then(|progress| progress.phase.clone()),
        completed: progress
            .as_ref()
            .and_then(|progress| progress.completed.clone()),
        total: progress
            .as_ref()
            .and_then(|progress| progress.total.clone()),
        current_table: progress
            .as_ref()
            .and_then(|progress| progress.current_table.clone()),
        current_format: progress
            .as_ref()
            .and_then(|progress| progress.current_format.clone()),
        acknowledged_rows: progress
            .as_ref()
            .and_then(|progress| progress.acknowledged_rows),
        completed_outputs: progress
            .as_ref()
            .and_then(|progress| progress.completed_outputs),
        total_outputs: progress.and_then(|progress| progress.total_outputs),
        generation_output_disposition: generation_output_disposition_name(
            generation_output_disposition,
        ),
        failure_code: snapshot.failure.and_then(|failure| failure.code),
        result_available: snapshot.result.is_some(),
    })
}

fn submission_disposition_name(disposition: SubmissionDisposition) -> &'static str {
    match disposition {
        SubmissionDisposition::Accepted => "accepted",
        SubmissionDisposition::Duplicate => "duplicate",
        SubmissionDisposition::Fenced => "fenced",
        SubmissionDisposition::Unspecified => "unspecified",
    }
}

fn job_state_name(state: JobState) -> &'static str {
    match state {
        JobState::Unspecified => "unseen",
        JobState::Queued => "queued",
        JobState::AwaitingCredentials => "awaitingCredentials",
        JobState::Running => "running",
        JobState::Canceling => "canceling",
        JobState::Succeeded => "succeeded",
        JobState::Failed => "failed",
        JobState::Canceled => "canceled",
    }
}

fn result_disposition_name(disposition: ResultDisposition) -> &'static str {
    match disposition {
        ResultDisposition::Unspecified => "unavailable",
        ResultDisposition::Available => "available",
        ResultDisposition::Claimed => "claimed",
        ResultDisposition::Discarded => "discarded",
        ResultDisposition::Expired => "expired",
    }
}

fn generation_output_disposition_name(disposition: GenerationOutputDisposition) -> &'static str {
    match disposition {
        GenerationOutputDisposition::Unspecified => "unavailable",
        GenerationOutputDisposition::NotPublished => "notPublished",
        GenerationOutputDisposition::Published => "published",
        GenerationOutputDisposition::Unknown => "unknown",
    }
}

fn ack_disposition_name(disposition: AckDisposition) -> &'static str {
    match disposition {
        AckDisposition::Unspecified => "unspecified",
        AckDisposition::Accepted => "accepted",
        AckDisposition::Installed => "installed",
        AckDisposition::AlreadyApplied => "alreadyApplied",
        AckDisposition::NotFound => "notFound",
        AckDisposition::Fenced => "fenced",
        AckDisposition::Released => "released",
        AckDisposition::Retired => "retired",
        AckDisposition::Claimed => "claimed",
        AckDisposition::Discarded => "discarded",
        AckDisposition::Unavailable => "unavailable",
    }
}

fn build_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
) -> tauri::Result<WebviewWindow<R>> {
    let window =
        editor_windows::owner_window_builder(app, label, native_shell_copy::HOST_TITLE).build()?;
    editor_windows::prepare_owner_window(&window)?;
    Ok(window)
}

fn file_menu_items(opens_files: bool) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut items = vec![(
        NEW_WINDOW_MENU_ID,
        native_shell_copy::NEW_WINDOW,
        "CmdOrCtrl+Shift+N",
    )];
    if opens_files {
        items.push((
            OPEN_FILE_MENU_ID,
            native_shell_copy::OPEN_FILE,
            "CmdOrCtrl+O",
        ));
    }
    items.extend([
        (
            OPEN_FOLDER_MENU_ID,
            native_shell_copy::OPEN_FOLDER,
            "CmdOrCtrl+Shift+O",
        ),
        (
            OPEN_SETTINGS_MENU_ID,
            native_shell_copy::SETTINGS,
            "CmdOrCtrl+,",
        ),
    ]);
    items
}

fn application_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let opens_files = app
        .state::<format_plugin_runtime::FormatPluginRuntime>()
        .opens_file_targets();
    let menu = Menu::default(app)?;
    let file = menu.items()?.into_iter().find_map(|item| match item {
        MenuItemKind::Submenu(menu)
            if menu.text().ok().as_deref() == Some(native_shell_copy::FILE) =>
        {
            Some(menu)
        }
        _ => None,
    });
    let file = match file {
        Some(file) => file,
        None => {
            let file = Submenu::new(app, native_shell_copy::FILE, true)?;
            menu.insert(&file, usize::from(cfg!(target_os = "macos")))?;
            file
        }
    };
    let items = file_menu_items(opens_files)
        .into_iter()
        .map(|(id, text, accelerator)| MenuItem::with_id(app, id, text, true, Some(accelerator)))
        .collect::<tauri::Result<Vec<_>>>()?;
    let separator = PredefinedMenuItem::separator(app)?;
    let mut children = items
        .iter()
        .map(|item| item as &dyn IsMenuItem<R>)
        .collect::<Vec<_>>();
    children.push(&separator);
    file.prepend_items(&children)?;
    Ok(menu)
}

fn dispatch_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if id == NEW_WINDOW_MENU_ID {
        let state = app.state::<SelectedHostState>();
        if let Ok(label) = state.next_window_label()
            && let Ok(window) = build_workbench_window(app, &label)
            && state.workbench(&label).is_err()
        {
            let _ = window.close();
        }
        return;
    }
    let event = match id {
        OPEN_FILE_MENU_ID => OPEN_FILE_EVENT,
        OPEN_FOLDER_MENU_ID => OPEN_FOLDER_EVENT,
        OPEN_SETTINGS_MENU_ID => OPEN_SETTINGS_EVENT,
        _ => return,
    };
    // The focused presentation may be an Editor Window; its Workspace owner
    // holds the action and presents the picker on the window that asked.
    let directory = app.state::<editor_windows::EditorWindowDirectory>();
    if let Some((native_label, owner)) = directory.focused_window_menu_target(app) {
        if let Some(window) = app.get_webview_window(&owner) {
            let payload = (native_label != owner)
                .then(|| serde_json::json!({ "presentingWindow": native_label }));
            let _ = window.emit(event, payload);
        }
        return;
    }
    if let Some(window) = app
        .webview_windows()
        .values()
        .find(|window| window.is_focused().unwrap_or(false))
    {
        let _ = window.emit(event, ());
    }
}

pub fn run() {
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    let format_shutdown = format_plugins.clone();
    let window_plugins = format_plugins.clone();
    let host = SelectedHostState::default();
    let setup_host = host.clone();
    let window_host = host.clone();
    let shutdown_host = host.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(format_plugins)
        .manage(host)
        .manage(editor_windows::EditorWindowDirectory::default())
        .manage(remote_roots::BucketCursorRegistry::default())
        .setup(move |app| {
            connection_runtime::install_application_registry(app);
            let registry = app.state::<connection_runtime::ApplicationRegistryState>();
            let _ = tauri::async_runtime::block_on(registry.reconcile_credential_cleanup());
            if let Ok((revision, settings)) =
                tauri::async_runtime::block_on(registry.worker_job_policy())
            {
                tauri::async_runtime::block_on(
                    setup_host.apply_worker_job_settings(revision, settings),
                )
                .map_err(std::io::Error::other)?;
            }
            let format_plugins = app.state::<format_plugin_runtime::FormatPluginRuntime>();
            format_plugins.install_directory_events(app.handle().clone());
            build_workbench_window(app.handle(), "main")?;
            setup_host
                .workbench("main")
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .menu(application_menu)
        .on_menu_event(|app, event| dispatch_menu(app, event.id().as_ref()))
        .on_window_event(move |window, event| {
            let app = window.app_handle();
            let directory = app.state::<editor_windows::EditorWindowDirectory>();
            editor_windows::observe_window_event(app, &directory, window.label(), event);
            if matches!(event, tauri::WindowEvent::Destroyed)
                && !editor_windows::is_editor_window_label(window.label())
            {
                window_plugins.cancel_owner(window.label());
                window_host.retire_window(window.label());
            }
        })
        .invoke_handler({
            let commands: Box<tauri::ipc::InvokeHandler<tauri::Wry>> =
                Box::new(tauri::generate_handler![
                    crate::plugin_performance::plugin_performance_mode,
                    crate::plugin_performance::submit_plugin_performance_snapshot,
                    format_plugin_runtime::read_format_capability_directory,
                    format_plugin_runtime::retry_format_capability_entry,
                    dispatch_format_operation,
                    dispatch_format_generation,
                    dispatch_format_query,
                    lookup_format_submission,
                    retry_format_submission,
                    cancel_format_submission,
                    retire_format_submissions,
                    poll_format_job,
                    cancel_format_job,
                    fetch_format_job_result,
                    fetch_format_job_result_payload,
                    acknowledge_format_job_result,
                    discard_format_job_result,
                    project_retained_format_evidence,
                    close_format_session,
                    close_inspection_session,
                    accept_workspace_entry_source,
                    pick_local_open_source,
                    resolve_new_plugin_operation,
                    read_session_presentation,
                    update_session_presentation,
                    retain_session_reference,
                    release_session_reference,
                    begin_session_reopen,
                    reopen_session_source,
                    validate_reopened_route,
                    pick_local_workspace_root,
                    pick_generation_directory,
                    get_current_published_generation,
                    accept_published_generation_output,
                    reveal_published_generation,
                    get_window_workspace_root,
                    list_workspace_entries,
                    recognize_workspace_entries,
                    remove_workspace_root,
                    close_workspace_path,
                    remote_roots::open_mounted_root,
                    connection_runtime::read_application_settings,
                    connection_runtime::read_local_plugin_default,
                    connection_runtime::read_engine_options,
                    connection_runtime::apply_application_settings_mutation,
                    connection_runtime::get_connection_registry,
                    crate::credential_vault::get_credential_vault,
                    crate::credential_vault::manage_credential_vault,
                    connection_runtime::recover_connection_registry,
                    connection_runtime::apply_connection_mutation,
                    connection_runtime::check_connection,
                    remote_roots::discover_buckets,
                    remote_roots::resolve_aws_bucket_region,
                    remote_roots::check_mounted_root,
                    connection_runtime::revoke_previous_connection_revisions,
                    connection_runtime::export_connection_settings,
                    connection_runtime::import_connection_settings,
                    connection_runtime::reset_application_settings,
                    new_workbench_window,
                    editor_windows::get_workspace_window_geometry,
                    editor_windows::present_editor_window,
                    editor_windows::focus_workspace_window,
                    editor_windows::close_editor_window,
                    close_workbench_window,
                ]);
            format_plugin_runtime::guard_invoke_handler(commands)
        })
        .build(tauri::generate_context!())
        .expect("error while building the Selected Worker host")
        .run(move |app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event
                && format_shutdown.shutdown_pending()
            {
                api.prevent_exit();
                let app = app.clone();
                let shutdown = format_shutdown.clone();
                let host = shutdown_host.clone();
                tauri::async_runtime::spawn(async move {
                    let terminal = shutdown.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        host.shutdown();
                        terminal.shutdown()
                    })
                    .await;
                    shutdown.ensure_shutdown_terminal();
                    app.exit(code.unwrap_or(0));
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::workspace_root::{
        BoundWorkspaceFormatRecognizer, WorkspaceFormatRecognition,
    };
    use std::path::Path;

    struct NoFormats;
    struct NoFormatsBound;

    impl WorkspaceFormatRecognizer for NoFormats {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
            Ok(Arc::new(NoFormatsBound))
        }
    }

    impl BoundWorkspaceFormatRecognizer for NoFormatsBound {
        fn recognize(&self, _candidate_relative_path: &Path) -> WorkspaceFormatRecognition {
            WorkspaceFormatRecognition::NotTarget
        }
    }

    #[test]
    fn native_file_menu_offers_open_file_only_for_a_file_target() {
        for opens_files in [true, false] {
            let ids = file_menu_items(opens_files)
                .into_iter()
                .map(|(id, _, _)| id)
                .collect::<Vec<_>>();
            assert_eq!(ids.contains(&OPEN_FILE_MENU_ID), opens_files);
            for id in [
                NEW_WINDOW_MENU_ID,
                OPEN_FOLDER_MENU_ID,
                OPEN_SETTINGS_MENU_ID,
            ] {
                assert!(ids.contains(&id));
            }
        }
    }

    #[test]
    fn generic_command_request_is_closed_and_carries_no_operation_class() {
        let request: FormatOperationCommandRequest = serde_json::from_value(serde_json::json!({
            "operationKey": "private.project",
            "target": { "kind": "session", "sessionHandle": "handle-1" },
            "privatePayloadJson": "{}"
        }))
        .unwrap();
        assert_eq!(request.operation_key, "private.project");
        assert!(matches!(
            request.target,
            FormatJobTarget::Session { ref session_handle } if session_handle == "handle-1"
        ));
        assert!(
            serde_json::from_value::<FormatOperationCommandRequest>(serde_json::json!({
                "operationKey": "private.project",
                "target": { "kind": "session", "sessionHandle": "handle-1" },
                "privatePayloadJson": "{}",
                "class": "retainedProjection"
            }))
            .is_err()
        );
    }

    #[test]
    fn fenced_submission_omits_the_absent_job_identity() {
        let response = FormatOperationCommandResponse {
            submission_sequence: 7,
            disposition: "fenced",
            job_id: None,
        };
        let value = serde_json::to_value(response).unwrap();
        assert_eq!(value["submissionSequence"], 7);
        assert!(value.get("jobId").is_none());
    }

    #[test]
    fn fetched_open_result_exposes_no_private_worker_session_identity() {
        let response = FormatJobResultResponse {
            worker_job_id: "worker-job-1".into(),
            private_payload_json: Some("{}".into()),
            private_payload_bytes: None,
            publishes_session: true,
            query_run: None,
            generation_result: None,
        };
        let value = serde_json::to_value(response).unwrap();
        assert_eq!(value["workerJobId"], "worker-job-1");
        assert_eq!(value["privatePayloadJson"], "{}");
        assert_eq!(value["publishesSession"], true);
        assert!(value.get("privatePayloadBytes").is_none());
        assert!(value.get("publishedSessionId").is_none());
        assert!(value.get("sessionId").is_none());
    }

    #[test]
    fn a_binary_result_envelope_states_its_length_instead_of_json_text() {
        let request: FormatJobResultRequest = serde_json::from_value(serde_json::json!({
            "jobId": "job-1", "binaryPayload": true
        }))
        .unwrap();
        assert!(request.binary_payload);
        let json: FormatJobResultRequest =
            serde_json::from_value(serde_json::json!({ "jobId": "job-1" })).unwrap();
        assert!(!json.binary_payload);
        assert!(
            serde_json::from_value::<FormatJobResultRequest>(serde_json::json!({
                "jobId": "job-1", "binaryPayload": true, "encoding": "arrow"
            }))
            .is_err()
        );
        let value = serde_json::to_value(FormatJobResultResponse {
            worker_job_id: "worker-job-1".into(),
            private_payload_json: None,
            private_payload_bytes: Some(4_096),
            publishes_session: false,
            query_run: None,
            generation_result: None,
        })
        .unwrap();
        assert_eq!(value["privatePayloadBytes"], 4_096);
        assert!(value.get("privatePayloadJson").is_none());
    }

    #[test]
    fn result_commands_answer_an_unknown_job_through_their_ipc_shapes() {
        use tauri::ipc::{CallbackFn, InvokeBody, InvokeHandler};
        use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context};
        use tauri::webview::InvokeRequest;
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let commands: Box<InvokeHandler<MockRuntime>> = Box::new(tauri::generate_handler![
            fetch_format_job_result,
            fetch_format_job_result_payload
        ]);
        let app = mock_builder()
            .manage(SelectedHostState::default())
            .invoke_handler(commands)
            .build(mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let request = |command: &str, body: serde_json::Value| InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        let envelope = get_ipc_response(
            &webview,
            request(
                "fetch_format_job_result",
                serde_json::json!({ "request": { "jobId": "job-absent", "binaryPayload": true } }),
            ),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert!(envelope.is_null());
        let payload = get_ipc_response(
            &webview,
            request(
                "fetch_format_job_result_payload",
                serde_json::json!({ "request": { "jobId": "job-absent" } }),
            ),
        )
        .unwrap_err();
        assert!(
            payload
                .to_string()
                .contains("formatPluginResultUnavailable")
        );
    }

    #[test]
    fn fetched_private_job_identity_requires_both_optional_wire_fields() {
        use prisena_format_plugin_host::contract::grpc_wire::JobReference;

        let mut reference = ResultReference::default();
        assert_eq!(
            fetched_worker_job_id(&reference),
            Err("formatPluginPrivateResponseInvalid")
        );
        reference.job = Some(JobReference::default());
        assert_eq!(
            fetched_worker_job_id(&reference),
            Err("formatPluginPrivateResponseInvalid")
        );
        for job_id in ["", "../untrusted"] {
            reference.job = Some(JobReference {
                job_id: Some(job_id.into()),
            });
            assert_eq!(
                fetched_worker_job_id(&reference),
                Err("formatPluginPrivateResponseInvalid")
            );
        }
        reference.job = Some(JobReference {
            job_id: Some("worker-job-1".into()),
        });
        assert_eq!(fetched_worker_job_id(&reference), Ok("worker-job-1".into()));
    }

    #[test]
    fn provider_hints_belong_to_source_selection_not_session_job_dispatch() {
        let picked: LocalOpenSourceCommandRequest = serde_json::from_value(serde_json::json!({
            "openRequestId": "open-selected", "kind": "file",
            "operationKeys": { "parquet": "parquet.open.v1" },
            "workerGroupIds": { "parquet": "parquet-provider-a" }
        }))
        .unwrap();
        assert_eq!(
            picked.worker_group_ids.get("parquet").map(String::as_str),
            Some("parquet-provider-a")
        );
        let query = serde_json::json!({
            "functionId": "parquet.query", "sessionHandle": "session-a",
            "privatePayloadJson": "{}", "workerGroupId": "parquet-provider-b"
        });
        assert!(serde_json::from_value::<FormatQueryCommandRequest>(query).is_err());
        let live = serde_json::json!({
            "operationKey": "parquet.preview.v1",
            "target": { "kind": "session", "sessionHandle": "session-a" },
            "privatePayloadJson": "{}", "workerGroupId": "parquet-provider-b"
        });
        assert!(serde_json::from_value::<FormatOperationCommandRequest>(live).is_err());
    }

    #[test]
    fn each_native_window_gets_one_isolated_format_neutral_workbench() {
        let state = SelectedHostState::default();
        let first = state.workbench("window-a").unwrap();
        let same = state.workbench("window-a").unwrap();
        let second = state.workbench("window-b").unwrap();
        assert!(Arc::ptr_eq(&first, &same));
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(first.window_id(), "window-a");
        assert_eq!(second.window_id(), "window-b");
    }

    #[tokio::test]
    async fn settings_distinguish_unresolved_catalog_from_saved_policy_waiting_for_worker() {
        let unresolved = SelectedHostState::default();
        assert_eq!(
            unresolved.worker_job_application_projection().policy_state,
            WorkerJobPolicyState::Unresolved
        );

        let verified = SelectedHostState::with_catalog_verified(true);
        verified
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .await
            .unwrap();
        assert_eq!(
            verified.worker_job_application_projection(),
            WorkerJobApplicationProjection {
                catalog_state: WorkerJobCatalogState::Verified,
                policy_state: WorkerJobPolicyState::Pending,
                applied_document_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
            }
        );
    }

    #[tokio::test]
    async fn async_command_registers_worker_and_applies_policy_without_nested_runtime() {
        let (worker, runtime) = tokio::task::spawn_blocking(|| {
            use prisena_format_plugin_host::contract::{
                PlatformIdentity, lifecycle_test_operation_catalog_v1,
                managed_operation_protocol_policy_v1,
            };
            use prisena_format_plugin_host::{WorkerConnection, WorkerConnectionConfig};
            use prisena_format_worker_runtime::{GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
            use std::os::unix::net::UnixStream;
            let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            });
            let (host_control, worker_control) = UnixStream::pair().unwrap();
            let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
            let runtime = GrpcWorkerRuntime::new(
                worker_control,
                worker_bulk,
                GrpcWorkerRuntimeConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    operation_catalog: catalog.clone(),
                    worker_group_id: "test.parquet.worker".into(),
                    launch_nonce: "c".repeat(64),
                    process_epoch: "epoch-1".into(),
                    connection_epoch: 1,
                },
            )
            .unwrap();
            let thread = std::thread::spawn(move || runtime.run());
            let worker = WorkerConnection::connect(
                host_control,
                host_bulk,
                WorkerConnectionConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    selected_function_ids: catalog
                        .operations
                        .iter()
                        .map(|operation| operation.function_id.clone())
                        .collect(),
                    operation_catalog: catalog,
                    launch_nonce: "c".repeat(64),
                    process_epoch: "epoch-1".into(),
                    connection_epoch: 1,
                    policy: managed_operation_protocol_policy_v1(),
                },
            )
            .unwrap();
            (Arc::new(worker), thread)
        })
        .await
        .unwrap();
        let state = SelectedHostState::default();
        state
            .register_worker_connections(vec![(
                "test.parquet.worker".into(),
                "worker-entry-test".into(),
                "worker-entry-test:epoch-1".into(),
                Arc::clone(&worker),
            )])
            .await
            .unwrap();
        state
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .await
            .unwrap();
        assert_eq!(
            state
                .worker_job_application_projection()
                .applied_document_revision,
            Some(7)
        );
        tokio::task::spawn_blocking(move || {
            worker.shutdown().unwrap();
            runtime.join().unwrap().unwrap();
            drop(state);
        })
        .await
        .unwrap();
    }

    #[test]
    fn query_dispatch_freezes_every_committed_engine_setting_against_the_catalog() {
        let catalog = prisena_format_plugin_host::contract::lifecycle_test_operation_catalog_v1(
            &prisena_format_plugin_host::contract::PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
        );
        let mut declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .and_then(|operation| operation.query.as_ref())
            .unwrap()
            .clone();
        declaration.settings = vec![
            QuerySettingDescriptorV1::NullableInteger {
                key: "queryEngine.memoryLimitMib".into(),
                display_name: "Memory".into(),
                minimum: 256,
                maximum: 1_048_576,
                default: None,
            },
            QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.diskSpill".into(),
                display_name: "Spill".into(),
                default: true,
            },
            QuerySettingDescriptorV1::Integer {
                key: "queryEngine.targetPartitions".into(),
                display_name: "Partitions".into(),
                minimum: 0,
                maximum: 64,
                default: 0,
            },
            QuerySettingDescriptorV1::Integer {
                key: "queryEngine.batchSize".into(),
                display_name: "Batch size".into(),
                minimum: 512,
                maximum: 65_536,
                default: 8_192,
            },
            QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.parquetPushdownFilters".into(),
                display_name: "Pushdown".into(),
                default: false,
            },
        ];
        let snapshot = freeze_query_settings(
            &declaration,
            EffectiveQueryEngine {
                memory_limit_mib: Some(512),
                disk_spill: false,
                target_partitions: 4,
                batch_size: 1_024,
                parquet_pushdown_filters: true,
            },
        )
        .unwrap();
        assert_eq!(snapshot.schema, declaration.settings_schema);
        assert_eq!(snapshot.values.len(), declaration.settings.len());
        assert!(snapshot.values.contains(&QuerySettingValueV1::Integer {
            key: "queryEngine.batchSize".into(),
            value: 1_024,
        }));
    }

    #[test]
    fn workspace_paths_focus_their_owner_and_an_occupied_window_opens_another() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let _main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let state = SelectedHostState::default();
        let main = state.workbench("main").unwrap();
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();

        assert!(matches!(
            state
                .bind_local_workspace(app.handle(), "main", first.path().to_path_buf(), &NoFormats,)
                .unwrap(),
            PickWorkspaceRootResponse::BoundCaller { .. }
        ));
        let opened_window = match state
            .bind_local_workspace(
                app.handle(),
                "main",
                second.path().to_path_buf(),
                &NoFormats,
            )
            .unwrap()
        {
            PickWorkspaceRootResponse::OpenedWindow { window_id, .. } => window_id,
            _ => panic!("an occupied Window replaced its Workspace Root"),
        };
        assert_eq!(
            main.workspace().current().unwrap().unwrap().display_path,
            first.path().canonicalize().unwrap().to_string_lossy()
        );
        assert!(matches!(
            state
                .bind_local_workspace(
                    app.handle(),
                    &opened_window,
                    first.path().to_path_buf(),
                    &NoFormats,
                )
                .unwrap(),
            PickWorkspaceRootResponse::FocusedExisting { ref window_id } if window_id == "main"
        ));
    }
}
