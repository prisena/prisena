//! Affine source-event controls transferred once from real metadata into its
//! actual Preparation. No request, role, amount or bare Scope creates currency.
use super::WorkerConnectionError as E;
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role, ScopeRef,
};
use prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES;
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::atomic::{AtomicU8, AtomicU64, Ordering},
};

/// Fixed persistent source for this EXACT Host runtime's seed. It carries no
/// Runtime/Node/Job backedge and cannot spend a task/Parker allocation budget.
/// # Safety
/// The owner and complete source controls were prepaid before construction.
/// `proof` validates the actual runtime identity; `destroy` unboxes before
/// returning only its own outer loan. Paired seed invoices retain their loans
/// through real generator/backend lastfree, including late Handles.
pub unsafe trait NativeHostRuntimeSeedOwner: Send + Sync {
    fn proof<'a>(
        &self,
        handle: &'a tokio::runtime::Handle,
    ) -> Result<tokio::native_current_funding::NativeRuntimeSeedProof<'a>, E>;
    fn poison(&self);
    fn destroy(self: Box<Self>);
}
/// Affine SAME-original finalizer Work, separate from the scope it finalizes.
/// # Safety
/// Its actual Box and complete finalizer Work were prepaid before first144.
/// It contains only the original data-only loan, NEVER Scope/State/Node/payer/
/// account factory. destroy consumes/unboxes before returning that loan; unknown
/// release poisons and retains the entire same obligation.
pub unsafe trait NativeJobEventFinalizerWork: Send + Sync {
    fn poison_original(&self);
    fn destroy(self: Box<Self>);
}
/// Outside physical keeper of the SAME prepaid source scope. No Node/custody
/// reference, account recreation, new Mutex or carrier Arc is permitted.
/// # Safety
/// `try_retire` may succeed only after actual source aliases are gone and its
/// real scope Arc/backend has physically freed. `destroy` physically unboxes
/// this keeper before releasing its original loans/physical ledger receipt.
/// Busy/poison/panic must retain the SAME complete original obligation.
pub unsafe trait NativeJobEventScopeKeeper: Send + Sync {
    /// Read only the independent complete retained plan held by the actual
    /// Core qualification. A financial source-plan or Reading alone has none.
    fn retained_source_binding(
        &self,
    ) -> Option<&super::retained_current::NativeRetainedSourceBinding> {
        None
    }

    /// Production Reading selection only. A financial source-plan/record/Scope
    /// is insufficient: only the actual Core complete qualification factory
    /// may install the corresponding private proof before this keeper exists.
    /// The default preserves all ordinary/component/record-only consumers.
    fn require_qualified_reading_source(&self) -> Result<(), E> {
        Err(E::FailedPrecondition)
    }

    fn bind_retirement_route(
        &self,
        _route: super::native_job_reply::NativeJobEventAliasRoute,
    ) -> Result<(), E> {
        Err(E::FailedPrecondition)
    }

    /// Independent actual raw structural scope from the SAME original bank.
    /// No EventScope/Node/Channel/Preparation may be retained in that State.
    fn prepare_host_runtime_seed(
        &self,
        _handle: &tokio::runtime::Handle,
    ) -> Result<Box<dyn NativeHostRuntimeSeedOwner>, E> {
        Err(E::FailedPrecondition)
    }
    fn prepare_raw_channel_source(&self) -> Result<NativeJobEventScopePair, E> {
        Err(E::FailedPrecondition)
    }

    /// No alias-count result by itself is a physical-retirement fact.
    fn try_retire(&mut self) -> Result<bool, E>;
    /// Source-private raw/decoder quote, independently repriced against this SAME original.
    fn reserve_event_source(&self, quote: &NativeJobEventQuote<'_>) -> Result<Charge, E>;
    /// Hold the actual publication loan data-only outside source controls until
    /// their real last alias/physical retirement. No self-owned Charge cycle.
    fn prepare_event_publication(&self, quote: &NativeJobEventQuote<'_>) -> Result<(), E>;
    /// Preserve debt and fault this SAME original on unknown release/unwind.
    fn poison(&self);
    /// Called only after successful physical scope retirement.
    fn destroy(self: Box<Self>) -> Result<Box<dyn NativeJobEventFinalizerWork>, E>;
}
/// One affine metadata-to-Preparation transfer; native aliases stay private.
pub struct NativeJobEventScopePair {
    scope: Option<ScopeRef>,
    keeper: Option<Box<dyn NativeJobEventScopeKeeper>>,
    retired_work: Option<Box<dyn NativeJobEventFinalizerWork>>,
}
impl std::fmt::Debug for NativeJobEventScopePair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJobEventScopePair")
            .finish_non_exhaustive()
    }
}
impl NativeJobEventScopePair {
    pub(super) fn retained_source_binding(
        &self,
    ) -> Option<&super::retained_current::NativeRetainedSourceBinding> {
        self.keeper.as_ref()?.retained_source_binding()
    }

    /// # Safety
    /// Both controls were fully paid from one actual independently admitted
    /// original BEFORE construction. The outside keeper owns the same concrete
    /// scope and satisfies its complete physical-last-release contract.
    pub unsafe fn from_prepaid(
        scope: ScopeRef,
        keeper: Box<dyn NativeJobEventScopeKeeper>,
    ) -> Self {
        Self {
            scope: Some(scope),
            keeper: Some(keeper),
            retired_work: None,
        }
    }
    pub(super) fn require_qualified_reading_source(&self) -> Result<(), E> {
        self.keeper
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .require_qualified_reading_source()
    }
    pub(super) fn bind_retirement_route(
        &self,
        route: super::native_job_reply::NativeJobEventAliasRoute,
    ) -> Result<(), E> {
        self.keeper
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .bind_retirement_route(route)
    }
    pub(super) fn poison_source(&self) {
        if let Some(keeper) = self.keeper.as_ref() {
            keeper.poison();
        }
    }
    pub(super) fn reserve_source(&self, quote: &NativeJobEventQuote<'_>) -> Result<Charge, E> {
        self.keeper
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .reserve_event_source(quote)
    }
    pub(super) fn prepare_publication(&self, quote: &NativeJobEventQuote<'_>) -> Result<(), E> {
        self.keeper
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .prepare_event_publication(quote)
    }
    pub(super) fn scope_ref(&self) -> Option<&ScopeRef> {
        self.scope.as_ref()
    }
    pub(super) fn prepare_record(&self) -> Result<Record, E> {
        Record::new(self.scope.as_ref().ok_or(E::FailedPrecondition)?)
    }
    pub(super) fn take_retired_work(&mut self) -> Option<Box<dyn NativeJobEventFinalizerWork>> {
        self.retired_work.take()
    }
    pub(super) fn try_retire(&mut self) -> Result<bool, E> {
        // Stop new borrowing first. Existing source aliases retain the SAME
        // scope/loan; Busy preserves this SAME keeper for the next real reap.
        drop(self.scope.take());
        let Some(keeper) = self.keeper.as_mut() else {
            return Ok(true);
        };
        match keeper.try_retire() {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(error) => {
                keeper.poison();
                return Err(error);
            }
        }
        self.retired_work = Some(
            self.keeper
                .take()
                .expect("same physical keeper")
                .destroy()?,
        );
        Ok(true)
    }
}
impl Drop for NativeJobEventScopePair {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(keeper) = &self.keeper {
                keeper.poison();
            }
            if let Some(scope) = self.scope.take() {
                std::mem::forget(scope);
            }
            if let Some(keeper) = self.keeper.take() {
                std::mem::forget(keeper);
            }
            if let Some(work) = self.retired_work.take() {
                work.poison_original();
                std::mem::forget(work);
            }
            return;
        }
        if matches!(self.try_retire(), Ok(true)) {
            // Never-transferred original cleanup: all pair fields have actually
            // retired, and no Node/finalizer route/carrier was ever installed.
            if let Some(work) = self.retired_work.take() {
                work.destroy();
            }
        } else {
            if let Some(scope) = self.scope.take() {
                std::mem::forget(scope);
            }
            if let Some(keeper) = self.keeper.take() {
                std::mem::forget(keeper);
            }
            if let Some(work) = self.retired_work.take() {
                work.poison_original();
                std::mem::forget(work);
            }
        }
    }
}

const EMPTY: u8 = 0;
const WRITING: u8 = 1;
const READY: u8 = 2;
const READING: u8 = 3;
const PREPARED: u8 = 4;
struct RecordCell {
    frame: [AtomicU8; FRAME_BYTES],
    status: AtomicU8,
    next_sequence: AtomicU64,
    actual_stream: std::sync::atomic::AtomicU32,
    payment: ManuallyDrop<Charge>,
}
/// Source-owning record, separate from financial/common state. Its exact Box
/// and full fixed prelude IPC are paid before the first 144-byte handoff.
pub struct NativeJobEventRecord(Option<Box<RecordCell>>);
impl std::fmt::Debug for NativeJobEventRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJobEventRecord")
            .finish_non_exhaustive()
    }
}
pub(super) type Record = NativeJobEventRecord;
/// Pure exact actual fixed-record quote, independent of received body lengths.
pub fn native_job_event_record_requested_layouts() -> [RequestedLayout; 1] {
    [RequestedLayout {
        role: Role::Backing,
        layout: Layout::new::<RecordCell>(),
    }]
}
/// Exact source request for the sole bounded per-node prelude record.
pub fn matches_native_job_event_record_request(request: AllocationRequest<'_>) -> bool {
    let expected = native_job_event_record_requested_layouts();
    request.actual.len() == 1
        && request.actual[0].role == expected[0].role
        && request.actual[0].layout == expected[0].layout
        && request.ipc
            == IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: FRAME_BYTES,
            }])
}
impl NativeJobEventRecord {
    fn new(scope: &ScopeRef) -> Result<Self, E> {
        let actual = native_job_event_record_requested_layouts();
        let payment = scope
            .reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: FRAME_BYTES,
                }]),
            })
            .map_err(|_| E::CapacityExceeded)?;
        Ok(Self(Some(Box::new(RecordCell {
            frame: std::array::from_fn(|_| AtomicU8::new(0)),
            status: AtomicU8::new(EMPTY),
            next_sequence: AtomicU64::new(1),
            actual_stream: std::sync::atomic::AtomicU32::new(0),
            payment: ManuallyDrop::new(payment),
        }))))
    }
    pub fn is_busy(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|cell| cell.status.load(Ordering::Acquire) != EMPTY)
    }
    pub fn expected_sequence(&self) -> Result<u64, E> {
        self.0
            .as_ref()
            .map(|cell| cell.next_sequence.load(Ordering::Acquire))
            .ok_or(E::FailedPrecondition)
    }
    /// Only the existing sole descriptor observer installs after its canonical
    /// Registry check. READY is published after every byte and sequence update.
    pub(super) fn install(&self, frame: &[u8; FRAME_BYTES], sequence: u64) -> Result<(), E> {
        let cell = self.0.as_ref().ok_or(E::FailedPrecondition)?;
        if sequence != cell.next_sequence.load(Ordering::Acquire) {
            return Err(E::ProtocolFailure);
        }
        let next = sequence.checked_add(1).ok_or(E::CapacityExceeded)?;
        cell.status
            .compare_exchange(EMPTY, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::ProtocolFailure)?;
        for (target, source) in cell.frame.iter().zip(frame) {
            target.store(*source, Ordering::Relaxed);
        }
        cell.next_sequence.store(next, Ordering::Relaxed);
        cell.status.store(READY, Ordering::Release);
        Ok(())
    }
    fn bytes_equal(cell: &RecordCell, range: std::ops::Range<usize>, bytes: &[u8]) -> bool {
        range.len() == bytes.len()
            && range
                .zip(bytes)
                .all(|(index, byte)| cell.frame[index].load(Ordering::Relaxed) == *byte)
    }
    /// No copying/DTO/second raw record. Every comparison and SHA reads the
    /// immutable acquired READY bytes; only the sole observer can claim them.
    pub fn matches_raw(
        &self,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> bool {
        use sha2::{Digest, Sha256};
        let Some(cell) = &self.0 else {
            return false;
        };
        if !matches!(
            cell.status.load(Ordering::Acquire),
            READY | PREPARED | READING
        ) {
            return false;
        }
        if cell.frame[14].load(Ordering::Relaxed) != raw.kind as u8
            || !Self::bytes_equal(cell, 184..192, &raw.event_sequence.to_be_bytes())
            || !Self::bytes_equal(cell, 192..200, &raw.channel_ordinal.to_be_bytes())
            || !Self::bytes_equal(cell, 200..208, &raw.request.to_be_bytes())
            || !Self::bytes_equal(cell, 216..220, &raw.body_bytes.to_be_bytes())
        {
            return false;
        }
        let job = raw.job.unwrap_or("").as_bytes();
        if usize::from(cell.frame[510].load(Ordering::Relaxed)) != job.len()
            || !Self::bytes_equal(cell, 511..511 + job.len(), job)
        {
            return false;
        }
        let mut hash = Sha256::new();
        for byte in &cell.frame {
            hash.update([byte.load(Ordering::Relaxed)]);
        }
        <[u8; 32]>::from(hash.finalize()) == raw.prelude_sha256
    }
    /// Correlation of the SAME already canonical full1024 ACK record only.
    /// This never binds an accepted Job or returns a Scope. It lets source
    /// staging/MSG_PEEK wait for actual ACK DTO validation instead of treating
    /// legitimate next-Snapshot prefetch as an unknown bare wire Job.
    pub(super) fn canonical_ack_job(&self, job: Option<&str>) -> bool {
        let Some(job) = job else {
            return false;
        };
        let Some(cell) = self.0.as_ref() else {
            return false;
        };
        if !matches!(
            cell.status.load(Ordering::Acquire),
            READY | PREPARED | READING
        ) || cell.frame[14].load(Ordering::Relaxed)
            != prisena_format_plugin_contract::native_job_event_prelude::Kind::Ack as u8
        {
            return false;
        }
        usize::from(cell.frame[510].load(Ordering::Relaxed)) == job.len()
            && Self::bytes_equal(cell, 511..511 + job.len(), job.as_bytes())
    }
    pub(super) fn prepare(&self, actual_stream: u32) -> Result<(), E> {
        if actual_stream == 0 {
            return Err(E::PermissionDenied);
        }
        let cell = self.0.as_ref().ok_or(E::FailedPrecondition)?;
        cell.status
            .compare_exchange(READY, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::ProtocolFailure)?;
        cell.actual_stream.store(actual_stream, Ordering::Relaxed);
        cell.status.store(PREPARED, Ordering::Release);
        Ok(())
    }
    pub(super) fn source_is_current(&self, actual_stream: u32) -> bool {
        self.0.as_ref().is_some_and(|cell| {
            matches!(cell.status.load(Ordering::Acquire), PREPARED | READING)
                && cell.actual_stream.load(Ordering::Acquire) == actual_stream
        })
    }
    pub fn claim(&self, actual_stream: u32) -> Result<[u8; 32], E> {
        let cell = self.0.as_ref().ok_or(E::FailedPrecondition)?;
        if !self.source_is_current(actual_stream) {
            return Err(E::PermissionDenied);
        }
        cell.status
            .compare_exchange(PREPARED, READING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::ProtocolFailure)?;
        Ok(std::array::from_fn(|index| {
            cell.frame[220 + index].load(Ordering::Relaxed)
        }))
    }
    /// Called only after complete body hash/DTO/owner handoff. Unknown failure
    /// leaves READING occupied and debt retained, never a replayable free slot.
    pub fn completed(&self) -> Result<(), E> {
        let cell = self.0.as_ref().ok_or(E::FailedPrecondition)?;
        cell.status
            .compare_exchange(READING, EMPTY, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::ProtocolFailure)?;
        Ok(())
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
impl Drop for NativeJobEventRecord {
    fn drop(&mut self) {
        if let Some(cell) = self.0.take() {
            if std::thread::panicking() {
                std::mem::forget(cell);
                return;
            }
            let cell = unbox(cell); // actual Box gone before original credit
            drop(ManuallyDrop::into_inner(cell.payment));
        }
    }
}

/// Source-private quote families. Their actual constructors select these cases;
/// received class/length/amount/Role cannot construct a quote or original.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeJobEventSourceFamily {
    RawBody,
    Validation,
    OwnedEnvelope,
    DecodedGraph,
    Publication,
}
enum QuoteKind<'a> {
    RawBody,
    Validation,
    OwnedEnvelope,
    DecodedGraph(&'a prisena_format_plugin_contract::native_job_event_decode::DecodeQuote<'a>),
    Publication(&'a str),
}
pub struct NativeJobEventQuote<'a> {
    kind: QuoteKind<'a>,
}
impl std::fmt::Debug for NativeJobEventQuote<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeJobEventQuote")
            .field("family", &self.family())
            .finish_non_exhaustive()
    }
}
impl<'a> NativeJobEventQuote<'a> {
    pub fn family(&self) -> NativeJobEventSourceFamily {
        match self.kind {
            QuoteKind::RawBody => NativeJobEventSourceFamily::RawBody,
            QuoteKind::Validation => NativeJobEventSourceFamily::Validation,
            QuoteKind::OwnedEnvelope => NativeJobEventSourceFamily::OwnedEnvelope,
            QuoteKind::DecodedGraph(_) => NativeJobEventSourceFamily::DecodedGraph,
            QuoteKind::Publication(_) => NativeJobEventSourceFamily::Publication,
        }
    }
    /// Borrow the actual no-allocation decoder's immutable constructor plan.
    /// Core independently calls the plan's source getter; no bare Layout input.
    pub fn decoded_graph(
        &self,
    ) -> Option<&prisena_format_plugin_contract::native_job_event_decode::DecodeQuote<'_>> {
        match self.kind {
            QuoteKind::DecodedGraph(quote) => Some(quote),
            _ => None,
        }
    }
    pub fn publication_job(&self) -> Option<&str> {
        match self.kind {
            QuoteKind::Publication(job) => Some(job),
            _ => None,
        }
    }
    pub(super) fn publication(job: &'a str) -> Self {
        Self {
            kind: QuoteKind::Publication(job),
        }
    }
    pub(super) fn raw_body() -> Self {
        Self {
            kind: QuoteKind::RawBody,
        }
    }
    pub(super) fn validation() -> Self {
        Self {
            kind: QuoteKind::Validation,
        }
    }
    pub(super) fn owned_envelope() -> Self {
        Self {
            kind: QuoteKind::OwnedEnvelope,
        }
    }
    pub(super) fn decoded(
        quote: &'a prisena_format_plugin_contract::native_job_event_decode::DecodeQuote<'a>,
    ) -> Self {
        Self {
            kind: QuoteKind::DecodedGraph(quote),
        }
    }
}
/// Fixed, independently source-priced values carried across the one response
/// body read. No strings, account/Node/custody back edge or secondary record.
pub(super) struct ExpectedEvent {
    pub(super) kind: prisena_format_plugin_contract::native_job_event_prelude::Kind,
    pub(super) request: u64,
    pub(super) job: Option<super::retirement::NativeId>,
}
struct RawBodyCell {
    bytes: Vec<u8>,
    prepared: u64,
    scope: ScopeRef,
    expected_sha256: [u8; 32],
    expected: ExpectedEvent,
}
pub(super) struct PaidRawBody {
    cell: Option<Box<RawBodyCell>>,
    payment: ManuallyDrop<Option<Charge>>,
}
/// Exact fixed-capacity raw body constructors, independent of received len.
pub fn native_job_event_raw_body_requested_layouts() -> [RequestedLayout; 2] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<u8>(
                prisena_format_plugin_contract::native_job_event_prelude::MAX_BODY_BYTES,
            )
            .expect("fixed response cap"),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<RawBodyCell>(),
        },
    ]
}
pub fn native_job_event_owned_envelope_requested_layouts() -> [RequestedLayout; 1] {
    [RequestedLayout {
        role: Role::Backing,
        layout: Layout::new::<OwnedEventCell>(),
    }]
}
pub fn native_job_event_source_working_layout() -> Layout {
    Layout::new::<NativeJobEventQuote<'static>>()
}
impl PaidRawBody {
    pub(super) fn new(
        prepared: u64,
        scope: ScopeRef,
        expected_sha256: [u8; 32],
        expected: ExpectedEvent,
        body_bytes: usize,
        payment: Charge,
    ) -> Result<Self, E> {
        if body_bytes == 0
            || body_bytes > prisena_format_plugin_contract::native_job_event_prelude::MAX_BODY_BYTES
        {
            return Err(E::ProtocolFailure);
        }
        let mut bytes = Vec::with_capacity(
            prisena_format_plugin_contract::native_job_event_prelude::MAX_BODY_BYTES,
        );
        bytes.resize(body_bytes, 0);
        let cell = Box::new(RawBodyCell {
            bytes,
            prepared,
            scope,
            expected_sha256,
            expected,
        });
        Ok(Self {
            cell: Some(cell),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    fn cell(&self) -> &RawBodyCell {
        self.cell.as_deref().expect("live paid raw body")
    }
    pub(super) fn source_scope(&self) -> &ScopeRef {
        &self.cell().scope
    }
    pub(super) fn body_mut(&mut self) -> &mut [u8] {
        &mut self.cell.as_mut().expect("live paid raw body").bytes
    }
    pub(super) fn bytes(&self) -> &[u8] {
        &self.cell().bytes
    }
    pub(super) fn prepared(&self) -> u64 {
        self.cell().prepared
    }
    pub(super) fn verify(&self) -> Result<(), E> {
        use sha2::{Digest, Sha256};
        if <[u8; 32]>::from(Sha256::digest(self.bytes())) != self.cell().expected_sha256 {
            return Err(E::ProtocolFailure);
        }
        Ok(())
    }
    pub(super) fn validate_event(
        &self,
        event: &prisena_format_plugin_contract::grpc_wire::JobEvent,
    ) -> Result<(), E> {
        use prisena_format_plugin_contract::{
            grpc_wire::{job_ack, job_event},
            native_job_event_prelude::Kind,
        };
        let expected = &self.cell().expected;
        let named = expected.job.as_ref().map(|job| job.get());
        match (&event.event, expected.kind) {
            (Some(job_event::Event::Ack(ack)), Kind::Ack)
                if ack.request == expected.request
                    && ack.job.as_ref().and_then(|job| job.job_id.as_deref()) == named
                    && ack.outcome.as_ref().is_some_and(|outcome| {
                        matches!(
                            outcome,
                            job_ack::Outcome::Accepted(_) | job_ack::Outcome::Rejected(_)
                        )
                    }) =>
            {
                Ok(())
            }
            (Some(job_event::Event::Snapshot(snapshot)), Kind::Snapshot)
                if snapshot.job.as_ref().and_then(|job| job.job_id.as_deref()) == named =>
            {
                Ok(())
            }
            _ => Err(E::ProtocolFailure),
        }
    }
}
impl Drop for PaidRawBody {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(cell) = self.cell.take() {
                std::mem::forget(cell);
            }
            return;
        }
        if let Some(cell) = self.cell.take() {
            let RawBodyCell {
                bytes,
                prepared: _,
                scope,
                expected_sha256: _,
                expected: _,
            } = unbox(cell);
            drop(bytes);
            drop(scope);
        }
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
    }
}
/// Correlation of the actually verified/canonical native response record.
/// Private fields and no constructor/default/serde: not a caller echo, current
/// payer, Source qualifier, account, accepted outcome or physical receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSnapshotStamp {
    prepared: u64,
    event_sequence: u64,
    channel_ordinal: u64,
    prelude_sha256: [u8; 32],
}
impl NativeSnapshotStamp {
    pub(super) fn is_for_prepared(&self, prepared: u64) -> bool {
        prepared != 0 && self.prepared == prepared
    }
    pub fn channel_ordinal(&self) -> u64 {
        self.channel_ordinal
    }
    pub(super) fn from_verified_raw(
        prepared: u64,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Self {
        Self {
            prepared,
            event_sequence: raw.event_sequence,
            channel_ordinal: raw.channel_ordinal,
            prelude_sha256: raw.prelude_sha256,
        }
    }
    #[cfg(test)]
    fn component_test() -> Self {
        Self {
            prepared: 0,
            event_sequence: 0,
            channel_ordinal: 0,
            prelude_sha256: [0; 32],
        }
    }
}
struct OwnedEventCell {
    stamp: NativeSnapshotStamp,
    decoded: prisena_format_plugin_contract::native_job_event_decode::DecodedEvent<Charge>,
}
/// The sole unique DTO owner. The existing watch/Answer moves this value; every
/// reader borrows it. The outer Box physically frees before its separate fee.
pub(super) struct NativeOwnedEvent {
    cell: Option<Box<OwnedEventCell>>,
    payment: ManuallyDrop<Option<Charge>>,
    route: super::native_job_reply::AliasRoute,
}
impl std::fmt::Debug for NativeOwnedEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeOwnedEvent").finish_non_exhaustive()
    }
}
impl NativeOwnedEvent {
    pub(super) fn new(
        decoded: prisena_format_plugin_contract::native_job_event_decode::DecodedEvent<Charge>,
        payment: Charge,
        route: super::native_job_reply::AliasRoute,
        stamp: NativeSnapshotStamp,
    ) -> Self {
        Self {
            cell: Some(Box::new(OwnedEventCell { decoded, stamp })),
            payment: ManuallyDrop::new(Some(payment)),
            route,
        }
    }
    pub(super) fn stamp(&self) -> &NativeSnapshotStamp {
        &self.cell.as_ref().expect("actual native event").stamp
    }
    pub(super) fn event(&self) -> &prisena_format_plugin_contract::grpc_wire::JobEvent {
        self.cell
            .as_ref()
            .expect("live owned native event")
            .decoded
            .event()
    }
}
impl Drop for NativeOwnedEvent {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(cell) = self.cell.take() {
                std::mem::forget(cell);
            }
            let route = std::mem::replace(
                &mut self.route,
                super::native_job_reply::AliasRoute::ordinary(),
            );
            std::mem::forget(route);
            return;
        }
        if let Some(cell) = self.cell.take() {
            let OwnedEventCell { decoded, stamp: _ } = unbox(cell);
            drop(decoded);
        }
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.payment,
            ManuallyDrop::new(None),
        )));
        let route = std::mem::replace(
            &mut self.route,
            super::native_job_reply::AliasRoute::ordinary(),
        );
        route.finish(); // real graph/outerBox/Scope/fees/helper already ended
    }
}

#[cfg(test)]
mod owned_event_physical_tests {
    use super::*;
    use bytes::native_funding::AllocationOwner;
    use prisena_format_plugin_contract::{
        grpc_wire::{JobEvent, JobReference, JobSnapshot, job_event},
        native_job_event_decode,
    };
    use prost::Message;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct ObservedPayment(Arc<AtomicUsize>);
    // Finite physical-order component oracle only, not an application original.
    unsafe impl AllocationOwner for ObservedPayment {
        fn destroy(self: Box<Self>) {
            let ObservedPayment(drops) = unbox(self);
            assert!(
                super::super::retirement::tests::both_freed(),
                "actual outer envelope Box and DTO snapshot Box free before either source fee"
            );
            drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn payment(drops: &Arc<AtomicUsize>) -> Charge {
        unsafe { Charge::from_prepaid_owner(Box::new(ObservedPayment(drops.clone()))) }
    }
    #[test]
    fn unique_native_dto_stays_in_watch_borrow_and_actual_boxes_free_before_source_credit() {
        let wire = JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(JobSnapshot {
                job: Some(JobReference {
                    job_id: Some("job-actual".into()),
                }),
                ..Default::default()
            }))),
        }
        .encode_to_vec();
        let drops = Arc::new(AtomicUsize::new(0));
        let decoded = native_job_event_decode::decode_with_payment(
            native_job_event_decode::preflight(&wire).unwrap(),
            |_| Ok(payment(&drops)),
        )
        .unwrap();
        let snapshot = match decoded.event().event.as_ref().unwrap() {
            job_event::Event::Snapshot(snapshot) => &**snapshot as *const JobSnapshot as usize,
            _ => panic!("snapshot fixture"),
        };
        let owner = NativeOwnedEvent::new(
            decoded,
            payment(&drops),
            super::super::native_job_reply::AliasRoute::ordinary(),
            NativeSnapshotStamp::component_test(),
        );
        let envelope = owner
            .cell
            .as_ref()
            .map(|cell| &**cell as *const OwnedEventCell as usize)
            .unwrap();
        let serial = super::super::retirement::tests::watch_two(envelope, snapshot);
        let (sender, receiver) = tokio::sync::watch::channel(Some(owner));
        {
            let borrow = receiver.borrow();
            let Some(job_event::Event::Snapshot(snapshot)) =
                borrow.as_ref().unwrap().event().event.as_ref()
            else {
                panic!("same owned DTO remains borrowed")
            };
            assert_eq!(
                snapshot.job.as_ref().and_then(|job| job.job_id.as_deref()),
                Some("job-actual")
            );
            assert_eq!(drops.load(Ordering::SeqCst), 0);
        }
        let old = sender.send_replace(None);
        drop(sender);
        drop(receiver);
        assert_eq!(
            drops.load(Ordering::SeqCst),
            0,
            "send_replace returns SAME owner and cannot prematurely pay it back"
        );
        drop(old);
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        super::super::retirement::tests::clear_two();
        drop(serial);
    }
}

/// Source operation AND exact fixed actual transport quantities. This is a pure
/// Host facade; it grants no Scope/native qualification or currency and keeps
/// the Core independent of a transport dependency.
pub fn matches_native_job_event_transport_source_request(
    source: bytes::native_funding::SourceAllocationRequest<'_>,
) -> bool {
    use bytes::native_funding::{IpcCharge, SourceOperation as Op};
    use tonic::transport::{
        channel::NativeConnectionOrigin,
        server::{
            native_raw_body_encoder_requested_layouts, native_raw_body_send_frame_requested_layouts,
        },
    };
    let request = source.request();
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    if request.ipc != IpcCharge::Control {
        return false;
    }
    match source.operation() {
        Op::TokioNativeParker => {
            super::native_job_reply::matches_wait_parker(source) || {
                #[cfg(feature = "hdfs-reader-test-barriers")]
                {
                    super::native_metadata_cleanup::matches(source)
                }
                #[cfg(not(feature = "hdfs-reader-test-barriers"))]
                {
                    false
                }
            }
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        Op::HostMetadataLifecycleCleanup => super::native_metadata_cleanup::matches(source),
        Op::TokioOneshot => {
            super::native_job_reply::matches_native_job_reply_source_request(source)
        }
        Op::H2RecvEvent => same(&NativeConnectionOrigin::recv_event_current_requested_layouts()),
        Op::H2DecoderPartial => {
            same(&NativeConnectionOrigin::decoder_partial_current_requested_layouts())
        }
        Op::H2SendFrame => same(&native_raw_body_send_frame_requested_layouts()),
        Op::H2EncoderData => same(&native_raw_body_encoder_requested_layouts()[..1]),
        Op::H2EncoderContinuation => same(&native_raw_body_encoder_requested_layouts()[1..]),
        _ => false,
    }
}

#[cfg(test)]
mod source_issue_phase_tests {
    use super::*;
    use bytes::native_funding::AllocationOwner;
    use prisena_format_plugin_contract::{
        native_job_event_prelude::{Kind, RawClass, RawPrefix},
        reader_pregrant,
    };
    use sha2::{Digest, Sha256};
    struct TestFee;
    // Pure record-state test only. This is not an actual application original,
    // financial acceptance, source qualification or a production payer.
    unsafe impl AllocationOwner for TestFee {
        fn destroy(self: Box<Self>) {
            let _retired_fee = unbox(self);
        }
    }
    #[test]
    fn actual_record_waits_for_observer_then_source_issues_and_reader_claims_once() {
        let fee = unsafe { Charge::from_prepaid_owner(Box::new(TestFee)) };
        let record = NativeJobEventRecord(Some(Box::new(RecordCell {
            frame: std::array::from_fn(|_| AtomicU8::new(0)),
            status: AtomicU8::new(EMPTY),
            next_sequence: AtomicU64::new(1),
            actual_stream: std::sync::atomic::AtomicU32::new(0),
            payment: ManuallyDrop::new(fee),
        })));
        let mut metadata = [0; reader_pregrant::PREGRANT_FRAME_BYTES];
        reader_pregrant::PregrantFrame {
            kind: reader_pregrant::Kind::Metadata,
            ticket: [b'a'; 32],
            operation_pregrant: [7; 32],
            header_sha256: [8; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: 1,
        }
        .encode(&mut metadata)
        .unwrap();
        let mut frame = [0; FRAME_BYTES];
        let prelude = prisena_format_plugin_contract::native_job_event_prelude::Prelude {
            kind: Kind::Ack,
            metadata: &metadata,
            connection_epoch: 3,
            event_sequence: 1,
            channel_ordinal: 1,
            request: 1,
            absolute_deadline_ns: 9,
            body_bytes: 2,
            body_sha256: [5; 32],
            worker_epoch: "worker",
            source_reference: "source",
            job: None,
            source_correlation_epoch: 4,
        };
        prelude.encode(&mut frame).unwrap();
        let raw = RawPrefix {
            class: RawClass::Native,
            kind: Kind::Ack,
            channel_ordinal: 1,
            event_sequence: 1,
            body_bytes: 2,
            request: 1,
            job: None,
            prelude_sha256: Sha256::digest(frame).into(),
        };
        assert_eq!(record.expected_sequence().unwrap(), 1);
        assert!(!record.matches_raw(&raw));
        assert!(record.prepare(7).is_err());
        assert!(record.claim(7).is_err());
        // Real source/observer scheduling barrier: the same immutable record
        // remains empty while prefix staging is already waiting, then READY
        // is published by the unique observer before source preparation.
        let ready = std::sync::Barrier::new(2);
        let release = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let source = scope.spawn(|| {
                assert!(!record.matches_raw(&raw));
                ready.wait();
                release.wait();
                assert!(record.matches_raw(&raw));
                record.prepare(7).unwrap();
            });
            ready.wait();
            record.install(&frame, 1).unwrap();
            release.wait();
            source.join().unwrap();
        });
        assert!(record.source_is_current(7));
        assert!(!record.source_is_current(8));
        assert!(record.prepare(7).is_err());
        assert!(record.claim(8).is_err());
        assert!(record.source_is_current(7));
        assert_eq!(record.claim(7).unwrap(), [5; 32]);
        assert!(record.source_is_current(7));
        assert!(record.claim(7).is_err());
        record.completed().unwrap();
        assert!(!record.source_is_current(7));
        assert!(!record.matches_raw(&raw));
        assert!(record.prepare(7).is_err());
        assert_eq!(record.expected_sequence().unwrap(), 2);
    }
}
