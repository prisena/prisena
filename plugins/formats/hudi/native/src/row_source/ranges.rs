//! Current-Query exact ranges over original selected, held COW members.
//!
//! A range facade owns only payment/Weak allocation identity and cached member
//! identity/length. The actual Session and current Job stay in ReadState, which
//! is held separately by source tasks/guard until actual stop/drain. Returned
//! physical leases therefore cannot keep a readable Session or Task alive.
use super::read_allocation::{ReadAllocation, WeakReadAllocation};
use crate::HudiSession;
use bytes::Bytes;
use datafusion::error::DataFusionError;
use datafusion::execution::TaskContext;
use prisena_format_worker_runtime::JobExecutionContext;
use prisena_parquet_admission::physical::{ExactRangeSource, PhysicalControl, RangePurpose};
use prisena_plugin_sdk::blocking_source::ScanCheckpoint;
use prisena_plugin_sdk::local_table::TableMemberId;
use prisena_plugin_sdk::local_table::query_reads::{
    QueryReadLimits, QueryTableReads, TableReadClass, TableReadError,
};
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use prisena_plugin_sdk::session_store::CoveredSession;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, Weak};

/// Pure error alternatives retain their original funding where one exists.
/// Static refusals allocate no diagnostic/source excerpt.
#[derive(Debug)]
pub(super) enum ReadError {
    Closed,
    Canceled,
    ForeignTask,
    Member,
    Range,
    Scratch,
    Funding(FundingError),
    Source(TableReadError),
    // Only the funded SDK checkpoint may supply this variant. Its Shared cause
    // already retains the same actual execution W; no arbitrary DF error enters.
    Checkpoint(DataFusionError),
}
impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => f.write_str("Hudi Query source is closed"),
            Self::Canceled => f.write_str("Hudi Query was canceled"),
            Self::ForeignTask => f.write_str("Hudi Query task allocation differs"),
            Self::Member => f.write_str("Hudi member is outside the frozen selection"),
            Self::Range => f.write_str("Hudi held-member range is invalid"),
            Self::Scratch => f.write_str("Hudi source scratch quote exceeded"),
            Self::Funding(error) => std::fmt::Display::fmt(error, f),
            Self::Source(error) => std::fmt::Display::fmt(error, f),
            Self::Checkpoint(error) => std::fmt::Display::fmt(error, f),
        }
    }
}
impl From<FundingError> for ReadError {
    fn from(error: FundingError) -> Self {
        Self::Funding(error)
    }
}
impl From<TableReadError> for ReadError {
    fn from(error: TableReadError) -> Self {
        Self::Source(error)
    }
}

/// Operational owner. This type must never enter RetainedValueOwner or a Buffer.
/// The enclosing ReadAllocation quotes its Arc block and keeps payment through
/// last Weak; existing covered Open C still owns the Session's source storage.
pub(super) struct ReadState {
    pub(super) session: Arc<CoveredSession<HudiSession>>,
    pub(super) current_job: JobExecutionContext,
    pub(super) reads: QueryTableReads,
    mor_plan: OnceLock<super::mor_plan::Plan>,
    mor_planning_started: AtomicBool,
    planning: QueryPlanningOwner,
    task: Weak<TaskContext>,
    runtime_id: tokio::runtime::Id,
    closed: AtomicBool,
    native_failure: AtomicU8,
}
impl ReadState {
    pub(super) fn new(
        session: Arc<CoveredSession<HudiSession>>,
        current_job: JobExecutionContext,
        planning: QueryPlanningOwner,
        limits: QueryReadLimits,
        actual_task: &Arc<TaskContext>,
        runtime_id: tokio::runtime::Id,
    ) -> Result<Self, ReadError> {
        let reads = QueryTableReads::new(&session.source, planning.clone(), actual_task, limits)?;
        Ok(Self {
            session,
            current_job,
            reads,
            mor_plan: OnceLock::new(),
            mor_planning_started: AtomicBool::new(false),
            planning,
            task: Arc::downgrade(actual_task),
            runtime_id,
            closed: AtomicBool::new(false),
            native_failure: AtomicU8::new(0),
        })
    }
    /// Ordinary private recipe borrow, not a source/schema/row permission.
    pub(super) fn mor_plan(&self) -> Result<&super::mor_plan::Plan, ReadError> {
        self.mor_plan.get().ok_or(ReadError::Member)
    }
    pub(super) fn begin_mor_planning(&self) -> Result<(), ReadError> {
        self.check()?;
        if self.session.mor.is_none() {
            return Err(ReadError::Member);
        }
        self.mor_planning_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| ReadError::Member)
    }
    pub(super) fn install_mor_plan(&self, plan: super::mor_plan::Plan) -> Result<(), ReadError> {
        self.check()?;
        self.mor_plan.set(plan).map_err(|_| ReadError::Member)
    }
    pub(super) fn runtime_id(&self) -> tokio::runtime::Id {
        self.runtime_id
    }
    pub(super) fn record_native(&self, failure: super::failure::NativeFailure) {
        let _ = self.native_failure.compare_exchange(
            0,
            failure as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    pub(super) fn native_failure(&self) -> Option<super::failure::NativeFailure> {
        super::failure::NativeFailure::decode(self.native_failure.load(Ordering::Acquire))
    }
    pub(super) fn stop(&self) {
        self.reads.request_close();
        self.closed.store(true, Ordering::Release);
    }
    pub(super) fn validate_task(&self, actual_task: &Arc<TaskContext>) -> Result<(), ReadError> {
        self.check()?;
        if !Weak::ptr_eq(&self.task, &Arc::downgrade(actual_task)) {
            return Err(ReadError::ForeignTask);
        }
        Ok(())
    }
    fn check(&self) -> Result<(), ReadError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(ReadError::Closed);
        }
        if self.current_job.is_cancelled() {
            return Err(ReadError::Canceled);
        }
        Ok(())
    }
    fn selected(&self, member: TableMemberId) -> bool {
        if let Some(candidate) = &self.session.mor {
            return candidate.held.iter().any(|held| held.member == member);
        }
        match &self.session.cow {
            crate::cow_capture::CowScope::Frozen(recipe) => {
                recipe.selected_members.contains(&member)
            }
            crate::cow_capture::CowScope::MetadataOnly { .. } => false,
        }
    }
}
impl Drop for ReadState {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Move-only subdivisions, not new pool reservations or source/Task owners.
pub(super) enum Permit {
    Planning { _original: PlanningLease },
    Working { _original: WorkingLease },
}
#[derive(Clone)]
enum Payment {
    Planning(QueryPlanningOwner),
    Working(QueryWorkingOwner),
}
impl Payment {
    fn reserve(&self, bytes: usize) -> Result<Permit, ReadError> {
        Ok(match self {
            Self::Planning(original) => Permit::Planning {
                _original: original.reserve(bytes)?,
            },
            Self::Working(original) => Permit::Working {
                _original: original.reserve(bytes)?,
            },
        })
    }
}

pub(super) fn is_closed(error: &ReadError) -> bool {
    matches!(error, ReadError::Closed)
        || matches!(error, ReadError::Source(cause) if cause.refusal() == Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Closed))
}
// Preserve the exact funded SDK cooperative stop before a native closed check.
// A real native/source error is never converted to success or a synthetic stop.
fn checkpoint_before_state(
    receiver: Option<&ScanCheckpoint>,
    state: impl FnOnce() -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    if let Some(receiver) = receiver {
        receiver().map_err(ReadError::Checkpoint)?;
    }
    match state() {
        Err(error) if is_closed(&error) => {
            if let Some(receiver) = receiver {
                receiver().map_err(ReadError::Checkpoint)?;
            }
            Err(error)
        }
        result => result,
    }
}
pub(super) struct Control {
    payment: Payment,
    scope: WeakReadAllocation<ReadState>,
    // Live producer control only; never stored in RangeSource or a retained lease.
    receiver: Option<ScanCheckpoint>,
}
impl Control {
    /// Closed native P control from this SAME operational scope, without a new
    /// account, arbitrary payment, source constructor or readable value owner.
    pub(super) fn planning(scope: &ReadAllocation<ReadState>) -> Result<Self, ReadError> {
        scope.get().check()?;
        Ok(Self {
            payment: Payment::Planning(scope.get().planning.clone()),
            scope: scope.downgrade(),
            receiver: None,
        })
    }
}
impl PhysicalControl for Control {
    type Error = ReadError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), ReadError> {
        checkpoint_before_state(self.receiver.as_ref(), || {
            self.scope
                .with_live(ReadState::check)
                .ok_or(ReadError::Closed)?
        })
    }
    fn reserve(&mut self, bytes: u64) -> Result<Permit, ReadError> {
        self.checkpoint()?;
        self.payment
            .reserve(usize::try_from(bytes).map_err(|_| ReadError::Scratch)?)
    }
}

#[derive(Clone)]
pub(super) struct HeldRange {
    scope: WeakReadAllocation<ReadState>,
    payment: Payment,
    member: TableMemberId,
    origin: u64,
    length: u64,
}
impl HeldRange {
    fn pair(
        scope: &ReadAllocation<ReadState>,
        payment: Payment,
        member: TableMemberId,
        receiver: Option<ScanCheckpoint>,
    ) -> Result<(Self, Control), ReadError> {
        scope.get().check()?;
        if !scope.get().selected(member) {
            return Err(ReadError::Member);
        }
        let length = scope
            .get()
            .session
            .source
            .member_size(member)
            .map_err(|_| ReadError::Member)?;
        if let Some(candidate) = &scope.get().session.mor {
            let held = candidate
                .held
                .iter()
                .find(|held| held.member == member)
                .ok_or(ReadError::Member)?;
            if held.observed.length != length {
                return Err(ReadError::Range);
            }
        }
        let source = Self {
            scope: scope.downgrade(),
            payment: payment.clone(),
            member,
            origin: 0,
            length,
        };
        let control = Control {
            scope: scope.downgrade(),
            payment,
            receiver,
        };
        Ok((source, control))
    }
    /// Derive source and control from the SAME original planning owner. There is
    /// no public arbitrary-payment/source constructor or caller length override.
    pub(super) fn planning(
        scope: &ReadAllocation<ReadState>,
        member: TableMemberId,
    ) -> Result<(Self, Control), ReadError> {
        Self::pair(
            scope,
            Payment::Planning(scope.get().planning.clone()),
            member,
            None,
        )
    }
    fn embedded(mut self, content: Range<u64>) -> Result<Self, ReadError> {
        let length = content
            .end
            .checked_sub(content.start)
            .filter(|n| *n > 0)
            .ok_or(ReadError::Range)?;
        if content.end > self.length {
            return Err(ReadError::Range);
        }
        self.origin = self
            .origin
            .checked_add(content.start)
            .ok_or(ReadError::Range)?;
        self.length = length;
        Ok(self)
    }
    /// Derive exactly the installed Parquet candidate's original content span.
    /// The caller supplies no path, member/length override or arbitrary range.
    pub(super) fn planning_embedded(
        scope: &ReadAllocation<ReadState>,
        block: usize,
    ) -> Result<(Self, Control), ReadError> {
        let plan = scope.get().mor_plan()?;
        let block = plan.blocks().get(block).ok_or(ReadError::Member)?;
        if block.kind != super::mor_plan::Kind::Parquet {
            return Err(ReadError::Member);
        }
        let log = plan.logs().get(block.log).ok_or(ReadError::Member)?;
        let (source, control) = Self::planning(scope, log.source.member)?;
        Ok((source.embedded(block.content.clone())?, control))
    }
    pub(super) fn execution_embedded(
        scope: &ReadAllocation<ReadState>,
        block: usize,
        original: QueryWorkingOwner,
        actual_task: &Arc<TaskContext>,
        receiver: ScanCheckpoint,
    ) -> Result<(Self, Control), ReadError> {
        let plan = scope.get().mor_plan()?;
        let block = plan.blocks().get(block).ok_or(ReadError::Member)?;
        let log = plan.logs().get(block.log).ok_or(ReadError::Member)?;
        let (source, control) =
            Self::execution(scope, log.source.member, original, actual_task, receiver)?;
        Ok((source.embedded(block.content.clone())?, control))
    }
    /// A range-framer callback copies only actual successful SDK Metadata bytes
    /// into its already-P-paid destination. The SDK keeps actual partial/read
    /// counters and original failures; requested/unknown-prefix facts stay there.
    pub(super) fn metadata_into(
        &self,
        at: usize,
        out: &mut [u8],
        control: &mut Control,
    ) -> Result<(), ReadError> {
        control.checkpoint()?;
        let start = u64::try_from(at).map_err(|_| ReadError::Range)?;
        if out.is_empty() {
            // A zero-length header value is a legitimate framing callback. It
            // delivers no bytes and causes no SDK read/ticket/syscall. Semantic
            // admission still decides whether that empty declaration is allowed.
            return if start <= self.length {
                Ok(())
            } else {
                Err(ReadError::Range)
            };
        }
        let end = start
            .checked_add(u64::try_from(out.len()).map_err(|_| ReadError::Range)?)
            .ok_or(ReadError::Range)?;
        let scratch = QueryTableReads::read_storage_bytes(out.len())?;
        let bytes = self.read_exact(
            RangePurpose::FramingAndFooter,
            start..end,
            u64::try_from(scratch).map_err(|_| ReadError::Scratch)?,
            control,
        )?;
        if bytes.len() != out.len() {
            return Err(ReadError::Range);
        }
        out.copy_from_slice(&bytes);
        Ok(())
    }
    /// Only the actual funded factory supplies W and its borrowed executing Arc.
    /// SDK execution checks the same original P, beyond shared-pool identity.
    pub(super) fn execution(
        scope: &ReadAllocation<ReadState>,
        member: TableMemberId,
        original: QueryWorkingOwner,
        actual_task: &Arc<TaskContext>,
        receiver: ScanCheckpoint,
    ) -> Result<(Self, Control), ReadError> {
        scope.get().validate_task(actual_task)?;
        original.validate_resource_context(actual_task)?;
        drop(scope.get().reads.execution(original.clone())?);
        Self::pair(scope, Payment::Working(original), member, Some(receiver))
    }
}
fn absolute_range(origin: u64, length: u64, relative: Range<u64>) -> Result<Range<u64>, ReadError> {
    if relative.start >= relative.end || relative.end > length {
        return Err(ReadError::Range);
    }
    Ok(origin.checked_add(relative.start).ok_or(ReadError::Range)?
        ..origin.checked_add(relative.end).ok_or(ReadError::Range)?)
}
impl ExactRangeSource for HeldRange {
    type Error = ReadError;
    fn length(&self) -> u64 {
        self.length
    }
    fn read_exact<C: PhysicalControl<Error = ReadError>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes, ReadError>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let length = range.end.checked_sub(range.start).ok_or(ReadError::Range)?;
        if range.end > self.length || length == 0 || length > 64 * 1024 {
            return Err(ReadError::Range);
        }
        let length = usize::try_from(length).map_err(|_| ReadError::Range)?;
        let scratch = usize::try_from(scratch_bytes).map_err(|_| ReadError::Scratch)?;
        if scratch > length.checked_add(4096).ok_or(ReadError::Scratch)?
            || QueryTableReads::read_storage_bytes(length)? > scratch
        {
            return Err(ReadError::Scratch);
        }
        let range = absolute_range(self.origin, self.length, range)?;
        let class = match purpose {
            RangePurpose::FramingAndFooter => TableReadClass::Metadata,
            RangePurpose::ColumnChunk => TableReadClass::Data,
        };
        let result = self
            .scope
            .with_live(|state| {
                state.check()?;
                if !state.selected(self.member) {
                    return Err(ReadError::Member);
                }
                match &self.payment {
                    Payment::Planning(_) => state
                        .reads
                        .planning()
                        .read_member(
                            &state.session.source,
                            self.member,
                            range,
                            class,
                            scratch,
                            &state.current_job,
                        )
                        .map_err(ReadError::Source),
                    Payment::Working(original) => state
                        .reads
                        .execution(original.clone())?
                        .read_member(
                            &state.session.source,
                            self.member,
                            range,
                            class,
                            scratch,
                            &state.current_job,
                        )
                        .map_err(ReadError::Source),
                }
            })
            .ok_or(ReadError::Closed)
            .and_then(|result| result);
        let bytes = match result {
            Err(error) if is_closed(&error) => {
                // A close racing the first checkpoint is cooperative only if
                // the actual supplied SDK receiver now states that cause.
                control.checkpoint()?;
                return Err(error);
            }
            result => result?,
        };
        control.checkpoint()?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_offset_mapping_is_exact_and_refuses_empty_reverse_extent_and_overflow() {
        assert_eq!(super::absolute_range(2973, 8883, 0..4).unwrap(), 2973..2977);
        assert_eq!(
            super::absolute_range(2973, 8883, 8875..8883).unwrap(),
            11848..11856
        );
        assert_eq!(
            super::absolute_range(0, 64 * 1024, 1..64 * 1024).unwrap(),
            1..64 * 1024
        );
        for (origin, length, range) in [
            (2973, 8883, 0..0),
            (2973, 8883, Range { start: 4, end: 3 }),
            (2973, 8883, 0..8884),
            (u64::MAX - 9, 10, 0..10),
        ] {
            assert!(matches!(
                super::absolute_range(origin, length, range),
                Err(super::ReadError::Range)
            ));
        }
        assert_eq!(
            super::absolute_range(u64::MAX - 10, 10, 0..10).unwrap(),
            u64::MAX - 10..u64::MAX
        );
    }

    use super::*;
    use arrow_schema::{DataType, Field, Schema};
    use prisena_plugin_sdk::blocking_source::funded_blocking_batch_source;
    use std::time::{Duration, Instant};

    // Actual SDK receiver/producer/drain, not a synthetic stop token or a
    // fabricated native Job/source constructor. This proves the native check
    // ordering seam; actual hosted source/final-fence coverage is separate.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_sdk_close_preserves_original_shared_stop_before_native_closed() {
        let task = Arc::new(TaskContext::default());
        let planning = QueryPlanningOwner::admit(&task, 1024 * 1024).unwrap();
        let pool = Arc::clone(task.memory_pool());
        let ready = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let native_called = Arc::new(AtomicBool::new(false));
        let preserved = Arc::new(AtomicBool::new(false));
        let (r, go, called, same) = (
            ready.clone(),
            release.clone(),
            native_called.clone(),
            preserved.clone(),
        );
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
        let source = funded_blocking_batch_source(
            schema,
            4 * 1024 * 1024,
            planning.clone(),
            move |_, receiver, _original_w| {
                let (r, go, called, same) = (r.clone(), go.clone(), called.clone(), same.clone());
                Ok(Box::new(std::iter::once_with(move || {
                    r.store(true, Ordering::SeqCst);
                    let start = Instant::now();
                    while !go.load(Ordering::SeqCst) {
                        assert!(
                            start.elapsed() < Duration::from_secs(10),
                            "fixture close coordination timed out"
                        );
                        std::thread::yield_now();
                    }
                    let result = checkpoint_before_state(Some(&receiver), || {
                        called.store(true, Ordering::SeqCst);
                        Err(ReadError::Closed)
                    });
                    match result {
                        Err(ReadError::Checkpoint(DataFusionError::Shared(original))) => {
                            let Err(DataFusionError::Shared(repeated)) = receiver() else {
                                panic!(
                                    "actual SDK stopped receiver lost its original Shared error"
                                );
                            };
                            same.store(Arc::ptr_eq(&original, &repeated), Ordering::SeqCst);
                            Err(DataFusionError::Shared(original))
                        }
                        _ => Err(DataFusionError::Execution(
                            "native close masked actual SDK stop".into(),
                        )),
                    }
                })))
            },
        )
        .unwrap();
        let stream = source.execute(task.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            while !ready.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        // Stop races after the SDK producer's outer checkpoint, inside its
        // actual decoder next(). The native Closed check must not mask it.
        drop(stream);
        source.drain.request_close().unwrap();
        release.store(true, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(10), source.drain.close_and_wait())
            .await
            .unwrap()
            .unwrap();
        assert!(!native_called.load(Ordering::SeqCst));
        assert!(preserved.load(Ordering::SeqCst));
        drop(source);
        drop(planning);
        tokio::time::timeout(Duration::from_secs(10), async {
            while pool.reserved() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[test]
    fn live_receiver_does_not_turn_a_real_native_refusal_into_cooperative_success() {
        let receiver: ScanCheckpoint = Arc::new(|| Ok(()));
        assert!(matches!(
            checkpoint_before_state(Some(&receiver), || Err(ReadError::Member)),
            Err(ReadError::Member)
        ));
        assert!(matches!(
            checkpoint_before_state(Some(&receiver), || Err(ReadError::Closed)),
            Err(ReadError::Closed)
        ));
    }
}
