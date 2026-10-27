//! Exact held-member reads through the shared checked Parquet decoder.
//! This module chooses no whole-Query P/W budget, installs no provider/factory,
//! and grants no stock FileIO or raw async Parquet decoder fallback.
use std::alloc::Layout;
use std::fmt;
use std::ops::Range;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Weak};

use bytes::Bytes;
use datafusion::error::DataFusionError;
use datafusion::execution::TaskContext;
use prisena_format_worker_runtime::{AdapterJob, JobExecutionContext};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, RangeBatchLease, RangeBatches,
    RangeIoStats, RangeLimits, RangePreparedParquet, RangePurpose,
};
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::blocking_source::ScanCheckpoint;
use prisena_plugin_sdk::local_table::TABLE_READ_QUANTUM;
use prisena_plugin_sdk::local_table::query_reads::{
    ExecutionTableReads, QueryReadLimits, QueryReadSnapshot, QueryTableReads, TableReadClass,
    TableReadError, TableReadRefusal,
};
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use prisena_plugin_sdk::session_store::CoveredSession;

use super::{BoundMember, MemberRole};
use crate::snapshot_capture::RetainedSnapshot;

#[derive(Debug)]
pub enum RangeError {
    /// Current original Job cancellation; this needs no owned diagnostic.
    Cancelled,
    Refused(&'static str),
    Funding(FundingError),
    Source(TableReadError),
    /// Move the original SDK cause; its funded Shared identity is cooperative.
    Checkpoint(DataFusionError),
    /// Exact source producer stop, issued only by the actual checkpoint call.
    ProducerStop(CheckpointStop),
    /// Actual member-read SDK failure bound to this original source owner.
    Member(MemberFailure),
    Binding(Arc<BindingFailure>),
}
/// Only an actual original-checkpoint invocation constructs this private-field
/// marker. It retains that Weak allocation identity and the original SDK Shared
/// Arc; arbitrary/foreign Shared errors cannot become cooperative by text.
pub struct CheckpointStop {
    // The weak/header drops before its same-original-W-funded error owner.
    checkpoint: WeakCheckpoint,
    cause: Arc<DataFusionError>,
}
impl fmt::Debug for CheckpointStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for CheckpointStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for CheckpointStop {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.cause.as_ref())
    }
}
/// Private-field proof of this actual held member call's source binding. It
/// constructs no heap allocation/account and keeps the original SDK error.
pub struct MemberFailure {
    cause: TableReadError,
    source: QuerySource,
}
impl fmt::Debug for MemberFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for MemberFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for MemberFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
fn checkpoint_failure(cause: DataFusionError, checkpoint: &WeakCheckpoint) -> RangeError {
    match cause {
        DataFusionError::Shared(cause) => RangeError::ProducerStop(CheckpointStop {
            checkpoint: checkpoint.clone(),
            cause,
        }),
        cause => RangeError::Checkpoint(cause),
    }
}
/// Preserve the original native stop through both checked-helper interruption
/// forms. PhysicalError's generic Error implementation has no source bound;
/// these concrete native wrappers can expose their already-owned RangeError.
/// Other helper refusals retain the exact physical cause and are not stops.
pub(super) fn physical_cause(
    error: &PhysicalError<RangeError>,
) -> &(dyn std::error::Error + 'static) {
    match error {
        PhysicalError::Interrupted(cause)
        | PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(cause)) => {
            cause
        }
        _ => error,
    }
}
/// Borrowed bounded traversal; no message matching, allocation or formatting.
/// Cyclic/arbitrarily deep foreign error chains fail closed.
fn original_checkpoint_stop(
    mut error: &(dyn std::error::Error + 'static),
    expected: &WeakCheckpoint,
) -> Option<DataFusionError> {
    for _ in 0..32 {
        if let Some(stop) = error.downcast_ref::<CheckpointStop>()
            && Weak::ptr_eq(&stop.checkpoint, expected)
        {
            return Some(DataFusionError::Shared(stop.cause.clone()));
        }
        error = error.source()?;
    }
    None
}
fn source_member_failure<'a>(
    mut error: &'a (dyn std::error::Error + 'static),
    original: &QuerySource,
) -> Option<&'a TableReadError> {
    for _ in 0..32 {
        if let Some(member) = error.downcast_ref::<MemberFailure>()
            && member.source.same_owner(original)
        {
            return Some(&member.cause);
        }
        error = error.source()?;
    }
    None
}
/// Original boundary cause with its own before-call P shell. This is not a
/// formatted diagnostic or a replacement account. The SDK failure payload dies
/// before the actual Arc debit; borrowing the original cause allocates nothing.
pub struct BindingFailure {
    cause: prisena_format_worker_runtime::AdapterFailure,
    _payment: PlanningLease,
}
impl BindingFailure {
    pub fn original(&self) -> &prisena_format_worker_runtime::AdapterFailure {
        &self.cause
    }
}
impl fmt::Debug for BindingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for BindingFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.cause.code, self.cause.subject)
    }
}
impl std::error::Error for BindingFailure {}
fn binding_failure(
    cause: prisena_format_worker_runtime::AdapterFailure,
    payment: &mut Option<PlanningLease>,
) -> RangeError {
    // Every call site immediately returns with ?. Earlier Ok branches cannot
    // consume this one original payment; no two aliases can buy this shell.
    let payment = payment
        .take()
        .expect("one returning ordinary-binding failure");
    RangeError::Binding(Arc::new(BindingFailure {
        cause,
        _payment: payment,
    }))
}
impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Original Query Job cancelled"),
            Self::Refused(v) => f.write_str(v),
            Self::Funding(e) => e.fmt(f),
            Self::Source(e) => e.fmt(f),
            Self::Checkpoint(e) => e.fmt(f),
            Self::ProducerStop(e) => e.fmt(f),
            Self::Member(e) => e.fmt(f),
            Self::Binding(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for RangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(e) => Some(e),
            Self::Source(e) => Some(e),
            Self::Binding(e) => Some(e.as_ref()),
            Self::Checkpoint(e) => Some(e),
            Self::ProducerStop(e) => Some(e),
            Self::Member(e) => Some(e),
            Self::Cancelled | Self::Refused(_) => None,
        }
    }
}
impl From<FundingError> for RangeError {
    fn from(e: FundingError) -> Self {
        Self::Funding(e)
    }
}
impl From<TableReadError> for RangeError {
    fn from(e: TableReadError) -> Self {
        Self::Source(e)
    }
}
#[derive(Debug)]
pub enum PlanningError {
    Unbound,
    DifferentPayment,
    Repeated,
    Official(Arc<PlanningFailure>),
}
/// Original typed official cause and the same pre-paid captured source owner.
/// Its shell is prepaid in the metadata quote; official planning allocations
/// still need separate source-derived P qualification before factory activation.
pub struct PlanningFailure {
    cause: iceberg::Error,
    _reader: Arc<super::metadata::MetadataReader>,
}
impl fmt::Debug for PlanningFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for PlanningFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for PlanningFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
impl fmt::Display for PlanningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unbound => f.write_str("Captured metadata must be bound before inline planning"),
            Self::DifferentPayment => f.write_str("Different original inline planning payment"),
            Self::Repeated => {
                f.write_str("Captured metadata reader already consumed by one inline scan")
            }
            Self::Official(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for PlanningError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Official(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
/// The original execution/metadata owner outlives all queued plan payloads.
/// A caller retaining a bare task/Schema alias must keep this same owner too.
pub struct PlannedExecution {
    tasks: Vec<iceberg::scan::FileScanTask>,
    execution: ExecutionSource,
}
impl PlannedExecution {
    pub(super) fn task_count(&self) -> usize {
        self.tasks.len()
    }
    pub fn execution(&self) -> &ExecutionSource {
        &self.execution
    }
    pub(super) fn into_parts(self) -> (Vec<iceberg::scan::FileScanTask>, ExecutionSource) {
        (self.tasks, self.execution)
    }
}

struct State {
    session: Arc<CoveredSession<RetainedSnapshot>>,
    planning: QueryPlanningOwner,
    reads: QueryTableReads,
    task: Weak<TaskContext>,
    job: JobExecutionContext,
    _payment: PlanningLease,
}
/// A current Query owner, never an inspection Session. Its Task identity is weak;
/// the actual SDK queued/running producer owns the strong executing Task Arc.
#[derive(Clone)]
pub struct QuerySource(Arc<State>);
impl QuerySource {
    /// Typed source shell only. QueryTableReads quotes/reserves its own controls;
    /// Required traversal, official planning and physical buffers are additional.
    pub fn control_bytes() -> Result<usize, RangeError> {
        Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<State>())
            .map(|(layout, _)| layout.pad_to_align().size())
            .map_err(|_| RangeError::Refused("Query source control layout overflow"))
    }
    /// The caller supplies the actual SDK local Query callback and its same
    /// already-admitted P. This validates concrete task and local Job account,
    /// then performs current Required verification over the covered Session.
    /// No production budget or replacement Job/source authority is minted.
    pub fn new(
        session: Arc<CoveredSession<RetainedSnapshot>>,
        actual: &LocalLiveReadContext<'_>,
        task: &Arc<TaskContext>,
        current: &AdapterJob,
        job: JobExecutionContext,
        planning: QueryPlanningOwner,
        limits: QueryReadLimits,
    ) -> Result<Self, RangeError> {
        if !Arc::ptr_eq(actual.task_context, task) {
            return Err(RangeError::Refused("Different actual Query task"));
        }
        let account = current
            .local_execution
            .as_ref()
            .ok_or(RangeError::Refused("Actual local Job account required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(RangeError::Refused("Different local Job account"));
        }
        if session.row_members().is_none() {
            return Err(RangeError::Refused(
                "Complete held data/delete descriptor closure required",
            ));
        }
        planning.validate_resource_context(task)?;
        let payment = planning.reserve(Self::control_bytes()?)?;
        let reads = QueryTableReads::new(session.source(), planning.clone(), task, limits)?;
        reads.verify_required(session.source(), &job)?;
        Ok(Self(Arc::new(State {
            session,
            planning,
            reads,
            task: Arc::downgrade(task),
            job,
            _payment: payment,
        })))
    }
    pub(super) fn session(&self) -> &RetainedSnapshot {
        &self.0.session
    }
    pub(super) fn same_owner(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Pure current-Job check for CPU-only planning. The supplied actual SDK
    /// checkpoint additionally checks consumer/source close; real reads and
    /// final Required verification retain their full authority/revision gates.
    pub(super) fn check_job(&self) -> Result<(), RangeError> {
        if self.0.job.is_cancelled() {
            // Real Job cancellation closes this original scope before asking
            // its SDK checkpoint for the already-paid cooperative stop.
            self.0.reads.request_close();
            Err(RangeError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub(super) fn validate_task(&self, task: &Arc<TaskContext>) -> Result<(), RangeError> {
        if std::ptr::eq(self.0.task.as_ptr(), task.as_ref()) {
            Ok(())
        } else {
            Err(RangeError::Refused("Different executing Query task"))
        }
    }
    pub(super) fn validate_ordinary(
        &self,
        request: &prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<(), RangeError> {
        let mut binding = Some(self.planning().reserve(Self::ordinary_binding_bytes()?)?);
        let witness = request.query_job.as_ref().ok_or(RangeError::Refused(
            "Ordinary Query account witness required",
        ))?;
        witness
            .validate(request.task_context, &request.context)
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        self.validate_task(request.task_context)?;
        if !self.0.job.is_same_execution(&request.context) {
            return Err(RangeError::Refused("Different current Query execution"));
        }
        self.check_job()
    }
    pub(super) fn check_current_checkpoint(
        &self,
        checkpoint: &WeakCheckpoint,
    ) -> Result<(), RangeError> {
        let current = self.check_job();
        match check_checkpoint(checkpoint) {
            Err(error @ (RangeError::ProducerStop(_) | RangeError::Checkpoint(_))) => Err(error),
            Err(retired) => current.and(Err(retired)),
            Ok(()) => current,
        }
    }
    pub(super) fn cooperative_error(
        &self,
        checkpoint: &WeakCheckpoint,
        cause: &(dyn std::error::Error + 'static),
    ) -> Option<DataFusionError> {
        if let Some(original) = original_checkpoint_stop(cause, checkpoint) {
            return Some(original);
        }
        // Another owner may close this SAME scope after a native checkpoint
        // but before the held read registers, or while a dispatched read settles.
        // Closed is an SDK stop request, not an original source failure; it is
        // deliberately absent from first_failure. Require the private actual
        // member-call binding, then ask this original driver for its exact stop.
        let member = source_member_failure(cause, self)?;
        if member.refusal() == Some(TableReadRefusal::Closed) {
            let stop = check_checkpoint(checkpoint).err()?;
            return original_checkpoint_stop(&stop, checkpoint);
        }
        // A Job may cancel inside the genuine member-read Attempt/Completion
        // gate after an earlier checkpoint. Its first original source failure
        // remains owned by QueryTableReads and must win the final fence.
        let original = self.0.reads.first_failure()?;
        if !self.0.job.is_cancelled()
            || original
                .adapter_failure()
                .is_none_or(|failure| failure.code != "canceled")
            || member
                .adapter_failure()
                .is_none_or(|failure| failure.code != "canceled")
        {
            return None;
        }
        self.request_close();
        let stop = check_checkpoint(checkpoint).err()?;
        original_checkpoint_stop(&stop, checkpoint)
    }
    pub fn planning(&self) -> QueryPlanningOwner {
        self.0.planning.clone()
    }
    pub fn reads(&self) -> QueryTableReads {
        self.0.reads.clone()
    }
    pub fn snapshot(&self) -> QueryReadSnapshot {
        self.0.reads.snapshot()
    }
    /// Only call inside the actual funded Fn4 callback. SDK execution validates
    /// that this W shares the exact original P; resource equality alone cannot.
    pub fn execution(
        &self,
        task: &Arc<TaskContext>,
        working: QueryWorkingOwner,
        checkpoint: ScanCheckpoint,
    ) -> Result<ExecutionSource, RangeError> {
        if !std::ptr::eq(self.0.task.as_ptr(), task.as_ref()) {
            return Err(RangeError::Refused("Different executing Query task"));
        }
        working.validate_resource_context(task)?;
        let execution = self.0.reads.execution(working.clone())?;
        if self.0.job.is_cancelled() {
            self.request_close();
        }
        checkpoint().map_err(|cause| checkpoint_failure(cause, &Arc::downgrade(&checkpoint)))?;
        Ok(ExecutionSource {
            source: self.clone(),
            execution,
            checkpoint: Arc::downgrade(&checkpoint),
            metadata: None,
            working,
        })
    }
    fn member_failure(&self, cause: TableReadError) -> RangeError {
        RangeError::Member(MemberFailure {
            cause,
            source: self.clone(),
        })
    }
    pub fn request_close(&self) {
        self.0.reads.request_close();
    }
    /// Await actual registered work, then use the current Job for the last
    /// Required fence. This does not release escaped value/Bytes/Arrow leases.
    pub async fn finish(&self) -> Result<QueryReadSnapshot, RangeError> {
        let final_fence = self
            .0
            .reads
            .close()?
            .wait()
            .await?
            .verify_final(self.0.session.source(), &self.0.job)?;
        Ok(final_fence.snapshot())
    }
}
/// Original W and callback checkpoint, plus the same covered source and P.
/// It stores no strong TaskContext and cannot create a second W account.
pub(super) type WeakCheckpoint = Weak<dyn Fn() -> datafusion::error::Result<()> + Send + Sync>;
/// Only the SDK producer owns the strong checkpoint/Sender. Escaped immutable
/// values may retain its Weak control block, always before their original W.
pub(super) fn check_checkpoint(checkpoint: &WeakCheckpoint) -> Result<(), RangeError> {
    let checkpoint_weak = checkpoint;
    let checkpoint = checkpoint
        .upgrade()
        .ok_or(RangeError::Refused("Original native producer retired"))?;
    checkpoint().map_err(|cause| checkpoint_failure(cause, checkpoint_weak))
}
#[derive(Clone)]
pub struct ExecutionSource {
    source: QuerySource,
    execution: ExecutionTableReads,
    checkpoint: WeakCheckpoint,
    metadata: Option<Arc<super::metadata::MetadataReader>>,
    // Last: the already-paid SDK driver controls include that checkpoint Arc
    // allocation. Its Weak/header and all native payloads drop before same W.
    working: QueryWorkingOwner,
}
impl ExecutionSource {
    pub(super) fn query_source(&self) -> &QuerySource {
        &self.source
    }
    pub(super) fn working_owner(&self) -> QueryWorkingOwner {
        self.working.clone()
    }
    pub(super) fn has_planned_metadata(&self) -> bool {
        self.metadata
            .as_ref()
            .is_some_and(|reader| reader.is_claimed())
    }
    pub(super) fn checkpoint_ref(&self) -> &WeakCheckpoint {
        &self.checkpoint
    }
    pub(super) fn checkpoint(&self) -> Result<(), RangeError> {
        self.source.check_current_checkpoint(&self.checkpoint)
    }
    /// Submitted-Job test only: exercise the actual held-read close race on
    /// this already-bound SDK producer. The callback runs after one successful
    /// checkpoint and before a real one-byte held read. It may invalidate the
    /// disposable fixture to establish an earlier original source failure.
    /// No probe is installed by a production factory or mints source authority.
    #[cfg(feature = "test-support")]
    pub fn probe_closed_member_stop<F>(
        &self,
        foreign: &QuerySource,
        before_read: F,
    ) -> Result<DataFusionError, RangeError>
    where
        F: FnOnce(&std::path::Path),
    {
        self.checkpoint()?;
        let source = self.query_source();
        let state = &source.0;
        let member = state
            .session
            .row_members()
            .and_then(|members| members.first())
            .ok_or(RangeError::Refused(
                "Closed-read fixture needs a held member",
            ))?;
        if member.length == 0 {
            return Err(RangeError::Refused("Closed-read fixture member is empty"));
        }
        let path = state
            .session
            .source()
            .member_path(member.member)
            .map_err(|_| RangeError::Refused("Closed-read fixture member path is invalid"))?;
        before_read(path);
        let scratch = QueryTableReads::read_storage_bytes(1)?;
        // This first real read either delivers its byte or remembers its actual
        // source failure. A later cooperative Closed must not erase that cause.
        drop(self.execution.read_member(
            state.session.source(),
            member.member,
            0..1,
            TableReadClass::Data,
            scratch,
            &state.job,
        ));
        source.request_close();
        let cause = self
            .execution
            .read_member(
                state.session.source(),
                member.member,
                0..1,
                TableReadClass::Data,
                scratch,
                &state.job,
            )
            .err()
            .ok_or(RangeError::Refused(
                "Closed source unexpectedly read a member",
            ))?;
        if cause.refusal() != Some(TableReadRefusal::Closed) {
            return Err(source.member_failure(cause));
        }
        let unmarked = RangeError::Source(cause.clone());
        if source
            .cooperative_error(&self.checkpoint, &unmarked)
            .is_some()
        {
            return Err(RangeError::Refused(
                "Unmarked Closed acquired a cooperative stop",
            ));
        }
        let marked = source.member_failure(cause);
        if foreign
            .cooperative_error(&self.checkpoint, &marked)
            .is_some()
        {
            return Err(RangeError::Refused(
                "Foreign source acquired a cooperative stop",
            ));
        }
        source
            .cooperative_error(&self.checkpoint, &marked)
            .ok_or(RangeError::Refused(
                "Same source lost its original cooperative stop",
            ))
    }
    /// Bind exactly one core TableScan to captured metadata, reserving all
    /// clone/future/error storage on this same P before constructors. The
    /// returned execution retains that metadata owner through every checked
    /// physical batch lease; actual task guards must retain this execution too.
    /// No stock FileIO route or other Snapshot can satisfy a refused callback.
    pub fn bind_metadata(
        mut self,
        planning: Arc<super::planning_quote::PlanningPayment>,
    ) -> Result<Self, RangeError> {
        let reader = super::metadata::MetadataReader::new(&self, planning)?;
        if !reader.matches(&self.source) {
            return Err(RangeError::Refused("Different captured metadata owner"));
        }
        self.metadata = Some(reader);
        Ok(self)
    }

    /// Plan one selected scan without core background tasks or async metadata
    /// future allocation. Official planning payloads still require their own
    /// original P qualification; this does not complete the P/W source bill.
    pub(super) fn plan_files_inline(
        self,
        scan: &iceberg::scan::TableScan,
        planning: &Arc<super::planning_quote::PlanningPayment>,
    ) -> Result<PlannedExecution, PlanningError> {
        let reader = self
            .metadata
            .as_ref()
            .ok_or(PlanningError::Unbound)?
            .clone();
        if !reader.matches_planning(planning) || !planning.matches(&self.source) {
            return Err(PlanningError::DifferentPayment);
        }
        reader.claim_inline().map_err(|_| PlanningError::Repeated)?;
        let tasks = scan.plan_files_inline(reader.as_ref()).map_err(|cause| {
            PlanningError::Official(Arc::new(PlanningFailure {
                cause,
                _reader: reader.clone(),
            }))
        })?;
        Ok(PlannedExecution {
            tasks,
            execution: self,
        })
    }

    /// The official reader supplies its actual role/path/extent declaration.
    /// Resolve it only among the original captured occurrence IDs, with no
    /// canonicalization, filesystem reopen or unknown-member fallback.
    pub fn open_declared(
        &self,
        path: &str,
        extent: u64,
        role: MemberRole,
        batch_rows: usize,
    ) -> Result<iceberg::arrow::CheckedParquetFile, PhysicalError<RangeError>> {
        self.open_declared_inner(path, extent, role, batch_rows, None)
    }
    pub(super) fn open_declared_with_metrics(
        &self,
        path: &str,
        extent: u64,
        role: MemberRole,
        batch_rows: usize,
        metrics: &iceberg::arrow::ScanMetrics,
    ) -> Result<iceberg::arrow::CheckedParquetFile, PhysicalError<RangeError>> {
        self.open_declared_inner(path, extent, role, batch_rows, Some(metrics))
    }
    fn open_declared_inner(
        &self,
        path: &str,
        extent: u64,
        role: MemberRole,
        batch_rows: usize,
        metrics: Option<&iceberg::arrow::ScanMetrics>,
    ) -> Result<iceberg::arrow::CheckedParquetFile, PhysicalError<RangeError>> {
        let snapshot = &self.source.0.session;
        let members =
            snapshot
                .row_members()
                .ok_or(PhysicalError::Interrupted(RangeError::Refused(
                    "Held row closure missing",
                )))?;
        for member in members {
            self.checkpoint().map_err(PhysicalError::Interrupted)?;
            let entry = snapshot
                .occurrences()
                .get(member.occurrence)
                .and_then(|v| v.manifest().entries().get(member.entry))
                .ok_or(PhysicalError::Interrupted(RangeError::Refused(
                    "Invalid captured row reference",
                )))?;
            if entry.file_path() == path && member.role == role && member.length == extent {
                return self
                    .prepare_inner(member.occurrence, member.entry, role, metrics)?
                    .with_schema()?
                    .into_closed_file(batch_rows)?
                    .into_core();
            }
        }
        Err(PhysicalError::Interrupted(RangeError::Refused(
            "Unknown held role/path/extent declaration",
        )))
    }

    /// Resolve only the exact captured occurrence/entry/role. Paths are never
    /// reopened, canonicalized or accepted as alternate data authority.
    pub fn prepare(
        &self,
        occurrence: usize,
        entry: usize,
        role: MemberRole,
    ) -> Result<Prepared, PhysicalError<RangeError>> {
        self.prepare_inner(occurrence, entry, role, None)
    }
    fn prepare_inner(
        &self,
        occurrence: usize,
        entry: usize,
        role: MemberRole,
        metrics: Option<&iceberg::arrow::ScanMetrics>,
    ) -> Result<Prepared, PhysicalError<RangeError>> {
        let members = self
            .source
            .0
            .session
            .row_members()
            .ok_or(PhysicalError::Interrupted(RangeError::Refused(
                "Held row closure missing",
            )))?;
        let member = members
            .iter()
            .find(|v| v.occurrence == occurrence && v.entry == entry && v.role == role)
            .copied()
            .ok_or(PhysicalError::Interrupted(RangeError::Refused(
                "Unknown held data/delete occurrence",
            )))?;
        let inner = physical::prepare_ranges(
            HeldMember {
                execution: self.clone(),
                member,
                metrics: metrics.cloned(),
            },
            self.source.clone(),
            RangeLimits::bounded_columns(),
            &mut Control::planning(self.clone()),
        )?;
        Ok(Prepared {
            inner,
            execution: self.clone(),
        })
    }
}
pub(super) struct HeldMember {
    execution: ExecutionSource,
    member: BoundMember,
    metrics: Option<iceberg::arrow::ScanMetrics>,
}
impl ExactRangeSource for HeldMember {
    type Error = RangeError;
    fn length(&self) -> u64 {
        self.member.length
    }
    fn read_exact<C: PhysicalControl<Error = RangeError>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes, RangeError>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= TABLE_READ_QUANTUM)
            .ok_or(RangeError::Refused("Invalid held member range"))?;
        if range.end > self.member.length {
            return Err(RangeError::Refused("Range exceeds frozen member extent"));
        }
        let scratch = usize::try_from(scratch_bytes)
            .map_err(|_| RangeError::Refused("Callback scratch overflow"))?;
        if scratch < QueryTableReads::read_storage_bytes(length)? {
            return Err(RangeError::Refused(
                "Callback scratch does not cover original SDK Bytes owner",
            ));
        }
        let state = &self.execution.source.0;
        let bytes = match purpose {
            RangePurpose::FramingAndFooter => state.reads.planning().read_member(
                state.session.source(),
                self.member.member,
                range,
                TableReadClass::Metadata,
                scratch,
                &state.job,
            ),
            RangePurpose::ColumnChunk => self.execution.execution.read_member(
                state.session.source(),
                self.member.member,
                range,
                TableReadClass::Data,
                scratch,
                &state.job,
            ),
        }
        .map_err(|cause| self.execution.query_source().member_failure(cause))?;
        if let Some(metrics) = &self.metrics {
            metrics.record_checked_read(bytes.len());
        }
        control.checkpoint()?;
        Ok(bytes)
    }
}
pub(super) enum Permit {
    Planning { _lease: PlanningLease },
    Working { _lease: WorkingLease },
}
pub(super) struct Control {
    execution: ExecutionSource,
    working: bool,
}
impl Control {
    pub(super) fn planning(execution: ExecutionSource) -> Self {
        Self {
            execution,
            working: false,
        }
    }
    pub(super) fn working(execution: ExecutionSource) -> Self {
        Self {
            execution,
            working: true,
        }
    }
}
impl PhysicalControl for Control {
    type Error = RangeError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), RangeError> {
        self.execution.checkpoint()
    }
    fn reserve(&mut self, bytes: u64) -> Result<Permit, RangeError> {
        let bytes =
            usize::try_from(bytes).map_err(|_| RangeError::Refused("Physical request overflow"))?;
        if self.working {
            Ok(Permit::Working {
                _lease: self.execution.working.reserve(bytes)?,
            })
        } else {
            Ok(Permit::Planning {
                _lease: self.execution.source.0.planning.reserve(bytes)?,
            })
        }
    }
}
pub(super) type InnerPrepared = RangePreparedParquet<HeldMember, Permit, QuerySource>;
pub struct Prepared {
    pub(super) inner: InnerPrepared,
    pub(super) execution: ExecutionSource,
}
impl Prepared {
    pub fn schema(&self) -> &datafusion::parquet::schema::types::SchemaDescriptor {
        self.inner.schema()
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.io_stats()
    }
    pub fn reader(
        &self,
        selected: &[usize],
        batch_rows: usize,
    ) -> Result<Batches, PhysicalError<RangeError>> {
        Ok(Batches {
            inner: self.inner.reader(
                selected,
                batch_rows,
                Control::working(self.execution.clone()),
            )?,
        })
    }
}
type InnerBatches = RangeBatches<HeldMember, Control, Permit, QuerySource>;
type InnerLease = RangeBatchLease<HeldMember, Permit, Permit, QuerySource>;
pub struct Batches {
    inner: InnerBatches,
}
impl Batches {
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.io_stats()
    }
}
impl Iterator for Batches {
    type Item = Result<Batch, PhysicalError<RangeError>>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|v| {
            v.map(|v| {
                let (batch, first_physical_row, lease) = v.into_parts();
                Batch {
                    batch,
                    first_physical_row,
                    lease: BatchLease { _inner: lease },
                }
            })
        })
    }
}
/// Keep this opaque lease with every derived Arrow alias. No raw metadata or
/// decoder is exposed. The original covered Session/P/W live to the last alias.
pub struct BatchLease {
    pub(super) _inner: InnerLease,
}
pub struct Batch {
    pub batch: arrow_array::RecordBatch,
    pub first_physical_row: u64,
    pub lease: BatchLease,
}

impl QuerySource {
    /// One actual ordinary binding/validation's possible first-error Arc. This
    /// is separate from the source controls, successful SDK storage and reads.
    pub fn ordinary_binding_bytes() -> Result<usize, RangeError> {
        Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<BindingFailure>())
            .map(|(layout, _)| layout.pad_to_align().size())
            .map_err(|_| RangeError::Refused("Ordinary binding failure layout overflow"))
    }
    /// Ordinary EngineExecution binding. This is separate from the explicit
    /// LocalLiveRead constructor above; neither its witness nor its checks are
    /// replaced. The Session store enforces the actual Window owner before any
    /// metadata/descriptor reads or format constructors are admitted.
    pub fn new_ordinary(
        sessions: &prisena_plugin_sdk::session_store::SessionStore<
            CoveredSession<RetainedSnapshot>,
        >,
        session_id: &str,
        request: &prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
        planning: QueryPlanningOwner,
        limits: QueryReadLimits,
    ) -> Result<Self, RangeError> {
        let mut binding = Some(planning.reserve(Self::ordinary_binding_bytes()?)?);
        let witness = request.query_job.as_ref().ok_or(RangeError::Refused(
            "Actual ordinary Query Job/account witness required",
        ))?;
        witness
            .validate(request.task_context, &request.context)
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        if witness.session_id() != session_id || witness.window_id() != request.window_id {
            return Err(RangeError::Refused(
                "Different ordinary Query Session/window",
            ));
        }
        if request.credential.is_some() {
            return Err(RangeError::Refused("Local anonymous table Query required"));
        }
        planning.validate_resource_context(request.task_context)?;
        request
            .context
            .authorize_read_attempt()
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        let current = request.source.as_ref().ok_or(RangeError::Refused(
            "Current delegated table source required",
        ))?;
        if current.local_form()
            != Some(prisena_format_worker_runtime::AdapterLocalSourceForm::TableRootWithMetadata)
        {
            return Err(RangeError::Refused(
                "Explicitly selected local JSON table source required",
            ));
        }
        let session = sessions
            .owned(session_id, Some(&request.window_id), "iceberg-query")
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        session
            .source()
            .bind_current_source(current)
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        if session.row_members().is_none() {
            return Err(RangeError::Refused(
                "Complete held data/delete descriptor closure required",
            ));
        }
        let payment = planning.reserve(Self::control_bytes()?)?;
        let reads = QueryTableReads::new(
            session.source(),
            planning.clone(),
            request.task_context,
            limits,
        )?;
        reads.verify_required(session.source(), &request.context)?;
        request
            .context
            .authorize_read_attempt()
            .map_err(|cause| binding_failure(cause, &mut binding))?;
        Ok(Self(Arc::new(State {
            session,
            planning,
            reads,
            task: Arc::downgrade(request.task_context),
            job: request.context.clone(),
            _payment: payment,
        })))
    }
}

#[cfg(test)]
mod checkpoint_identity_tests {
    use super::*;
    #[test]
    fn only_original_checkpoint_marker_and_same_weak_origin_can_forward_shared_stop() {
        // Trusted classifier fixture only: no Task/Job/source/row authority.
        // Both strong driver handles remain alive for every Weak invocation.
        let cause = Arc::new(DataFusionError::ResourcesExhausted(
            "preexisting fixture".to_owned(),
        ));
        let original = cause.clone();
        let driver: ScanCheckpoint =
            Arc::new(move || Err(DataFusionError::Shared(original.clone())));
        let other: ScanCheckpoint = Arc::new(|| Ok(()));
        let weak = Arc::downgrade(&driver);
        let foreign = Arc::downgrade(&other);
        let error = check_checkpoint(&weak).unwrap_err();
        let Some(DataFusionError::Shared(forwarded)) = original_checkpoint_stop(&error, &weak)
        else {
            panic!("same original stop must remain transparent");
        };
        assert!(Arc::ptr_eq(&cause, &forwarded));
        assert!(original_checkpoint_stop(&error, &foreign).is_none());
        for wrapped in [
            PhysicalError::Interrupted(check_checkpoint(&weak).unwrap_err()),
            PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(
                check_checkpoint(&weak).unwrap_err(),
            )),
        ] {
            let Some(DataFusionError::Shared(forwarded)) =
                original_checkpoint_stop(physical_cause(&wrapped), &weak)
            else {
                panic!("native checked wrapper must preserve the original stop");
            };
            assert!(Arc::ptr_eq(&cause, &forwarded));
            assert!(original_checkpoint_stop(physical_cause(&wrapped), &foreign).is_none());
        }
        let refused = PhysicalError::Limit("fixture");
        assert!(original_checkpoint_stop(physical_cause(&refused), &weak).is_none());
        let unmarked = RangeError::Checkpoint(DataFusionError::Shared(cause));
        assert!(
            original_checkpoint_stop(&unmarked, &weak).is_none(),
            "arbitrary Shared values are not cooperative"
        );
        drop(driver);
        assert!(matches!(
            check_checkpoint(&weak),
            Err(RangeError::Refused("Original native producer retired"))
        ));
    }
}
