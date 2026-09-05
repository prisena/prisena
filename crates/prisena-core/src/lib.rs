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

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::util::display::array_value_to_string;
use datafusion::prelude::{ParquetReadOptions, SQLOptions};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{Mutex, RwLock};

const TABLE_NAME: &str = "data";

pub mod application_preferences;
pub mod application_settings;
mod avro_query;
pub mod connection_registry;
mod csv_query;
pub mod generator;
mod hudi_local;
pub mod open_budget_config;
mod orc_query;
mod paimon_lifecycle;
pub mod query_engine_config;
pub mod remote_access;
mod remote_format_io;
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

/// The Quick Look Account contract (ADR-0087).
///
/// The shapes belong to no format — `prisena-model` owns them, and each format
/// module projects one — which is why a shell imports them from here rather
/// than from whichever crate happens to hold a projection.
pub mod quick_look {
    pub use prisena_model::quick_look::{
        QuickLookAccount, QuickLookAxisKind, QuickLookCell, QuickLookCoverage, QuickLookDetail,
        QuickLookFlag, QuickLookHead, QuickLookIdentity, QuickLookLeafKind, QuickLookLoad,
        QuickLookProvenance, QuickLookRecordWord, QuickLookRequest, QuickLookRibbonHead,
        QuickLookRibbonHeadKind, QuickLookRibbonMember, QuickLookSubject,
    };
}

pub mod orc_inspection {
    pub use crate::{OrcDataPreview, OrcStoredSample};
    pub use prisena_orc::{
        OrcBloomEntryEvidence, OrcColumnEvidence, OrcOverview, OrcPage, OrcRowIndexEntryEvidence,
        OrcSchemaNode, OrcStreamDetail, OrcStreamEvidence, OrcStripeEvidence,
    };
}

pub mod avro_inspection {
    pub use crate::AvroDataPreview;
    pub use prisena_avro::{
        AvroBlockDetail, AvroBlockEvidence, AvroHeaderEvidence, AvroMetadataEntry, AvroOverview,
        AvroPage, AvroSchemaNode,
    };
}

pub mod csv_inspection {
    pub use prisena_csv::{CsvOverview, CsvReadContract};
}

pub mod iceberg_table {
    pub use prisena_iceberg::{IcebergPage, IcebergRetainedValueWindow, IcebergRevisionRoot};

    #[derive(Clone, Debug, serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum IcebergAccountPageKind {
        SnapshotSummary,
        SchemaFields,
        PartitionSpecs,
        SortOrders,
        ManifestOccurrences,
        ManifestArtifacts,
        ManifestEntries,
        FileIdentities,
        RetainedValues,
    }

    #[derive(Clone, Debug, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct IcebergAccountPageRequest {
        pub kind: IcebergAccountPageKind,
        pub parent_ref: Option<String>,
        pub offset: usize,
        pub limit: usize,
    }

    impl From<IcebergAccountPageKind> for prisena_iceberg::IcebergPageKind {
        fn from(value: IcebergAccountPageKind) -> Self {
            match value {
                IcebergAccountPageKind::SnapshotSummary => Self::SnapshotSummary,
                IcebergAccountPageKind::SchemaFields => Self::SchemaFields,
                IcebergAccountPageKind::PartitionSpecs => Self::PartitionSpecs,
                IcebergAccountPageKind::SortOrders => Self::SortOrders,
                IcebergAccountPageKind::ManifestOccurrences => Self::ManifestOccurrences,
                IcebergAccountPageKind::ManifestArtifacts => Self::ManifestArtifacts,
                IcebergAccountPageKind::ManifestEntries => Self::ManifestEntries,
                IcebergAccountPageKind::FileIdentities => Self::FileIdentities,
                IcebergAccountPageKind::RetainedValues => Self::RetainedValues,
            }
        }
    }
}

pub mod delta_table {
    pub use prisena_delta::{DeltaArenaRoot, DeltaPage, DeltaRetainedRawWindow};

    #[derive(Clone, Debug, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct DeltaAccountPageRequest {
        pub parent_ref: String,
        pub cursor: Option<String>,
        /// Where the window starts when the caller addresses it by position
        /// rather than by an arena-minted cursor. See `DeltaPageRequest`.
        #[serde(default)]
        pub offset: Option<usize>,
        pub limit: usize,
    }

    #[derive(Clone, Debug, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub struct DeltaRetainedRawRequest {
        pub artifact_ref: String,
        pub offset: usize,
        pub length: usize,
    }
}

pub mod hudi_table {
    pub use prisena_hudi::{
        HudiAccountPage, HudiArenaRoot, HudiPageKind, HudiPageRequest, HudiQueryAvailability,
        HudiRetainedRawRequest, HudiRetainedRawWindow,
    };
}

pub mod execution_run {
    pub use prisena_query::{ArrowBatchSummary, PlanEvidence, ResultColumn};
}

pub use paimon_lifecycle::{
    OrderedRevisionRelationshipReference, PaimonRunCapacityAxis, PaimonRunCapacityPhase,
    PaimonRunEvidenceLeaseReference, QueryScanAccountAvailability, QueryScanNotImplementedReason,
};

use delta_table::{DeltaAccountPageRequest, DeltaRetainedRawRequest};
use hudi_local::HudiLocalObjectStore;
use iceberg_table::IcebergAccountPageRequest;
use prisena_avro::{
    AvroBlockDetail, AvroBlockEvidence, AvroHeaderEvidence, AvroOverview, AvroPage, AvroSchemaNode,
    AvroSubject, LocalAvroInput, checked_arrow_reader as checked_avro_reader,
    checked_arrow_reader_from_bufread as checked_avro_reader_from_bufread,
    introspect_avro_block as read_avro_block_detail, stage_avro_open,
};
use prisena_capture::{
    CaptureCheckpoint, CaptureFailure, CaptureLimits, CapturePhase, CaptureProgress,
    CaptureRuntime, DeltaCaptureLimits, HudiCaptureLimits, IcebergCaptureLimits,
    OptionalCaptureSection, OptionalSectionAccount, PaimonCaptureLimits,
    PreparedOptionalCaptureSection, ResourceAxis, ResourceDelta, RetainedAccount, RetainedAudit,
};
use prisena_csv::{
    CsvOverview, CsvSubject, checked_arrow_reader as checked_csv_reader, csv_bom, stage_csv_open,
    stage_csv_reader,
};
use prisena_delta::{
    DeltaArenaRoot, DeltaBoundObjectStoreTable, DeltaBoundTable, DeltaCurrentLocalOpen,
    DeltaCurrentObjectStoreOpen, DeltaExactObjectStoreOpen, DeltaMemberRole, DeltaOpenLimits,
    DeltaPage, DeltaPageRequest,
};
use prisena_hudi::{
    HudiAccountPage, HudiArena, HudiArenaRoot, HudiOpenPolicy, HudiPageRequest,
    HudiQueryAvailability, HudiRetainedRawRequest, HudiRetainedRawWindow,
    HudiWorkbench as HudiFormatWorkbench,
};
use prisena_iceberg::{
    IcebergCurrentLocalOpen, IcebergMemberFormat, IcebergNumericResourceVector, IcebergPage,
    IcebergQueryAvailability, IcebergRemoteStageOpen, IcebergRetainedValueRequest,
    IcebergRetainedValueWindow, IcebergRevisionRoot, IcebergTable,
};
pub use prisena_model::CommandResult;
use prisena_model::quick_look::{QuickLookAccount, QuickLookRequest, QuickLookSubject};
use prisena_model::{
    DataTypeFamily, DeltaResourceVector, FileStamp, HudiResourceVector, IcebergResourceVector,
    OpenBudgetPolicy, PaimonResourceVector, ParquetOpenBudget, elapsed_millis, file_stamp,
    make_scoped_id, page_bounds, source_revision, truncate_chars,
};
use prisena_orc::{
    LocalOrcInput, OrcColumnEvidence, OrcOpenPolicy, OrcOverview, OrcPage, OrcSchemaNode,
    OrcStreamDetail, OrcStreamDetailRequest, OrcStreamEvidence, OrcStripeEvidence, OrcSubject,
    checked_arrow_reader, introspect_orc_stream, stage_orc_open,
};
use prisena_paimon::{
    PaimonAccountPage, PaimonAccountPageRequest, PaimonCurrentRevisionRoot,
    PaimonExternalDataFormat, PaimonManifestEntryPage, PaimonManifestPage, PaimonOverview,
    PaimonRetainedValueWindow, PaimonSession, open_paimon_table_with_capture,
    open_remote_paimon_table_with_capture,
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
    BoundS3Object, BoundS3ParquetReader, DeltaTableCapture, DeltaTableClosure, HudiTableCapture,
    HudiTableClosure, IcebergTableCapture, IcebergTableClosure, PaimonOptionalCapacityAxis,
    PaimonOptionalClosureStage, PaimonOptionalFailureSource, PaimonTableClosure,
    PreparedPaimonOptionalClosureStage, RemoteAccessErrorCode, RemoteParquetOverviewErrorCode,
    RemoteReadBudgetPolicy, RemoteReadCancellation, RemoteReadProgress, RemoteReadProgressHandle,
    RemoteReadPurpose, RemoteReadSummary, RemoteSourceAccessProjection, S3ConnectionClient,
    S3ObjectScope,
};
use remote_format_io::{RemoteBlockingReader, RemoteRangeInput};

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

    /// Creates one Window-owned Workbench that starts on an already-committed
    /// Open budget policy, so a Window opened after a settings change does not
    /// begin on the registered defaults.
    pub fn new_window_workbench_with_policy(
        &self,
        policy: OpenBudgetPolicy,
    ) -> CommandResult<Workbench> {
        Workbench::with_process_runtime(self.clone(), policy)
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
    let runtime = CaptureRuntime::new_with_paimon(
        policy.policy_version.clone(),
        capture_limits(&policy),
        PaimonCaptureLimits::from_open_policy(&policy),
    )
    .map_err(|error| error.to_string())?;
    begin_open_attempt_with_runtime(state, open_request_id, policy, runtime).await
}

async fn begin_iceberg_open_attempt(
    state: &Workbench,
    open_request_id: String,
    policy: OpenBudgetPolicy,
) -> CommandResult<OpenAttempt> {
    let runtime = CaptureRuntime::new_with_iceberg(
        policy.policy_version.clone(),
        capture_limits(&policy),
        IcebergCaptureLimits::from_open_policy(&policy),
    )
    .map_err(|error| error.to_string())?;
    begin_open_attempt_with_runtime(state, open_request_id, policy, runtime).await
}

async fn begin_delta_open_attempt(
    state: &Workbench,
    open_request_id: String,
    policy: OpenBudgetPolicy,
) -> CommandResult<OpenAttempt> {
    let runtime = CaptureRuntime::new_with_delta(
        policy.policy_version.clone(),
        capture_limits(&policy),
        DeltaCaptureLimits::from_open_policy(&policy),
    )
    .map_err(|error| error.to_string())?;
    begin_open_attempt_with_runtime(state, open_request_id, policy, runtime).await
}

async fn begin_hudi_open_attempt(
    state: &Workbench,
    open_request_id: String,
    policy: OpenBudgetPolicy,
) -> CommandResult<OpenAttempt> {
    let runtime = CaptureRuntime::new_with_hudi(
        policy.policy_version.clone(),
        capture_limits(&policy),
        HudiCaptureLimits::from_open_policy(&policy),
    )
    .map_err(|error| error.to_string())?;
    begin_open_attempt_with_runtime(state, open_request_id, policy, runtime).await
}

async fn begin_open_attempt_with_runtime(
    state: &Workbench,
    open_request_id: String,
    policy: OpenBudgetPolicy,
    runtime: CaptureRuntime,
) -> CommandResult<OpenAttempt> {
    validate_open_request_id(&open_request_id)?;
    policy.validate()?;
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
struct OrcSession {
    subject: OrcSubject,
    overview: OrcFileOverview,
    source: FormatFileSessionSource,
    schema: SchemaRef,
    query_limits: CaptureLimits,
    open_policy: OrcOpenPolicy,
}

#[derive(Clone)]
struct AvroSession {
    subject: AvroSubject,
    overview: AvroFileOverview,
    source: FormatFileSessionSource,
    schema: SchemaRef,
    policy: prisena_model::AvroOpenBudget,
    query_limits: CaptureLimits,
}

#[derive(Clone)]
struct CsvSession {
    subject: CsvSubject,
    overview: CsvFileOverview,
    source: FormatFileSessionSource,
}

#[derive(Clone)]
enum FormatFileSessionSource {
    Local {
        path: PathBuf,
        stamp: FileStamp,
    },
    Remote {
        scope: S3ObjectScope,
        relative_key: String,
        object: BoundS3Object,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
        open_summary: Box<RemoteReadSummary>,
    },
}

impl FormatFileSessionSource {
    fn source_access(&self, source_revision: String) -> SourceAccess {
        match self {
            Self::Local { .. } => SourceAccess::Local,
            Self::Remote { scope, object, .. } => SourceAccess::Remote {
                access: scope
                    .source_access_projection(object, source_revision)
                    .expect("a published remote format Session retains its bound object"),
            },
        }
    }

    fn open_summary(&self) -> Option<RemoteReadSummary> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { open_summary, .. } => Some(open_summary.as_ref().clone()),
        }
    }

    fn cancel(&self) {
        if let Self::Remote { cancellation, .. } = self {
            cancellation.cancel();
        }
    }

    fn local_path(&self) -> CommandResult<PathBuf> {
        match self {
            Self::Local { path, .. } => Ok(path.clone()),
            Self::Remote { .. } => {
                Err("Remote Open Latest requires a fresh Session-bound Access Lease".to_owned())
            }
        }
    }

    fn reacquire_intent(&self) -> Option<SessionAccessIntent> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { scope, .. } => Some(scope.session_reacquire_intent()),
        }
    }

    fn matches_local(&self, path: &std::path::Path, stamp: FileStamp) -> bool {
        matches!(self, Self::Local { path: current, stamp: current_stamp }
            if current == path && *current_stamp == stamp)
    }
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
    orc_children: BTreeMap<String, Arc<OrcSession>>,
    avro_children: BTreeMap<String, Arc<AvroSession>>,
}

#[derive(Clone)]
struct IcebergInspectionSession {
    format: Arc<IcebergTable>,
    source: IcebergSessionSource,
    overview: IcebergFileOverview,
    parquet_children: BTreeMap<String, Arc<ParquetSession>>,
    orc_children: BTreeMap<String, Arc<OrcSession>>,
    avro_children: BTreeMap<String, Arc<AvroSession>>,
}

#[derive(Clone)]
enum IcebergSessionSource {
    Local {
        authorized_root: PathBuf,
        metadata_json: PathBuf,
        metadata_stamp: FileStamp,
    },
    Remote {
        metadata_relative_key: String,
        closure: IcebergTableClosure,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
        open_summary: Box<RemoteReadSummary>,
    },
}

impl IcebergSessionSource {
    fn local_source(&self) -> CommandResult<(PathBuf, PathBuf, FileStamp)> {
        match self {
            Self::Local {
                authorized_root,
                metadata_json,
                metadata_stamp,
            } => Ok((
                authorized_root.clone(),
                metadata_json.clone(),
                *metadata_stamp,
            )),
            Self::Remote { .. } => {
                Err("Remote Open Latest requires a fresh Session-bound Access Lease".to_owned())
            }
        }
    }

    fn reacquire_intent(&self) -> Option<SessionAccessIntent> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { closure, .. } => Some(closure.scope().session_reacquire_intent()),
        }
    }
}

#[derive(Clone)]
struct DeltaInspectionSession {
    format: DeltaSessionFormat,
    source: DeltaSessionSource,
    open_limits: DeltaOpenLimits,
    overview: DeltaFileOverview,
    parquet_children: BTreeMap<String, Arc<ParquetSession>>,
}

#[derive(Clone)]
enum DeltaSessionFormat {
    Local(Arc<DeltaBoundTable>),
    Remote(Arc<DeltaBoundObjectStoreTable>),
}

impl DeltaSessionFormat {
    fn root(&self) -> DeltaArenaRoot {
        match self {
            Self::Local(table) => table.root(),
            Self::Remote(table) => table.root(),
        }
    }

    fn page(
        &self,
        request: DeltaPageRequest,
    ) -> Result<DeltaPage, prisena_delta::DeltaReferenceError> {
        match self {
            Self::Local(table) => table.page(request),
            Self::Remote(table) => table.page(request),
        }
    }

    fn retained_raw(
        &self,
        artifact_reference: &str,
        offset: usize,
        length: usize,
    ) -> Result<prisena_delta::DeltaRetainedRawWindow, prisena_delta::DeltaReferenceError> {
        match self {
            Self::Local(table) => table.retained_raw(artifact_reference, offset, length),
            Self::Remote(table) => table.retained_raw(artifact_reference, offset, length),
        }
    }

    fn remeasure_retained_audit(
        &self,
    ) -> Result<prisena_delta::DeltaNumericRetainedAudit, prisena_delta::DeltaOpenError> {
        match self {
            Self::Local(table) => table.remeasure_retained_audit(),
            Self::Remote(table) => table.remeasure_retained_audit(),
        }
    }

    /// One bounded Quick Look Account over this Bound Version's retained log
    /// artifacts and active files (ADR-0087).
    ///
    /// The local and the caller-owned remote table retain the same two
    /// collections, so both hand the one projection their own slices rather
    /// than the projection learning which of them it is reading.
    fn quick_look_account(&self, request: &QuickLookRequest) -> CommandResult<QuickLookAccount> {
        match self {
            Self::Local(table) => {
                prisena_delta::quick_look::quick_look_account(table.quick_look_inventory(), request)
            }
            Self::Remote(table) => {
                prisena_delta::quick_look::quick_look_account(table.quick_look_inventory(), request)
            }
        }
    }
}

#[derive(Clone)]
enum DeltaSessionSource {
    Local {
        table_root: PathBuf,
    },
    Remote {
        table_relative_prefix: String,
        closure: DeltaTableClosure,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
        open_summary: Box<RemoteReadSummary>,
    },
}

impl DeltaSessionSource {
    fn local_root(&self) -> CommandResult<PathBuf> {
        match self {
            Self::Local { table_root } => Ok(table_root.clone()),
            Self::Remote { .. } => {
                Err("Remote Open Latest requires a fresh Session-bound Access Lease".to_owned())
            }
        }
    }

    fn reacquire_intent(&self) -> Option<SessionAccessIntent> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { closure, .. } => Some(closure.scope().session_reacquire_intent()),
        }
    }
}

struct HudiInspectionSession {
    format: Arc<HudiArena>,
    source: HudiSessionSource,
    overview: HudiFileOverview,
    parquet_children: BTreeMap<String, Arc<ParquetSession>>,
}

#[derive(Clone)]
enum HudiSessionSource {
    Local {
        table_root: PathBuf,
    },
    Remote {
        table_relative_prefix: String,
        closure: HudiTableClosure,
        cancellation: RemoteReadCancellation,
        live_read_failure: Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
        open_summary: Box<RemoteReadSummary>,
    },
}

impl HudiSessionSource {
    fn local_root(&self) -> CommandResult<PathBuf> {
        match self {
            Self::Local { table_root } => Ok(table_root.clone()),
            Self::Remote { .. } => {
                Err("Remote Open Latest requires a fresh Session-bound Access Lease".to_owned())
            }
        }
    }

    fn reacquire_intent(&self) -> Option<SessionAccessIntent> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { closure, .. } => Some(closure.scope().session_reacquire_intent()),
        }
    }
}

impl HudiInspectionSession {
    async fn ensure_query_sources_unchanged(&self) -> CommandResult<()> {
        match &self.source {
            HudiSessionSource::Local { .. } => self
                .format
                .validate_provider_inventory_revisions()
                .await
                .map_err(|error| error.to_string()),
            HudiSessionSource::Remote { .. } => {
                Err("Remote Hudi Query requires a freshly reacquired Access Generation".to_owned())
            }
        }
    }

    fn remeasure_publication_audit(&self) -> CommandResult<PublicationAudit> {
        let measured = self
            .format
            .remeasure_resource_account()
            .map_err(|error| error.to_string())?;
        if measured != self.format.resource_account.numeric {
            return Err(
                "Hudi retained-resource audit disagrees with its recorded arena".to_owned(),
            );
        }
        let mut hudi_resources = hudi_resource_vector(measured);
        let mut retained = RetainedAudit {
            retained_bytes: hudi_resources.retained_bytes,
            witnessed_subjects: hudi_resources.witnessed_subjects,
            provider_paths: hudi_resources.provider_paths,
            opaque_handles: hudi_resources.opaque_handles,
        };
        for child in self.parquet_children.values() {
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(child.subject.retained_bytes())
                .ok_or_else(|| "Hudi Parquet child retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(1)
                .ok_or_else(|| "Hudi Parquet child subject audit overflowed".to_owned())?;
            retained.provider_paths = retained
                .provider_paths
                .checked_add(1)
                .ok_or_else(|| "Hudi Parquet child path audit overflowed".to_owned())?;
        }
        if let HudiSessionSource::Remote { closure, .. } = &self.source {
            let closure_audit = closure.retained_audit();
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(closure_audit.retained_bytes)
                .ok_or_else(|| "Remote Hudi retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(closure_audit.members)
                .ok_or_else(|| "Remote Hudi witness audit overflowed".to_owned())?;
            hudi_resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
            hudi_resources.positive_object_revisions = closure_audit.positive_object_revisions;
            hudi_resources.negative_observations = closure_audit.negative_absence_observations;
            hudi_resources.closure_members = closure_audit.members;
        }
        Ok(PublicationAudit {
            retained,
            paimon_resources: PaimonResourceVector::default(),
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: DeltaResourceVector::default(),
            hudi_resources,
        })
    }

    fn parquet_subject(&self, file_reference: &str) -> CommandResult<ParquetSubject> {
        self.parquet_children
            .get(file_reference)
            .map(|child| child.subject.clone())
            .ok_or_else(|| {
                "That File Reference is not a retained active Parquet base file of this Hudi Session"
                    .to_owned()
            })
    }
}

fn hudi_resource_vector(vector: prisena_hudi::HudiNumericResourceVector) -> HudiResourceVector {
    HudiResourceVector {
        retained_bytes: vector.retained_bytes,
        retained_string_bytes: vector.retained_string_bytes,
        collection_allocation_bytes: vector.collection_allocation_bytes,
        raw_value_bytes: vector.raw_value_bytes,
        witnessed_subjects: vector.witnessed_subjects,
        provider_paths: vector.provider_paths,
        opaque_handles: vector.opaque_handles,
        timeline_occurrences: vector.timeline_occurrences,
        file_slices: vector.file_slices,
        log_blocks: vector.log_blocks,
        active_base_files: vector.active_base_files,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

impl DeltaInspectionSession {
    async fn ensure_query_sources_unchanged(&self) -> CommandResult<()> {
        match (&self.format, &self.source) {
            (DeltaSessionFormat::Local(table), DeltaSessionSource::Local { .. }) => {
                table.validate_provider_inventory()
            }
            (DeltaSessionFormat::Remote(_), DeltaSessionSource::Remote { .. }) => {
                Err("Remote Delta Query requires a freshly reacquired Access Generation".to_owned())
            }
            _ => Err("Delta Session format/source binding is inconsistent".to_owned()),
        }
    }

    fn remeasure_publication_audit(&self) -> CommandResult<PublicationAudit> {
        let format = self
            .format
            .remeasure_retained_audit()
            .map_err(|error| error.to_string())?;
        if !format.agrees {
            return Err(
                "Delta retained-resource audit disagrees with its recorded arena".to_owned(),
            );
        }
        let mut measured = delta_resource_vector(format.measured);
        let mut retained = RetainedAudit {
            retained_bytes: format.retained_bytes,
            witnessed_subjects: format.witnessed_subjects,
            provider_paths: format.provider_paths,
            opaque_handles: format.opaque_handles,
        };
        for child in self.parquet_children.values() {
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(child.subject.retained_bytes())
                .ok_or_else(|| "Delta Parquet child retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(1)
                .ok_or_else(|| "Delta Parquet child subject audit overflowed".to_owned())?;
            retained.provider_paths = retained
                .provider_paths
                .checked_add(1)
                .ok_or_else(|| "Delta Parquet child provider-path audit overflowed".to_owned())?;
        }
        if let DeltaSessionSource::Remote { closure, .. } = &self.source {
            let closure_audit = closure
                .retained_audit()
                .map_err(|error| error.to_string())?;
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(closure_audit.retained_bytes)
                .ok_or_else(|| "Remote Delta retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(closure_audit.members)
                .ok_or_else(|| "Remote Delta witness audit overflowed".to_owned())?;
            measured.remote_closure_retained_bytes = closure_audit.retained_bytes;
            measured.positive_object_revisions = closure_audit.positive_object_revisions;
            measured.negative_observations = closure_audit.negative_absence_observations;
            measured.closure_members = closure_audit.members;
        }
        Ok(PublicationAudit {
            retained,
            paimon_resources: PaimonResourceVector::default(),
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: measured,
            hudi_resources: HudiResourceVector::default(),
        })
    }

    fn parquet_subject(&self, file_reference: &str) -> CommandResult<ParquetSubject> {
        self.parquet_children
            .get(file_reference)
            .map(|child| child.subject.clone())
            .ok_or_else(|| {
                "That File Reference is not a retained Parquet child of this Delta Session"
                    .to_owned()
            })
    }

    fn local_member_path(&self, file_reference: &str) -> CommandResult<PathBuf> {
        let DeltaSessionFormat::Local(format) = &self.format else {
            return Err("Remote Delta members have no local canonical path".to_owned());
        };
        format
            .resolve_member(file_reference)
            .map(|member| member.canonical_path)
            .map_err(|error| error.to_string())
    }

    fn remote_member_path(&self, file_reference: &str) -> CommandResult<String> {
        let DeltaSessionFormat::Remote(format) = &self.format else {
            return Err("Local Delta members have no remote object path".to_owned());
        };
        format
            .resolve_member(file_reference)
            .map(|member| member.object_path)
            .map_err(|error| error.to_string())
    }
}

fn delta_resource_vector(audit: prisena_delta::DeltaNumericResourceVector) -> DeltaResourceVector {
    DeltaResourceVector {
        retained_bytes: audit.retained_bytes,
        log_artifacts: audit.log_artifacts,
        action_occurrences: audit.action_occurrences,
        active_files: audit.active_files,
        tombstones: audit.tombstones,
        deletion_vectors: audit.deletion_vectors,
        provider_inventory_entries: audit.provider_inventory_entries,
        provider_inventory_bytes: audit.provider_inventory_bytes,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

impl IcebergInspectionSession {
    fn remeasure_publication_audit(&self) -> CommandResult<PublicationAudit> {
        let format = self
            .format
            .remeasure_retained_audit()
            .map_err(|error| error.to_string())?;
        if !format.agrees {
            return Err(
                "Iceberg retained-resource audit disagrees with its recorded arena".to_owned(),
            );
        }
        let mut retained = RetainedAudit {
            retained_bytes: format.retained_bytes,
            witnessed_subjects: format.witnessed_subjects,
            provider_paths: format.provider_paths,
            opaque_handles: format.opaque_handles,
        };
        for child in self.parquet_children.values() {
            add_iceberg_child_audit(&mut retained, child.subject.retained_bytes(), "Parquet")?;
        }
        for child in self.orc_children.values() {
            add_iceberg_child_audit(&mut retained, child.subject.retained_bytes(), "ORC")?;
        }
        for child in self.avro_children.values() {
            add_iceberg_child_audit(&mut retained, child.subject.retained_bytes(), "Avro")?;
        }
        let mut iceberg_resources = iceberg_resource_vector(format.measured);
        if let IcebergSessionSource::Remote { closure, .. } = &self.source {
            let closure_audit = closure
                .retained_audit()
                .map_err(|error| error.to_string())?;
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(closure_audit.retained_bytes)
                .ok_or_else(|| "Remote Iceberg retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(closure_audit.members)
                .ok_or_else(|| "Remote Iceberg witness audit overflowed".to_owned())?;
            iceberg_resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
            iceberg_resources.positive_object_revisions = closure_audit.positive_object_revisions;
            iceberg_resources.negative_observations = closure_audit.negative_absence_observations;
            iceberg_resources.closure_members = closure_audit.members;
        }
        Ok(PublicationAudit {
            retained,
            paimon_resources: PaimonResourceVector::default(),
            iceberg_resources,
            delta_resources: DeltaResourceVector::default(),
            hudi_resources: HudiResourceVector::default(),
        })
    }

    fn ensure_member_live(&self, file_reference: &str) -> CommandResult<()> {
        let member_format = match &self.source {
            IcebergSessionSource::Local { .. } => self
                .format
                .resolve_member(file_reference)
                .map(|member| member.format)
                .map_err(|error| error.to_string())?,
            IcebergSessionSource::Remote {
                live_read_failure, ..
            } => {
                if let Some(code) = *live_read_failure
                    .lock()
                    .expect("remote Iceberg Live Read failure lock poisoned")
                {
                    return Err(format!("Remote Iceberg Live Read is unavailable: {code:?}"));
                }
                self.format
                    .resolve_remote_member(file_reference)
                    .map(|member| member.format)
                    .map_err(|error| error.to_string())?
            }
        };
        match member_format {
            IcebergMemberFormat::Parquet => self
                .parquet_children
                .get(file_reference)
                .ok_or_else(|| "Iceberg Parquet member has no retained child arena".to_owned())
                .and_then(|child| match &self.source {
                    IcebergSessionSource::Local { .. } => ensure_unchanged(&child.subject),
                    IcebergSessionSource::Remote { .. } => {
                        child.subject.ensure_live_reads_available()
                    }
                }),
            IcebergMemberFormat::Orc => self
                .orc_children
                .get(file_reference)
                .ok_or_else(|| "Iceberg ORC member has no retained child arena".to_owned())
                .and_then(|child| match &self.source {
                    IcebergSessionSource::Local { .. } => ensure_orc_unchanged(child),
                    IcebergSessionSource::Remote { .. } => Ok(()),
                }),
            IcebergMemberFormat::Avro => self
                .avro_children
                .get(file_reference)
                .ok_or_else(|| "Iceberg Avro member has no retained child arena".to_owned())
                .and_then(|child| match &self.source {
                    IcebergSessionSource::Local { .. } => ensure_avro_unchanged(child),
                    IcebergSessionSource::Remote { .. } => Ok(()),
                }),
            IcebergMemberFormat::Puffin => {
                Err("Iceberg Puffin members are not admitted by this local slice".to_owned())
            }
        }
    }

    fn ensure_query_sources_unchanged(&self) -> CommandResult<()> {
        let IcebergSessionSource::Local {
            metadata_json,
            metadata_stamp,
            ..
        } = &self.source
        else {
            return Err(
                "Remote Iceberg Query requires a freshly reacquired Access Generation".to_owned(),
            );
        };
        let metadata = std::fs::metadata(metadata_json)
            .map_err(|error| format!("Could not restat Iceberg metadata JSON: {error}"))?;
        if !metadata.is_file() || file_stamp(&metadata)? != *metadata_stamp {
            return Err("The Iceberg metadata JSON changed after this Session opened".to_owned());
        }
        for child in self.parquet_children.values() {
            ensure_unchanged(&child.subject)?;
        }
        for child in self.orc_children.values() {
            ensure_orc_unchanged(child)?;
        }
        for child in self.avro_children.values() {
            ensure_avro_unchanged(child)?;
        }
        Ok(())
    }
}

fn add_iceberg_child_audit(
    retained: &mut RetainedAudit,
    child_bytes: u64,
    family: &str,
) -> CommandResult<()> {
    retained.retained_bytes = retained
        .retained_bytes
        .checked_add(child_bytes)
        .ok_or_else(|| format!("Iceberg {family} child retained-byte audit overflowed"))?;
    retained.witnessed_subjects = retained
        .witnessed_subjects
        .checked_add(1)
        .ok_or_else(|| format!("Iceberg {family} child subject audit overflowed"))?;
    retained.provider_paths = retained
        .provider_paths
        .checked_add(1)
        .ok_or_else(|| format!("Iceberg {family} child path audit overflowed"))?;
    Ok(())
}

fn iceberg_resource_vector(vector: IcebergNumericResourceVector) -> IcebergResourceVector {
    IcebergResourceVector {
        metadata_bytes: vector.metadata_bytes,
        manifest_list_bytes: vector.manifest_list_bytes,
        manifest_bytes: vector.manifest_bytes,
        manifest_occurrences: vector.manifest_occurrences,
        manifest_artifacts: vector.manifest_artifacts,
        manifest_entries: vector.manifest_entries,
        file_identities: vector.file_identities,
        active_file_references: vector.active_file_references,
        retained_values: vector.retained_values,
        snapshot_summary_entries: vector.snapshot_summary_entries,
        schema_fields: vector.schema_fields,
        partition_specs: vector.partition_specs,
        partition_spec_fields: vector.partition_spec_fields,
        sort_orders: vector.sort_orders,
        sort_fields: vector.sort_fields,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

impl PaimonInspectionSession {
    fn ensure_external_child_live(&self, file_reference: &str) -> CommandResult<()> {
        match &self.source {
            PaimonSessionSource::Local => self.format.ensure_child_live(file_reference),
            PaimonSessionSource::Remote {
                live_read_failure, ..
            } => reject_latched_remote_format_failure(
                RemoteSessionOperation::Preview,
                file_reference,
                live_read_failure,
            )
            .map_err(|error| error.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PublicationAudit {
    retained: RetainedAudit,
    paimon_resources: PaimonResourceVector,
    iceberg_resources: IcebergResourceVector,
    delta_resources: DeltaResourceVector,
    hudi_resources: HudiResourceVector,
}

impl PublicationAudit {
    fn parquet(retained: RetainedAudit) -> Self {
        Self {
            retained,
            paimon_resources: PaimonResourceVector::default(),
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: DeltaResourceVector::default(),
            hudi_resources: HudiResourceVector::default(),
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
        for child in self.orc_children.values() {
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(child.subject.retained_bytes())
                .ok_or_else(|| "Paimon ORC child retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(1)
                .ok_or_else(|| "Paimon ORC child subject audit overflowed".to_owned())?;
            retained.provider_paths = retained
                .provider_paths
                .checked_add(1)
                .ok_or_else(|| "Paimon ORC child path audit overflowed".to_owned())?;
        }
        for child in self.avro_children.values() {
            retained.retained_bytes = retained
                .retained_bytes
                .checked_add(child.subject.retained_bytes())
                .ok_or_else(|| "Paimon Avro child retained-byte audit overflowed".to_owned())?;
            retained.witnessed_subjects = retained
                .witnessed_subjects
                .checked_add(1)
                .ok_or_else(|| "Paimon Avro child subject audit overflowed".to_owned())?;
            retained.provider_paths = retained
                .provider_paths
                .checked_add(1)
                .ok_or_else(|| "Paimon Avro child path audit overflowed".to_owned())?;
        }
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
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: DeltaResourceVector::default(),
            hudi_resources: HudiResourceVector::default(),
        })
    }
}

/// The seam between formats sits here, not at structure (ADR-0026). Everything
/// above this type — open, close, Revision validation, paging, the preview
/// envelope, containment — is shared; everything below it stays format-native.
#[derive(Clone)]
enum InspectionSession {
    Parquet(Box<ParquetSession>),
    Orc(Arc<OrcSession>),
    Avro(Arc<AvroSession>),
    Csv(Arc<CsvSession>),
    Paimon(Arc<PaimonInspectionSession>),
    Iceberg(Arc<IcebergInspectionSession>),
    Delta(Arc<DeltaInspectionSession>),
    Hudi(Arc<HudiInspectionSession>),
}

impl InspectionSession {
    fn overview(&self) -> FileOverview {
        match self {
            Self::Parquet(session) => session.overview.clone(),
            Self::Orc(session) => FileOverview::OrcFile {
                overview: Box::new(session.overview.clone()),
                source_access: session
                    .source
                    .source_access(session.overview.source_revision.clone()),
                remote_read_summary: session.source.open_summary(),
            },
            Self::Avro(session) => FileOverview::AvroFile {
                overview: Box::new(session.overview.clone()),
                source_access: session
                    .source
                    .source_access(session.overview.source_revision.clone()),
                remote_read_summary: session.source.open_summary(),
            },
            Self::Csv(session) => FileOverview::CsvFile {
                overview: Box::new(session.overview.clone()),
                source_access: session
                    .source
                    .source_access(session.overview.source_revision.clone()),
                remote_read_summary: session.source.open_summary(),
            },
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
            Self::Iceberg(session) => FileOverview::IcebergTable {
                overview: Box::new(session.overview.clone()),
                source_access: match &session.source {
                    IcebergSessionSource::Local { .. } => SourceAccess::Local,
                    IcebergSessionSource::Remote { closure, .. } => SourceAccess::Remote {
                        access: closure
                            .source_access_projection(session.overview.source_revision.clone())
                            .expect("published remote Iceberg Session retains a closure"),
                    },
                },
                remote_read_summary: match &session.source {
                    IcebergSessionSource::Local { .. } => None,
                    IcebergSessionSource::Remote { open_summary, .. } => {
                        Some(open_summary.as_ref().clone())
                    }
                },
            },
            Self::Delta(session) => FileOverview::DeltaTable {
                overview: Box::new(session.overview.clone()),
                source_access: match &session.source {
                    DeltaSessionSource::Local { .. } => SourceAccess::Local,
                    DeltaSessionSource::Remote { closure, .. } => SourceAccess::Remote {
                        access: closure
                            .source_access_projection(session.overview.source_revision.clone())
                            .expect("published remote Delta Session retains a closure"),
                    },
                },
                remote_read_summary: match &session.source {
                    DeltaSessionSource::Local { .. } => None,
                    DeltaSessionSource::Remote { open_summary, .. } => {
                        Some(open_summary.as_ref().clone())
                    }
                },
            },
            Self::Hudi(session) => FileOverview::HudiTable {
                overview: Box::new(session.overview.clone()),
                source_access: match &session.source {
                    HudiSessionSource::Local { .. } => SourceAccess::Local,
                    HudiSessionSource::Remote { closure, .. } => SourceAccess::Remote {
                        access: closure
                            .source_access_projection(session.overview.source_revision.clone())
                            .expect("published remote Hudi Session retains a closure"),
                    },
                },
                remote_read_summary: match &session.source {
                    HudiSessionSource::Local { .. } => None,
                    HudiSessionSource::Remote { open_summary, .. } => {
                        Some(open_summary.as_ref().clone())
                    }
                },
            },
        }
    }

    fn session_id(&self) -> &str {
        match self {
            Self::Parquet(session) => session.overview.session_id(),
            Self::Orc(session) => &session.overview.session_id,
            Self::Avro(session) => &session.overview.session_id,
            Self::Csv(session) => &session.overview.session_id,
            Self::Paimon(session) => &session.format.overview().session_id,
            Self::Iceberg(session) => &session.overview.session_id,
            Self::Delta(session) => &session.overview.session_id,
            Self::Hudi(session) => &session.overview.session_id,
        }
    }

    fn cancel_remote_reads(&self) {
        match self {
            Self::Parquet(session) => {
                if let ParquetSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
            Self::Orc(session) => session.source.cancel(),
            Self::Avro(session) => session.source.cancel(),
            Self::Csv(session) => session.source.cancel(),
            Self::Paimon(session) => {
                if let PaimonSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
            Self::Iceberg(session) => {
                if let IcebergSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
            Self::Delta(session) => {
                if let DeltaSessionSource::Remote { cancellation, .. } = &session.source {
                    cancellation.cancel();
                }
            }
            Self::Hudi(session) => {
                if let HudiSessionSource::Remote { cancellation, .. } = &session.source {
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
            (Self::Orc(_), _) => {
                Err("This session is an ORC file, so it has no Parquet structure".to_string())
            }
            (Self::Avro(_), _) => {
                Err("This session is an Avro file, so it has no Parquet structure".to_string())
            }
            (Self::Csv(_), _) => {
                Err("This session is a CSV file, so it has no Parquet structure".to_string())
            }
            (Self::Parquet(_), Some(_)) => Err(
                "This session is a single Parquet file, so it has no addressable file references"
                    .to_string(),
            ),
            (Self::Paimon(session), Some(reference)) => session.format.parquet_subject(reference),
            (Self::Paimon(_), None) => Err(
                "This session is a Paimon table, so Parquet structure needs the data file to read"
                    .to_string(),
            ),
            (Self::Iceberg(session), Some(reference)) => session
                .parquet_children
                .get(reference)
                .map(|child| child.subject.clone())
                .ok_or_else(|| {
                    "That File Reference is not a retained Parquet child of this Iceberg Session"
                        .to_owned()
                }),
            (Self::Iceberg(_), None) => Err(
                "This session is an Iceberg table, so Parquet structure needs the member file to read"
                    .to_owned(),
            ),
            (Self::Delta(session), Some(reference)) => session.parquet_subject(reference),
            (Self::Delta(_), None) => Err(
                "This session is a Delta table, so Parquet structure needs the member file to read"
                    .to_owned(),
            ),
            (Self::Hudi(session), Some(reference)) => session.parquet_subject(reference),
            (Self::Hudi(_), None) => Err(
                "This session is a Hudi table, so Parquet structure needs the active base file to read"
                    .to_owned(),
            ),
        }
    }

    /// The bounded Quick Look Account for one subject of this Session
    /// (ADR-0087).
    ///
    /// Dispatched on target kind like every other structure command, and
    /// answered as a pure projection of what Open already retained. A member
    /// reference routes through the same guarded Parquet resolution the
    /// structure commands use, so a table Session's admitted Parquet child
    /// draws the same picture a standalone file does and a foreign reference is
    /// rejected in one place. A member reference naming an ORC or Avro child
    /// therefore still reaches that resolution's own rejection: a nested
    /// format-native picture is a later phase, and inventing a second
    /// resolution here would be the drill-in containment written twice.
    fn quick_look_account(
        &self,
        file_reference: Option<&str>,
        request: &QuickLookRequest,
    ) -> CommandResult<QuickLookAccount> {
        match (self, file_reference) {
            (Self::Parquet(_), _) | (_, Some(_)) => {
                let subject = self.parquet_subject(file_reference)?;
                prisena_parquet::quick_look::quick_look_account(&subject, request)
            }
            (Self::Csv(_), None) => csv_quick_look_account(request),
            (Self::Orc(session), None) => {
                prisena_orc::quick_look::quick_look_account(&session.subject, request)
            }
            (Self::Avro(session), None) => {
                prisena_avro::quick_look::quick_look_account(&session.subject, request)
            }
            (Self::Paimon(session), None) => session.format.quick_look_account(request),
            (Self::Iceberg(session), None) => {
                prisena_iceberg::quick_look::quick_look_account(&session.format, request)
            }
            (Self::Delta(session), None) => session.format.quick_look_account(request),
            (Self::Hudi(session), None) => {
                prisena_hudi::quick_look::quick_look_account(&session.format, request)
            }
        }
    }
}

/// CSV is the one implemented target with no picture at all.
///
/// The `csv-standard-v1` contract declares rows and columns and no physical
/// layer beneath them, so there is nothing to cross — which is a shape of the
/// format and is stated as coverage, not as a failure. A subject beneath that
/// target never existed, so it is rejected rather than answered with the same
/// empty account; both states of detail answer the same account, because there
/// is nothing to fold and nothing more to load.
fn csv_quick_look_account(request: &QuickLookRequest) -> CommandResult<QuickLookAccount> {
    if !matches!(request.subject, QuickLookSubject::Target) {
        return Err(
            "This session is a CSV file, so it has no structural subject beneath its target"
                .to_owned(),
        );
    }
    Ok(QuickLookAccount::not_applicable(
        QuickLookSubject::Target,
        request.detail,
        "CSV declares no physical substructure".to_owned(),
    ))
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
    OrcFile {
        #[serde(flatten)]
        overview: Box<OrcFileOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
    AvroFile {
        #[serde(flatten)]
        overview: Box<AvroFileOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
    CsvFile {
        #[serde(flatten)]
        overview: Box<CsvFileOverview>,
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
    IcebergTable {
        #[serde(flatten)]
        overview: Box<IcebergFileOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
    DeltaTable {
        #[serde(flatten)]
        overview: Box<DeltaFileOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
    HudiTable {
        #[serde(flatten)]
        overview: Box<HudiFileOverview>,
        source_access: SourceAccess,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_read_summary: Option<RemoteReadSummary>,
    },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IcebergFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: prisena_iceberg::IcebergOverview,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: DeltaArenaRoot,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudiFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: HudiArenaRoot,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: OrcOverview,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: AvroOverview,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvFileOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub modified_at: String,
    #[serde(flatten)]
    pub format: CsvOverview,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvroDataPreview {
    offset: usize,
    limit: usize,
    total_rows: u64,
    columns: Vec<OrcPreviewColumn>,
    rows: Vec<Vec<Value>>,
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcPreviewColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    /// The family of `data_type`, classified from the Arrow type rather than
    /// from the label, so no presentation seam has to parse the label.
    type_family: DataTypeFamily,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcDataPreview {
    offset: usize,
    limit: usize,
    total_rows: u64,
    columns: Vec<OrcPreviewColumn>,
    rows: Vec<Vec<Value>>,
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrcStoredSample {
    stored_sample_base64: String,
    sampled_bytes: usize,
    sample_truncated: bool,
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
            Self::OrcFile { overview, .. } => &overview.session_id,
            Self::AvroFile { overview, .. } => &overview.session_id,
            Self::CsvFile { overview, .. } => &overview.session_id,
            Self::PaimonTable { overview, .. } => &overview.session_id,
            Self::IcebergTable { overview, .. } => &overview.session_id,
            Self::DeltaTable { overview, .. } => &overview.session_id,
            Self::HudiTable { overview, .. } => &overview.session_id,
        }
    }

    /// The canonical path this Session opened.
    pub fn source_path(&self) -> &str {
        match self {
            Self::ParquetFile { overview, .. } => &overview.source_path,
            Self::OrcFile { overview, .. } => &overview.source_path,
            Self::AvroFile { overview, .. } => &overview.source_path,
            Self::CsvFile { overview, .. } => &overview.source_path,
            Self::PaimonTable { overview, .. } => &overview.source_path,
            Self::IcebergTable { overview, .. } => &overview.source_path,
            Self::DeltaTable { overview, .. } => &overview.source_path,
            Self::HudiTable { overview, .. } => &overview.source_path,
        }
    }

    pub fn source_revision(&self) -> &str {
        match self {
            Self::ParquetFile { overview, .. } => &overview.source_revision,
            Self::OrcFile { overview, .. } => &overview.source_revision,
            Self::AvroFile { overview, .. } => &overview.source_revision,
            Self::CsvFile { overview, .. } => &overview.source_revision,
            Self::PaimonTable { overview, .. } => &overview.source_revision,
            Self::IcebergTable { overview, .. } => &overview.source_revision,
            Self::DeltaTable { overview, .. } => &overview.source_revision,
            Self::HudiTable { overview, .. } => &overview.source_revision,
        }
    }

    pub fn source_access(&self) -> &SourceAccess {
        match self {
            Self::ParquetFile { source_access, .. }
            | Self::OrcFile { source_access, .. }
            | Self::AvroFile { source_access, .. }
            | Self::CsvFile { source_access, .. }
            | Self::PaimonTable { source_access, .. } => source_access,
            Self::IcebergTable { source_access, .. } => source_access,
            Self::DeltaTable { source_access, .. } => source_access,
            Self::HudiTable { source_access, .. } => source_access,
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
    OrcFile {
        source_name: String,
        source_revision: String,
        source_access: SourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    AvroFile {
        source_name: String,
        source_revision: String,
        source_access: SourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    CsvFile {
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
    #[serde(rename_all = "camelCase")]
    IcebergTable {
        source_name: String,
        source_revision: String,
        metadata_sha256: String,
        reference: String,
        snapshot_id: String,
        sequence_number: String,
        schema_id: i32,
        source_access: SourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    DeltaTable {
        source_name: String,
        source_revision: String,
        version: String,
        log_fingerprint: String,
        table_id: String,
        source_access: SourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    HudiTable {
        source_name: String,
        source_revision: String,
        requested_time: String,
        completion_time: Option<String>,
        action: String,
        table_type: String,
        table_version: String,
        timeline_layout_version: String,
        closure_sha256: String,
        provider_revision: String,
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatLiveReadResult<T> {
    #[serde(flatten)]
    evidence: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_read_summary: Option<RemoteReadSummary>,
}

impl<T> FormatLiveReadResult<T> {
    fn local(evidence: T) -> Self {
        Self {
            evidence,
            remote_read_summary: None,
        }
    }

    fn remote(evidence: T, summary: RemoteReadSummary) -> Self {
        Self {
            evidence,
            remote_read_summary: Some(summary),
        }
    }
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

/// Open one already-authorized local ORC file as a new immutable Inspection
/// Session. The leaf captures format-native metadata; the kernel owns path,
/// Revision, admission, publication, and later live-read validation.
pub async fn open_orc_file(state: &Workbench, path: PathBuf) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_orc_file_with_request(state, path, open_request_id).await
}

pub async fn open_orc_file_with_request(
    state: &Workbench,
    path: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_orc_session(path, session_number, &attempt.policy, &attempt.runtime).await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Orc(Arc::new(session)),
            PublicationAudit::parquet(audit),
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

pub async fn open_avro_file(state: &Workbench, path: PathBuf) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_avro_file_with_request(state, path, open_request_id).await
}

pub async fn open_avro_file_with_request(
    state: &Workbench,
    path: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_avro_session(path, session_number, &attempt.policy, &attempt.runtime).await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Avro(Arc::new(session)),
            PublicationAudit::parquet(audit),
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

pub async fn open_csv_file(state: &Workbench, path: PathBuf) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_csv_file_with_request(state, path, open_request_id).await
}

pub async fn open_csv_file_with_request(
    state: &Workbench,
    path: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_csv_session(path, session_number, &attempt.policy, &attempt.runtime).await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Csv(Arc::new(session)),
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

#[cfg(test)]
pub(crate) async fn open_remote_hudi_table_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    table_relative_prefix: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_hudi_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) = stage_remote_hudi_session_with_typed_error(RemoteHudiStageRequest {
            scope,
            table_relative_prefix,
            session_number,
            policy: &attempt.policy,
            runtime: &attempt.runtime,
            cancellation: attempt.remote_cancellation.clone(),
            remote_progress: &attempt.remote_progress,
            error_scope: "pending-hudi-open".to_owned(),
        })
        .await
        .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Hudi(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_remote_delta_table_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    table_relative_prefix: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_delta_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_remote_delta_session_with_typed_error(RemoteDeltaStageRequest {
                scope,
                table_relative_prefix,
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "pending-delta-open".to_owned(),
            })
            .await
            .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Delta(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_remote_iceberg_table_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    metadata_relative_key: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_iceberg_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_remote_iceberg_session_with_typed_error(RemoteIcebergStageRequest {
                scope,
                metadata_relative_key,
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "pending-iceberg-open".to_owned(),
            })
            .await
            .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Iceberg(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_latest_remote_iceberg_with_scope(
    state: &Workbench,
    session_id: &str,
    fresh_scope: S3ObjectScope,
) -> CommandResult<FileOverview> {
    let source = inspection_session(state, session_id).await?;
    let InspectionSession::Iceberg(source) = source else {
        return Err("Session is not Iceberg".to_owned());
    };
    let IcebergSessionSource::Remote {
        metadata_relative_key,
        closure,
        ..
    } = &source.source
    else {
        return Err("Iceberg Session is not remote".to_owned());
    };
    if !closure.scope().same_binding(&fresh_scope) {
        return Err("Fresh Iceberg scope does not match retained binding".to_owned());
    }
    let policy = state.open_budget_policy().await;
    let attempt =
        begin_iceberg_open_attempt(state, next_internal_open_request_id(state), policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (opened, audit) =
            stage_remote_iceberg_session_with_typed_error(RemoteIcebergStageRequest {
                scope: fresh_scope,
                metadata_relative_key: metadata_relative_key.clone(),
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: session_id.to_owned(),
            })
            .await
            .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Iceberg(Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_latest_remote_hudi_with_scope(
    state: &Workbench,
    session_id: &str,
    fresh_scope: S3ObjectScope,
) -> CommandResult<FileOverview> {
    let source = inspection_session(state, session_id).await?;
    let InspectionSession::Hudi(source) = source else {
        return Err("Session is not Hudi".to_owned());
    };
    let HudiSessionSource::Remote {
        table_relative_prefix,
        closure,
        ..
    } = &source.source
    else {
        return Err("Hudi Session is not remote".to_owned());
    };
    if !closure.scope().same_binding(&fresh_scope) {
        return Err("Fresh Hudi scope does not match retained binding".to_owned());
    }
    let policy = state.open_budget_policy().await;
    let attempt =
        begin_hudi_open_attempt(state, next_internal_open_request_id(state), policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (opened, audit) = stage_remote_hudi_session_with_typed_error(RemoteHudiStageRequest {
            scope: fresh_scope,
            table_relative_prefix: table_relative_prefix.clone(),
            session_number,
            policy: &attempt.policy,
            runtime: &attempt.runtime,
            cancellation: attempt.remote_cancellation.clone(),
            remote_progress: &attempt.remote_progress,
            error_scope: session_id.to_owned(),
        })
        .await
        .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Hudi(Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_latest_remote_delta_with_scope(
    state: &Workbench,
    session_id: &str,
    fresh_scope: S3ObjectScope,
) -> CommandResult<FileOverview> {
    let source = inspection_session(state, session_id).await?;
    let InspectionSession::Delta(source) = source else {
        return Err("Session is not Delta".to_owned());
    };
    let DeltaSessionSource::Remote {
        table_relative_prefix,
        closure,
        ..
    } = &source.source
    else {
        return Err("Delta Session is not remote".to_owned());
    };
    if !closure.scope().same_binding(&fresh_scope) {
        return Err("Fresh Delta scope does not match retained binding".to_owned());
    }
    let policy = state.open_budget_policy().await;
    let attempt =
        begin_delta_open_attempt(state, next_internal_open_request_id(state), policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (opened, audit) =
            stage_remote_delta_session_with_typed_error(RemoteDeltaStageRequest {
                scope: fresh_scope,
                table_relative_prefix: table_relative_prefix.clone(),
                session_number,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: session_id.to_owned(),
            })
            .await
            .map_err(|error| error.to_string())?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Delta(Arc::new(opened)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

#[cfg(test)]
pub(crate) async fn open_remote_format_file_with_scope(
    state: &Workbench,
    scope: S3ObjectScope,
    relative_key: String,
    format: RemoteStandaloneFormat,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    let policy = state.open_budget_policy().await;
    let attempt = begin_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) =
            stage_remote_format_session_with_typed_error(RemoteFormatStageRequest {
                scope,
                relative_key,
                session_number,
                format,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "pending-open".to_owned(),
            })
            .await
            .map_err(|error| error.to_string())?;
        publish_open(state, &attempt, session, PublicationAudit::parquet(audit)).await
    }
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
            InspectionSession::Paimon(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;

    settle_open_result(state, &attempt, result).await
}

/// Open one explicitly selected Iceberg metadata JSON under one separately
/// user-authorized local root. This function never enumerates the metadata
/// directory and never guesses which metadata revision is latest.
pub async fn open_iceberg_metadata_json(
    state: &Workbench,
    authorized_root: PathBuf,
    metadata_json: PathBuf,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_iceberg_metadata_json_with_request(state, authorized_root, metadata_json, open_request_id)
        .await
}

pub async fn open_iceberg_metadata_json_with_request(
    state: &Workbench,
    authorized_root: PathBuf,
    metadata_json: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_iceberg_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) = stage_iceberg_session(
            authorized_root,
            metadata_json,
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Iceberg(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

/// Open one native-picker or Workspace-authorized local Delta table directory.
pub async fn open_delta_table_directory(
    state: &Workbench,
    table_root: PathBuf,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_delta_table_directory_with_request(state, table_root, open_request_id).await
}

pub async fn open_delta_table_directory_with_request(
    state: &Workbench,
    table_root: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_delta_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) = stage_delta_session(
            table_root,
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Delta(Arc::new(session)),
            audit,
        )
        .await
    }
    .await;
    settle_open_result(state, &attempt, result).await
}

/// Open one native-picker or Workspace-authorized local Hudi table directory.
pub async fn open_hudi_table_directory(
    state: &Workbench,
    table_root: PathBuf,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_hudi_table_directory_with_request(state, table_root, open_request_id).await
}

pub async fn open_hudi_table_directory_with_request(
    state: &Workbench,
    table_root: PathBuf,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let policy = state.open_budget_policy().await;
    let attempt = begin_hudi_open_attempt(state, open_request_id, policy).await?;
    let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) = stage_hudi_session(
            table_root,
            session_number,
            &attempt.policy,
            &attempt.runtime,
        )
        .await?;
        publish_open(
            state,
            &attempt,
            InspectionSession::Hudi(Arc::new(session)),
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
    let attempt = match &source {
        InspectionSession::Iceberg(_) => {
            begin_iceberg_open_attempt(state, open_request_id, policy).await?
        }
        InspectionSession::Delta(_) => {
            begin_delta_open_attempt(state, open_request_id, policy).await?
        }
        InspectionSession::Hudi(_) => {
            begin_hudi_open_attempt(state, open_request_id, policy).await?
        }
        _ => begin_open_attempt(state, open_request_id, policy).await?,
    };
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
            InspectionSession::Orc(session) => {
                let (reloaded, audit) = stage_orc_session(
                    session.source.local_path()?,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (
                    InspectionSession::Orc(Arc::new(reloaded)),
                    PublicationAudit::parquet(audit),
                )
            }
            InspectionSession::Avro(session) => {
                let (reloaded, audit) = stage_avro_session(
                    session.source.local_path()?,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (
                    InspectionSession::Avro(Arc::new(reloaded)),
                    PublicationAudit::parquet(audit),
                )
            }
            InspectionSession::Csv(session) => {
                let (reloaded, audit) = stage_csv_session(
                    session.source.local_path()?,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (
                    InspectionSession::Csv(Arc::new(reloaded)),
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
                (InspectionSession::Paimon(Arc::new(opened)), audit)
            }
            InspectionSession::Iceberg(session) => {
                // The exact same metadata JSON is selected again. No sibling
                // metadata file is listed or adopted by Open Latest.
                let (authorized_root, metadata_json, _) = session.source.local_source()?;
                let (opened, audit) = stage_iceberg_session(
                    authorized_root,
                    metadata_json,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (InspectionSession::Iceberg(Arc::new(opened)), audit)
            }
            InspectionSession::Delta(session) => {
                let (opened, audit) = stage_delta_session(
                    session.source.local_root()?,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (InspectionSession::Delta(Arc::new(opened)), audit)
            }
            InspectionSession::Hudi(session) => {
                let (opened, audit) = stage_hudi_session(
                    session.source.local_root()?,
                    session_number,
                    &attempt.policy,
                    &attempt.runtime,
                )
                .await?;
                (InspectionSession::Hudi(Arc::new(opened)), audit)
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
        InspectionSession::Orc(session) => session.source.reacquire_intent(),
        InspectionSession::Avro(session) => session.source.reacquire_intent(),
        InspectionSession::Csv(session) => session.source.reacquire_intent(),
        InspectionSession::Paimon(session) => match &session.source {
            PaimonSessionSource::Remote { closure, .. } => {
                Some(closure.scope().session_reacquire_intent())
            }
            PaimonSessionSource::Local => None,
        },
        InspectionSession::Iceberg(session) => session.source.reacquire_intent(),
        InspectionSession::Delta(session) => session.source.reacquire_intent(),
        InspectionSession::Hudi(session) => session.source.reacquire_intent(),
    })
}

pub async fn remote_hudi_query_access_intent(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<Option<SessionAccessIntent>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Hudi(session) => Ok(session.source.reacquire_intent()),
        _ => Ok(None),
    }
}

pub async fn remote_iceberg_query_access_intent(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<Option<SessionAccessIntent>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Iceberg(session) => Ok(session.source.reacquire_intent()),
        _ => Ok(None),
    }
}

pub async fn remote_delta_query_access_intent(
    state: &Workbench,
    session_id: &str,
) -> CommandResult<Option<SessionAccessIntent>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Delta(session) => Ok(session.source.reacquire_intent()),
        _ => Ok(None),
    }
}

/// Reopens one remote Parquet Session's exact source through a newly
/// reacquired credential Generation. The fresh lease must still project the
/// retained Session's Connection Revision and Mounted Root binding; mutable
/// current Mount state is never consulted or adopted.
enum RemoteLatestSource {
    Parquet {
        scope: S3ObjectScope,
        relative_key: String,
    },
    Paimon {
        scope: S3ObjectScope,
        table_relative_prefix: String,
    },
    Hudi {
        scope: S3ObjectScope,
        table_relative_prefix: String,
    },
    Iceberg {
        scope: S3ObjectScope,
        metadata_relative_key: String,
    },
    Delta {
        scope: S3ObjectScope,
        table_relative_prefix: String,
    },
    Format {
        scope: S3ObjectScope,
        relative_key: String,
        format: RemoteStandaloneFormat,
    },
}

fn remote_latest_format_source(
    source: FormatFileSessionSource,
    format: RemoteStandaloneFormat,
    operation: RemoteSessionOperation,
    error_scope: &str,
) -> Result<RemoteLatestSource, SessionCommandError> {
    match source {
        FormatFileSessionSource::Remote {
            scope,
            relative_key,
            ..
        } => Ok(RemoteLatestSource::Format {
            scope,
            relative_key,
            format,
        }),
        FormatFileSessionSource::Local { .. } => Err(remote_operation_error(
            operation,
            error_scope.to_owned(),
            RemoteOperationErrorCode::InvalidScope,
            None,
        )),
    }
}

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
        InspectionSession::Iceberg(session) => match &session.source {
            IcebergSessionSource::Remote {
                metadata_relative_key,
                closure,
                ..
            } => RemoteLatestSource::Iceberg {
                scope: closure.scope(),
                metadata_relative_key: metadata_relative_key.clone(),
            },
            IcebergSessionSource::Local { .. } => {
                return Err(remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        },
        InspectionSession::Delta(session) => match &session.source {
            DeltaSessionSource::Remote {
                table_relative_prefix,
                closure,
                ..
            } => RemoteLatestSource::Delta {
                scope: closure.scope(),
                table_relative_prefix: table_relative_prefix.clone(),
            },
            DeltaSessionSource::Local { .. } => {
                return Err(remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        },
        InspectionSession::Hudi(session) => match &session.source {
            HudiSessionSource::Remote {
                table_relative_prefix,
                closure,
                ..
            } => RemoteLatestSource::Hudi {
                scope: closure.scope(),
                table_relative_prefix: table_relative_prefix.clone(),
            },
            HudiSessionSource::Local { .. } => {
                return Err(remote_operation_error(
                    operation,
                    error_scope,
                    RemoteOperationErrorCode::InvalidScope,
                    None,
                ));
            }
        },
        InspectionSession::Orc(session) => remote_latest_format_source(
            session.source.clone(),
            RemoteStandaloneFormat::Orc,
            operation,
            &error_scope,
        )?,
        InspectionSession::Avro(session) => remote_latest_format_source(
            session.source.clone(),
            RemoteStandaloneFormat::Avro,
            operation,
            &error_scope,
        )?,
        InspectionSession::Csv(session) => remote_latest_format_source(
            session.source.clone(),
            RemoteStandaloneFormat::Csv,
            operation,
            &error_scope,
        )?,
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
        RemoteLatestSource::Parquet { scope, .. }
        | RemoteLatestSource::Paimon { scope, .. }
        | RemoteLatestSource::Hudi { scope, .. }
        | RemoteLatestSource::Iceberg { scope, .. }
        | RemoteLatestSource::Delta { scope, .. }
        | RemoteLatestSource::Format { scope, .. } => scope,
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
    let attempt = if matches!(&retained, RemoteLatestSource::Hudi { .. }) {
        begin_hudi_open_attempt(state, request_id, policy)
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?
    } else if matches!(&retained, RemoteLatestSource::Iceberg { .. }) {
        begin_iceberg_open_attempt(state, request_id, policy)
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?
    } else if matches!(&retained, RemoteLatestSource::Delta { .. }) {
        begin_delta_open_attempt(state, request_id, policy)
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?
    } else {
        begin_open_attempt(state, request_id, policy)
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?
    };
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
            RemoteLatestSource::Hudi {
                table_relative_prefix,
                ..
            } => {
                let (opened, audit) =
                    stage_remote_hudi_session_with_typed_error(RemoteHudiStageRequest {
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
                (InspectionSession::Hudi(Arc::new(opened)), audit)
            }
            RemoteLatestSource::Iceberg {
                metadata_relative_key,
                ..
            } => {
                let (opened, audit) =
                    stage_remote_iceberg_session_with_typed_error(RemoteIcebergStageRequest {
                        scope: fresh_scope,
                        metadata_relative_key,
                        session_number,
                        policy: &attempt.policy,
                        runtime: &attempt.runtime,
                        cancellation: attempt.remote_cancellation.clone(),
                        remote_progress: &attempt.remote_progress,
                        error_scope: error_scope.clone(),
                    })
                    .await?;
                (InspectionSession::Iceberg(Arc::new(opened)), audit)
            }
            RemoteLatestSource::Delta {
                table_relative_prefix,
                ..
            } => {
                let (opened, audit) =
                    stage_remote_delta_session_with_typed_error(RemoteDeltaStageRequest {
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
                (InspectionSession::Delta(Arc::new(opened)), audit)
            }
            RemoteLatestSource::Format {
                relative_key,
                format,
                ..
            } => {
                let (opened, audit) =
                    stage_remote_format_session_with_typed_error(RemoteFormatStageRequest {
                        scope: fresh_scope,
                        relative_key,
                        session_number,
                        format,
                        policy: &attempt.policy,
                        runtime: &attempt.runtime,
                        cancellation: attempt.remote_cancellation.clone(),
                        remote_progress: &attempt.remote_progress,
                        error_scope: error_scope.clone(),
                    })
                    .await?;
                (opened, PublicationAudit::parquet(audit))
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
    remote_reacquisition_error(RemoteSessionOperation::Open, session_id, error)
}

pub fn remote_query_reacquisition_error(
    session_id: String,
    error: ConnectionAuthorityError,
) -> SessionCommandError {
    remote_reacquisition_error(RemoteSessionOperation::Query, session_id, error)
}

fn remote_reacquisition_error(
    operation: RemoteSessionOperation,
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
    remote_operation_error(operation, session_id, code, None)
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

pub async fn get_orc_schema(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcSchemaNode>> {
    Ok(orc_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .schema_page(offset, limit))
}

/// The decoder's own file-level reading for one already-staged ORC subject.
///
/// A Paimon data file is not an Inspection Target, so nothing had ever asked a
/// child session for its overview and the level between a file's Manifest
/// evidence and its Stripe listing had no page. The reading was never missing:
/// every external ORC file is staged whole at table open (`stage_orc_session`)
/// and admitted against the physical structure policy before the Session
/// exists, so this hands back what has been in hand since — it decodes nothing
/// and reads no bytes.
pub async fn get_orc_file_overview(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<OrcOverview> {
    Ok(orc_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .overview()
        .clone())
}

pub async fn get_orc_stripes(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcStripeEvidence>> {
    Ok(orc_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .stripes_page(offset, limit))
}

pub async fn get_orc_stripe_columns(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcColumnEvidence>> {
    Ok(orc_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .columns_page(stripe_ordinal, offset, limit))
}

pub async fn get_orc_streams(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    column_id: Option<u32>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcStreamEvidence>> {
    Ok(orc_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .streams_page(stripe_ordinal, column_id, offset, limit))
}

pub async fn introspect_orc_stream_detail(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcStreamDetail>> {
    let target = orc_target(state, &session_id, file_reference.as_deref()).await?;
    target.validate_live()?;
    let session = &target.session;
    let runtime = CaptureRuntime::new("orc-stream-detail-v1", session.query_limits.clone())
        .map_err(|error| error.to_string())?;
    let request = OrcStreamDetailRequest {
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    };
    let result = match &session.source {
        FormatFileSessionSource::Local { path, .. } => {
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|error| format!("Could not open bound ORC Stream source: {error}"))?;
            FormatLiveReadResult::local(
                introspect_orc_stream(
                    &session.subject,
                    LocalOrcInput::new(file),
                    request,
                    session.open_policy,
                    &runtime,
                )
                .await?,
            )
        }
        FormatFileSessionSource::Remote {
            object,
            cancellation,
            live_read_failure,
            ..
        } => {
            let operation = object
                .begin_read_with_cancellation(RemoteReadPurpose::LiveRead, cancellation.clone());
            let detail = introspect_orc_stream(
                &session.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                request,
                session.open_policy,
                &runtime,
            )
            .await
            .inspect_err(|_| {
                if let Some(code) = operation.last_error_code() {
                    apply_remote_format_failure(live_read_failure, code);
                }
            })?;
            operation
                .validate_current_revision(object)
                .await
                .map_err(|error| {
                    apply_remote_format_failure(live_read_failure, error.code());
                    error.to_string()
                })?;
            FormatLiveReadResult::remote(detail, operation.successful_summary())
        }
    };
    target.validate_live()?;
    Ok(result)
}

pub async fn get_orc_row_index_entries(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcPage<prisena_orc::OrcRowIndexEntryEvidence>>> {
    let detail = introspect_orc_stream_detail(
        state,
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    )
    .await?;
    Ok(FormatLiveReadResult {
        evidence: detail.evidence.row_index_entries,
        remote_read_summary: detail.remote_read_summary,
    })
}

pub async fn get_orc_bloom_entries(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcPage<prisena_orc::OrcBloomEntryEvidence>>> {
    let detail = introspect_orc_stream_detail(
        state,
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    )
    .await?;
    Ok(FormatLiveReadResult {
        evidence: detail.evidence.bloom_entries,
        remote_read_summary: detail.remote_read_summary,
    })
}

pub async fn get_orc_retained_value(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
) -> CommandResult<FormatLiveReadResult<OrcStoredSample>> {
    let detail = introspect_orc_stream_detail(
        state,
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        0,
        1,
    )
    .await?;
    Ok(FormatLiveReadResult {
        evidence: OrcStoredSample {
            stored_sample_base64: detail.evidence.stored_sample_base64,
            sampled_bytes: detail.evidence.sampled_bytes,
            sample_truncated: detail.evidence.sample_truncated,
        },
        remote_read_summary: detail.remote_read_summary,
    })
}

pub async fn preview_orc_data(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcDataPreview>> {
    let target = orc_target(state, &session_id, file_reference.as_deref()).await?;
    target.validate_live()?;
    let session = &target.session;
    let total_rows = session.subject.overview().rows;
    let total = usize::try_from(total_rows).unwrap_or(usize::MAX);
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let runtime = CaptureRuntime::new("orc-preview-v1", session.query_limits.clone())
        .map_err(|error| error.to_string())?;
    let preview = match &session.source {
        FormatFileSessionSource::Local { path, .. } => {
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|error| format!("Could not open bound ORC Preview source: {error}"))?;
            FormatLiveReadResult::local(
                preview_orc_input(
                    &session.subject,
                    LocalOrcInput::new(file),
                    runtime,
                    start,
                    end,
                    effective_limit,
                    total_rows,
                )
                .await?,
            )
        }
        FormatFileSessionSource::Remote {
            object,
            cancellation,
            live_read_failure,
            ..
        } => {
            let operation = object
                .begin_read_with_cancellation(RemoteReadPurpose::LiveRead, cancellation.clone());
            let preview = preview_orc_input(
                &session.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                runtime,
                start,
                end,
                effective_limit,
                total_rows,
            )
            .await
            .inspect_err(|_| {
                if let Some(code) = operation.last_error_code() {
                    apply_remote_format_failure(live_read_failure, code);
                }
            })?;
            operation
                .validate_current_revision(object)
                .await
                .map_err(|error| {
                    apply_remote_format_failure(live_read_failure, error.code());
                    error.to_string()
                })?;
            FormatLiveReadResult::remote(preview, operation.successful_summary())
        }
    };
    target.validate_live()?;
    Ok(preview)
}

async fn preview_orc_input<I: prisena_orc::OrcInput + 'static>(
    subject: &OrcSubject,
    input: I,
    runtime: CaptureRuntime,
    start: usize,
    end: usize,
    effective_limit: usize,
    total_rows: u64,
) -> CommandResult<OrcDataPreview> {
    let mut reader = checked_arrow_reader(subject, input, runtime).await?;
    let columns = reader
        .schema()
        .fields()
        .iter()
        .map(|field| OrcPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    let mut absolute = 0_usize;
    'batches: while let Some(batch) = reader.next().await {
        let batch = batch.map_err(|error| error.to_string())?;
        for row_index in 0..batch.num_rows() {
            if absolute >= end {
                break 'batches;
            }
            if absolute >= start {
                let row = batch
                    .columns()
                    .iter()
                    .map(|column| {
                        if column.is_null(row_index) {
                            Ok(Value::Null)
                        } else {
                            array_value_to_string(column.as_ref(), row_index)
                                .map(|value| Value::String(truncate_chars(value, 512)))
                                .map_err(|error| {
                                    format!("Could not format ORC Preview value: {error}")
                                })
                        }
                    })
                    .collect::<CommandResult<Vec<_>>>()?;
                rows.push(row);
            }
            absolute = absolute.saturating_add(1);
        }
    }
    Ok(OrcDataPreview {
        offset: start,
        limit: effective_limit,
        total_rows,
        columns,
        rows,
        warnings: Vec::new(),
    })
}

pub async fn get_avro_header(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<AvroHeaderEvidence> {
    Ok(avro_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .header())
}

pub async fn get_avro_schema(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<AvroPage<AvroSchemaNode>> {
    Ok(avro_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .schema_page(offset, limit))
}

/// The Avro half of `get_orc_file_overview`, on the same terms: every external
/// Avro file is staged at table open, so its Header and Block totals are held
/// rather than read here.
pub async fn get_avro_file_overview(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<AvroOverview> {
    Ok(avro_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .overview()
        .clone())
}

pub async fn get_avro_blocks(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<AvroPage<AvroBlockEvidence>> {
    Ok(avro_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .blocks_page(offset, limit))
}

pub async fn get_avro_retained_value(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<String> {
    Ok(avro_target(state, &session_id, file_reference.as_deref())
        .await?
        .session
        .subject
        .writer_schema_json()
        .to_owned())
}

pub async fn introspect_avro_block(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    block_ordinal: usize,
) -> CommandResult<FormatLiveReadResult<AvroBlockDetail>> {
    let target = avro_target(state, &session_id, file_reference.as_deref()).await?;
    target.validate_live()?;
    let session = &target.session;
    let runtime = CaptureRuntime::new("avro-block-detail-v1", session.query_limits.clone())
        .map_err(|error| error.to_string())?;
    let detail = match &session.source {
        FormatFileSessionSource::Local { path, .. } => {
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|error| format!("Could not open bound Avro Block source: {error}"))?;
            FormatLiveReadResult::local(
                read_avro_block_detail(
                    &session.subject,
                    LocalAvroInput::new(file),
                    block_ordinal,
                    &runtime,
                )
                .await?,
            )
        }
        FormatFileSessionSource::Remote {
            object,
            cancellation,
            live_read_failure,
            ..
        } => {
            let operation = object
                .begin_read_with_cancellation(RemoteReadPurpose::LiveRead, cancellation.clone());
            let detail = read_avro_block_detail(
                &session.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                block_ordinal,
                &runtime,
            )
            .await
            .inspect_err(|_| {
                if let Some(code) = operation.last_error_code() {
                    apply_remote_format_failure(live_read_failure, code);
                }
            })?;
            operation
                .validate_current_revision(object)
                .await
                .map_err(|error| {
                    apply_remote_format_failure(live_read_failure, error.code());
                    error.to_string()
                })?;
            FormatLiveReadResult::remote(detail, operation.successful_summary())
        }
    };
    target.validate_live()?;
    Ok(detail)
}

pub async fn preview_avro_data(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<AvroDataPreview>> {
    let target = avro_target(state, &session_id, file_reference.as_deref()).await?;
    target.validate_live()?;
    let session = &target.session;
    let total_rows = session.subject.overview().object_count;
    let total = usize::try_from(total_rows).unwrap_or(usize::MAX);
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let policy = session.policy.clone();
    let source = session.source.clone();
    let preview_schema = Arc::clone(&session.schema);
    let preview = tokio::task::spawn_blocking(move || match source {
        FormatFileSessionSource::Local { path, .. } => {
            let reader = checked_avro_reader(&path, &policy)?;
            collect_avro_preview(
                reader,
                Arc::clone(&preview_schema),
                start,
                end,
                effective_limit,
                total_rows,
            )
            .map(|preview| (preview, None))
        }
        FormatFileSessionSource::Remote {
            object,
            cancellation,
            live_read_failure,
            ..
        } => {
            let operation =
                object.begin_read_with_cancellation(RemoteReadPurpose::LiveRead, cancellation);
            let handle = tokio::runtime::Handle::current();
            let reader = checked_avro_reader_from_bufread(
                RemoteBlockingReader::new(object.clone(), operation.clone(), handle.clone()),
                &policy,
            )?;
            let preview = collect_avro_preview(
                reader,
                Arc::clone(&preview_schema),
                start,
                end,
                effective_limit,
                total_rows,
            )?;
            handle
                .block_on(operation.validate_current_revision(&object))
                .map_err(|error| {
                    apply_remote_format_failure(&live_read_failure, error.code());
                    error.to_string()
                })?;
            Ok((preview, Some(operation.successful_summary())))
        }
    })
    .await
    .map_err(|error| format!("Avro Preview worker failed: {error}"))??;
    target.validate_live()?;
    Ok(FormatLiveReadResult {
        evidence: preview.0,
        remote_read_summary: preview.1,
    })
}

fn collect_avro_preview<I>(
    reader: I,
    schema_ref: SchemaRef,
    start: usize,
    end: usize,
    effective_limit: usize,
    total_rows: u64,
) -> CommandResult<AvroDataPreview>
where
    I: Iterator<
        Item = Result<
            datafusion::arrow::record_batch::RecordBatch,
            datafusion::arrow::error::ArrowError,
        >,
    >,
{
    let columns = schema_ref
        .fields()
        .iter()
        .map(|field| OrcPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut absolute = 0_usize;
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    'batches: for batch in reader {
        let batch = batch.map_err(|error| error.to_string())?;
        for row_index in 0..batch.num_rows() {
            if absolute >= end {
                break 'batches;
            }
            if absolute >= start {
                rows.push(
                    batch
                        .columns()
                        .iter()
                        .map(|column| {
                            if column.is_null(row_index) {
                                Ok(Value::Null)
                            } else {
                                array_value_to_string(column.as_ref(), row_index)
                                    .map(|value| Value::String(truncate_chars(value, 512)))
                                    .map_err(|error| error.to_string())
                            }
                        })
                        .collect::<CommandResult<Vec<_>>>()?,
                );
            }
            absolute = absolute.saturating_add(1);
        }
    }
    Ok(AvroDataPreview {
        offset: start,
        limit: effective_limit,
        total_rows,
        columns,
        rows,
        warnings: Vec::new(),
    })
}

pub async fn get_csv_contract(
    state: &Workbench,
    session_id: String,
) -> CommandResult<prisena_csv::CsvReadContract> {
    Ok(csv_session(state, &session_id)
        .await?
        .subject
        .overview()
        .contract
        .clone())
}

pub async fn preview_csv_data(
    state: &Workbench,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<AvroDataPreview>> {
    let session = csv_session(state, &session_id).await?;
    ensure_csv_unchanged(&session)?;
    let total_rows = session.subject.overview().row_count;
    let total = usize::try_from(total_rows).unwrap_or(usize::MAX);
    let (start, end, effective_limit) = page_bounds(total, offset, limit);
    let subject = session.subject.clone();
    let source = session.source.clone();
    let preview = tokio::task::spawn_blocking(move || {
        let (reader, final_guard) = match source {
            FormatFileSessionSource::Local { path, .. } => {
                (checked_csv_reader(&path, &subject, 1024)?, None)
            }
            FormatFileSessionSource::Remote {
                object,
                cancellation,
                live_read_failure,
                ..
            } => {
                let operation =
                    object.begin_read_with_cancellation(RemoteReadPurpose::LiveRead, cancellation);
                let handle = tokio::runtime::Handle::current();
                let bom_offset = u64::from(subject.overview().bom == "present") * 3;
                let input =
                    RemoteBlockingReader::new(object.clone(), operation.clone(), handle.clone())
                        .with_offset(bom_offset);
                (
                    prisena_csv::checked_arrow_reader_from_read(Box::new(input), &subject, 1024)?,
                    Some((handle, operation, object, live_read_failure)),
                )
            }
        };
        let columns = subject
            .schema()
            .fields()
            .iter()
            .map(|field| OrcPreviewColumn {
                name: field.name().clone(),
                data_type: field.data_type().to_string(),
                type_family: DataTypeFamily::of_arrow(field.data_type()),
            })
            .collect();
        let mut absolute = 0_usize;
        let mut rows = Vec::with_capacity(end.saturating_sub(start));
        'batches: for batch in reader {
            let batch = batch?;
            for row_index in 0..batch.num_rows() {
                if absolute >= end {
                    break 'batches;
                }
                if absolute >= start {
                    rows.push(
                        batch
                            .columns()
                            .iter()
                            .map(|column| {
                                array_value_to_string(column.as_ref(), row_index)
                                    .map(|value| Value::String(truncate_chars(value, 512)))
                                    .map_err(|error| error.to_string())
                            })
                            .collect::<CommandResult<Vec<_>>>()?,
                    );
                }
                absolute = absolute.saturating_add(1);
            }
        }
        let remote_read_summary = if let Some((handle, operation, object, failure)) = final_guard {
            handle
                .block_on(operation.validate_current_revision(&object))
                .map_err(|error| {
                    apply_remote_format_failure(&failure, error.code());
                    error.to_string()
                })?;
            Some(operation.successful_summary())
        } else {
            None
        };
        Ok::<_, String>((
            AvroDataPreview {
                offset: start,
                limit: effective_limit,
                total_rows,
                columns,
                rows,
                warnings: Vec::new(),
            },
            remote_read_summary,
        ))
    })
    .await
    .map_err(|error| format!("CSV Preview worker failed: {error}"))??;
    ensure_csv_unchanged(&session)?;
    Ok(FormatLiveReadResult {
        evidence: preview.0,
        remote_read_summary: preview.1,
    })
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

/// Project one bounded Quick Look Account for one subject of this Session
/// (ADR-0087).
///
/// Zero source I/O: the picture is a reading of the arena Open already retained,
/// so it stays answerable after the source has changed and never competes with a
/// live read for the runtime.
pub async fn get_quick_look_account(
    state: &Workbench,
    session_id: String,
    file_reference: Option<String>,
    request: QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    inspection_session(state, &session_id)
        .await?
        .quick_look_account(file_reference.as_deref(), &request)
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
    live.validate().await.map_err(SessionCommandError::Local)?;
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
    live.validate().await.map_err(SessionCommandError::Local)?;
    outcome
        .map(ParquetLiveReadResult::local)
        .map_err(SessionCommandError::Local)
}

/// Open one of a Paimon table's data files as its own standalone format-native Target.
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

/// Format-neutral member lifecycle seam. The parent format still owns File
/// Reference resolution and membership semantics; core only composes the
/// already-authorized physical file as an independent Target.
pub async fn open_table_member_as_target(
    state: &Workbench,
    session_id: String,
    file_reference: String,
) -> CommandResult<FileOverview> {
    let open_request_id = next_internal_open_request_id(state);
    open_table_member_as_target_with_request(state, session_id, file_reference, open_request_id)
        .await
}

pub async fn open_table_member_as_target_with_request(
    state: &Workbench,
    session_id: String,
    file_reference: String,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    match inspection_session(state, &session_id).await? {
        InspectionSession::Paimon(_) => {
            open_paimon_data_file_as_target_with_request(
                state,
                session_id,
                file_reference,
                open_request_id,
            )
            .await
        }
        InspectionSession::Iceberg(parent) => {
            parent.ensure_member_live(&file_reference)?;
            let policy = state.open_budget_policy().await;
            let attempt = begin_open_attempt(state, open_request_id, policy).await?;
            let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
            let result = async {
                let (opened, audit) = match &parent.source {
                    IcebergSessionSource::Local { .. } => {
                        let member = parent
                            .format
                            .resolve_member(&file_reference)
                            .map_err(|error| error.to_string())?;
                        match member.format {
                            IcebergMemberFormat::Parquet => {
                                let (opened, audit) = stage_parquet_session(
                                    member.canonical_path,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                )
                                .await?;
                                (InspectionSession::Parquet(Box::new(opened)), audit)
                            }
                            IcebergMemberFormat::Orc => {
                                let (opened, audit) = stage_orc_session(
                                    member.canonical_path,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                )
                                .await?;
                                (InspectionSession::Orc(Arc::new(opened)), audit)
                            }
                            IcebergMemberFormat::Avro => {
                                let (opened, audit) = stage_avro_session(
                                    member.canonical_path,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                )
                                .await?;
                                (InspectionSession::Avro(Arc::new(opened)), audit)
                            }
                            IcebergMemberFormat::Puffin => {
                                return Err(
                                    "Iceberg Puffin members cannot open as independent Targets"
                                        .to_owned(),
                                );
                            }
                        }
                    }
                    IcebergSessionSource::Remote {
                        closure,
                        cancellation,
                        ..
                    } => {
                        let member = parent
                            .format
                            .resolve_remote_member(&file_reference)
                            .map_err(|error| error.to_string())?;
                        match member.format {
                            IcebergMemberFormat::Parquet => {
                                let (opened, audit) = stage_remote_iceberg_child_as_parquet(
                                    closure.clone(),
                                    member.location,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                    cancellation.clone(),
                                    &attempt.remote_progress,
                                )
                                .await?;
                                (InspectionSession::Parquet(Box::new(opened)), audit)
                            }
                            IcebergMemberFormat::Orc => {
                                stage_remote_iceberg_child_as_format(
                                    closure.clone(),
                                    member.location,
                                    PaimonExternalDataFormat::Orc,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                    cancellation.clone(),
                                )
                                .await?
                            }
                            IcebergMemberFormat::Avro => {
                                stage_remote_iceberg_child_as_format(
                                    closure.clone(),
                                    member.location,
                                    PaimonExternalDataFormat::Avro,
                                    session_number,
                                    &attempt.policy,
                                    &attempt.runtime,
                                    cancellation.clone(),
                                )
                                .await?
                            }
                            IcebergMemberFormat::Puffin => {
                                return Err(
                                    "Iceberg Puffin members cannot open as independent Targets"
                                        .to_owned(),
                                );
                            }
                        }
                    }
                };
                parent.ensure_member_live(&file_reference)?;
                publish_open(state, &attempt, opened, PublicationAudit::parquet(audit)).await
            }
            .await;
            settle_open_result(state, &attempt, result).await
        }
        InspectionSession::Delta(parent) => {
            let policy = state.open_budget_policy().await;
            let attempt = begin_open_attempt(state, open_request_id, policy).await?;
            let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
            let result = async {
                let (opened, audit) = match &parent.source {
                    DeltaSessionSource::Local { .. } => {
                        parent.ensure_query_sources_unchanged().await?;
                        stage_parquet_session(
                            parent.local_member_path(&file_reference)?,
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                        )
                        .await?
                    }
                    DeltaSessionSource::Remote {
                        closure,
                        cancellation,
                        ..
                    } => {
                        stage_remote_delta_child_as_parquet(
                            closure.clone(),
                            parent.remote_member_path(&file_reference)?,
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                            cancellation.clone(),
                            &attempt.remote_progress,
                        )
                        .await?
                    }
                };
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
        InspectionSession::Hudi(parent) => {
            let member = parent
                .format
                .active_base_file(&file_reference)
                .map_err(|error| error.to_string())?;
            let policy = state.open_budget_policy().await;
            let attempt = begin_open_attempt(state, open_request_id, policy).await?;
            let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
            let result = async {
                let (opened, audit) = match &parent.source {
                    HudiSessionSource::Local { table_root } => {
                        parent.ensure_query_sources_unchanged().await?;
                        stage_parquet_session(
                            table_root.join(&member.relative_path),
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                        )
                        .await?
                    }
                    HudiSessionSource::Remote {
                        closure,
                        cancellation,
                        ..
                    } => {
                        stage_remote_hudi_child_as_parquet(
                            closure.clone(),
                            member.relative_path.clone(),
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                            cancellation.clone(),
                            &attempt.remote_progress,
                        )
                        .await?
                    }
                };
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
        _ => Err(format!(
            "Inspection session `{session_id}` is not a table-format target"
        )),
    }
}

pub async fn open_paimon_data_file_as_target_with_request(
    state: &Workbench,
    session_id: String,
    file_reference: String,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let parent_session = match inspection_session(state, &session_id).await? {
        InspectionSession::Paimon(parent) => parent,
        _ => {
            return Err(format!(
                "Inspection session `{session_id}` is not a Paimon table"
            ));
        }
    };
    let parent = Arc::clone(&parent_session.format);
    if let Ok(external) = parent.external_data_file(&file_reference) {
        parent_session.ensure_external_child_live(&file_reference)?;
        let policy = state.open_budget_policy().await;
        let attempt = begin_open_attempt(state, open_request_id, policy).await?;
        let session_number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let result = async {
            let (opened, audit) = match &parent_session.source {
                PaimonSessionSource::Local => match external.format {
                    PaimonExternalDataFormat::Orc => {
                        let (opened, audit) = stage_orc_session(
                            external.path,
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                        )
                        .await?;
                        (InspectionSession::Orc(Arc::new(opened)), audit)
                    }
                    PaimonExternalDataFormat::Avro => {
                        let (opened, audit) = stage_avro_session(
                            external.path,
                            session_number,
                            &attempt.policy,
                            &attempt.runtime,
                        )
                        .await?;
                        (InspectionSession::Avro(Arc::new(opened)), audit)
                    }
                },
                PaimonSessionSource::Remote {
                    table_relative_prefix,
                    closure,
                    ..
                } => {
                    let relative_path = parent.remote_file_path(&file_reference)?;
                    let mount_relative_key = if table_relative_prefix.is_empty() {
                        relative_path.clone()
                    } else {
                        format!("{table_relative_prefix}/{relative_path}")
                    };
                    stage_remote_paimon_child_as_format(
                        closure.clone(),
                        relative_path,
                        mount_relative_key,
                        external.format,
                        session_number,
                        &attempt.policy,
                        &attempt.runtime,
                        RemoteReadCancellation::default(),
                    )
                    .await?
                }
            };
            parent_session.ensure_external_child_live(&file_reference)?;
            publish_open(state, &attempt, opened, PublicationAudit::parquet(audit)).await
        }
        .await;
        return settle_open_result(state, &attempt, result).await;
    }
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
        live.validate().await?;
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

pub async fn get_iceberg_revision_account(
    state: &Workbench,
    session_id: String,
) -> CommandResult<IcebergRevisionRoot> {
    Ok(iceberg_session(state, &session_id).await?.revision_root())
}

pub async fn get_iceberg_account_page(
    state: &Workbench,
    session_id: String,
    request: IcebergAccountPageRequest,
) -> CommandResult<IcebergPage> {
    let request = prisena_iceberg::IcebergPageRequest {
        kind: request.kind.into(),
        parent_ref: request.parent_ref,
        offset: request.offset,
        limit: request.limit,
    };
    iceberg_session(state, &session_id)
        .await?
        .page(request)
        .map_err(|error| error.to_string())
}

pub async fn get_iceberg_retained_value(
    state: &Workbench,
    session_id: String,
    value_ref: String,
    offset: usize,
    length: usize,
) -> CommandResult<IcebergRetainedValueWindow> {
    iceberg_session(state, &session_id)
        .await?
        .retained_value(IcebergRetainedValueRequest {
            value_ref,
            offset,
            length,
        })
        .map_err(|error| error.to_string())
}

pub async fn get_delta_revision_account(
    state: &Workbench,
    session_id: String,
) -> CommandResult<DeltaArenaRoot> {
    Ok(delta_session(state, &session_id).await?.root())
}

pub async fn get_delta_account_page(
    state: &Workbench,
    session_id: String,
    request: DeltaAccountPageRequest,
) -> CommandResult<DeltaPage> {
    delta_session(state, &session_id)
        .await?
        .page(DeltaPageRequest {
            parent_reference: request.parent_ref,
            cursor: request.cursor,
            offset: request.offset,
            limit: request.limit,
        })
        .map_err(|error| error.to_string())
}

pub async fn get_delta_retained_raw(
    state: &Workbench,
    session_id: String,
    request: DeltaRetainedRawRequest,
) -> CommandResult<prisena_delta::DeltaRetainedRawWindow> {
    delta_session(state, &session_id)
        .await?
        .retained_raw(&request.artifact_ref, request.offset, request.length)
        .map_err(|error| error.to_string())
}

pub async fn get_hudi_revision_account(
    state: &Workbench,
    session_id: String,
) -> CommandResult<HudiArenaRoot> {
    Ok(hudi_session(state, &session_id).await?.root())
}

pub async fn get_hudi_account_page(
    state: &Workbench,
    session_id: String,
    request: HudiPageRequest,
) -> CommandResult<HudiAccountPage> {
    hudi_session(state, &session_id)
        .await?
        .account_page(request)
        .map_err(|error| error.to_string())
}

pub async fn get_hudi_retained_raw(
    state: &Workbench,
    session_id: String,
    request: HudiRetainedRawRequest,
) -> CommandResult<HudiRetainedRawWindow> {
    hudi_session(state, &session_id)
        .await?
        .retained_raw(request)
        .map_err(|error| error.to_string())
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
    live.validate().await?;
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
    run_query_with_settings(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
    )
    .await
}

/// Runs one query with the Query Engine settings in effect. Those settings are
/// read once per Run by the caller that owns the settings document, which is
/// what makes their Effect Timing Class `nextRun`.
pub async fn run_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        None,
    )
    .await
}

pub async fn run_remote_hudi_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_lease: AccessLease,
) -> Result<QueryResult, SessionCommandError> {
    let client = S3ConnectionClient::from_lease(fresh_lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            remote_operation_error_from_access(
                RemoteSessionOperation::Query,
                session_id.to_owned(),
                error.code(),
                None,
            )
        })?;
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        Some(client.mounted_scope()),
    )
    .await
}

pub async fn run_remote_iceberg_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_lease: AccessLease,
) -> Result<QueryResult, SessionCommandError> {
    let client = S3ConnectionClient::from_lease(fresh_lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            remote_operation_error_from_access(
                RemoteSessionOperation::Query,
                session_id.to_owned(),
                error.code(),
                None,
            )
        })?;
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        Some(client.mounted_scope()),
    )
    .await
}

pub async fn run_remote_delta_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_lease: AccessLease,
) -> Result<QueryResult, SessionCommandError> {
    let client = S3ConnectionClient::from_lease(fresh_lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            remote_operation_error_from_access(
                RemoteSessionOperation::Query,
                session_id.to_owned(),
                error.code(),
                None,
            )
        })?;
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        Some(client.mounted_scope()),
    )
    .await
}

#[cfg(test)]
pub(crate) async fn run_remote_hudi_query_with_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    fresh_scope: S3ObjectScope,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
        Some(fresh_scope),
    )
    .await
}

#[cfg(test)]
pub(crate) async fn run_remote_iceberg_query_with_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    fresh_scope: S3ObjectScope,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
        Some(fresh_scope),
    )
    .await
}

#[cfg(test)]
pub(crate) async fn run_remote_delta_query_with_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    fresh_scope: S3ObjectScope,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
        Some(fresh_scope),
    )
    .await
}

async fn run_query_with_settings_and_remote_table_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_table_scope: Option<S3ObjectScope>,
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
    if let InspectionSession::Iceberg(iceberg) = &session
        && let IcebergQueryAvailability::Disabled { reason, .. } =
            iceberg.format.query_availability()
    {
        return Err(SessionCommandError::Local(reason));
    }
    if let InspectionSession::Hudi(hudi) = &session
        && let HudiQueryAvailability::Disabled { reason, .. } = hudi.format.query_availability()
    {
        return Err(SessionCommandError::Local(reason));
    }
    let operation_kind = RemoteSessionOperation::Query;
    let operation_scope = session_id.to_owned();
    let run_number = state.run_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let run_id = make_scoped_id("run", run_number);
    let started = Instant::now();

    let context = query_engine_config::build_session_context(query_engine)
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let mut remote_query_guard = None;
    let mut remote_format_query_guard = None;
    let mut remote_paimon_query_guard = None;
    let mut iceberg_query_guard = None;
    let mut iceberg_remote_query_guard = None;
    let mut delta_query_guard = None;
    let mut hudi_query_guard = None;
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
        FileOverview::OrcFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::OrcFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::AvroFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::AvroFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::CsvFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::CsvFile {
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
        FileOverview::IcebergTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::IcebergTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            metadata_sha256: overview.format.bound_snapshot.metadata_sha256.clone(),
            reference: overview.format.bound_snapshot.reference.clone(),
            snapshot_id: overview.format.bound_snapshot.snapshot_id.clone(),
            sequence_number: overview.format.bound_snapshot.sequence_number.clone(),
            schema_id: overview.format.bound_snapshot.schema_id,
            source_access,
        },
        FileOverview::DeltaTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::DeltaTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            version: overview.format.bound_version.version.as_str().to_owned(),
            log_fingerprint: overview.format.bound_version.log_fingerprint.clone(),
            table_id: overview.format.bound_version.table_id.clone(),
            source_access,
        },
        FileOverview::HudiTable {
            overview,
            source_access,
            ..
        } => {
            let HudiQueryAvailability::Available {
                provider_revision, ..
            } = &overview.format.query
            else {
                return Err(SessionCommandError::Local(
                    "This Hudi completed Instant is not queryable".to_owned(),
                ));
            };
            RunTargetBinding::HudiTable {
                source_name: overview.source_name.clone(),
                source_revision: overview.source_revision.clone(),
                requested_time: overview.format.bound_instant.requested_time.clone(),
                completion_time: overview.format.bound_instant.completion_time.clone(),
                action: overview.format.bound_instant.action.clone(),
                table_type: overview.format.table_contract.table_type.clone(),
                table_version: overview.format.table_contract.table_version.clone(),
                timeline_layout_version: overview
                    .format
                    .table_contract
                    .timeline_layout_version
                    .clone(),
                closure_sha256: overview.format.fingerprints.closure_sha256.clone(),
                provider_revision: provider_revision.clone(),
                source_access,
            }
        }
    };
    let query_scan_account_availability = match &target_binding {
        RunTargetBinding::ParquetFile { .. }
        | RunTargetBinding::OrcFile { .. }
        | RunTargetBinding::AvroFile { .. }
        | RunTargetBinding::CsvFile { .. }
        | RunTargetBinding::IcebergTable { .. }
        | RunTargetBinding::DeltaTable { .. } => QueryScanAccountAvailability::no_paimon_scan(),
        RunTargetBinding::HudiTable { .. } => QueryScanAccountAvailability::no_paimon_scan(),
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
        InspectionSession::Orc(orc) => {
            let provider = match &orc.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_orc_unchanged(orc).map_err(SessionCommandError::Local)?;
                    orc_query::table_provider(
                        Arc::clone(&orc.schema),
                        orc.subject.clone(),
                        path.clone(),
                        orc.query_limits.clone(),
                    )
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = orc_query::remote_table_provider(
                        Arc::clone(&orc.schema),
                        orc.subject.clone(),
                        object.clone(),
                        operation.clone(),
                        orc.query_limits.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected ORC file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        InspectionSession::Avro(avro) => {
            let provider = match &avro.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_avro_unchanged(avro).map_err(SessionCommandError::Local)?;
                    avro_query::table_provider(
                        Arc::clone(&avro.schema),
                        path.clone(),
                        avro.policy.clone(),
                    )
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = avro_query::remote_table_provider(
                        Arc::clone(&avro.schema),
                        object.clone(),
                        operation.clone(),
                        avro.policy.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected Avro file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        InspectionSession::Csv(csv) => {
            let provider = match &csv.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_csv_unchanged(csv).map_err(SessionCommandError::Local)?;
                    csv_query::table_provider(csv.subject.clone(), path.clone())
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = csv_query::remote_table_provider(
                        csv.subject.clone(),
                        object.clone(),
                        operation.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected CSV file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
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
        InspectionSession::Iceberg(iceberg) => {
            let provider = match &iceberg.source {
                IcebergSessionSource::Local { .. } => {
                    iceberg
                        .ensure_query_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    iceberg
                        .format
                        .query_provider()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                IcebergSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let provider = iceberg
                        .format
                        .query_provider_with_remote_store(store)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_iceberg_live_read_failure(
                                    iceberg,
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
                    iceberg_remote_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    provider
                }
            };
            context
                .register_table(TABLE_NAME, provider.table_provider())
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Iceberg Snapshot as `{TABLE_NAME}`: {error}"
                    ))
                })?;
            iceberg_query_guard = Some(provider);
        }
        InspectionSession::Delta(delta) => {
            let provider = match (&delta.format, &delta.source) {
                (DeltaSessionFormat::Local(format), DeltaSessionSource::Local { .. }) => {
                    delta
                        .ensure_query_sources_unchanged()
                        .await
                        .map_err(SessionCommandError::Local)?;
                    format
                        .provider()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                (
                    DeltaSessionFormat::Remote(_),
                    DeltaSessionSource::Remote {
                        closure,
                        cancellation,
                        live_read_failure,
                        ..
                    },
                ) => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .object_store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let version = delta
                        .overview
                        .format
                        .bound_version
                        .version
                        .as_str()
                        .parse::<u64>()
                        .map_err(|_| {
                            SessionCommandError::Local("Delta Version is not u64".to_owned())
                        })?;
                    let mut open = DeltaExactObjectStoreOpen::new(
                        store,
                        url::Url::parse("memory:///table").expect("static contained Delta URL"),
                        object_store::path::Path::from("table"),
                        version,
                    );
                    open.limits = delta.open_limits;
                    let query_table =
                        prisena_delta::open_exact_object_store(open)
                            .await
                            .map_err(|_| {
                                let code = operation
                                    .last_error_code()
                                    .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                                apply_remote_delta_live_read_failure(
                                    delta,
                                    live_read_failure,
                                    code,
                                );
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            })?;
                    let query_root = query_table.root();
                    if query_root.bound_version != delta.overview.format.bound_version {
                        apply_remote_delta_live_read_failure(
                            delta,
                            live_read_failure,
                            RemoteAccessErrorCode::ObjectChanged,
                        );
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteAccessErrorCode::ObjectChanged,
                            Some(operation.failed_summary()),
                        ));
                    }
                    let query_table = Arc::new(query_table);
                    let provider = query_table.provider().await.map_err(|_| {
                        let code = operation
                            .last_error_code()
                            .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                        apply_remote_delta_live_read_failure(delta, live_read_failure, code);
                        remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        )
                    })?;
                    delta_query_guard = Some((
                        closure.clone(),
                        operation,
                        Arc::clone(&query_table),
                        Arc::clone(live_read_failure),
                    ));
                    provider
                }
                _ => {
                    return Err(SessionCommandError::Local(
                        "Delta Session format/source binding is inconsistent".to_owned(),
                    ));
                }
            };
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Delta Log Version as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        InspectionSession::Hudi(hudi) => {
            let provider = match &hudi.source {
                HudiSessionSource::Local { .. } => {
                    hudi.ensure_query_sources_unchanged()
                        .await
                        .map_err(SessionCommandError::Local)?;
                    hudi.format
                        .table_provider()
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                HudiSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .object_store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            apply_remote_hudi_live_read_failure(
                                hudi,
                                live_read_failure,
                                error.code(),
                            );
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let provider = hudi
                        .format
                        .table_provider_with_object_store(store)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_hudi_live_read_failure(hudi, live_read_failure, code);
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
                                    RemoteOperationErrorCode::FormatFailure,
                                    Some(operation.failed_summary()),
                                )
                            }
                        })?;
                    hudi_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    provider
                }
            };
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Hudi completed Instant as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
    }

    // Some registered table-format providers expose `insert_into` even when a
    // particular static adapter rejects it. This statement-level policy is the
    // process-wide read-only boundary; relaxing it touches ADR-0027.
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
            } else if let Some((operation, _, _)) = &remote_format_query_guard {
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
                if let Some((operation, _, failure)) = &remote_format_query_guard {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_format_failure(failure, code);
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
                if let (InspectionSession::Iceberg(iceberg), Some((_, operation, failure))) =
                    (&session, &iceberg_remote_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_iceberg_live_read_failure(iceberg, failure, code);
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
                if let (InspectionSession::Delta(delta), Some((_, operation, _, failure))) =
                    (&session, &delta_query_guard)
                {
                    let code = operation
                        .last_error_code()
                        .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                    apply_remote_delta_live_read_failure(delta, failure, code);
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        code,
                        Some(operation.failed_summary()),
                    ));
                }
                if let (InspectionSession::Hudi(hudi), Some((_, operation, live_read_failure))) =
                    (&session, &hudi_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_hudi_live_read_failure(hudi, live_read_failure, code);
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
        InspectionSession::Orc(orc) => {
            validate_format_query_source(
                &orc.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_orc_unchanged(orc),
            )
            .await?;
        }
        InspectionSession::Avro(avro) => {
            validate_format_query_source(
                &avro.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_avro_unchanged(avro),
            )
            .await?;
        }
        InspectionSession::Csv(csv) => {
            validate_format_query_source(
                &csv.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_csv_unchanged(csv),
            )
            .await?;
        }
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
        InspectionSession::Iceberg(iceberg) => {
            let provider = iceberg_query_guard.as_ref().ok_or_else(|| {
                SessionCommandError::Local("Iceberg Query provider guard is missing".to_owned())
            })?;
            match &iceberg.source {
                IcebergSessionSource::Local { .. } => {
                    iceberg
                        .ensure_query_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    provider
                        .validate_after_query()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
                }
                IcebergSessionSource::Remote { .. } => {
                    let (closure, operation, failure) =
                        iceberg_remote_query_guard.as_ref().ok_or_else(|| {
                            remote_operation_error(
                                operation_kind,
                                operation_scope.clone(),
                                RemoteOperationErrorCode::AdmissionFailed,
                                None,
                            )
                        })?;
                    if provider.validate_after_query().await.is_err() {
                        let code = operation
                            .last_error_code()
                            .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                        apply_remote_iceberg_live_read_failure(iceberg, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    if let Err(error) = closure.validate_with_operation(operation).await {
                        apply_remote_iceberg_live_read_failure(iceberg, failure, error.code());
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            error.code(),
                            Some(operation.failed_summary()),
                        ));
                    }
                }
            }
        }
        InspectionSession::Delta(delta) => match &delta.source {
            DeltaSessionSource::Local { .. } => delta
                .ensure_query_sources_unchanged()
                .await
                .map_err(SessionCommandError::Local)?,
            DeltaSessionSource::Remote { .. } => {
                let (closure, operation, query_table, failure) =
                    delta_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if query_table.validate_provider_inventory().await.is_err() {
                    let code = operation
                        .last_error_code()
                        .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                    apply_remote_delta_live_read_failure(delta, failure, code);
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        code,
                        Some(operation.failed_summary()),
                    ));
                }
                if let Err(error) = closure.validate_with_operation(operation).await {
                    apply_remote_delta_live_read_failure(delta, failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
        InspectionSession::Hudi(hudi) => match &hudi.source {
            HudiSessionSource::Local { .. } => hudi
                .ensure_query_sources_unchanged()
                .await
                .map_err(SessionCommandError::Local)?,
            HudiSessionSource::Remote { .. } => {
                let (closure, operation, live_read_failure) =
                    hudi_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if let Err(error) = closure.validate_with_operation(operation).await {
                    apply_remote_hudi_live_read_failure(hudi, live_read_failure, error.code());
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
            remote_format_query_guard
                .as_ref()
                .map(|(operation, _, _)| operation.successful_summary())
        })
        .or_else(|| {
            remote_paimon_query_guard
                .as_ref()
                .map(|(_, operation, _)| operation.successful_summary())
        })
        .or_else(|| {
            iceberg_remote_query_guard
                .as_ref()
                .map(|(_, operation, _)| operation.successful_summary())
        });
    let remote_read_summary = remote_read_summary.or_else(|| {
        delta_query_guard
            .as_ref()
            .map(|(_, operation, _, _)| operation.successful_summary())
    });
    let remote_read_summary = remote_read_summary.or_else(|| {
        hudi_query_guard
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
        InspectionSession::Parquet(_)
        | InspectionSession::Orc(_)
        | InspectionSession::Avro(_)
        | InspectionSession::Csv(_) => staged_audit,
        InspectionSession::Paimon(session) => {
            let final_audit = session.remeasure_publication_audit()?;
            verify_paimon_publication_audits(staged_audit, final_audit)?;
            final_audit
        }
        InspectionSession::Iceberg(session) => {
            let final_audit = session.remeasure_publication_audit()?;
            if staged_audit != final_audit {
                return Err(format!(
                    "Iceberg retained evidence changed between admission reservation and final seal: admission {staged_audit:?}, final {final_audit:?}"
                ));
            }
            final_audit
        }
        InspectionSession::Delta(session) => {
            let final_audit = session.remeasure_publication_audit()?;
            if staged_audit != final_audit {
                return Err(format!(
                    "Delta retained evidence changed between admission reservation and final seal: admission {staged_audit:?}, final {final_audit:?}"
                ));
            }
            final_audit
        }
        InspectionSession::Hudi(session) => {
            let final_audit = session.remeasure_publication_audit()?;
            if staged_audit != final_audit {
                return Err(format!(
                    "Hudi retained evidence changed between admission reservation and final seal: admission {staged_audit:?}, final {final_audit:?}"
                ));
            }
            final_audit
        }
    };
    let account = match &session {
        InspectionSession::Iceberg(_) => attempt
            .runtime
            .seal_with_iceberg(final_audit.retained, final_audit.iceberg_resources),
        InspectionSession::Delta(_) => attempt
            .runtime
            .seal_with_delta(final_audit.retained, final_audit.delta_resources),
        InspectionSession::Hudi(_) => attempt
            .runtime
            .seal_with_hudi(final_audit.retained, final_audit.hudi_resources),
        _ => attempt
            .runtime
            .seal_with_paimon(final_audit.retained, final_audit.paimon_resources),
    }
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
        InspectionSession::Orc(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
        InspectionSession::Avro(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
        InspectionSession::Csv(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
        InspectionSession::Iceberg(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
        InspectionSession::Delta(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
        InspectionSession::Hudi(_) => Err(format!(
            "Inspection session `{session_id}` is not a Paimon table"
        )),
    }
}

async fn iceberg_session(state: &Workbench, session_id: &str) -> CommandResult<Arc<IcebergTable>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Iceberg(session) => Ok(Arc::clone(&session.format)),
        _ => Err(format!(
            "Inspection session `{session_id}` is not an Iceberg table"
        )),
    }
}

async fn delta_session(state: &Workbench, session_id: &str) -> CommandResult<DeltaSessionFormat> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Delta(session) => Ok(session.format.clone()),
        _ => Err(format!(
            "Inspection session `{session_id}` is not a Delta table"
        )),
    }
}

async fn hudi_session(state: &Workbench, session_id: &str) -> CommandResult<Arc<HudiArena>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Hudi(session) => Ok(Arc::clone(&session.format)),
        _ => Err(format!(
            "Inspection session `{session_id}` is not a Hudi table"
        )),
    }
}

struct OrcTarget {
    session: Arc<OrcSession>,
    parent: Option<(TableMemberParent, String)>,
}

#[derive(Clone)]
enum TableMemberParent {
    Paimon(Arc<PaimonInspectionSession>),
    Iceberg(Arc<IcebergInspectionSession>),
}

impl TableMemberParent {
    fn ensure_live(&self, reference: &str) -> CommandResult<()> {
        match self {
            Self::Paimon(parent) => parent.ensure_external_child_live(reference),
            Self::Iceberg(parent) => parent.ensure_member_live(reference),
        }
    }
}

impl OrcTarget {
    fn validate_live(&self) -> CommandResult<()> {
        if let Some((parent, reference)) = &self.parent {
            parent.ensure_live(reference)
        } else {
            ensure_orc_unchanged(&self.session)
        }
    }
}

async fn orc_target(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<OrcTarget> {
    match (inspection_session(state, session_id).await?, file_reference) {
        (InspectionSession::Orc(session), None) => Ok(OrcTarget {
            session,
            parent: None,
        }),
        (InspectionSession::Paimon(parent), Some(reference)) => {
            let session = parent.orc_children.get(reference).cloned().ok_or_else(|| {
                "That File Reference is not a retained ORC child of this Paimon Session".to_owned()
            })?;
            Ok(OrcTarget {
                session,
                parent: Some((TableMemberParent::Paimon(parent), reference.to_owned())),
            })
        }
        (InspectionSession::Iceberg(parent), Some(reference)) => {
            let session = parent.orc_children.get(reference).cloned().ok_or_else(|| {
                "That File Reference is not a retained ORC child of this Iceberg Session".to_owned()
            })?;
            Ok(OrcTarget {
                session,
                parent: Some((TableMemberParent::Iceberg(parent), reference.to_owned())),
            })
        }
        (InspectionSession::Orc(_), Some(_)) => {
            Err("A standalone ORC Session accepts no File Reference".to_owned())
        }
        (InspectionSession::Paimon(_), None) => {
            Err("A Paimon ORC operation requires its File Reference".to_owned())
        }
        (InspectionSession::Iceberg(_), None) => {
            Err("An Iceberg ORC operation requires its File Reference".to_owned())
        }
        _ => Err(format!(
            "Inspection session `{session_id}` has no ORC target"
        )),
    }
}

struct AvroTarget {
    session: Arc<AvroSession>,
    parent: Option<(TableMemberParent, String)>,
}

impl AvroTarget {
    fn validate_live(&self) -> CommandResult<()> {
        if let Some((parent, reference)) = &self.parent {
            parent.ensure_live(reference)
        } else {
            ensure_avro_unchanged(&self.session)
        }
    }
}

async fn avro_target(
    state: &Workbench,
    session_id: &str,
    file_reference: Option<&str>,
) -> CommandResult<AvroTarget> {
    match (inspection_session(state, session_id).await?, file_reference) {
        (InspectionSession::Avro(session), None) => Ok(AvroTarget {
            session,
            parent: None,
        }),
        (InspectionSession::Paimon(parent), Some(reference)) => {
            let session = parent
                .avro_children
                .get(reference)
                .cloned()
                .ok_or_else(|| {
                    "That File Reference is not a retained Avro child of this Paimon Session"
                        .to_owned()
                })?;
            Ok(AvroTarget {
                session,
                parent: Some((TableMemberParent::Paimon(parent), reference.to_owned())),
            })
        }
        (InspectionSession::Iceberg(parent), Some(reference)) => {
            let session = parent
                .avro_children
                .get(reference)
                .cloned()
                .ok_or_else(|| {
                    "That File Reference is not a retained Avro child of this Iceberg Session"
                        .to_owned()
                })?;
            Ok(AvroTarget {
                session,
                parent: Some((TableMemberParent::Iceberg(parent), reference.to_owned())),
            })
        }
        (InspectionSession::Avro(_), Some(_)) => {
            Err("A standalone Avro Session accepts no File Reference".to_owned())
        }
        (InspectionSession::Paimon(_), None) => {
            Err("A Paimon Avro operation requires its File Reference".to_owned())
        }
        (InspectionSession::Iceberg(_), None) => {
            Err("An Iceberg Avro operation requires its File Reference".to_owned())
        }
        _ => Err(format!(
            "Inspection session `{session_id}` has no Avro target"
        )),
    }
}

async fn csv_session(state: &Workbench, session_id: &str) -> CommandResult<Arc<CsvSession>> {
    match inspection_session(state, session_id).await? {
        InspectionSession::Csv(session) => Ok(session),
        InspectionSession::Parquet(_)
        | InspectionSession::Orc(_)
        | InspectionSession::Avro(_)
        | InspectionSession::Paimon(_)
        | InspectionSession::Iceberg(_)
        | InspectionSession::Delta(_)
        | InspectionSession::Hudi(_) => Err(format!(
            "Inspection session `{session_id}` is not a CSV file"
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
    iceberg: Option<(Arc<IcebergInspectionSession>, String)>,
    delta: Option<(Arc<DeltaInspectionSession>, String)>,
    hudi: Option<(Arc<HudiInspectionSession>, String)>,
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
    Hudi {
        closure: HudiTableClosure,
        relative_path: String,
        cancellation: RemoteReadCancellation,
    },
    Iceberg {
        closure: IcebergTableClosure,
        location: String,
        cancellation: RemoteReadCancellation,
    },
    Delta {
        closure: DeltaTableClosure,
        relative_path: String,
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
            Self::Hudi {
                closure,
                relative_path,
                cancellation,
            } => closure
                .parquet_reader_with_cancellation(
                    relative_path,
                    RemoteReadPurpose::LiveRead,
                    cancellation.clone(),
                )
                .map_err(|error| error.code()),
            Self::Iceberg {
                closure,
                location,
                cancellation,
            } => closure
                .parquet_reader_with_cancellation(
                    location,
                    RemoteReadPurpose::LiveRead,
                    cancellation.clone(),
                )
                .map_err(|error| error.code()),
            Self::Delta {
                closure,
                relative_path,
                cancellation,
            } => closure
                .parquet_reader_with_cancellation(
                    relative_path,
                    RemoteReadPurpose::LiveRead,
                    cancellation.clone(),
                )
                .map_err(|error| error.code()),
        }
    }
}

impl LiveParquetRead {
    async fn validate(&self) -> CommandResult<()> {
        if self.remote.is_some() {
            return self.subject.ensure_live_reads_available();
        }
        match &self.paimon {
            Some((session, reference)) => session.format.ensure_child_live(reference),
            None => match &self.iceberg {
                Some((session, reference)) => session.ensure_member_live(reference),
                None => match &self.delta {
                    Some((session, _)) => session.ensure_query_sources_unchanged().await,
                    None => ensure_unchanged(&self.subject),
                },
            },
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
        if let Some((hudi, _)) = &self.hudi
            && let HudiSessionSource::Remote {
                live_read_failure, ..
            } = &hudi.source
        {
            apply_remote_hudi_live_read_failure(hudi, live_read_failure, code);
        }
        if let Some((iceberg, _)) = &self.iceberg
            && let IcebergSessionSource::Remote {
                live_read_failure, ..
            } = &iceberg.source
        {
            apply_remote_iceberg_live_read_failure(iceberg, live_read_failure, code);
        }
        if let Some((delta, _)) = &self.delta
            && let DeltaSessionSource::Remote {
                live_read_failure, ..
            } = &delta.source
        {
            apply_remote_delta_live_read_failure(delta, live_read_failure, code);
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

fn reject_latched_remote_format_failure(
    operation: RemoteSessionOperation,
    scope: &str,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
) -> Result<(), SessionCommandError> {
    if let Some(code) = *retained_failure
        .lock()
        .expect("remote format Live Read failure lock poisoned")
    {
        Err(remote_operation_error_from_access(
            operation,
            scope.to_owned(),
            code,
            None,
        ))
    } else {
        Ok(())
    }
}

fn apply_remote_format_failure(
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote format Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
    }
}

type RemoteFormatOperationGuard = (
    remote_access::RemoteReadOperation,
    BoundS3Object,
    Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
);

async fn validate_format_query_source(
    source: &FormatFileSessionSource,
    guard: &Option<RemoteFormatOperationGuard>,
    operation_kind: RemoteSessionOperation,
    operation_scope: &str,
    validate_local: impl FnOnce() -> CommandResult<()>,
) -> Result<(), SessionCommandError> {
    match source {
        FormatFileSessionSource::Local { .. } => {
            validate_local().map_err(SessionCommandError::Local)
        }
        FormatFileSessionSource::Remote { .. } => {
            let (operation, object, failure) = guard.as_ref().ok_or_else(|| {
                remote_operation_error(
                    operation_kind,
                    operation_scope.to_owned(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?;
            if let Err(error) = operation.validate_current_revision(object).await {
                apply_remote_format_failure(failure, error.code());
                return Err(remote_operation_error_from_access(
                    operation_kind,
                    operation_scope.to_owned(),
                    error.code(),
                    Some(operation.failed_summary()),
                ));
            }
            Ok(())
        }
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

fn apply_remote_iceberg_live_read_failure(
    session: &IcebergInspectionSession,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote Iceberg Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
        for child in session.parquet_children.values() {
            child.subject.invalidate_live_reads();
        }
    }
}

fn apply_remote_delta_live_read_failure(
    session: &DeltaInspectionSession,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote Delta Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
        for child in session.parquet_children.values() {
            child.subject.invalidate_live_reads();
        }
    }
}

fn apply_remote_hudi_live_read_failure(
    session: &HudiInspectionSession,
    retained_failure: &Arc<std::sync::Mutex<Option<RemoteAccessErrorCode>>>,
    code: RemoteAccessErrorCode,
) {
    if remote_failure_disables_live_reads(code) {
        let mut retained = retained_failure
            .lock()
            .expect("remote Hudi Live Read failure lock poisoned");
        if retained.is_none() {
            *retained = Some(code);
        }
        for child in session.parquet_children.values() {
            child.subject.invalidate_live_reads();
        }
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
    ) || matches!(
        &session,
        InspectionSession::Hudi(session)
            if matches!(&session.source, HudiSessionSource::Remote { .. })
    ) || matches!(
        &session,
        InspectionSession::Iceberg(session)
            if matches!(&session.source, IcebergSessionSource::Remote { .. })
    ) || matches!(
        &session,
        InspectionSession::Delta(session)
            if matches!(&session.source, DeltaSessionSource::Remote { .. })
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
    let iceberg = match (&session, file_reference) {
        (InspectionSession::Iceberg(session), Some(reference)) => {
            Some((Arc::clone(session), reference.to_string()))
        }
        _ => None,
    };
    let delta = match (&session, file_reference) {
        (InspectionSession::Delta(session), Some(reference)) => {
            Some((Arc::clone(session), reference.to_string()))
        }
        _ => None,
    };
    let hudi = match (&session, file_reference) {
        (InspectionSession::Hudi(session), Some(reference)) => {
            Some((Arc::clone(session), reference.to_owned()))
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
        (InspectionSession::Hudi(session), Some(reference)) => match &session.source {
            HudiSessionSource::Remote {
                closure,
                cancellation,
                live_read_failure,
                ..
            } => {
                let member = session.format.active_base_file(reference).map_err(|_| {
                    remote_operation_error(
                        operation,
                        scope.to_owned(),
                        RemoteOperationErrorCode::NotInValidatedClosure,
                        None,
                    )
                })?;
                (
                    Some(RemoteParquetLiveSource::Hudi {
                        closure: closure.clone(),
                        relative_path: member.relative_path,
                        cancellation: cancellation.clone(),
                    }),
                    Some(Arc::clone(live_read_failure)),
                )
            }
            HudiSessionSource::Local { .. } => (None, None),
        },
        (InspectionSession::Iceberg(session), Some(reference)) => match &session.source {
            IcebergSessionSource::Remote {
                closure,
                cancellation,
                live_read_failure,
                ..
            } => {
                let member = session
                    .format
                    .resolve_remote_member(reference)
                    .map_err(|_| {
                        remote_operation_error(
                            operation,
                            scope.to_owned(),
                            RemoteOperationErrorCode::NotInValidatedClosure,
                            None,
                        )
                    })?;
                (
                    Some(RemoteParquetLiveSource::Iceberg {
                        closure: closure.clone(),
                        location: member.location,
                        cancellation: cancellation.clone(),
                    }),
                    Some(Arc::clone(live_read_failure)),
                )
            }
            IcebergSessionSource::Local { .. } => (None, None),
        },
        (InspectionSession::Delta(session), Some(reference)) => match &session.source {
            DeltaSessionSource::Remote {
                closure,
                cancellation,
                live_read_failure,
                ..
            } => (
                Some(RemoteParquetLiveSource::Delta {
                    closure: closure.clone(),
                    relative_path: session.remote_member_path(reference).map_err(|_| {
                        remote_operation_error(
                            operation,
                            scope.to_owned(),
                            RemoteOperationErrorCode::NotInValidatedClosure,
                            None,
                        )
                    })?,
                    cancellation: cancellation.clone(),
                }),
                Some(Arc::clone(live_read_failure)),
            ),
            DeltaSessionSource::Local { .. } => (None, None),
        },
        _ => (None, None),
    };
    let live = LiveParquetRead {
        subject,
        paimon,
        iceberg,
        delta,
        hudi,
        remote,
        remote_failure,
    };
    if let Err(message) = live.validate().await {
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

async fn stage_orc_session(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(OrcSession, RetainedAudit)> {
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
    let canonical = tokio::fs::canonicalize(&path)
        .await
        .map_err(|error| format!("Could not resolve ORC file path: {error}"))?;
    let file = tokio::fs::File::open(&canonical)
        .await
        .map_err(|error| format!("Could not open ORC file: {error}"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|error| format!("Could not inspect ORC file: {error}"))?;
    if !metadata.is_file() {
        return Err("The selected ORC target is not a regular file".to_owned());
    }
    let stamp = file_stamp(&metadata)?;
    let session_id = make_scoped_id("session", session_number);
    let orc_policy = OrcOpenPolicy::from_budget(&policy.orc)?;
    let staged = stage_orc_open(LocalOrcInput::new(file), &session_id, orc_policy, runtime).await?;
    let schema_file = tokio::fs::File::open(&canonical)
        .await
        .map_err(|error| format!("Could not reopen ORC file for checked schema: {error}"))?;
    let schema = checked_arrow_reader(
        &staged.subject,
        LocalOrcInput::new(schema_file),
        runtime.clone(),
    )
    .await?
    .schema();
    drop(subject_permit);

    let after = tokio::fs::metadata(&canonical)
        .await
        .map_err(|error| format!("Could not revalidate ORC file: {error}"))?;
    if file_stamp(&after)? != stamp {
        return Err("The ORC file changed while its Structure was opening".to_owned());
    }
    if staged.retained_audit.retained_bytes > policy.orc.subject_retained_bytes {
        return Err(format!(
            "Open budget exceeded for ORC subject retained bytes: attempted {}, limit {}",
            staged.retained_audit.retained_bytes, policy.orc.subject_retained_bytes
        ));
    }
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;

    let source_name = canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical.display().to_string());
    let source_path = canonical.display().to_string();
    let source_revision = source_revision(&canonical, stamp);
    let modified_at = metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|error| format!("Could not read ORC modification time: {error}"))?;
    let overview = OrcFileOverview {
        session_id,
        source_name,
        source_path,
        source_revision,
        modified_at,
        format: staged.subject.overview().clone(),
    };
    let audit = RetainedAudit {
        retained_bytes: staged.retained_audit.retained_bytes,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 0,
    };
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(audit.retained_bytes)
                .witnessed_subjects(audit.witnessed_subjects)
                .provider_paths(audit.provider_paths),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((
        OrcSession {
            subject: staged.subject,
            overview,
            source: FormatFileSessionSource::Local {
                path: canonical,
                stamp,
            },
            schema,
            query_limits: capture_limits(policy),
            open_policy: orc_policy,
        },
        audit,
    ))
}

async fn stage_avro_session(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(AvroSession, RetainedAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let canonical = tokio::fs::canonicalize(&path)
        .await
        .map_err(|error| format!("Could not resolve Avro file path: {error}"))?;
    let file = tokio::fs::File::open(&canonical)
        .await
        .map_err(|error| format!("Could not open Avro file: {error}"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|error| format!("Could not inspect Avro file: {error}"))?;
    if !metadata.is_file() {
        return Err("The selected Avro target is not a regular file".to_owned());
    }
    let stamp = file_stamp(&metadata)?;
    let session_id = make_scoped_id("session", session_number);
    let staged = stage_avro_open(
        LocalAvroInput::new(file),
        &session_id,
        &policy.avro,
        runtime,
    )
    .await?;
    let schema_path = canonical.clone();
    let avro_policy = policy.avro.clone();
    let schema = runtime
        .run_blocking(move || {
            checked_avro_reader(&schema_path, &avro_policy).map(|reader| reader.schema())
        })
        .await
        .map_err(|error| error.to_string())?;
    drop(permit);
    let after = tokio::fs::metadata(&canonical)
        .await
        .map_err(|error| format!("Could not revalidate Avro file: {error}"))?;
    if file_stamp(&after)? != stamp {
        return Err("The Avro file changed while its Structure was opening".to_owned());
    }
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let source_name = canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical.display().to_string());
    let overview = AvroFileOverview {
        session_id,
        source_name,
        source_path: canonical.display().to_string(),
        source_revision: source_revision(&canonical, stamp),
        modified_at: metadata
            .modified()
            .map(chrono::DateTime::<chrono::Utc>::from)
            .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .map_err(|error| format!("Could not read Avro modification time: {error}"))?,
        format: staged.subject.overview().clone(),
    };
    let audit = RetainedAudit {
        retained_bytes: staged.subject.retained_bytes(),
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(audit.retained_bytes)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    Ok((
        AvroSession {
            subject: staged.subject,
            overview,
            source: FormatFileSessionSource::Local {
                path: canonical,
                stamp,
            },
            schema,
            policy: policy.avro.clone(),
            query_limits: capture_limits(policy),
        },
        audit,
    ))
}

async fn stage_csv_session(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(CsvSession, RetainedAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let canonical = tokio::fs::canonicalize(&path)
        .await
        .map_err(|error| format!("Could not resolve CSV path: {error}"))?;
    let metadata = tokio::fs::metadata(&canonical)
        .await
        .map_err(|error| format!("Could not inspect CSV file: {error}"))?;
    if !metadata.is_file() {
        return Err("The selected CSV target is not a regular file".to_owned());
    }
    let stamp = file_stamp(&metadata)?;
    let staged = stage_csv_open(&canonical, &policy.csv, runtime).await?;
    drop(permit);
    if file_stamp(
        &tokio::fs::metadata(&canonical)
            .await
            .map_err(|error| error.to_string())?,
    )? != stamp
    {
        return Err("The CSV file changed while its Read Contract was opening".to_owned());
    }
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let overview = CsvFileOverview {
        session_id: make_scoped_id("session", session_number),
        source_name: canonical
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| canonical.display().to_string()),
        source_path: canonical.display().to_string(),
        source_revision: source_revision(&canonical, stamp),
        modified_at: metadata
            .modified()
            .map(chrono::DateTime::<chrono::Utc>::from)
            .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .map_err(|error| error.to_string())?,
        format: staged.subject.overview().clone(),
    };
    let audit = RetainedAudit {
        retained_bytes: staged.subject.retained_bytes(),
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(audit.retained_bytes)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    Ok((
        CsvSession {
            subject: staged.subject,
            overview,
            source: FormatFileSessionSource::Local {
                path: canonical,
                stamp,
            },
        },
        audit,
    ))
}

fn ensure_orc_unchanged(session: &OrcSession) -> CommandResult<()> {
    let FormatFileSessionSource::Local { path, stamp } = &session.source else {
        return match &session.source {
            FormatFileSessionSource::Remote {
                live_read_failure, ..
            } => match *live_read_failure
                .lock()
                .expect("remote ORC failure lock poisoned")
            {
                Some(code) => Err(format!("Remote ORC live reads are unavailable: {code:?}")),
                None => Ok(()),
            },
            FormatFileSessionSource::Local { .. } => unreachable!(),
        };
    };
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Could not revalidate ORC file: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The ORC source is no longer the opened regular file".to_owned());
    }
    if file_stamp(&metadata)? != *stamp {
        return Err("The ORC source changed after this Session opened".to_owned());
    }
    Ok(())
}

fn ensure_avro_unchanged(session: &AvroSession) -> CommandResult<()> {
    let FormatFileSessionSource::Local { path, stamp } = &session.source else {
        return match &session.source {
            FormatFileSessionSource::Remote {
                live_read_failure, ..
            } => match *live_read_failure
                .lock()
                .expect("remote Avro failure lock poisoned")
            {
                Some(code) => Err(format!("Remote Avro live reads are unavailable: {code:?}")),
                None => Ok(()),
            },
            FormatFileSessionSource::Local { .. } => unreachable!(),
        };
    };
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Could not revalidate Avro file: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The Avro source is no longer the opened regular file".to_owned());
    }
    if file_stamp(&metadata)? != *stamp {
        return Err("The Avro source changed after this Session opened".to_owned());
    }
    Ok(())
}

fn ensure_csv_unchanged(session: &CsvSession) -> CommandResult<()> {
    let FormatFileSessionSource::Local { path, stamp } = &session.source else {
        return match &session.source {
            FormatFileSessionSource::Remote {
                live_read_failure, ..
            } => match *live_read_failure
                .lock()
                .expect("remote CSV failure lock poisoned")
            {
                Some(code) => Err(format!("Remote CSV live reads are unavailable: {code:?}")),
                None => Ok(()),
            },
            FormatFileSessionSource::Local { .. } => unreachable!(),
        };
    };
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Could not revalidate CSV file: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || file_stamp(&metadata)? != *stamp
    {
        return Err("The CSV source changed after this Session opened".to_owned());
    }
    Ok(())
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
        opaque_handles: 0,
    };
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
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

#[derive(Clone, Copy)]
enum RemoteStandaloneFormat {
    Orc,
    Avro,
    Csv,
}

struct RemoteFormatStageRequest<'a> {
    scope: S3ObjectScope,
    relative_key: String,
    session_number: u64,
    format: RemoteStandaloneFormat,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

async fn stage_remote_format_session_with_typed_error(
    request: RemoteFormatStageRequest<'_>,
) -> Result<(InspectionSession, RetainedAudit), SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    request.policy.validate().map_err(|_| {
        remote_operation_error(
            operation_kind,
            request.error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| {
            if error == CaptureFailure::Canceled {
                remote_operation_error_from_access(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteAccessErrorCode::Canceled,
                    None,
                )
            } else {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            }
        })?;
    let permit = request.runtime.open_subject().await.map_err(|_| {
        remote_operation_error(
            operation_kind,
            request.error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            None,
        )
    })?;
    let operation = request
        .scope
        .begin_format_open_read(request.cancellation.clone(), request.runtime.clone());
    *request
        .remote_progress
        .lock()
        .expect("remote format Open progress lock poisoned") = Some(operation.progress_handle());
    let object = operation
        .observe(&request.relative_key)
        .await
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                request.error_scope.clone(),
                error.code(),
                Some(operation.failed_summary()),
            )
        })?;
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                request.error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    let session_id = make_scoped_id("session", request.session_number);
    let source_name = object.source_name(match request.format {
        RemoteStandaloneFormat::Orc => "remote.orc",
        RemoteStandaloneFormat::Avro => "remote.avro",
        RemoteStandaloneFormat::Csv => "remote.csv",
    });
    let source_path = format!("Mounted object · {source_name}");
    let source_revision = make_scoped_id("remote-revision", request.session_number);
    let modified_at = object.modified_at();

    let (mut session, retained) = match request.format {
        RemoteStandaloneFormat::Orc => {
            let input = RemoteRangeInput::new(object.clone(), operation.clone());
            let staged = stage_orc_open(
                input,
                &session_id,
                OrcOpenPolicy::from_budget(&request.policy.orc)
                    .map_err(SessionCommandError::Local)?,
                request.runtime,
            )
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            })?;
            let schema = checked_arrow_reader(
                &staged.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                request.runtime.clone(),
            )
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            })?
            .schema();
            let retained = staged.subject.retained_bytes();
            let overview = OrcFileOverview {
                session_id,
                source_name,
                source_path,
                source_revision,
                modified_at,
                format: staged.subject.overview().clone(),
            };
            (
                InspectionSession::Orc(Arc::new(OrcSession {
                    subject: staged.subject,
                    overview,
                    source: FormatFileSessionSource::Remote {
                        scope: request.scope.clone(),
                        relative_key: request.relative_key.clone(),
                        object: object.clone(),
                        cancellation: request.cancellation.clone(),
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    query_limits: capture_limits(request.policy),
                    open_policy: OrcOpenPolicy::from_budget(&request.policy.orc)
                        .map_err(SessionCommandError::Local)?,
                })),
                retained,
            )
        }
        RemoteStandaloneFormat::Avro => {
            let staged = stage_avro_open(
                RemoteRangeInput::new(object.clone(), operation.clone()),
                &session_id,
                &request.policy.avro,
                request.runtime,
            )
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            })?;
            let blocking_operation = operation.clone();
            let blocking_object = object.clone();
            let avro_policy = request.policy.avro.clone();
            let handle = tokio::runtime::Handle::current();
            let schema = request
                .runtime
                .run_blocking(move || {
                    checked_avro_reader_from_bufread(
                        RemoteBlockingReader::new(blocking_object, blocking_operation, handle),
                        &avro_policy,
                    )
                    .map(|reader| reader.schema())
                })
                .await
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        request.error_scope.clone(),
                        RemoteOperationErrorCode::FormatFailure,
                        Some(operation.failed_summary()),
                    )
                })?;
            let retained = staged.subject.retained_bytes();
            let overview = AvroFileOverview {
                session_id,
                source_name,
                source_path,
                source_revision,
                modified_at,
                format: staged.subject.overview().clone(),
            };
            (
                InspectionSession::Avro(Arc::new(AvroSession {
                    subject: staged.subject,
                    overview,
                    source: FormatFileSessionSource::Remote {
                        scope: request.scope.clone(),
                        relative_key: request.relative_key.clone(),
                        object: object.clone(),
                        cancellation: request.cancellation.clone(),
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    policy: request.policy.avro.clone(),
                    query_limits: capture_limits(request.policy),
                })),
                retained,
            )
        }
        RemoteStandaloneFormat::Csv => {
            if object.len() > request.policy.csv.source_bytes {
                return Err(remote_operation_error(
                    operation_kind,
                    request.error_scope,
                    RemoteOperationErrorCode::AdmissionFailed,
                    Some(operation.failed_summary()),
                ));
            }
            let working_bytes = object.len().min(1024 * 1024);
            let working = request
                .runtime
                .reserve(ResourceDelta::default().working_bytes(working_bytes))
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        request.error_scope.clone(),
                        RemoteOperationErrorCode::AdmissionFailed,
                        Some(operation.failed_summary()),
                    )
                })?;
            let prefix_end = object.len().min(4);
            let prefix = operation
                .read_range(&object, 0..prefix_end)
                .await
                .map_err(|error| {
                    remote_operation_error_from_access(
                        operation_kind,
                        request.error_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    )
                })?;
            let (offset, bom) = csv_bom(&prefix).map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            })?;
            let blocking_object = object.clone();
            let blocking_operation = operation.clone();
            let handle = tokio::runtime::Handle::current();
            let reader = RemoteBlockingReader::new(blocking_object, blocking_operation, handle)
                .with_offset(offset);
            let staged = stage_csv_reader(
                reader,
                object.len(),
                bom,
                &request.policy.csv,
                request.runtime,
            )
            .await
            .map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            })?;
            drop(working);
            let retained = staged.subject.retained_bytes();
            let overview = CsvFileOverview {
                session_id,
                source_name,
                source_path,
                source_revision,
                modified_at,
                format: staged.subject.overview().clone(),
            };
            (
                InspectionSession::Csv(Arc::new(CsvSession {
                    subject: staged.subject,
                    overview,
                    source: FormatFileSessionSource::Remote {
                        scope: request.scope.clone(),
                        relative_key: request.relative_key.clone(),
                        object: object.clone(),
                        cancellation: request.cancellation.clone(),
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                })),
                retained,
            )
        }
    };
    operation
        .validate_current_revision(&object)
        .await
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                request.error_scope.clone(),
                error.code(),
                Some(operation.failed_summary()),
            )
        })?;
    let final_summary = operation.successful_summary();
    let source = match &mut session {
        InspectionSession::Orc(session) => {
            &mut Arc::get_mut(session)
                .expect("new ORC Session is not shared before publication")
                .source
        }
        InspectionSession::Avro(session) => {
            &mut Arc::get_mut(session)
                .expect("new Avro Session is not shared before publication")
                .source
        }
        InspectionSession::Csv(session) => {
            &mut Arc::get_mut(session)
                .expect("new CSV Session is not shared before publication")
                .source
        }
        _ => unreachable!("remote format stage created a non-format Session"),
    };
    if let FormatFileSessionSource::Remote { open_summary, .. } = source {
        **open_summary = final_summary;
    }
    drop(permit);
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                request.error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 1,
    };
    request
        .runtime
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
                request.error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?
        .commit()
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                request.error_scope,
                RemoteOperationErrorCode::AdmissionFailed,
                Some(operation.failed_summary()),
            )
        })?;
    Ok((session, audit))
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

#[allow(clippy::too_many_arguments)]
async fn stage_remote_hudi_child_as_parquet(
    closure: HudiTableClosure,
    table_relative_path: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    let object = closure
        .bound_object(&table_relative_path)
        .map_err(|error| error.to_string())?;
    let scope = closure.scope();
    let operation = scope.begin_open_read(cancellation.clone(), runtime.clone());
    *remote_progress
        .lock()
        .expect("Hudi child Open progress lock poisoned") = Some(operation.progress_handle());
    let (subject, overview) = operation
        .inspect_parquet(&object, session_number, &policy.parquet)
        .await
        .map_err(|error| format!("Could not capture remote Hudi base: {:?}", error.code()))?;
    runtime
        .charge_metadata_source_read(subject.metadata_source_read_bytes())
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
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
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
                relative_key: closure.mount_relative_key(&table_relative_path),
                object,
                cancellation,
                live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            },
        },
        audit,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn stage_remote_delta_child_as_parquet(
    closure: DeltaTableClosure,
    table_relative_path: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    let object = closure
        .bound_object(&table_relative_path)
        .map_err(|error| error.to_string())?;
    let scope = closure.scope();
    let operation = scope.begin_open_read(cancellation.clone(), runtime.clone());
    *remote_progress
        .lock()
        .expect("Delta child Open progress lock poisoned") = Some(operation.progress_handle());
    let (subject, overview) = operation
        .inspect_parquet(&object, session_number, &policy.parquet)
        .await
        .map_err(|error| format!("Could not capture remote Delta child: {:?}", error.code()))?;
    runtime
        .charge_metadata_source_read(subject.metadata_source_read_bytes())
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
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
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
                relative_key: closure.mount_relative_key(&table_relative_path),
                object,
                cancellation,
                live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            },
        },
        audit,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn stage_remote_iceberg_child_as_parquet(
    closure: IcebergTableClosure,
    location: String,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    let (relative_key, object) = closure
        .bound_object_for_location(&location)
        .map_err(|error| error.to_string())?;
    let scope = closure.scope();
    let operation = scope.begin_open_read(cancellation.clone(), runtime.clone());
    *remote_progress
        .lock()
        .expect("Iceberg child Open progress lock poisoned") = Some(operation.progress_handle());
    let (subject, overview) = operation
        .inspect_parquet(&object, session_number, &policy.parquet)
        .await
        .map_err(|error| format!("Could not capture remote Iceberg child: {:?}", error.code()))?;
    runtime
        .charge_metadata_source_read(subject.metadata_source_read_bytes())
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
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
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
async fn stage_remote_paimon_child_as_format(
    closure: PaimonTableClosure,
    table_relative_path: String,
    mount_relative_key: String,
    format: PaimonExternalDataFormat,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
) -> CommandResult<(InspectionSession, RetainedAudit)> {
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
    let operation = scope.begin_format_open_read(cancellation.clone(), runtime.clone());
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let session_id = make_scoped_id("session", session_number);
    let source_name = object.source_name(match format {
        PaimonExternalDataFormat::Orc => "remote.orc",
        PaimonExternalDataFormat::Avro => "remote.avro",
    });
    let source_path = format!("Mounted object · {source_name}");
    let source_revision = make_scoped_id("remote-revision", session_number);
    let modified_at = object.modified_at();
    let (mut session, retained) = match format {
        PaimonExternalDataFormat::Orc => {
            let open_policy = OrcOpenPolicy::from_budget(&policy.orc)?;
            let staged = stage_orc_open(
                RemoteRangeInput::new(object.clone(), operation.clone()),
                &session_id,
                open_policy,
                runtime,
            )
            .await?;
            let schema = checked_arrow_reader(
                &staged.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                runtime.clone(),
            )
            .await?
            .schema();
            let retained = staged.subject.retained_bytes();
            (
                InspectionSession::Orc(Arc::new(OrcSession {
                    overview: OrcFileOverview {
                        session_id,
                        source_name,
                        source_path,
                        source_revision,
                        modified_at,
                        format: staged.subject.overview().clone(),
                    },
                    subject: staged.subject,
                    source: FormatFileSessionSource::Remote {
                        scope,
                        relative_key: mount_relative_key,
                        object: object.clone(),
                        cancellation,
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    query_limits: capture_limits(policy),
                    open_policy,
                })),
                retained,
            )
        }
        PaimonExternalDataFormat::Avro => {
            let staged = stage_avro_open(
                RemoteRangeInput::new(object.clone(), operation.clone()),
                &session_id,
                &policy.avro,
                runtime,
            )
            .await?;
            let blocking_object = object.clone();
            let blocking_operation = operation.clone();
            let avro_policy = policy.avro.clone();
            let handle = tokio::runtime::Handle::current();
            let schema = runtime
                .run_blocking(move || {
                    checked_avro_reader_from_bufread(
                        RemoteBlockingReader::new(blocking_object, blocking_operation, handle),
                        &avro_policy,
                    )
                    .map(|reader| reader.schema())
                })
                .await
                .map_err(|error| error.to_string())?;
            let retained = staged.subject.retained_bytes();
            (
                InspectionSession::Avro(Arc::new(AvroSession {
                    overview: AvroFileOverview {
                        session_id,
                        source_name,
                        source_path,
                        source_revision,
                        modified_at,
                        format: staged.subject.overview().clone(),
                    },
                    subject: staged.subject,
                    source: FormatFileSessionSource::Remote {
                        scope,
                        relative_key: mount_relative_key,
                        object: object.clone(),
                        cancellation,
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    policy: policy.avro.clone(),
                    query_limits: capture_limits(policy),
                })),
                retained,
            )
        }
    };
    operation
        .validate_current_revision(&object)
        .await
        .map_err(|error| error.to_string())?;
    let open_summary = operation.successful_summary();
    let source = match &mut session {
        InspectionSession::Orc(session) => {
            &mut Arc::get_mut(session)
                .expect("new ORC child Session is not shared before publication")
                .source
        }
        InspectionSession::Avro(session) => {
            &mut Arc::get_mut(session)
                .expect("new Avro child Session is not shared before publication")
                .source
        }
        _ => unreachable!("external Paimon child is ORC or Avro"),
    };
    if let FormatFileSessionSource::Remote {
        open_summary: current,
        ..
    } = source
    {
        **current = open_summary;
    }
    drop(subject_permit);
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 1,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1)
                .opaque_handles(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    Ok((session, audit))
}

#[allow(clippy::too_many_arguments)]
async fn stage_remote_iceberg_child_as_format(
    closure: IcebergTableClosure,
    location: String,
    format: PaimonExternalDataFormat,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    cancellation: RemoteReadCancellation,
) -> CommandResult<(InspectionSession, RetainedAudit)> {
    policy.validate()?;
    let subject_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let (relative_key, object) = closure
        .bound_object_for_location(&location)
        .map_err(|error| error.to_string())?;
    let scope = closure.scope();
    let operation = scope.begin_format_open_read(cancellation.clone(), runtime.clone());
    let session_id = make_scoped_id("session", session_number);
    let source_name = object.source_name(match format {
        PaimonExternalDataFormat::Orc => "remote.orc",
        PaimonExternalDataFormat::Avro => "remote.avro",
    });
    let source_path = format!("Mounted object · {source_name}");
    let source_revision = make_scoped_id("remote-revision", session_number);
    let modified_at = object.modified_at();
    let (mut session, retained) = match format {
        PaimonExternalDataFormat::Orc => {
            let open_policy = OrcOpenPolicy::from_budget(&policy.orc)?;
            let staged = stage_orc_open(
                RemoteRangeInput::new(object.clone(), operation.clone()),
                &session_id,
                open_policy,
                runtime,
            )
            .await?;
            let schema = checked_arrow_reader(
                &staged.subject,
                RemoteRangeInput::new(object.clone(), operation.clone()),
                runtime.clone(),
            )
            .await?
            .schema();
            let retained = staged.subject.retained_bytes();
            (
                InspectionSession::Orc(Arc::new(OrcSession {
                    overview: OrcFileOverview {
                        session_id,
                        source_name,
                        source_path,
                        source_revision,
                        modified_at,
                        format: staged.subject.overview().clone(),
                    },
                    subject: staged.subject,
                    source: FormatFileSessionSource::Remote {
                        scope,
                        relative_key,
                        object: object.clone(),
                        cancellation,
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    query_limits: capture_limits(policy),
                    open_policy,
                })),
                retained,
            )
        }
        PaimonExternalDataFormat::Avro => {
            let staged = stage_avro_open(
                RemoteRangeInput::new(object.clone(), operation.clone()),
                &session_id,
                &policy.avro,
                runtime,
            )
            .await?;
            let blocking_object = object.clone();
            let blocking_operation = operation.clone();
            let avro_policy = policy.avro.clone();
            let handle = tokio::runtime::Handle::current();
            let schema = runtime
                .run_blocking(move || {
                    checked_avro_reader_from_bufread(
                        RemoteBlockingReader::new(blocking_object, blocking_operation, handle),
                        &avro_policy,
                    )
                    .map(|reader| reader.schema())
                })
                .await
                .map_err(|error| error.to_string())?;
            let retained = staged.subject.retained_bytes();
            (
                InspectionSession::Avro(Arc::new(AvroSession {
                    overview: AvroFileOverview {
                        session_id,
                        source_name,
                        source_path,
                        source_revision,
                        modified_at,
                        format: staged.subject.overview().clone(),
                    },
                    subject: staged.subject,
                    source: FormatFileSessionSource::Remote {
                        scope,
                        relative_key,
                        object: object.clone(),
                        cancellation,
                        live_read_failure: Arc::new(std::sync::Mutex::new(None)),
                        open_summary: Box::new(operation.successful_summary()),
                    },
                    schema,
                    policy: policy.avro.clone(),
                    query_limits: capture_limits(policy),
                })),
                retained,
            )
        }
    };
    operation
        .validate_current_revision(&object)
        .await
        .map_err(|error| error.to_string())?;
    let open_summary = operation.successful_summary();
    let source = match &mut session {
        InspectionSession::Orc(session) => {
            &mut Arc::get_mut(session)
                .expect("new ORC child Session is not shared before publication")
                .source
        }
        InspectionSession::Avro(session) => {
            &mut Arc::get_mut(session)
                .expect("new Avro child Session is not shared before publication")
                .source
        }
        _ => unreachable!("external Iceberg child is ORC or Avro"),
    };
    if let FormatFileSessionSource::Remote {
        open_summary: current,
        ..
    } = source
    {
        **current = open_summary;
    }
    drop(subject_permit);
    let audit = RetainedAudit {
        retained_bytes: retained,
        witnessed_subjects: 1,
        provider_paths: 1,
        opaque_handles: 0,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    Ok((session, audit))
}

#[derive(Default)]
struct PaimonPhysicalFamilyAdmission {
    orc_normalized_records: u64,
    orc_user_metadata_entries: u64,
    orc_string_bytes: u64,
    avro_blocks: u64,
    avro_schema_nodes: u64,
    avro_metadata_entries: u64,
    avro_string_bytes: u64,
}

impl PaimonPhysicalFamilyAdmission {
    fn admit_orc(
        &mut self,
        subject: &OrcSubject,
        policy: &prisena_model::PaimonPhysicalStructureBudget,
    ) -> CommandResult<()> {
        let overview = subject.overview();
        let records = u64::try_from(overview.normalized_records)
            .map_err(|_| "Paimon ORC normalized-record count overflow".to_owned())?;
        let metadata = u64::try_from(overview.user_metadata_entries)
            .map_err(|_| "Paimon ORC metadata-entry count overflow".to_owned())?;
        if records > policy.orc.normalized_records_per_subject
            || u64::try_from(overview.type_count).unwrap_or(u64::MAX)
                > policy.orc.logical_type_nodes_per_subject
            || metadata > policy.orc.user_metadata_entries_per_subject
            || overview.owned_string_bytes > policy.orc.string_bytes_per_subject
        {
            return Err("Paimon ORC subject exceeds its physical-structure policy".to_owned());
        }
        self.orc_normalized_records = self
            .orc_normalized_records
            .checked_add(records)
            .ok_or_else(|| "Paimon ORC family count overflow".to_owned())?;
        self.orc_user_metadata_entries = self
            .orc_user_metadata_entries
            .checked_add(metadata)
            .ok_or_else(|| "Paimon ORC family count overflow".to_owned())?;
        self.orc_string_bytes = self
            .orc_string_bytes
            .checked_add(overview.owned_string_bytes)
            .ok_or_else(|| "Paimon ORC family byte count overflow".to_owned())?;
        if self.orc_normalized_records > policy.orc.normalized_records
            || self.orc_user_metadata_entries > policy.orc.user_metadata_entries_per_family
            || self.orc_string_bytes > policy.orc.string_bytes_per_family
        {
            return Err("Paimon ORC family exceeds its physical-structure policy".to_owned());
        }
        Ok(())
    }

    fn admit_avro(
        &mut self,
        subject: &AvroSubject,
        policy: &prisena_model::PaimonPhysicalStructureBudget,
    ) -> CommandResult<()> {
        let overview = subject.overview();
        let blocks = u64::try_from(overview.block_count)
            .map_err(|_| "Paimon Avro Block count overflow".to_owned())?;
        let schema = u64::try_from(overview.schema_node_count)
            .map_err(|_| "Paimon Avro Schema-node count overflow".to_owned())?;
        let metadata = u64::try_from(overview.metadata_entry_count)
            .map_err(|_| "Paimon Avro metadata-entry count overflow".to_owned())?;
        if blocks > policy.avro.blocks_per_subject
            || schema > policy.avro.schema_nodes_per_subject
            || metadata > policy.avro.metadata_entries_per_subject
            || overview.owned_string_bytes > policy.avro.string_bytes_per_subject
        {
            return Err("Paimon Avro subject exceeds its physical-structure policy".to_owned());
        }
        self.avro_blocks = self
            .avro_blocks
            .checked_add(blocks)
            .ok_or_else(|| "Paimon Avro family count overflow".to_owned())?;
        self.avro_schema_nodes = self
            .avro_schema_nodes
            .checked_add(schema)
            .ok_or_else(|| "Paimon Avro family count overflow".to_owned())?;
        self.avro_metadata_entries = self
            .avro_metadata_entries
            .checked_add(metadata)
            .ok_or_else(|| "Paimon Avro family count overflow".to_owned())?;
        self.avro_string_bytes = self
            .avro_string_bytes
            .checked_add(overview.owned_string_bytes)
            .ok_or_else(|| "Paimon Avro family byte count overflow".to_owned())?;
        if self.avro_blocks > policy.avro.blocks
            || self.avro_schema_nodes > policy.avro.schema_nodes_per_family
            || self.avro_metadata_entries > policy.avro.metadata_entries_per_family
            || self.avro_string_bytes > policy.avro.string_bytes_per_family
        {
            return Err("Paimon Avro family exceeds its physical-structure policy".to_owned());
        }
        Ok(())
    }
}

async fn stage_delta_session(
    table_root: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(DeltaInspectionSession, PublicationAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let canonical_root = tokio::fs::canonicalize(&table_root)
        .await
        .map_err(|error| format!("Could not resolve Delta table root: {error}"))?;
    if !tokio::fs::metadata(&canonical_root)
        .await
        .map_err(|error| format!("Could not inspect Delta table root: {error}"))?
        .is_dir()
    {
        return Err("The selected Delta table root is not a directory".to_owned());
    }
    let limits = delta_open_limits(policy)?;
    let selection_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let selection = prisena_delta::select_current_local(DeltaCurrentLocalOpen {
        table_root: canonical_root.clone(),
        limits,
    })
    .await
    .map_err(|error| error.to_string())?;
    drop(selection_permit);
    let selected_version = selection.version().as_str().to_owned();
    let selected_fingerprint = selection.log_fingerprint().to_owned();
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let open_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let table = prisena_delta::open_selected_local(selection)
        .await
        .map_err(|error| error.to_string())?;
    drop(open_permit);
    let root = table.root();
    if root.bound_version.version.as_str() != selected_version
        || root.bound_version.log_fingerprint != selected_fingerprint
    {
        return Err("Delta selected and opened Log Versions disagree".to_owned());
    }
    let format_audit = table
        .remeasure_retained_audit()
        .map_err(|error| error.to_string())?;
    if !format_audit.agrees {
        return Err("Delta retained-resource audit disagrees before child capture".to_owned());
    }
    let delta_resources = delta_resource_vector(format_audit.measured);
    runtime
        .charge_metadata_source_read(delta_resources.provider_inventory_bytes)
        .map_err(|error| error.to_string())?;
    let members = table.member_subjects().cloned().collect::<Vec<_>>();
    let member_total = u64::try_from(members.len()).unwrap_or(u64::MAX);
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(member_total),
        })
        .map_err(|error| error.to_string())?;
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in members.into_iter().enumerate() {
        if !matches!(
            member.role,
            DeltaMemberRole::Data | DeltaMemberRole::ChangeDataFeed
        ) {
            return Err("Delta member role is not admitted as a Parquet child".to_owned());
        }
        let child_sequence = session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| "Delta child Session sequence overflowed".to_owned())?;
        let (child, _) =
            stage_parquet_session(member.canonical_path, child_sequence, policy, runtime).await?;
        parquet_children.insert(member.file_reference, Arc::new(child));
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::CapturingChildren,
                completed_units: u64::try_from(ordinal + 1).unwrap_or(u64::MAX),
                total_units: Some(member_total),
            })
            .map_err(|error| error.to_string())?;
    }
    table.validate_provider_inventory()?;
    let source_name = canonical_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical_root.display().to_string());
    let log_metadata = tokio::fs::metadata(canonical_root.join("_delta_log"))
        .await
        .map_err(|error| format!("Could not inspect Delta log directory: {error}"))?;
    let modified_at = log_metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|error| format!("Could not read Delta log modification time: {error}"))?;
    let overview = DeltaFileOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: canonical_root.display().to_string(),
        source_revision: format!(
            "delta·{}·version·{}",
            root.bound_version
                .log_fingerprint
                .trim_start_matches("sha256:")
                .chars()
                .take(12)
                .collect::<String>(),
            root.bound_version.version.as_str()
        ),
        file_size: delta_resources.provider_inventory_bytes,
        modified_at,
        format: root,
    };
    let session = DeltaInspectionSession {
        format: DeltaSessionFormat::Local(Arc::new(table)),
        source: DeltaSessionSource::Local {
            table_root: canonical_root,
        },
        open_limits: limits,
        overview,
        parquet_children,
    };
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let format_retained = RetainedAudit {
        retained_bytes: format_audit.retained_bytes,
        witnessed_subjects: format_audit.witnessed_subjects,
        provider_paths: format_audit.provider_paths,
        opaque_handles: format_audit.opaque_handles,
    };
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(format_retained.retained_bytes)
                .witnessed_subjects(format_retained.witnessed_subjects)
                .provider_paths(format_retained.provider_paths)
                .opaque_handles(format_retained.opaque_handles)
                .delta(delta_resources),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    let audit = session.remeasure_publication_audit()?;
    Ok((session, audit))
}

fn delta_open_limits(policy: &OpenBudgetPolicy) -> CommandResult<DeltaOpenLimits> {
    let delta = &policy.delta;
    let usize_limit = |name: &str, value: u64| {
        usize::try_from(value).map_err(|_| format!("Delta Open limit `{name}` does not fit usize"))
    };
    Ok(DeltaOpenLimits {
        log_artifacts: usize_limit("logArtifacts", delta.log_artifacts)?,
        log_bytes: delta.log_bytes,
        raw_artifact_bytes_each: delta.raw_artifact_bytes_each,
        action_occurrences: usize_limit("actionOccurrences", delta.action_occurrences)?,
        active_files: usize_limit("activeFiles", delta.active_files)?,
        tombstones: usize_limit("tombstones", delta.tombstones)?,
        deletion_vectors: usize_limit("deletionVectors", delta.deletion_vectors)?,
        provider_inventory_entries: usize_limit(
            "providerInventoryEntries",
            delta.provider_inventory_entries,
        )?,
        provider_inventory_bytes: delta.provider_inventory_bytes,
        retained_bytes: delta.retained_bytes,
        page_size: usize_limit("pageSize", delta.page_size)?,
    })
}

async fn stage_hudi_session(
    table_root: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(HudiInspectionSession, PublicationAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let canonical_root = tokio::fs::canonicalize(&table_root)
        .await
        .map_err(|error| format!("Could not resolve Hudi table root: {error}"))?;
    if !tokio::fs::metadata(&canonical_root)
        .await
        .map_err(|error| format!("Could not inspect Hudi table root: {error}"))?
        .is_dir()
    {
        return Err("The selected Hudi table root is not a directory".to_owned());
    }
    let properties = canonical_root.join(".hoodie/hoodie.properties");
    if !tokio::fs::metadata(&properties)
        .await
        .map_err(|error| format!("Could not inspect Hudi hoodie.properties: {error}"))?
        .is_file()
    {
        return Err("The selected directory is not a Hudi table".to_owned());
    }
    let local_entry_limit = usize::try_from(policy.hudi.provider_paths)
        .map_err(|_| "Hudi providerPaths limit does not fit usize".to_owned())?;
    let store = Arc::new(HudiLocalObjectStore::new(
        canonical_root.clone(),
        local_entry_limit,
    )?);
    let object_store: Arc<dyn object_store::ObjectStore> = store;
    let base_uri = url::Url::from_directory_path(&canonical_root)
        .map_err(|_| "Could not map the Hudi table root to a file URI".to_owned())?
        .to_string();
    let format_workbench =
        HudiFormatWorkbench::new(base_uri, object_store, hudi_open_policy(policy)?)
            .map_err(|error| error.to_string())?;
    let selection_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let selection = format_workbench
        .select_current()
        .await
        .map_err(|error| error.to_string())?;
    drop(selection_permit);
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let open_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let arena = format_workbench
        .open_selected(selection.as_str())
        .await
        .map_err(|error| error.to_string())?;
    drop(open_permit);
    runtime
        .charge_metadata_source_read(arena.metadata_source_read_bytes)
        .map_err(|error| error.to_string())?;
    let hudi_resources = hudi_resource_vector(arena.resource_account.numeric.clone());
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(hudi_resources.active_base_files),
        })
        .map_err(|error| error.to_string())?;
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in arena.active_base_files.iter().cloned().enumerate() {
        if !member.format.eq_ignore_ascii_case("parquet") {
            return Err("Hudi active base-file member is not Parquet".to_owned());
        }
        let path = canonical_root.join(&member.relative_path);
        let canonical_member = tokio::fs::canonicalize(&path)
            .await
            .map_err(|error| format!("Could not resolve Hudi base member: {error}"))?;
        if !canonical_member.starts_with(&canonical_root) {
            return Err("Hudi active base member escapes the authorized root".to_owned());
        }
        let child_sequence = session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| "Hudi child Session sequence overflowed".to_owned())?;
        let (child, _) =
            stage_parquet_session(canonical_member, child_sequence, policy, runtime).await?;
        parquet_children.insert(member.file_ref, Arc::new(child));
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::CapturingChildren,
                completed_units: u64::try_from(ordinal + 1).unwrap_or(u64::MAX),
                total_units: Some(hudi_resources.active_base_files),
            })
            .map_err(|error| error.to_string())?;
    }
    arena
        .validate_provider_inventory_revisions()
        .await
        .map_err(|error| error.to_string())?;
    let root = arena.root();
    let source_name = canonical_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical_root.display().to_string());
    let root_metadata = tokio::fs::metadata(canonical_root.join(".hoodie"))
        .await
        .map_err(|error| format!("Could not inspect Hudi metadata directory: {error}"))?;
    let modified_at = root_metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|error| format!("Could not read Hudi metadata modification time: {error}"))?;
    let file_size = root
        .provider_inventory
        .entries
        .iter()
        .try_fold(0_u64, |total, entry| {
            let bytes = entry.bytes.parse::<u64>().ok()?;
            total.checked_add(bytes)
        })
        .ok_or_else(|| "Hudi provider inventory byte count overflowed".to_owned())?;
    let overview = HudiFileOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: canonical_root.display().to_string(),
        source_revision: format!(
            "hudi·{}·instant·{}",
            root.fingerprints
                .closure_sha256
                .chars()
                .take(12)
                .collect::<String>(),
            root.bound_instant.requested_time
        ),
        file_size,
        modified_at,
        format: root,
    };
    let session = HudiInspectionSession {
        format: arena,
        source: HudiSessionSource::Local {
            table_root: canonical_root,
        },
        overview,
        parquet_children,
    };
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(hudi_resources.retained_bytes)
                .witnessed_subjects(hudi_resources.witnessed_subjects)
                .provider_paths(hudi_resources.provider_paths)
                .opaque_handles(hudi_resources.opaque_handles)
                .hudi(hudi_resources),
        )
        .map_err(|error| error.to_string())?
        .commit()
        .map_err(|error| error.to_string())?;
    let audit = session.remeasure_publication_audit()?;
    Ok((session, audit))
}

fn hudi_open_policy(policy: &OpenBudgetPolicy) -> CommandResult<HudiOpenPolicy> {
    let hudi = &policy.hudi;
    Ok(HudiOpenPolicy {
        max_objects: hudi.provider_paths,
        max_evidence_bytes: hudi.evidence_bytes,
        max_single_evidence_object_bytes: hudi.single_evidence_object_bytes,
        max_timeline_occurrences: hudi.timeline_occurrences,
        max_file_slices: hudi.file_slices,
        max_log_files: hudi.log_files,
        max_log_blocks: hudi.log_blocks,
        max_log_metadata_entries: hudi.log_metadata_entries,
        max_log_metadata_value_bytes: hudi.log_metadata_value_bytes,
        max_log_metadata_bytes: hudi.log_metadata_bytes,
        max_compacted_block_times: hudi.compacted_block_times,
        max_raw_value_bytes: hudi.raw_value_bytes,
        max_page_size: hudi.page_size,
    })
}

async fn stage_iceberg_session(
    authorized_root: PathBuf,
    metadata_json: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(IcebergInspectionSession, PublicationAudit)> {
    policy.validate()?;
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let canonical_root = tokio::fs::canonicalize(&authorized_root)
        .await
        .map_err(|error| format!("Could not resolve Iceberg authorized root: {error}"))?;
    let canonical_metadata = tokio::fs::canonicalize(&metadata_json)
        .await
        .map_err(|error| format!("Could not resolve Iceberg metadata JSON: {error}"))?;
    let metadata = tokio::fs::metadata(&canonical_metadata)
        .await
        .map_err(|error| format!("Could not inspect Iceberg metadata JSON: {error}"))?;
    if !metadata.is_file() {
        return Err("The selected Iceberg metadata JSON is not a regular file".to_owned());
    }
    let metadata_stamp = file_stamp(&metadata)?;
    let limits = iceberg_open_limits(policy)?;
    let selection_request = IcebergCurrentLocalOpen {
        authorized_root: canonical_root.clone(),
        metadata_json: canonical_metadata.clone(),
        limits,
    };
    let selection_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let selection_runtime = runtime.clone();
    let selection = selection_runtime
        .run_blocking(move || {
            IcebergTable::select_current_local(selection_request).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())?;
    drop(selection_permit);
    let selected_snapshot_id = selection.selected_snapshot_id();
    let selected_metadata_sha256 = selection.metadata_sha256().to_owned();
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| error.to_string())?;
    let open_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let open_runtime = runtime.clone();
    let table = open_runtime
        .run_blocking(move || {
            IcebergTable::open_selected_local(selection).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())?;
    drop(open_permit);
    let format_audit = table
        .remeasure_retained_audit()
        .map_err(|error| error.to_string())?;
    if !format_audit.agrees {
        return Err("Iceberg retained-resource audit disagrees before child capture".to_owned());
    }
    runtime
        .charge_metadata_source_read(
            format_audit
                .measured
                .metadata_bytes
                .checked_add(format_audit.measured.manifest_list_bytes)
                .and_then(|value| value.checked_add(format_audit.measured.manifest_bytes))
                .ok_or_else(|| "Iceberg metadata source-read accounting overflowed".to_owned())?,
        )
        .map_err(|error| error.to_string())?;

    let members = table.active_member_subjects().cloned().collect::<Vec<_>>();
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(u64::try_from(members.len()).unwrap_or(u64::MAX)),
        })
        .map_err(|error| error.to_string())?;
    let mut parquet_children = BTreeMap::new();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    for (ordinal, member) in members.into_iter().enumerate() {
        let child_sequence = session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| "Iceberg child Session sequence overflowed".to_owned())?;
        match member.member.format {
            IcebergMemberFormat::Parquet => {
                let (child, _) = stage_parquet_session(
                    member.member.canonical_path,
                    child_sequence,
                    policy,
                    runtime,
                )
                .await?;
                parquet_children.insert(member.file_ref, Arc::new(child));
            }
            IcebergMemberFormat::Orc => {
                let (child, _) = stage_orc_session(
                    member.member.canonical_path,
                    child_sequence,
                    policy,
                    runtime,
                )
                .await?;
                orc_children.insert(member.file_ref, Arc::new(child));
            }
            IcebergMemberFormat::Avro => {
                let (child, _) = stage_avro_session(
                    member.member.canonical_path,
                    child_sequence,
                    policy,
                    runtime,
                )
                .await?;
                avro_children.insert(member.file_ref, Arc::new(child));
            }
            IcebergMemberFormat::Puffin => {
                return Err(
                    "Iceberg Puffin members are not admitted by this local slice".to_owned(),
                );
            }
        }
        runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::CapturingChildren,
                completed_units: u64::try_from(ordinal + 1).unwrap_or(u64::MAX),
                total_units: Some(format_audit.measured.active_file_references),
            })
            .map_err(|error| error.to_string())?;
    }

    let source_name = canonical_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical_root.display().to_string());
    let modified_at = metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|error| format!("Could not read Iceberg metadata modification time: {error}"))?;
    let format_overview = table.overview();
    if format_overview.bound_snapshot.snapshot_id != selected_snapshot_id.to_string()
        || format_overview.bound_snapshot.metadata_sha256 != selected_metadata_sha256
    {
        return Err("Iceberg selected and opened metadata revisions disagree".to_owned());
    }
    let overview = IcebergFileOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: canonical_metadata.display().to_string(),
        source_revision: format!(
            "iceberg·{}·snapshot·{}",
            &selected_metadata_sha256[..12],
            selected_snapshot_id
        ),
        file_size: metadata.len(),
        modified_at,
        format: format_overview,
    };
    let session = IcebergInspectionSession {
        format: Arc::new(table),
        source: IcebergSessionSource::Local {
            authorized_root: canonical_root,
            metadata_json: canonical_metadata,
            metadata_stamp,
        },
        overview,
        parquet_children,
        orc_children,
        avro_children,
    };
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let audit = session.remeasure_publication_audit()?;
    let reservation = runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(format_audit.retained_bytes)
                .witnessed_subjects(format_audit.witnessed_subjects)
                .provider_paths(format_audit.provider_paths)
                .opaque_handles(format_audit.opaque_handles)
                .iceberg(iceberg_resource_vector(format_audit.measured)),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((session, audit))
}

fn iceberg_open_limits(
    policy: &OpenBudgetPolicy,
) -> CommandResult<prisena_iceberg::IcebergOpenLimits> {
    let iceberg = &policy.iceberg;
    let usize_limit = |name: &str, value: u64| {
        usize::try_from(value)
            .map_err(|_| format!("Iceberg Open limit `{name}` does not fit usize"))
    };
    Ok(prisena_iceberg::IcebergOpenLimits {
        metadata_bytes: iceberg.metadata_bytes,
        manifest_list_bytes: iceberg.manifest_list_bytes,
        manifest_bytes_each: iceberg.manifest_bytes_each,
        total_manifest_bytes: iceberg.total_manifest_bytes,
        manifest_count: usize_limit("manifestOccurrences", iceberg.manifest_occurrences)?,
        entry_count: usize_limit("manifestEntries", iceberg.manifest_entries)?,
        schema_fields: usize_limit("schemaFields", iceberg.schema_fields)?,
        partition_specs: usize_limit("partitionSpecs", iceberg.partition_specs)?,
        partition_spec_fields: usize_limit("partitionFields", iceberg.partition_fields)?,
        sort_orders: usize_limit("sortOrders", iceberg.sort_orders)?,
        sort_fields: usize_limit("sortFields", iceberg.sort_fields)?,
        snapshot_summary_entries: usize_limit(
            "snapshotSummaryEntries",
            iceberg.snapshot_summary_entries,
        )?,
    })
}

async fn stage_paimon_session(
    table_dir: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(PaimonInspectionSession, PublicationAudit)> {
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

    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    let mut external_retained_bytes = 0_u64;
    let mut external_witnessed_subjects = 0_u64;
    let mut physical_admission = PaimonPhysicalFamilyAdmission::default();
    let mut external_provider_paths = 0_u64;
    for (ordinal, (reference, external)) in session.external_data_files().into_iter().enumerate() {
        let child_sequence = session_number
            .checked_mul(100_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| "Paimon external child sequence overflowed".to_owned())?;
        let (retained, witnessed, paths) = match external.format {
            PaimonExternalDataFormat::Orc => {
                let (child, audit) =
                    stage_orc_session(external.path, child_sequence, policy, runtime).await?;
                physical_admission.admit_orc(&child.subject, &policy.paimon.physical_structure)?;
                orc_children.insert(reference, Arc::new(child));
                (
                    audit.retained_bytes,
                    audit.witnessed_subjects,
                    audit.provider_paths,
                )
            }
            PaimonExternalDataFormat::Avro => {
                let (child, audit) =
                    stage_avro_session(external.path, child_sequence, policy, runtime).await?;
                physical_admission.admit_avro(&child.subject, &policy.paimon.physical_structure)?;
                avro_children.insert(reference, Arc::new(child));
                (
                    audit.retained_bytes,
                    audit.witnessed_subjects,
                    audit.provider_paths,
                )
            }
        };
        external_retained_bytes = external_retained_bytes
            .checked_add(retained)
            .ok_or_else(|| "Paimon external child retained bytes overflowed".to_owned())?;
        external_witnessed_subjects = external_witnessed_subjects
            .checked_add(witnessed)
            .ok_or_else(|| "Paimon external child subject count overflowed".to_owned())?;
        external_provider_paths = external_provider_paths
            .checked_add(paths)
            .ok_or_else(|| "Paimon external child path count overflowed".to_owned())?;
    }
    if external_retained_bytes > policy.paimon.physical_structure.retained_bytes {
        return Err(format!(
            "Paimon external child structure needs {external_retained_bytes} retained bytes, limit {}",
            policy.paimon.physical_structure.retained_bytes
        ));
    }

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
    let format_retained = RetainedAudit {
        retained_bytes: measurement.retained_bytes,
        witnessed_subjects: measurement.witnessed_subjects,
        provider_paths: measurement.provider_paths,
        opaque_handles: measurement.opaque_handles,
    };
    let audit = PublicationAudit {
        retained: RetainedAudit {
            retained_bytes: format_retained
                .retained_bytes
                .checked_add(external_retained_bytes)
                .ok_or_else(|| "Paimon retained audit overflowed".to_owned())?,
            witnessed_subjects: format_retained
                .witnessed_subjects
                .checked_add(external_witnessed_subjects)
                .ok_or_else(|| "Paimon witnessed-subject audit overflowed".to_owned())?,
            provider_paths: format_retained
                .provider_paths
                .checked_add(external_provider_paths)
                .ok_or_else(|| "Paimon provider-path audit overflowed".to_owned())?,
            opaque_handles: format_retained.opaque_handles,
        },
        paimon_resources: measurement.paimon_resources,
        iceberg_resources: IcebergResourceVector::default(),
        delta_resources: DeltaResourceVector::default(),
        hudi_resources: HudiResourceVector::default(),
    };
    let paimon_resources = audit.paimon_resources;
    let current_revision_bytes = paimon_resources.current_revision_retained_bytes;
    let base_retained_bytes = format_retained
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
                .witnessed_subjects(format_retained.witnessed_subjects)
                .provider_paths(format_retained.provider_paths)
                .opaque_handles(format_retained.opaque_handles)
                .paimon(base_paimon_resources),
        )
        .map_err(|error| error.to_string())?;
    reservation.commit().map_err(|error| error.to_string())?;
    Ok((
        PaimonInspectionSession {
            format: Arc::new(session),
            source: PaimonSessionSource::Local,
            orc_children,
            avro_children,
        },
        audit,
    ))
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

struct RemoteHudiStageRequest<'a> {
    scope: S3ObjectScope,
    table_relative_prefix: String,
    session_number: u64,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

struct RemoteDeltaStageRequest<'a> {
    scope: S3ObjectScope,
    table_relative_prefix: String,
    session_number: u64,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

struct RemoteIcebergStageRequest<'a> {
    scope: S3ObjectScope,
    metadata_relative_key: String,
    session_number: u64,
    policy: &'a OpenBudgetPolicy,
    runtime: &'a CaptureRuntime,
    cancellation: RemoteReadCancellation,
    remote_progress: &'a Arc<std::sync::Mutex<Option<RemoteReadProgressHandle>>>,
    error_scope: String,
}

fn remote_iceberg_stage_error(capture: &IcebergTableCapture, scope: String) -> SessionCommandError {
    match capture.last_error_code() {
        Some(code) => remote_operation_error_from_access(
            RemoteSessionOperation::Open,
            scope,
            code,
            Some(capture.failed_summary()),
        ),
        None => remote_operation_error(
            RemoteSessionOperation::Open,
            scope,
            RemoteOperationErrorCode::FormatFailure,
            Some(capture.failed_summary()),
        ),
    }
}

async fn stage_remote_iceberg_session_with_typed_error(
    request: RemoteIcebergStageRequest<'_>,
) -> Result<(IcebergInspectionSession, PublicationAudit), SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    request
        .policy
        .validate()
        .map_err(SessionCommandError::Local)?;
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| {
            if error == CaptureFailure::Canceled {
                remote_operation_error_from_access(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteAccessErrorCode::Canceled,
                    None,
                )
            } else {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            }
        })?;
    let closure_budget = prisena_model::PaimonRemoteClosureBudget {
        positive_object_revisions: request.policy.iceberg.positive_object_revisions,
        negative_observations: request.policy.iceberg.negative_observations,
        closure_members: request.policy.iceberg.closure_members,
        retained_bytes: request.policy.iceberg.remote_closure_retained_bytes,
    };
    let capture = request
        .scope
        .begin_iceberg_table_capture(
            &request.metadata_relative_key,
            request.cancellation.clone(),
            request.runtime.clone(),
            closure_budget,
            request.policy.common.deadline_millis,
            request.policy.common.deadline_millis / 4,
        )
        .await
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                request.error_scope.clone(),
                error.code(),
                None,
            )
        })?;
    *request
        .remote_progress
        .lock()
        .expect("Open remote Iceberg progress lock poisoned") = Some(capture.progress_handle());
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                request.error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(capture.failed_summary()),
            )
        })?;
    let mut stage_request = IcebergRemoteStageOpen::new(
        capture.authorized_prefix(),
        capture.metadata_object(),
        capture.metadata_bytes(),
        capture.remote_store(),
    );
    stage_request.limits =
        iceberg_open_limits(request.policy).map_err(SessionCommandError::Local)?;
    let selection = IcebergTable::select_current_remote_stage(stage_request)
        .map_err(|_| remote_iceberg_stage_error(&capture, request.error_scope.clone()))?;
    let staged = IcebergTable::stage_remote_open(selection)
        .await
        .map_err(|_| remote_iceberg_stage_error(&capture, request.error_scope.clone()))?;
    let capture_summary = capture.clone();
    let closure = capture.freeze().await.map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            request.error_scope.clone(),
            error.code(),
            Some(capture_summary.failed_summary()),
        )
    })?;
    let table = IcebergTable::seal_staged_remote(staged)
        .await
        .map_err(|_| remote_iceberg_stage_error(&capture_summary, request.error_scope.clone()))?;
    let format_audit = table
        .remeasure_retained_audit()
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    if !format_audit.agrees {
        return Err(SessionCommandError::Local(
            "Iceberg retained-resource audit disagrees before remote child capture".to_owned(),
        ));
    }

    let mut parquet_children = BTreeMap::new();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    let members = table
        .active_remote_member_subjects()
        .cloned()
        .collect::<Vec<_>>();
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(u64::try_from(members.len()).unwrap_or(u64::MAX)),
        })
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    for (ordinal, member) in members.into_iter().enumerate() {
        let child_sequence = request
            .session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| {
                SessionCommandError::Local("Iceberg remote child sequence overflowed".to_owned())
            })?;
        match member.member.format {
            IcebergMemberFormat::Parquet => {
                let (child, _) = stage_remote_iceberg_child_as_parquet(
                    closure.clone(),
                    member.member.location,
                    child_sequence,
                    request.policy,
                    request.runtime,
                    request.cancellation.clone(),
                    request.remote_progress,
                )
                .await
                .map_err(SessionCommandError::Local)?;
                parquet_children.insert(member.file_ref, Arc::new(child));
            }
            IcebergMemberFormat::Orc => {
                let (child, _) = stage_remote_iceberg_child_as_format(
                    closure.clone(),
                    member.member.location,
                    PaimonExternalDataFormat::Orc,
                    child_sequence,
                    request.policy,
                    request.runtime,
                    request.cancellation.clone(),
                )
                .await
                .map_err(SessionCommandError::Local)?;
                let InspectionSession::Orc(child) = child else {
                    unreachable!("Iceberg ORC child staging returns ORC")
                };
                orc_children.insert(member.file_ref, child);
            }
            IcebergMemberFormat::Avro => {
                let (child, _) = stage_remote_iceberg_child_as_format(
                    closure.clone(),
                    member.member.location,
                    PaimonExternalDataFormat::Avro,
                    child_sequence,
                    request.policy,
                    request.runtime,
                    request.cancellation.clone(),
                )
                .await
                .map_err(SessionCommandError::Local)?;
                let InspectionSession::Avro(child) = child else {
                    unreachable!("Iceberg Avro child staging returns Avro")
                };
                avro_children.insert(member.file_ref, child);
            }
            IcebergMemberFormat::Puffin => {
                return Err(SessionCommandError::Local(
                    "Iceberg Puffin members are not admitted".to_owned(),
                ));
            }
        }
    }

    let metadata = closure
        .bound_object_for_location(&table.overview().metadata_location)
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                request.error_scope.clone(),
                error.code(),
                Some(capture_summary.successful_summary()),
            )
        })?
        .1;
    let format_overview = table.overview();
    let metadata_sha = &format_overview.bound_snapshot.metadata_sha256;
    let overview = IcebergFileOverview {
        session_id: make_scoped_id("session", request.session_number),
        source_name: metadata.source_name("metadata.json"),
        source_path: format_overview.metadata_location.clone(),
        source_revision: format!(
            "iceberg·{}·snapshot·{}",
            &metadata_sha[..12],
            format_overview.bound_snapshot.snapshot_id
        ),
        file_size: metadata.len(),
        modified_at: metadata.modified_at(),
        format: format_overview,
    };
    let open_summary = capture_summary.successful_summary();
    let session = IcebergInspectionSession {
        format: Arc::new(table),
        source: IcebergSessionSource::Remote {
            metadata_relative_key: request.metadata_relative_key,
            closure,
            cancellation: request.cancellation,
            live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            open_summary: Box::new(open_summary),
        },
        overview,
        parquet_children,
        orc_children,
        avro_children,
    };
    let closure_audit = match &session.source {
        IcebergSessionSource::Remote { closure, .. } => closure
            .retained_audit()
            .map_err(|error| SessionCommandError::Local(error.to_string()))?,
        IcebergSessionSource::Local { .. } => unreachable!(),
    };
    let format_closure = session
        .format
        .remeasure_remote_closure_audit()
        .map_err(|error| SessionCommandError::Local(error.to_string()))?
        .ok_or_else(|| {
            SessionCommandError::Local("Remote Iceberg arena has no closure audit".to_owned())
        })?;
    if !format_closure.agrees
        || format_closure.measured.positive_object_revisions
            != closure_audit.positive_object_revisions
        || format_closure.measured.negative_absence_observations
            != closure_audit.negative_absence_observations
    {
        return Err(SessionCommandError::Local(
            "Iceberg format and native authority closure accounts disagree".to_owned(),
        ));
    }
    let mut resources = iceberg_resource_vector(format_audit.measured);
    resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
    resources.positive_object_revisions = closure_audit.positive_object_revisions;
    resources.negative_observations = closure_audit.negative_absence_observations;
    resources.closure_members = closure_audit.members;
    request
        .runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(
                    format_audit
                        .retained_bytes
                        .checked_add(closure_audit.retained_bytes)
                        .ok_or_else(|| {
                            SessionCommandError::Local(
                                "Iceberg remote retained-byte overflow".to_owned(),
                            )
                        })?,
                )
                .witnessed_subjects(
                    format_audit
                        .witnessed_subjects
                        .checked_add(closure_audit.members)
                        .ok_or_else(|| {
                            SessionCommandError::Local(
                                "Iceberg remote witnessed-subject overflow".to_owned(),
                            )
                        })?,
                )
                .provider_paths(format_audit.provider_paths)
                .opaque_handles(format_audit.opaque_handles)
                .iceberg(resources),
        )
        .map_err(|error| SessionCommandError::Local(error.to_string()))?
        .commit()
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let audit = session
        .remeasure_publication_audit()
        .map_err(SessionCommandError::Local)?;
    Ok((session, audit))
}

fn remote_delta_stage_error(capture: &DeltaTableCapture, scope: String) -> SessionCommandError {
    match capture.last_error_code() {
        Some(code) => remote_operation_error_from_access(
            RemoteSessionOperation::Open,
            scope,
            code,
            Some(capture.failed_summary()),
        ),
        None => remote_operation_error(
            RemoteSessionOperation::Open,
            scope,
            RemoteOperationErrorCode::FormatFailure,
            Some(capture.failed_summary()),
        ),
    }
}

fn remote_hudi_stage_error(capture: &HudiTableCapture, scope: String) -> SessionCommandError {
    match capture.last_error_code() {
        Some(code) => remote_operation_error_from_access(
            RemoteSessionOperation::Open,
            scope,
            code,
            Some(capture.failed_summary()),
        ),
        None => remote_operation_error(
            RemoteSessionOperation::Open,
            scope,
            RemoteOperationErrorCode::FormatFailure,
            Some(capture.failed_summary()),
        ),
    }
}

async fn stage_remote_delta_session_with_typed_error(
    request: RemoteDeltaStageRequest<'_>,
) -> Result<(DeltaInspectionSession, PublicationAudit), SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Open;
    request
        .policy
        .validate()
        .map_err(SessionCommandError::Local)?;
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::BindingRevision,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|error| {
            if error == CaptureFailure::Canceled {
                remote_operation_error_from_access(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteAccessErrorCode::Canceled,
                    None,
                )
            } else {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            }
        })?;
    let closure_budget = prisena_model::PaimonRemoteClosureBudget {
        positive_object_revisions: request.policy.delta.positive_object_revisions,
        negative_observations: request.policy.delta.negative_observations,
        closure_members: request.policy.delta.closure_members,
        retained_bytes: request.policy.delta.remote_closure_retained_bytes,
    };
    let max_entries = request
        .policy
        .delta
        .log_artifacts
        .min(request.policy.delta.closure_members)
        .min(10_000);
    let capture = request
        .scope
        .begin_delta_table_capture(
            &request.table_relative_prefix,
            request.cancellation.clone(),
            request.runtime.clone(),
            closure_budget,
            request.policy.common.deadline_millis,
            request.policy.common.deadline_millis / 4,
            usize::try_from(max_entries).map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    request.error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?,
        )
        .await
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                request.error_scope.clone(),
                error.code(),
                None,
            )
        })?;
    *request
        .remote_progress
        .lock()
        .expect("Open remote Delta progress lock poisoned") = Some(capture.progress_handle());
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingMetadata,
            completed_units: 0,
            total_units: None,
        })
        .map_err(|_| remote_delta_stage_error(&capture, request.error_scope.clone()))?;

    let mut select = DeltaCurrentObjectStoreOpen::new(
        capture.object_store(),
        url::Url::parse("memory:///table").expect("static contained Delta URL"),
        object_store::path::Path::from("table"),
    );
    let limits = delta_open_limits(request.policy).map_err(SessionCommandError::Local)?;
    select.limits = limits;
    let selected = prisena_delta::select_current_object_store(select)
        .await
        .map_err(|_| remote_delta_stage_error(&capture, request.error_scope.clone()))?;
    let selected_version = selected.version().as_str().to_owned();
    let selected_fingerprint = selected.log_fingerprint().to_owned();
    let table = prisena_delta::open_selected_object_store(selected)
        .await
        .map_err(|_| remote_delta_stage_error(&capture, request.error_scope.clone()))?;
    let root = table.root();
    if root.bound_version.version.as_str() != selected_version
        || root.bound_version.log_fingerprint != selected_fingerprint
    {
        return Err(remote_operation_error(
            operation_kind,
            request.error_scope.clone(),
            RemoteOperationErrorCode::FormatFailure,
            Some(capture.failed_summary()),
        ));
    }
    let format_audit = table
        .remeasure_retained_audit()
        .map_err(|_| remote_delta_stage_error(&capture, request.error_scope.clone()))?;
    if !format_audit.agrees {
        return Err(remote_operation_error(
            operation_kind,
            request.error_scope.clone(),
            RemoteOperationErrorCode::AdmissionFailed,
            Some(capture.failed_summary()),
        ));
    }

    let members = table.member_subjects().cloned().collect::<Vec<_>>();
    let capture_summary = capture.clone();
    let closure = capture.freeze().await.map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            request.error_scope.clone(),
            error.code(),
            Some(capture_summary.failed_summary()),
        )
    })?;
    table
        .validate_provider_inventory()
        .await
        .map_err(|_| remote_delta_stage_error(&capture_summary, request.error_scope.clone()))?;
    request
        .runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(u64::try_from(members.len()).unwrap_or(u64::MAX)),
        })
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in members.into_iter().enumerate() {
        if !matches!(
            member.role,
            DeltaMemberRole::Data | DeltaMemberRole::ChangeDataFeed
        ) {
            return Err(SessionCommandError::Local(
                "Delta member role is not admitted as a Parquet child".to_owned(),
            ));
        }
        let child_sequence = request
            .session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| {
                SessionCommandError::Local("Delta remote child sequence overflowed".to_owned())
            })?;
        let (child, _) = stage_remote_delta_child_as_parquet(
            closure.clone(),
            member.object_path,
            child_sequence,
            request.policy,
            request.runtime,
            request.cancellation.clone(),
            request.remote_progress,
        )
        .await
        .map_err(SessionCommandError::Local)?;
        parquet_children.insert(member.file_reference, Arc::new(child));
    }

    let commit_relative = format!(
        "_delta_log/{:020}.json",
        root.bound_version
            .version
            .as_str()
            .parse::<u64>()
            .map_err(|_| SessionCommandError::Local("Delta Version is not u64".to_owned()))?
    );
    let commit = closure.bound_object(&commit_relative).map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            request.error_scope.clone(),
            error.code(),
            Some(capture_summary.successful_summary()),
        )
    })?;
    let overview = DeltaFileOverview {
        session_id: make_scoped_id("session", request.session_number),
        source_name: closure.source_name().to_owned(),
        source_path: closure.source_path().to_owned(),
        source_revision: format!(
            "delta·{}·version·{}",
            root.bound_version
                .log_fingerprint
                .trim_start_matches("sha256:")
                .chars()
                .take(12)
                .collect::<String>(),
            root.bound_version.version.as_str()
        ),
        file_size: format_audit.measured.provider_inventory_bytes,
        modified_at: commit.modified_at(),
        format: root,
    };
    let open_summary = capture_summary.successful_summary();
    let session = DeltaInspectionSession {
        format: DeltaSessionFormat::Remote(Arc::new(table)),
        source: DeltaSessionSource::Remote {
            table_relative_prefix: request.table_relative_prefix,
            closure,
            cancellation: request.cancellation,
            live_read_failure: Arc::new(std::sync::Mutex::new(None)),
            open_summary: Box::new(open_summary),
        },
        open_limits: limits,
        overview,
        parquet_children,
    };
    let closure_audit = match &session.source {
        DeltaSessionSource::Remote { closure, .. } => closure
            .retained_audit()
            .map_err(|error| SessionCommandError::Local(error.to_string()))?,
        DeltaSessionSource::Local { .. } => unreachable!(),
    };
    let mut resources = delta_resource_vector(format_audit.measured);
    resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
    resources.positive_object_revisions = closure_audit.positive_object_revisions;
    resources.negative_observations = closure_audit.negative_absence_observations;
    resources.closure_members = closure_audit.members;
    request
        .runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(
                    format_audit
                        .retained_bytes
                        .checked_add(closure_audit.retained_bytes)
                        .ok_or_else(|| {
                            SessionCommandError::Local(
                                "Delta remote retained-byte overflow".to_owned(),
                            )
                        })?,
                )
                .witnessed_subjects(
                    format_audit
                        .witnessed_subjects
                        .checked_add(closure_audit.members)
                        .ok_or_else(|| {
                            SessionCommandError::Local(
                                "Delta remote witnessed-subject overflow".to_owned(),
                            )
                        })?,
                )
                .provider_paths(format_audit.provider_paths)
                .opaque_handles(format_audit.opaque_handles)
                .delta(resources),
        )
        .map_err(|error| SessionCommandError::Local(error.to_string()))?
        .commit()
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let audit = session
        .remeasure_publication_audit()
        .map_err(SessionCommandError::Local)?;
    Ok((session, audit))
}

async fn stage_remote_hudi_session_with_typed_error(
    request: RemoteHudiStageRequest<'_>,
) -> Result<(HudiInspectionSession, PublicationAudit), SessionCommandError> {
    let RemoteHudiStageRequest {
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
    policy.validate().map_err(SessionCommandError::Local)?;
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
    let closure_budget = prisena_model::PaimonRemoteClosureBudget {
        positive_object_revisions: policy.hudi.positive_object_revisions,
        negative_observations: policy.hudi.negative_observations,
        closure_members: policy.hudi.closure_members,
        retained_bytes: policy.hudi.remote_closure_retained_bytes,
    };
    let capture = scope
        .begin_hudi_table_capture(
            &table_relative_prefix,
            cancellation.clone(),
            runtime.clone(),
            closure_budget,
            policy.common.deadline_millis,
            policy.common.deadline_millis / 4,
            usize::try_from(policy.hudi.provider_paths.min(10_000)).map_err(|_| {
                remote_operation_error(
                    operation_kind,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    None,
                )
            })?,
        )
        .await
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
        .expect("Open remote Hudi progress lock poisoned") = Some(capture.progress_handle());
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
    let format_workbench = HudiFormatWorkbench::new(
        "memory:///table",
        capture.object_store(),
        hudi_open_policy(policy).map_err(SessionCommandError::Local)?,
    )
    .map_err(|_| {
        remote_operation_error(
            operation_kind,
            error_scope.clone(),
            RemoteOperationErrorCode::FormatFailure,
            Some(capture.failed_summary()),
        )
    })?;
    let selection = format_workbench
        .select_current()
        .await
        .map_err(|_| remote_hudi_stage_error(&capture, error_scope.clone()))?;
    let arena = format_workbench
        .open_selected(selection.as_str())
        .await
        .map_err(|_| remote_hudi_stage_error(&capture, error_scope.clone()))?;
    runtime
        .charge_metadata_source_read(arena.metadata_source_read_bytes)
        .map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(capture.failed_summary()),
            )
        })?;
    let capture_summary = capture.clone();
    let closure = capture.freeze().await.map_err(|error| {
        remote_operation_error_from_access(
            operation_kind,
            error_scope.clone(),
            error.code(),
            Some(capture_summary.failed_summary()),
        )
    })?;
    let mut parquet_children = BTreeMap::new();
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::CapturingChildren,
            completed_units: 0,
            total_units: Some(u64::try_from(arena.active_base_files.len()).unwrap_or(u64::MAX)),
        })
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    for (ordinal, member) in arena.active_base_files.iter().cloned().enumerate() {
        let child_sequence = session_number
            .checked_mul(1_000_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| {
                SessionCommandError::Local("Hudi child sequence overflowed".to_owned())
            })?;
        let (child, _) = stage_remote_hudi_child_as_parquet(
            closure.clone(),
            member.relative_path,
            child_sequence,
            policy,
            runtime,
            cancellation.clone(),
            remote_progress,
        )
        .await
        .map_err(SessionCommandError::Local)?;
        parquet_children.insert(member.file_ref, Arc::new(child));
    }
    let root = arena.root();
    let properties = closure
        .bound_object(".hoodie/hoodie.properties")
        .map_err(|error| {
            remote_operation_error_from_access(
                operation_kind,
                error_scope.clone(),
                error.code(),
                Some(capture_summary.successful_summary()),
            )
        })?;
    let modified_at = properties.modified_at();
    let overview = HudiFileOverview {
        session_id: make_scoped_id("session", session_number),
        source_name: closure.source_name().to_owned(),
        source_path: closure.source_path().to_owned(),
        source_revision: format!(
            "hudi·{}·instant·{}",
            root.fingerprints
                .closure_sha256
                .chars()
                .take(12)
                .collect::<String>(),
            root.bound_instant.requested_time
        ),
        file_size: root
            .provider_inventory
            .entries
            .iter()
            .try_fold(0_u64, |total, entry| {
                total.checked_add(entry.bytes.parse().ok()?)
            })
            .ok_or_else(|| SessionCommandError::Local("Hudi byte count overflowed".to_owned()))?,
        modified_at,
        format: root,
    };
    let live_read_failure = Arc::new(std::sync::Mutex::new(None));
    let open_summary = capture_summary.successful_summary();
    let session = HudiInspectionSession {
        format: arena,
        source: HudiSessionSource::Remote {
            table_relative_prefix,
            closure,
            cancellation,
            live_read_failure,
            open_summary: Box::new(open_summary),
        },
        overview,
        parquet_children,
    };
    let base_resources = hudi_resource_vector(session.format.resource_account.numeric.clone());
    let closure_audit = match &session.source {
        HudiSessionSource::Remote { closure, .. } => closure.retained_audit(),
        HudiSessionSource::Local { .. } => unreachable!(),
    };
    let mut resources = base_resources;
    resources.remote_closure_retained_bytes = closure_audit.retained_bytes;
    resources.positive_object_revisions = closure_audit.positive_object_revisions;
    resources.negative_observations = closure_audit.negative_absence_observations;
    resources.closure_members = closure_audit.members;
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(
                    base_resources
                        .retained_bytes
                        .checked_add(closure_audit.retained_bytes)
                        .ok_or_else(|| {
                            SessionCommandError::Local("Hudi retained overflow".to_owned())
                        })?,
                )
                .witnessed_subjects(
                    base_resources
                        .witnessed_subjects
                        .checked_add(closure_audit.members)
                        .ok_or_else(|| {
                            SessionCommandError::Local("Hudi witness overflow".to_owned())
                        })?,
                )
                .provider_paths(base_resources.provider_paths)
                .opaque_handles(base_resources.opaque_handles)
                .hudi(resources),
        )
        .map_err(|error| SessionCommandError::Local(error.to_string()))?
        .commit()
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let audit = session
        .remeasure_publication_audit()
        .map_err(SessionCommandError::Local)?;
    Ok((session, audit))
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
    let live_read_failure = Arc::new(std::sync::Mutex::new(None));
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    let mut external_retained_bytes = 0_u64;
    let mut external_witnessed_subjects = 0_u64;
    let mut physical_admission = PaimonPhysicalFamilyAdmission::default();
    for (ordinal, (reference, external)) in session.external_data_files().into_iter().enumerate() {
        let relative_path = session.remote_file_path(&reference).map_err(|_| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::NotInValidatedClosure,
                Some(capture.failed_summary()),
            )
        })?;
        let (object, operation, mount_relative_key) = capture
            .external_format_source(&relative_path)
            .await
            .map_err(|error| {
                remote_operation_error_from_access(
                    operation_kind,
                    error_scope.clone(),
                    error.code(),
                    Some(capture.failed_summary()),
                )
            })?;
        let child_sequence = session_number
            .checked_mul(100_000)
            .and_then(|value| value.checked_add(u64::try_from(ordinal).ok()?))
            .ok_or_else(|| {
                remote_operation_error(
                    operation_kind,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    Some(capture.failed_summary()),
                )
            })?;
        let child_session_id = make_scoped_id("session", child_sequence);
        let source_name = object.source_name(match external.format {
            PaimonExternalDataFormat::Orc => "remote.orc",
            PaimonExternalDataFormat::Avro => "remote.avro",
        });
        let source_path = format!("Mounted object · {source_name}");
        let source_revision = make_scoped_id("remote-revision", child_sequence);
        let modified_at = object.modified_at();
        let retained = match external.format {
            PaimonExternalDataFormat::Orc => {
                let open_policy = OrcOpenPolicy::from_budget(&policy.orc).map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        error_scope.clone(),
                        RemoteOperationErrorCode::AdmissionFailed,
                        Some(capture.failed_summary()),
                    )
                })?;
                let staged = stage_orc_open(
                    RemoteRangeInput::new(object.clone(), operation.clone()),
                    &child_session_id,
                    open_policy,
                    runtime,
                )
                .await
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        error_scope.clone(),
                        RemoteOperationErrorCode::FormatFailure,
                        Some(capture.failed_summary()),
                    )
                })?;
                let schema = checked_arrow_reader(
                    &staged.subject,
                    RemoteRangeInput::new(object.clone(), operation.clone()),
                    runtime.clone(),
                )
                .await
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        error_scope.clone(),
                        RemoteOperationErrorCode::FormatFailure,
                        Some(capture.failed_summary()),
                    )
                })?
                .schema();
                physical_admission
                    .admit_orc(&staged.subject, &policy.paimon.physical_structure)
                    .map_err(|_| {
                        remote_operation_error(
                            operation_kind,
                            error_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            Some(capture.failed_summary()),
                        )
                    })?;
                let retained = staged.subject.retained_bytes();
                orc_children.insert(
                    reference,
                    Arc::new(OrcSession {
                        overview: OrcFileOverview {
                            session_id: child_session_id,
                            source_name,
                            source_path,
                            source_revision,
                            modified_at,
                            format: staged.subject.overview().clone(),
                        },
                        subject: staged.subject,
                        source: FormatFileSessionSource::Remote {
                            scope: scope.clone(),
                            relative_key: mount_relative_key,
                            object,
                            cancellation: cancellation.clone(),
                            live_read_failure: Arc::clone(&live_read_failure),
                            open_summary: Box::new(capture.successful_summary()),
                        },
                        schema,
                        query_limits: capture_limits(policy),
                        open_policy,
                    }),
                );
                retained
            }
            PaimonExternalDataFormat::Avro => {
                let staged = stage_avro_open(
                    RemoteRangeInput::new(object.clone(), operation.clone()),
                    &child_session_id,
                    &policy.avro,
                    runtime,
                )
                .await
                .map_err(|_| {
                    remote_operation_error(
                        operation_kind,
                        error_scope.clone(),
                        RemoteOperationErrorCode::FormatFailure,
                        Some(capture.failed_summary()),
                    )
                })?;
                let blocking_object = object.clone();
                let blocking_operation = operation.clone();
                let avro_policy = policy.avro.clone();
                let handle = tokio::runtime::Handle::current();
                let schema = runtime
                    .run_blocking(move || {
                        checked_avro_reader_from_bufread(
                            RemoteBlockingReader::new(blocking_object, blocking_operation, handle),
                            &avro_policy,
                        )
                        .map(|reader| reader.schema())
                    })
                    .await
                    .map_err(|_| {
                        remote_operation_error(
                            operation_kind,
                            error_scope.clone(),
                            RemoteOperationErrorCode::FormatFailure,
                            Some(capture.failed_summary()),
                        )
                    })?;
                physical_admission
                    .admit_avro(&staged.subject, &policy.paimon.physical_structure)
                    .map_err(|_| {
                        remote_operation_error(
                            operation_kind,
                            error_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            Some(capture.failed_summary()),
                        )
                    })?;
                let retained = staged.subject.retained_bytes();
                avro_children.insert(
                    reference,
                    Arc::new(AvroSession {
                        overview: AvroFileOverview {
                            session_id: child_session_id,
                            source_name,
                            source_path,
                            source_revision,
                            modified_at,
                            format: staged.subject.overview().clone(),
                        },
                        subject: staged.subject,
                        source: FormatFileSessionSource::Remote {
                            scope: scope.clone(),
                            relative_key: mount_relative_key,
                            object,
                            cancellation: cancellation.clone(),
                            live_read_failure: Arc::clone(&live_read_failure),
                            open_summary: Box::new(capture.successful_summary()),
                        },
                        schema,
                        policy: policy.avro.clone(),
                        query_limits: capture_limits(policy),
                    }),
                );
                retained
            }
        };
        external_retained_bytes =
            external_retained_bytes
                .checked_add(retained)
                .ok_or_else(|| {
                    remote_operation_error(
                        operation_kind,
                        error_scope.clone(),
                        RemoteOperationErrorCode::AdmissionFailed,
                        Some(capture.failed_summary()),
                    )
                })?;
        external_witnessed_subjects =
            external_witnessed_subjects.checked_add(1).ok_or_else(|| {
                remote_operation_error(
                    operation_kind,
                    error_scope.clone(),
                    RemoteOperationErrorCode::AdmissionFailed,
                    Some(capture.failed_summary()),
                )
            })?;
        if external_retained_bytes > policy.paimon.physical_structure.retained_bytes {
            return Err(remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(capture.failed_summary()),
            ));
        }
    }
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
    for child in orc_children.values_mut() {
        let child = Arc::get_mut(child).expect("staged ORC child is not shared before publication");
        if let FormatFileSessionSource::Remote {
            open_summary: child_summary,
            ..
        } = &mut child.source
        {
            **child_summary = open_summary.clone();
        }
    }
    for child in avro_children.values_mut() {
        let child =
            Arc::get_mut(child).expect("staged Avro child is not shared before publication");
        if let FormatFileSessionSource::Remote {
            open_summary: child_summary,
            ..
        } = &mut child.source
        {
            **child_summary = open_summary.clone();
        }
    }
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
        .and_then(|value| value.checked_add(external_retained_bytes))
        .ok_or_else(|| {
            remote_operation_error(
                operation_kind,
                error_scope.clone(),
                RemoteOperationErrorCode::AdmissionFailed,
                Some(open_summary.clone()),
            )
        })?;
    let provider_paths = format_audit
        .provider_paths
        .checked_add(external_witnessed_subjects)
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
            provider_paths,
            opaque_handles: format_audit.opaque_handles,
        },
        paimon_resources: format_audit.paimon_resources,
        iceberg_resources: IcebergResourceVector::default(),
        delta_resources: DeltaResourceVector::default(),
        hudi_resources: HudiResourceVector::default(),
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
                live_read_failure,
                open_summary: Box::new(open_summary),
            },
            orc_children,
            avro_children,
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
    use prisena_model::quick_look::QuickLookDetail;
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

    /// A preview column's family rides beside its label under the name the
    /// frontend resolves the mark from, for every format previewing through
    /// this struct.
    #[test]
    fn a_preview_column_serialises_its_family_beside_its_label() {
        let column = OrcPreviewColumn {
            name: "value".to_string(),
            data_type: "Utf8".to_string(),
            type_family: DataTypeFamily::Text,
        };
        let json = serde_json::to_value(column).expect("preview column should serialize");
        assert_eq!(json["type"], "Utf8");
        assert_eq!(json["typeFamily"], "text");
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
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: DeltaResourceVector::default(),
            hudi_resources: HudiResourceVector::default(),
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
            iceberg_resources: IcebergResourceVector::default(),
            delta_resources: DeltaResourceVector::default(),
            hudi_resources: HudiResourceVector::default(),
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
    async fn an_orc_backed_table_queries_and_opens_its_child_as_an_orc_target() {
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
        assert_eq!(drill_in["status"], "available");
        let file_reference = drill_in["fileReference"].as_str().unwrap().to_owned();
        let nested = get_orc_stripes(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
            0,
            100,
        )
        .await
        .expect("Paimon-owned ORC structure should project through its File Reference");
        assert_eq!(nested.total, 1);

        // The level between the data file's Manifest evidence and its Stripe
        // listing. The child was staged whole at table open, so its overview
        // reads the file's own totals rather than the Manifest's declaration —
        // and the two disagreeing is the finding that level exists to carry.
        let file_overview = get_orc_file_overview(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
        )
        .await
        .expect("a staged ORC child should hand back the overview it was admitted on");
        assert_eq!(file_overview.stripe_count, nested.total);
        assert!(file_overview.rows > 0);
        assert!(!file_overview.compression.is_empty());
        // A File Reference is required: this is a child of the table, and the
        // Paimon Session itself has no ORC overview to hand back.
        assert!(
            get_orc_file_overview(&state, overview.session_id().to_owned(), None)
                .await
                .is_err(),
            "a Paimon ORC overview must name the child it is about"
        );
        let nested_preview = preview_orc_data(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
            0,
            10,
        )
        .await
        .expect("Paimon-owned ORC Preview should use the exact child witness");
        assert!(nested_preview.evidence.total_rows > 0);
        let child = open_paimon_data_file_as_target(
            &state,
            overview.session_id().to_owned(),
            file_reference,
        )
        .await
        .expect("walk-minted ORC File Reference should open an independent ORC target");
        assert!(matches!(child, FileOverview::OrcFile { .. }));
    }

    #[tokio::test]
    async fn an_avro_backed_table_opens_its_child_as_an_avro_target() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "avro_append").await;
        let session = paimon_session(&state, overview.session_id()).await.unwrap();
        let manifests = session.manifests_page(0, 100);
        let entries = manifest_entries_of(&session, &manifests);
        let available = entries
            .iter()
            .find(|entry| entry["drillIn"]["status"] == "available")
            .expect("active Avro child should expose a File Reference");
        let file_reference = available["drillIn"]["fileReference"]
            .as_str()
            .unwrap()
            .to_owned();
        let nested = get_avro_blocks(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
            0,
            100,
        )
        .await
        .expect("Paimon-owned Avro Block directory should project through its File Reference");
        assert_eq!(nested.total, 1);

        // Same level, same terms: the Block directory's parent page.
        let file_overview = get_avro_file_overview(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
        )
        .await
        .expect("a staged Avro child should hand back the overview it was admitted on");
        assert_eq!(file_overview.block_count, nested.total);
        assert!(!file_overview.codec.is_empty());
        // Same guard the ORC half pins: this is a child of the table, so the
        // overview must name which child it is about.
        assert!(
            get_avro_file_overview(&state, overview.session_id().to_owned(), None)
                .await
                .is_err(),
            "a Paimon Avro overview must name the child it is about"
        );
        let child = open_paimon_data_file_as_target(
            &state,
            overview.session_id().to_owned(),
            file_reference,
        )
        .await
        .expect("walk-minted Avro File Reference should open an independent Avro target");
        assert!(matches!(child, FileOverview::AvroFile { .. }));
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

    #[tokio::test]
    async fn showcase_deletion_vector_is_reachable_through_the_workbench_facade() {
        let state = Workbench::default();
        let overview = insert_paimon_session(&state, "showcase_pk_dv").await;
        let root = serde_json::to_value(
            get_paimon_current_revision_account(&state, overview.session_id().to_owned())
                .await
                .expect("showcase Current Revision should project through core"),
        )
        .expect("showcase Current Revision should serialize");
        assert_eq!(root["targetRevision"]["snapshotId"], "5");

        let declarations = serde_json::to_value(
            get_paimon_account_page(
                &state,
                overview.session_id().to_owned(),
                PaimonAccountPageRequest {
                    kind: prisena_paimon::PaimonAccountPageKind::DeletionVectors,
                    parent: None,
                    offset: 0,
                    limit: 100,
                },
            )
            .await
            .expect("showcase DV page should project through core"),
        )
        .expect("showcase DV page should serialize");
        assert_eq!(declarations["total"], 1);
        assert_eq!(declarations["items"][0]["offset"], "1");
        assert_eq!(declarations["items"][0]["length"], "22");
        assert_eq!(declarations["items"][0]["cardinality"], "1");

        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_owned(),
            10,
        )
        .await
        .expect("showcase DV table should query through the ordinary Run seam");
        assert_eq!(id_name_rows(&result), ["1/a1", "2/b2", "3/c1"]);
    }

    fn orc_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../test-data/paimon/orc_append/bucket-0/data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc",
        )
    }

    #[tokio::test]
    async fn standalone_orc_open_projects_retained_native_structure() {
        let state = Workbench::default();
        let overview = open_orc_file(&state, orc_fixture())
            .await
            .expect("real Paimon ORC child should open independently");
        let FileOverview::OrcFile { overview, .. } = overview else {
            panic!("ORC Open must publish an ORC target");
        };
        assert_eq!(overview.format.stripe_count, 1);
        assert!(overview.format.rows > 0);
        let schema = get_orc_schema(&state, overview.session_id.clone(), None, 0, 100)
            .await
            .expect("retained ORC schema");
        assert_eq!(schema.total, overview.format.type_count);
        let streams = get_orc_streams(&state, overview.session_id, None, 0, None, 0, 500)
            .await
            .expect("retained ORC streams");
        assert_eq!(streams.total, overview.format.stream_count);
        assert!(streams.items.iter().any(|stream| stream.kind == "DATA"));
    }

    #[tokio::test]
    async fn standalone_orc_query_streams_checked_batches_into_datafusion() {
        let state = Workbench::default();
        let overview = open_orc_file(&state, orc_fixture())
            .await
            .expect("real Paimon ORC child should open independently");
        let result = run_query(
            &state,
            overview.session_id(),
            "SELECT COUNT(*) AS rows FROM data".to_owned(),
            10,
        )
        .await
        .expect("checked ORC reader should execute through the format-blind Run seam");
        assert_eq!(result.total_rows, 1);
        assert_eq!(result.total_batches, 1);
    }

    #[tokio::test]
    async fn standalone_orc_preview_and_stream_introspection_are_bounded_live_reads() {
        let state = Workbench::default();
        let overview = open_orc_file(&state, orc_fixture())
            .await
            .expect("real ORC fixture");
        let session_id = overview.session_id().to_owned();
        let preview = preview_orc_data(&state, session_id.clone(), None, 1, 1)
            .await
            .expect("bounded ORC preview");
        assert_eq!(preview.evidence.offset, 1);
        assert_eq!(preview.evidence.limit, 1);
        assert_eq!(preview.evidence.rows.len(), 1);
        assert!(!preview.evidence.columns.is_empty());

        let streams = get_orc_streams(&state, session_id.clone(), None, 0, None, 0, 500)
            .await
            .expect("retained Stream inventory");
        let row_index = streams
            .items
            .iter()
            .find(|stream| stream.kind == "ROW_INDEX")
            .expect("fixture has a Row Index stream");
        let detail = introspect_orc_stream_detail(
            &state,
            session_id,
            None,
            row_index.stripe_ordinal,
            row_index.stream_ordinal,
            0,
            1,
        )
        .await
        .expect("explicit Stream introspection");
        assert_eq!(detail.evidence.stream.kind, "ROW_INDEX");
        assert_eq!(detail.evidence.row_index_entries.items.len(), 1);
        assert!(detail.evidence.sampled_bytes <= 64);
        assert!(detail.evidence.bloom_entries.items.is_empty());
    }

    #[tokio::test]
    async fn standalone_orc_open_respects_typed_subject_retention_budget() {
        let mut policy = OpenBudgetPolicy::default();
        policy.orc.subject_retained_bytes = 1;
        let state = Workbench::with_open_budget_policy(policy).expect("valid narrow ORC policy");
        let error = match open_orc_file(&state, orc_fixture()).await {
            Err(error) => error,
            Ok(_) => panic!("one byte cannot admit the retained ORC subject"),
        };
        assert!(error.contains("ORC subject retained bytes"), "{error}");
    }

    fn avro_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../test-data/paimon/avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
        )
    }

    #[tokio::test]
    async fn standalone_avro_open_preview_and_query_use_the_checked_ocf_path() {
        let state = Workbench::default();
        let overview = open_avro_file(&state, avro_fixture())
            .await
            .expect("real Paimon Avro child should open independently");
        let FileOverview::AvroFile { overview, .. } = overview else {
            panic!("Avro Open must publish an Avro target");
        };
        assert_eq!(overview.format.block_count, 1);
        assert_eq!(overview.format.object_count, 1);
        let blocks = get_avro_blocks(&state, overview.session_id.clone(), None, 0, 100)
            .await
            .expect("retained Block directory");
        assert_eq!(blocks.total, 1);
        assert!(
            serde_json::to_value(&blocks).unwrap()["items"][0]
                .get("storedSampleBase64")
                .is_none(),
            "Open-retained Block framing must not retain a payload sample"
        );
        let detail = introspect_avro_block(&state, overview.session_id.clone(), None, 0)
            .await
            .expect("explicit bounded Avro Block introspection");
        assert!(detail.evidence.sampled_bytes <= 64);
        assert!(!detail.evidence.stored_sample_base64.is_empty());
        let preview = preview_avro_data(&state, overview.session_id.clone(), None, 0, 1)
            .await
            .expect("bounded Avro preview");
        assert_eq!(preview.evidence.rows.len(), 1);
        let run = run_query(
            &state,
            &overview.session_id,
            "SELECT * FROM data".to_owned(),
            10,
        )
        .await
        .expect("checked Avro stream should execute through DataFusion");
        assert_eq!(run.total_rows, 1);
    }

    #[tokio::test]
    async fn quick_look_dispatches_on_target_kind_and_states_a_flat_targets_absence() {
        let state = Workbench::default();
        let FileOverview::ParquetFile { overview, .. } = insert_fixture_session(&state).await
        else {
            panic!("the fixture Open must publish a Parquet target");
        };
        let parquet_session = overview.session_id.clone();

        let account = get_quick_look_account(
            &state,
            parquet_session.clone(),
            None,
            QuickLookRequest {
                subject: QuickLookSubject::Target,
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect("a Parquet Session projects its own picture");
        let json = serde_json::to_value(&account).expect("an account serializes");
        assert_eq!(json["rowKind"], "rowGroup");
        assert_eq!(json["coverage"]["kind"], "complete");
        assert_eq!(json["provenance"], "accountDerived");
        assert_eq!(json["detail"], "folded");
        // The dispatch carries every identity the format minted out untouched,
        // including the leaf Column head's, whose page is the Schema field its
        // dotted path names.
        assert_eq!(json["rows"][0]["identity"]["kind"], "parquetRowGroup");
        assert_eq!(json["columns"][0]["identity"]["kind"], "parquetColumn");
        assert_eq!(json["columns"][0]["identity"]["column"], 0);
        assert_eq!(json["columns"][0]["identity"]["fieldId"], "vendor_id");

        // The detail is the request's own and passes through the dispatch
        // untouched; the fixture is short enough that both states draw it whole.
        let all = serde_json::to_value(
            get_quick_look_account(
                &state,
                parquet_session.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::All,
                },
            )
            .await
            .expect("the all state answers the same subject"),
        )
        .expect("an account serializes");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"], json["rows"]);
        assert_eq!(all["cells"], json["cells"]);

        // A standalone Parquet file has no addressable members, so a reference
        // is rejected in the same place every structure command rejects one.
        let foreign = get_quick_look_account(
            &state,
            parquet_session,
            Some("paimon-file-1".to_owned()),
            QuickLookRequest {
                subject: QuickLookSubject::Target,
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a foreign File Reference is rejected");
        assert!(
            foreign.contains("no addressable file references"),
            "{foreign}"
        );

        let temp = tempfile::NamedTempFile::new().expect("temporary CSV");
        std::fs::write(temp.path(), "id,name\n1,Ada\n").expect("CSV fixture");
        let FileOverview::CsvFile { overview, .. } =
            open_csv_file(&state, temp.path().to_path_buf())
                .await
                .expect("csv-standard-v1 Open")
        else {
            panic!("CSV Open must publish a CSV target");
        };
        let csv_session = overview.session_id.clone();

        let flat = get_quick_look_account(
            &state,
            csv_session.clone(),
            None,
            QuickLookRequest {
                subject: QuickLookSubject::Target,
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect("a flat target states why it has no picture");
        let flat = serde_json::to_value(&flat).expect("an account serializes");
        assert_eq!(flat["coverage"]["kind"], "notApplicable");
        assert_eq!(
            flat["coverage"]["reason"],
            "CSV declares no physical substructure"
        );
        assert!(flat["rows"].as_array().expect("rows").is_empty());
        assert!(flat["columns"].as_array().expect("columns").is_empty());
        assert!(flat["cells"].as_array().expect("cells").is_empty());
        assert!(flat["ribbon"].is_null());
        assert_eq!(flat["detail"], "folded");

        // A target with nothing to cross has nothing to fold and nothing more
        // to load, so both states answer the same account with their own word.
        let all = serde_json::to_value(
            get_quick_look_account(
                &state,
                csv_session.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::All,
                },
            )
            .await
            .expect("a flat target states why it has no picture in either state"),
        )
        .expect("an account serializes");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["coverage"], flat["coverage"]);

        // A subject beneath a target that has none is a request that got lost,
        // not a shape of the format.
        let beneath = get_quick_look_account(
            &state,
            csv_session,
            None,
            QuickLookRequest {
                subject: QuickLookSubject::ParquetRowGroup { row_group: 0 },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a CSV Session owns no structural subject");
        assert!(beneath.contains("no structural subject"), "{beneath}");
    }

    #[tokio::test]
    async fn a_paimon_session_draws_its_table_and_its_layer_beneath_it() {
        let state = Workbench::default();
        let overview = open_paimon_table_directory(&state, paimon_fixture("partitioned_buckets"))
            .await
            .expect("the tracked Paimon fixture should open");
        let session_id = overview.session_id().to_owned();

        let table = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("a Paimon Session projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(table["rowKind"], "partition");
        assert_eq!(table["columnKind"], "bucket");
        assert_eq!(table["coverage"]["kind"], "complete");
        assert_eq!(table["provenance"], "accountDerived");
        assert_eq!(table["rows"][0]["label"], "region=east");
        assert_eq!(table["ribbon"][0]["kind"], "snapshot");

        // The row's own identity is a subject this same command answers, which
        // is the drill the card performs with no route of its own.
        let partition = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::PaimonPartition {
                        partition_reference: table["rows"][0]["identity"]["partitionReference"]
                            .as_str()
                            .expect("a partition head carries its reference")
                            .to_owned(),
                    },
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("a retained partition projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(partition["subject"]["kind"], "paimonPartition");
        assert_eq!(partition["columnKind"], "level");
        assert_eq!(partition["columnsNative"], false);
        assert!(partition["ribbon"].is_null());

        // A member's Parquet structure still routes through the guarded
        // resolution every structure command uses, so a foreign reference is
        // rejected in one place rather than in the projection.
        let foreign = get_quick_look_account(
            &state,
            session_id,
            Some("paimon-file-not-minted".to_owned()),
            QuickLookRequest {
                subject: QuickLookSubject::Target,
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a File Reference this walk never minted is rejected");
        assert!(!foreign.is_empty());
    }

    /// The picture for an ORC target and for the two layers beneath it, asked
    /// of the Session through the one command every format shares.
    #[tokio::test]
    async fn an_orc_session_draws_its_file_its_stripe_and_its_column() {
        let state = Workbench::default();
        let overview = open_orc_file(&state, orc_fixture())
            .await
            .expect("the tracked ORC fixture should open");
        let session_id = overview.session_id().to_owned();

        let picture = |subject: QuickLookSubject| {
            let state = &state;
            let session_id = session_id.clone();
            async move {
                serde_json::to_value(
                    get_quick_look_account(
                        state,
                        session_id,
                        None,
                        QuickLookRequest {
                            subject,
                            detail: QuickLookDetail::Folded,
                        },
                    )
                    .await
                    .expect("an ORC Session projects its own picture"),
                )
                .expect("an account serializes")
            }
        };

        let file = picture(QuickLookSubject::Target).await;
        assert_eq!(file["rowKind"], "stripe");
        assert_eq!(file["columnKind"], "column");
        assert_eq!(file["leafKind"], "stream");
        assert_eq!(file["recordWord"], "rows");
        assert_eq!(file["coverage"]["kind"], "complete");
        assert_eq!(file["provenance"], "accountDerived");
        assert_eq!(file["rows"][0]["label"], "#0");
        assert_eq!(file["ribbon"][0]["kind"], "postscript");
        // A column of a stripe declares no rows of its own, and the head says
        // so rather than borrowing the stripe's number.
        assert!(file["rows"][0]["load"]["records"].is_null());

        // The row's own identity is a subject this same command answers, which
        // is the drill the card performs with no route of its own.
        let stripe = file["rows"][0]["identity"]["stripe"]
            .as_u64()
            .expect("a stripe head carries its ordinal") as usize;
        let stripe_picture = picture(QuickLookSubject::OrcStripe { stripe }).await;
        assert_eq!(stripe_picture["subject"]["kind"], "orcStripe");
        assert_eq!(stripe_picture["rowKind"], "column");
        assert_eq!(stripe_picture["columnKind"], "streamKind");
        assert!(stripe_picture["ribbon"].is_null());
        assert_eq!(stripe_picture["cells"][0]["identity"]["kind"], "orcStream");

        let column = stripe_picture["rows"][0]["identity"]["column"]
            .as_u64()
            .expect("a column head carries its id") as usize;
        let column_picture = picture(QuickLookSubject::OrcColumn { stripe, column }).await;
        assert_eq!(column_picture["subject"]["kind"], "orcColumn");
        assert_eq!(column_picture["rows"].as_array().expect("rows").len(), 1);
        assert_eq!(column_picture["rows"][0]["identity"]["kind"], "orcColumn");
        assert!(column_picture["ribbon"].is_null());

        let foreign = get_quick_look_account(
            &state,
            session_id,
            None,
            QuickLookRequest {
                subject: QuickLookSubject::ParquetRowGroup { row_group: 0 },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a subject of another format is rejected, not answered");
        assert!(foreign.contains("ORC file"), "{foreign}");
    }

    /// One synthetic Object Container File of `blocks` uncompressed Blocks, each
    /// holding sixty-four records whose one `long` field is zero.
    ///
    /// The tracked Avro fixtures hold one Block each, which is the right size
    /// for a showcase and too small for a fold; this is the smallest valid OCF
    /// that makes the row axis publish a range at all.
    fn synthetic_avro(path: &Path, blocks: usize) {
        fn long(value: i64, out: &mut Vec<u8>) {
            let mut raw = ((value << 1) ^ (value >> 63)) as u64;
            loop {
                if raw & !0x7f == 0 {
                    out.push(raw as u8);
                    return;
                }
                out.push(((raw & 0x7f) as u8) | 0x80);
                raw >>= 7;
            }
        }
        fn bytes(value: &[u8], out: &mut Vec<u8>) {
            long(value.len() as i64, out);
            out.extend_from_slice(value);
        }

        const RECORDS: i64 = 64;
        let sync = [7_u8; 16];
        let mut file = b"Obj\x01".to_vec();
        long(1, &mut file);
        bytes(b"avro.schema", &mut file);
        bytes(
            br#"{"type":"record","name":"synthetic","fields":[{"name":"id","type":"long"}]}"#,
            &mut file,
        );
        long(0, &mut file);
        file.extend_from_slice(&sync);
        for _ in 0..blocks {
            long(RECORDS, &mut file);
            long(RECORDS, &mut file);
            file.extend(std::iter::repeat_n(0_u8, RECORDS as usize));
            file.extend_from_slice(&sync);
        }
        std::fs::write(path, &file).expect("the synthetic OCF should be written");
    }

    /// The picture for an Avro target in both states of detail, asked of the
    /// Session through the one command every format shares.
    #[tokio::test]
    async fn an_avro_session_draws_its_blocks_folded_and_then_all_of_them() {
        let state = Workbench::default();
        let directory = tempfile::tempdir().expect("a scratch directory");
        let path = directory.path().join("synthetic.avro");
        synthetic_avro(&path, 200);
        let overview = open_avro_file(&state, path)
            .await
            .expect("the synthetic OCF should open");
        let session_id = overview.session_id().to_owned();

        let file = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("an Avro Session projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(file["rowKind"], "blockRange");
        assert_eq!(file["columnKind"], "sizeBand");
        assert_eq!(file["columnsNative"], false);
        assert_eq!(file["leafKind"], "block");
        assert_eq!(file["recordWord"], "objects");
        assert_eq!(
            file["coverage"],
            serde_json::json!({ "kind": "complete", "leaves": 200 })
        );
        assert_eq!(file["ribbon"][0]["kind"], "header");
        assert_eq!(file["ribbon"][1]["kind"], "writerSchema");
        assert_eq!(file["detail"], "folded");
        assert_eq!(file["rows"].as_array().expect("rows").len(), 24);
        assert_eq!(file["rows"][0]["folded"], 8);
        assert!(file["rows"][0]["identity"].is_null());

        // The strip's ask is the same subject with the other state of detail:
        // nothing is elided, so every Block is a row and every cell an address.
        let all = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::All,
                },
            )
            .await
            .expect("the all state answers the same subject"),
        )
        .expect("an account serializes");
        assert_eq!(all["subject"]["kind"], "target");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"].as_array().expect("rows").len(), 200);
        assert!(all["rows"][0]["folded"].is_null());
        assert_eq!(all["rows"][0]["identity"]["kind"], "avroBlock");
        assert_eq!(all["rows"][0]["identity"]["block"], 0);
        assert_eq!(
            all["coverage"],
            serde_json::json!({ "kind": "complete", "leaves": 200 }),
            "the two states weigh one file"
        );
        assert_eq!(
            all["ribbon"][0]["kind"], "header",
            "both states are the same subject, so both carry its lineage"
        );

        let foreign = get_quick_look_account(
            &state,
            session_id,
            None,
            QuickLookRequest {
                subject: QuickLookSubject::OrcStripe { stripe: 0 },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a subject of another format is rejected, not answered");
        assert!(foreign.contains("Avro file"), "{foreign}");
    }

    fn delta_fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/delta")
            .join(name)
    }

    /// The picture for a Delta target, asked of the Session through the one
    /// command every format shares.
    ///
    /// A Delta partition has a listing page and no page of its own, so the
    /// account carries no identity anywhere and the row heads are heads rather
    /// than drills (ADR-0087, §9 of the landing plan).
    #[tokio::test]
    async fn a_delta_session_draws_its_active_files_and_its_log_lineage() {
        let state = Workbench::default();
        let overview =
            open_delta_table_directory(&state, delta_fixture("simple_table_with_checkpoint"))
                .await
                .expect("the tracked Delta fixture should open");
        let session_id = overview.session_id().to_owned();

        let table = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("a Delta Session projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(table["rowKind"], "partition");
        assert_eq!(table["columnKind"], "sizeBand");
        assert_eq!(table["rowsNative"], true);
        assert_eq!(table["columnsNative"], false);
        assert_eq!(table["leafKind"], "file");
        assert_eq!(table["recordWord"], "rows");
        assert_eq!(table["provenance"], "accountDerived");
        assert_eq!(
            table["coverage"],
            serde_json::json!({ "kind": "complete", "leaves": 11 })
        );
        assert_eq!(table["rows"][0]["label"], "()");
        assert!(table["rows"][0]["identity"].is_null());
        assert_eq!(table["ribbon"][0]["kind"], "pointer");
        assert_eq!(table["ribbon"][1]["kind"], "checkpointGroup");
        assert_eq!(table["ribbon"][2]["kind"], "commitGroup");
        assert_eq!(table["detail"], "folded");

        // A layer short enough to fold nothing draws the same picture in both
        // states, and the account says which one it is.
        let all = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::All,
                },
            )
            .await
            .expect("the all state answers the same subject"),
        )
        .expect("an account serializes");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"], table["rows"]);
        assert_eq!(all["cells"], table["cells"]);
        assert_eq!(all["coverage"], table["coverage"]);

        let foreign = get_quick_look_account(
            &state,
            session_id,
            None,
            QuickLookRequest {
                subject: QuickLookSubject::OrcStripe { stripe: 0 },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a subject of another format is rejected, not answered");
        assert!(foreign.contains("Delta table"), "{foreign}");
    }

    /// One tracked Hudi archive, materialised into a scratch directory so the
    /// kernel's own local Open path is the one under test.
    fn extract_hudi_fixture(name: &str, into: &Path) -> PathBuf {
        use std::io::Read;

        let archive = std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-data/hudi")
                .join(format!("{name}.zip.fixture")),
        )
        .expect("the tracked Hudi archive should read");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(archive)).expect("a valid archive");
        let prefix = format!("{name}/");
        let root = into.join(name);
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("an archive entry");
            if entry.is_dir() || !entry.name().starts_with(&prefix) {
                continue;
            }
            let relative = entry.name()[prefix.len()..].to_owned();
            if relative.is_empty() {
                continue;
            }
            let target = root.join(&relative);
            std::fs::create_dir_all(target.parent().expect("an entry has a parent"))
                .expect("create the entry directory");
            let mut payload = Vec::new();
            entry.read_to_end(&mut payload).expect("read the entry");
            std::fs::write(&target, payload).expect("write the entry");
        }
        root
    }

    /// The picture for a Hudi target, asked of the Session through the one
    /// command every format shares.
    #[tokio::test]
    async fn a_hudi_session_draws_its_partitions_and_its_timeline_lineage() {
        let directory = tempfile::tempdir().expect("a scratch directory");
        let root = extract_hudi_fixture("v6_trips_8i1u", directory.path());
        let state = Workbench::default();
        let overview = open_hudi_table_directory(&state, root)
            .await
            .expect("the tracked Hudi fixture should open");
        let session_id = overview.session_id().to_owned();

        let table = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("a Hudi Session projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(table["rowKind"], "partition");
        assert_eq!(table["columnKind"], "fileRole");
        assert_eq!(table["columnsNative"], false);
        assert_eq!(table["leafKind"], "file");
        assert_eq!(table["coverage"]["kind"], "complete");
        assert_eq!(table["provenance"], "accountDerived");
        assert_eq!(table["rows"][0]["label"], "city=chennai");
        assert_eq!(table["columns"][0]["label"], "base");
        assert_eq!(table["columns"][1]["label"], "log");
        // A Hudi artifact declares no record count, and the wire says so rather
        // than omitting the field.
        assert!(table["cells"][0]["load"].get("records").is_some());
        assert!(table["cells"][0]["load"]["records"].is_null());
        assert_eq!(table["ribbon"][0]["kind"], "timeline");
        assert_eq!(table["ribbon"][1]["kind"], "properties");

        let foreign = get_quick_look_account(
            &state,
            session_id,
            None,
            QuickLookRequest {
                subject: QuickLookSubject::PaimonPartition {
                    partition_reference: "paimon-partition-1".to_owned(),
                },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a subject of another format is rejected, not answered");
        assert!(foreign.contains("Hudi table"), "{foreign}");
    }

    /// One local unpartitioned v1 Iceberg table with a single live data file.
    ///
    /// `test-data/iceberg/materialized` is deliberately untracked, because
    /// Iceberg metadata carries absolute locations, so the kernel's own Open
    /// path is proven against a table this test writes.
    async fn write_iceberg_fixture(into: &Path) -> (PathBuf, PathBuf) {
        use iceberg::io::FileIO;
        use iceberg::spec::{
            DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter,
            ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
        };

        const SNAPSHOT: i64 = 41;
        let root = into.join("table");
        let metadata_dir = root.join("metadata");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&metadata_dir).expect("create the metadata directory");
        std::fs::create_dir_all(&data_dir).expect("create the data directory");
        let path = |value: &Path| value.to_string_lossy().into_owned();

        // A real Parquet member, because a table Session opens its live members
        // as Parquet children at Open and the Snapshot's declared size must
        // match what the file actually weighs.
        let rows = data_dir.join("rows.parquet");
        let member_schema = Arc::new(arrow_schema::Schema::new([Arc::new(
            arrow_schema::Field::new("id", arrow_schema::DataType::Int64, false).with_metadata(
                std::collections::HashMap::from([(
                    parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "1".to_owned(),
                )]),
            ),
        )]));
        let batch = arrow_array::RecordBatch::try_new(
            Arc::clone(&member_schema),
            vec![Arc::new(arrow_array::Int64Array::from(vec![1_i64, 2, 3]))],
        )
        .expect("the member batch");
        let mut member = parquet::arrow::ArrowWriter::try_new(Vec::new(), member_schema, None)
            .expect("the member writer");
        member.write(&batch).expect("write the member rows");
        std::fs::write(&rows, member.into_inner().expect("finish the member"))
            .expect("seed the member bytes");
        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(0)
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .expect("the fixture schema"),
        );
        let file_io = FileIO::new_with_fs();
        let manifest_path = metadata_dir.join("manifest.avro");
        let mut writer = ManifestWriterBuilder::new(
            file_io
                .new_output(path(&manifest_path))
                .expect("the Manifest output"),
            Some(SNAPSHOT),
            schema,
            PartitionSpec::unpartition_spec(),
        )
        .build_v1();
        writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(path(&rows))
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(3)
                    .file_size_in_bytes(std::fs::metadata(&rows).expect("the member exists").len())
                    .partition_spec_id(0)
                    .build()
                    .expect("the live data file"),
                0,
            )
            .expect("add the live entry");
        let manifest = writer
            .write_manifest_file()
            .await
            .expect("write the Manifest");

        let manifest_list_path = metadata_dir.join("snapshot.avro");
        let output = file_io
            .new_output(path(&manifest_list_path))
            .expect("the manifest list output")
            .writer()
            .await
            .expect("the manifest list writer");
        let mut list = ManifestListWriter::v1(output, SNAPSHOT, None);
        list.add_manifests([manifest].into_iter())
            .expect("the manifest list entry");
        list.close().await.expect("write the manifest list");

        let metadata = metadata_dir.join("00001.metadata.json");
        std::fs::write(
            &metadata,
            serde_json::to_vec_pretty(&serde_json::json!({
                "format-version": 1,
                "table-uuid": "8f6b1f8e-9c9a-4b2f-8a1f-2c8f5b0a7d31",
                "location": path(&root),
                "last-updated-ms": 1_720_000_000_000_i64,
                "last-column-id": 1,
                "schema": {
                    "type": "struct",
                    "fields": [{"id": 1, "name": "id", "required": true, "type": "long"}]
                },
                "partition-spec": [],
                "properties": {},
                "current-snapshot-id": SNAPSHOT,
                "snapshots": [{
                    "snapshot-id": SNAPSHOT,
                    "timestamp-ms": 1_720_000_000_000_i64,
                    "manifest-list": path(&manifest_list_path),
                    "summary": {"operation": "append"}
                }],
                "snapshot-log": [{
                    "timestamp-ms": 1_720_000_000_000_i64,
                    "snapshot-id": SNAPSHOT
                }],
                "metadata-log": []
            }))
            .expect("serialize the metadata fixture"),
        )
        .expect("write the metadata fixture");
        (root, metadata)
    }

    /// The picture for an Iceberg target, asked of the Session through the one
    /// command every format shares.
    #[tokio::test]
    async fn an_iceberg_session_draws_its_live_files_and_its_metadata_lineage() {
        let directory = tempfile::tempdir().expect("a scratch directory");
        let (root, metadata) = write_iceberg_fixture(directory.path()).await;
        let state = Workbench::default();
        let overview = open_iceberg_metadata_json(&state, root, metadata)
            .await
            .expect("the written Iceberg table should open");
        let session_id = overview.session_id().to_owned();

        let table = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id.clone(),
                None,
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("an Iceberg Session projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(table["rowKind"], "partition");
        assert_eq!(table["columnKind"], "fileClass");
        assert_eq!(table["columnsNative"], false);
        assert_eq!(table["leafKind"], "file");
        assert_eq!(table["recordWord"], "rows");
        assert_eq!(table["provenance"], "accountDerived");
        assert_eq!(
            table["coverage"],
            serde_json::json!({ "kind": "complete", "leaves": 1 })
        );
        assert_eq!(table["rows"][0]["label"], "()");
        assert!(table["rows"][0]["identity"].is_null());
        assert_eq!(table["columns"][0]["label"], "< 1 KiB");
        assert_eq!(table["cells"][0]["load"]["records"], 3);
        assert_eq!(table["ribbon"][0]["kind"], "tableMetadata");
        assert_eq!(table["ribbon"][1]["kind"], "manifestGroup");

        let foreign = get_quick_look_account(
            &state,
            session_id.clone(),
            None,
            QuickLookRequest {
                subject: QuickLookSubject::ParquetRowGroup { row_group: 0 },
                detail: QuickLookDetail::Folded,
            },
        )
        .await
        .expect_err("a Parquet node of a table Session needs the member it belongs to");
        assert!(foreign.contains("Iceberg table"), "{foreign}");

        // The member path is untouched by this phase: one admitted Parquet
        // child of a table Session draws the same picture a standalone file
        // does, through the same guarded resolution.
        let identities = serde_json::to_value(
            get_iceberg_account_page(
                &state,
                session_id.clone(),
                IcebergAccountPageRequest {
                    kind: iceberg_table::IcebergAccountPageKind::FileIdentities,
                    parent_ref: None,
                    offset: 0,
                    limit: 10,
                },
            )
            .await
            .expect("a retained collection should slice"),
        )
        .expect("a page serializes");
        let member = identities["items"][0]["fileRef"]
            .as_str()
            .expect("the live member carries a File Reference")
            .to_owned();
        let nested = serde_json::to_value(
            get_quick_look_account(
                &state,
                session_id,
                Some(member),
                QuickLookRequest {
                    subject: QuickLookSubject::Target,
                    detail: QuickLookDetail::Folded,
                },
            )
            .await
            .expect("an admitted Parquet member projects its own picture"),
        )
        .expect("an account serializes");
        assert_eq!(nested["rowKind"], "rowGroup");
        assert_eq!(nested["ribbon"][0]["kind"], "footer");
    }

    #[tokio::test]
    async fn csv_standard_v1_open_preview_and_query_share_the_frozen_contract() {
        let temp = tempfile::NamedTempFile::new().expect("temporary CSV");
        std::fs::write(temp.path(), "id,name\n1,Ada\n2,\n").expect("CSV fixture");
        let state = Workbench::default();
        let overview = open_csv_file(&state, temp.path().to_path_buf())
            .await
            .expect("csv-standard-v1 Open");
        let FileOverview::CsvFile { overview, .. } = overview else {
            panic!("CSV Open must publish a CSV target");
        };
        assert_eq!(overview.format.contract.contract_id, "csv-standard-v1");
        assert_eq!(overview.format.row_count, 2);
        let preview = preview_csv_data(&state, overview.session_id.clone(), 1, 1)
            .await
            .expect("bounded CSV preview");
        assert_eq!(
            preview.evidence.rows,
            vec![vec![
                Value::String("2".to_owned()),
                Value::String(String::new())
            ]]
        );
        let run = run_query(
            &state,
            &overview.session_id,
            "SELECT id, name FROM data ORDER BY id".to_owned(),
            10,
        )
        .await
        .expect("streaming CSV query");
        assert_eq!(run.total_rows, 2);
        assert_eq!(run.rows[1][1], Value::String(String::new()));
    }
}
