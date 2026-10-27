//! Original held Add -> checked reader with same-P metadata/same-W payload.
//! Source authority remains the original covered Session/current Job binding.
#[path = "range_aliases.rs"]
mod range_aliases;
use super::{ConstructorPayment, HeldTableInput, ReconciledProvider};
use bytes::Bytes;
use deltalake_core::datafusion::arrow::record_batch::RecordBatch;
use deltalake_core::datafusion::catalog::TableProvider;
use deltalake_core::datafusion::error::DataFusionError;
#[cfg(feature = "test-support")]
use prisena_format_worker_runtime::AdapterJob;
use prisena_format_worker_runtime::JobExecutionContext;
use prisena_parquet_admission::FooterError;
#[cfg(feature = "test-support")]
use prisena_parquet_admission::physical::RangeIoStats;
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, RangeBatchLease, RangeBatches,
    RangeLimits, RangePreparedParquet, RangePurpose,
};
#[cfg(feature = "test-support")]
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::blocking_source::ScanCheckpoint;
#[cfg(feature = "test-support")]
use prisena_plugin_sdk::local_table::query_reads::QueryReadLimits;
use prisena_plugin_sdk::local_table::query_reads::{
    ExecutionTableReads, QueryReadSnapshot, QueryTableReads, TableReadClass, TableReadError,
};
use prisena_plugin_sdk::local_table::{TABLE_READ_QUANTUM, TableMemberId};
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
pub(in crate::checked_rows) use range_aliases::{BatchToken, projection_payment};
#[cfg(feature = "test-support")]
pub use range_aliases::{ForwardedBatchWitness, ForwardedRangeBatch};
use std::{fmt, ops::Range, sync::Arc};

// Explicit finite mechanism-fixture payment, not an inferred C/P/W upper.
// It covers this bridge's controls, first-error wrappers and setup containers.
#[cfg(feature = "test-support")]
const TRUSTED_BRIDGE_STORAGE: usize = 1024 * 1024;
struct Payment {
    held: HeldTableInput,
    planning: QueryPlanningOwner,
    _schema: Option<deltalake_core::datafusion::arrow::datatypes::SchemaRef>,
    // A joined source retains the same original direct-C payment, not another C.
    _constructor: Option<Arc<ConstructorPayment>>,
    _storage: PlanningLease,
}
#[derive(Debug)]
pub enum RangeError {
    Invalid(&'static str),
    Funding(FundingError),
    Mapping {
        // The Box is fully deallocated before its original W receipt drops.
        cause: Box<delta_kernel::Error>,
        _fee: WorkingLease,
    },
    Source(TableReadError),
    // Move the original typed SDK cause, including its exact funded Shared Arc.
    // Do not replace it with a Box/message before returning to the SDK producer.
    Checkpoint(DataFusionError),
    Paid {
        cause: Box<dyn std::error::Error + Send + Sync>,
        _payment: RangePayment,
    },
}
/// Only the actual kernel cause is boxed. Original W stays outside this Box,
/// so it pays both payload Drop and the subsequent allocation deallocation.
pub(super) fn mapping_failure_owner_bytes() -> usize {
    std::alloc::Layout::new::<delta_kernel::Error>().size()
}
impl RangeError {
    pub(super) fn mapping(cause: delta_kernel::Error, fee: WorkingLease) -> Self {
        Self::Mapping {
            cause: Box::new(cause),
            _fee: fee,
        }
    }
}
/// Opaque original fixture owner; cloning extends the same payment only.
#[derive(Clone)]
pub struct RangePayment(Arc<Payment>);
impl fmt::Debug for RangePayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RangePayment")
    }
}
impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) => f.write_str(s),
            Self::Funding(e) => e.fmt(f),
            Self::Mapping { cause, .. } => cause.fmt(f),
            Self::Source(e) => e.fmt(f),
            Self::Checkpoint(e) => e.fmt(f),
            Self::Paid { cause, .. } => cause.fmt(f),
        }
    }
}
impl std::error::Error for RangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(e) => Some(e),
            Self::Mapping { cause, .. } => Some(cause.as_ref()),
            Self::Source(e) => Some(e),
            Self::Checkpoint(e) => Some(e),
            Self::Paid { cause, .. } => Some(cause.as_ref()),
            _ => None,
        }
    }
}
impl From<TableReadError> for RangeError {
    fn from(e: TableReadError) -> Self {
        Self::Source(e)
    }
}
impl From<FundingError> for RangeError {
    fn from(e: FundingError) -> Self {
        Self::Funding(e)
    }
}
#[derive(Clone)]
pub struct HeldRangeScope {
    payment: RangePayment,
    reads: QueryTableReads,
    job: JobExecutionContext,
}
// Only footer_funding constructs this token. Private fields, no Clone/From,
// and a consuming scope entry prevent replacing P with another admission.
pub(super) struct FooterFunding<'a> {
    planning: QueryPlanningOwner,
    task: std::sync::Weak<deltalake_core::datafusion::execution::TaskContext>,
    current: &'a prisena_format_worker_runtime::AdapterJob,
    job: &'a JobExecutionContext,
    held: &'a HeldTableInput,
}
impl FooterFunding<'_> {
    /// Closed consumer's decoder/model lease from this same private issuer.
    pub(super) fn reserve_model(&self, bytes: usize) -> Result<PlanningLease, RangeError> {
        Ok(self.planning.reserve(bytes)?)
    }
    fn validate(
        &self,
        actual: &Arc<deltalake_core::datafusion::execution::TaskContext>,
    ) -> Result<(), RangeError> {
        validate_footer_issuer(&self.task, &self.planning, actual)
    }
}
fn validate_footer_issuer(
    task: &std::sync::Weak<deltalake_core::datafusion::execution::TaskContext>,
    planning: &QueryPlanningOwner,
    actual: &Arc<deltalake_core::datafusion::execution::TaskContext>,
) -> Result<(), RangeError> {
    if !std::sync::Weak::ptr_eq(task, &Arc::downgrade(actual)) {
        return Err(RangeError::Invalid("different original footer Task"));
    }
    planning.validate_resource_context(actual)?;
    Ok(())
}
impl HeldTableInput {
    /// Three concrete setup/verification families for this original input.
    /// Helper requests and the output model have independent source invoices.
    pub(super) fn footer_source_planning(&self) -> Result<usize, RangeError> {
        if !matches!(
            &self.session.row_sources,
            crate::row_source::RowSources::Bound(_)
        ) {
            return Err(RangeError::Invalid("held active-Add closure required"));
        }
        QueryTableReads::control_bytes()?
            .checked_add(QueryTableReads::required_verification_attempt_bytes(
                &self.session.source,
            )?)
            .and_then(|n| n.checked_add(range_scope_control_parts().ok()?.total))
            .ok_or(RangeError::Invalid("footer source-control arithmetic"))
    }
    /// The only footer-P issuer. No existing or caller-supplied P is accepted.
    /// The private nominal token binds this exact real Task and this callback's
    /// Job/context before source/control allocations or any member I/O.
    pub(super) fn footer_funding<'a>(
        &'a self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        current: &'a prisena_format_worker_runtime::AdapterJob,
        job: &'a JobExecutionContext,
        total: usize,
    ) -> Result<FooterFunding<'a>, RangeError> {
        self.footer_source_planning()?;
        let account = current
            .local_execution
            .as_ref()
            .ok_or(RangeError::Invalid("actual local Job required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(RangeError::Invalid("different local Job account"));
        }
        actual
            .with_current_default_state(|_| ())
            .map_err(|_| RangeError::Invalid("different original local Task"))?;
        let planning = QueryPlanningOwner::admit(actual.task_context, total)
            .map_err(RangeError::Checkpoint)?;
        Ok(FooterFunding {
            planning,
            task: Arc::downgrade(actual.task_context),
            current,
            job,
            held: self,
        })
    }
    /// Consume the unique real-callback token; no bare P, alternate issuer,
    /// original-Task argument or independent Job/context can be substituted.
    /// This does not construct an official Delta provider or reuse Open C.
    pub(super) fn footer_range_scope(
        &self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        funding: FooterFunding<'_>,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
    ) -> Result<HeldRangeScope, RangeError> {
        funding.validate(actual.task_context)?;
        if !Arc::ptr_eq(&self.session, &funding.held.session) {
            return Err(RangeError::Invalid("different original footer input"));
        }
        self.footer_source_planning()?;
        if limits.data_bytes != 0 || limits.metadata_bytes != limits.total_bytes {
            return Err(RangeError::Invalid("metadata-only policy required"));
        }
        // The nominal token keeps the actual mint's current account immutable.
        let account = funding
            .current
            .local_execution
            .as_ref()
            .ok_or(RangeError::Invalid("actual local Job required"))?;
        if !account.belongs_to(
            &funding.current.job_id,
            &funding.current.worker_group_id,
            &funding.current.process_epoch,
        ) {
            return Err(RangeError::Invalid("different local Job account"));
        }
        let FooterFunding {
            planning,
            task: _,
            current: _,
            job,
            held: _,
        } = funding;
        let storage = planning.reserve(
            range_scope_control_parts()
                .map_err(RangeError::Invalid)?
                .total,
        )?;
        let reads = QueryTableReads::new(
            &self.session.source,
            planning.clone(),
            actual.task_context,
            limits,
        )?;
        reads.verify_required(&self.session.source, job)?;
        Ok(HeldRangeScope {
            payment: RangePayment(Arc::new(Payment {
                held: self.clone(),
                planning,
                _schema: None,
                _constructor: None,
                _storage: storage,
            })),
            reads,
            job: job.clone(),
        })
    }
    /// Call only on the actual callback with its original Job/context/P. The
    /// actual central Task is checked before making source/control storage.
    #[cfg(feature = "test-support")]
    pub fn range_scope(
        &self,
        actual: &LocalLiveReadContext<'_>,
        current: &AdapterJob,
        job: JobExecutionContext,
        planning: QueryPlanningOwner,
        limits: QueryReadLimits,
    ) -> Result<HeldRangeScope, RangeError> {
        let account = current
            .local_execution
            .as_ref()
            .ok_or(RangeError::Invalid("actual local Job required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(RangeError::Invalid("different local Job account"));
        }
        planning.validate_resource_context(actual.task_context)?;
        let storage = planning.reserve(TRUSTED_BRIDGE_STORAGE)?;
        let reads = QueryTableReads::new(
            &self.session.source,
            planning.clone(),
            actual.task_context,
            limits,
        )?;
        reads.verify_required(&self.session.source, &job)?;
        Ok(HeldRangeScope {
            payment: RangePayment(Arc::new(Payment {
                held: self.clone(),
                planning,
                _schema: None,
                _constructor: None,
                _storage: storage,
            })),
            reads,
            job,
        })
    }
}
/// Fixed bridge controls and the first terminal error wrappers, independently
/// of SDK read controls/Bytes and the helper's paid P/W requests. The concrete
/// source stops at its first error; arbitrary repeated failed API calls are not
/// covered by this one-error subdivision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RangeScopeControlParts {
    pub payment_arc: usize,
    pub job_error_box: usize,
    pub canceled_strings: usize,
    pub physical_error_box: usize,
    pub engine_error_box: usize,
    pub total: usize,
}
pub fn range_scope_control_parts() -> Result<RangeScopeControlParts, &'static str> {
    use deltalake_core::delta_datafusion::native_layout;
    use std::mem::size_of;
    let payment_arc = native_layout::arc_bytes::<Payment>().map_err(|_| "range control Layout")?;
    let job_error_box = size_of::<JobFailure>();
    let canceled_strings = "canceled".len() + "job".len();
    // PhysicalError/FooterError have fixed classifications; only Interrupted
    // owns a cause. Preserve that actual cause, including nested JobFailure,
    // before the final External(Box<RangeError>) ownership adapter.
    let physical_error_box = size_of::<PhysicalError<RangeError>>();
    let engine_error_box = size_of::<RangeError>();
    let total = [
        payment_arc,
        job_error_box,
        canceled_strings,
        physical_error_box,
        engine_error_box,
    ]
    .into_iter()
    .try_fold(0usize, |n, next| n.checked_add(next))
    .ok_or("range control arithmetic")?;
    Ok(RangeScopeControlParts {
        payment_arc,
        job_error_box,
        canceled_strings,
        physical_error_box,
        engine_error_box,
        total,
    })
}
/// Internal one-use receipt; only this module can manufacture it from P.
pub(super) struct JoinedRangeAdmission(PlanningLease);
pub(super) fn admit_joined_range_controls(
    planning: &QueryPlanningOwner,
) -> Result<JoinedRangeAdmission, RangeError> {
    Ok(JoinedRangeAdmission(
        planning.reserve(
            range_scope_control_parts()
                .map_err(RangeError::Invalid)?
                .total,
        )?,
    ))
}
impl ReconciledProvider {
    /// Reuse this original constructor's QueryTableReads and P. No new read
    /// account, independent P or descriptor grant is constructed. The only new
    /// owner is explicitly prepaid and keeps the original C through every range
    /// lease/stream/error that retains this scope.
    pub(super) fn joined_range_scope(&self, admission: JoinedRangeAdmission) -> HeldRangeScope {
        let planning = self._payment._planning.clone();
        let JoinedRangeAdmission(storage) = admission;
        HeldRangeScope {
            payment: RangePayment(Arc::new(Payment {
                held: self._payment.held.clone(),
                planning,
                _schema: Some(self.provider.schema()),
                _constructor: Some(self._payment.clone()),
                _storage: storage,
            })),
            reads: self.control.reads.clone(),
            job: self.control.job.clone(),
        }
    }
}
impl HeldRangeScope {
    /// Borrow only this immutable scope's original issuer, never another P.
    pub(super) fn footer_planning(&self) -> &QueryPlanningOwner {
        &self.payment.0.planning
    }
    fn bind(
        &self,
        active_index: usize,
        working: Option<QueryWorkingOwner>,
    ) -> Result<HeldRangeSource, RangeError> {
        use crate::row_source::RowSources;
        let session = &self.payment.0.held.session;
        let RowSources::Bound(bound) = &session.row_sources else {
            return Err(RangeError::Invalid("strict source closure required"));
        };
        let bound = bound
            .adds
            .iter()
            .find(|add| add.active_index == active_index)
            .ok_or(RangeError::Invalid("unknown active Add"))?;
        let add = session
            .inspection
            .active_files
            .get(active_index)
            .ok_or(RangeError::Invalid("unknown active Add"))?;
        let length = session
            .source
            .member_size(bound.id)
            .map_err(|e| self.paid(JobFailure(e)))?;
        if add.size != length {
            return Err(RangeError::Invalid("Add extent differs from held member"));
        }
        self.reads.verify_required(&session.source, &self.job)?;
        let execution = working.map(|w| self.reads.execution(w)).transpose()?;
        Ok(HeldRangeSource {
            scope: self.clone(),
            member: bound.id,
            length,
            execution,
        })
    }
    #[cfg(feature = "test-support")]
    pub fn snapshot(&self) -> QueryReadSnapshot {
        self.reads.snapshot()
    }
    /// Direct metadata callback probe uses the SAME private concrete P control.
    #[cfg(feature = "test-support")]
    pub fn metadata_range(
        &self,
        active_index: usize,
        range: Range<u64>,
        scratch: u64,
    ) -> Result<Bytes, RangeError> {
        let source = self.bind(active_index, None)?;
        source.read_exact(
            RangePurpose::FramingAndFooter,
            range,
            scratch,
            &mut Control::planning(self.clone()),
        )
    }
    pub fn prepare_metadata(
        &self,
        active_index: usize,
    ) -> Result<HeldRangePrepared, PhysicalError<RangeError>> {
        self.prepare(active_index, None)
    }
    /// W must be received from the actual funded_table source factory. The SDK
    /// checks that it shares this scope's exact original planning owner.
    pub fn prepare_execution(
        &self,
        active_index: usize,
        working: QueryWorkingOwner,
    ) -> Result<HeldRangePrepared, PhysicalError<RangeError>> {
        self.prepare(active_index, Some(working))
    }
    fn prepare(
        &self,
        active_index: usize,
        working: Option<QueryWorkingOwner>,
    ) -> Result<HeldRangePrepared, PhysicalError<RangeError>> {
        let source = self
            .bind(active_index, working.clone())
            .map_err(PhysicalError::Interrupted)?;
        let inner = physical::prepare_ranges(
            source,
            self.payment.clone(),
            RangeLimits::bounded_columns(),
            &mut Control::planning(self.clone()),
        )?;
        Ok(HeldRangePrepared {
            inner,
            scope: self.clone(),
            working,
        })
    }
    pub(super) fn deletion_vector_bytes(
        &self,
        member: TableMemberId,
        working: QueryWorkingOwner,
    ) -> Result<Bytes, RangeError> {
        let input = &self.payment.0.held.session.source;
        let length = input
            .member_size(member)
            .map_err(|cause| self.paid(JobFailure(cause)))?;
        if length > TABLE_READ_QUANTUM as u64 {
            return Err(RangeError::Invalid(
                "whole DV file exceeds selected quantum",
            ));
        }
        let scratch = QueryTableReads::read_storage_bytes(
            usize::try_from(length).map_err(|_| RangeError::Invalid("DV file extent"))?,
        )?;
        self.reads
            .execution(working)?
            .read_member(
                input,
                member,
                0..length,
                TableReadClass::Data,
                scratch,
                &self.job,
            )
            .map_err(RangeError::Source)
    }
    pub fn request_close(&self) {
        self.reads.request_close();
    }
    pub fn reads(&self) -> QueryTableReads {
        self.reads.clone()
    }
    pub async fn finish(&self) -> Result<QueryReadSnapshot, RangeError> {
        let fence = self
            .reads
            .close()?
            .wait()
            .await?
            .verify_final(&self.payment.0.held.session.source, &self.job)?;
        Ok(fence.snapshot())
    }
    /// Return the original supplied SDK checkpoint error at the real factory
    /// iteration boundary. Its funded Shared cause already owns the original
    /// W/P; moving it creates no new cause and preserves its Arc identity. The
    /// SDK alone decides whether that exact identity is a cooperative stop.
    /// Other physical/source errors retain this same fixture payment.
    pub fn execution_error(&self, error: PhysicalError<RangeError>) -> DataFusionError {
        match original_checkpoint_error(error) {
            Ok(cause) => cause,
            Err(cause) => DataFusionError::External(Box::new(self.paid(cause))),
        }
    }
    fn paid<E: std::error::Error + Send + Sync + 'static>(&self, cause: E) -> RangeError {
        RangeError::Paid {
            cause: Box::new(cause),
            _payment: self.payment.clone(),
        }
    }
}
/// Borrow an original native/SDK Job cause from already-paid error wrappers.
/// No clone, formatting, allocation or current-state inference occurs here.
pub(super) fn original_job_failure<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a prisena_format_worker_runtime::AdapterFailure> {
    let mut cause = error;
    loop {
        // PhysicalError preserves Interrupted in its enum, but its generic
        // std::error::Error implementation exposes no source() method. Borrow
        // the real native cause explicitly; never format or rebox it.
        if let Some(
            PhysicalError::Interrupted(inner)
            | PhysicalError::Footer(FooterError::Interrupted(inner)),
        ) = cause.downcast_ref::<PhysicalError<RangeError>>()
        {
            cause = inner;
            continue;
        }
        if let Some(original) = cause.downcast_ref::<JobFailure>() {
            return Some(&original.0);
        }
        if let Some(original) = cause.downcast_ref::<super::SourceFailure>() {
            return Some(&original.0);
        }
        if let Some(read) = cause.downcast_ref::<TableReadError>()
            && let Some(original) = read.adapter_failure()
        {
            return Some(original);
        }
        cause = cause.source()?;
    }
}

fn original_checkpoint_error(
    error: PhysicalError<RangeError>,
) -> Result<DataFusionError, PhysicalError<RangeError>> {
    match error {
        PhysicalError::Interrupted(RangeError::Checkpoint(cause))
        | PhysicalError::Footer(FooterError::Interrupted(RangeError::Checkpoint(cause))) => {
            Ok(cause)
        }
        error => Err(error),
    }
}
// Neither type escapes this module: callers cannot substitute a generic
// control with a different Task, P, W or source while using the checked reader.
struct HeldRangeSource {
    scope: HeldRangeScope,
    member: TableMemberId,
    length: u64,
    execution: Option<ExecutionTableReads>,
}
fn checked_request(length: u64, range: &Range<u64>, scratch: u64) -> Result<usize, RangeError> {
    let count = range
        .end
        .checked_sub(range.start)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n <= TABLE_READ_QUANTUM)
        .ok_or(RangeError::Invalid("range geometry"))?;
    if range.end > length {
        return Err(RangeError::Invalid("range outside held extent"));
    }
    let scratch = usize::try_from(scratch).map_err(|_| RangeError::Invalid("scratch extent"))?;
    if scratch < QueryTableReads::read_storage_bytes(count)? {
        return Err(RangeError::Invalid("callback storage"));
    }
    Ok(scratch)
}
impl ExactRangeSource for HeldRangeSource {
    type Error = RangeError;
    fn length(&self) -> u64 {
        self.length
    }
    fn read_exact<C: PhysicalControl<Error = RangeError>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch: u64,
        control: &mut C,
    ) -> Result<Bytes, RangeError>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let scratch = checked_request(self.length, &range, scratch)?;
        let input = &self.scope.payment.0.held.session.source;
        let bytes = match purpose {
            RangePurpose::FramingAndFooter => self.scope.reads.planning().read_member(
                input,
                self.member,
                range,
                TableReadClass::Metadata,
                scratch,
                &self.scope.job,
            ),
            RangePurpose::ColumnChunk => self
                .execution
                .as_ref()
                .ok_or(RangeError::Invalid("execution W required"))?
                .read_member(
                    input,
                    self.member,
                    range,
                    TableReadClass::Data,
                    scratch,
                    &self.scope.job,
                ),
        }?;
        control.checkpoint()?;
        Ok(bytes) // Preserve SDK Bytes and its original lease without a copy.
    }
}
enum Permit {
    Planning { _lease: PlanningLease },
    Working { _lease: WorkingLease },
}
struct Control {
    scope: HeldRangeScope,
    working: Option<QueryWorkingOwner>,
    checkpoint: Option<ScanCheckpoint>,
    #[cfg(feature = "test-support")]
    before_checkpoint: Option<Arc<dyn Fn() + Send + Sync>>,
}
impl Control {
    fn planning(scope: HeldRangeScope) -> Self {
        Self {
            scope,
            working: None,
            checkpoint: None,
            #[cfg(feature = "test-support")]
            before_checkpoint: None,
        }
    }
}
impl PhysicalControl for Control {
    type Error = RangeError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), RangeError> {
        #[cfg(feature = "test-support")]
        if let Some(before) = &self.before_checkpoint {
            before();
        }
        if let Some(check) = &self.checkpoint {
            check().map_err(RangeError::Checkpoint)?;
        }
        // The preexisting fixture payment precedes bounded Job error creation.
        self.scope
            .job
            .check_cancelled()
            .map_err(|e| self.scope.paid(JobFailure(e)))
    }
    fn reserve(&mut self, bytes: u64) -> Result<Permit, RangeError> {
        let bytes =
            usize::try_from(bytes).map_err(|_| RangeError::Invalid("physical storage extent"))?;
        Ok(match &self.working {
            Some(w) => Permit::Working {
                _lease: w.reserve(bytes)?,
            },
            None => Permit::Planning {
                _lease: self.scope.payment.0.planning.reserve(bytes)?,
            },
        })
    }
}
#[derive(Debug)]
struct JobFailure(prisena_format_worker_runtime::AdapterFailure);
impl fmt::Display for JobFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.0.code, self.0.subject)
    }
}
impl std::error::Error for JobFailure {}
type Prepared = RangePreparedParquet<HeldRangeSource, Permit, RangePayment>;
/// The private source and concrete controls remain joined in this owner.
pub struct HeldRangePrepared {
    inner: Prepared,
    scope: HeldRangeScope,
    working: Option<QueryWorkingOwner>,
}
/// Borrow-only metadata view over the original checked footer. Its internal
/// helper owner retains the original prepared source and original P permit.
pub(in crate::checked_rows) struct HeldReadMetadata(
    physical::PhysicalReadMetadata<Permit, Prepared>,
);
impl HeldReadMetadata {
    pub(in crate::checked_rows) fn metadata(
        &self,
    ) -> &deltalake_core::parquet::arrow::arrow_reader::ArrowReaderMetadata {
        self.0.metadata()
    }
}
enum OutputOwnership {
    #[cfg(feature = "test-support")]
    Generic,
    FlatOwned,
}
impl HeldRangePrepared {
    /// Borrow only the original helper metadata; no schema/owner clone or I/O.
    pub(super) fn footer_evidence(&self) -> physical::FooterEvidence<'_> {
        self.inner.footer_evidence()
    }
    pub fn schema(&self) -> &deltalake_core::parquet::schema::types::SchemaDescriptor {
        self.inner.schema()
    }
    pub(in crate::checked_rows) fn mapping_read_metadata(
        &self,
        checkpoint: ScanCheckpoint,
    ) -> Result<HeldReadMetadata, PhysicalError<RangeError>> {
        let mut control = Control::planning(self.scope.clone());
        control.checkpoint = Some(checkpoint);
        self.inner
            .read_metadata_flat_owned(&mut control)
            .map(HeldReadMetadata)
    }
    pub(in crate::checked_rows) fn mapping_error(
        &self,
        error: PhysicalError<RangeError>,
    ) -> RangeError {
        match original_checkpoint_error(error) {
            Ok(cause) => RangeError::Checkpoint(cause),
            Err(cause) => self.scope.paid(cause),
        }
    }
    /// Scalar rejection ceiling only; actual decoded rows are checked at EOF.
    pub(super) fn physical_row_allocation_bound(&self) -> Option<u64> {
        self.inner.physical_row_allocation_bound()
    }
    #[cfg(feature = "test-support")]
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.io_stats()
    }
    #[cfg(feature = "test-support")]
    pub fn reader(
        &self,
        selected: &[usize],
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
    ) -> Result<HeldRangeBatches, PhysicalError<RangeError>> {
        self.reader_inner(
            selected,
            batch_rows,
            checkpoint,
            None,
            OutputOwnership::Generic,
        )
    }
    /// Explicit controlled flat-copy outputs on one aggregate helper payment
    /// per real Row Group. Uses the same held source, original W/checkpoint,
    /// RangeBatchLease and physical row offsets; no new source or pool exists.
    pub fn reader_flat_owned(
        &self,
        selected: &[usize],
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
    ) -> Result<HeldRangeBatches, PhysicalError<RangeError>> {
        self.reader_inner(
            selected,
            batch_rows,
            checkpoint,
            #[cfg(feature = "test-support")]
            None,
            OutputOwnership::FlatOwned,
        )
    }
    /// Explicit fixture observation inside the genuine helper checkpoint.
    /// This hook cannot replace the concrete funding or the SDK checkpoint.
    #[cfg(feature = "test-support")]
    pub fn reader_with_checkpoint_hook(
        &self,
        selected: &[usize],
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
        before_checkpoint: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<HeldRangeBatches, PhysicalError<RangeError>> {
        self.reader_inner(
            selected,
            batch_rows,
            checkpoint,
            Some(before_checkpoint),
            OutputOwnership::Generic,
        )
    }
    fn reader_inner(
        &self,
        selected: &[usize],
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
        #[cfg(feature = "test-support")] before_checkpoint: Option<Arc<dyn Fn() + Send + Sync>>,
        output: OutputOwnership,
    ) -> Result<HeldRangeBatches, PhysicalError<RangeError>> {
        let working =
            self.working
                .clone()
                .ok_or(PhysicalError::Interrupted(RangeError::Invalid(
                    "execution W required",
                )))?;
        let control = Control {
            scope: self.scope.clone(),
            working: Some(working.clone()),
            checkpoint: Some(checkpoint),
            #[cfg(feature = "test-support")]
            before_checkpoint,
        };
        let inner = match output {
            #[cfg(feature = "test-support")]
            OutputOwnership::Generic => self.inner.reader(selected, batch_rows, control)?,
            OutputOwnership::FlatOwned => self
                .inner
                .reader_flat_owned(selected, batch_rows, control)?,
        };
        Ok(HeldRangeBatches {
            inner,
            working,
            origin: self.scope.payment.clone(),
        })
    }
}
type Batches = RangeBatches<HeldRangeSource, Control, Permit, RangePayment>;
pub struct HeldRangeBatches {
    inner: Batches,
    working: QueryWorkingOwner,
    origin: RangePayment,
}
impl HeldRangeBatches {
    pub(super) fn actual_rows(&self) -> u64 {
        self.inner.stats().rows as u64
    }
}
impl HeldRangeBatches {
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
    #[cfg(feature = "test-support")]
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.io_stats()
    }
}
impl Iterator for HeldRangeBatches {
    type Item = Result<HeldRangeBatch, PhysicalError<RangeError>>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|r| {
            r.map(|b| {
                let (batch, first_physical_row, lease) = b.into_parts();
                HeldRangeBatch {
                    batch,
                    first_physical_row,
                    working: self.working.clone(),
                    origin: self.origin.clone(),
                    _lease: lease,
                }
            })
        })
    }
}
/// Retain this owner until all borrowed Arrow aliases die. Drop fields in this
/// order: payload first, original covering lease last; no bare owning accessor.
pub struct HeldRangeBatch {
    batch: RecordBatch,
    first_physical_row: u64,
    working: QueryWorkingOwner,
    origin: RangePayment,
    _lease: RangeBatchLease<HeldRangeSource, Permit, Permit, RangePayment>,
}
impl HeldRangeBatch {
    #[cfg(feature = "test-support")]
    pub fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    #[cfg(feature = "test-support")]
    pub fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_checkpoint_shared_identity_survives_both_interruption_wrappers() {
        for footer in [false, true] {
            let original = Arc::new(DataFusionError::Execution("original checkpoint".into()));
            let cause = RangeError::Checkpoint(DataFusionError::Shared(original.clone()));
            let error = if footer {
                PhysicalError::Footer(FooterError::Interrupted(cause))
            } else {
                PhysicalError::Interrupted(cause)
            };
            let DataFusionError::Shared(returned) = original_checkpoint_error(error).unwrap()
            else {
                panic!("original typed Shared required");
            };
            assert!(Arc::ptr_eq(&original, &returned));
        }
        assert!(
            original_checkpoint_error(PhysicalError::Interrupted(RangeError::Invalid(
                "not a checkpoint"
            )))
            .is_err()
        );
    }
    #[test]
    fn callback_geometry_and_complete_storage_boundaries() {
        for n in [0, 1, TABLE_READ_QUANTUM] {
            let q = QueryTableReads::read_storage_bytes(n).unwrap() as u64;
            assert!(checked_request(n as u64, &(0..n as u64), q).is_ok());
            assert!(checked_request(n as u64, &(0..n as u64), q - 1).is_err());
            assert!(q <= n as u64 + 4096);
        }
        for (start, end) in [(3, 2), (0, 65537), (u64::MAX, 0)] {
            assert!(checked_request(65536, &(start..end), 69632).is_err());
        }
    }
    #[test]
    fn footer_nominal_issuer_rejects_same_resources_foreign_task_and_its_separate_p() {
        use deltalake_core::datafusion::execution::TaskContext;
        use std::collections::HashMap;
        let actual = Arc::new(TaskContext::default());
        let foreign = Arc::new(TaskContext::new(
            None,
            "same-resources-foreign-task".to_owned(),
            actual.session_config().clone(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            actual.runtime_env(),
        ));
        let p =
            QueryPlanningOwner::admit(&actual, QueryPlanningOwner::control_bytes().unwrap() + 4096)
                .unwrap();
        let foreign_p = QueryPlanningOwner::admit(
            &foreign,
            QueryPlanningOwner::control_bytes().unwrap() + 4096,
        )
        .unwrap();
        // Resource comparison really accepts both. The nominal source entry
        // checks the exact Task before its first reserve or any source I/O.
        assert_eq!(p.validate_resource_context(&foreign), Ok(()));
        assert_eq!(foreign_p.validate_resource_context(&actual), Ok(()));
        let issuer = Arc::downgrade(&actual);
        let (refused, allocations) = super::super::query_validation::tests::observed(|| {
            (
                validate_footer_issuer(&issuer, &p, &foreign),
                validate_footer_issuer(&issuer, &foreign_p, &foreign),
            )
        });
        assert!(matches!(
            refused.0,
            Err(RangeError::Invalid("different original footer Task"))
        ));
        assert!(matches!(
            refused.1,
            Err(RangeError::Invalid("different original footer Task"))
        ));
        assert_eq!(
            allocations,
            super::super::query_validation::tests::Requests::default()
        );
        assert!(validate_footer_issuer(&issuer, &p, &actual).is_ok());
        // A separate admission on even this actual Task has no conversion into
        // FooterFunding: only the real callback's mint owns those private fields.
        // That same-Task/P exclusion is a closed API/source property, not a
        // claimed owner comparison by ResourceBinding.
    }
    #[test]
    fn footer_borrowed_original_job_cause_crosses_both_physical_interrupt_wrappers() {
        for footer in [false, true] {
            let cause = RangeError::Checkpoint(DataFusionError::External(Box::new(JobFailure(
                prisena_format_worker_runtime::AdapterFailure::canceled(),
            ))));
            let error = if footer {
                PhysicalError::Footer(FooterError::Interrupted(cause))
            } else {
                PhysicalError::Interrupted(cause)
            };
            let (borrowed, requests) =
                super::super::query_validation::tests::observed(|| original_job_failure(&error));
            assert_eq!(borrowed.unwrap().code, "canceled");
            assert_eq!(
                requests,
                super::super::query_validation::tests::Requests::default()
            );
        }
    }
}
