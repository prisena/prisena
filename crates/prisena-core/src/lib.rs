//! PROTOTYPE ONLY.
//!
//! This backend answers one question: can a small Tauri shell expose real
//! Parquet structure and fully executed DataFusion plans without moving large
//! Arrow state into the webview? It deliberately keeps all inspection sessions
//! in memory.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use datafusion::prelude::{ParquetReadOptions, SQLOptions, SessionContext};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

const TABLE_NAME: &str = "data";

pub mod application_settings;
pub mod connection_registry;
mod paimon_lifecycle;
pub mod remote_access;
mod remote_parquet_query;
pub mod workspace_root;

/// Compatibility namespaces expose only shell-facing evidence types. The
/// kernel no longer re-exports each leaf module's whole interface; a narrower
/// Rust consumer can depend on the corresponding crate directly.
pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

pub mod paimon_table {
    pub use prisena_paimon::{
        PaimonAccountPage, PaimonAccountPageRequest, PaimonCurrentRevisionRoot,
        PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonRetainedValueWindow,
    };
}

pub mod parquet_inspection {
    pub use prisena_parquet::{
        ColumnChunkPage, ParquetDataPreview, ParquetOverview, ParquetPageDetail, ParquetPagePage,
        ParquetPreviewScope, RowGroupPage,
    };
}

pub mod execution_run {
    pub use prisena_query::{ArrowBatchSummary, PlanEvidence, ResultColumn};
}

pub use paimon_lifecycle::{
    OrderedRevisionRelationshipReference, PaimonRunCapacityAxis, PaimonRunCapacityPhase,
    PaimonRunEvidenceLeaseReference, QueryScanAccountAvailability, QueryScanNotImplementedReason,
};

use prisena_capture::{
    CaptureCheckpoint, CaptureLimits, CapturePhase, CaptureProgress, CaptureRuntime,
    OptionalCaptureSection, OptionalSectionAccount, PaimonCaptureLimits,
    PreparedOptionalCaptureSection, ResourceAxis, ResourceDelta, RetainedAccount, RetainedAudit,
};
pub use prisena_model::CommandResult;
use prisena_model::{
    FileStamp, OpenBudgetPolicy, PaimonResourceVector, ParquetOpenBudget, elapsed_millis,
    file_stamp, make_scoped_id, source_revision, truncate_chars,
};
use prisena_paimon::{
    PaimonAccountPage, PaimonAccountPageRequest, PaimonCurrentRevisionRoot,
    PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview, PaimonRetainedValueWindow,
    PaimonSession, open_paimon_table_with_capture, open_remote_paimon_table_with_capture,
};
use prisena_parquet::{
    ColumnChunkPage, ParquetDataPreview, ParquetOverview, ParquetPageDetail, ParquetPagePage,
    ParquetPreviewScope, ParquetSubject, RowGroupPage, ensure_unchanged,
    inspect_parquet_file_with_policy,
};
use prisena_query::{ArrowBatchSummary, PlanEvidence, ResultColumn};

use connection_registry::{
    AccessLease, ConnectionAuthorityError, ConnectionAvailability, SessionAccessIntent,
};
use remote_access::{
    BoundS3Object, BoundS3ParquetReader, PaimonOptionalCapacityAxis, PaimonOptionalClosureStage,
    PaimonOptionalFailureSource, PaimonTableClosure, PreparedPaimonOptionalClosureStage,
    RemoteAccessErrorCode, RemoteParquetOverviewErrorCode, RemoteReadBudgetPolicy,
    RemoteReadCancellation, RemoteReadProgress, RemoteReadProgressHandle, RemoteReadPurpose,
    RemoteReadSummary, RemoteSourceAccessProjection, S3ConnectionClient, S3ObjectScope,
};

use workspace_root::{
    LocalWorkspaceRoot, PickLocalWorkspaceRootResponse, PreparedLocalWorkspaceRoot,
    PreparedMountedWorkspaceRoot, WorkspaceActivationMode, WorkspaceEntryActivation,
    WorkspaceEntryPage, WorkspaceEntryRecognitionBatch,
};

pub struct Workbench {
    sessions: RwLock<BTreeMap<String, InspectionSession>>,
    session_accounts: RwLock<BTreeMap<String, RetainedAccount>>,
    session_admission_gate: Mutex<()>,
    open_attempt: Mutex<Option<OpenAttemptRecord>>,
    open_budget_policy: RwLock<OpenBudgetPolicy>,
    workspace_roots: RwLock<workspace_root::WorkspaceRootRegistry>,
    process_runtime: ProcessWorkbenchRuntime,
    session_sequence: AtomicU64,
    open_attempt_sequence: AtomicU64,
    run_sequence: AtomicU64,
}

/// Process-wide admission shared by every native Window Workbench.
///
/// Window-local Roots, Sessions, Open attempts, and identity registries never
/// enter this owner. The sole current process-wide invariant is one complete
/// query Run at a time; future application-wide admission may deepen this
/// concrete module without exposing a generic runtime interface.
#[derive(Clone, Default)]
pub struct ProcessWorkbenchRuntime {
    run_gate: Arc<Mutex<()>>,
}

impl ProcessWorkbenchRuntime {
    /// Creates one empty Window-owned Workbench sharing only process-wide Run
    /// admission with its siblings.
    pub fn new_window_workbench(&self) -> Workbench {
        Workbench::with_process_runtime(self.clone(), OpenBudgetPolicy::default())
            .expect("the repository's default Open budget policy must be valid")
    }
}

#[derive(Clone)]
struct OpenAttempt {
    request_id: String,
    runtime: CaptureRuntime,
    remote_cancellation: RemoteReadCancellation,
    remote_progress: Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    policy: OpenBudgetPolicy,
}

struct OpenAttemptRecord {
    request_id: String,
    runtime: CaptureRuntime,
    remote_cancellation: RemoteReadCancellation,
    remote_progress: Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    publication_claimed: bool,
    terminal: Option<OpenAttemptTerminal>,
}

#[derive(Clone)]
enum OpenAttemptTerminal {
    Succeeded,
    Failed(String),
    Canceled,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenAttemptStatus {
    Running,
    Canceling,
    Succeeded,
    Failed,
    Canceled,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAttemptSnapshot {
    open_request_id: String,
    status: OpenAttemptStatus,
    progress: CaptureProgress,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_progress: Option<RemoteReadProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<String>,
}

impl OpenAttemptRecord {
    fn snapshot(&self) -> OpenAttemptSnapshot {
        let progress = self.runtime.progress();
        let (status, failure) = match &self.terminal {
            Some(OpenAttemptTerminal::Succeeded) => (OpenAttemptStatus::Succeeded, None),
            Some(OpenAttemptTerminal::Failed(failure)) => {
                (OpenAttemptStatus::Failed, Some(failure.clone()))
            }
            Some(OpenAttemptTerminal::Canceled) => (OpenAttemptStatus::Canceled, None),
            None if progress.cancel_requested => (OpenAttemptStatus::Canceling, None),
            None => (OpenAttemptStatus::Running, None),
        };
        OpenAttemptSnapshot {
            open_request_id: self.request_id.clone(),
            status,
            progress,
            remote_read_progress: self
                .remote_progress
                .lock()
                .expect("Open remote progress lock poisoned")
                .as_ref()
                .map(RemoteReadProgressHandle::snapshot),
            failure,
        }
    }
}

impl Default for Workbench {
    fn default() -> Self {
        Self::with_process_runtime(
            ProcessWorkbenchRuntime::default(),
            OpenBudgetPolicy::default(),
        )
        .expect("the repository's default Open budget policy must be valid")
    }
}

impl Workbench {
    pub fn with_open_budget_policy(policy: OpenBudgetPolicy) -> CommandResult<Self> {
        Self::with_process_runtime(ProcessWorkbenchRuntime::default(), policy)
    }

    fn with_process_runtime(
        process_runtime: ProcessWorkbenchRuntime,
        policy: OpenBudgetPolicy,
    ) -> CommandResult<Self> {
        policy.validate()?;
        Ok(Self {
            sessions: RwLock::new(BTreeMap::new()),
            session_accounts: RwLock::new(BTreeMap::new()),
            session_admission_gate: Mutex::new(()),
            open_attempt: Mutex::new(None),
            open_budget_policy: RwLock::new(policy),
            workspace_roots: RwLock::new(workspace_root::WorkspaceRootRegistry::default()),
            process_runtime,
            session_sequence: AtomicU64::new(0),
            open_attempt_sequence: AtomicU64::new(0),
            run_sequence: AtomicU64::new(0),
        })
    }

    /// Replace the policy only for Opens that start after this write. Active
    /// attempts and published Sessions keep the policy version they froze.
    pub async fn replace_open_budget_policy(&self, policy: OpenBudgetPolicy) -> CommandResult<()> {
        policy.validate()?;
        *self.open_budget_policy.write().await = policy;
        Ok(())
    }

    pub async fn open_budget_policy(&self) -> OpenBudgetPolicy {
        self.open_budget_policy.read().await.clone()
    }
}

fn validate_open_request_id(open_request_id: &str) -> CommandResult<()> {
    if open_request_id.is_empty() || open_request_id.len() > 128 {
        return Err("openRequestId must contain between 1 and 128 bytes".to_string());
    }
    if !open_request_id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(
            "openRequestId may contain only ASCII letters, digits, '-', '_', '.', and ':'"
                .to_string(),
        );
    }
    Ok(())
}

fn next_internal_open_request_id(state: &Workbench) -> String {
    let sequence = state.open_attempt_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    format!("internal-open-{sequence}")
}

async fn begin_open_attempt(
    state: &Workbench,
    open_request_id: String,
    policy: OpenBudgetPolicy,
) -> CommandResult<OpenAttempt> {
    validate_open_request_id(&open_request_id)?;
    policy.validate()?;
    let runtime = CaptureRuntime::new_with_paimon(
        policy.policy_version.clone(),
        capture_limits(&policy),
        PaimonCaptureLimits::from_open_policy(&policy),
    )
    .map_err(|error| error.to_string())?;
    let remote_cancellation = RemoteReadCancellation::default();
    let remote_progress = Arc::new(std::sync::Mutex::new(None));
    let mut current = state.open_attempt.lock().await;
    if let Some(existing) = current.as_ref() {
        if existing.terminal.is_none() {
            return Err(
                "Another Open attempt is already running; foreground Opens are not queued"
                    .to_string(),
            );
        }
        if existing.request_id == open_request_id {
            return Err(format!(
                "openRequestId `{open_request_id}` has already reached a terminal state and cannot be reused"
            ));
        }
    }
    *current = Some(OpenAttemptRecord {
        request_id: open_request_id.clone(),
        runtime: runtime.clone(),
        remote_cancellation: remote_cancellation.clone(),
        remote_progress: Arc::clone(&remote_progress),
        publication_claimed: false,
        terminal: None,
    });
    Ok(OpenAttempt {
        request_id: open_request_id,
        runtime,
        remote_cancellation,
        remote_progress,
        policy,
    })
}

pub async fn get_open_attempt(
    state: &Workbench,
    open_request_id: String,
) -> CommandResult<OpenAttemptSnapshot> {
    validate_open_request_id(&open_request_id)?;
    state
        .open_attempt
        .lock()
        .await
        .as_ref()
        .filter(|attempt| attempt.request_id == open_request_id)
        .map(OpenAttemptRecord::snapshot)
        .ok_or_else(|| format!("Open attempt `{open_request_id}` is not current"))
}

pub async fn cancel_open_attempt(
    state: &Workbench,
    open_request_id: String,
) -> CommandResult<bool> {
    validate_open_request_id(&open_request_id)?;
    let current = state.open_attempt.lock().await;
    let Some(attempt) = current
        .as_ref()
        .filter(|attempt| attempt.request_id == open_request_id)
    else {
        return Ok(false);
    };
    if attempt.terminal.is_some() || attempt.publication_claimed {
        return Ok(false);
    }
    let first = attempt.runtime.request_cancel();
    attempt.remote_cancellation.cancel();
    Ok(first)
}

async fn settle_open_result<T>(
    state: &Workbench,
    attempt: &OpenAttempt,
    result: CommandResult<T>,
) -> CommandResult<T> {
    match result {
        Ok(value) => Ok(value),
        Err(failure) => {
            let canceled = {
                let mut current = state.open_attempt.lock().await;
                let record = current
                    .as_mut()
                    .filter(|record| record.request_id == attempt.request_id)
                    .ok_or_else(|| {
                        format!(
                            "Open attempt `{}` disappeared before it reached a terminal state",
                            attempt.request_id
                        )
                    })?;
                if record.terminal.is_some() {
                    return Err(failure);
                }
                if record.runtime.progress().cancel_requested {
                    true
                } else {
                    record.remote_cancellation.cancel();
                    record.terminal = Some(OpenAttemptTerminal::Failed(truncate_chars(
                        failure.clone(),
                        2_048,
                    )));
                    false
                }
            };
            if !canceled {
                return Err(failure);
            }

            // The foreground gate remains occupied until every worker, source
            // subject, and transactional reservation has unwound.
            attempt.runtime.cancel_and_drain().await;
            let mut current = state.open_attempt.lock().await;
            if let Some(record) = current
                .as_mut()
                .filter(|record| record.request_id == attempt.request_id)
                && record.terminal.is_none()
            {
                record.terminal = Some(OpenAttemptTerminal::Canceled);
            }
            Err(format!(
                "Open attempt `{}` was canceled",
                attempt.request_id
            ))
        }
    }
}

/// Adopt one already-authorized local directory as the open Workspace Root.
///
/// Choosing the directory is the shell's job — a native picker in the Tauri
/// app — because only the shell can obtain the user's authorization. The
/// kernel validates and registers whatever path that produced, so no frontend
/// can widen discovery by handing over an arbitrary string without going
/// through the same validation.
pub async fn open_local_workspace_root(
    state: &Workbench,
    path: PathBuf,
) -> CommandResult<PickLocalWorkspaceRootResponse> {
    let prepared = prepare_local_workspace_root(path).await?;
    let root = open_prepared_local_workspace_root(state, &prepared).await?;
    Ok(PickLocalWorkspaceRootResponse::selected(root))
}

/// Validates and canonicalizes picker output without binding it to a Window.
/// The returned value is native-only and exposes no path string.
pub async fn prepare_local_workspace_root(
    path: PathBuf,
) -> CommandResult<PreparedLocalWorkspaceRoot> {
    tokio::task::spawn_blocking(move || workspace_root::prepare_local_workspace_root(path))
        .await
        .map_err(|error| format!("Workspace Root picker worker failed: {error}"))?
}

/// Binds an already validated local path, preserving the legacy core behavior
/// that replaces this Workbench's current Root. Native multi-Window routing
/// uses the stricter blank-only entry point below.
pub async fn open_prepared_local_workspace_root(
    state: &Workbench,
    prepared: &PreparedLocalWorkspaceRoot,
) -> CommandResult<LocalWorkspaceRoot> {
    workspace_root::register_local_workspace_root(&state.workspace_roots, prepared).await
}

/// Atomically binds a prepared path only when the Window has neither a Root
/// nor any published Session. Session publication and close share the same
/// admission gate, so a concurrent Open cannot make this decision stale.
pub async fn bind_prepared_local_workspace_root_if_blank(
    state: &Workbench,
    prepared: &PreparedLocalWorkspaceRoot,
) -> CommandResult<Option<LocalWorkspaceRoot>> {
    let _admission = state.session_admission_gate.lock().await;
    if !state.sessions.read().await.is_empty()
        || workspace_root::has_open_workspace_root(&state.workspace_roots).await
    {
        return Ok(None);
    }
    workspace_root::register_local_workspace_root(&state.workspace_roots, prepared)
        .await
        .map(Some)
}

/// Builds one native-only object-store Root binding from an exact capability
/// and the safe registry projection that selected it. This performs no remote
/// request; listing remains lazy in the Explorer.
pub fn prepare_mounted_workspace_root(
    mounted_root: connection_registry::MountedRootProjection,
    lease: AccessLease,
) -> CommandResult<PreparedMountedWorkspaceRoot> {
    let client = S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| error.to_string())?;
    workspace_root::prepare_mounted_workspace_root(mounted_root, client.mounted_scope())
}

/// Atomically binds a prepared Mounted Root only to a truly blank Window.
/// The Session admission gate is shared with publication just like the local
/// Root path, so an in-flight Open cannot make the blank decision stale.
pub async fn bind_prepared_mounted_workspace_root_if_blank(
    state: &Workbench,
    prepared: &PreparedMountedWorkspaceRoot,
) -> CommandResult<Option<LocalWorkspaceRoot>> {
    let _admission = state.session_admission_gate.lock().await;
    if !state.sessions.read().await.is_empty()
        || workspace_root::has_open_workspace_root(&state.workspace_roots).await
    {
        return Ok(None);
    }
    workspace_root::register_mounted_workspace_root(&state.workspace_roots, prepared)
        .await
        .map(Some)
}

/// Performs the one bucket/prefix-scoped operation used by Mounted Root Check.
/// The prepared capability was derived from registry state and exposes no
/// object-store configuration to the shell.
pub async fn check_prepared_mounted_workspace_root(
    prepared: &PreparedMountedWorkspaceRoot,
) -> Result<remote_access::RemoteReadSummary, remote_access::RemoteAccessError> {
    prepared.check_bucket().await
}

/// Admits a Window-bound Check completion only while the same Mounted Root
/// generation remains current in that caller's Workbench.
pub async fn mounted_workspace_root_generation_matches(
    state: &Workbench,
    mount_id: &str,
    generation: u64,
) -> bool {
    workspace_root::mounted_root_generation_matches(&state.workspace_roots, mount_id, generation)
        .await
}

pub async fn list_workspace_entries(
    state: &Workbench,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    workspace_root::list_workspace_entries_inner(
        state,
        &root_id,
        parent_entry_id.as_deref(),
        cursor.as_deref(),
        limit,
    )
    .await
}

/// Advances one bounded native-owned recognition batch for the current Root
/// generation. Callers identify only the opaque Root and generation; source
/// paths, object keys, probe selection, and concurrency remain native-owned.
pub async fn recognize_workspace_entries(
    state: &Workbench,
    root_id: String,
    generation: u64,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryRecognitionBatch> {
    workspace_root::recognize_workspace_entries_inner(
        state,
        &root_id,
        generation,
        limit.unwrap_or(0),
    )
    .await
}

pub async fn activate_workspace_entry(
    state: &Workbench,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
) -> CommandResult<WorkspaceEntryActivation> {
    workspace_root::activate_workspace_entry_inner(state, &root_id, &entry_id, mode).await
}

pub async fn activate_workspace_entry_with_request(
    state: &Workbench,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
    open_request_id: String,
) -> CommandResult<WorkspaceEntryActivation> {
    workspace_root::activate_workspace_entry_inner_with_request(
        state,
        &root_id,
        &entry_id,
        mode,
        Some(open_request_id),
    )
    .await
}

/// Activates either a local or remote Workspace entry while preserving the
/// structured failure contract for remote operations. Local failures remain
/// strings on the wire for compatibility with the existing local-only shell.
pub async fn activate_workspace_entry_with_typed_error(
    state: &Workbench,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
    open_request_id: Option<String>,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    workspace_root::activate_workspace_entry_inner_with_typed_error(
        state,
        &root_id,
        &entry_id,
        mode,
        open_request_id,
    )
    .await
}

pub async fn remove_workspace_root(state: &Workbench, root_id: String) -> CommandResult<bool> {
    Ok(workspace_root::remove_workspace_root_inner(&state.workspace_roots, &root_id).await)
}

/// Closes only the caller Window's current discovery path. Existing Sessions
/// and their retained evidence remain owned by that same Workbench.
pub async fn close_workspace_path(state: &Workbench) -> bool {
    workspace_root::close_workspace_path_inner(&state.workspace_roots).await
}

/// Native Window coordination uses this fact before deciding whether a picked
/// path may bind the caller or needs a new Window. It exposes no identity.
pub async fn is_blank_window_workbench(state: &Workbench) -> bool {
    let _admission = state.session_admission_gate.lock().await;
    state.sessions.read().await.is_empty()
        && !workspace_root::has_open_workspace_root(&state.workspace_roots).await
}

pub async fn current_workspace_root(state: &Workbench) -> Option<LocalWorkspaceRoot> {
    workspace_root::current_workspace_root(&state.workspace_roots).await
}

#[derive(Clone)]
pub(crate) struct ParquetSession {
    subject: ParquetSubject,
    overview: FileOverview,
    source: ParquetSessionSource,
}

#[derive(Clone)]
enum ParquetSessionSource {
    Local,
    Remote {
        scope: S3ObjectScope,
        relative_key: String,
        object: BoundS3Object,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    },
}

#[derive(Clone)]
struct PaimonInspectionSession {
    format: Arc<PaimonSession>,
    source: PaimonSessionSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PublicationAudit {
    retained: RetainedAudit,
    paimon_resources: PaimonResourceVector,
}

impl PublicationAudit {
    fn parquet(retained: RetainedAudit) -> Self {
        Self {
            retained,
            paimon_resources: PaimonResourceVector::default(),
        }
    }
}

#[derive(Clone)]
enum PaimonSessionSource {
    Local,
    Remote {
        table_relative_prefix: String,
        closure: PaimonTableClosure,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
        open_summary: Box<RemoteReadSummary>,
    },
}

impl PaimonInspectionSession {
    fn remeasure_publication_audit(&self) -> CommandResult<PublicationAudit> {
        let format = self.format.remeasure_retained_audit()?;
        let mut retained = RetainedAudit {
            retained_bytes: format.retained_bytes,
            witnessed_subjects: format.witnessed_subjects,
            provider_paths: format.provider_paths,
            opaque_handles: format.opaque_handles,
        };
        let mut paimon_resources = format.paimon_resources;
        if let PaimonSessionSource::Remote { closure, .. } = &self.source {
            let closure = closure
                .retained_audit()
                .map_err(|error| error.to_string())?;
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(closure.retained_bytes)
                .ok_or_else(|| "Remote Paimon retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = closure.members;
            paimon_resources.remote_closure_retained_bytes = closure.retained_bytes;
            paimon_resources.positive_object_revisions = closure.positive_object_revisions;
            paimon_resources.negative_observations = closure.negative_absence_observations;
            paimon_resources.closure_members = closure.members;
        }
        Ok(PublicationAudit {
            retained,
            paimon_resources,
        })
    }
}

/// The seam between formats sits here, not at structure (ADR-0026). Everything
/// above this type — open, close, Revision validation, paging, the preview
/// envelope, containment — is shared; everything below it stays format-native.
#[derive(Clone)]
enum InspectionSession {
    Parquet(Box<ParquetSession>),
    Paimon(Arc<PaimonInspectionSession>),
}

impl InspectionSession {
    fn overview(&self) -> FileOverview {
        match self {
            Self::Parquet(session) => session.overview.clone(),
            Self::Paimon(session) => FileOverview::PaimonTable {
                overview: Box::new(session.format.overview().clone()),
                source_access: match &session.source {
                    PaimonSessionSource::Local => SourceAccess::Local,
                    PaimonSessionSource::Remote { closure, .. } => SourceAccess::Remote {
                        access: closure
                            .source_access_projection(
                                session.format.overview().source_revision.clone(),
                            )
                            .expect("a published remote Paimon Session retains its source object"),
                    },
                },
                remote_read_summary: match &session.source {
                    PaimonSessionSource::Local => None,
                    PaimonSessionSource::Remote { open_summary, .. } => {
                        Some(open_summary.as_ref().clone())
                    }
                },
            },
        }
    }

    fn session_id(&self) -> &str {
        match self {
            Self::Parquet(session) => session.overview.session_id(),
            Self::Paimon(session) => &session.format.overview().session_id,
        }
    }

    fn cancel_remote_reads(&self) {
        match self {
            Self::Parquet(session) => {
                if let ParquetSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
            Self::Paimon(session) => {
                if let PaimonSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
        }
    }

    /// The Parquet file one structure call should read.
    ///
    /// A Parquet Session resolves an absent reference to its own file. A Paimon
    /// Session requires a reference and rejects any its walk did not mint.
    fn parquet_subject(&self, file_reference: Option<&str>) -> CommandResult<ParquetSubject> {
        match (self, file_reference) {
            (Self::Parquet(session), None) => Ok(session.subject.clone()),
            (Self::Parquet(_), Some(_)) => Err(
                "This session is a single Parquet file, so it has no addressable file references"
                    .to_string(),
            ),
            (Self::Paimon(session), Some(reference)) => session.format.parquet_subject(reference),
            (Self::Paimon(_), None) => Err(
                "This session is a Paimon table, so Parquet structure needs the data file to read"
                    .to_string(),
            ),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFileResponse {
    canceled: bool,
    overview: Option<FileOverview>,
}

impl OpenFileResponse {
    /// The user dismissed the shell's picker, so no Session was created.
    pub fn canceled() -> Self {
        Self {
            canceled: true,
            overview: None,
        }
    }

    pub fn opened(overview: FileOverview) -> Self {
        Self {
            canceled: false,
            overview: Some(overview),
        }
    }
}

/// Discriminated by target kind rather than widened with optional fields, so no
/// consumer has to decide which fields are meaningful for the target in front of
/// it (ADR-0026).
#[derive(Clone, Serialize)]
#[serde(
    tag = "targetKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FileOverview {
    ParquetFile {
        #[serde(flatten)]
        overview: Box<ParquetOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
    PaimonTable {
        #[serde(flatten)]
        overview: Box<PaimonOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
}

/// Safe local/remote provenance common to Session and immutable Run evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SourceAccess {
    Local,
    Remote {
        #[serde(flatten)]
        access: RemoteSourceAccessProjection,
    },
}

impl FileOverview {
    pub fn session_id(&self) -> &str {
        match self {
            Self::ParquetFile { overview, .. } => &overview.session_id,
            Self::PaimonTable { overview, .. } => &overview.session_id,
        }
    }

    /// The canonical path this Session opened.
    pub fn source_path(&self) -> &str {
        match self {
            Self::ParquetFile { overview, .. } => &overview.source_path,
            Self::PaimonTable { overview, .. } => &overview.source_path,
        }
    }

    pub fn source_revision(&self) -> &str {
        match self {
            Self::ParquetFile { overview, .. } => &overview.source_revision,
            Self::PaimonTable { overview, .. } => &overview.source_revision,
        }
    }

    pub fn source_access(&self) -> &SourceAccess {
        match self {
            Self::ParquetFile { source_access, .. } | Self::PaimonTable { source_access, .. } => {
                source_access
            }
        }
    }
}

/// What a Run read, recorded on the Run itself.
///
/// A Run Tab outlives the navigation that produced it and is decoupled from the
/// Session that ran it, so the Run has to be able to name its own Target
/// Revision without asking anything else. For a Paimon table that means the
/// bound snapshot and schema as numbers rather than only inside a label, so a
/// reader never has to parse the Revision string back apart (ADR-0027).
#[derive(Serialize)]
#[serde(tag = "targetKind", rename_all = "camelCase")]
pub enum RunTargetBinding {
    #[serde(rename_all = "camelCase")]
    ParquetFile {
        source_name: String,
        source_revision: String,
        source_access: SourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    PaimonTable {
        source_name: String,
        source_revision: String,
        branch: String,
        snapshot_id: i64,
        schema_id: i64,
        source_access: SourceAccess,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    run_id: String,
    status: RunStatus,
    duration_ms: u64,
    sql: String,
    target_binding: RunTargetBinding,
    plan_evidence: PlanEvidence,
    columns: Vec<ResultColumn>,
    rows: Vec<Vec<Value>>,
    total_rows: u64,
    total_batches: usize,
    batches: Vec<ArrowBatchSummary>,
    query_scan_account_availability: QueryScanAccountAvailability,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Completed,
}

/// Existing Parquet evidence plus optional bounded transport evidence for the
/// exact Live Source Read that produced it. The flattened shape preserves the
/// established shell contract; local reads omit the remote-only projection.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetLiveReadResult<T> {
    #[serde(flatten)]
    evidence: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteSessionOperation {
    Open,
    Preview,
    PageDetail,
    Query,
    SeparateTarget,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteAvailabilityEffect {
    None,
    FileReferenceUnavailable,
    QueryUnavailable,
    SessionLiveReadsUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteNextAction {
    RetrySameRevision,
    OpenLatestRevision,
    ReopenFromCurrentRoot,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteOperationErrorCode {
    InvalidScope,
    CredentialUnavailable,
    CredentialExpired,
    Revoked,
    PermissionDenied,
    EndpointUnavailable,
    Timeout,
    Throttled,
    RemoteRequestBudgetExceeded,
    RemoteByteBudgetExceeded,
    RemoteObjectBudgetExceeded,
    RevisionGuardUnavailable,
    RevisionGuardUnsupported,
    ObjectChanged,
    ObjectMissing,
    ObjectVersionUnavailable,
    SnapshotExpired,
    QueryInputUnavailable,
    NotInValidatedClosure,
    RangeUnsupported,
    ReadOnlyViolation,
    TransportPolicyRejected,
    ProtocolViolation,
    Canceled,
    FormatFailure,
    AdmissionFailed,
    QueryFailed,
}

/// Bounded, serializable terminal state for a remote-capable Session command.
/// `scope` is an opaque Session or File Reference already known to the caller.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOperationErrorEnvelope {
    code: RemoteOperationErrorCode,
    operation: RemoteSessionOperation,
    scope: String,
    availability_effect: RemoteAvailabilityEffect,
    next_action: RemoteNextAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
    safe_message: &'static str,
}

/// Local errors retain the existing string contract. Remote Session failures
/// cross the shell seam only through the bounded structured envelope.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum SessionCommandError {
    Local(String),
    Remote(Box<RemoteOperationErrorEnvelope>),
}

impl std::fmt::Display for SessionCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(message) => formatter.write_str(message),
            Self::Remote(error) => formatter.write_str(error.safe_message),
        }
    }
}

impl std::error::Error for SessionCommandError {}

impl<T> ParquetLiveReadResult<T> {
    fn local(evidence: T) -> Self {
        Self {
            evidence,
            remote_read_summary: None,
        }
    }

    fn remote(evidence: T, remote_read_summary: RemoteReadSummary) -> Self {
        Self {
            evidence,
            remote_read_summary: Some(remote_read_summary),
        }
    }
}

/// Open one already-authorized local Parquet file as a new Inspection Session.
pub async fn open_parquet_file(state: &Workbench, path: PathBuf) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_parquet_file_with_request(state, path, open_request_id).await
}

pub async fn open_parquet_file_with_request(
    state: &Workbench,
    path: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (current, audit) =
            stage_parquet_session(path, session_number, &attempt.policy, &attempt.runtime).await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Parquet(Box::new(current)),
            PublicationAudit::parquet(audit),
        )
        .await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

/// Open one native-authorized S3 object through the existing Parquet Session
/// seam. The caller must obtain `lease` from `ConnectionAuthority`; this
/// function is not a shell command and accepts no credential or endpoint.
pub async fn open_remote_parquet_file(
    state: &Workbench,
    lease: AccessLease,
    relative_key: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let client = S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
            .map_err(|error| error.to_string())?;
        stage_and_publish_remote_parquet(
            state,
            &attempt,
            client.mounted_scope(),
            relative_key,
            session_number,
        )
        .await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

async fn stage_and_publish_remote_parquet(
    state: &Workbench,
    attempt: &OpenAttempt,
    scope: S3ObjectScope,
    relative_key: String,
    session_number: u64,
) -> CommandResult<FileOverview> {
    let (current, audit) = stage_remote_parquet_session(
        scope,
        relative_key,
        session_number,
        &attempt.policy,
        &attempt.runtime,
        attempt.remote_cancellation.clone(),
        &attempt.remote_progress,
    )
    .await?;
    publish_open(
        state,
        attempt,
        InspectionSession::Parquet(Box::new(current)),
        PublicationAudit::parquet(audit),
    )
    .await
}

#[cfg(test)]
async fn stage_and_publish_remote_paimon(
    state: &Workbench,
    attempt: &OpenAttempt,
    scope: S3ObjectScope,
    table_relative_prefix: String,
    session_number: u64,
) -> CommandResult<FileOverview> {
    let (current, audit) = stage_remote_paimon_session_with_typed_error(RemotePaimonStageRequest {
        scope,
        table_relative_prefix,
        session_number,
        policy: &attempt.policy,
        runtime: &attempt.runtime,
        cancellation: attempt.remote_cancellation.clone(),
        remote_progress: &attempt.remote_progress,
        error_scope: "pending-open".to_owned(),
    })
    .await
    .map_err(|error| error.to_string())?;
    publish_open(
        state,
        attempt,
        InspectionSession::Paimon(Arc::new(current)),
        audit,
    )
    .await
}

/// Test-only capability seam for exercising a prepared transport/runtime while
/// preserving the production Open Attempt, capture, and publication path.
#[cfg(test)]
pub(crate) async fn open_remote_parquet_file_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    relative_key: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result =
        stage_and_publish_remote_parquet(state, &attempt, scope, relative_key, session_number)
            .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_remote_paimon_table_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    table_relative_prefix: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = stage_and_publish_remote_paimon(
        state,
        &attempt,
        scope,
        table_relative_prefix,
        session_number,
    )
    .await;
    settle_open_result(state, &attempt, result).await
}

/// The picker entry point. `activate_workspace_entry` in `workspace_root.rs`
/// is the other: it opens a table candidate the Explorer's own discovery
/// already classified (ADR-0021's amendment).
/// Open one already-authorized local Paimon table directory, binding its
/// latest `main`-branch snapshot as a new Inspection Session.
pub async fn open_paimon_table_directory(
    state: &Workbench,
    path: PathBuf,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_paimon_table_directory_with_request(state, path, open_request_id).await
}

pub async fn open_paimon_table_directory_with_request(
    state: &Workbench,
    path: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_paimon_session(path, session_number, &attempt.policy, &attempt.runtime).await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Paimon(Arc::new(PaimonInspectionSession {
                format: Arc::new(session),
                source: PaimonSessionSource::Local,
            })),
            audit,
        )
        .await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

pub async fn open_latest_revision(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_latest_revision_with_request(state, session_id, open_request_id).await
}

pub async fn open_latest_revision_with_request(
    state: &Workbench,
    session_id: &str,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    // Refresh reads the source again on purpose. The originating session can
    // represent an older revision and remains available until it is closed.
    let source = inspection_session(state, session_id).await?;
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (opened, audit) = match source {
            InspectionSession::Parquet(session) => {
                let (reloaded, audit) = match session.source {
                    ParquetSessionSource::Local => {
                        let path = session.subject.path().to_path_buf();
                        stage_parquet_session(
                            path,
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                        )
                        .await?
                    }
                    ParquetSessionSource::Remote {
                        scope: _,
                        relative_key: _,
                        ..
                    } => {
                        return Err(
                            "Remote Open Latest requires a fresh Session-bound Access Lease"
                                .to_owned(),
                        );
                    }
                };
                (
                    InspectionSession::Parquet(Box::new(reloaded)),
                    PublicationAudit::parquet(audit),
                )
            }
            InspectionSession::Paimon(session) => {
                // Re-resolving the latest snapshot walks and pins again, so the new
                // Session's evidence and its Revision label describe the same commit.
                let PaimonSessionSource::Local = session.source else {
                    return Err(
                        "Remote Open Latest requires a fresh Session-bound Access Lease".to_owned(),
                    );
                };
                let table_dir = session.format.table_dir().to_path_buf();
                let (opened, audit) = stage_paimon_session(
                    table_dir,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (
                    InspectionSession::Paimon(Arc::new(PaimonInspectionSession {
                        format: Arc::new(opened),
                        source: PaimonSessionSource::Local,
                    })),
                    audit,
                )
            }
        };
        publish_open(state, &attempt, opened, audit).await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

/// Returns an opaque native-only intent when the source Session requires a
/// fresh Connection credential Generation for Open Latest. Local Sessions do
/// not cross the Connection Authority boundary.
pub async fn remote_session_access_intent(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<Option<SessionAccessIntent>> {
    let source = inspection_session(state, session_id).await?;
    Ok(match source {
        InspectionSession::Parquet(session) => match session.source {
            ParquetSessionSource::Remote { scope, .. } => Some(scope.session_reacquire_intent()),
            ParquetSessionSource::Local => None,
        },
        InspectionSession::Paimon(session) => match &session.source {
            PaimonSessionSource::Remote { closure, .. } => {
                Some(closure.scope().session_reacquire_intent())
            }
            PaimonSessionSource::Local => None,
        },
    })
}

/// Reopens one remote Parquet Session's exact source through a newly
/// reacquired credential Generation. The fresh lease must still project the
/// retained Session's Connection Revision and Mounted Root binding; mutable
/// current Mount state is never consulted or adopted.
pub async fn open_latest_remote_revision(
    state: &Workbench,
    session_id: &str,
    fresh_lease: AccessLease,
) -> CommandResult<FileOverview> {
    open_latest_remote_revision_with_typed_error(state, session_id, fresh_lease, None)
        .await
        .map_err(|error| error.to_string())
}

pub async fn open_latest_remote_revision_with_request(
    state: &Workbench,
    session_id: &str,
    fresh_lease: AccessLease,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    open_latest_remote_revision_with_typed_error(
        state,
        session_id,
        fresh_lease,
        Some(open_request_id),
    )
    .await
    .map_err(|error| error.to_string())
}

/// Reopens one remote Parquet source while retaining the bounded remote error
/// envelope across credential reacquisition, guarded reads, and publication.
pub async fn open_latest_remote_revision_with_typed_error(
    state: &Workbench,
    session_id: &str,
    fresh_lease: AccessLease,
    open_request_id: Option<String>,
) -> Result<FileOverview, SessionCommandError> {
    let operation = RemoteSessionOperation::Open;
    let error_scope = session_id.to_owned();
    let source = inspection_session(state, session_id).await.map_err(|_| {
        remote_operation_error(
            operation,
            error_scope.clone(),
            RemoteOperationErrorCode::InvalidScope,
            None,
        )
    })?;
    enum RemoteLatestSource {
        Parquet {
            scope: S3ObjectScope,
            relative_key: String,
        },
        Paimon {
            scope: S3ObjectScope,
            table_relative_prefix: String,
        },
    }
    let retained = match source {
        InspectionSession::Parquet(session) => match session.source {
            ParquetSessionSource::Remote {
                scope,
                relative_key,
                ..
            } => RemoteLatestSource::Parquet {
                scope,
                relative_key,
            },
            ParquetSessionSource::Local => {
                return Err(remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        },
        InspectionSession::Paimon(session) => match &session.source {
            PaimonSessionSource::Remote {
                table_relative_prefix,
                closure,
                ..
            } => RemoteLatestSource::Paimon {
                scope: closure.scope(),
                table_relative_prefix: table_relative_prefix.clone(),
            },
            PaimonSessionSource::Local => {
                return Err(remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        },
    };

    let client = S3ConnectionClient::from_lease(fresh_lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            remote_operation_error_from_access(operation, error_scope.clone(), error.code(), None)
        })?;
    let fresh_scope = client.mounted_scope();
    let retained_scope = match &retained {
        RemoteLatestSource::Parquet { scope, .. } | RemoteLatestSource::Paimon { scope, .. } => {
            scope
        }
    };
    if !retained_scope.same_binding(&fresh_scope) {
        return Err(remote_operation_error(
            operation,
            error_scope,
            RemoteOperationErrorCode::InvalidScope,
            None,
        ));
    }

    let policy = state.open_budget_policy().await;
    let request_id = open_request_id.unwrap_or_else(|| next_internal_open_request_id(state));
    let attempt = begin_open_attempt(state, request_id, policy)
        .await
        .map_err(|_| {
            remote_operation_error(
                operation,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (opened, audit) = match retained {
            RemoteLatestSource::Parquet { relative_key, .. } => {
                let (opened, audit) =
                    stage_remote_parquet_session_with_typed_error(RemoteParquetStageRequest {
                        scope: fresh_scope,
                        relative_key,
                        session_number,
                        policy: &attempt.policy,
                        runtime: &attempt.runtime,
                        cancellation: attempt.remote_cancellation.clone(),
                        remote_progress: &attempt.remote_progress,
                        error_scope: error_scope.clone(),
                    })
                    .await?;
                (
                    InspectionSession::Parquet(Box::new(opened)),
                    PublicationAudit::parquet(audit),
                )
            }
            RemoteLatestSource::Paimon {
                table_relative_prefix,
                ..
            } => {
                let (opened, audit) =
                    stage_remote_paimon_session_with_typed_error(RemotePaimonStageRequest {
                        scope: fresh_scope,
                        table_relative_prefix,
                        session_number,
                        policy: &attempt.policy,
                        runtime: &attempt.runtime,
                        cancellation: attempt.remote_cancellation.clone(),
                        remote_progress: &attempt.remote_progress,
                        error_scope: error_scope.clone(),
                    })
                    .await?;
                (InspectionSession::Paimon(Arc::new(opened)), audit)
            }
        };
        publish_open(state, &attempt, opened, audit)
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })
    }
    .await;

    match result {
        Ok(overview) => settle_open_result(state, &attempt, Ok(overview))
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            }),
        Err(error) => {
            let _ =
                settle_open_result::<FileOverview>(state, &attempt, Err(error.to_string())).await;
            Err(error)
        }
    }
}

/// Converts native Connection-Authority reacquisition failures into the same
/// bounded Open envelope used by the guarded transport. The authority error is
/// consumed here and no settings, Keychain, or OS detail reaches the WebView.
pub fn remote_open_reacquisition_error(
    session_id: String,
    error: ConnectionAuthorityError,
) -> SessionCommandError {
    let code = match error {
        ConnectionAuthorityError::CredentialResolutionUnavailable { availability } => {
            match availability {
                ConnectionAvailability::Expired => RemoteOperationErrorCode::CredentialExpired,
                ConnectionAvailability::Revoked => RemoteOperationErrorCode::Revoked,
                ConnectionAvailability::Unchecked
                | ConnectionAvailability::Ready
                | ConnectionAvailability::Missing
                | ConnectionAvailability::Locked
                | ConnectionAvailability::Unavailable
                | ConnectionAvailability::Misconfigured => {
                    RemoteOperationErrorCode::CredentialUnavailable
                }
            }
        }
        ConnectionAuthorityError::InvalidSessionAccessIntent
        | ConnectionAuthorityError::UnknownConnection
        | ConnectionAuthorityError::UnknownMountedRoot
        | ConnectionAuthorityError::StaleConnectionRevision { .. } => {
            RemoteOperationErrorCode::Revoked
        }
        ConnectionAuthorityError::NativeCredentialPresentation { .. }
        | ConnectionAuthorityError::NativeCredentialStore { .. }
        | ConnectionAuthorityError::NativeCredentialCompensationFailed { .. } => {
            RemoteOperationErrorCode::CredentialUnavailable
        }
        ConnectionAuthorityError::StaleDocumentRevision { .. }
        | ConnectionAuthorityError::IdentityGeneration(_)
        | ConnectionAuthorityError::PortableSettings(_)
        | ConnectionAuthorityError::Settings(_) => RemoteOperationErrorCode::AdmissionFailed,
    };
    remote_operation_error(RemoteSessionOperation::Open, session_id, code, None)
}

pub async fn close_inspection_session(state: &Workbench, session_id: &str) -> bool {
    let _admission = state.session_admission_gate.lock().await;
    let mut sessions = state.sessions.write().await;
    let mut accounts = state.session_accounts.write().await;
    let removed = sessions.remove(session_id);
    if let Some(session) = &removed {
        session.cancel_remote_reads();
    }
    accounts.remove(session_id);
    removed.is_some()
}

pub async fn get_row_groups(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    prisena_parquet::get_row_groups(&current, offset, limit)
}

pub async fn get_column_chunks(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    prisena_parquet::get_column_chunks(&current, row_group, offset, limit)
}

pub async fn get_parquet_pages(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetPagePage> {
    let current = parquet_subject(state, &session_id, file_reference.as_deref()).await?;
    tokio::task::spawn_blocking(move || {
        prisena_parquet::get_parquet_pages(&current, row_group, column, offset, limit)
    })
    .await
    .map_err(|error| format!("Parquet Page inspection worker failed: {error}"))?
}

/// Inspect one already-addressed physical Page without accepting a path or
/// byte range from the WebView. The Parquet module resolves the structural
/// ordinals against the revision-bound subject and bounds every returned
/// payload sample.
pub async fn get_parquet_page_detail(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetLiveReadResult<ParquetPageDetail>> {
    get_parquet_page_detail_with_typed_error(
        state,
        session_id,
        file_reference,
        row_group,
        column,
        page,
    )
    .await
    .map_err(|error| error.to_string())
}

pub async fn get_parquet_page_detail_with_typed_error(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    page: usize,
) -> Result<ParquetLiveReadResult<ParquetPageDetail>, SessionCommandError> {
    let operation = RemoteSessionOperation::PageDetail;
    let scope = opaque_operation_scope(&session_id, file_reference.as_deref());
    let live = live_parquet_read_with_typed_error(
        state,
        &session_id,
        file_reference.as_deref(),
        operation,
        &scope,
    )
    .await?;
    if let Some(source) = &live.remote {
        let reader = Arc::new(source.reader().map_err(|code| {
            live.apply_remote_failure(code);
            remote_operation_error_from_access(operation, scope.clone(), code, None)
        })?);
        let outcome = prisena_parquet::inspect_parquet_page_detail_from_random_access(
            &live.subject,
            reader.clone(),
            row_group,
            column,
            page,
        )
        .await;
        if let Some(code) = reader.last_error_code() {
            live.apply_remote_failure(code);
            return Err(remote_operation_error_from_access(
                operation,
                scope,
                code,
                Some(reader.failed_summary()),
            ));
        }
        let detail = outcome.map_err(|_| {
            remote_operation_error(
                operation,
                scope.clone(),
                RemoteOperationErrorCode::FormatFailure,
                Some(reader.failed_summary()),
            )
        })?;
        if let Err(error) = reader.validate_current_revision().await {
            live.apply_remote_failure(error.code());
            return Err(remote_operation_error_from_access(
                operation,
                scope,
                error.code(),
                Some(reader.failed_summary()),
            ));
        }
        return Ok(ParquetLiveReadResult::remote(
            detail,
            reader.successful_summary(),
        ));
    }
    let subject = live.subject.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        prisena_parquet::inspect_parquet_page_detail(&subject, row_group, column, page)
    })
    .await
    .map_err(|error| {
        SessionCommandError::Local(format!("Parquet Page detail worker failed: {error}"))
    })?;
    live.validate().map_err(SessionCommandError::Local)?;
    outcome
        .map(ParquetLiveReadResult::local)
        .map_err(SessionCommandError::Local)
}

pub async fn preview_parquet_data(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetLiveReadResult<ParquetDataPreview>> {
    preview_parquet_data_with_typed_error(state, session_id, file_reference, scope, offset, limit)
        .await
        .map_err(|error| error.to_string())
}

pub async fn preview_parquet_data_with_typed_error(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    preview_scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> Result<ParquetLiveReadResult<ParquetDataPreview>, SessionCommandError> {
    let operation = RemoteSessionOperation::Preview;
    let scope = opaque_operation_scope(&session_id, file_reference.as_deref());
    let live = live_parquet_read_with_typed_error(
        state,
        &session_id,
        file_reference.as_deref(),
        operation,
        &scope,
    )
    .await?;
    if let Some(source) = &live.remote {
        let reader = Arc::new(source.reader().map_err(|code| {
            live.apply_remote_failure(code);
            remote_operation_error_from_access(operation, scope.clone(), code, None)
        })?);
        let outcome = prisena_parquet::preview_parquet_data_from_random_access(
            &live.subject,
            reader.clone(),
            preview_scope,
            offset,
            limit,
        )
        .await;
        if let Some(code) = reader.last_error_code() {
            live.apply_remote_failure(code);
            return Err(remote_operation_error_from_access(
                operation,
                scope,
                code,
                Some(reader.failed_summary()),
            ));
        }
        let preview = outcome.map_err(|_| {
            remote_operation_error(
                operation,
                scope.clone(),
                RemoteOperationErrorCode::FormatFailure,
                Some(reader.failed_summary()),
            )
        })?;
        if let Err(error) = reader.validate_current_revision().await {
            live.apply_remote_failure(error.code());
            return Err(remote_operation_error_from_access(
                operation,
                scope,
                error.code(),
                Some(reader.failed_summary()),
            ));
        }
        return Ok(ParquetLiveReadResult::remote(
            preview,
            reader.successful_summary(),
        ));
    }
    let subject = live.subject.clone();
    let through_reference = file_reference.is_some();
    let outcome = tokio::task::spawn_blocking(move || {
        if through_reference {
            prisena_parquet::preview_referenced_parquet_data(&subject, preview_scope, offset, limit)
        } else {
            prisena_parquet::preview_parquet_data(&subject, preview_scope, offset, limit)
        }
    })
    .await
    .map_err(|error| {
        SessionCommandError::Local(format!("Parquet data preview worker failed: {error}"))
    })?;
    live.validate().map_err(SessionCommandError::Local)?;
    outcome
        .map(ParquetLiveReadResult::local)
        .map_err(SessionCommandError::Local)
}

/// Open one of a Paimon table's data files as its own standalone Parquet Target.
///
/// The standalone Target and the file reached inside the table are distinct
/// Inspection Targets with independent Sessions and no asserted relationship
/// (ADR-0025). Only a File Reference the validated walk minted can name the
/// file, so this cannot become a way to open an arbitrary path.
pub async fn open_paimon_data_file_as_target(
    state: &Workbench,
    session_id: String,
    file_reference: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_paimon_data_file_as_target_with_request(state, session_id, file_reference, open_request_id)
        .await
}

pub async fn open_paimon_data_file_as_target_with_request(
    state: &Workbench,
    session_id: String,
    file_reference: String,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let live = live_parquet_read(state, &session_id, Some(&file_reference)).await?;
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let remote_child = matches!(
            &live.remote,
            Some(RemoteParquetLiveSource::Paimon { .. })
        );
        let staged = match &live.remote {
            Some(RemoteParquetLiveSource::Paimon {
                closure,
                relative_path,
                mount_relative_key,
                ..
            }) => {
                stage_remote_paimon_child_as_parquet(
                    closure.clone(),
                    relative_path.clone(),
                    mount_relative_key.clone(),
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                    attempt.remote_cancellation.clone(),
                    &attempt.remote_progress,
                )
                .await
            }
            _ => {
                stage_parquet_session(
                    live.subject.path().to_path_buf(),
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await
            }
        };
        let post_validation = live.validate();
        post_validation?;
        let (opened, audit) = staged?;
        if !remote_child && !live.subject.same_revision(&opened.subject) {
            if let Some((session, reference)) = &live.paimon {
                session.format.invalidate_child_live(reference)?;
            }
            return Err(
                "The Paimon child changed while it was being opened as an independent target; Open published no Session"
                    .to_string(),
            );
        }
        publish_open(
            state,
            &attempt,
            InspectionSession::Parquet(Box::new(opened)),
            PublicationAudit::parquet(audit),
        )
        .await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

pub async fn get_paimon_manifests(
    state: &Workbench,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestPage> {
    let session = paimon_session(state, &session_id).await?;
    Ok(session.manifests_page(offset, limit))
}

/// Fixed-size, zero-source-I/O explanation root for this Session's bound
/// Paimon Revision. Core resolves lifecycle ownership; the format module owns
/// every field and reference in the projection.
pub async fn get_paimon_current_revision_account(
    state: &Workbench,
    session_id: String,
) -> CommandResult<PaimonCurrentRevisionRoot> {
    let session = paimon_session(state, &session_id).await?;
    Ok(session.current_revision_root())
}

/// One bounded retained Current Revision collection page. This never reopens a
/// Manifest or data source and accepts no path-like authority.
pub async fn get_paimon_account_page(
    state: &Workbench,
    session_id: String,
    request: PaimonAccountPageRequest,
) -> CommandResult<PaimonAccountPage> {
    let session = paimon_session(state, &session_id).await?;
    session.current_account_page(request)
}

pub async fn get_paimon_manifest_entries(
    state: &Workbench,
    session_id: String,
    manifest: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestEntryPage> {
    let session = paimon_session(state, &session_id).await?;
    session.manifest_entries_page(&manifest, offset, limit)
}

pub async fn get_paimon_retained_value(
    state: &Workbench,
    session_id: String,
    retained_value_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonRetainedValueWindow> {
    let session = paimon_session(state, &session_id).await?;
    session.retained_value_window(&retained_value_reference, offset, limit)
}

/// Physical File Rows for one data file, addressed by File Reference.
pub async fn preview_paimon_file_rows(
    state: &Workbench,
    session_id: String,
    file_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetLiveReadResult<ParquetDataPreview>> {
    let live = live_parquet_read(state, &session_id, Some(&file_reference)).await?;
    if let Some(source) = &live.remote {
        let reader = Arc::new(source.reader().map_err(|code| {
            live.apply_remote_failure(code);
            remote_operation_error_from_access(
                RemoteSessionOperation::Preview,
                file_reference.clone(),
                code,
                None,
            )
            .to_string()
        })?);
        let outcome = prisena_parquet::preview_referenced_parquet_data_from_random_access(
            &live.subject,
            reader.clone(),
            ParquetPreviewScope::File,
            offset,
            limit,
        )
        .await;
        if let Some(code) = reader.last_error_code() {
            live.apply_remote_failure(code);
            return Err(remote_operation_error_from_access(
                RemoteSessionOperation::Preview,
                file_reference,
                code,
                Some(reader.failed_summary()),
            )
            .to_string());
        }
        let preview = outcome.map_err(|_| {
            remote_operation_error(
                RemoteSessionOperation::Preview,
                file_reference.clone(),
                RemoteOperationErrorCode::FormatFailure,
                Some(reader.failed_summary()),
            )
            .to_string()
        })?;
        if let Err(error) = reader.validate_current_revision().await {
            live.apply_remote_failure(error.code());
            return Err(remote_operation_error_from_access(
                RemoteSessionOperation::Preview,
                file_reference,
                error.code(),
                Some(reader.failed_summary()),
            )
            .to_string());
        }
        return Ok(ParquetLiveReadResult::remote(
            preview,
            reader.successful_summary(),
        ));
    }
    let subject = live.subject.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        prisena_parquet::preview_referenced_parquet_data(
            &subject,
            ParquetPreviewScope::File,
            offset,
            limit,
        )
    })
    .await
    .map_err(|error| format!("Paimon file row preview worker failed: {error}"))?;
    live.validate()?;
    outcome.map(ParquetLiveReadResult::local)
}

pub async fn run_query(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    run_query_with_typed_error(state, session_id, sql, preview_rows)
        .await
        .map_err(|error| error.to_string())
}

pub async fn run_query_with_typed_error(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
) -> Result<QueryResult, SessionCommandError> {
    let sql = sql.trim().to_string();
    if sql.is_empty() {
        return Err(SessionCommandError::Local("SQL is empty".to_string()));
    }

    // The first prototype intentionally allows one complete run at a time.
    let _run_guard = state.process_runtime.run_gate.lock().await;
    let session = inspection_session(state, session_id)
        .await
        .map_err(SessionCommandError::Local)?;
    let operation_kind = RemoteSessionOperation::Query;
    let operation_scope = session_id.to_owned();
    let run_number = state.run_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let run_id = make_scoped_id("run", run_number);
    let started = Instant::now();

    let context = SessionContext::new();
    let mut remote_query_guard = None;
    let mut remote_paimon_query_guard = None;
    // Taken where the target is registered, so the Run records the Revision it
    // actually read rather than whatever the Session says later.
    let target_binding = match session.overview() {
        FileOverview::ParquetFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::ParquetFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::PaimonTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::PaimonTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            branch: overview.branch.clone(),
            // A table with no bound snapshot is never queryable, so this holds
            // by the time a Run can exist.
            snapshot_id: overview.snapshot_id.ok_or_else(|| {
                SessionCommandError::Local(
                    "This table has no bound snapshot to run against".to_string(),
                )
            })?,
            schema_id: overview.schema_id,
            source_access,
        },
    };
    let query_scan_account_availability = match &target_binding {
        RunTargetBinding::ParquetFile { .. } => QueryScanAccountAvailability::no_paimon_scan(),
        RunTargetBinding::PaimonTable { .. } => {
            QueryScanAccountAvailability::dependency_observer_unavailable()
        }
    };
    match &session {
        InspectionSession::Parquet(parquet) => match &parquet.source {
            ParquetSessionSource::Local => {
                ensure_unchanged(&parquet.subject).map_err(SessionCommandError::Local)?;
                let path = parquet.subject.path().to_str().ok_or_else(|| {
                    SessionCommandError::Local(
                        "The selected file path is not valid UTF-8".to_string(),
                    )
                })?;
                context
                    .register_parquet(TABLE_NAME, path, ParquetReadOptions::default())
                    .await
                    .map_err(|error| {
                        SessionCommandError::Local(format!(
                            "Could not register selected Parquet file as `{TABLE_NAME}`: {error}"
                        ))
                    })?;
            }
            ParquetSessionSource::Remote {
                object,
                cancellation,
                live_read_failure,
                ..
            } => {
                if parquet.subject.ensure_live_reads_available().is_err() {
                    let code = live_read_failure
                        .lock()
                        .expect("remote Live Read failure lock poisoned")
                        .unwrap_or(RemoteAccessErrorCode::RevisionGuardUnavailable);
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        code,
                        None,
                    ));
                }
                let operation = object
                    .begin_read_with_cancellation(RemoteReadPurpose::Query, cancellation.clone());
                let provider = remote_parquet_query::table_provider(
                    parquet.subject.clone(),
                    object.clone(),
                    operation.clone(),
                )
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    )
                })?;
                context.register_table(TABLE_NAME, provider).map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    )
                })?;
                remote_query_guard =
                    Some((operation, object.clone(), Arc::clone(live_read_failure)));
            }
        },
        InspectionSession::Paimon(paimon) => {
            let pinned = match &paimon.source {
                PaimonSessionSource::Local => {
                    paimon
                        .format
                        .ensure_snapshot_present()
                        .map_err(SessionCommandError::Local)?;
                    paimon
                        .format
                        .ensure_live_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    paimon
                        .format
                        .queryable()
                        .map_err(SessionCommandError::Local)?
                        .clone()
                }
                PaimonSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    if let Some(code) = *live_read_failure
                        .lock()
                        .expect("remote Paimon Query failure lock poisoned")
                    {
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            None,
                        ));
                    }
                    let (operator, operation) = closure
                        .operator_with_operation(
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    closure
                        .validate_all_with_operation(&operation)
                        .await
                        .map_err(|error| {
                            apply_remote_paimon_live_read_failure(
                                &paimon.format,
                                live_read_failure,
                                error.code(),
                            );
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                Some(operation.failed_summary()),
                            )
                        })?;
                    let table = paimon
                        .format
                        .remote_queryable_with_operator(operator)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_paimon_live_read_failure(
                                    &paimon.format,
                                    live_read_failure,
                                    code,
                                );
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            } else {
                                remote_operation_error(
                                    operation_kind,
                                    operation_scope.clone(),
                                    RemoteOperationErrorCode::QueryFailed,
                                    Some(operation.failed_summary()),
                                )
                            }
                        })?;
                    remote_paimon_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    table
                }
            };
            let provider = paimon_datafusion::PaimonTableProvider::try_new(pinned.clone())
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Paimon table as `{TABLE_NAME}`: {error}"
                    ))
                })?;
            context
                .register_table(TABLE_NAME, Arc::new(provider))
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Paimon table as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
    }

    // The registered Paimon provider implements `insert_into`. This statement
    // level policy is the only thing standing between a query and that write
    // path; relaxing it touches that guarantee (ADR-0027).
    let sql_options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let dataframe = context
        .sql_with_options(&sql, sql_options)
        .await
        .map_err(|error| {
            if let Some((operation, _, _)) = &remote_query_guard {
                remote_operation_error(
                    operation_kind,
                    operation_scope.clone(),
                    RemoteOperationErrorCode::QueryFailed,
                    Some(operation.failed_summary()),
                )
            } else if let Some((_, operation, _)) = &remote_paimon_query_guard {
                remote_operation_error(
                    operation_kind,
                    operation_scope.clone(),
                    RemoteOperationErrorCode::QueryFailed,
                    Some(operation.failed_summary()),
                )
            } else {
                SessionCommandError::Local(format!("SQL planning failed: {error}"))
            }
        })?;

    let output =
        match prisena_query::execute_datafusion_run(&context, dataframe, &run_id, preview_rows)
            .await
        {
            Ok(output) => output,
            Err(error) => {
                if let (InspectionSession::Parquet(parquet), Some((operation, _, failure))) =
                    (&session, &remote_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_live_read_failure(&parquet.subject, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                if let (InspectionSession::Paimon(paimon), Some((_, operation, failure))) =
                    (&session, &remote_paimon_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_paimon_live_read_failure(&paimon.format, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                return Err(SessionCommandError::Local(error));
            }
        };

    // Discard a completed Run if a path changed while the engine was reading
    // it. FileStamp is still a path observation, not descriptor-bound identity.
    match &session {
        InspectionSession::Parquet(parquet) => match &parquet.source {
            ParquetSessionSource::Local => {
                ensure_unchanged(&parquet.subject).map_err(SessionCommandError::Local)?
            }
            ParquetSessionSource::Remote { .. } => {
                let (operation, object, failure) =
                    remote_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if let Err(error) = operation.validate_current_revision(object).await {
                    apply_remote_live_read_failure(&parquet.subject, failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
        InspectionSession::Paimon(paimon) => match &paimon.source {
            PaimonSessionSource::Local => {
                paimon
                    .format
                    .ensure_snapshot_present()
                    .map_err(SessionCommandError::Local)?;
                paimon
                    .format
                    .ensure_live_sources_unchanged()
                    .map_err(SessionCommandError::Local)?;
            }
            PaimonSessionSource::Remote { .. } => {
                let (closure, operation, failure) =
                    remote_paimon_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if let Err(error) = closure.validate_all_with_operation(operation).await {
                    apply_remote_paimon_live_read_failure(&paimon.format, failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
    }

    let remote_read_summary = remote_query_guard
        .as_ref()
        .map(|(operation, _, _)| operation.successful_summary())
        .or_else(|| {
            remote_paimon_query_guard
                .as_ref()
                .map(|(_, operation, _)| operation.successful_summary())
        });
    Ok(QueryResult {
        run_id,
        status: RunStatus::Completed,
        duration_ms: elapsed_millis(started),
        sql,
        target_binding,
        plan_evidence: output.plan_evidence,
        columns: output.columns,
        rows: output.rows,
        total_rows: output.total_rows,
        total_batches: output.total_batches,
        batches: output.batches,
        query_scan_account_availability,
        remote_read_summary,
    })
}

async fn publish_open(
    state: &Workbench,
    attempt: &OpenAttempt,
    session: InspectionSession,
    staged_audit: PublicationAudit,
) -> CommandResult<FileOverview> {
    attempt
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::Admission,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let final_audit = match &session {
        InspectionSession::Parquet(_) => staged_audit,
        InspectionSession::Paimon(session) => {
            let final_audit = session.remeasure_publication_audit()?;
            verify_paimon_publication_audits(staged_audit, final_audit)?;
            final_audit
        }
    };
    let account = attempt
        .runtime
        .seal_with_paimon(final_audit.retained, final_audit.paimon_resources)
        .map_err(|error| error.to_string())?;
    let overview = session.overview();
    let session_id = session.session_id().to_string();

    // Process admission and registry mutation share this gate with Session
    // close. Once the attempt wins the cancellation/publication claim below,
    // insertion performs no await and therefore cannot expose a partial pair.
    let _admission = state.session_admission_gate.lock().await;
    if account.policy_version != attempt.policy.policy_version {
        return Err(format!(
            "Open capture policy `{}` does not match frozen admission policy `{}`",
            account.policy_version, attempt.policy.policy_version
        ));
    }
    let mut sessions = state.sessions.write().await;
    let mut accounts = state.session_accounts.write().await;
    if sessions.len() >= attempt.policy.process.sessions as usize {
        return Err(format!(
            "Open process admission rejected Session count: attempted {}, limit {} under policy `{}`",
            sessions.len().saturating_add(1),
            attempt.policy.process.sessions,
            attempt.policy.policy_version
        ));
    }
    let retained = accounts
        .values()
        .try_fold(0_u64, |total, existing| {
            total.checked_add(existing.retained.retained_bytes)
        })
        .ok_or_else(|| "Open process retained-byte accounting overflowed".to_string())?;
    let attempted = retained
        .checked_add(account.retained.retained_bytes)
        .ok_or_else(|| "Open process retained-byte accounting overflowed".to_string())?;
    if attempted > attempt.policy.process.retained_bytes {
        return Err(format!(
            "Open process admission rejected retained bytes: attempted {attempted}, limit {} under policy `{}`",
            attempt.policy.process.retained_bytes, attempt.policy.policy_version
        ));
    }
    if sessions.contains_key(&session_id) {
        return Err(format!(
            "Inspection session `{session_id}` already exists; Open published nothing"
        ));
    }

    attempt
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::Publishing,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let mut current = state.open_attempt.lock().await;
    let record = current
        .as_mut()
        .filter(|record| record.request_id == attempt.request_id)
        .ok_or_else(|| {
            format!(
                "Open attempt `{}` disappeared before publication",
                attempt.request_id
            )
        })?;
    if record.terminal.is_some() || record.publication_claimed {
        return Err(format!(
            "Open attempt `{}` no longer owns the publication claim",
            attempt.request_id
        ));
    }
    if record.runtime.progress().cancel_requested {
        return Err(format!(
            "Open attempt `{}` was canceled",
            attempt.request_id
        ));
    }

    // This flag and cancellation are protected by the same mutex. From here
    // through both map insertions and the terminal transition there is no
    // await, so exactly one side can win.
    record.publication_claimed = true;
    sessions.insert(session_id.clone(), session);
    accounts.insert(session_id, account);
    record.terminal = Some(OpenAttemptTerminal::Succeeded);
    Ok(overview)
}

fn verify_paimon_publication_audits(
    admission: PublicationAudit,
    final_seal: PublicationAudit,
) -> CommandResult<()> {
    if admission == final_seal {
        Ok(())
    } else {
        Err(format!(
            "Paimon retained evidence changed between admission reservation and final seal: admission {admission:?}, final {final_seal:?}"
        ))
    }
}

async fn inspection_session(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<InspectionSession> {
    state
        .sessions
        .read()
        .await
        .get(session_id)
        .cloned()
        .ok_or_else(|| format!("Inspection session `{session_id}` is not open"))
}

async fn paimon_session(state: &Workbench, session_id: &str) -> CommandResult<Arc<PaimonSession>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Paimon(session) => Ok(Arc::clone(&session.format)),
        InspectionSession::Parquet(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
    }
}

async fn parquet_subject(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<ParquetSubject> {
    inspection_session(state, session_id)
        .await?
        .parquet_subject(file_reference)
}

struct LiveParquetRead {
    subject: ParquetSubject,
    paimon: Option<(Arc<PaimonInspectionSession>, String)>,
    remote: Option<RemoteParquetLiveSource>,
    remote_failure: Option<Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>>,
}

enum RemoteParquetLiveSource {
    Standalone {
        object: BoundS3Object,
        cancellation: RemoteReadCancellation,
    },
    Paimon {
        closure: PaimonTableClosure,
        relative_path: String,
        mount_relative_key: String,
        cancellation: RemoteReadCancellation,
    },
}

impl RemoteParquetLiveSource {
    fn reader(&self) -> Result<BoundS3ParquetReader, RemoteAccessErrorCode> {
        match self {
            Self::Standalone {
                object,
                cancellation,
            } => Ok(object.parquet_reader_with_cancellation(
                RemoteReadPurpose::LiveRead,
                cancellation.clone(),
            )),
            Self::Paimon {
                closure,
                relative_path,
                cancellation,
                ..
            } => closure
                .parquet_reader_with_cancellation(
                    relative_path,
                    RemoteReadPurpose::LiveRead,
                    Some(cancellation.clone()),
                )
                .map_err(|error| error.code()),
        }
    }
}

impl LiveParquetRead {
    fn validate(&self) -> CommandResult<()> {
        if self.remote.is_some() {
            return self.subject.ensure_live_reads_available();
        }
        match &self.paimon {
            Some((session, reference)) => session.format.ensure_child_live(reference),
            None => ensure_unchanged(&self.subject),
        }
    }

    fn apply_remote_failure(&self, code: RemoteAccessErrorCode) {
        let Some(failure) = &self.remote_failure else {
            return;
        };
        apply_remote_live_read_failure(&self.subject, failure, code);
        if let Some((paimon, _)) = &self.paimon {
            apply_remote_paimon_live_read_failure(&paimon.format, failure, code);
        }
    }
}

fn remote_failure_disables_live_reads(code: RemoteAccessErrorCode) -> bool {
    matches!(
        code,
        RemoteAccessErrorCode::Revoked
            | RemoteAccessErrorCode::ObjectChanged
            | RemoteAccessErrorCode::ObjectNotFound
            | RemoteAccessErrorCode::RevisionGuardUnavailable
    )
}

fn opaque_operation_scope(session_id: &str, file_reference: Option<&str>) -> String {
    file_reference.unwrap_or(session_id).to_owned()
}

fn remote_operation_error_from_access(
    operation: RemoteSessionOperation,
    scope: String,
    code: RemoteAccessErrorCode,
    remote_read_summary: Option<RemoteReadSummary>,
) -> SessionCommandError {
    let code = match code {
        RemoteAccessErrorCode::InvalidPolicy => RemoteOperationErrorCode::AdmissionFailed,
        RemoteAccessErrorCode::InvalidObjectKey | RemoteAccessErrorCode::InvalidRange => {
            RemoteOperationErrorCode::InvalidScope
        }
        RemoteAccessErrorCode::RangeTooLarge
        | RemoteAccessErrorCode::SourceByteLimit
        | RemoteAccessErrorCode::WireByteLimit => {
            RemoteOperationErrorCode::RemoteByteBudgetExceeded
        }
        RemoteAccessErrorCode::OperationExpired => RemoteOperationErrorCode::Timeout,
        RemoteAccessErrorCode::Canceled => RemoteOperationErrorCode::Canceled,
        RemoteAccessErrorCode::LogicalRequestLimit
        | RemoteAccessErrorCode::AttemptLimit
        | RemoteAccessErrorCode::ConcurrencyLimit => {
            RemoteOperationErrorCode::RemoteRequestBudgetExceeded
        }
        RemoteAccessErrorCode::UniqueObjectLimit => {
            RemoteOperationErrorCode::RemoteObjectBudgetExceeded
        }
        RemoteAccessErrorCode::RetainedClosureLimit => RemoteOperationErrorCode::AdmissionFailed,
        RemoteAccessErrorCode::CredentialExpired => RemoteOperationErrorCode::CredentialExpired,
        RemoteAccessErrorCode::Revoked => RemoteOperationErrorCode::Revoked,
        RemoteAccessErrorCode::RevisionGuardUnavailable => {
            RemoteOperationErrorCode::RevisionGuardUnavailable
        }
        RemoteAccessErrorCode::RevisionGuardUnsupported => {
            RemoteOperationErrorCode::RevisionGuardUnsupported
        }
        RemoteAccessErrorCode::ObjectChanged => RemoteOperationErrorCode::ObjectChanged,
        RemoteAccessErrorCode::ObjectNotFound => RemoteOperationErrorCode::ObjectMissing,
        RemoteAccessErrorCode::ObjectVersionUnavailable => {
            RemoteOperationErrorCode::ObjectVersionUnavailable
        }
        RemoteAccessErrorCode::PermissionDenied => RemoteOperationErrorCode::PermissionDenied,
        RemoteAccessErrorCode::AuthenticationFailed => {
            RemoteOperationErrorCode::CredentialUnavailable
        }
        RemoteAccessErrorCode::RangeUnsupported => RemoteOperationErrorCode::RangeUnsupported,
        RemoteAccessErrorCode::RedirectRejected => {
            RemoteOperationErrorCode::TransportPolicyRejected
        }
        RemoteAccessErrorCode::EndpointUnavailable => RemoteOperationErrorCode::EndpointUnavailable,
        RemoteAccessErrorCode::ProtocolViolation => RemoteOperationErrorCode::ProtocolViolation,
    };
    remote_operation_error(operation, scope, code, remote_read_summary)
}

fn remote_operation_error(
    operation: RemoteSessionOperation,
    scope: String,
    code: RemoteOperationErrorCode,
    remote_read_summary: Option<RemoteReadSummary>,
) -> SessionCommandError {
    let availability_effect = match code {
        RemoteOperationErrorCode::Revoked
        | RemoteOperationErrorCode::RevisionGuardUnavailable
        | RemoteOperationErrorCode::RevisionGuardUnsupported
        | RemoteOperationErrorCode::ObjectChanged
        | RemoteOperationErrorCode::ObjectMissing
        | RemoteOperationErrorCode::ObjectVersionUnavailable => {
            RemoteAvailabilityEffect::SessionLiveReadsUnavailable
        }
        RemoteOperationErrorCode::QueryInputUnavailable
        | RemoteOperationErrorCode::SnapshotExpired => RemoteAvailabilityEffect::QueryUnavailable,
        _ => RemoteAvailabilityEffect::None,
    };
    let next_action = match code {
        RemoteOperationErrorCode::Revoked => RemoteNextAction::ReopenFromCurrentRoot,
        RemoteOperationErrorCode::RevisionGuardUnavailable
        | RemoteOperationErrorCode::ObjectChanged
        | RemoteOperationErrorCode::ObjectMissing
        | RemoteOperationErrorCode::ObjectVersionUnavailable
        | RemoteOperationErrorCode::SnapshotExpired => RemoteNextAction::OpenLatestRevision,
        RemoteOperationErrorCode::CredentialUnavailable
        | RemoteOperationErrorCode::CredentialExpired
        | RemoteOperationErrorCode::PermissionDenied
        | RemoteOperationErrorCode::EndpointUnavailable
        | RemoteOperationErrorCode::Timeout
        | RemoteOperationErrorCode::Throttled
        | RemoteOperationErrorCode::RemoteRequestBudgetExceeded
        | RemoteOperationErrorCode::RemoteByteBudgetExceeded
        | RemoteOperationErrorCode::RemoteObjectBudgetExceeded
        | RemoteOperationErrorCode::QueryInputUnavailable
        | RemoteOperationErrorCode::QueryFailed => RemoteNextAction::RetrySameRevision,
        _ => RemoteNextAction::None,
    };
    let safe_message = match code {
        RemoteOperationErrorCode::CredentialUnavailable => {
            "The Session credential is unavailable. Retry this Revision after restoring its credential source."
        }
        RemoteOperationErrorCode::CredentialExpired => {
            "The Session credential expired before this operation could complete."
        }
        RemoteOperationErrorCode::Revoked => {
            "This Session's Connection Revision was revoked. Retained evidence remains available; reopen from the current Root for new access."
        }
        RemoteOperationErrorCode::PermissionDenied => {
            "The remote service denied this operation for the Session's existing Revision."
        }
        RemoteOperationErrorCode::EndpointUnavailable => {
            "The remote endpoint is unavailable. Retained evidence remains available."
        }
        RemoteOperationErrorCode::Timeout => {
            "The bounded remote operation reached its deadline before completion."
        }
        RemoteOperationErrorCode::Throttled => {
            "The remote service remained throttled after the bounded retry policy."
        }
        RemoteOperationErrorCode::RemoteRequestBudgetExceeded
        | RemoteOperationErrorCode::RemoteByteBudgetExceeded
        | RemoteOperationErrorCode::RemoteObjectBudgetExceeded => {
            "The remote operation exceeded its frozen work budget and published no new evidence."
        }
        RemoteOperationErrorCode::RevisionGuardUnavailable
        | RemoteOperationErrorCode::RevisionGuardUnsupported => {
            "The remote object can no longer be read with the Session's required Revision guard."
        }
        RemoteOperationErrorCode::ObjectChanged
        | RemoteOperationErrorCode::ObjectMissing
        | RemoteOperationErrorCode::ObjectVersionUnavailable => {
            "The Session's bound object Revision is no longer available. Retained evidence remains available."
        }
        RemoteOperationErrorCode::SnapshotExpired
        | RemoteOperationErrorCode::QueryInputUnavailable => {
            "The Session's bound query input is no longer available. Retained structure remains available."
        }
        RemoteOperationErrorCode::RangeUnsupported => {
            "The remote service did not honor the required bounded range read."
        }
        RemoteOperationErrorCode::TransportPolicyRejected => {
            "The remote response violated the Connection's transport policy."
        }
        RemoteOperationErrorCode::ProtocolViolation => {
            "The remote response did not satisfy the guarded read protocol."
        }
        RemoteOperationErrorCode::ReadOnlyViolation => {
            "The requested operation is outside Prisena's read-only remote boundary."
        }
        RemoteOperationErrorCode::Canceled => {
            "The remote operation was canceled and published no new evidence."
        }
        RemoteOperationErrorCode::FormatFailure => {
            "The guarded bytes did not produce valid evidence for this format operation."
        }
        RemoteOperationErrorCode::AdmissionFailed => {
            "The remote operation failed native admission and published no new evidence."
        }
        RemoteOperationErrorCode::QueryFailed => {
            "The remote query failed and published no successful Run."
        }
        RemoteOperationErrorCode::InvalidScope
        | RemoteOperationErrorCode::NotInValidatedClosure => {
            "The requested subject is not authorized by this Session."
        }
    };
    SessionCommandError::Remote(Box::new(RemoteOperationErrorEnvelope {
        code,
        operation,
        scope,
        availability_effect,
        next_action,
        remote_read_summary,
        safe_message,
    }))
}

fn apply_remote_live_read_failure(
    subject: &ParquetSubject,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
        subject.invalidate_live_reads();
    }
}

fn apply_remote_paimon_live_read_failure(
    session: &PaimonSession,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote Paimon Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
        session.invalidate_remote_live_reads();
    }
}

async fn live_parquet_read(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<LiveParquetRead> {
    live_parquet_read_with_typed_error(
        state,
        session_id,
        file_reference,
        RemoteSessionOperation::Preview,
        &opaque_operation_scope(session_id, file_reference),
    )
    .await
    .map_err(|error| error.to_string())
}

async fn live_parquet_read_with_typed_error(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
    operation: RemoteSessionOperation,
    scope: &str,
) -> Result<LiveParquetRead, SessionCommandError> {
    let session = inspection_session(state, session_id)
        .await
        .map_err(SessionCommandError::Local)?;
    let is_remote = matches!(
        &session,
        InspectionSession::Parquet(session)
            if matches!(&session.source, ParquetSessionSource::Remote { .. })
    ) || matches!(
        &session,
        InspectionSession::Paimon(session)
            if matches!(&session.source, PaimonSessionSource::Remote { .. })
    );
    let subject = session.parquet_subject(file_reference).map_err(|message| {
        if is_remote {
            remote_operation_error(
                operation,
                scope.to_owned(),
                RemoteOperationErrorCode::InvalidScope,
                None,
            )
        } else {
            SessionCommandError::Local(message)
        }
    })?;
    let paimon = match (&session, file_reference) {
        (InspectionSession::Paimon(session), Some(reference)) => {
            Some((Arc::clone(session), reference.to_string()))
        }
        _ => None,
    };
    let (remote, remote_failure) = match (&session, file_reference) {
        (InspectionSession::Parquet(session), None) => match &session.source {
            ParquetSessionSource::Remote {
                object,
                cancellation,
                live_read_failure,
                ..
            } => (
                Some(RemoteParquetLiveSource::Standalone {
                    object: object.clone(),
                    cancellation: cancellation.clone(),
                }),
                Some(Arc::clone(live_read_failure)),
            ),
            ParquetSessionSource::Local => (None, None),
        },
        (InspectionSession::Paimon(session), Some(reference)) => match &session.source {
            PaimonSessionSource::Remote {
                table_relative_prefix,
                closure,
                cancellation,
                live_read_failure,
                ..
            } => {
                let relative_path = session.format.remote_file_path(reference).map_err(|_| {
                    remote_operation_error(
                        operation,
                        scope.to_owned(),
                        RemoteOperationErrorCode::NotInValidatedClosure,
                        None,
                    )
                })?;
                (
                    Some(RemoteParquetLiveSource::Paimon {
                        closure: closure.clone(),
                        mount_relative_key: if table_relative_prefix.is_empty() {
                            relative_path.clone()
                        } else {
                            format!("{table_relative_prefix}/{relative_path}")
                        },
                        relative_path,
                        cancellation: cancellation.clone(),
                    }),
                    Some(Arc::clone(live_read_failure)),
                )
            }
            PaimonSessionSource::Local => (None, None),
        },
        _ => (None, None),
    };
    let live = LiveParquetRead {
        subject,
        paimon,
        remote,
        remote_failure,
    };
    if let Err(message) = live.validate() {
        if let Some(retained_failure) = &live.remote_failure {
            let code = retained_failure
                .lock()
                .expect("remote Live Read failure lock poisoned")
                .unwrap_or(RemoteAccessErrorCode::RevisionGuardUnavailable);
            return Err(remote_operation_error_from_access(
                operation,
                scope.to_owned(),
                code,
                None,
            ));
        }
        return Err(SessionCommandError::Local(message));
    }
    Ok(live)
}

fn load_parquet(
    path: PathBuf,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<ParquetSession> {
    let (subject, overview) = inspect_parquet_file_with_policy(&path, session_number, policy)?;
    Ok(ParquetSession {
        subject,
        overview: FileOverview::ParquetFile {
            overview: Box::new(overview),
            source_access: SourceAccess::Local,
            remote_read_summary: None,
        },
        source: ParquetSessionSource::Local,
    })
}

async fn stage_parquet_session(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let subject_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let parquet_policy = policy.parquet.clone();
    let current = runtime
        .run_blocking(move || load_parquet(path, session_number, &parquet_policy))
        .await
        .map_err(|error| error.to_string())?;
    drop(subject_permit);

    runtime
        .charge_metadata_source_read(current.subject.metadata_source_read_bytes())
        .map_err(|error| error.to_string())?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;

    let retained = current.subject.retained_bytes();
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 0,
    };
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((current, audit))
}

async fn stage_remote_parquet_session(
    scope: S3ObjectScope,
    relative_key: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    stage_remote_parquet_session_with_typed_error(RemoteParquetStageRequest {
        scope,
        relative_key,
        session_number,
        policy,
        runtime,
        cancellation,
        remote_progress,
        error_scope: "pending-open".to_owned(),
    })
    .await
    .map_err(|error| error.to_string())
}

struct RemoteParquetStageRequest<'a> {
    scope: S3ObjectScope,
    relative_key: String,
    session_number: u64,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

async fn stage_remote_parquet_session_with_typed_error(
    request: RemoteParquetStageRequest<'_>,
) -> Result<(ParquetSession, RetainedAudit), SessionCommandError> {
    let RemoteParquetStageRequest {
        scope,
        relative_key,
        session_number,
        policy,
        runtime,
        cancellation,
        remote_progress,
        error_scope,
    } = request;
    let operation_kind = RemoteSessionOperation::Open;
    policy.validate().map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })?;
    let subject_permit = runtime.open_subject().await.map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    let operation = scope.begin_open_read(cancellation.clone(), runtime.clone());
    *remote_progress
        .lock()
        .expect("Open remote progress lock poisoned") = Some(operation.progress_handle());
    let object = operation.observe(&relative_key).await.map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            error_scope.clone(),
            error.code(),
            Some(operation.failed_summary()),
        )
    })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    let (subject, overview) = operation
        .inspect_parquet(&object, session_number, &policy.parquet)
        .await
        .map_err(|error| match error.code() {
            RemoteParquetOverviewErrorCode::Remote(code) => remote_operation_error_from_access(
                operation_kind,
                error_scope.clone(),
                code,
                Some(operation.failed_summary()),
            ),
            RemoteParquetOverviewErrorCode::InvalidObjectBinding => remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::InvalidScope,
                Some(operation.failed_summary()),
            ),
            RemoteParquetOverviewErrorCode::InvalidOperationPurpose => remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            ),
            RemoteParquetOverviewErrorCode::InvalidParquet => remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::FormatFailure,
                Some(operation.failed_summary()),
            ),
        })?;
    drop(subject_permit);

    runtime
        .charge_metadata_source_read(subject.metadata_source_read_bytes())
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;

    let source_access = SourceAccess::Remote {
        access: scope
            .source_access_projection(&object, overview.source_revision.clone())
            .map_err(|error| {
                remote_operation_error_from_access(
                    operation_kind,
                    error_scope.clone(),
                    error.code(),
                    Some(operation.failed_summary()),
                )
            })?,
    };
    let remote_read_summary = operation.successful_summary();
    let retained = subject.retained_bytes();
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 1,
    };
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1)
                .opaque_handles(1),
        )
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    reservation.commit().map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope,
            RemoteOperationErrorCode::AdmissionFailed,
            Some(operation.failed_summary()),
        )
    })?;
    Ok((
        ParquetSession {
            subject,
            overview: FileOverview::ParquetFile {
                overview: Box::new(overview),
                source_access,
                remote_read_summary: Some(remote_read_summary),
            },
            source: ParquetSessionSource::Remote {
                scope,
                relative_key,
                object,
                cancellation,
                live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            },
        },
        audit,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn stage_remote_paimon_child_as_parquet(
    closure: PaimonTableClosure,
    table_relative_path: String,
    mount_relative_key: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let subject_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let object = closure
        .bound_object(&table_relative_path)
        .map_err(|error| error.to_string())?;
    let scope = closure.scope();
    let operation = scope.begin_open_read(cancellation.clone(), runtime.clone());
    *remote_progress
        .lock()
        .expect("Paimon child Open progress lock poisoned") = Some(operation.progress_handle());
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let (subject, overview) = operation
        .inspect_parquet(&object, session_number, &policy.parquet)
        .await
        .map_err(|error| {
            format!(
                "Could not capture the remote Paimon child: {:?}",
                error.code()
            )
        })?;
    drop(subject_permit);
    runtime
        .charge_metadata_source_read(subject.metadata_source_read_bytes())
        .map_err(|error| error.to_string())?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let source_access = SourceAccess::Remote {
        access: scope
            .source_access_projection(&object, overview.source_revision.clone())
            .map_err(|error| error.to_string())?,
    };
    let remote_read_summary = operation.successful_summary();
    let retained = subject.retained_bytes();
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 1,
    };
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1)
                .opaque_handles(1),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((
        ParquetSession {
            subject,
            overview: FileOverview::ParquetFile {
                overview: Box::new(overview),
                source_access,
                remote_read_summary: Some(remote_read_summary),
            },
            source: ParquetSessionSource::Remote {
                scope,
                relative_key: mount_relative_key,
                object,
                cancellation,
                live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            },
        },
        audit,
    ))
}

async fn stage_paimon_session(
    table_dir: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(PaimonSession, PublicationAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let subject_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let session =
        open_paimon_table_with_capture(table_dir, session_number, policy, runtime).await?;
    drop(subject_permit);

    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    runtime
        .charge_metadata_source_read(session.metadata_source_read_bytes())
        .map_err(|error| error.to_string())?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let measurement = session.remeasure_retained_audit()?;
    let audit = PublicationAudit {
        retained: RetainedAudit {
            retained_bytes: measurement.retained_bytes,
            witnessed_subjects: measurement.witnessed_subjects,
            provider_paths: measurement.provider_paths,
            opaque_handles: measurement.opaque_handles,
        },
        paimon_resources: measurement.paimon_resources,
    };
    let paimon_resources = audit.paimon_resources;
    let current_revision_bytes = paimon_resources.current_revision_retained_bytes;
    let base_retained_bytes = audit
        .retained
        .retained_bytes
        .checked_sub(current_revision_bytes)
        .ok_or_else(|| "Current Revision retained bytes exceed the Session audit".to_owned())?;
    let base_paimon_resources = paimon_resources
        .checked_sub(PaimonResourceVector {
            current_revision_retained_bytes: current_revision_bytes,
            data_file_identity_references: paimon_resources.data_file_identity_references,
            partition_identities: paimon_resources.partition_identities,
            bucket_coordinates: paimon_resources.bucket_coordinates,
            index_entry_occurrences: paimon_resources.index_entry_occurrences,
            deletion_vector_declarations: paimon_resources.deletion_vector_declarations,
            artifact_references: paimon_resources.artifact_references,
            ..PaimonResourceVector::default()
        })
        .map_err(|axis| format!("Current Revision resource subtraction failed for {axis:?}"))?;
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(base_retained_bytes)
                .witnessed_subjects(audit.retained.witnessed_subjects)
                .provider_paths(audit.retained.provider_paths)
                .opaque_handles(audit.retained.opaque_handles)
                .paimon(base_paimon_resources),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((session, audit))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum PaimonOptionalPreparePhase {
    Representation,
    RemoteClosure,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum PaimonOptionalCapacitySource {
    Representation,
    RetainedClosure,
    RemoteLedger,
    HistorySubdeadline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum PaimonOptionalPrepareCapacityAxis {
    Representation(ResourceAxis),
    Remote(PaimonOptionalCapacityAxis),
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum PaimonOptionalPrepareOutcome {
    NotRetained {
        phase: PaimonOptionalPreparePhase,
        source: PaimonOptionalCapacitySource,
        axis: PaimonOptionalPrepareCapacityAxis,
        attempted: u64,
        limit: u64,
    },
    Unavailable {
        phase: PaimonOptionalPreparePhase,
        code: RemoteAccessErrorCode,
    },
    Canceled {
        phase: PaimonOptionalPreparePhase,
    },
    OpenAborted {
        phase: PaimonOptionalPreparePhase,
        code: RemoteAccessErrorCode,
    },
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PreparedPaimonOptionalTransaction {
    representation: PreparedOptionalCaptureSection,
    remote: PreparedPaimonOptionalClosureStage,
}

#[cfg_attr(not(test), allow(dead_code))]
impl PreparedPaimonOptionalTransaction {
    pub(crate) fn commit(self) -> OptionalSectionAccount {
        let Self {
            representation,
            remote,
        } = self;
        remote.commit();
        representation.commit()
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn prepare_paimon_optional_transaction(
    representation: OptionalCaptureSection,
    measured: RetainedAudit,
    measured_paimon: PaimonResourceVector,
    remote: PaimonOptionalClosureStage,
) -> Result<PreparedPaimonOptionalTransaction, PaimonOptionalPrepareOutcome> {
    let representation = representation
        .prepare_within_reservation(measured, measured_paimon)
        .map_err(paimon_optional_representation_outcome)?;
    let remote = remote
        .prepare()
        .await
        .map_err(paimon_optional_remote_outcome)?;
    Ok(PreparedPaimonOptionalTransaction {
        representation,
        remote,
    })
}

#[cfg_attr(not(test), allow(dead_code))]
fn paimon_optional_representation_outcome(
    failure: prisena_capture::CaptureFailure,
) -> PaimonOptionalPrepareOutcome {
    match failure {
        prisena_capture::CaptureFailure::LimitExceeded {
            axis,
            attempted,
            limit,
        } => PaimonOptionalPrepareOutcome::NotRetained {
            phase: PaimonOptionalPreparePhase::Representation,
            source: PaimonOptionalCapacitySource::Representation,
            axis: PaimonOptionalPrepareCapacityAxis::Representation(axis),
            attempted,
            limit,
        },
        prisena_capture::CaptureFailure::Canceled => PaimonOptionalPrepareOutcome::Canceled {
            phase: PaimonOptionalPreparePhase::Representation,
        },
        _ => PaimonOptionalPrepareOutcome::Unavailable {
            phase: PaimonOptionalPreparePhase::Representation,
            code: RemoteAccessErrorCode::ProtocolViolation,
        },
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn paimon_optional_remote_outcome(
    failure: remote_access::RemoteAccessError,
) -> PaimonOptionalPrepareOutcome {
    if let Some(capacity) = failure.optional_capacity() {
        let source = match capacity.source {
            PaimonOptionalFailureSource::RetainedClosure => {
                PaimonOptionalCapacitySource::RetainedClosure
            }
            PaimonOptionalFailureSource::RemoteLedger => PaimonOptionalCapacitySource::RemoteLedger,
            PaimonOptionalFailureSource::HistorySubdeadline => {
                PaimonOptionalCapacitySource::HistorySubdeadline
            }
        };
        return PaimonOptionalPrepareOutcome::NotRetained {
            phase: PaimonOptionalPreparePhase::RemoteClosure,
            source,
            axis: PaimonOptionalPrepareCapacityAxis::Remote(capacity.axis),
            attempted: capacity.attempted,
            limit: capacity.limit,
        };
    }
    match failure.code() {
        RemoteAccessErrorCode::Canceled => PaimonOptionalPrepareOutcome::Canceled {
            phase: PaimonOptionalPreparePhase::RemoteClosure,
        },
        RemoteAccessErrorCode::OperationExpired => PaimonOptionalPrepareOutcome::OpenAborted {
            phase: PaimonOptionalPreparePhase::RemoteClosure,
            code: RemoteAccessErrorCode::OperationExpired,
        },
        code => PaimonOptionalPrepareOutcome::Unavailable {
            phase: PaimonOptionalPreparePhase::RemoteClosure,
            code,
        },
    }
}

struct RemotePaimonStageRequest<'a> {
    scope: S3ObjectScope,
    table_relative_prefix: String,
    session_number: u64,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

async fn stage_remote_paimon_session_with_typed_error(
    request: RemotePaimonStageRequest<'_>,
) -> Result<(PaimonInspectionSession, PublicationAudit), SessionCommandError> {
    let RemotePaimonStageRequest {
        scope,
        table_relative_prefix,
        session_number,
        policy,
        runtime,
        cancellation,
        remote_progress,
        error_scope,
    } = request;
    let operation_kind = RemoteSessionOperation::Open;
    policy.validate().map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                None,
            )
        })?;
    let subject_permit = runtime.open_subject().await.map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    let capture = scope
        .begin_paimon_table_capture(
            &table_relative_prefix,
            cancellation.clone(),
            runtime.clone(),
            policy.paimon.remote_closure.clone(),
            policy.paimon.history.capture_deadline_millis,
            policy.paimon.history.final_validation_reserve_millis,
        )
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                error_scope.clone(),
                error.code(),
                None,
            )
        })?;
    *remote_progress
        .lock()
        .expect("Open remote Paimon progress lock poisoned") = Some(capture.progress_handle());
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(capture.failed_summary()),
            )
        })?;
    let session = open_remote_paimon_table_with_capture(
        capture.operator(),
        capture.source_name().to_owned(),
        capture.source_path().to_owned(),
        session_number,
        policy,
        runtime,
    )
    .await
    .map_err(|_| {
        if let Some(code) = capture.last_error_code() {
            remote_operation_error_from_access(
                operation_kind,
                error_scope.clone(),
                code,
                Some(capture.failed_summary()),
            )
        } else {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::FormatFailure,
                Some(capture.failed_summary()),
            )
        }
    })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(capture.failed_summary()),
            )
        })?;
    let closure = capture.clone().freeze().await.map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            error_scope.clone(),
            error.code(),
            Some(capture.failed_summary()),
        )
    })?;
    let open_summary = capture.successful_summary();
    drop(subject_permit);
    runtime
        .charge_metadata_source_read(session.metadata_source_read_bytes())
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    let closure_audit = closure.retained_audit().map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            error_scope.clone(),
            error.code(),
            Some(open_summary.clone()),
        )
    })?;
    let format_audit = session.remeasure_retained_audit().map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            Some(open_summary.clone()),
        )
    })?;
    let retained_bytes = format_audit
        .retained_bytes
        .checked_add(closure_audit.retained_bytes)
        .ok_or_else(|| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    let audit = PublicationAudit {
        retained: RetainedAudit {
            retained_bytes,
            witnessed_subjects: closure_audit.members,
            provider_paths: format_audit.provider_paths,
            opaque_handles: format_audit.opaque_handles,
        },
        paimon_resources: format_audit.paimon_resources,
    };
    let mut paimon_resources = audit.paimon_resources;
    paimon_resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
    paimon_resources.positive_object_revisions = closure_audit.positive_object_revisions;
    paimon_resources.negative_observations = closure_audit.negative_absence_observations;
    paimon_resources.closure_members = closure_audit.members;
    let current_revision_resources = PaimonResourceVector {
        current_revision_retained_bytes: paimon_resources.current_revision_retained_bytes,
        data_file_identity_references: paimon_resources.data_file_identity_references,
        partition_identities: paimon_resources.partition_identities,
        bucket_coordinates: paimon_resources.bucket_coordinates,
        index_entry_occurrences: paimon_resources.index_entry_occurrences,
        deletion_vector_declarations: paimon_resources.deletion_vector_declarations,
        artifact_references: paimon_resources.artifact_references,
        ..PaimonResourceVector::default()
    };
    let remaining_paimon_resources = paimon_resources
        .checked_sub(current_revision_resources)
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    let remaining_retained_bytes = audit
        .retained
        .retained_bytes
        .checked_sub(current_revision_resources.current_revision_retained_bytes)
        .ok_or_else(|| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(remaining_retained_bytes)
                .witnessed_subjects(audit.retained.witnessed_subjects)
                .provider_paths(audit.retained.provider_paths)
                .opaque_handles(audit.retained.opaque_handles)
                .paimon(remaining_paimon_resources),
        )
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    reservation.commit().map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope,
            RemoteOperationErrorCode::AdmissionFailed,
            Some(open_summary.clone()),
        )
    })?;
    Ok((
        PaimonInspectionSession {
            format: Arc::new(session),
            source: PaimonSessionSource::Remote {
                table_relative_prefix,
                closure,
                cancellation,
                live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                open_summary: Box::new(open_summary),
            },
        },
        PublicationAudit {
            paimon_resources,
            ..audit
        },
    ))
}

fn capture_limits(policy: &OpenBudgetPolicy) -> CaptureLimits {
    CaptureLimits {
        retained_bytes: policy.common.session_retained_bytes,
        accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
        metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
        witnessed_subjects: policy.common.witnessed_subjects,
        provider_paths: policy.common.provider_paths,
        opaque_handles: policy.common.opaque_handles,
        deadline_millis: policy.common.deadline_millis,
        max_blocking_tasks: policy.common.max_blocking_tasks,
        max_open_subjects: policy.common.max_open_subjects,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::{DEFAULT_PAGE_SIZE, MAX_PAGE_SIZE};
    use prisena_paimon::open_paimon_table;
    use std::io::Write as _;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    async fn insert_fixture_session(state: &Workbench) -> FileOverview {
        open_parquet_file(state, parquet_fixture())
            .await
            .expect("fixture should pass process admission")
    }

    #[test]
    fn paimon_final_seal_rejects_a_changed_independent_resource_measurement() {
        let admission = PublicationAudit {
            retained: RetainedAudit {
                retained_bytes: 100,
                witnessed_subjects: 3,
                provider_paths: 2,
                opaque_handles: 1,
            },
            paimon_resources: PaimonResourceVector {
                current_revision_retained_bytes: 40,
                data_file_identity_references: 2,
                ..PaimonResourceVector::default()
            },
        };
        assert!(verify_paimon_publication_audits(admission, admission).is_ok());

        let changed = PublicationAudit {
            paimon_resources: PaimonResourceVector {
                data_file_identity_references: 3,
                ..admission.paimon_resources
            },
            ..admission
        };
        let error = verify_paimon_publication_audits(admission, changed)
            .expect_err("a second, changed resource walk must fail publication");
        assert!(error.contains("between admission reservation and final seal"));
    }

    #[test]
    fn paimon_final_seal_rejects_a_changed_whole_session_audit() {
        let admission = PublicationAudit {
            retained: RetainedAudit {
                retained_bytes: 100,
                witnessed_subjects: 3,
                provider_paths: 2,
                opaque_handles: 1,
            },
            paimon_resources: PaimonResourceVector::default(),
        };
        let changed = PublicationAudit {
            retained: RetainedAudit {
                retained_bytes: 101,
                ..admission.retained
            },
            ..admission
        };
        assert!(verify_paimon_publication_audits(admission, changed).is_err());
    }

    #[tokio::test]
    async fn run_query_rejects_ddl_dml_and_non_query_statements() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;

        for statement in [
            "CREATE TABLE forbidden (value INT)",
            "INSERT INTO data VALUES (1)",
            "SET datafusion.execution.batch_size = 1",
        ] {
            let error = run_query(&state, overview.session_id(), statement.to_string(), 5)
                .await
                .err()
                .unwrap_or_else(|| panic!("run_query should reject `{statement}`"));
            assert!(
                error.contains("SQL planning failed"),
                "{statement}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn run_query_facade_executes_loaded_fixture_with_bounded_results() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;

        let result = run_query(
            &state,
            overview.session_id(),
            "  SELECT trip_id FROM data  ".to_string(),
            7,
        )
        .await
        .expect("command execution should complete");

        assert!(matches!(result.status, RunStatus::Completed));
        assert_eq!(result.sql, "SELECT trip_id FROM data");
        assert_eq!(result.total_rows, 6_000);
        assert!(result.total_batches > 0);
        assert_eq!(result.rows.len(), 7);
        assert!(result.batches.len() <= 64);

        let evidence =
            serde_json::to_value(&result.plan_evidence).expect("command evidence should serialize");
        assert_eq!(evidence["schemaVersion"], 1);
        assert_eq!(evidence["artifacts"].as_array().unwrap().len(), 4);
        assert_eq!(
            evidence["artifacts"][3]["executionBinding"],
            "sameExecutionInstance"
        );
    }

    #[tokio::test]
    async fn inspection_sessions_coexist_and_close_independently() {
        let state = Workbench::default();
        let first = insert_fixture_session(&state).await;
        let second = insert_fixture_session(&state).await;

        assert_ne!(first.session_id(), second.session_id());
        assert_eq!(first.source_path(), second.source_path());
        assert_eq!(first.source_revision(), second.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);
        assert_eq!(state.session_accounts.read().await.len(), 2);

        let latest = open_latest_revision(&state, first.session_id())
            .await
            .expect("latest revision should open as another session");
        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 3);
        assert_eq!(state.session_accounts.read().await.len(), 3);

        assert!(close_inspection_session(&state, first.session_id()).await);
        assert!(!close_inspection_session(&state, first.session_id()).await);
        assert!(
            !state
                .session_accounts
                .read()
                .await
                .contains_key(first.session_id())
        );
        assert!(
            inspection_session(&state, first.session_id())
                .await
                .is_err()
        );
        assert!(
            inspection_session(&state, second.session_id())
                .await
                .is_ok()
        );
        assert!(
            inspection_session(&state, latest.session_id())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn replacing_open_policy_changes_only_later_attempts() {
        let mut first_policy = OpenBudgetPolicy {
            policy_version: "test-one-session".to_string(),
            ..OpenBudgetPolicy::default()
        };
        first_policy.process.sessions = 1;
        let state = Workbench::with_open_budget_policy(first_policy)
            .expect("one-Session policy should be valid");

        let first = open_parquet_file(&state, parquet_fixture())
            .await
            .expect("first Open should pass admission");
        let error = expect_error(
            open_parquet_file(&state, parquet_fixture()).await,
            "second Open should hit the frozen one-Session limit",
        );
        assert!(error.contains("Session count"), "{error}");
        assert_eq!(state.sessions.read().await.len(), 1);

        let mut later_policy = OpenBudgetPolicy {
            policy_version: "test-two-sessions".to_string(),
            ..OpenBudgetPolicy::default()
        };
        later_policy.process.sessions = 2;
        state
            .replace_open_budget_policy(later_policy)
            .await
            .expect("later policy should replace cleanly");
        let second = open_parquet_file(&state, parquet_fixture())
            .await
            .expect("a later Open should use the replacement policy");

        let accounts = state.session_accounts.read().await;
        assert_eq!(
            accounts[first.session_id()].policy_version,
            "test-one-session"
        );
        assert_eq!(
            accounts[second.session_id()].policy_version,
            "test-two-sessions"
        );
    }

    #[tokio::test]
    async fn required_structure_budget_breaches_publish_no_session_or_account() {
        let mut parquet_policy = OpenBudgetPolicy {
            policy_version: "test-one-page".to_string(),
            ..OpenBudgetPolicy::default()
        };
        parquet_policy.parquet.pages = 1;
        let parquet_state = Workbench::with_open_budget_policy(parquet_policy)
            .expect("one-Page policy should be valid");
        let parquet_error = expect_error(
            open_parquet_file(&parquet_state, parquet_fixture()).await,
            "the complete fixture Page inventory must not publish a prefix",
        );
        assert!(
            parquet_error.contains("Parquet physical Pages"),
            "{parquet_error}"
        );
        assert!(parquet_state.sessions.read().await.is_empty());
        assert!(parquet_state.session_accounts.read().await.is_empty());

        let mut paimon_policy = OpenBudgetPolicy {
            policy_version: "test-one-manifest-entry".to_string(),
            ..OpenBudgetPolicy::default()
        };
        paimon_policy.paimon.manifest_entries = 1;
        paimon_policy
            .paimon
            .current_revision
            .data_file_identity_references = 1;
        paimon_policy.paimon.current_revision.partition_identities = 1;
        paimon_policy.paimon.current_revision.bucket_coordinates = 1;
        paimon_policy
            .paimon
            .current_revision
            .index_entry_occurrences = 1;
        paimon_policy
            .paimon
            .current_revision
            .deletion_vector_declarations = 1;
        paimon_policy.paimon.current_revision.artifact_references = 1;
        let paimon_state = Workbench::with_open_budget_policy(paimon_policy)
            .expect("one-entry policy should be valid");
        let paimon_error = expect_error(
            open_paimon_table_directory(&paimon_state, paimon_fixture("append_only")).await,
            "the complete Manifest graph must not publish a validated prefix",
        );
        assert!(paimon_error.contains("manifest entries"), "{paimon_error}");
        assert!(paimon_state.sessions.read().await.is_empty());
        assert!(paimon_state.session_accounts.read().await.is_empty());

        let mut provider_policy = OpenBudgetPolicy {
            policy_version: "test-one-provider-path".to_string(),
            ..OpenBudgetPolicy::default()
        };
        provider_policy.common.provider_paths = 1;
        let provider_state = Workbench::with_open_budget_policy(provider_policy)
            .expect("one-provider-path policy should be valid");
        let provider_error = expect_error(
            open_paimon_table_directory(&provider_state, paimon_fixture("append_only")).await,
            "the complete provider path inventory must not publish a prefix",
        );
        assert!(
            provider_error.contains("provider-readable paths"),
            "{provider_error}"
        );
        assert!(provider_state.sessions.read().await.is_empty());
        assert!(provider_state.session_accounts.read().await.is_empty());
    }

    #[tokio::test]
    async fn retained_value_default_window_comes_from_the_frozen_session_policy() {
        let mut policy = OpenBudgetPolicy {
            policy_version: "test-retained-window".to_string(),
            ..OpenBudgetPolicy::default()
        };
        policy.paimon.retained_value_window_bytes = 7;
        let state = Workbench::with_open_budget_policy(policy)
            .expect("custom retained-value window should be valid");
        let overview = open_paimon_table_directory(&state, paimon_fixture("append_only"))
            .await
            .expect("fixture should open under the adjusted policy");
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("published Paimon Session should resolve");
        let manifests = serde_json::to_value(session.manifests_page(0, 100))
            .expect("Manifest page should serialize");
        let reference = manifests["items"]
            .as_array()
            .expect("Manifest page should contain items")
            .iter()
            .find_map(|manifest| {
                let manifest_reference = manifest["reference"].as_str()?;
                let entries = session
                    .manifest_entries_page(manifest_reference, 0, 100)
                    .ok()?;
                let entries = serde_json::to_value(entries).ok()?;
                entries["items"].as_array()?.first()?["retainedValueReference"]
                    .as_str()
                    .map(str::to_string)
            })
            .expect("fixture should retain at least one native entry");

        let window =
            get_paimon_retained_value(&state, overview.session_id().to_string(), reference, 0, 0)
                .await
                .expect("zero should select the Session's frozen policy window");
        let window = serde_json::to_value(window).expect("window should serialize");
        assert_eq!(window["limit"], 7);
        assert_eq!(window["bytesBase64"].as_str().unwrap().len(), 12);
    }

    #[tokio::test]
    async fn paimon_current_revision_reserves_before_allocation_and_seals_exact_resources() {
        let policy = OpenBudgetPolicy::default();
        let expected_peak = policy.common.attempt_accounted_high_water_bytes;
        let state = Workbench::with_open_budget_policy(policy)
            .expect("accepted Open V2 should construct one Workbench");
        let overview = open_paimon_table_directory(&state, paimon_fixture("append_only"))
            .await
            .expect("production Paimon Open should publish");
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("published Paimon Session should resolve");
        let account = state
            .session_accounts
            .read()
            .await
            .get(overview.session_id())
            .cloned()
            .expect("published Session owns one retained account");

        assert_eq!(account.paimon_retained, session.retained_resource_vector());
        assert_eq!(account.retained.retained_bytes, session.retained_bytes());
        assert_eq!(account.peak_accounted_bytes, expected_peak);
        assert!(account.paimon_retained.current_revision_retained_bytes > 0);
        assert_eq!(
            account.retained.witnessed_subjects,
            session.witnessed_subjects()
        );
    }

    #[tokio::test]
    async fn open_attempt_gate_cancels_only_after_drain_and_publishes_nothing() {
        let state = Workbench::default();
        let policy = state.open_budget_policy().await;
        let attempt = begin_open_attempt(&state, "request-cancel".to_string(), policy.clone())
            .await
            .expect("first foreground attempt should begin");
        let busy = match begin_open_attempt(&state, "request-busy".to_string(), policy).await {
            Ok(_) => panic!("a second foreground attempt must not queue"),
            Err(error) => error,
        };
        assert!(busy.contains("already running"), "{busy}");
        assert!(
            matches!(
                get_open_attempt(&state, "request-cancel".to_string())
                    .await
                    .expect("attempt should be visible")
                    .status,
                OpenAttemptStatus::Running
            ),
            "the current attempt should expose coalesced running progress"
        );

        assert!(
            cancel_open_attempt(&state, "request-cancel".to_string())
                .await
                .expect("cancel command should route")
        );
        assert!(matches!(
            get_open_attempt(&state, "request-cancel".to_string())
                .await
                .expect("canceling attempt should remain visible")
                .status,
            OpenAttemptStatus::Canceling
        ));
        let error = settle_open_result::<()>(
            &state,
            &attempt,
            Err("discard this staged candidate".to_string()),
        )
        .await
        .expect_err("accepted cancellation must be terminal");
        assert!(error.contains("was canceled"), "{error}");
        assert!(state.sessions.read().await.is_empty());
        assert!(matches!(
            get_open_attempt(&state, "request-cancel".to_string())
                .await
                .expect("terminal attempt should remain observable")
                .status,
            OpenAttemptStatus::Canceled
        ));
    }

    #[tokio::test]
    async fn publication_wins_before_a_late_cancel_request() {
        let state = Workbench::default();
        let overview = open_parquet_file_with_request(
            &state,
            parquet_fixture(),
            "request-published".to_string(),
        )
        .await
        .expect("fixture Open should publish");

        assert!(
            state
                .sessions
                .read()
                .await
                .contains_key(overview.session_id())
        );
        assert!(matches!(
            get_open_attempt(&state, "request-published".to_string())
                .await
                .expect("published attempt should remain observable")
                .status,
            OpenAttemptStatus::Succeeded
        ));
        assert!(
            !cancel_open_attempt(&state, "request-published".to_string())
                .await
                .expect("late cancel should route")
        );
    }

    // ---------------------------------------------------------------------
    // Paimon table target
    // ---------------------------------------------------------------------

    fn paimon_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name)
    }

    async fn open_fixture_table(name: &str) -> PaimonSession {
        open_paimon_table(paimon_fixture(name), 1)
            .await
            .unwrap_or_else(|error| panic!("fixture `{name}` should open: {error}"))
    }

    async fn insert_paimon_session(state: &Workbench, name: &str) -> FileOverview {
        open_paimon_table_directory(state, paimon_fixture(name))
            .await
            .unwrap_or_else(|error| panic!("fixture `{name}` should open: {error}"))
    }

    /// Rows as `id/name` pairs, so an expectation reads like the fixture's
    /// documented content rather than like a JSON dump.
    fn id_name_rows(result: &QueryResult) -> Vec<String> {
        result
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|value| match value {
                        Value::Null => "null".to_string(),
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect()
    }

    fn copy_tree(source: &Path, destination: &Path) {
        std::fs::create_dir_all(destination).expect("fixture copy target should be creatable");
        for entry in std::fs::read_dir(source).expect("fixture should be readable") {
            let entry = entry.expect("fixture entry should be readable");
            let target = destination.join(entry.file_name());
            if entry.file_type().expect("file type should read").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).expect("fixture file should copy");
            }
        }
    }

    /// A disposable copy of a tracked fixture, removed when the test ends.
    struct ScratchTable {
        path: PathBuf,
    }

    impl ScratchTable {
        fn of(fixture: &str, label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "prisena-paimon-{label}-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            copy_tree(&paimon_fixture(fixture), &path);
            Self { path }
        }
    }

    impl Drop for ScratchTable {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// The serialized payload is the contract the frontend consumes, so the
    /// evidence assertions run through it rather than through private fields.
    fn overview_json(session: &PaimonSession) -> Value {
        serde_json::to_value(FileOverview::PaimonTable {
            overview: Box::new(session.overview().clone()),
            source_access: SourceAccess::Local,
            remote_read_summary: None,
        })
        .expect("Paimon overview should serialize")
    }

    /// `expect_err` needs `Debug` on the success type; these success types are
    /// deliberately opaque, so unwrap the error directly.
    fn expect_error<T>(result: CommandResult<T>, what: &str) -> String {
        match result {
            Ok(_) => panic!("{what}"),
            Err(error) => error,
        }
    }

    #[tokio::test]
    async fn opens_a_paimon_table_bound_to_its_latest_snapshot() {
        let session = open_fixture_table("append_only").await;
        assert!(session.queryable().is_ok());

        let json = overview_json(&session);
        assert_eq!(json["targetKind"], "paimonTable");
        assert_eq!(json["sourceRevision"], "main@snapshot-2·schema-0");
        assert_eq!(json["snapshotId"], 2);
        assert_eq!(json["schemaId"], 0);
        assert_eq!(json["commitKind"], "APPEND");
        assert_eq!(json["totalRecordCount"], 5);
        assert!(json["manifestCount"].as_u64().unwrap() > 0);
        assert!(json["dataFileCount"].as_u64().unwrap() > 0);
        assert!(json.get("snapshotJson").is_none());
        assert!(json.get("schemaJson").is_none());
        let current = serde_json::to_value(session.current_revision_root())
            .expect("Current Revision root should serialize");
        assert!(
            current["targetRevision"]["snapshotValue"]["previewUtf8"]
                .as_str()
                .is_some_and(|value| value.contains("\"id\""))
        );
        assert!(current["targetRevision"]["schemaValue"]["retainedValueReference"].is_string());
        assert_eq!(json["containment"]["status"], "clean");
        assert_eq!(json["query"]["status"], "enabled");
        assert!(json.get("source_revision").is_none());
    }

    #[tokio::test]
    async fn a_directory_without_a_schema_file_is_not_a_paimon_table() {
        let not_a_table = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data");
        let error = expect_error(
            open_paimon_table(not_a_table, 1).await,
            "a plain directory should not open as a Paimon table",
        );
        assert!(error.contains("not a Paimon table"), "{error}");
    }

    #[tokio::test]
    async fn primary_key_tables_return_merged_rows_not_physical_rows() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "pk_mor").await;

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a primary-key table should query");

        assert_eq!(id_name_rows(&result), vec!["1/a1", "2/b2", "4/d1"]);
        assert_eq!(result.total_rows, 3);
    }

    #[tokio::test]
    async fn deletion_vector_tables_return_the_same_merged_rows() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a deletion-vector table should query");

        assert_eq!(id_name_rows(&result), vec!["1/a1", "2/b2", "4/d1"]);
    }

    #[tokio::test]
    async fn paimon_index_mutation_blocks_query_without_hiding_structure() {
        let scratch = ScratchTable::of("pk_dv", "index-witness");
        let state = Workbench::default();
        let overview = open_paimon_table_directory(&state, scratch.path.clone())
            .await
            .expect("deletion-vector table should capture its provider inventory");
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("published table should resolve");
        let child_reference = first_available_file_reference(&session)
            .expect("fixture should expose one active Parquet child");

        for entry in std::fs::read_dir(scratch.path.join("index"))
            .expect("scratch index directory should list")
        {
            let path = entry.expect("index entry should resolve").path();
            if path.is_file() {
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .expect("index file should reopen")
                    .write_all(&[0])
                    .expect("index file should mutate");
            }
        }

        get_paimon_manifests(&state, overview.session_id().to_string(), 0, 100)
            .await
            .expect("retained Paimon structure must not reopen an index file");
        let error = expect_error(
            run_query(
                &state,
                overview.session_id(),
                "SELECT id, name FROM data ORDER BY id".to_string(),
                50,
            )
            .await,
            "a changed deletion-vector/index input must block Query",
        );
        assert!(error.contains("changed after Open"), "{error}");
        assert!(
            error.contains("Retained structure remains available"),
            "{error}"
        );
        assert!(session.queryable().is_err());
        preview_paimon_file_rows(
            &state,
            overview.session_id().to_string(),
            child_reference,
            0,
            1,
        )
        .await
        .expect("provider-only index drift must not disable an unchanged child read");
    }

    #[tokio::test]
    async fn paimon_active_file_schema_removal_blocks_query_only() {
        let scratch = ScratchTable::of("schema_evo", "active-schema-witness");
        let state = Workbench::default();
        let overview = open_paimon_table_directory(&state, scratch.path.clone())
            .await
            .expect("schema-evolved table should capture every active file schema");

        std::fs::remove_file(scratch.path.join("schema").join("schema-0"))
            .expect("the older active-file schema should be removable after Open");
        get_paimon_manifests(&state, overview.session_id().to_string(), 0, 100)
            .await
            .expect("retained structure must not reopen an older schema file");

        let error = expect_error(
            run_query(
                &state,
                overview.session_id(),
                "SELECT id, age FROM data ORDER BY id".to_string(),
                50,
            )
            .await,
            "removing an active file's schema must block Query",
        );
        assert!(error.contains("changed after Open"), "{error}");
        assert!(
            error.contains("Retained structure remains available"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn schema_evolution_leaves_pre_alter_rows_null_in_the_added_column() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "schema_evo").await;

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id, age FROM data ORDER BY id".to_string(),
            50,
        )
        .await
        .expect("a schema-evolved table should query");

        assert_eq!(result.total_rows, 3);
        assert!(
            result.rows.iter().any(|row| row[1] == Value::Null),
            "rows written before ADD COLUMNS should read back null"
        );
    }

    #[tokio::test]
    async fn an_orc_backed_table_queries_while_its_data_file_stays_undrillable() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "orc_append").await;

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id FROM data".to_string(),
            50,
        )
        .await
        .expect("an ORC-backed table is queryable at the table level");
        assert_eq!(result.total_rows, 3);

        // The two capabilities sit on different axes and must not be collapsed.
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);
        let json = serde_json::to_value(&entries).expect("entries should serialize");
        let drill_in = &json[0]["drillIn"];
        assert_eq!(drill_in["status"], "notImplemented");
        assert!(
            drill_in["reason"]
                .as_str()
                .unwrap()
                .contains("not implemented in this slice"),
            "ORC drill-in is a product cut, never an unsupported format: {drill_in}"
        );
    }

    fn manifest_entries_of(
        session: &PaimonSession,
        manifests: &PaimonManifestPage,
    ) -> Vec<serde_json::Value> {
        let page = serde_json::to_value(manifests).expect("manifests should serialize");
        for manifest in page["items"].as_array().expect("items should be an array") {
            if manifest["entryCount"].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            let reference = manifest["reference"]
                .as_str()
                .expect("reference is a string");
            let entries = session
                .manifest_entries_page(reference, 0, 100)
                .expect("entries should page");
            let entries = serde_json::to_value(entries).expect("entries should serialize");
            let items = entries["items"].as_array().cloned().unwrap_or_default();
            if !items.is_empty() {
                return items;
            }
        }
        Vec::new()
    }

    fn first_available_file_reference(session: &PaimonSession) -> Option<String> {
        let manifests = serde_json::to_value(session.manifests_page(0, 500)).ok()?;
        for manifest in manifests["items"].as_array()? {
            let reference = manifest["reference"].as_str()?;
            let entries =
                serde_json::to_value(session.manifest_entries_page(reference, 0, 500).ok()?)
                    .ok()?;
            if let Some(reference) = entries["items"].as_array()?.iter().find_map(|entry| {
                entry["drillIn"]["fileReference"]
                    .as_str()
                    .map(str::to_string)
            }) {
                return Some(reference);
            }
        }
        None
    }

    #[tokio::test]
    async fn drilling_into_a_data_file_reuses_the_parquet_routes_unchanged() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);

        let reference = entries
            .iter()
            .find_map(|entry| {
                entry["drillIn"]["fileReference"]
                    .as_str()
                    .map(str::to_string)
            })
            .expect("a Parquet data file should offer drill-in");

        let subject = parquet_subject(&state, overview.session_id(), Some(&reference))
            .await
            .expect("a walk-minted reference should resolve");
        let groups = prisena_parquet::get_row_groups(&subject, 0, 1)
            .expect("the referenced Parquet file should expose Row Groups");
        assert!(groups.total >= 1);

        let preview = prisena_parquet::preview_referenced_parquet_data(
            &subject,
            ParquetPreviewScope::File,
            0,
            5,
        )
        .expect("rows preview");
        let preview = serde_json::to_value(preview).expect("preview should serialize");
        assert_eq!(preview["kind"], "rows");
        // The label is what stops a reader from mistaking file rows for the
        // table's rows; it is not decoration.
        assert_eq!(preview["semantics"], "physicalFileRows");
    }

    #[tokio::test]
    async fn a_file_reference_the_walk_did_not_mint_is_rejected() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        for forged in ["df-0000", "../../etc/passwd", "", "mf-0"] {
            let error = expect_error(
                parquet_subject(&state, overview.session_id(), Some(forged)).await,
                "only the validated walk may mint a file reference",
            );
            assert!(error.contains("validated walk"), "{forged}: {error}");
        }
    }

    #[tokio::test]
    async fn a_parquet_session_has_no_addressable_file_references() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;
        let error = expect_error(
            parquet_subject(&state, overview.session_id(), Some("df-0")).await,
            "a single-file session addresses no sub-files",
        );
        assert!(error.contains("no addressable file references"), "{error}");
    }

    #[tokio::test]
    async fn manifest_paging_clamps_to_the_shared_metadata_bounds() {
        let session = open_fixture_table("pk_dv").await;
        let page = |offset, limit| {
            serde_json::to_value(session.manifests_page(offset, limit)).expect("page serializes")
        };
        let total = page(0, 100)["total"].as_u64().expect("total is a number");
        assert!(
            total > 1,
            "the deletion-vector fixture has several manifests"
        );

        assert_eq!(page(0, 0)["limit"], DEFAULT_PAGE_SIZE);
        assert_eq!(page(0, usize::MAX)["limit"], MAX_PAGE_SIZE);

        let past_end = page(total as usize + 10, 5);
        assert_eq!(past_end["offset"], total);
        assert!(past_end["items"].as_array().unwrap().is_empty());

        assert!(
            session
                .manifest_entries_page("mf-does-not-exist", 0, 10)
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_committed_snapshot_survives_a_writer_committing_a_newer_one() {
        let scratch = ScratchTable::of("append_only", "newer-snapshot");
        let session = open_paimon_table(scratch.path.clone(), 1)
            .await
            .expect("scratch table should open");
        assert_eq!(overview_json(&session)["snapshotId"], 2);

        // Another writer commits. Our snapshot file is untouched, so this
        // Session stays valid: that is the point of binding a commit identity
        // rather than a directory stamp.
        std::fs::write(scratch.path.join("snapshot").join("snapshot-3"), "{}")
            .expect("a newer snapshot should be writable");
        std::fs::write(scratch.path.join("snapshot").join("LATEST"), "3")
            .expect("the latest hint should be writable");

        assert!(session.ensure_snapshot_present().is_ok());
        assert!(session.queryable().is_ok());
    }

    #[tokio::test]
    async fn expiring_the_bound_snapshot_blocks_live_reads_and_names_why() {
        let scratch = ScratchTable::of("append_only", "expired-snapshot");
        let session = open_paimon_table(scratch.path.clone(), 1)
            .await
            .expect("scratch table should open");

        std::fs::remove_file(scratch.path.join("snapshot").join("snapshot-2"))
            .expect("the bound snapshot should be removable");

        let error = session
            .ensure_snapshot_present()
            .expect_err("an expired bound snapshot must block live reads");
        assert!(error.contains("expired"), "{error}");
        assert!(error.contains("Open Latest Revision"), "{error}");
        assert!(session.queryable().is_err());
    }

    #[tokio::test]
    async fn paimon_structure_survives_snapshot_and_data_file_removal() {
        let scratch = ScratchTable::of("append_only", "retained-structure");
        let state = Workbench::default();
        let overview = open_paimon_table_directory(&state, scratch.path.clone())
            .await
            .expect("scratch table should capture and publish completely");
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("published scratch table should resolve");
        let manifests = serde_json::to_value(session.manifests_page(0, 100))
            .expect("manifest page should serialize");
        let manifest_reference = manifests["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["entryCount"].as_u64().unwrap_or(0) > 0)
            })
            .and_then(|item| item["reference"].as_str())
            .expect("fixture should expose one populated manifest")
            .to_string();
        let entries = serde_json::to_value(
            session
                .manifest_entries_page(&manifest_reference, 0, 100)
                .expect("manifest entries should page"),
        )
        .expect("manifest entries should serialize");
        let file_reference = entries["items"]
            .as_array()
            .and_then(|items| {
                items.iter().find_map(|entry| {
                    entry["drillIn"]["fileReference"]
                        .as_str()
                        .map(str::to_string)
                })
            })
            .expect("fixture should expose one active Parquet File Reference");
        let retained_value_reference = entries["items"]
            .as_array()
            .and_then(|items| items.first())
            .and_then(|entry| entry["retainedValueReference"].as_str())
            .expect("each complete native entry should expose retained bytes")
            .to_string();
        let data_path = session
            .parquet_subject(&file_reference)
            .expect("captured child should resolve")
            .path()
            .to_path_buf();
        std::fs::remove_file(scratch.path.join("snapshot").join("snapshot-2"))
            .expect("bound snapshot should be removable after Open");
        std::fs::remove_file(scratch.path.join("schema").join("schema-0"))
            .expect("exact bound schema should be removable after Open");
        for entry in std::fs::read_dir(scratch.path.join("manifest"))
            .expect("scratch Manifest directory should list")
        {
            let path = entry.expect("Manifest entry should resolve").path();
            if path.is_file() {
                std::fs::remove_file(path)
                    .expect("captured Manifest artifacts should be removable after Open");
            }
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(&data_path)
            .expect("active data file should reopen")
            .write_all(&[0])
            .expect("active data file should mutate");

        get_paimon_manifests(&state, overview.session_id().to_string(), 0, 100)
            .await
            .expect("retained manifest structure must not consult the snapshot path");
        get_paimon_manifest_entries(
            &state,
            overview.session_id().to_string(),
            manifest_reference,
            0,
            100,
        )
        .await
        .expect("retained occurrence structure must not consult source paths");
        get_row_groups(
            &state,
            overview.session_id().to_string(),
            Some(file_reference.clone()),
            0,
            1,
        )
        .await
        .expect("retained child Row Groups must survive data-file mutation");
        get_column_chunks(
            &state,
            overview.session_id().to_string(),
            Some(file_reference.clone()),
            0,
            0,
            1,
        )
        .await
        .expect("retained child Column Chunks must survive data-file mutation");
        get_parquet_pages(
            &state,
            overview.session_id().to_string(),
            Some(file_reference.clone()),
            0,
            0,
            0,
            1,
        )
        .await
        .expect("retained child Pages must survive data-file mutation");
        let retained = get_paimon_retained_value(
            &state,
            overview.session_id().to_string(),
            retained_value_reference,
            0,
            8,
        )
        .await
        .expect("retained native value windows must perform zero source I/O");
        let retained = serde_json::to_value(retained).expect("retained window should serialize");
        assert_eq!(retained["offset"], 0);
        assert_eq!(retained["limit"], 8);
        assert!(retained["total"].as_u64().unwrap_or(0) > 8);
        assert!(!retained["bytesBase64"].as_str().unwrap_or("").is_empty());

        let preview_error = preview_paimon_file_rows(
            &state,
            overview.session_id().to_string(),
            file_reference,
            0,
            1,
        )
        .await
        .expect_err("live child Preview must reject source mutation");
        assert!(preview_error.contains("expired"), "{preview_error}");
        assert!(
            preview_error.contains("Retained structure remains available"),
            "{preview_error}"
        );
        let query_error = expect_error(
            run_query(
                &state,
                overview.session_id(),
                "SELECT * FROM data".to_string(),
                1,
            )
            .await,
            "Query must reject the expired bound snapshot",
        );
        assert!(query_error.contains("expired"), "{query_error}");
        assert!(session.queryable().is_err());
    }

    #[tokio::test]
    async fn an_unreadable_manifest_artifact_stays_visible_as_terminal_evidence() {
        let scratch = ScratchTable::of("append_only", "unreadable-manifest");
        let removed = std::fs::read_dir(scratch.path.join("manifest"))
            .expect("scratch Manifest directory should list")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("manifest-") && !name.starts_with("manifest-list-")
                    })
            })
            .expect("the fixture should hold a Manifest artifact");
        let removed_name = removed
            .file_name()
            .and_then(|name| name.to_str())
            .expect("Manifest name should be UTF-8")
            .to_string();
        std::fs::remove_file(&removed)
            .expect("a Manifest artifact should be removable before Open");

        let state = Workbench::default();
        let overview = open_paimon_table_directory(&state, scratch.path.clone())
            .await
            .expect("a damaged table is still worth inspecting");
        let manifests = serde_json::to_value(
            get_paimon_manifests(&state, overview.session_id().to_string(), 0, 100)
                .await
                .expect("the Manifests page should project"),
        )
        .expect("manifest page should serialize");

        let listed = manifests["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["fileName"].as_str() == Some(removed_name.as_str()))
            })
            .expect("an artifact this Open could not read still occupies its occurrence");
        assert_eq!(listed["entries"]["status"], "unavailable");
        assert_eq!(listed["entryCount"], 0);
        assert!(
            listed["entries"]["reason"]
                .as_str()
                .unwrap_or_default()
                .contains("could not be read as one stable artifact"),
            "{listed}"
        );

        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("the damaged table should still publish a Session");
        assert!(
            session.queryable().is_err(),
            "an unvalidated Manifest closure keeps whole-table Query unavailable"
        );
    }

    #[tokio::test]
    async fn a_run_records_the_revision_it_read_rather_than_borrowing_one() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_string(),
            10,
        )
        .await
        .expect("a clean table should query");

        // A Run Tab outlives its Session, so the snapshot and schema have to be
        // on the Run as numbers, not only inside the Revision label.
        let json = serde_json::to_value(&result).expect("the run serializes");
        let binding = &json["targetBinding"];
        assert_eq!(binding["targetKind"], "paimonTable");
        assert_eq!(binding["sourceRevision"], "main@snapshot-2·schema-0");
        assert_eq!(binding["branch"], "main");
        assert_eq!(binding["snapshotId"], 2);
        assert_eq!(binding["schemaId"], 0);
        assert_eq!(
            json["queryScanAccountAvailability"],
            serde_json::json!({
                "status": "notImplemented",
                "reason": "samePassObserverUnavailable",
                "dependencyRevision": "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
            })
        );
    }

    #[tokio::test]
    async fn dml_through_the_registered_paimon_provider_is_rejected() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "append_only").await;

        // The provider implements `insert_into`. The statement policy is the
        // only thing between a query and that write path.
        for statement in [
            "INSERT INTO data VALUES (99, 'x')",
            "CREATE TABLE other (value INT)",
            "DROP TABLE data",
        ] {
            let error = expect_error(
                run_query(&state, overview.session_id(), statement.to_string(), 5).await,
                "read-only policy should reject this statement",
            );
            assert!(
                error.contains("SQL planning failed"),
                "{statement}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn open_latest_revision_rebinds_a_paimon_table_as_a_new_session() {
        let state = Workbench::default();
        let first = insert_paimon_session(&state, "append_only").await;
        let latest = open_latest_revision(&state, first.session_id())
            .await
            .expect("a Paimon session should re-resolve its latest snapshot");

        assert_ne!(latest.session_id(), first.session_id());
        assert_eq!(latest.source_path(), first.source_path());
        assert_eq!(latest.source_revision(), first.source_revision());
        assert_eq!(state.sessions.read().await.len(), 2);
    }

    #[tokio::test]
    async fn paimon_commands_are_refused_on_a_parquet_session() {
        let state = Workbench::default();
        let overview = insert_fixture_session(&state).await;
        let error = expect_error(
            paimon_session(&state, overview.session_id()).await,
            "a Parquet session is not a Paimon table",
        );
        assert!(error.contains("not a Paimon table"), "{error}");
    }

    /// The containment gate is a release blocker, so its rejection paths are
    /// exercised against real tables rather than only asserted in prose.
    #[tokio::test]
    async fn a_table_naming_a_path_outside_itself_opens_but_cannot_be_queried() {
        for (fixture, scope, needle) in [
            (
                "adversarial_manifest_list",
                "manifestList",
                "../../../../../../../../etc/passwd",
            ),
            ("adversarial_manifest_name", "manifest", "../"),
            ("adversarial_data_file", "dataFile", "/etc/passwd"),
        ] {
            let session = open_fixture_table(fixture).await;
            let json = overview_json(&session);

            // Inspecting a damaged or hostile table is a purpose of the tool,
            // so the open succeeds and the structure degrades.
            assert_eq!(
                json["containment"]["status"], "rejected",
                "{fixture} should be rejected"
            );
            assert_eq!(json["query"]["status"], "disabled", "{fixture}");
            assert!(
                json["query"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains("outside its own directory"),
                "{fixture}: {}",
                json["query"]["reason"]
            );

            let rejections = json["containment"]["rejections"]
                .as_array()
                .expect("rejections should be an array");
            assert!(
                !rejections.is_empty(),
                "{fixture} should list what it refused"
            );
            let matching = rejections
                .iter()
                .find(|rejection| rejection["scope"] == scope)
                .unwrap_or_else(|| panic!("{fixture} should reject at scope {scope}"));
            // The rejected path is shown verbatim: the reader needs to see what
            // the table actually asked for.
            assert!(
                matching["rejectedPath"].as_str().unwrap().contains(needle),
                "{fixture}: {}",
                matching["rejectedPath"]
            );

            // Excluding the offending files and querying the rest is never
            // offered, because that returns quietly wrong rows.
            let blocked = session
                .queryable()
                .expect_err("a containment violation withholds the whole table");
            assert!(
                blocked.contains("cannot be read as a whole"),
                "{fixture}: {blocked}"
            );
        }
    }

    #[tokio::test]
    async fn a_contained_violation_disables_the_run_rather_than_failing_one_query() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "adversarial_data_file").await;

        let error = expect_error(
            run_query(&state, overview.session_id(), "SELECT 1".to_string(), 5).await,
            "a containment-violating table must not execute SQL",
        );
        assert!(error.contains("cannot be read as a whole"), "{error}");
        // The reason names the table, not the statement: this is a property of
        // what was opened, known before any SQL was written.
        assert!(!error.contains("SQL planning failed"), "{error}");
    }

    #[tokio::test]
    async fn a_rejected_entry_offers_no_drill_in_reference() {
        let session = open_fixture_table("adversarial_data_file").await;
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);

        let rejected = entries
            .iter()
            .find(|entry| entry["drillIn"]["status"] == "rejected")
            .expect("the patched entry should report a rejected drill-in");
        assert!(rejected["drillIn"].get("fileReference").is_none());
        assert!(
            entries
                .iter()
                .all(|entry| entry["drillIn"]["status"] != "available"
                    || entry["fileName"].as_str().unwrap().starts_with("data-")),
            "only plain data-file names may reach an available drill-in"
        );
    }

    #[tokio::test]
    async fn the_deletion_vector_fixture_reports_its_manifests() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "pk_dv").await;
        let session = paimon_session(&state, overview.session_id())
            .await
            .expect("session should be a Paimon table");

        let page = serde_json::to_value(session.manifests_page(0, 100))
            .expect("manifests should serialize");
        let items = page["items"].as_array().expect("items is an array");
        assert!(
            !items.is_empty(),
            "pk_dv references manifests; an empty page would read as a table that has none"
        );
        // The deletion-vector fixture is the one that also carries an index
        // manifest, so its roles are the widest of the fixture set.
        let roles: Vec<&str> = items
            .iter()
            .map(|item| item["role"].as_str().unwrap())
            .collect();
        assert!(
            roles.contains(&"base") || roles.contains(&"delta"),
            "{roles:?}"
        );
        assert!(
            roles.contains(&"index"),
            "pk_dv has an index manifest: {roles:?}"
        );

        let overview_json = overview_json(&session);
        assert_eq!(
            overview_json["manifestCount"].as_u64().unwrap() as usize,
            items.len()
        );
        let indexes = serde_json::to_value(
            session
                .current_account_page(PaimonAccountPageRequest {
                    kind: prisena_paimon::PaimonAccountPageKind::IndexEntries,
                    parent: None,
                    offset: 0,
                    limit: 100,
                })
                .expect("the Current Revision owns the exact Index Entry account"),
        )
        .expect("Index Entry account serializes");
        assert!(indexes["total"].as_u64().unwrap() > 0);
    }
}
