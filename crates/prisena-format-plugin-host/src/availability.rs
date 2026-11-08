//! The application-wide Worker Availability supervisor.
//!
//! One entry exists per plugin the Worker binary described at application
//! start (ADR-0155). A described entry starts `notStarted`; the first
//! authorized request for it spawns that plugin's process and waits for its
//! build-identity Hello, and concurrent first requests join that one attempt.
//! Failure, loss, cleanup and explicit Retry stay scoped to one entry and one
//! epoch. A refused entry stays visible as failed and requires repair.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::{
    CAPABILITY_DIRECTORY_SCHEMA_V2, CapabilityDirectoryInvalidationV1,
    CapabilityDirectoryRootStatusV1, CapabilityDirectoryRootV1, FormatCapabilityDirectoryV1,
    InspectionTargetShapeV1, MAX_CAPABILITY_DIRECTORY_BYTES, OperationClassV1,
    QualifiedFunctionImplementationV1, QuerySettingDescriptorV1, StartupAdmissionDiagnostic,
    StartupAdmissionDiagnosticCode, WorkerAvailabilityStatusV1, WorkerCapabilityEntryV1,
    WorkerRecoveryStateV1, function_format,
};

use crate::WorkerConnection;
use crate::description::{DescribedPlugin, DescriptionOutcome, PluginEntry, WorkerDescription};
use crate::diagnostic::diagnostic;
use crate::operation::host_native_base::{NativeHostBaseOwner, NativeHostPendingRoots};
use crate::recognition::RecognitionCatalog;
use crate::supervision::{StartFailure, StartedWorker};

const MAX_PENDING_START_REQUESTS: usize = 4_096;
const PROCESS_LOSS_MONITOR_MILLIS: u64 = 20;
const STREAM_RANDOM_BYTES: usize = 16;

type DirectoryListener = Arc<dyn Fn(CapabilityDirectoryInvalidationV1) + Send + Sync + 'static>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvailabilityErrorCode {
    RootUnavailable,
    UnknownEntry,
    UnknownFunction,
    AmbiguousProvider,
    SelectionMismatch,
    Unavailable,
    Canceled,
    StaleStateRevision,
    RetryNotAllowed,
    ShuttingDown,
    BoundsExceeded,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvailabilityError {
    pub code: AvailabilityErrorCode,
    pub subject: &'static str,
}

impl AvailabilityError {
    fn new(code: AvailabilityErrorCode, subject: &'static str) -> Self {
        Self { code, subject }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerAvailabilityRequest {
    pub request_reference: String,
    pub entry_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectedOperation {
    operation_key: String,
    function_id: String,
    class: OperationClassV1,
    local_file_read_lease: Option<prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
}

/// A choice from this supervisor's described plugins. It binds an operation
/// before source acceptance without claiming its Worker is running. Only the
/// supervisor can construct it; another supervisor cannot reuse it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedOperationSelection {
    stream_id: String,
    entry_reference: String,
    worker_group_id: String,
    operation: SelectedOperation,
}

/// Read-only exact ownership inventory from the actual sealed selection source.
/// This is not currency, current admission or a Source/profile constructor. The
/// borrowing lifetime prevents a selection mutation/move while it is inspected.
pub struct ValidatedSelectionOwnershipQuote<'selection> {
    inline: std::alloc::Layout,
    backings: [Option<std::alloc::Layout>;
        6 + prisena_format_plugin_contract::MAX_LOCAL_FILE_LEASE_SUFFIXES],
    _source: std::marker::PhantomData<&'selection ValidatedOperationSelection>,
}
impl ValidatedSelectionOwnershipQuote<'_> {
    /// Complete inline selection type; already included if its actual capture
    /// stores this selection by value. Never double charge it as a backing.
    pub fn inline_layout(&self) -> std::alloc::Layout {
        self.inline
    }
    /// Only actual separately allocated backings, including every unused byte
    /// of each String/Vec capacity. No new Vec/iterator Box or buffer is created.
    pub fn backing_layouts(&self) -> impl Iterator<Item = std::alloc::Layout> + '_ {
        self.backings.iter().copied().flatten()
    }
    /// Checked exact sum of the inventoried backing requests, not an estimate.
    pub fn backing_bytes(&self) -> Option<usize> {
        self.backing_layouts()
            .try_fold(0usize, |sum, layout| sum.checked_add(layout.size()))
    }
}
impl ValidatedOperationSelection {
    /// The real source type of this getter's temporary quote. A financial caller
    /// prepays it before invoking the getter if its work-span is controlled.
    pub fn native_ownership_quote_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<ValidatedSelectionOwnershipQuote<'static>>()
    }
    /// Actual immutable owner inventory, without cloning configuration/data,
    /// allocating, making payment, or accepting a caller-selected byte amount.
    pub fn native_ownership_quote(
        &self,
    ) -> Result<ValidatedSelectionOwnershipQuote<'_>, AvailabilityError> {
        use std::alloc::Layout;
        let fail = || {
            AvailabilityError::new(
                AvailabilityErrorCode::BoundsExceeded,
                "native-selection-ownership",
            )
        };
        let mut backings =
            [None; 6 + prisena_format_plugin_contract::MAX_LOCAL_FILE_LEASE_SUFFIXES];
        for (slot, value) in [
            &self.stream_id,
            &self.entry_reference,
            &self.worker_group_id,
            &self.operation.operation_key,
            &self.operation.function_id,
        ]
        .into_iter()
        .enumerate()
        {
            if value.capacity() != 0 {
                backings[slot] = Some(Layout::array::<u8>(value.capacity()).map_err(|_| fail())?);
            }
        }
        if let Some(policy) = &self.operation.local_file_read_lease {
            if policy.absent_suffixes.len()
                > prisena_format_plugin_contract::MAX_LOCAL_FILE_LEASE_SUFFIXES
            {
                return Err(fail());
            }
            if policy.absent_suffixes.capacity() != 0 {
                backings[5] = Some(
                    Layout::array::<String>(policy.absent_suffixes.capacity())
                        .map_err(|_| fail())?,
                );
            }
            for (index, suffix) in policy.absent_suffixes.iter().enumerate() {
                if suffix.capacity() != 0 {
                    backings[6 + index] =
                        Some(Layout::array::<u8>(suffix.capacity()).map_err(|_| fail())?);
                }
            }
        }
        let quote = ValidatedSelectionOwnershipQuote {
            inline: Layout::new::<Self>(),
            backings,
            _source: std::marker::PhantomData,
        };
        quote.backing_bytes().ok_or_else(fail)?;
        Ok(quote)
    }

    pub fn entry_reference(&self) -> &str {
        &self.entry_reference
    }
    pub fn worker_group_id(&self) -> &str {
        &self.worker_group_id
    }
    pub fn operation_key(&self) -> &str {
        &self.operation.operation_key
    }
    pub fn function_id(&self) -> &str {
        &self.operation.function_id
    }
    pub fn class(&self) -> OperationClassV1 {
        self.operation.class
    }
    pub fn local_file_read_lease(
        &self,
    ) -> Option<&prisena_format_plugin_contract::LocalFileReadLeasePolicyV1> {
        self.operation.local_file_read_lease.as_ref()
    }
}

/// Borrowed only from the actual selected directory Entry. Another caller
/// cannot construct this recipe from ids/amounts or a cloned ReadyWorker.
pub(crate) struct ReadyRecipe<'entry> {
    pub(crate) entry_reference: &'entry str,
    pub(crate) worker_group_id: &'entry str,
    pub(crate) epoch_reference: &'entry str,
    pub(crate) connection: &'entry Arc<WorkerConnection>,
}

#[derive(Clone)]
pub struct ReadyWorker {
    pub entry_reference: String,
    pub worker_group_id: String,
    pub epoch_reference: String,
    pub connection: Arc<WorkerConnection>,
}

impl std::fmt::Debug for ReadyWorker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReadyWorker")
            .field("entry_reference", &self.entry_reference)
            .field("worker_group_id", &self.worker_group_id)
            .field("epoch_reference", &self.epoch_reference)
            .finish_non_exhaustive()
    }
}

/// One described plugin that opens a format ([`FormatCapabilitySupervisor::plugin_openers`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginOpener {
    pub plugin_id: String,
    pub format_id: String,
    pub open_order: u16,
}

#[derive(Clone)]
pub struct FormatCapabilitySupervisor {
    inner: Arc<SupervisorInner>,
}

struct SupervisorInner {
    state: Mutex<SupervisorState>,
    changed: Condvar,
    listener: Mutex<Option<DirectoryListener>>,
    process_source_factory:
        std::sync::OnceLock<&'static dyn crate::NativeWorkerProcessSourceFactory>,
}

struct SupervisorState {
    stream_id: String,
    revision: u64,
    root_status: CapabilityDirectoryRootStatusV1,
    root_diagnostics: Vec<StartupAdmissionDiagnostic>,
    executable: Option<PathBuf>,
    entries: Vec<EntryState>,
    stopping: bool,
    /// New work is fenced at `stopping`; exit must wait until the actual
    /// Worker shutdown and outstanding cleanup operations have returned.
    shutdown_complete: bool,
    next_request: u64,
    waiters: BTreeMap<u64, WaitingRequest>,
    active_tasks: usize,
}

struct EntryState {
    plugin_id: String,
    entry_reference: String,
    state_revision: u64,
    status: WorkerAvailabilityStatusV1,
    recovery: WorkerRecoveryStateV1,
    epoch_reference: Option<String>,
    diagnostics: Vec<StartupAdmissionDiagnostic>,
    /// Routing identity: described, or for a refused entry the one derived
    /// from its plugin identity.
    provider_id: Option<String>,
    expected_function_ids: Vec<String>,
    /// The declaration's `open.order`, as described (also for a refused entry).
    open_order: u16,
    plugin: Option<Arc<DescribedPlugin>>,
    operations: Vec<SelectedOperation>,
    started: Option<StartedWorker>,
    // Inline empty ordinary metadata. Links are the SAME original-paid native
    // registries, outside accounts and the actual connections they retain.
    retired_host_bodies: NativeHostPendingRoots,
    monitor: Option<std::thread::JoinHandle<()>>,
    monitor_running: bool,
    attempt: u64,
}

impl EntryState {
    fn new(entry: PluginEntry) -> Self {
        let mut state = Self {
            plugin_id: entry.plugin_id().to_owned(),
            entry_reference: random_reference("worker-entry"),
            state_revision: 1,
            status: WorkerAvailabilityStatusV1::NotStarted,
            recovery: WorkerRecoveryStateV1::None,
            epoch_reference: None,
            diagnostics: Vec::new(),
            provider_id: None,
            expected_function_ids: Vec::new(),
            open_order: 0,
            plugin: None,
            operations: Vec::new(),
            started: None,
            retired_host_bodies: NativeHostPendingRoots::default(),
            monitor: None,
            monitor_running: false,
            attempt: 0,
        };
        match entry {
            PluginEntry::Described(plugin) => {
                state.provider_id = Some(plugin.provider_id.clone());
                state.expected_function_ids = plugin.functions.clone();
                state.open_order = plugin.open_order;
                state.operations = plugin
                    .operation_catalog
                    .operations
                    .iter()
                    .map(|operation| SelectedOperation {
                        operation_key: operation.operation_key.clone(),
                        function_id: operation.function_id.clone(),
                        class: operation.class,
                        local_file_read_lease: operation.local_file_read_lease.clone(),
                    })
                    .collect();
                state.plugin = Some(Arc::new(*plugin));
            }
            PluginEntry::Refused(refused) => {
                state.provider_id = refused.provider_id;
                state.expected_function_ids = refused.expected_function_ids;
                state.open_order = refused.open_order;
                state.status = WorkerAvailabilityStatusV1::Failed;
                state.recovery = WorkerRecoveryStateV1::RepairRequired;
                state.diagnostics = vec![diagnostic(refused.code, refused.subject)];
            }
        }
        state
    }

    fn fail(&mut self, code: StartupAdmissionDiagnosticCode, subject: &str) {
        self.status = WorkerAvailabilityStatusV1::Failed;
        self.recovery = recovery_for(code);
        self.epoch_reference = None;
        self.started = None;
        self.diagnostics = vec![diagnostic(code, subject)];
        self.state_revision = self.state_revision.saturating_add(1);
    }
}

struct WaitingRequest {
    owner: String,
    entry_index: usize,
    attempt: u64,
}

impl FormatCapabilitySupervisor {
    /// Publish one entry per described plugin. A binary that could not be
    /// described leaves no entry and fails the directory root instead.
    pub fn new(description: WorkerDescription) -> Self {
        let mut state = SupervisorState {
            stream_id: random_reference("availability"),
            revision: 1,
            root_status: CapabilityDirectoryRootStatusV1::Ready,
            root_diagnostics: Vec::new(),
            executable: None,
            entries: Vec::new(),
            stopping: false,
            shutdown_complete: false,
            next_request: 1,
            waiters: BTreeMap::new(),
            active_tasks: 0,
        };
        match description.outcome {
            DescriptionOutcome::Unavailable { code, subject } => {
                state.root_status = CapabilityDirectoryRootStatusV1::Failed;
                state.root_diagnostics = vec![diagnostic(code, subject)];
            }
            DescriptionOutcome::Entries {
                executable,
                entries,
            } => {
                state.executable = Some(executable);
                state.entries = entries.into_iter().map(EntryState::new).collect();
            }
        }
        Self {
            inner: Arc::new(SupervisorInner {
                state: Mutex::new(state),
                changed: Condvar::new(),
                listener: Mutex::new(None),
                process_source_factory: std::sync::OnceLock::new(),
            }),
        }
    }

    /// Install a source-selected static factory before any process launch.
    /// No factory Arc, account, allowance, worker or native constructor is made.
    pub fn with_native_process_source_factory(
        self,
        factory: &'static dyn crate::NativeWorkerProcessSourceFactory,
    ) -> Self {
        let _ = self.inner.process_source_factory.set(factory);
        self
    }

    pub fn set_directory_listener(
        &self,
        listener: impl Fn(CapabilityDirectoryInvalidationV1) + Send + Sync + 'static,
    ) {
        *lock(&self.inner.listener) = Some(Arc::new(listener));
    }

    pub fn read_directory(&self) -> Result<FormatCapabilityDirectoryV1, AvailabilityError> {
        let directory = {
            let state = lock(&self.inner.state);
            project_directory(&state)
        };
        let encoded = serde_json::to_vec(&directory)
            .map_err(|_| AvailabilityError::new(AvailabilityErrorCode::Internal, "directory"))?;
        if encoded.len() > MAX_CAPABILITY_DIRECTORY_BYTES {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::BoundsExceeded,
                "directory",
            ));
        }
        Ok(directory)
    }

    /// Offline recognition from every admitted plugin, usable while its
    /// Worker is unstarted, starting or failed.
    pub fn recognition_catalog(&self) -> RecognitionCatalog {
        let state = lock(&self.inner.state);
        RecognitionCatalog::new(
            state
                .entries
                .iter()
                .filter_map(|entry| Some(entry.plugin.as_ref()?.recognition.clone()))
                .collect(),
        )
    }

    /// Unqualified lookup succeeds only when exactly one plugin declares the
    /// operation. Worker liveness never breaks a tie or selects a fallback.
    pub fn resolve_operation(
        &self,
        operation_key: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_selection(None, None, |operation| {
            operation.operation_key == operation_key
        })
    }

    pub fn resolve_operation_for_provider(
        &self,
        worker_group_id: &str,
        operation_key: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_selection(Some(worker_group_id), None, |operation| {
            operation.operation_key == operation_key
        })
    }

    /// Resolve an accepted semantic operation without starting its provider.
    pub fn resolve_function_for_provider(
        &self,
        worker_group_id: &str,
        function_id: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_selection(Some(worker_group_id), Some(function_id), |operation| {
            operation.function_id == function_id
        })
    }

    /// Every described plugin that declares `function_id`, admitted or not, in
    /// identity order. Settings can name a plugin even while it requires
    /// repair or explicit retry.
    pub fn plugins_declaring(&self, function_id: &str) -> Vec<String> {
        let state = lock(&self.inner.state);
        if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
            return Vec::new();
        }
        state
            .entries
            .iter()
            .filter(|entry| {
                entry
                    .expected_function_ids
                    .iter()
                    .any(|id| id == function_id)
            })
            .map(|entry| entry.plugin_id.clone())
            .collect()
    }

    /// Every described plugin that opens a format, admitted or not: its
    /// identity, the format its `<format>.open` Function names and its
    /// declared `open.order`, in identity order. Whole-plugin defaults are
    /// chosen among these, even while a plugin requires repair or explicit
    /// retry, so a default never moves because a plugin failed.
    pub fn plugin_openers(&self) -> Vec<PluginOpener> {
        let state = lock(&self.inner.state);
        if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
            return Vec::new();
        }
        state
            .entries
            .iter()
            .filter_map(|entry| {
                let format_id = entry.expected_function_ids.iter().find_map(|function| {
                    function
                        .strip_suffix(".open")
                        .filter(|format| function_format(function) == Some(*format))
                })?;
                Some(PluginOpener {
                    plugin_id: entry.plugin_id.clone(),
                    format_id: format_id.to_owned(),
                    open_order: entry.open_order,
                })
            })
            .collect()
    }

    /// Every Query setting an admitted plugin's Query declares, each key once,
    /// in the order the catalogs state them. The Host stores and freezes the
    /// ones its settings document does not type by these declarations.
    pub fn query_setting_descriptors(&self) -> Vec<QuerySettingDescriptorV1> {
        let state = lock(&self.inner.state);
        let mut descriptors: Vec<QuerySettingDescriptorV1> = Vec::new();
        if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
            return descriptors;
        }
        let declared = state
            .entries
            .iter()
            .filter_map(|entry| entry.plugin.as_ref())
            .flat_map(|plugin| &plugin.operation_catalog.operations)
            .filter_map(|operation| operation.query.as_ref())
            .flat_map(|query| &query.settings);
        for descriptor in declared {
            if !descriptors
                .iter()
                .any(|known| known.key() == descriptor.key())
            {
                descriptors.push(descriptor.clone());
            }
        }
        descriptors
    }

    /// Whether an admitted plugin opens a file-shaped target, so the native
    /// File menu can offer Open File.
    pub fn opens_file_targets(&self) -> bool {
        let state = lock(&self.inner.state);
        state.root_status == CapabilityDirectoryRootStatusV1::Ready
            && state.entries.iter().any(|entry| {
                entry.plugin.as_ref().is_some_and(|plugin| {
                    plugin.target_shape == InspectionTargetShapeV1::File
                        && entry
                            .operations
                            .iter()
                            .any(|operation| operation.class == OperationClassV1::Open)
                })
            })
    }

    /// Admit a native picker shape against this exact described Open, without
    /// starting its Worker or trusting a WebView-supplied source form.
    pub fn validate_local_source_shape(
        &self,
        selection: &ValidatedOperationSelection,
        shape: InspectionTargetShapeV1,
    ) -> Result<(), AvailabilityError> {
        use prisena_format_plugin_contract::OperationAuthorityKindV1;
        let state = lock(&self.inner.state);
        if state.stream_id != selection.stream_id
            || state.stopping
            || state.root_status != CapabilityDirectoryRootStatusV1::Ready
        {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::SelectionMismatch,
                "inventory",
            ));
        }
        let entry = state
            .entries
            .iter()
            .find(|entry| {
                entry.entry_reference == selection.entry_reference
                    && entry.provider_id.as_deref() == Some(selection.worker_group_id.as_str())
                    && entry.operations.contains(&selection.operation)
            })
            .ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::SelectionMismatch, "operation")
            })?;
        let plugin = entry
            .plugin
            .as_ref()
            .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::Unavailable, "plugin"))?;
        let authority = match shape {
            InspectionTargetShapeV1::File => OperationAuthorityKindV1::LocalFileRead,
            InspectionTargetShapeV1::Directory => OperationAuthorityKindV1::LocalDirectoryRead,
        };
        if plugin.target_shape != shape
            || selection.class() != OperationClassV1::Open
            || !plugin.operation_catalog.operations.iter().any(|operation| {
                operation.operation_key == selection.operation_key()
                    && operation.class == OperationClassV1::Open
                    && operation.required_authority.contains(&authority)
            })
        {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::SelectionMismatch,
                "source-shape",
            ));
        }
        Ok(())
    }

    /// Admit a Host-captured copy (ADR-0242) for this exact described Open,
    /// without starting its Worker: the plugin opens file targets and its
    /// Open declares `capturedCopy`. Any other plugin is refused, so no copy
    /// is made for a plugin that cannot read it. The Open Copy dispatch
    /// (WP12f) calls this when it accepts the source and again before it
    /// captures; the Host's prepared Submit and the Worker check the same
    /// declaration again.
    pub fn validate_captured_copy_source(
        &self,
        selection: &ValidatedOperationSelection,
    ) -> Result<(), AvailabilityError> {
        self.validate_file_open_authority(
            selection,
            prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead,
            "captured-copy-source",
        )
    }

    /// Check the exact file Open's Reader declaration without starting a Worker.
    /// Actual compiled backend, original funding and native qualification remain
    /// independent requirements at Prepared/dispatch.
    pub fn validate_reader_range_source(
        &self,
        selection: &ValidatedOperationSelection,
    ) -> Result<(), AvailabilityError> {
        self.validate_file_open_authority(
            selection,
            prisena_format_plugin_contract::OperationAuthorityKindV1::ReaderRangeRead,
            "reader-range-source",
        )
    }

    fn validate_file_open_authority(
        &self,
        selection: &ValidatedOperationSelection,
        authority: prisena_format_plugin_contract::OperationAuthorityKindV1,
        subject: &'static str,
    ) -> Result<(), AvailabilityError> {
        let state = lock(&self.inner.state);
        if state.stream_id != selection.stream_id
            || state.stopping
            || state.root_status != CapabilityDirectoryRootStatusV1::Ready
        {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::SelectionMismatch,
                "inventory",
            ));
        }
        let entry = state
            .entries
            .iter()
            .find(|entry| {
                entry.entry_reference == selection.entry_reference
                    && entry.provider_id.as_deref() == Some(selection.worker_group_id.as_str())
                    && entry.operations.contains(&selection.operation)
            })
            .ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::SelectionMismatch, "operation")
            })?;
        let plugin = entry
            .plugin
            .as_ref()
            .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::Unavailable, "plugin"))?;
        if plugin.target_shape != InspectionTargetShapeV1::File
            || selection.class() != OperationClassV1::Open
            || !plugin.operation_catalog.operations.iter().any(|operation| {
                operation.operation_key == selection.operation_key()
                    && operation.class == OperationClassV1::Open
                    && operation.required_authority.contains(&authority)
            })
        {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::SelectionMismatch,
                subject,
            ));
        }
        Ok(())
    }

    fn resolve_selection(
        &self,
        provider: Option<&str>,
        function_id: Option<&str>,
        matches: impl Fn(&SelectedOperation) -> bool,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        let state = lock(&self.inner.state);
        if state.stopping {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::ShuttingDown,
                "worker",
            ));
        }
        if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::RootUnavailable,
                "inventory",
            ));
        }
        // A refused entry has no admitted catalog; it still owns its declared
        // Functions so a qualified request is explained as unavailable.
        let index = unique_entry(
            state
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let owned = provider.is_none_or(|id| entry.provider_id.as_deref() == Some(id));
                    let declared = entry.operations.iter().any(&matches)
                        || function_id.is_some_and(|function| {
                            entry.plugin.is_none()
                                && entry.expected_function_ids.iter().any(|id| id == function)
                        });
                    (owned && declared).then_some(index)
                }),
            "operation",
        )?;
        let entry = &state.entries[index];
        if matches!(
            entry.status,
            WorkerAvailabilityStatusV1::Failed | WorkerAvailabilityStatusV1::Stopping
        ) {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::Unavailable,
                "worker",
            ));
        }
        let mut operations = entry
            .operations
            .iter()
            .filter(|operation| matches(operation));
        let operation = operations
            .next()
            .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::Unavailable, "worker"))?
            .clone();
        if operations.next().is_some() {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::AmbiguousProvider,
                "function-operation",
            ));
        }
        Ok(ValidatedOperationSelection {
            stream_id: state.stream_id.clone(),
            entry_reference: entry.entry_reference.clone(),
            worker_group_id: entry.provider_id.clone().ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::Internal, "provider")
            })?,
            operation,
        })
    }

    pub fn begin_validated_operation_request(
        &self,
        selection: &ValidatedOperationSelection,
        owner: impl Into<String>,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let index = {
            let state = lock(&self.inner.state);
            if state.stream_id != selection.stream_id {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::SelectionMismatch,
                    "inventory",
                ));
            }
            state
                .entries
                .iter()
                .position(|entry| {
                    entry.entry_reference == selection.entry_reference
                        && entry.provider_id.as_deref() == Some(selection.worker_group_id.as_str())
                        && entry.operations.contains(&selection.operation)
                })
                .ok_or_else(|| {
                    AvailabilityError::new(AvailabilityErrorCode::SelectionMismatch, "operation")
                })?
        };
        self.begin_entry_request(index, owner.into())
    }

    fn begin_entry_request(
        &self,
        entry_index: usize,
        owner: String,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let mut launch = None;
        let (request, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::ShuttingDown,
                    "worker",
                ));
            }
            if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::RootUnavailable,
                    "inventory",
                ));
            }
            if state.waiters.len() >= MAX_PENDING_START_REQUESTS {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::BoundsExceeded,
                    "startup-requests",
                ));
            }
            if entry_index >= state.entries.len() {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::UnknownEntry,
                    "entry",
                ));
            }
            if matches!(
                state.entries[entry_index].status,
                WorkerAvailabilityStatusV1::Failed | WorkerAvailabilityStatusV1::Stopping
            ) {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Unavailable,
                    "worker",
                ));
            }
            let request_id = state.next_request;
            state.next_request = state.next_request.checked_add(1).ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::BoundsExceeded, "request")
            })?;
            let mut event = None;
            if state.entries[entry_index].status == WorkerAvailabilityStatusV1::NotStarted {
                let entry = &mut state.entries[entry_index];
                entry.attempt = entry.attempt.saturating_add(1);
                entry.status = WorkerAvailabilityStatusV1::Starting;
                entry.recovery = WorkerRecoveryStateV1::None;
                entry.diagnostics.clear();
                entry.state_revision = entry.state_revision.saturating_add(1);
                launch = Some((entry_index, entry.attempt));
                state.active_tasks = state.active_tasks.saturating_add(1);
                event = Some(commit(&mut state));
            }
            let attempt = state.entries[entry_index].attempt;
            state.waiters.insert(
                request_id,
                WaitingRequest {
                    owner,
                    entry_index,
                    attempt,
                },
            );
            (
                WorkerAvailabilityRequest {
                    request_reference: format!("request-{request_id}"),
                    entry_reference: state.entries[entry_index].entry_reference.clone(),
                },
                event,
            )
        };
        if let Some(event) = event {
            emit(&self.inner, event);
        }
        if let Some((index, attempt)) = launch {
            spawn_launch(Arc::clone(&self.inner), index, attempt);
        }
        Ok(request)
    }

    /// Finite native callee entry for a real already-ready selected Worker.
    /// Creates no request String/waiter/launch or fallback. A cold Worker remains
    /// unavailable until its complete paid startup path is source-qualified.
    /// The exact source recipe/new String and controller layouts are paid by
    /// the SAME original Task before the source callee constructs any owner.
    pub fn acquire_native_ready_operation<P: crate::native_availability::NativeReadyWorkerPayer>(
        &self,
        selection: &ValidatedOperationSelection,
        payer: &P,
    ) -> Result<crate::native_availability::NativePaidReadyWorker<P::Loan>, AvailabilityError> {
        let state = lock(&self.inner.state);
        if state.stopping
            || state.root_status != CapabilityDirectoryRootStatusV1::Ready
            || state.stream_id != selection.stream_id
        {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::SelectionMismatch,
                "inventory",
            ));
        }
        let entry = state
            .entries
            .iter()
            .find(|entry| {
                entry.entry_reference == selection.entry_reference
                    && entry.provider_id.as_deref() == Some(selection.worker_group_id.as_str())
                    && entry.operations.contains(&selection.operation)
            })
            .ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::SelectionMismatch, "operation")
            })?;
        if entry.status != WorkerAvailabilityStatusV1::Ready {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::Unavailable,
                "native-worker-cold",
            ));
        }
        let internal = || AvailabilityError::new(AvailabilityErrorCode::Internal, "worker");
        let recipe = ReadyRecipe {
            entry_reference: &entry.entry_reference,
            worker_group_id: entry.provider_id.as_deref().ok_or_else(internal)?,
            epoch_reference: entry.epoch_reference.as_deref().ok_or_else(internal)?,
            connection: entry
                .started
                .as_ref()
                .and_then(StartedWorker::connection_ref)
                .ok_or_else(internal)?,
        };
        if !recipe.connection.is_live() {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::Unavailable,
                "worker",
            ));
        }
        crate::native_availability::NativePaidReadyWorker::new(recipe, payer)
    }

    pub fn wait_for_request(
        &self,
        request: &WorkerAvailabilityRequest,
    ) -> Result<ReadyWorker, AvailabilityError> {
        let request_id = parse_request_reference(&request.request_reference)?;
        let mut state = lock(&self.inner.state);
        loop {
            let Some(waiting) = state.waiters.get(&request_id) else {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Canceled,
                    "request",
                ));
            };
            let entry_index = waiting.entry_index;
            if request.entry_reference != state.entries[entry_index].entry_reference {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::SelectionMismatch,
                    "entry",
                ));
            }
            if waiting.attempt != state.entries[entry_index].attempt {
                state.waiters.remove(&request_id);
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Unavailable,
                    "worker-attempt",
                ));
            }
            let entry = &state.entries[entry_index];
            match entry.status {
                WorkerAvailabilityStatusV1::Ready => {
                    let internal =
                        || AvailabilityError::new(AvailabilityErrorCode::Internal, "worker");
                    let ready = ReadyWorker {
                        entry_reference: entry.entry_reference.clone(),
                        worker_group_id: entry.provider_id.clone().ok_or_else(internal)?,
                        epoch_reference: entry.epoch_reference.clone().ok_or_else(internal)?,
                        connection: entry
                            .started
                            .as_ref()
                            .map(StartedWorker::connection)
                            .ok_or_else(internal)?,
                    };
                    state.waiters.remove(&request_id);
                    return Ok(ready);
                }
                WorkerAvailabilityStatusV1::Failed => {
                    state.waiters.remove(&request_id);
                    return Err(AvailabilityError::new(
                        AvailabilityErrorCode::Unavailable,
                        "worker",
                    ));
                }
                WorkerAvailabilityStatusV1::Stopping => {
                    state.waiters.remove(&request_id);
                    return Err(AvailabilityError::new(
                        AvailabilityErrorCode::ShuttingDown,
                        "worker",
                    ));
                }
                WorkerAvailabilityStatusV1::NotStarted | WorkerAvailabilityStatusV1::Starting => {
                    state = self
                        .inner
                        .changed
                        .wait(state)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            }
        }
    }

    pub fn cancel_request(&self, request_reference: &str) -> bool {
        let Ok(request_id) = parse_request_reference(request_reference) else {
            return false;
        };
        let removed = lock(&self.inner.state)
            .waiters
            .remove(&request_id)
            .is_some();
        if removed {
            self.inner.changed.notify_all();
        }
        removed
    }

    pub fn cancel_owner(&self, owner: &str) -> usize {
        let removed = {
            let mut state = lock(&self.inner.state);
            let before = state.waiters.len();
            state.waiters.retain(|_, waiting| waiting.owner != owner);
            before - state.waiters.len()
        };
        if removed > 0 {
            self.inner.changed.notify_all();
        }
        removed
    }

    /// Start a replacement process for a `failed/retryable` entry whose prior
    /// process group is already cleaned up. Nothing is re-described: the
    /// replacement must reproduce the same Hello and gets a fresh epoch.
    pub fn retry_failed_entry(
        &self,
        entry_reference: &str,
        expected_state_revision: u64,
    ) -> Result<CapabilityDirectoryInvalidationV1, AvailabilityError> {
        let (index, attempt, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::ShuttingDown,
                    "worker",
                ));
            }
            let index = state
                .entries
                .iter()
                .position(|entry| entry.entry_reference == entry_reference)
                .ok_or_else(|| {
                    AvailabilityError::new(AvailabilityErrorCode::UnknownEntry, "entry")
                })?;
            let entry = &mut state.entries[index];
            if entry.state_revision != expected_state_revision {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::StaleStateRevision,
                    "entry-revision",
                ));
            }
            if entry.status != WorkerAvailabilityStatusV1::Failed
                || entry.recovery != WorkerRecoveryStateV1::Retryable
                || entry.plugin.is_none()
            {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::RetryNotAllowed,
                    "entry",
                ));
            }
            entry.attempt = entry.attempt.saturating_add(1);
            entry.status = WorkerAvailabilityStatusV1::Starting;
            entry.recovery = WorkerRecoveryStateV1::None;
            entry.epoch_reference = None;
            entry.diagnostics.clear();
            entry.state_revision = entry.state_revision.saturating_add(1);
            let attempt = entry.attempt;
            state.active_tasks = state.active_tasks.saturating_add(1);
            (index, attempt, commit(&mut state))
        };
        emit(&self.inner, event.clone());
        spawn_launch(Arc::clone(&self.inner), index, attempt);
        Ok(event)
    }

    pub fn shutdown_pending(&self) -> bool {
        !lock(&self.inner.state).shutdown_complete
    }

    /// Fence all new work, stop every started Worker within its deadlines and
    /// wait for outstanding start, monitor and cleanup tasks.
    pub fn shutdown(&self) {
        let (started, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                while !state.shutdown_complete {
                    state = self
                        .inner
                        .changed
                        .wait(state)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
                return;
            }
            state.stopping = true;
            state.root_status = CapabilityDirectoryRootStatusV1::Stopping;
            state.waiters.clear();
            let mut started = Vec::new();
            for (index, entry) in state.entries.iter_mut().enumerate() {
                entry.attempt = entry.attempt.saturating_add(1);
                entry.status = WorkerAvailabilityStatusV1::Stopping;
                entry.recovery = WorkerRecoveryStateV1::None;
                entry.epoch_reference = None;
                entry.state_revision = entry.state_revision.saturating_add(1);
                if let Some(worker) = entry.started.take() {
                    started.push((index, worker));
                }
            }
            (started, commit(&mut state))
        };
        self.inner.changed.notify_all();
        emit(&self.inner, event);

        let shutdowns = started
            .into_iter()
            .map(|(index, worker)| {
                let inner = Arc::clone(&self.inner);
                std::thread::spawn(move || {
                    let (result, pending) = worker.shutdown();
                    retain_stopped_host_body(&inner, index, pending);
                    result
                })
            })
            .collect::<Vec<_>>();
        for shutdown in shutdowns {
            let _ = shutdown.join();
        }

        let mut state = lock(&self.inner.state);
        while state.active_tasks > 0 {
            state = self
                .inner
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        drop(state);
        // active_tasks is only bookkeeping. Each actual existing monitor's
        // JoinHandle must also be consumed outside all graph/account locks.
        let entries = lock(&self.inner.state).entries.len();
        for index in 0..entries {
            let monitor = lock(&self.inner.state).entries[index].monitor.take();
            if let Some(monitor) = monitor {
                let _ = monitor.join();
            }
        }
        self.retire_inactive_host_bodies();
        let mut state = lock(&self.inner.state);
        state.shutdown_complete = true;
        self.inner.changed.notify_all();
    }

    /// Retry actual stopped Host body destruction after late Session/Job/result
    /// aliases end. This creates no work/account/receipt and says nothing about
    /// separately funded transport/runtime heaps or successful HDFS admission.
    pub fn retire_inactive_host_bodies(&self) {
        let entries = lock(&self.inner.state).entries.len();
        for index in 0..entries {
            retry_stopped_host_bodies(&self.inner, index);
        }
    }
}

impl Drop for SupervisorInner {
    fn drop(&mut self) {
        // Unique native owner, with no supervisor mutex held. If known aliases
        // have now ended, physically retire; unknown roots retain original debt.
        let state = self
            .state
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for entry in &mut state.entries {
            entry.retired_host_bodies.retry_physical_retirement();
        }
    }
}

fn retain_stopped_host_body(
    inner: &SupervisorInner,
    index: usize,
    pending: Option<NativeHostBaseOwner>,
) {
    if let Some(owner) = pending {
        let mut state = lock(&inner.state);
        if let Some(entry) = state.entries.get_mut(index) {
            entry.retired_host_bodies.retain(owner);
        } else {
            std::mem::forget(owner);
        }
    }
}
fn retry_stopped_host_bodies(inner: &SupervisorInner, index: usize) {
    let mut pending = {
        let mut state = lock(&inner.state);
        let Some(entry) = state.entries.get_mut(index) else {
            return;
        };
        std::mem::take(&mut entry.retired_host_bodies)
    };
    // Actual joins, field destruction and Core loan callbacks run HERE, with
    // no supervisor/channel/fee/account lock held by this driver.
    pending.retry_physical_retirement();
    let mut state = lock(&inner.state);
    if let Some(entry) = state.entries.get_mut(index) {
        entry.retired_host_bodies.append(pending);
    }
}

fn spawn_launch(inner: Arc<SupervisorInner>, index: usize, attempt: u64) {
    std::thread::spawn(move || {
        let inputs = {
            let state = lock(&inner.state);
            let current = !state.stopping
                && state.entries.get(index).is_some_and(|entry| {
                    entry.attempt == attempt && entry.status == WorkerAvailabilityStatusV1::Starting
                });
            current.then(|| {
                (
                    state.executable.clone(),
                    state.entries[index].plugin.clone(),
                )
            })
        };
        let result = inputs.map(|inputs| match inputs {
            (Some(executable), Some(plugin)) => crate::supervision::start_worker_with_source(
                &executable,
                &plugin,
                inner.process_source_factory.get().copied(),
            ),
            _ => Err(StartFailure {
                code: StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
                subject: "worker".into(),
                message: "no described Worker binary for this entry".into(),
            }),
        });
        complete_launch(&inner, index, attempt, result);
        finish_task(&inner);
    });
}

fn complete_launch(
    inner: &Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    result: Option<Result<StartedWorker, StartFailure>>,
) {
    let Some(result) = result else {
        return;
    };
    let mut stale = None;
    let mut failure_log = None;
    let mut monitor = false;
    let event = {
        let mut state = lock(&inner.state);
        let current = !state.stopping
            && state.entries.get(index).is_some_and(|entry| {
                entry.attempt == attempt && entry.status == WorkerAvailabilityStatusV1::Starting
            });
        if !current {
            stale = result.ok();
            None
        } else {
            let entry = &mut state.entries[index];
            match result {
                Ok(started) => {
                    entry.epoch_reference = Some(format!(
                        "{}:{}",
                        entry.entry_reference,
                        started.process_epoch()
                    ));
                    if let Some(epoch) = &entry.epoch_reference {
                        started.canonicalize_diagnostic_epoch(epoch);
                    }
                    entry.started = Some(started);
                    entry.status = WorkerAvailabilityStatusV1::Ready;
                    entry.recovery = WorkerRecoveryStateV1::None;
                    entry.diagnostics.clear();
                    entry.state_revision = entry.state_revision.saturating_add(1);
                    monitor = true;
                }
                Err(failure) => {
                    entry.fail(failure.code, &failure.subject);
                    failure_log = Some(failure.message);
                }
            }
            Some(commit(&mut state))
        }
    };
    if let Some(started) = stale {
        let (_result, pending) = started.shutdown();
        retain_stopped_host_body(inner, index, pending);
    }
    if let Some(message) = failure_log {
        eprintln!("prisena format worker: {message}");
    }
    if let Some(event) = event {
        inner.changed.notify_all();
        emit(inner, event);
    }
    if monitor {
        spawn_monitor(Arc::clone(inner), index, attempt);
    }
}

/// Fence the epoch as soon as the process or a lane is lost; cleanup then
/// makes the entry retryable.
fn spawn_monitor(inner: Arc<SupervisorInner>, index: usize, _attempt: u64) {
    // Keep one existing monitor per plugin across ordinary retries. A retired
    // root does not spawn another task and does not restrict the next epoch.
    let old = {
        let mut state = lock(&inner.state);
        if state.stopping {
            return;
        }
        let Some(entry) = state.entries.get_mut(index) else {
            return;
        };
        if entry.monitor_running {
            return;
        }
        entry.monitor.take()
    };
    if let Some(old) = old {
        let _ = old.join();
    }
    let mut state = lock(&inner.state);
    if state.stopping {
        return;
    }
    let Some(entry) = state.entries.get_mut(index) else {
        return;
    };
    if entry.monitor_running {
        return;
    }
    entry.monitor_running = true;
    state.active_tasks = state.active_tasks.saturating_add(1);
    let weak = Arc::downgrade(&inner);
    let handle = std::thread::spawn(move || {
        let _lifetime = MonitorLifetime {
            inner: weak.clone(),
            index,
        };
        loop {
            std::thread::sleep(Duration::from_millis(PROCESS_LOSS_MONITOR_MILLIS));
            let Some(inner) = weak.upgrade() else {
                return;
            };
            retry_stopped_host_bodies(&inner, index);
            let failure = {
                let mut state = lock(&inner.state);
                if state.stopping {
                    return;
                }
                let Some(entry) = state.entries.get_mut(index) else {
                    return;
                };
                if entry.status != WorkerAvailabilityStatusV1::Ready {
                    if entry.recovery == WorkerRecoveryStateV1::CleanupPending
                        || !entry.retired_host_bodies.is_empty()
                    {
                        continue;
                    }
                    return;
                }
                let live = entry.started.as_mut().is_some_and(StartedWorker::is_live);
                if live {
                    None
                } else {
                    let entry = &mut state.entries[index];
                    let started = entry.started.take();
                    let attempt = entry.attempt;
                    entry.status = WorkerAvailabilityStatusV1::Failed;
                    entry.recovery = WorkerRecoveryStateV1::CleanupPending;
                    entry.epoch_reference = None;
                    entry.diagnostics = vec![diagnostic(
                        StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                        entry.plugin_id.clone(),
                    )];
                    entry.state_revision = entry.state_revision.saturating_add(1);
                    let plugin = entry.plugin_id.clone();
                    state.active_tasks = state.active_tasks.saturating_add(1);
                    Some((started, plugin, attempt, commit(&mut state)))
                }
            };
            let Some((started, plugin, attempt, event)) = failure else {
                continue;
            };
            eprintln!("prisena format worker: plugin {plugin} lost its process or a lane");
            inner.changed.notify_all();
            emit(&inner, event);
            spawn_cleanup(Arc::clone(&inner), index, attempt, started);
        }
    });
    state.entries[index].monitor = Some(handle);
}
struct MonitorLifetime {
    inner: std::sync::Weak<SupervisorInner>,
    index: usize,
}
impl Drop for MonitorLifetime {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            let mut state = lock(&inner.state);
            if let Some(entry) = state.entries.get_mut(self.index) {
                entry.monitor_running = false;
            }
            state.active_tasks = state.active_tasks.saturating_sub(1);
            inner.changed.notify_all();
        }
    }
}

fn spawn_cleanup(
    inner: Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    started: Option<StartedWorker>,
) {
    std::thread::spawn(move || {
        if let Some(started) = started {
            let (_result, pending) = started.shutdown();
            retain_stopped_host_body(&inner, index, pending);
        }
        let event = {
            let mut state = lock(&inner.state);
            if state.stopping
                || state.entries.get(index).is_none_or(|entry| {
                    entry.attempt != attempt
                        || entry.status != WorkerAvailabilityStatusV1::Failed
                        || entry.recovery != WorkerRecoveryStateV1::CleanupPending
                })
            {
                None
            } else {
                let entry = &mut state.entries[index];
                entry.recovery = WorkerRecoveryStateV1::Retryable;
                entry.state_revision = entry.state_revision.saturating_add(1);
                Some(commit(&mut state))
            }
        };
        if let Some(event) = event {
            inner.changed.notify_all();
            emit(&inner, event);
        }
        finish_task(&inner);
    });
}

fn project_directory(state: &SupervisorState) -> FormatCapabilityDirectoryV1 {
    let workers = state
        .entries
        .iter()
        .map(|entry| {
            let plugin = entry.plugin.as_deref();
            WorkerCapabilityEntryV1 {
                entry_reference: entry.entry_reference.clone(),
                entry_id: format!("plugin-{}", entry.plugin_id),
                plugin_id: entry.plugin_id.clone(),
                display_name: entry.plugin_id.clone(),
                state_revision: entry.state_revision.to_string(),
                status: entry.status,
                recovery: entry.recovery,
                epoch_reference: entry.epoch_reference.clone(),
                expected_function_ids: entry.expected_function_ids.clone(),
                verified_worker_group_id: plugin.map(|plugin| plugin.provider_id.clone()),
                verified_format_ids: plugin
                    .map(|plugin| vec![plugin.format_id.clone()])
                    .unwrap_or_default(),
                verified_function_ids: plugin
                    .map(|plugin| plugin.functions.clone())
                    .unwrap_or_default(),
                diagnostics: entry.diagnostics.clone(),
            }
        })
        .collect();
    let mut implementations = state
        .entries
        .iter()
        .filter_map(|entry| Some((entry, entry.plugin.as_deref()?)))
        .flat_map(|(entry, plugin)| {
            let catalog = &plugin.operation_catalog;
            catalog
                .operations
                .iter()
                .map(move |operation| QualifiedFunctionImplementationV1 {
                    entry_reference: entry.entry_reference.clone(),
                    worker_group_id: plugin.provider_id.clone(),
                    operation_key: operation.operation_key.clone(),
                    function_id: operation.function_id.clone(),
                    class: operation.class,
                    operation_contract: catalog.operation_contract.clone(),
                })
        })
        .collect::<Vec<_>>();
    implementations.sort_by(|left, right| {
        left.operation_key
            .cmp(&right.operation_key)
            .then_with(|| left.entry_reference.cmp(&right.entry_reference))
    });
    FormatCapabilityDirectoryV1 {
        schema_version: CAPABILITY_DIRECTORY_SCHEMA_V2.into(),
        stream_id: state.stream_id.clone(),
        revision: state.revision.to_string(),
        root: CapabilityDirectoryRootV1 {
            status: state.root_status,
            diagnostics: state.root_diagnostics.clone(),
        },
        workers,
        implementations,
    }
}

/// A launch that did not produce a Hello can be retried after cleanup; a
/// Worker from another build or with another catalog requires a rebuild.
fn recovery_for(code: StartupAdmissionDiagnosticCode) -> WorkerRecoveryStateV1 {
    match code {
        StartupAdmissionDiagnosticCode::WorkerLaunchFailed
        | StartupAdmissionDiagnosticCode::WorkerHelloTimeout
        | StartupAdmissionDiagnosticCode::WorkerShutdownFailure => WorkerRecoveryStateV1::Retryable,
        _ => WorkerRecoveryStateV1::RepairRequired,
    }
}

fn commit(state: &mut SupervisorState) -> CapabilityDirectoryInvalidationV1 {
    state.revision = state.revision.saturating_add(1);
    CapabilityDirectoryInvalidationV1 {
        stream_id: state.stream_id.clone(),
        revision: state.revision.to_string(),
    }
}

fn emit(inner: &SupervisorInner, event: CapabilityDirectoryInvalidationV1) {
    let listener = lock(&inner.listener).clone();
    if let Some(listener) = listener {
        listener(event);
    }
}

fn finish_task(inner: &SupervisorInner) {
    let mut state = lock(&inner.state);
    state.active_tasks = state.active_tasks.saturating_sub(1);
    inner.changed.notify_all();
}

fn unique_entry(
    mut candidates: impl Iterator<Item = usize>,
    subject: &'static str,
) -> Result<usize, AvailabilityError> {
    let first = candidates
        .next()
        .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::UnknownFunction, subject))?;
    if candidates.next().is_some() {
        return Err(AvailabilityError::new(
            AvailabilityErrorCode::AmbiguousProvider,
            subject,
        ));
    }
    Ok(first)
}

fn parse_request_reference(value: &str) -> Result<u64, AvailabilityError> {
    value
        .strip_prefix("request-")
        .filter(|digits| !digits.is_empty() && (*digits == "0" || !digits.starts_with('0')))
        .and_then(|digits| digits.parse().ok())
        .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::UnknownEntry, "request"))
}

fn random_reference(prefix: &str) -> String {
    let mut bytes = [0u8; STREAM_RANDOM_BYTES];
    getrandom::fill(&mut bytes).expect("operating-system randomness is required for worker refs");
    let mut value = String::with_capacity(prefix.len() + 1 + bytes.len() * 2);
    value.push_str(prefix);
    value.push('-');
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut value, "{byte:02x}").expect("writing to String cannot fail");
    }
    value
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    use prisena_format_plugin_contract::{
        BUILD_ID, WORKER_PROTOCOL_VERSION, WorkerPluginDescriptionV1, WorkerStartupHelloV2,
    };

    use super::*;
    use crate::description::tests::{description, platform, plugin_description};
    use crate::description::{admit_description_bytes, describe_worker_binary};
    use crate::{RecognitionOutcome, RecognitionRoot};

    const PARQUET: &str = "prisena.plugin.parquet.v1";

    fn supervisor_for(
        executable: &Path,
        plugins: Vec<WorkerPluginDescriptionV1>,
        build_id: &str,
    ) -> FormatCapabilitySupervisor {
        let mut described = description(plugins);
        described.build_id = build_id.into();
        let description = admit_description_bytes(
            executable,
            &serde_json::to_vec(&described).unwrap(),
            &platform(),
        );
        FormatCapabilitySupervisor::new(description)
    }

    fn wait_until(
        supervisor: &FormatCapabilitySupervisor,
        predicate: impl Fn(&WorkerCapabilityEntryV1) -> bool,
    ) -> WorkerCapabilityEntryV1 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let entry = supervisor.read_directory().unwrap().workers.remove(0);
            if predicate(&entry) {
                return entry;
            }
            assert!(Instant::now() < deadline, "entry never settled: {entry:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn request_open(
        supervisor: &FormatCapabilitySupervisor,
    ) -> Result<ReadyWorker, AvailabilityError> {
        let selection = supervisor.resolve_function_for_provider(PARQUET, "parquet.query")?;
        let request = supervisor.begin_validated_operation_request(&selection, "window-1")?;
        supervisor.wait_for_request(&request)
    }
    #[test]
    #[ignore = "real described/supervised Worker; requires PRISENA_SMOKE_WORKER"]
    fn spawned_worker_ready_and_directory_do_not_wait_for_diagnostic_registry() {
        let binary = std::path::PathBuf::from(std::env::var_os("PRISENA_SMOKE_WORKER").unwrap());
        let supervisor = Arc::new(FormatCapabilitySupervisor::new(describe_worker_binary(
            &binary,
            &platform(),
        )));
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut completed = None;
        let mut thread = None;
        crate::streaming_diagnostics::while_registry_locked(|| {
            let other = supervisor.clone();
            thread = Some(std::thread::spawn(move || {
                sender.send(request_open(&other)).unwrap();
            }));
            completed = receiver.recv_timeout(Duration::from_secs(10)).ok();
            if let Some(result) = completed.as_ref() {
                let ready = result.as_ref().expect(
                    "the requested Parquet Worker must become ready under the registry lock",
                );
                let directory = supervisor.read_directory().unwrap();
                let worker = directory
                    .workers
                    .iter()
                    .find(|worker| worker.entry_reference == ready.entry_reference)
                    .expect("the actual ReadyWorker entry must be present in the directory");
                assert_eq!(
                    worker.verified_worker_group_id.as_deref(),
                    Some(ready.worker_group_id.as_str())
                );
                assert_eq!(ready.worker_group_id, PARQUET);
                assert_eq!(worker.status, WorkerAvailabilityStatusV1::Ready);
            }
        });
        thread.unwrap().join().unwrap();
        assert!(
            completed.is_some(),
            "real Worker Ready must finish before diagnostic locks are released"
        );
        drop(completed.unwrap().unwrap());
        supervisor.shutdown();
    }

    #[test]
    fn existing_single_monitor_retires_stopped_body_after_late_alias_naturally_ends() {
        use crate::operation::host_native_base::tests::{paid_stopped_root_for_test, serial};
        let _serial = serial();
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let (mut owner, original) = paid_stopped_root_for_test();
        let late_alias = owner.alias();
        retain_stopped_host_body(&supervisor.inner, 0, owner.take_after_stop());
        spawn_monitor(Arc::clone(&supervisor.inner), 0, 0);
        let first_id = lock(&supervisor.inner.state).entries[0]
            .monitor
            .as_ref()
            .unwrap()
            .thread()
            .id();
        spawn_monitor(Arc::clone(&supervisor.inner), 0, 0);
        assert_eq!(
            lock(&supervisor.inner.state).entries[0]
                .monitor
                .as_ref()
                .unwrap()
                .thread()
                .id(),
            first_id
        );
        assert_eq!(original.live_body_loans(), 1);
        original.close_admission();
        drop(late_alias);
        let deadline = Instant::now() + Duration::from_secs(2);
        while original.live_body_loans() != 0 {
            assert!(
                Instant::now() < deadline,
                "late body alias never physically retired"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        supervisor.shutdown();
        let state = lock(&supervisor.inner.state);
        assert_eq!(state.active_tasks, 0);
        assert!(state.entries[0].monitor.is_none());
        assert!(state.entries[0].retired_host_bodies.is_empty());
    }

    #[test]
    fn late_alias_after_supervisor_shutdown_is_retired_without_new_task_or_account() {
        use crate::operation::host_native_base::tests::{paid_stopped_root_for_test, serial};
        let _serial = serial();
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let (mut owner, original) = paid_stopped_root_for_test();
        let late_alias = owner.alias();
        retain_stopped_host_body(&supervisor.inner, 0, owner.take_after_stop());
        supervisor.shutdown();
        assert_eq!(original.live_body_loans(), 1);
        original.close_admission();
        drop(late_alias);
        supervisor.retire_inactive_host_bodies();
        assert_eq!(original.live_body_loans(), 0);
        let state = lock(&supervisor.inner.state);
        assert_eq!(state.active_tasks, 0);
        assert!(state.entries[0].monitor.is_none());
    }

    #[test]
    fn unique_supervisor_drop_physically_retires_known_ended_body_aliases() {
        use crate::operation::host_native_base::tests::{paid_stopped_root_for_test, serial};
        let _serial = serial();
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let (mut owner, original) = paid_stopped_root_for_test();
        let late_alias = owner.alias();
        retain_stopped_host_body(&supervisor.inner, 0, owner.take_after_stop());
        drop(late_alias);
        drop(supervisor);
        assert_eq!(original.live_body_loans(), 0);
    }

    #[test]
    fn described_plugins_publish_lazy_entries_with_their_catalogs() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let directory = supervisor.read_directory().unwrap();
        assert_eq!(
            directory.root.status,
            CapabilityDirectoryRootStatusV1::Ready
        );
        assert_eq!(directory.schema_version, CAPABILITY_DIRECTORY_SCHEMA_V2);
        let [worker] = directory.workers.as_slice() else {
            panic!("one described plugin publishes one entry");
        };
        assert_eq!(worker.entry_id, "plugin-parquet");
        assert_eq!(worker.plugin_id, "parquet");
        assert_eq!(worker.status, WorkerAvailabilityStatusV1::NotStarted);
        assert_eq!(worker.recovery, WorkerRecoveryStateV1::None);
        assert_eq!(worker.verified_worker_group_id.as_deref(), Some(PARQUET));
        assert_eq!(worker.verified_format_ids, ["parquet"]);
        assert_eq!(worker.verified_function_ids, worker.expected_function_ids);
        assert_eq!(
            directory.implementations.len(),
            plugin_description("parquet")
                .operation_catalog
                .operations
                .len()
        );
        assert_eq!(supervisor.plugins_declaring("parquet.open"), ["parquet"]);
        assert!(supervisor.plugins_declaring("parquet.pages").is_empty());
        assert!(supervisor.opens_file_targets());

        // Recognition works while the Worker has never started.
        let tree = tempfile::tempdir().unwrap();
        std::fs::write(tree.path().join("data.parquet"), b"PAR1-body-PAR1").unwrap();
        let root = RecognitionRoot::open_authorized(tree.path()).unwrap();
        assert!(matches!(
            supervisor
                .recognition_catalog()
                .recognize_relative(&root, Path::new("data.parquet")),
            RecognitionOutcome::Recognized { format_id, .. } if format_id == "parquet"
        ));
    }

    #[test]
    fn a_validated_open_selection_freezes_its_native_file_lease_policy() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1, OperationAuthorityKindV1,
        };
        let policy = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: vec![".wal".into()],
        };
        let mut plugin = plugin_description("parquet");
        let open = plugin
            .operation_catalog
            .operations
            .iter_mut()
            .find(|operation| operation.operation_key == "lifecycle.open")
            .unwrap();
        open.required_authority = vec![OperationAuthorityKindV1::LocalFileRead];
        open.local_file_read_lease = Some(policy.clone());
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin],
            BUILD_ID,
        );
        let selection = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        assert_eq!(selection.local_file_read_lease(), Some(&policy));
        assert!(
            supervisor
                .resolve_operation_for_provider(PARQUET, "lifecycle.query")
                .unwrap()
                .local_file_read_lease()
                .is_none()
        );
        supervisor
            .validate_local_source_shape(&selection, InspectionTargetShapeV1::File)
            .unwrap();
    }

    #[test]
    fn native_picker_shape_belongs_to_the_exact_admitted_open_selection() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let selection = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        supervisor
            .validate_local_source_shape(&selection, InspectionTargetShapeV1::File)
            .unwrap();
        assert!(
            supervisor
                .validate_local_source_shape(&selection, InspectionTargetShapeV1::Directory)
                .is_err()
        );
        let other = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        assert!(
            other
                .validate_local_source_shape(&selection, InspectionTargetShapeV1::File)
                .is_err()
        );
        let query = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.query")
            .unwrap();
        assert!(
            supervisor
                .validate_local_source_shape(&query, InspectionTargetShapeV1::File)
                .is_err()
        );
    }

    /// B-R25: the Host admits a captured copy only for the exact described
    /// Open of a plugin that declares `capturedCopy`; an undeclared plugin,
    /// another operation or another inventory is refused before any copy.
    #[test]
    fn a_captured_copy_belongs_to_a_declaring_open_selection_only() {
        use prisena_format_plugin_contract::OperationAuthorityKindV1;
        let undeclared = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let selection = undeclared
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        let refused = undeclared
            .validate_captured_copy_source(&selection)
            .unwrap_err();
        assert_eq!(refused.code, AvailabilityErrorCode::SelectionMismatch);
        assert_eq!(refused.subject, "captured-copy-source");
        let mut declaring = plugin_description("parquet");
        for operation in &mut declaring.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::CapturedCopyRead);
            }
        }
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![declaring],
            BUILD_ID,
        );
        let selection = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        supervisor
            .validate_captured_copy_source(&selection)
            .unwrap();
        // The copy does not replace the plugin's other sources.
        supervisor
            .validate_local_source_shape(&selection, InspectionTargetShapeV1::File)
            .unwrap();
        let query = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.query")
            .unwrap();
        assert!(supervisor.validate_captured_copy_source(&query).is_err());
        assert!(
            undeclared
                .validate_captured_copy_source(&selection)
                .is_err()
        );
    }

    #[test]
    fn a_reader_range_belongs_to_a_declaring_open_selection_only() {
        use prisena_format_plugin_contract::OperationAuthorityKindV1;
        let undeclared = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let selection = undeclared
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        let refused = undeclared
            .validate_reader_range_source(&selection)
            .unwrap_err();
        assert_eq!(refused.code, AvailabilityErrorCode::SelectionMismatch);
        assert_eq!(refused.subject, "reader-range-source");
        let mut declaring = plugin_description("parquet");
        for operation in &mut declaring.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::ReaderRangeRead);
            }
        }
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![declaring],
            BUILD_ID,
        );
        let selection = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        supervisor.validate_reader_range_source(&selection).unwrap();
        // Reader declaration does not replace the plugin's other sources.
        supervisor
            .validate_local_source_shape(&selection, InspectionTargetShapeV1::File)
            .unwrap();
        let query = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.query")
            .unwrap();
        assert!(supervisor.validate_reader_range_source(&query).is_err());
        assert!(undeclared.validate_reader_range_source(&selection).is_err());
    }

    #[test]
    fn unqualified_lookup_rejects_two_providers_and_qualified_lookup_does_not() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![
                plugin_description("parquet"),
                plugin_description("parquet-second"),
            ],
            BUILD_ID,
        );
        assert_eq!(
            supervisor
                .resolve_operation("lifecycle.open")
                .unwrap_err()
                .code,
            AvailabilityErrorCode::AmbiguousProvider
        );
        let selection = supervisor
            .resolve_operation_for_provider(PARQUET, "lifecycle.open")
            .unwrap();
        assert_eq!(selection.worker_group_id(), PARQUET);
        assert_eq!(selection.function_id(), "parquet.recognize");
        // Both open the format; each states its declared rank.
        assert_eq!(
            supervisor.plugin_openers(),
            [
                PluginOpener {
                    plugin_id: "parquet".into(),
                    format_id: "parquet".into(),
                    open_order: 10,
                },
                PluginOpener {
                    plugin_id: "parquet-second".into(),
                    format_id: "parquet".into(),
                    open_order: 10,
                },
            ]
        );
        assert_eq!(
            supervisor
                .resolve_operation_for_provider("prisena.plugin.unknown.v1", "lifecycle.open")
                .unwrap_err()
                .code,
            AvailabilityErrorCode::UnknownFunction
        );
    }

    #[test]
    fn an_undescribable_binary_fails_the_root_and_publishes_no_entry() {
        let tree = tempfile::tempdir().unwrap();
        let described =
            describe_worker_binary(&tree.path().join("prisena-default-worker"), &platform());
        let supervisor = FormatCapabilitySupervisor::new(described);
        let directory = supervisor.read_directory().unwrap();
        assert_eq!(
            directory.root.status,
            CapabilityDirectoryRootStatusV1::Failed
        );
        assert_eq!(
            directory.root.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::MissingWorkerArtifact
        );
        assert!(directory.workers.is_empty());
        assert_eq!(
            supervisor
                .resolve_operation("lifecycle.open")
                .unwrap_err()
                .code,
            AvailabilityErrorCode::RootUnavailable
        );
        assert!(supervisor.plugins_declaring("parquet.open").is_empty());
        assert!(supervisor.plugin_openers().is_empty());
        assert!(!supervisor.opens_file_targets());
    }

    #[test]
    fn a_plugin_from_another_build_requires_repair_and_cannot_retry() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            "0123456789abcdef",
        );
        let worker = supervisor.read_directory().unwrap().workers.remove(0);
        assert_eq!(worker.status, WorkerAvailabilityStatusV1::Failed);
        assert_eq!(worker.recovery, WorkerRecoveryStateV1::RepairRequired);
        assert_eq!(
            worker.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        assert_eq!(
            worker.diagnostics[0].subject,
            format!("worker-0123456789abcdef-host-{BUILD_ID}")
        );
        assert!(worker.verified_worker_group_id.is_none());
        assert!(supervisor.implementations_are_empty());
        // Settings may still name the refused plugin; requests explain it.
        assert_eq!(supervisor.plugins_declaring("parquet.open"), ["parquet"]);
        assert_eq!(
            supervisor.plugin_openers(),
            [PluginOpener {
                plugin_id: "parquet".into(),
                format_id: "parquet".into(),
                open_order: 10,
            }]
        );
        assert!(!supervisor.opens_file_targets());
        assert_eq!(
            supervisor
                .resolve_function_for_provider(PARQUET, "parquet.open")
                .unwrap_err()
                .code,
            AvailabilityErrorCode::Unavailable
        );
        assert_eq!(
            supervisor
                .retry_failed_entry(
                    &worker.entry_reference,
                    worker.state_revision.parse().unwrap()
                )
                .unwrap_err()
                .code,
            AvailabilityErrorCode::RetryNotAllowed
        );
    }

    #[test]
    fn a_failed_launch_is_retryable_and_retry_starts_a_fresh_attempt() {
        let tree = tempfile::tempdir().unwrap();
        let missing = tree.path().join("prisena-default-worker");
        let supervisor = supervisor_for(&missing, vec![plugin_description("parquet")], BUILD_ID);
        let (published, events) = std::sync::mpsc::channel();
        supervisor.set_directory_listener(move |event| {
            let _ = published.send(event);
        });

        assert_eq!(
            request_open(&supervisor).unwrap_err().code,
            AvailabilityErrorCode::Unavailable
        );
        let failed = wait_until(&supervisor, |entry| {
            entry.status == WorkerAvailabilityStatusV1::Failed
        });
        assert_eq!(failed.recovery, WorkerRecoveryStateV1::Retryable);
        assert_eq!(
            failed.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::WorkerLaunchFailed
        );
        // State is committed before its invalidation is emitted outside the
        // state lock. Wait for actual delivery, not merely the Failed state.
        let starting = events
            .recv_timeout(Duration::from_secs(2))
            .expect("Starting invalidation");
        let failed_event = events
            .recv_timeout(Duration::from_secs(2))
            .expect("Failed invalidation");
        assert!(
            starting.revision.parse::<u64>().unwrap()
                < failed_event.revision.parse::<u64>().unwrap()
        );
        // A failed entry never starts from an ordinary request.
        assert_eq!(
            request_open(&supervisor).unwrap_err().code,
            AvailabilityErrorCode::Unavailable
        );

        let revision = failed.state_revision.parse::<u64>().unwrap();
        assert_eq!(
            supervisor
                .retry_failed_entry(&failed.entry_reference, revision + 1)
                .unwrap_err()
                .code,
            AvailabilityErrorCode::StaleStateRevision
        );
        supervisor
            .retry_failed_entry(&failed.entry_reference, revision)
            .unwrap();
        let retried = wait_until(&supervisor, |entry| {
            entry.status == WorkerAvailabilityStatusV1::Failed
                && entry.state_revision.parse::<u64>().unwrap() > revision
        });
        assert_eq!(retried.recovery, WorkerRecoveryStateV1::Retryable);
        supervisor.shutdown();
    }

    #[test]
    fn a_running_worker_from_another_build_is_refused_after_its_hello() {
        let tree = tempfile::tempdir().unwrap();
        let plugin = plugin_description("parquet");
        let hello = WorkerStartupHelloV2 {
            build_id: "fedcba9876543210".into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: plugin.id.clone(),
            provider_id: plugin.provider_id.clone(),
            operation_catalog: plugin.operation_catalog.clone(),
            launch_nonce: "0".repeat(64),
            process_epoch: "epoch-0".into(),
        };
        let payload = serde_json::to_vec(&hello).unwrap();
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&payload);
        let frame_path = tree.path().join("hello.frame");
        std::fs::write(&frame_path, frame).unwrap();
        // The fake Worker answers its startup channel (fd 198) with a Hello
        // from another build and then idles until it is killed.
        let executable = tree.path().join("prisena-default-worker");
        std::fs::write(
            &executable,
            format!(
                "#!/bin/sh\n/bin/cat '{}' >&198\nexec /bin/sleep 30\n",
                frame_path.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let supervisor = supervisor_for(&executable, vec![plugin], BUILD_ID);

        assert_eq!(
            request_open(&supervisor).unwrap_err().code,
            AvailabilityErrorCode::Unavailable
        );
        let refused = wait_until(&supervisor, |entry| {
            entry.status == WorkerAvailabilityStatusV1::Failed
        });
        assert_eq!(refused.recovery, WorkerRecoveryStateV1::RepairRequired);
        assert_eq!(
            refused.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        assert_eq!(
            refused.diagnostics[0].subject,
            format!("worker-fedcba9876543210-host-{BUILD_ID}")
        );
        assert!(refused.epoch_reference.is_none());
        supervisor.shutdown();
    }

    /// Pause the real supervisor shutdown after its stopping transition, while
    /// it still owns its StartedWorkers and has not joined their cleanup.
    fn observe_shutdown_barrier(supervisor: &FormatCapabilitySupervisor) -> (bool, bool) {
        let barrier = Arc::new((Mutex::new(false), Condvar::new()));
        let wait = Arc::clone(&barrier);
        let (entered, entering) = std::sync::mpsc::sync_channel(1);
        supervisor.set_directory_listener(move |_| {
            entered.send(()).unwrap();
            let (released, changed) = &*wait;
            let mut released = lock(released);
            while !*released {
                released = changed.wait(released).unwrap();
            }
        });
        let first = supervisor.clone();
        let first = std::thread::spawn(move || first.shutdown());
        entering.recv_timeout(Duration::from_secs(5)).unwrap();
        // This is the actual predicate used by the Tauri ExitRequested path.
        let pending_while_cleanup_blocked = supervisor.shutdown_pending();
        let (starting, started) = std::sync::mpsc::sync_channel(1);
        let (finished, completion) = std::sync::mpsc::sync_channel(1);
        let second = supervisor.clone();
        let second = std::thread::spawn(move || {
            starting.send(()).unwrap();
            second.shutdown();
            finished.send(()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        let concurrent_returned_early = completion.recv_timeout(Duration::from_millis(100)).is_ok();
        // Always unblock/join before asserting: even a red test must finish
        // the real Worker/process/scratch lifecycle rather than leak a child.
        let (released, changed) = &*barrier;
        *lock(released) = true;
        changed.notify_all();
        first.join().unwrap();
        second.join().unwrap();
        assert!(!supervisor.shutdown_pending());
        (pending_while_cleanup_blocked, concurrent_returned_early)
    }

    #[test]
    fn shutdown_completion_gate_waits_for_the_actual_supervisor_operation() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        assert_eq!(observe_shutdown_barrier(&supervisor), (true, false));
    }

    #[test]
    #[ignore = "real supervised Worker exit gate; requires PRISENA_SMOKE_WORKER"]
    fn spawned_worker_shutdown_completion_gate_waits_for_cleanup() {
        let binary = std::path::PathBuf::from(std::env::var_os("PRISENA_SMOKE_WORKER").unwrap());
        let supervisor =
            FormatCapabilitySupervisor::new(describe_worker_binary(&binary, &platform()));
        let ready = request_open(&supervisor).unwrap();
        assert!(ready.connection.is_live());
        // Ready publication wakes requesters before its invalidation callback
        // returns. Finish that launch before installing the stopping barrier.
        {
            let mut state = lock(&supervisor.inner.state);
            while state.active_tasks > 0 {
                state = supervisor.inner.changed.wait(state).unwrap();
            }
        }
        let observed = observe_shutdown_barrier(&supervisor);
        assert!(!ready.connection.is_live());
        assert_eq!(
            observed,
            (true, false),
            "ExitRequested must stay pending and concurrent shutdown must join until cleanup completes"
        );
    }

    #[test]
    fn shutdown_fences_every_entry_and_new_request() {
        let supervisor = supervisor_for(
            Path::new("/fake/prisena-default-worker"),
            vec![plugin_description("parquet")],
            BUILD_ID,
        );
        let selection = supervisor
            .resolve_function_for_provider(PARQUET, "parquet.query")
            .unwrap();
        assert!(supervisor.shutdown_pending());
        supervisor.shutdown();
        assert!(!supervisor.shutdown_pending());
        let directory = supervisor.read_directory().unwrap();
        assert_eq!(
            directory.root.status,
            CapabilityDirectoryRootStatusV1::Stopping
        );
        assert_eq!(
            directory.workers[0].status,
            WorkerAvailabilityStatusV1::Stopping
        );
        assert_eq!(
            supervisor
                .begin_validated_operation_request(&selection, "window-1")
                .unwrap_err()
                .code,
            AvailabilityErrorCode::ShuttingDown
        );
    }

    impl FormatCapabilitySupervisor {
        fn implementations_are_empty(&self) -> bool {
            self.read_directory().unwrap().implementations.is_empty()
        }
    }
}

#[cfg(test)]
mod native_selection_ownership_tests {
    use super::*;
    fn text(capacity: usize, value: &str) -> String {
        let mut result = String::with_capacity(capacity);
        result.push_str(value);
        result
    }
    #[test]
    fn actual_selection_inventory_counts_complete_capacities_and_preserves_authority() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1,
        };
        let mut suffixes = Vec::with_capacity(9);
        suffixes.push(text(64, ".a"));
        suffixes.push(text(96, ".b"));
        let selection = ValidatedOperationSelection {
            stream_id: text(113, "stream"),
            entry_reference: text(127, "entry"),
            worker_group_id: text(131, "worker"),
            operation: SelectedOperation {
                operation_key: text(200, "format.open"),
                function_id: text(151, "open"),
                class: OperationClassV1::Open,
                local_file_read_lease: Some(LocalFileReadLeasePolicyV1 {
                    mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
                    maximum_source_bytes: 1024,
                    absent_suffixes: suffixes,
                }),
            },
        };
        let pointers = [
            selection.stream_id.as_ptr(),
            selection.entry_reference.as_ptr(),
            selection.worker_group_id.as_ptr(),
            selection.operation.operation_key.as_ptr(),
            selection.operation.function_id.as_ptr(),
        ];
        let policy = selection.operation.local_file_read_lease.as_ref().unwrap();
        let expected = selection.stream_id.capacity()
            + selection.entry_reference.capacity()
            + selection.worker_group_id.capacity()
            + selection.operation.operation_key.capacity()
            + selection.operation.function_id.capacity()
            + policy.absent_suffixes.capacity() * std::mem::size_of::<String>()
            + policy
                .absent_suffixes
                .iter()
                .map(String::capacity)
                .sum::<usize>();
        let quote = selection.native_ownership_quote().unwrap();
        assert_eq!(
            quote.inline_layout(),
            std::alloc::Layout::new::<ValidatedOperationSelection>()
        );
        assert_eq!(quote.backing_bytes(), Some(expected));
        assert_eq!(quote.backing_layouts().count(), 8);
        assert_eq!(selection.class(), OperationClassV1::Open);
        assert_eq!(selection.operation_key(), "format.open");
        assert_eq!(selection.function_id(), "open");
        assert_eq!(
            selection
                .local_file_read_lease()
                .unwrap()
                .maximum_source_bytes,
            1024
        );
        assert_eq!(
            pointers,
            [
                selection.stream_id.as_ptr(),
                selection.entry_reference.as_ptr(),
                selection.worker_group_id.as_ptr(),
                selection.operation.operation_key.as_ptr(),
                selection.operation.function_id.as_ptr()
            ]
        );
        assert_eq!(
            selection.native_ownership_quote().unwrap().backing_bytes(),
            Some(expected)
        );
    }
    #[test]
    fn selection_without_lease_has_only_its_five_real_string_backings() {
        let selection = ValidatedOperationSelection {
            stream_id: "stream".into(),
            entry_reference: "entry".into(),
            worker_group_id: "worker".into(),
            operation: SelectedOperation {
                operation_key: "format.open".into(),
                function_id: "open".into(),
                class: OperationClassV1::Open,
                local_file_read_lease: None,
            },
        };
        let quote = selection.native_ownership_quote().unwrap();
        assert_eq!(quote.backing_layouts().count(), 5);
    }
}
