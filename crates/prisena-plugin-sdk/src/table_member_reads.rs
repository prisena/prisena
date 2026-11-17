//! Optional current-Query funding and classified delivery over the held-FD loop.
//!
//! The caller supplies the current Job on every read/Required verification.
//! Source activities register before scheduling and drain independently of safe
//! output aliases. No Open Job/deadline or naked input owner is stored.
//! Planning and execution views share one I/O account and the original P/W
//! subdivisions; no new CaptureRuntime, pool reservation or descriptor is made.
//! Synchronous reads belong on the caller's existing blocking source task.

use super::{FrozenTableInput, ReadBuffer, ReadFailure, ReadPhase, ReadPolicy, TableMemberId};
use crate::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease, arc_layout,
};
use bytes::Bytes;
use datafusion::execution::TaskContext;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use std::alloc::Layout;
use std::fmt;
use std::ops::Range;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::Notify;

#[path = "table_read_activity.rs"]
mod activity;
#[path = "table_required_verification.rs"]
mod verification;
pub use activity::{ClosingTableReads, QuiescentTableReads, TableActivity, VerifiedTableFence};

// Selected Rust 1.98.1 macOS64 std Mutex's OnceBox<pthread_mutex_t>. Initialize
// serially before publishing the Arc, so only one native candidate is needed.
const NATIVE_MUTEX_BYTES: usize = 64;
// The closed SDK/source/Job gate calls used here construct diagnostic=None and
// at most two 96-byte Strings. This is per read, not one shared concurrent scratch.
const SOURCE_FAILURE_STRING_BYTES: usize = 2 * 96;

/// Trusted semantic read purpose; never inferred from filenames or offsets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableReadClass {
    Metadata,
    Data,
}
/// Caller-frozen cumulative source limits, not production policy defaults.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueryReadLimits {
    pub metadata_bytes: u64,
    pub data_bytes: u64,
    pub total_bytes: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadByteAxis {
    Metadata,
    Data,
    Total,
}
/// Fixed refusals allocate no message or diagnostic payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableReadRefusal {
    Funding(FundingError),
    DifferentPlanningOwner,
    DifferentInput,
    PlanningDataRead,
    InvalidRange,
    Allocation,
    SourceChanged,
    ByteLimit(ReadByteAxis),
    Arithmetic,
    Accounting,
    ScratchLimit,
    Platform,
    FailureProfile,
    Closed,
    VerificationBusy,
}
impl TableReadRefusal {
    fn message(self) -> &'static str {
        match self {
            Self::Funding(_) => "Query table read funding refused",
            Self::DifferentPlanningOwner => "Execution belongs to a different planning payment",
            Self::DifferentInput => "Read input differs from the bound held capture",
            Self::PlanningDataRead => "Planning table reads accept Metadata only",
            Self::InvalidRange => "Invalid held-member read range",
            Self::Allocation => "Cannot allocate admitted table read storage",
            Self::SourceChanged => "Held table member ended before its observed extent",
            Self::ByteLimit(_) => "Query classified source byte limit exceeded",
            Self::Arithmetic => "Query table read arithmetic overflow",
            Self::Accounting => "Query source byte accounting is incomplete",
            Self::ScratchLimit => "Table read storage exceeds callback scratch limit",
            Self::Platform => "Funded table reads require the checked macOS64 profile",
            Self::FailureProfile => "Source failure exceeds the closed table read profile",
            Self::Closed => "Query table source registration is closed",
            Self::VerificationBusy => "Held table input temporary descriptors are in use",
        }
    }
}
#[derive(Clone)]
enum ErrorValue {
    Refusal(TableReadRefusal),
    Source(Arc<SourceFailureOwner>),
}
/// A typed static refusal or the original funded source/Job/I/O failure.
/// Cloning retains its one original lease; it does not clone Strings/diagnostics.
#[derive(Clone)]
pub struct TableReadError(ErrorValue);
impl TableReadError {
    fn refused(refusal: TableReadRefusal) -> Self {
        Self(ErrorValue::Refusal(refusal))
    }
    pub fn refusal(&self) -> Option<TableReadRefusal> {
        match self.0 {
            ErrorValue::Refusal(value) => Some(value),
            ErrorValue::Source(_) => None,
        }
    }
    /// Borrow the original category/subject. Conversion/formatting is a separate
    /// caller allocation and must finish before its Query account is closed.
    pub fn adapter_failure(&self) -> Option<&AdapterFailure> {
        match &self.0 {
            ErrorValue::Source(value) => match &value.cause {
                SourceCause::Adapter(error) => Some(error),
                SourceCause::Io(_) => None,
            },
            _ => None,
        }
    }
    pub fn io_error(&self) -> Option<&std::io::Error> {
        match &self.0 {
            ErrorValue::Source(value) => match &value.cause {
                SourceCause::Io(error) => Some(error),
                SourceCause::Adapter(_) => None,
            },
            _ => None,
        }
    }
}
impl fmt::Debug for TableReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            ErrorValue::Refusal(value) => f.debug_tuple("TableReadError").field(value).finish(),
            ErrorValue::Source(_) => f.write_str("TableReadError(original source failure)"),
        }
    }
}
impl fmt::Display for TableReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            ErrorValue::Refusal(value) => f.write_str(value.message()),
            ErrorValue::Source(value) => match &value.cause {
                SourceCause::Adapter(error) => write!(f, "{} ({})", error.code, error.subject),
                SourceCause::Io(error) => fmt::Display::fmt(error, f),
            },
        }
    }
}
impl std::error::Error for TableReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.0 {
            ErrorValue::Source(owner) => Some(owner.as_ref()),
            ErrorValue::Refusal(_) => None,
        }
    }
}
impl From<FundingError> for TableReadError {
    fn from(value: FundingError) -> Self {
        Self::refused(TableReadRefusal::Funding(value))
    }
}

enum SourceCause {
    Adapter(AdapterFailure),
    Io(std::io::Error),
}
struct SourceFailureOwner {
    cause: SourceCause,
    _lease: ReadLease,
}
fn own_failure(
    shared: &Shared,
    payment: &mut Option<ReadLease>,
    cause: SourceCause,
) -> TableReadError {
    let Some(lease) = payment.take() else {
        shared.account().fault = true;
        return TableReadError::refused(TableReadRefusal::Accounting);
    };
    let error = TableReadError(ErrorValue::Source(Arc::new(SourceFailureOwner {
        cause,
        _lease: lease,
    })));
    shared.remember(&error);
    error
}
fn own_adapter_failure(
    shared: &Shared,
    payment: &mut Option<ReadLease>,
    failure: AdapterFailure,
) -> TableReadError {
    // Both held reads and Required verification use this exact closed profile.
    // Arbitrary diagnostics/callback errors need their own original owner.
    if failure.diagnostic().is_some()
        || failure.owns_developer_detail()
        || failure.code.capacity() > 96
        || failure.subject.capacity() > 96
    {
        shared.account().fault = true;
        return TableReadError::refused(TableReadRefusal::FailureProfile);
    }
    own_failure(shared, payment, SourceCause::Adapter(failure))
}
impl fmt::Debug for SourceFailureOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OriginalTableReadFailure")
            .finish_non_exhaustive()
    }
}
impl fmt::Display for SourceFailureOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            SourceCause::Adapter(error) => write!(f, "{} ({})", error.code, error.subject),
            SourceCause::Io(error) => fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for SourceFailureOwner {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            SourceCause::Io(error) => Some(error),
            // AdapterFailure is a typed DTO; adapter_failure() borrows it.
            SourceCause::Adapter(_) => None,
        }
    }
}
// No owner here retains a read-capable scope, store or runtime.
enum ReadLease {
    Planning { _lease: PlanningLease },
    Working { _lease: WorkingLease },
}
#[derive(Clone, Copy)]
enum Funding<'a> {
    Planning(&'a QueryPlanningOwner),
    Working(&'a QueryWorkingOwner),
}
impl Funding<'_> {
    fn reserve(self, bytes: usize) -> Result<ReadLease, TableReadError> {
        match self {
            Self::Planning(owner) => owner
                .reserve(bytes)
                .map(|lease| ReadLease::Planning { _lease: lease }),
            Self::Working(owner) => owner
                .reserve(bytes)
                .map(|lease| ReadLease::Working { _lease: lease }),
        }
        .map_err(Into::into)
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Count {
    delivered: u64,
    in_flight: u64,
}
#[derive(Default)]
struct Account {
    metadata: Count,
    data: Count,
    fault: bool,
    first_failure: Option<TableReadError>,
    phase: activity::Phase,
    active: usize,
    closing_claimed: bool,
}
struct Shared {
    // Identity only: a bare FrozenTableInput owns no outer Session retention
    // payment. Keep its covering NativeCapture/Session in the actual caller.
    input_identity: u64,
    limits: QueryReadLimits,
    account: Mutex<Account>,
    closing: Notify,
    drained: Notify,
    planning: QueryPlanningOwner,
    // Last: source controls/failure payloads drop before their prior payment.
    _lease: PlanningLease,
}
impl Shared {
    fn account(&self) -> MutexGuard<'_, Account> {
        self.account.lock().unwrap_or_else(|poison| {
            let mut value = poison.into_inner();
            value.fault = true;
            value
        })
    }
    fn remember(&self, failure: &TableReadError) {
        // Cooperative successful LIMIT/drain closure is a stop request. Actual
        // Job/source failures and impossible accounting remain publication
        // failures; final verification still runs their current gates.
        if failure.refusal() == Some(TableReadRefusal::Closed) {
            return;
        }
        let mut account = self.account();
        if account.first_failure.is_none() {
            account.first_failure = Some(failure.clone());
        }
    }
}
/// Actual syscall delivery, distinct from successful callback return lengths.
/// In-flight is precharged requested I/O; it is not a live memory lease.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueryReadSnapshot {
    pub metadata_delivered: u64,
    pub data_delivered: u64,
    pub metadata_in_flight: u64,
    pub data_in_flight: u64,
    pub accounting_incomplete: bool,
}
#[derive(Clone)]
pub struct QueryTableReads(Arc<Shared>);
#[derive(Clone)]
pub struct PlanningTableReads(QueryTableReads);
#[derive(Clone)]
pub struct ExecutionTableReads {
    scope: QueryTableReads,
    working: QueryWorkingOwner,
}
impl fmt::Debug for QueryTableReads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryTableReads").finish_non_exhaustive()
    }
}
impl fmt::Debug for ExecutionTableReads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecutionTableReads")
            .finish_non_exhaustive()
    }
}
fn checked_add(a: usize, b: usize) -> Result<usize, TableReadError> {
    a.checked_add(b)
        .ok_or_else(|| TableReadError::refused(TableReadRefusal::Arithmetic))
}
fn platform() -> Result<(), TableReadError> {
    if cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        Ok(())
    } else {
        Err(TableReadError::refused(TableReadRefusal::Platform))
    }
}
fn failure_storage() -> Result<usize, TableReadError> {
    checked_add(
        arc_layout::<SourceFailureOwner>()?,
        SOURCE_FAILURE_STRING_BYTES,
    )
}
fn buffer_storage(length: usize) -> Result<usize, TableReadError> {
    // bytes1.12.1 Owned<T> repr(C) is AtomicUsize followed by T, not an Arc.
    let owner = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<ReadBuffer<ReadLease>>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| TableReadError::refused(TableReadRefusal::Arithmetic))?;
    checked_add(length, owner)
}
impl QueryTableReads {
    /// Selected source/control storage only; excludes existing engine/bootstrap.
    pub fn control_bytes() -> Result<usize, TableReadError> {
        platform()?;
        // Account's native std lock plus both selected Tokio1.53.1 Notify
        // lock owners; initialize serially before Arc publication, as Drain.
        let notify_native = crate::query_funding_driver::notify_native_bytes()?;
        checked_add(
            arc_layout::<Shared>()?,
            NATIVE_MUTEX_BYTES + 2 * notify_native,
        )
    }
    /// Full overlapping callback source buffer/owner and one original error.
    /// A returned error can retain this error grant beyond the read/stream.
    pub fn read_storage_bytes(length: usize) -> Result<usize, TableReadError> {
        checked_add(buffer_storage(length)?, failure_storage()?)
    }
    /// P has already paid the actual current Query pool before this constructor.
    /// This checks resource identity only, not Job/source/full Session binding.
    pub fn new(
        input: &FrozenTableInput,
        planning: QueryPlanningOwner,
        actual_context: &TaskContext,
        limits: QueryReadLimits,
    ) -> Result<Self, TableReadError> {
        planning.validate_resource_context(actual_context)?;
        let lease = planning.reserve(Self::control_bytes()?)?;
        let shared = Shared {
            input_identity: input.identity,
            limits,
            account: Mutex::new(Account::default()),
            closing: Notify::new(),
            drained: Notify::new(),
            planning,
            _lease: lease,
        };
        // No publication/concurrent first-lock native candidates before prepay.
        drop(
            shared
                .account
                .lock()
                .map_err(|_| TableReadError::refused(TableReadRefusal::Accounting))?,
        );
        shared.closing.notify_waiters();
        shared.drained.notify_waiters();
        Ok(Self(Arc::new(shared)))
    }
    pub fn planning(&self) -> PlanningTableReads {
        PlanningTableReads(self.clone())
    }
    /// Call within the actual funded factory; this mints no W/credit/reader.
    pub fn execution(
        &self,
        working: QueryWorkingOwner,
    ) -> Result<ExecutionTableReads, TableReadError> {
        // The only public W mint is actual funded source execute, which already
        // validates P against that execution's real TaskContext. Requiring the
        // factory to capture TaskContext again would invite a runtime cycle.
        if !working.shares_planning(&self.0.planning) {
            return Err(TableReadError::refused(
                TableReadRefusal::DifferentPlanningOwner,
            ));
        }
        Ok(ExecutionTableReads {
            scope: self.clone(),
            working,
        })
    }
    pub fn snapshot(&self) -> QueryReadSnapshot {
        let account = self.0.account();
        QueryReadSnapshot {
            metadata_delivered: account.metadata.delivered,
            data_delivered: account.data.delivered,
            metadata_in_flight: account.metadata.in_flight,
            data_in_flight: account.data.in_flight,
            accounting_incomplete: account.fault,
        }
    }
    /// First original cause, sharing its original funded storage.
    pub fn first_failure(&self) -> Option<TableReadError> {
        self.0.account().first_failure.clone()
    }
    pub(crate) fn shares_planning(&self, planning: &QueryPlanningOwner) -> bool {
        self.0.planning.shares_owner(planning)
    }
}
impl PlanningTableReads {
    /// The Job is borrowed for this call; no Open/current Job clone is retained.
    pub fn read_member(
        &self,
        input: &FrozenTableInput,
        id: TableMemberId,
        range: Range<u64>,
        class: TableReadClass,
        scratch_bytes: usize,
        current_job: &JobExecutionContext,
    ) -> Result<Bytes, TableReadError> {
        read_member(
            &self.0,
            Funding::Planning(&self.0.0.planning),
            CurrentMemberRead {
                input,
                id,
                range,
                class,
                scratch_bytes,
                job: JobGate::Current(current_job),
            },
        )
    }
}
impl ExecutionTableReads {
    pub fn read_member(
        &self,
        input: &FrozenTableInput,
        id: TableMemberId,
        range: Range<u64>,
        class: TableReadClass,
        scratch_bytes: usize,
        current_job: &JobExecutionContext,
    ) -> Result<Bytes, TableReadError> {
        read_member(
            &self.scope,
            Funding::Working(&self.working),
            CurrentMemberRead {
                input,
                id,
                range,
                class,
                scratch_bytes,
                job: JobGate::Current(current_job),
            },
        )
    }
}

enum JobGate<'a> {
    Current(&'a JobExecutionContext),
    // Unit-only seam; no production constructor bypasses actual Job gates.
    #[cfg(test)]
    Scripted(&'a mut dyn FnMut(ReadPhase) -> Result<(), AdapterFailure>),
}
impl JobGate<'_> {
    fn check(&mut self, phase: ReadPhase) -> Result<(), AdapterFailure> {
        match self {
            Self::Current(job) => match phase {
                ReadPhase::Attempt => job.authorize_read_attempt(),
                ReadPhase::Completion => job.admit_read_completion(),
            },
            #[cfg(test)]
            Self::Scripted(check) => check(phase),
        }
    }
}
struct CurrentMemberRead<'a> {
    input: &'a FrozenTableInput,
    id: TableMemberId,
    range: Range<u64>,
    class: TableReadClass,
    scratch_bytes: usize,
    job: JobGate<'a>,
}
fn read_member<'a>(
    scope: &'a QueryTableReads,
    funding: Funding<'a>,
    read: CurrentMemberRead<'a>,
) -> Result<Bytes, TableReadError> {
    let CurrentMemberRead {
        input,
        id,
        range,
        class,
        scratch_bytes,
        job,
    } = read;
    if input.identity != scope.0.input_identity {
        return Err(TableReadError::refused(TableReadRefusal::DifferentInput));
    }
    let _activity = scope.register_activity()?;
    (|| {
        let mut policy = QueryPolicy::new(&scope.0, funding, class, &range, scratch_bytes, job)?;
        input.read_scoped(id, range, input.limits.max_read_bytes, &mut policy)
    })()
}
struct QueryPolicy<'a> {
    shared: &'a Shared,
    funding: Funding<'a>,
    class: TableReadClass,
    job: JobGate<'a>,
    // Each concurrent read prepays its possible original cause before gates.
    failure_lease: Option<ReadLease>,
    #[cfg(test)]
    read_hook: Option<&'a mut ReadHook<'a>>,
}
#[cfg(test)]
type ReadHook<'a> = dyn FnMut(&mut crate::local_source::LocalSourceReader, &mut [u8]) -> std::io::Result<usize>
    + 'a;
impl<'a> QueryPolicy<'a> {
    fn new(
        shared: &'a Shared,
        funding: Funding<'a>,
        class: TableReadClass,
        range: &Range<u64>,
        scratch_bytes: usize,
        job: JobGate<'a>,
    ) -> Result<Self, TableReadError> {
        if matches!(funding, Funding::Planning(_)) && class != TableReadClass::Metadata {
            return Err(TableReadError::refused(TableReadRefusal::PlanningDataRead));
        }
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| TableReadError::refused(TableReadRefusal::InvalidRange))?;
        if QueryTableReads::read_storage_bytes(length)? > scratch_bytes {
            return Err(TableReadError::refused(TableReadRefusal::ScratchLimit));
        }
        let failure_lease = funding.reserve(failure_storage()?)?;
        Ok(Self {
            shared,
            funding,
            class,
            job,
            failure_lease: Some(failure_lease),
            #[cfg(test)]
            read_hook: None,
        })
    }
    fn source_gate(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        phase: ReadPhase,
    ) -> Result<(), AdapterFailure> {
        self.job.check(phase)?;
        input.verify_member(index, &mut || Ok(()))
    }
}
impl<'a> ReadPolicy for QueryPolicy<'a> {
    type Error = TableReadError;
    type Permit = ReadLease;
    type Ticket = ReadTicket<'a>;
    fn failure(&mut self, failure: ReadFailure) -> TableReadError {
        TableReadError::refused(match failure {
            ReadFailure::Range => TableReadRefusal::InvalidRange,
            ReadFailure::Allocation => TableReadRefusal::Allocation,
            ReadFailure::Read => TableReadRefusal::Accounting,
            ReadFailure::Changed => TableReadRefusal::SourceChanged,
        })
    }
    fn source_failure(&mut self, failure: AdapterFailure) -> TableReadError {
        own_adapter_failure(self.shared, &mut self.failure_lease, failure)
    }
    fn io_failure(&mut self, error: std::io::Error) -> TableReadError {
        // Actual LocalSourceReader's FileExt read/Seek errors are fixed OS/error
        // forms, not an arbitrary caller-allocated dynamic Error implementation.
        own_failure(self.shared, &mut self.failure_lease, SourceCause::Io(error))
    }
    fn check(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        phase: ReadPhase,
    ) -> Result<(), TableReadError> {
        if matches!(phase, ReadPhase::Attempt) {
            activity::check(self.shared, activity::Phase::Open)?;
        } else if self.shared.account().fault {
            return Err(TableReadError::refused(TableReadRefusal::Accounting));
        }
        // Closing prevents new requests. An already-dispatched read still
        // settles and runs its real Job/witness completion gate before the
        // cooperative stop is returned to its producer.
        self.source_gate(input, index, phase)
            .map_err(|error| self.source_failure(error))?;
        activity::check(self.shared, activity::Phase::Open)
    }
    fn reserve(&mut self, length: usize) -> Result<ReadLease, TableReadError> {
        self.funding.reserve(buffer_storage(length)?)
    }
    fn capacity(&mut self, requested: usize, capacity: usize) -> Result<(), TableReadError> {
        if requested == capacity {
            Ok(())
        } else {
            Err(self.failure(ReadFailure::Allocation))
        }
    }
    fn charge(&mut self, requested: u64) -> Result<ReadTicket<'a>, TableReadError> {
        ReadTicket::admit(self.shared, self.class, requested)
    }
    fn settle(&mut self, ticket: ReadTicket<'a>, delivered: u64) -> Result<(), TableReadError> {
        ticket.finish(delivered)
    }
    fn complete(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        result: std::io::Result<usize>,
    ) -> Result<usize, TableReadError> {
        match result {
            Ok(delivered) => {
                self.check(input, index, ReadPhase::Completion)?;
                Ok(delivered)
            }
            Err(error) => {
                // Settlement already happened. Preserve the first actual I/O
                // cause even if a subsequent completion gate also fails. Its
                // original grant prepays this Arc plus192 temporary gate String
                // bytes; drop the later cause without a second owning ErrorArc.
                let original = self.io_failure(error);
                drop(self.source_gate(input, index, ReadPhase::Completion));
                Err(original)
            }
        }
    }
    fn read(
        &mut self,
        reader: &mut crate::local_source::LocalSourceReader,
        output: &mut [u8],
    ) -> std::io::Result<usize> {
        #[cfg(test)]
        if let Some(hook) = &mut self.read_hook {
            return hook(reader, output);
        }
        std::io::Read::read(reader, output)
    }
}
struct ReadTicket<'a> {
    shared: &'a Shared,
    class: TableReadClass,
    requested: u64,
    settled: bool,
}
impl fmt::Debug for ReadTicket<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadTicket").finish_non_exhaustive()
    }
}
impl<'a> ReadTicket<'a> {
    fn admit(
        shared: &'a Shared,
        class: TableReadClass,
        requested: u64,
    ) -> Result<Self, TableReadError> {
        let mut account = shared.account();
        if account.fault {
            return Err(TableReadError::refused(TableReadRefusal::Accounting));
        }
        let (count, limit, axis) = match class {
            TableReadClass::Metadata => (
                account.metadata,
                shared.limits.metadata_bytes,
                ReadByteAxis::Metadata,
            ),
            TableReadClass::Data => (account.data, shared.limits.data_bytes, ReadByteAxis::Data),
        };
        let add = |a: u64, b| {
            a.checked_add(b)
                .ok_or_else(|| TableReadError::refused(TableReadRefusal::Arithmetic))
        };
        let next = add(add(count.delivered, count.in_flight)?, requested)?;
        if next > limit {
            return Err(TableReadError::refused(TableReadRefusal::ByteLimit(axis)));
        }
        let total = add(
            add(
                add(
                    add(account.metadata.delivered, account.metadata.in_flight)?,
                    account.data.delivered,
                )?,
                account.data.in_flight,
            )?,
            requested,
        )?;
        if total > shared.limits.total_bytes {
            return Err(TableReadError::refused(TableReadRefusal::ByteLimit(
                ReadByteAxis::Total,
            )));
        }
        let target = match class {
            TableReadClass::Metadata => &mut account.metadata,
            TableReadClass::Data => &mut account.data,
        };
        target.in_flight = add(target.in_flight, requested)?;
        Ok(Self {
            shared,
            class,
            requested,
            settled: false,
        })
    }
    fn finish(mut self, delivered: u64) -> Result<(), TableReadError> {
        let mut account = self.shared.account();
        if delivered > self.requested {
            account.fault = true;
            self.settled = true; // Keep unknown in-flight conservatively charged.
            return Err(TableReadError::refused(TableReadRefusal::Accounting));
        }
        let target = match self.class {
            TableReadClass::Metadata => &mut account.metadata,
            TableReadClass::Data => &mut account.data,
        };
        let values = target
            .in_flight
            .checked_sub(self.requested)
            .zip(target.delivered.checked_add(delivered));
        match values {
            Some((in_flight, delivered)) => {
                target.in_flight = in_flight;
                target.delivered = delivered;
            }
            None => {
                account.fault = true;
            }
        }
        self.settled = true;
        if account.fault {
            Err(TableReadError::refused(TableReadRefusal::Accounting))
        } else {
            Ok(())
        }
    }
}
impl Drop for ReadTicket<'_> {
    fn drop(&mut self) {
        if !self.settled {
            // We do not know syscall delivery. Never refund it as successful0.
            self.shared.account().fault = true;
        }
    }
}

#[cfg(test)]
#[path = "table_member_reads_tests.rs"]
mod tests;
