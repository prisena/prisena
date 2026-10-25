//! Finite test-support bridge from the original held Add to the checked reader.
//! No source grant, production budget, provider, or row capability is created.
use super::HeldFixtureOpen;
use deltalake_core::datafusion::arrow::record_batch::RecordBatch;
use prisena_format_worker_runtime::{AdapterJob, JobExecutionContext};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, RangeBatchLease, RangeBatches,
    RangeIoStats, RangeLimits, RangePreparedParquet, RangePurpose,
};
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::blocking_source::ScanCheckpoint;
use prisena_plugin_sdk::local_table::query_reads::{
    ExecutionTableReads, QueryReadLimits, QueryReadSnapshot, QueryTableReads, TableReadClass,
    TableReadError,
};
use prisena_plugin_sdk::local_table::{TABLE_READ_QUANTUM, TableMemberId};
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use prisena_plugin_sdk::table_source_test_support::Bytes;
use std::{fmt, ops::Range, sync::Arc};

// Explicit finite mechanism-fixture payment, not an inferred C/P/W upper.
// It covers this bridge's controls, first-error wrappers and setup containers.
const TRUSTED_BRIDGE_STORAGE: usize = 1024 * 1024;
struct Payment {
    held: HeldFixtureOpen,
    planning: QueryPlanningOwner,
    _storage: PlanningLease,
}
#[derive(Debug)]
pub enum RangeError {
    Invalid(&'static str),
    Funding(FundingError),
    Source(TableReadError),
    Paid {
        cause: Box<dyn std::error::Error + Send + Sync>,
        payment: RangePayment,
    },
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
            Self::Source(e) => e.fmt(f),
            Self::Paid { cause, .. } => cause.fmt(f),
        }
    }
}
impl std::error::Error for RangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(e) => Some(e),
            Self::Source(e) => Some(e),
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
impl HeldFixtureOpen {
    /// Call only on the actual callback with its original Job/context/P. The
    /// actual central Task is checked before making source/control storage.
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
                _storage: storage,
            })),
            reads,
            job,
        })
    }
}
impl HeldRangeScope {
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
    pub fn snapshot(&self) -> QueryReadSnapshot {
        self.reads.snapshot()
    }
    /// Direct metadata callback probe uses the SAME private concrete P control.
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
    fn paid<E: std::error::Error + Send + Sync + 'static>(&self, cause: E) -> RangeError {
        RangeError::Paid {
            cause: Box::new(cause),
            payment: self.payment.clone(),
        }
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
}
impl Control {
    fn planning(scope: HeldRangeScope) -> Self {
        Self {
            scope,
            working: None,
            checkpoint: None,
        }
    }
}
impl PhysicalControl for Control {
    type Error = RangeError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), RangeError> {
        if let Some(check) = &self.checkpoint {
            check().map_err(|e| self.scope.paid(e))?;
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
impl HeldRangePrepared {
    pub fn schema(&self) -> &deltalake_core::parquet::schema::types::SchemaDescriptor {
        self.inner.schema()
    }
    pub fn io_stats(&self) -> RangeIoStats {
        self.inner.io_stats()
    }
    pub fn reader(
        &self,
        selected: &[usize],
        batch_rows: usize,
        checkpoint: ScanCheckpoint,
    ) -> Result<HeldRangeBatches, PhysicalError<RangeError>> {
        let working =
            self.working
                .clone()
                .ok_or(PhysicalError::Interrupted(RangeError::Invalid(
                    "execution W required",
                )))?;
        Ok(HeldRangeBatches {
            inner: self.inner.reader(
                selected,
                batch_rows,
                Control {
                    scope: self.scope.clone(),
                    working: Some(working),
                    checkpoint: Some(checkpoint),
                },
            )?,
        })
    }
}
type Batches = RangeBatches<HeldRangeSource, Control, Permit, RangePayment>;
pub struct HeldRangeBatches {
    inner: Batches,
}
impl HeldRangeBatches {
    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }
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
    _lease: RangeBatchLease<HeldRangeSource, Permit, Permit, RangePayment>,
}
impl HeldRangeBatch {
    pub fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    pub fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
}
