//! Actual original bootstrap-owned native Job event values. No wire label,
//! schema size, receipt or ACK can mint this opaque original or erase payment.
use crate::{HdfsBootstrapLoan, HdfsBootstrapScope, HdfsExecutionError, HdfsExecutionHandle};
use prisena_format_plugin_contract::{
    grpc_wire::{JobEvent, JobSnapshot, job_event},
    native_job_event_prelude as protocol,
    reader_pregrant::PregrantFrame,
};
use sha2::{Digest, Sha256};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeJobEventError {
    Original,
    Capacity,
    Allocation,
    EncodedLimit,
    Closed,
    Invariant,
}
struct State {
    escrow: Option<HdfsBootstrapScope>,
    original: HdfsExecutionHandle,
    metadata: PregrantFrame,
    frozen_metadata_sha256: [u8; 32],
    construction: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    closed: AtomicBool,
    next_sequence: AtomicU64,
    emission_started: AtomicBool,
}
// This real source bridge owns the same canonical State Arc, never a new
// account/carrier Arc. Each child backing has its own prior original loan.
struct EventDropFaultGuard {
    original: NativeJobEventOriginal,
}
impl Drop for EventDropFaultGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.original.state().original.poison_account();
        }
    }
}
struct SourceChargeOwner {
    original: ManuallyDrop<Option<NativeJobEventOriginal>>,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
#[allow(clippy::boxed_local)]
#[inline(never)]
fn unbox_source_owner<T>(value: Box<T>) -> T {
    *value
}
// SAFETY: selected fixed source constructors reserve before their real backing
// allocations. A consuming destroy physically frees this actual owner Box
// before returning its original loan. No destructor returns an outer Box fee.
unsafe impl bytes::native_funding::AllocationOwner for SourceChargeOwner {
    fn destroy(self: Box<Self>) {
        let _fault_guard = EventDropFaultGuard {
            original: self
                .original
                .as_ref()
                .expect("actual source original")
                .clone(),
        };
        let mut owner = unbox_source_owner(self);
        drop(unsafe { ManuallyDrop::take(&mut owner.original) });
        drop(unsafe { ManuallyDrop::take(&mut owner.loan) });
    }
}
fn selected_event_source_request(
    operation: Option<bytes::native_funding::SourceOperation>,
    request: bytes::native_funding::AllocationRequest<'_>,
) -> bool {
    use bytes::native_funding::{IpcCharge, SourceOperation as Op};
    use tonic::transport::server::{
        native_raw_body_encoder_requested_layouts, native_raw_body_send_frame_requested_layouts,
    };
    let same = |expected: &[bytes::native_funding::RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    match operation {
        None => {
            bytes::native_funding::matches_bytes_layouts(request.actual)
                && request.ipc
                    == IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {
                        layout_index: 0,
                        bytes: request.actual[0].layout.size(),
                    }])
        }
        Some(Op::H2RecvEvent) => {
            request.ipc == IpcCharge::Control
                && same(&tonic::transport::server::NativeConnectionOrigin::recv_event_current_requested_layouts())
        }
        Some(Op::H2SendFrame) => {
            request.ipc == IpcCharge::Control
                && same(&native_raw_body_send_frame_requested_layouts())
        }
        Some(Op::H2EncoderData) => {
            request.ipc == IpcCharge::Control
                && same(&native_raw_body_encoder_requested_layouts()[..1])
        }
        Some(Op::H2EncoderContinuation) => {
            request.ipc == IpcCharge::Control
                && same(&native_raw_body_encoder_requested_layouts()[1..])
        }
        _ => false,
    }
}
impl State {
    fn reserve_event_source(
        self: Arc<Self>,
        operation: Option<bytes::native_funding::SourceOperation>,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        use bytes::native_funding::Error;
        if !selected_event_source_request(operation, request) {
            return Err(Error::ScopeMismatch);
        }
        // The raw reader binds each incoming Cell to the Job's control
        // original. A completed result still admits its ACK through that
        // control lifetime and the already reserved event escrow.
        if operation == Some(bytes::native_funding::SourceOperation::H2RecvEvent)
            && (self.closed.load(Ordering::Acquire)
                || self.original.native_control_current().is_err())
        {
            return Err(Error::Refused);
        }
        let ipc = request.total_ipc_bytes()?;
        let bytes = request
            .actual
            .iter()
            .try_fold(Layout::new::<SourceChargeOwner>().size(), |a, item| {
                a.checked_add(item.layout.size())
            })
            .ok_or(Error::Capacity)?;
        if bytes == Layout::new::<SourceChargeOwner>().size() {
            return Err(Error::InvalidRequest);
        }
        // Monetary subtotal only: every independent requested size/alignment
        // remains checked against its source getter above. No invented padding
        // is charged as a physical allocation. Preserve the strongest actual
        // alignment in the escrow descriptor instead of erasing it to align1.
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<SourceChargeOwner>().align(), |a, item| {
                a.max(item.layout.align())
            });
        let layout = Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)?;
        let loan = self
            .escrow
            .as_ref()
            .ok_or(Error::UnknownOwnership)?
            .reserve(layout, ipc)
            .map_err(|_| Error::Refused)?;
        // All real charges, including this concrete owner Box, precede ctor.
        let owner = Box::new(SourceChargeOwner {
            original: ManuallyDrop::new(Some(NativeJobEventOriginal(Some(self)))),
            loan: ManuallyDrop::new(Some(loan)),
        });
        #[cfg(test)]
        tests::record_source_charge_owner(&*owner as *const SourceChargeOwner as usize);
        // SAFETY: SAME genuine prior bootstrap and selected fixed source above;
        // SourceChargeOwner consumes its Box before returning any original debt.
        Ok(unsafe { bytes::native_funding::Charge::from_prepaid_owner(owner) })
    }
}
// SAFETY: only a private Reading prejob constructor can create this State;
// lookup/nonce/account source identity are checked independently of requests.
// Each request then validates the actual fixed source operation and layouts,
// never authorizing a type/role/amount or remote label as original currency.
unsafe impl bytes::native_funding::AllocationScope for State {
    fn mark_source_fault(&self) -> Result<(), bytes::native_funding::Error> {
        // Same existing original only. No reserve, new account or ability to
        // substitute a caller-selected payer exists on this source callback.
        self.original.poison_account();
        Ok(())
    }

    fn reserve(
        &self,
        _: &[bytes::native_funding::RequestedLayout],
    ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        Err(bytes::native_funding::Error::UnknownOwnership)
    }
    fn reserve_request(
        self: Arc<Self>,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        self.reserve_event_source(None, request)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        request: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        self.reserve_event_source(Some(request.operation()), request.request())
    }
}

/// Same existing Job channel's native source producer. This opaque handle
/// carries no new root/account; only the private source setup can construct it.
pub struct NativeJobEventProducer {
    jobs: Arc<crate::job::JobRuntime>,
    channel: u64,
}
impl NativeJobEventProducer {
    pub(crate) fn new(jobs: Arc<crate::job::JobRuntime>, channel: u64) -> Self {
        Self { jobs, channel }
    }
    pub fn contains(&self, job: &str) -> Result<bool, NativeJobEventError> {
        self.jobs
            .native_event_original(self.channel, job)
            .map(|original| original.is_some())
    }
    pub fn snapshot(&self, job: &str) -> Result<NativeJobEventSnapshot, NativeJobEventError> {
        self.jobs.prepare_native_event_snapshot(self.channel, job)
    }
    /// Called only after the actual final event is committed by the source
    /// transport, not at JobRecord deletion/ACK/cancel notification alone.
    pub fn seal_producer(&self, job: &str) -> Result<(), NativeJobEventError> {
        let original = self
            .jobs
            .native_event_original(self.channel, job)?
            .ok_or(NativeJobEventError::Original)?;
        original.seal_producer();
        Ok(())
    }
}
/// No public constructor or account/Scope extraction. Clone retains this SAME
/// prior actual original; it creates no allocation, allowance or Source right.
pub struct NativeJobEventOriginal(Option<Arc<State>>);
impl Clone for NativeJobEventOriginal {
    fn clone(&self) -> Self {
        Self(Some(
            self.0.as_ref().expect("live native event original").clone(),
        ))
    }
}
impl NativeJobEventOriginal {
    fn state(&self) -> &State {
        self.0.as_deref().expect("live native event original")
    }
    pub(crate) fn new(
        escrow: HdfsBootstrapScope,
        metadata: PregrantFrame,
        frozen_metadata_sha256: [u8; 32],
        original: HdfsExecutionHandle,
    ) -> Result<(Self, NativeJobEventKeeper), HdfsExecutionError> {
        original.profile()?;
        if !escrow.belongs_to_original(&original) || !original.matches_event_pregrant(&metadata) {
            return Err(HdfsExecutionError::Authority);
        }
        // Exact canonical descriptor reproduction is independently checked against
        // the actual Node's original frozen SHA; no new nonce/JSON minting is used.
        {
            let scratch = Layout::new::<[u8; 144]>()
                .extend(Layout::new::<Sha256>())
                .map_err(|_| HdfsExecutionError::Capacity)?
                .0
                .pad_to_align();
            let _temporary = escrow.reserve(scratch, 144)?;
            let mut frozen = [0; 144];
            metadata
                .encode(&mut frozen)
                .map_err(|_| HdfsExecutionError::Authority)?;
            if <[u8; 32]>::from(Sha256::digest(frozen)) != frozen_metadata_sha256 {
                return Err(HdfsExecutionError::Authority);
            }
        }
        let layout = Self::actual_control_layout()?;
        let construction = escrow.reserve(layout, 0)?;
        let state = Arc::new(State {
            escrow: Some(escrow),
            original,
            metadata,
            frozen_metadata_sha256,
            construction: ManuallyDrop::new(Some(construction)),
            closed: AtomicBool::new(false),
            next_sequence: AtomicU64::new(1),
            emission_started: AtomicBool::new(false),
        });
        Ok((
            Self(Some(state.clone())),
            NativeJobEventKeeper { state: Some(state) },
        ))
    }
    /// Erase a clone of the SAME already original-paid canonical Arc. No new
    /// allocation/carrier/issuer is constructed. Its fixed source request
    /// validator remains mandatory; this is not complete Source qualification.
    pub fn native_scope(&self) -> bytes::native_funding::ScopeRef {
        // SAFETY: actual State ctor holds the same prior original control loan;
        // no Weak/raw route escapes this strong-only erasure.
        unsafe {
            bytes::native_funding::ScopeRef::from_prepaid_scope(
                self.0.as_ref().expect("canonical native original").clone(),
            )
        }
    }
    pub fn source_charge_owner_requested_layout() -> Layout {
        Layout::new::<SourceChargeOwner>()
    }
    pub fn actual_control_layout() -> Result<Layout, HdfsExecutionError> {
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .map(|(layout, _)| layout.pad_to_align())
            .map_err(|_| HdfsExecutionError::Capacity)
    }
    /// True producer settlement only. This is not JobRecord removal, an ACK,
    /// physical free or currency; actual aliases still retain their original.
    pub fn seal_producer(&self) {
        self.state().closed.store(true, Ordering::Release);
    }
    pub(crate) fn close_if_never_started(&self) {
        if !self.state().emission_started.load(Ordering::Acquire) {
            self.seal_producer();
        }
    }
    #[cfg(test)]
    pub(crate) fn source_owner_identity(&self) -> usize {
        Arc::as_ptr(self.0.as_ref().expect("actual event owner")) as usize
    }
    pub fn belongs_to(&self, original: &HdfsExecutionHandle) -> bool {
        self.state().original.is_same_original(original)
    }
    pub(crate) fn prepare_snapshot(
        &self,
        heap_bytes: usize,
        build: impl FnOnce() -> JobSnapshot,
    ) -> Result<NativeJobEventSnapshot, NativeJobEventError> {
        if self.state().closed.load(Ordering::Acquire) {
            return Err(NativeJobEventError::Closed);
        }
        if heap_bytes
            > protocol::MAX_BODY_BYTES
                + prisena_format_plugin_contract::MAX_OPERATION_DIAGNOSTIC_BYTES
        {
            return Err(NativeJobEventError::Capacity);
        }
        let bytes = Layout::new::<JobSnapshot>()
            .size()
            .checked_add(heap_bytes)
            .and_then(|n| n.checked_add(Layout::new::<NativeJobEventSnapshot>().size()))
            .and_then(|n| n.checked_add(Layout::new::<JobEvent>().size()))
            .ok_or(NativeJobEventError::Capacity)?;
        let layout = Layout::from_size_align(bytes, align_of::<JobSnapshot>())
            .map_err(|_| NativeJobEventError::Capacity)?;
        let loan = self
            .state()
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?
            .reserve(layout, 0)
            .map_err(|_| NativeJobEventError::Capacity)?;
        // The real read-only JobRecord preflight above precedes every actual String/
        // Vec clone and this exact single Box; no bounder clone creates another tree.
        let snapshot = Box::new(build());
        if snapshot.job.as_ref().and_then(|job| job.job_id.as_deref())
            != self.state().original.event_identity().ok().map(|id| id.job)
        {
            drop(snapshot);
            drop(loan);
            return Err(NativeJobEventError::Original);
        }
        if snapshot_heap_capacity(&snapshot) != Some(heap_bytes) {
            self.state().original.poison_account();
            std::mem::forget(snapshot);
            std::mem::forget(loan);
            return Err(NativeJobEventError::Invariant);
        }
        self.state().emission_started.store(true, Ordering::Release);
        Ok(NativeJobEventSnapshot {
            snapshot: Some(snapshot),
            loan: ManuallyDrop::new(Some(loan)),
            original: self.clone(),
        })
    }
}
/// Static native-source outcome; building it allocates no Status/String/Box.
/// Only a fixed authenticated producer chooses this classification.
pub enum NativeJobAckOutcome {
    Accepted {
        disposition: i32,
        revision: &'static str,
    },
    Rejected {
        code: i32,
        message: &'static str,
    },
}
/// Deep strings and the concrete ACK value are paid before their constructors.
/// No unowned JobAck can be extracted into an ordinary Prost encoder.
pub struct NativeJobEventAck {
    ack: Option<prisena_format_plugin_contract::grpc_wire::JobAck>,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    original: NativeJobEventOriginal,
}
impl NativeJobEventOriginal {
    pub fn prepare_ack(
        &self,
        request: u64,
        outcome: NativeJobAckOutcome,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        self.prepare_ack_checked(request, outcome, false)
    }
    pub(crate) fn prepare_completed_control_ack(
        &self,
        receipt: crate::job::native_controls::NativeControlReceipt,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        if !receipt.authorizes(self) || self.state().original.usage().fault {
            return Err(NativeJobEventError::Original);
        }
        let (request, outcome) = receipt.into_source_parts();
        self.prepare_ack_checked(request, outcome, true)
    }
    pub(crate) fn prepare_known_ended_ack(
        &self,
        receipt: &crate::job::request_registration::CompletedDiscard,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        use prisena_format_plugin_contract::grpc_wire::AckDisposition;
        if !receipt.authorizes_no_effect(self) || !self.known_request_original_ended()? {
            return Err(NativeJobEventError::Original);
        }
        self.prepare_ack_checked(
            receipt.request(),
            NativeJobAckOutcome::Accepted {
                disposition: AckDisposition::NotFound as i32,
                revision: "job",
            },
            true,
        )
    }
    fn prepare_ack_checked(
        &self,
        request: u64,
        outcome: NativeJobAckOutcome,
        known_ended: bool,
    ) -> Result<NativeJobEventAck, NativeJobEventError> {
        use prisena_format_plugin_contract::grpc_wire::{
            ControlAck, JobAck, JobReference, RejectedJobRequest, job_ack,
        };
        if request == 0 || self.state().closed.load(Ordering::Acquire) {
            return Err(NativeJobEventError::Closed);
        }
        let identity = self
            .state()
            .original
            .event_source_identity()
            .map_err(|_| NativeJobEventError::Original)?;
        if matches!(outcome, NativeJobAckOutcome::Accepted { .. })
            && (identity.job.is_none()
                || (!known_ended && self.state().original.check_current().is_err()))
        {
            return Err(NativeJobEventError::Original);
        }
        let text = match &outcome {
            NativeJobAckOutcome::Accepted { revision, .. } => *revision,
            NativeJobAckOutcome::Rejected { message, .. } => *message,
        };
        if text.len() > prisena_format_plugin_contract::MAX_OPERATION_DIAGNOSTIC_BYTES {
            return Err(NativeJobEventError::Capacity);
        }
        let heap = text
            .len()
            .checked_add(identity.job.map_or(0, str::len))
            .ok_or(NativeJobEventError::Capacity)?;
        let live = Layout::new::<NativeJobEventAck>()
            .size()
            .checked_add(Layout::new::<JobEvent>().size())
            .and_then(|n| n.checked_add(heap))
            .ok_or(NativeJobEventError::Capacity)?;
        let loan = self
            .state()
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?
            .reserve(
                Layout::from_size_align(live, align_of::<NativeJobEventAck>())
                    .map_err(|_| NativeJobEventError::Capacity)?,
                0,
            )
            .map_err(|_| NativeJobEventError::Capacity)?;
        // These are the first actual dynamic constructors for the typed ACK.
        let ack = JobAck {
            request,
            job: identity.job.map(|job| JobReference {
                job_id: Some(job.to_owned()),
            }),
            outcome: Some(match outcome {
                NativeJobAckOutcome::Accepted {
                    disposition,
                    revision,
                } => job_ack::Outcome::Accepted(ControlAck {
                    disposition,
                    state_revision: Some(revision.to_owned()),
                }),
                NativeJobAckOutcome::Rejected { code, message } => {
                    job_ack::Outcome::Rejected(RejectedJobRequest {
                        code,
                        message: message.to_owned(),
                    })
                }
            }),
        };
        self.state().emission_started.store(true, Ordering::Release);
        Ok(NativeJobEventAck {
            ack: Some(ack),
            loan: ManuallyDrop::new(Some(loan)),
            original: self.clone(),
        })
    }
}
impl NativeJobEventAck {
    pub fn into_encoded(mut self) -> Result<NativeJobEventFrame, NativeJobEventError> {
        let ack = self.ack.take().ok_or(NativeJobEventError::Invariant)?;
        let request = ack.request;
        let mut event = JobEvent {
            event: Some(job_event::Event::Ack(ack)),
        };
        let frame = encode_native_event(&self.original, &mut event, protocol::Kind::Ack, request)?;
        drop(event);
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.loan,
            ManuallyDrop::new(None),
        )));
        Ok(frame)
    }
}
impl Drop for NativeJobEventAck {
    fn drop(&mut self) {
        drop(self.ack.take());
        drop(unsafe { ManuallyDrop::take(&mut self.loan) });
    }
}
/// The SAME canonical original stays with every actual request DTO field,
/// including moved Job/Reader fields after admission. No ACK returns this loan.
pub(crate) struct NativeInputPayment {
    original: NativeJobEventOriginal,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
impl Drop for NativeInputPayment {
    fn drop(&mut self) {
        let _fault_guard = EventDropFaultGuard {
            original: self.original.clone(),
        };
        if std::thread::panicking() {
            self.original.state().original.poison_account();
            return; // retain the whole original loan through unknown children
        }
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.loan,
            ManuallyDrop::new(None),
        )));
    }
}
/// Strong-only alias of ONE actual DTO constructor invoice. Neither Arc/Weak
/// extraction nor a replacement loan is available. It is not an original,
/// Scope, account, allowlist or Source/reader qualification.
pub(crate) struct NativeRequestPayment(Option<Arc<NativeRequestInvoice>>);
struct NativeRequestInvoice {
    original: NativeJobEventOriginal,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    fault: AtomicBool,
}
impl Clone for NativeRequestPayment {
    fn clone(&self) -> Self {
        Self(Some(
            self.0.as_ref().expect("actual request invoice").clone(),
        ))
    }
}
impl NativeRequestPayment {
    pub(crate) fn requested_control_layout() -> Result<Layout, NativeJobEventError> {
        Self::actual_control_layout()
    }

    pub(crate) fn belongs_to(&self, actual: &NativeJobEventOriginal) -> bool {
        self.0
            .as_ref()
            .is_some_and(|invoice| invoice.original.is_same_original(actual))
    }
    fn actual_control_layout() -> Result<Layout, NativeJobEventError> {
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeRequestInvoice>())
            .map(|(layout, _)| layout.pad_to_align())
            .map_err(|_| NativeJobEventError::Capacity)
    }
    fn from_prepaid(original: NativeJobEventOriginal, loan: HdfsBootstrapLoan) -> Self {
        // This exact ArcInner was independently in the actual pre-constructor
        // source quote. No new canonical Scope or financial issuer is created.
        Self(Some(Arc::new(NativeRequestInvoice {
            original,
            loan: ManuallyDrop::new(Some(loan)),
            fault: AtomicBool::new(false),
        })))
    }
    #[cfg(test)]
    pub(crate) fn test_allocation_layout() -> Layout {
        Self::actual_control_layout().unwrap()
    }
    #[cfg(test)]
    pub(crate) fn test_allocation_address(&self) -> usize {
        let offset = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeRequestInvoice>())
            .unwrap()
            .1;
        Arc::as_ptr(self.0.as_ref().unwrap()) as usize - offset
    }
}
impl Drop for NativeRequestPayment {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Some(invoice) = self.0.as_ref()
        {
            invoice.fault.store(true, Ordering::Release);
            invoice.original.state().original.poison_account();
        }
        let Some(invoice) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        // Arc::into_inner physically frees this strong-only Arc shell BEFORE
        // the actual Storage fields or its real constructor loan can return.
        let NativeRequestInvoice {
            original,
            loan,
            fault,
        } = invoice;
        let _fault_guard = EventDropFaultGuard {
            original: original.clone(),
        };
        if fault.load(Ordering::Acquire) || std::thread::panicking() {
            original.state().original.poison_account();
            std::mem::forget(ManuallyDrop::into_inner(loan));
            drop(original);
            return;
        }
        drop(original);
        drop(ManuallyDrop::into_inner(loan));
    }
}
impl NativeJobEventOriginal {
    pub(crate) fn is_same_original(&self, other: &Self) -> bool {
        Arc::ptr_eq(
            self.0.as_ref().expect("canonical original"),
            other.0.as_ref().expect("canonical original"),
        )
    }
    pub(crate) fn has_actual_job(&self, job: &str) -> bool {
        self.state()
            .original
            .event_source_identity()
            .is_ok_and(|identity| identity.job == Some(job))
    }
    pub(crate) fn known_request_original_ended(&self) -> Result<bool, NativeJobEventError> {
        if self.state().closed.load(Ordering::Acquire) || self.state().original.usage().fault {
            return Err(NativeJobEventError::Invariant);
        }
        match self.state().original.native_control_current() {
            Ok(()) => Ok(false),
            Err(HdfsExecutionError::Authority | HdfsExecutionError::Deadline) => Ok(true),
            Err(_) => Err(NativeJobEventError::Invariant),
        }
    }
    pub(crate) fn check_request_current(&self) -> Result<(), NativeJobEventError> {
        if self.state().closed.load(Ordering::Acquire) {
            return Err(NativeJobEventError::Closed);
        }
        self.state()
            .original
            .native_control_current()
            .map_err(|_| NativeJobEventError::Closed)
    }
    pub(crate) fn raw_epoch_control_payer(
        &self,
    ) -> Result<(HdfsBootstrapScope, HdfsExecutionHandle), NativeJobEventError> {
        self.check_request_current()?;
        Ok((
            self.state()
                .escrow
                .as_ref()
                .ok_or(NativeJobEventError::Invariant)?
                .clone(),
            self.state().original.clone(),
        ))
    }
    pub(crate) fn normally_ended_without_fault(&self) -> bool {
        !self.state().original.usage().fault
            && matches!(
                self.state().original.check_current(),
                Err(HdfsExecutionError::Authority | HdfsExecutionError::Deadline)
            )
    }
    pub(crate) fn mark_original_fault(&self) {
        self.state().original.poison_account();
    }
    pub(crate) fn reserve_request_input(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<NativeInputPayment, NativeJobEventError> {
        self.check_request_current()?;
        let loan = self
            .state()
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?
            .reserve(layout, ipc)
            .map_err(|_| NativeJobEventError::Capacity)?;
        Ok(NativeInputPayment {
            original: self.clone(),
            loan: ManuallyDrop::new(Some(loan)),
        })
    }
    /// Fixed raw input calls only after its actual immutable body was paid from
    /// this original and its full header/body SHA, source and current context
    /// were matched. A wire tag/length cannot select this original or pay it.
    pub(crate) fn decode_request(
        &self,
        raw: &[u8],
    ) -> Result<
        prisena_format_plugin_contract::native_job_request_decode::DecodedRequest<
            NativeRequestPayment,
        >,
        NativeJobEventError,
    > {
        use prisena_format_plugin_contract::native_job_request_decode as decoder;
        let escrow = self
            .state()
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?;
        // Both explicit working objects are source-owned bounded arrays. Pay
        // validation before its first borrowed-view/counter constructor.
        let validation = escrow
            .reserve(decoder::validation_working_layout(), 0)
            .map_err(|_| NativeJobEventError::Capacity)?;
        let quote = decoder::preflight(raw).map_err(|_| NativeJobEventError::Original)?;
        let heap = quote
            .heap_layout()
            .map_err(|_| NativeJobEventError::Capacity)?;
        let working = decoder::construction_working_layout();
        let control = NativeRequestPayment::actual_control_layout()?;
        let bytes = heap
            .size()
            .checked_add(working.size())
            .and_then(|bytes| bytes.checked_add(control.size()))
            .ok_or(NativeJobEventError::Capacity)?;
        let layout = Layout::from_size_align(
            bytes,
            heap.align().max(working.align()).max(control.align()),
        )
        .map_err(|_| NativeJobEventError::Capacity)?;
        // Exact source constructor plan, not encoded length/schema allowance.
        // Refusal occurs before BuildWork, Box, String or Vec construction.
        let loan = escrow
            .reserve(layout, 0)
            .map_err(|_| NativeJobEventError::Capacity)?;
        let payment = NativeRequestPayment::from_prepaid(self.clone(), loan);
        let decoded = decoder::decode_with_payment(quote, |_| Ok(payment)).map_err(|_| {
            self.state().original.poison_account();
            NativeJobEventError::Invariant
        })?;
        drop(validation);
        Ok(decoded)
    }
}
/// Existing OpenImport sender's one outside keeper. No Account back-reference
/// points to it. Lost/unknown producer closure preserves WHOLE prior debt.
pub(crate) struct NativeJobEventKeeper {
    state: Option<Arc<State>>,
}
impl NativeJobEventKeeper {
    pub(crate) fn try_retire(&mut self) -> bool {
        let Some(state) = self.state.as_mut() else {
            return true;
        };
        if !state.closed.load(Ordering::Acquire) || Arc::get_mut(state).is_none() {
            return false;
        }
        let mut state =
            Arc::into_inner(self.state.take().unwrap()).expect("private unique event original");
        // Real Arc is physically free before enclosed state/escrow/control debt.
        let construction = ManuallyDrop::into_inner(std::mem::replace(
            &mut state.construction,
            ManuallyDrop::new(None),
        ));
        let escrow = state.escrow.take();
        drop(state);
        drop(construction);
        drop(escrow);
        true
    }
}
impl Drop for NativeJobEventKeeper {
    fn drop(&mut self) {
        if !self.try_retire() {
            if let Some(state) = &self.state {
                state.original.poison_account();
            }
            std::mem::forget(self.state.take());
        }
    }
}
/// Fully original-paid native snapshot, including its actual deep backing and
/// single outer Box. No naked JobSnapshot/Box/Vec ownership can be extracted.
pub struct NativeJobEventSnapshot {
    snapshot: Option<Box<JobSnapshot>>,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    original: NativeJobEventOriginal,
}
impl NativeJobEventSnapshot {
    pub fn snapshot(&self) -> &JobSnapshot {
        self.snapshot.as_deref().expect("live paid native snapshot")
    }

    /// Normalize the SAME paid snapshot before cache comparison; no clone or
    /// naked DTO escapes and the original full deep invoice remains retained.
    pub(crate) fn normalize_for_output(&mut self) -> Result<(), NativeJobEventError> {
        self.with_event(|_, event| {
            use prost::Message;
            if event.encoded_len() > protocol::MAX_BODY_BYTES
                && let Some(job_event::Event::Snapshot(snapshot)) = &mut event.event
                && let Some(failure) = &mut snapshot.failure
                && failure.diagnostic.take().is_some()
            {
                failure.detail_omitted = true;
            }
            if event.encoded_len() == 0 || event.encoded_len() > protocol::MAX_BODY_BYTES {
                return Err(NativeJobEventError::EncodedLimit);
            }
            Ok(())
        })
    }
    /// Encode by moving its actual Box into an inline borrowed operation and
    /// restoring it. Cache retains that SAME Box/deep children/loan; only the
    /// new encoded backing obtains a separate original-paid frame invoice.
    pub(crate) fn encode_retained(&mut self) -> Result<NativeJobEventFrame, NativeJobEventError> {
        self.with_event(|original, event| {
            encode_native_event(original, event, protocol::Kind::Snapshot, 0)
        })
    }
    fn with_event<R>(
        &mut self,
        run: impl FnOnce(&NativeJobEventOriginal, &mut JobEvent) -> Result<R, NativeJobEventError>,
    ) -> Result<R, NativeJobEventError> {
        let original = self.original.clone();
        let _fault = EventDropFaultGuard {
            original: original.clone(),
        };
        // prepare_snapshot already paid this exact inline JobEvent working
        // through the retained snapshot loan, before any event constructor.
        let snapshot = self.snapshot.take().ok_or(NativeJobEventError::Invariant)?;
        let mut event = JobEvent {
            event: Some(job_event::Event::Snapshot(snapshot)),
        };
        let result = run(&original, &mut event);
        let Some(job_event::Event::Snapshot(snapshot)) = event.event.take() else {
            return Err(NativeJobEventError::Invariant);
        };
        self.snapshot = Some(snapshot);
        drop(event);
        result
    }

    pub fn into_encoded(mut self) -> Result<NativeJobEventFrame, NativeJobEventError> {
        let snapshot = self.snapshot.take().ok_or(NativeJobEventError::Invariant)?;
        let mut event = JobEvent {
            event: Some(job_event::Event::Snapshot(snapshot)),
        };
        let frame = encode_native_event(&self.original, &mut event, protocol::Kind::Snapshot, 0)?;
        drop(event); // actual Box and deep children precede its one original loan
        drop(ManuallyDrop::into_inner(std::mem::replace(
            &mut self.loan,
            ManuallyDrop::new(None),
        )));
        Ok(frame)
    }
}

fn encode_native_event(
    original: &NativeJobEventOriginal,
    event: &mut JobEvent,
    kind: protocol::Kind,
    request: u64,
) -> Result<NativeJobEventFrame, NativeJobEventError> {
    use prost::Message;
    if event.encoded_len() > protocol::MAX_BODY_BYTES
        && let Some(job_event::Event::Snapshot(snapshot)) = &mut event.event
        && let Some(failure) = &mut snapshot.failure
        && failure.diagnostic.take().is_some()
    {
        failure.detail_omitted = true;
    }
    let body = event.encoded_len();
    if body == 0 || body > protocol::MAX_BODY_BYTES {
        return Err(NativeJobEventError::EncodedLimit);
    }
    let length = body
        .checked_add(protocol::RAW_PREFIX_BYTES + 5)
        .ok_or(NativeJobEventError::Capacity)?;
    let live = length
        .checked_add(Layout::new::<NativeJobEventFrame>().size())
        .and_then(|n| n.checked_add(Layout::new::<Sha256>().size()))
        .ok_or(NativeJobEventError::Capacity)?;
    let layout = Layout::from_size_align(live, align_of::<NativeJobEventFrame>())
        .map_err(|_| NativeJobEventError::Capacity)?;
    let loan = original
        .state()
        .escrow
        .as_ref()
        .ok_or(NativeJobEventError::Invariant)?
        .reserve(layout, length)
        .map_err(|_| NativeJobEventError::Capacity)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| NativeJobEventError::Allocation)?;
    if bytes.capacity() != length {
        return Err(NativeJobEventError::Allocation);
    }
    bytes.resize(length, 0);
    event
        .encode(&mut &mut bytes[protocol::RAW_PREFIX_BYTES + 5..])
        .map_err(|_| NativeJobEventError::Invariant)?;
    let sha = Sha256::digest(&bytes[protocol::RAW_PREFIX_BYTES + 5..]).into();
    Ok(NativeJobEventFrame {
        bytes: Some(bytes),
        loan: ManuallyDrop::new(Some(loan)),
        original: original.clone(),
        body_sha256: sha,
        channel_ordinal: 0,
        event_sequence: 0,
        kind,
        request,
        read_offset: 0,
    })
}
impl Drop for NativeJobEventSnapshot {
    fn drop(&mut self) {
        drop(self.snapshot.take());
        drop(unsafe { ManuallyDrop::take(&mut self.loan) });
    }
}
/// Frozen original-paid protobuf body with reserved structural-prefix extent.
/// Serial transport must assign/commit one prelude before any payload copy.
/// It is not yet a rawserver/body or h2 source qualifier.
pub struct NativeJobEventFrame {
    bytes: Option<Vec<u8>>,
    loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    original: NativeJobEventOriginal,
    body_sha256: [u8; 32],
    channel_ordinal: u64,
    event_sequence: u64,
    kind: protocol::Kind,
    request: u64,
    read_offset: usize,
}
impl NativeJobEventFrame {
    pub fn as_slice(&self) -> &[u8] {
        self.bytes.as_deref().expect("live native event frame")
    }
    pub fn original(&self) -> &NativeJobEventOriginal {
        &self.original
    }
    pub fn assign_channel_ordinal(
        &mut self,
        channel_ordinal: u64,
        connection_epoch: u64,
        prelude: &mut [u8; protocol::FRAME_BYTES],
    ) -> Result<(), NativeJobEventError> {
        if channel_ordinal == 0 || self.channel_ordinal != 0 {
            return Err(NativeJobEventError::Invariant);
        }
        let original = self.original.state();
        let sequence = original
            .next_sequence
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                n.checked_add(1).filter(|_| n != 0)
            })
            .map_err(|_| NativeJobEventError::Invariant)?;
        let bytes = self.bytes.as_mut().ok_or(NativeJobEventError::Invariant)?;
        let body = (bytes.len() - protocol::RAW_PREFIX_BYTES - 5) as u32;
        let scratch = Layout::new::<[u8; 144]>()
            .extend(Layout::new::<Sha256>())
            .and_then(|(layout, _)| layout.extend(Layout::new::<protocol::Prelude<'static>>()))
            .and_then(|(layout, _)| layout.extend(Layout::new::<protocol::RawPrefix<'static>>()))
            .map_err(|_| NativeJobEventError::Capacity)?
            .0
            .pad_to_align();
        let _scratch = original
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?
            .reserve(scratch, 144)
            .map_err(|_| NativeJobEventError::Capacity)?;
        let mut metadata = [0; 144];
        original
            .metadata
            .encode(&mut metadata)
            .map_err(|_| NativeJobEventError::Original)?;
        if <[u8; 32]>::from(Sha256::digest(metadata)) != original.frozen_metadata_sha256 {
            return Err(NativeJobEventError::Invariant);
        }
        let identity = original
            .original
            .event_source_identity()
            .map_err(|_| NativeJobEventError::Original)?;
        let frame = protocol::Prelude {
            kind: self.kind,
            metadata: &metadata,
            connection_epoch,
            event_sequence: sequence,
            channel_ordinal,
            request: self.request,
            absolute_deadline_ns: identity.deadline_ns,
            body_bytes: body,
            body_sha256: self.body_sha256,
            worker_epoch: identity.worker_epoch,
            source_reference: identity.source,
            job: identity.job,
            source_correlation_epoch: identity.source_epoch,
        };
        frame
            .encode(prelude)
            .map_err(|_| NativeJobEventError::Invariant)?;
        let prefix = protocol::RawPrefix {
            class: protocol::RawClass::Native,
            kind: self.kind,
            channel_ordinal,
            event_sequence: sequence,
            body_bytes: body,
            request: self.request,
            job: identity.job,
            prelude_sha256: Sha256::digest(*prelude).into(),
        };
        bytes[0] = 0;
        bytes[1..5].copy_from_slice(&((protocol::RAW_PREFIX_BYTES as u32) + body).to_be_bytes());
        prefix
            .encode(
                (&mut bytes[5..5 + protocol::RAW_PREFIX_BYTES])
                    .try_into()
                    .map_err(|_| NativeJobEventError::Invariant)?,
            )
            .map_err(|_| NativeJobEventError::Invariant)?;
        self.channel_ordinal = channel_ordinal;
        self.event_sequence = sequence;
        Ok(())
    }
}
struct NativeServerFrameOwner {
    frame: Option<NativeJobEventFrame>,
    scope: Option<bytes::native_funding::ScopeRef>,
    box_loan: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
impl bytes::Buf for NativeServerFrameOwner {
    fn remaining(&self) -> usize {
        bytes::Buf::remaining(self.frame.as_ref().expect("live native frame"))
    }
    fn chunk(&self) -> &[u8] {
        bytes::Buf::chunk(self.frame.as_ref().expect("live native frame"))
    }
    fn advance(&mut self, count: usize) {
        bytes::Buf::advance(self.frame.as_mut().expect("live native frame"), count)
    }
}
// SAFETY: the fixed source constructor below pays the complete actual concrete
// Box before ctor. destroy consumes and unboxes that actual allocation first,
// then destroys its raw Vec/source aliases, and finally returns its Box loan.
unsafe impl tonic::transport::server::NativeRawFrameOwner for NativeServerFrameOwner {
    fn native_scope(&self) -> &bytes::native_funding::ScopeRef {
        self.scope.as_ref().expect("same native source scope")
    }
    fn destroy(self: Box<Self>) {
        let _fault_guard = EventDropFaultGuard {
            original: self
                .frame
                .as_ref()
                .expect("actual raw frame")
                .original
                .clone(),
        };
        let mut owner = unbox_source_owner(self);
        #[cfg(test)]
        tests::after_real_frame_owner_unbox();
        drop(owner.frame.take());
        drop(owner.scope.take());
        drop(unsafe { ManuallyDrop::take(&mut owner.box_loan) });
    }
}
impl NativeJobEventFrame {
    pub fn native_server_owner_requested_layout() -> Layout {
        Layout::new::<NativeServerFrameOwner>()
    }
    /// Carry this original-paid raw frame through the fixed nongeneric Tonic
    /// body data, never into Bytes::from_owner or a naked Vec.
    pub fn into_tonic_data(
        self,
    ) -> Result<tonic::transport::server::NativeRawBodyData, NativeJobEventError> {
        if self.channel_ordinal == 0 {
            return Err(NativeJobEventError::Invariant);
        }
        let scope = self.original.native_scope();
        let loan = self
            .original
            .state()
            .escrow
            .as_ref()
            .ok_or(NativeJobEventError::Invariant)?
            .reserve(Self::native_server_owner_requested_layout(), 0)
            .map_err(|_| NativeJobEventError::Capacity)?;
        let owner = Box::new(NativeServerFrameOwner {
            frame: Some(self),
            scope: Some(scope.clone()),
            box_loan: ManuallyDrop::new(Some(loan)),
        });
        #[cfg(test)]
        tests::record_frame_owner(&*owner as *const NativeServerFrameOwner as usize);
        // SAFETY: exact private owner Box/source original paid before ctor;
        // both references are clones of the same canonical source Arc.
        unsafe { tonic::transport::server::NativeRawBodyData::try_from_source_owned(owner, &scope) }
            .map_err(|data| {
                drop(data);
                NativeJobEventError::Invariant
            })
    }
}
impl bytes::Buf for NativeJobEventFrame {
    fn remaining(&self) -> usize {
        self.as_slice().len() - self.read_offset
    }
    fn chunk(&self) -> &[u8] {
        &self.as_slice()[self.read_offset..]
    }
    fn advance(&mut self, count: usize) {
        assert!(
            count <= self.as_slice().len() - self.read_offset,
            "native frame advance beyond owned bytes"
        );
        self.read_offset += count;
    }
}
impl Drop for NativeJobEventFrame {
    fn drop(&mut self) {
        drop(self.bytes.take());
        drop(unsafe { ManuallyDrop::take(&mut self.loan) });
    }
}
fn add(total: &mut usize, value: usize) -> Option<()> {
    *total = total.checked_add(value)?;
    Some(())
}
fn text(total: &mut usize, value: Option<&String>, capacity: bool) -> Option<()> {
    if let Some(value) = value {
        add(
            total,
            if capacity {
                value.capacity()
            } else {
                value.len()
            },
        )?;
    }
    Some(())
}
fn data(total: &mut usize, value: &Vec<u8>, capacity: bool) -> Option<()> {
    add(
        total,
        if capacity {
            value.capacity()
        } else {
            value.len()
        },
    )
}
/// Exact owned deep backing of the actual fixed native Snapshot message.
/// Every heap field here is String/Vec<u8>; nested messages are inline in the
/// generated source type. No encoded-length/RSS/type-name substitutes cost.
pub(crate) fn snapshot_heap(snapshot: &JobSnapshot, capacity: bool) -> Option<usize> {
    let mut total = 0;
    if let Some(job) = &snapshot.job {
        text(&mut total, job.job_id.as_ref(), capacity)?;
    }
    if let Some(progress) = &snapshot.progress {
        for value in [
            &progress.phase,
            &progress.completed,
            &progress.total,
            &progress.current_table,
            &progress.current_format,
        ] {
            text(&mut total, value.as_ref(), capacity)?;
        }
    }
    if let Some(failure) = &snapshot.failure {
        text(&mut total, failure.code.as_ref(), capacity)?;
        text(&mut total, failure.subject.as_ref(), capacity)?;
        if let Some(diagnostic) = &failure.diagnostic {
            add(
                &mut total,
                if capacity {
                    diagnostic.message.capacity()
                } else {
                    diagnostic.message.len()
                },
            )?;
        }
    }
    if let Some(result) = &snapshot.result {
        if result.call_policy.is_some() {
            return None;
        }
        if let Some(context) = &result.context {
            text(&mut total, context.worker_epoch.as_ref(), capacity)?;
        }
        if let Some(job) = &result.job {
            text(&mut total, job.job_id.as_ref(), capacity)?;
        }
        text(&mut total, result.result_id.as_ref(), capacity)?;
        data(&mut total, &result.object_sha256, capacity)?;
        if let Some(session) = &result.published_session {
            text(&mut total, session.session_id.as_ref(), capacity)?;
        }
        for value in [
            &result.query_run_envelope_json,
            &result.generation_result_envelope_json,
        ]
        .into_iter()
        .flatten()
        {
            data(&mut total, value, capacity)?;
        }
        if let Some(evidence) = &result.evidence_segment {
            data(&mut total, &evidence.segment_sha256, capacity)?;
        }
    }
    if let Some(credentials) = &snapshot.credential_request {
        if let Some(job) = &credentials.job {
            text(&mut total, job.job_id.as_ref(), capacity)?;
        }
        for value in [
            &credentials.readiness_nonce,
            &credentials.source_reference,
            &credentials.connection_revision,
        ] {
            text(&mut total, value.as_ref(), capacity)?;
        }
    }
    if let Some(ready) = &snapshot.reader_readiness {
        if let Some(job) = &ready.job {
            text(&mut total, job.job_id.as_ref(), capacity)?;
        }
        for value in [
            &ready.source_reference,
            &ready.connection_revision,
            &ready.worker_epoch,
        ] {
            text(&mut total, value.as_ref(), capacity)?;
        }
        for value in [
            &ready.readiness_nonce,
            &ready.source_readiness,
            &ready.witness_fingerprint,
            &ready.metadata_profile_digest,
        ] {
            data(&mut total, value, capacity)?;
        }
        if let Some(requirements) = &ready.requirements {
            data(&mut total, &requirements.execution_profile_digest, capacity)?;
        }
    }
    for value in [
        &snapshot.job_policy_revision,
        &snapshot.admission_policy_revision,
    ] {
        text(&mut total, value.as_ref(), capacity)?;
    }
    Some(total)
}
fn snapshot_heap_capacity(snapshot: &JobSnapshot) -> Option<usize> {
    snapshot_heap(snapshot, true)
}

/// Actual private constructors of this SAME original's event path. No value,
/// canonical Arc, financial token, source or owner is constructed by this data.
pub(crate) fn native_event_source_layouts() -> Result<[Layout; 8], HdfsExecutionError> {
    let scratch = Layout::new::<[u8; 144]>()
        .extend(Layout::new::<Sha256>())
        .and_then(|(l, _)| l.extend(Layout::new::<protocol::Prelude<'static>>()))
        .and_then(|(l, _)| l.extend(Layout::new::<protocol::RawPrefix<'static>>()))
        .map_err(|_| HdfsExecutionError::Capacity)?
        .0
        .pad_to_align();
    let initial = Layout::new::<[u8; 144]>()
        .extend(Layout::new::<Sha256>())
        .map_err(|_| HdfsExecutionError::Capacity)?
        .0
        .pad_to_align();
    Ok([
        NativeJobEventOriginal::actual_control_layout()?,
        Layout::new::<SourceChargeOwner>(),
        Layout::new::<NativeJobEventSnapshot>(),
        Layout::new::<NativeJobEventAck>(),
        Layout::new::<NativeJobEventFrame>(),
        NativeJobEventFrame::native_server_owner_requested_layout(),
        scratch,
        initial,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_execution::{
        HdfsExecutionOwner,
        tests::{info, profile},
    };
    use prisena_format_plugin_contract::{
        grpc_wire::{JobReference, JobState, ResultDisposition},
        reader_pregrant,
    };
    use std::sync::atomic::AtomicUsize;
    std::thread_local! {
        static SOURCE_OWNER_PTR:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static FRAME_OWNER_PTR:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static EXPECT_CREDIT:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static CREDIT_SEEN:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static PANIC_AFTER_FRAME_FREE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    }
    pub(super) fn record_source_charge_owner(pointer: usize) {
        SOURCE_OWNER_PTR.with(|value| value.set(pointer));
    }
    pub(super) fn record_frame_owner(pointer: usize) {
        FRAME_OWNER_PTR.with(|value| value.set(pointer));
    }
    pub(super) fn after_real_frame_owner_unbox() {
        if PANIC_AFTER_FRAME_FREE.with(|value| value.replace(false)) {
            panic!("injected source child destructor failure after actual outer free");
        }
    }
    fn observe_actual_credit(bytes: usize, _: usize) {
        if EXPECT_CREDIT.with(|expected| expected.get()) == bytes {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "same source owner Box/backing System.free precede the original subloan credit"
            );
            CREDIT_SEEN.with(|seen| seen.set(seen.get() + 1));
        }
    }
    struct CreditWatch;
    impl Drop for CreditWatch {
        fn drop(&mut self) {
            crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        }
    }
    fn original() -> (
        HdfsExecutionOwner,
        HdfsExecutionHandle,
        NativeJobEventOriginal,
        NativeJobEventKeeper,
    ) {
        let source = info();
        let owner = HdfsExecutionOwner::import_prejob_original_open(
            profile(),
            &source,
            tokio_util::sync::CancellationToken::new(),
            tokio_util::sync::CancellationToken::new(),
        )
        .unwrap();
        let handle = owner.handle();
        let scope = handle.bootstrap_scope().unwrap();
        let frame = PregrantFrame {
            kind: reader_pregrant::Kind::Metadata,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: source.pregrant_nonce,
            header_sha256: [7; 32],
            whole_input_bytes: 4096,
            dispatch_ordinal: 1,
        };
        let mut frozen = [0; 144];
        frame.encode(&mut frozen).unwrap();
        let (reference, keeper) = NativeJobEventOriginal::new(
            scope,
            frame,
            Sha256::digest(frozen).into(),
            handle.clone(),
        )
        .unwrap();
        owner.bind_actual_job("job-native").unwrap();
        (owner, handle, reference, keeper)
    }
    fn snapshot() -> JobSnapshot {
        JobSnapshot {
            job: Some(JobReference {
                job_id: Some("job-native".into()),
            }),
            state: JobState::Canceled as i32,
            result_disposition: ResultDisposition::Unspecified as i32,
            job_policy_revision: Some("policy".into()),
            admission_policy_revision: Some("admission".into()),
            ..Default::default()
        }
    }
    #[test]
    fn native_static_ack_is_paid_before_strings_and_retains_raw_original_through_buf_drain() {
        use bytes::Buf;
        use prost::Message;
        let (_owner, handle, reference, mut keeper) = original();
        let ack = reference
            .prepare_ack(
                7,
                NativeJobAckOutcome::Rejected {
                    code: 14,
                    message: "native source is unavailable",
                },
            )
            .unwrap();
        let mut frame = ack.into_encoded().unwrap();
        let mut prelude = [0; protocol::FRAME_BYTES];
        frame.assign_channel_ordinal(1, 1, &mut prelude).unwrap();
        let descriptor = protocol::Prelude::decode(&prelude).unwrap();
        assert_eq!(descriptor.kind, protocol::Kind::Ack);
        assert_eq!(descriptor.request, 7);
        let decoded = prisena_format_plugin_contract::grpc_wire::JobEvent::decode(
            &frame.as_slice()[5 + protocol::RAW_PREFIX_BYTES..],
        )
        .unwrap();
        let Some(job_event::Event::Ack(ack)) = decoded.event else {
            panic!("actual ACK wire")
        };
        assert_eq!(ack.request, 7);
        assert!(matches!(
            ack.outcome,
            Some(prisena_format_plugin_contract::grpc_wire::job_ack::Outcome::Rejected(_))
        ));
        reference.seal_producer();
        drop(reference);
        let length = frame.remaining();
        frame.advance(length);
        assert_eq!(frame.remaining(), 0);
        assert!(
            !keeper.try_retire(),
            "Buf EOF is not original/physical retirement"
        );
        drop(frame);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_fixed_tonic_data_scope_rejects_unknown_and_wrong_operations_and_eof_keeps_original() {
        use bytes::Buf;
        use bytes::native_funding::{
            AllocationRequest, IpcCharge, RequestedLayout, Role, SourceAllocationRequest,
            SourceOperation,
        };
        let (_owner, handle, reference, mut keeper) = original();
        let scope = reference.native_scope();
        let unknown = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<[u8; 3]>(),
        }];
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &unknown,
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        let actual = tonic::transport::server::native_raw_body_send_frame_requested_layouts();
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control
                })
                .is_err(),
            "fixed send family needs actual typed source witness"
        );
        assert!(
            scope
                .reserve_source_request(unsafe {
                    SourceAllocationRequest::from_source(
                        SourceOperation::H2PingWake,
                        AllocationRequest {
                            actual: &actual,
                            ipc: IpcCharge::Control,
                        },
                    )
                })
                .is_err()
        );
        let correct = scope
            .reserve_source_request(unsafe {
                SourceAllocationRequest::from_source(
                    SourceOperation::H2SendFrame,
                    AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Control,
                    },
                )
            })
            .unwrap();
        drop(correct);
        let ack = reference
            .prepare_ack(
                11,
                NativeJobAckOutcome::Rejected {
                    code: 14,
                    message: "native source unavailable",
                },
            )
            .unwrap();
        let mut frame = ack.into_encoded().unwrap();
        let mut prelude = [0; protocol::FRAME_BYTES];
        frame.assign_channel_ordinal(1, 1, &mut prelude).unwrap();
        let mut data = frame
            .into_tonic_data()
            .unwrap_or_else(|_| panic!("actual fixed body owner before ctor"));
        assert!(data.native_scope().unwrap().is_same_scope(&scope));
        reference.seal_producer();
        drop(reference);
        drop(scope);
        let remaining = data.remaining();
        data.advance(remaining);
        assert!(
            !keeper.try_retire(),
            "actual fixed Data remains a strong native alias at EOF"
        );
        drop(data);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert_eq!(handle.usage().bootstrap_ipc_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_bridge_box_and_bytes_backing_system_free_precede_same_prior_credit() {
        use bytes::native_funding::{AllocationRequest, IpcCharge, IpcSubshare};
        let (_owner, handle, reference, mut keeper) = original();
        let scope = reference.native_scope();
        let shares = [IpcSubshare {
            layout_index: 0,
            bytes: 32,
        }];
        let buffer = bytes::BytesMut::try_with_native_capacity_request(
            32,
            &scope,
            IpcCharge::Subshares(&shares),
        )
        .unwrap();
        let layouts = buffer.native_requested_layouts().unwrap();
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &layouts,
                    ipc: IpcCharge::Control
                })
                .is_err(),
            "native transport backing cannot be free IPC"
        );
        let wrong = [IpcSubshare {
            layout_index: 1,
            bytes: 1,
        }];
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &layouts,
                    ipc: IpcCharge::Subshares(&wrong)
                })
                .is_err()
        );
        let bridge = SOURCE_OWNER_PTR.with(|value| value.get());
        assert_ne!(bridge, 0);
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(
            bridge,
            buffer.as_ptr() as usize,
        );
        EXPECT_CREDIT.with(|expected| {
            expected.set(
                layouts.iter().map(|item| item.layout.size()).sum::<usize>()
                    + Layout::new::<SourceChargeOwner>().size(),
            )
        });
        CREDIT_SEEN.with(|seen| seen.set(0));
        crate::hdfs_bootstrap::set_subloan_credit_observer(Some(observe_actual_credit));
        let _credit = CreditWatch;
        drop(buffer);
        assert_eq!(CREDIT_SEEN.with(|seen| seen.get()), 1);
        crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        reference.seal_producer();
        drop(reference);
        drop(scope);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_frame_owner_box_and_raw_vec_system_free_precede_box_loan_credit() {
        let (_owner, handle, reference, mut keeper) = original();
        let mut frame = reference
            .prepare_ack(
                17,
                NativeJobAckOutcome::Rejected {
                    code: 14,
                    message: "native source unavailable",
                },
            )
            .unwrap()
            .into_encoded()
            .unwrap();
        let mut prelude = [0; protocol::FRAME_BYTES];
        frame.assign_channel_ordinal(1, 1, &mut prelude).unwrap();
        let raw = frame.as_slice().as_ptr() as usize;
        let data = frame
            .into_tonic_data()
            .unwrap_or_else(|_| panic!("actual source owner"));
        let boxed = FRAME_OWNER_PTR.with(|value| value.get());
        assert_ne!(boxed, 0);
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(boxed, raw);
        EXPECT_CREDIT.with(|expected| expected.set(Layout::new::<NativeServerFrameOwner>().size()));
        CREDIT_SEEN.with(|seen| seen.set(0));
        crate::hdfs_bootstrap::set_subloan_credit_observer(Some(observe_actual_credit));
        let _credit = CreditWatch;
        drop(data);
        assert_eq!(CREDIT_SEEN.with(|seen| seen.get()), 1);
        crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        reference.seal_producer();
        drop(reference);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert_eq!(handle.usage().bootstrap_ipc_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_frame_child_unwind_after_outer_free_faults_same_account_and_holds_whole_prior_debt() {
        let (_owner, handle, reference, keeper) = original();
        let mut frame = reference
            .prepare_ack(
                19,
                NativeJobAckOutcome::Rejected {
                    code: 14,
                    message: "native source unavailable",
                },
            )
            .unwrap()
            .into_encoded()
            .unwrap();
        let mut prelude = [0; protocol::FRAME_BYTES];
        frame.assign_channel_ordinal(1, 1, &mut prelude).unwrap();
        let raw = frame.as_slice().as_ptr() as usize;
        let data = frame
            .into_tonic_data()
            .unwrap_or_else(|_| panic!("actual source owner"));
        let boxed = FRAME_OWNER_PTR.with(|value| value.get());
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(boxed, raw);
        PANIC_AFTER_FRAME_FREE.with(|value| value.set(true));
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(data)));
        assert!(panic.is_err());
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "actual outer Box and raw Vec were freed; this is not clean original settlement"
        );
        assert!(handle.usage().fault);
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            profile().bootstrap.live_bytes
        );
        assert_eq!(
            handle.usage().bootstrap_ipc_bytes,
            profile().bootstrap.ipc_bytes
        );
        drop(reference);
        drop(keeper); // unknown producer keeps canonical debt
    }
    #[test]
    fn actual_request_decoder_spends_prior_original_before_constructor_and_retains_late_dto() {
        use prisena_format_plugin_contract::grpc_wire::{JobReference, JobRequest, job_request};
        use prost::Message;
        let (owner, handle, reference, mut keeper) = original();
        let request = JobRequest {
            request: 1,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("job-native".into()),
            })),
        };
        let raw = request.encode_to_vec();
        // This finite caller isolates actual DTO construction/payment; raw wire
        // fixture storage is ordinary and does not qualify input transport.
        owner.burn();
        assert!(handle.check_current().is_err());
        let decoded = reference.decode_request(&raw).unwrap();
        assert_eq!(decoded.request(), &request);
        reference.seal_producer();
        drop(reference);
        assert!(
            !keeper.try_retire(),
            "real DTO payment retains the canonical original"
        );
        drop(decoded);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_prior_escrow_refuses_before_clone_and_box_and_foreign_identity_does_not_mint() {
        let (_owner, handle, reference, mut keeper) = original();
        let called = AtomicUsize::new(0);
        let before = handle.usage();
        assert!(matches!(
            reference.prepare_snapshot(
                protocol::MAX_BODY_BYTES
                    + prisena_format_plugin_contract::MAX_OPERATION_DIAGNOSTIC_BYTES
                    + 1,
                || {
                    called.fetch_add(1, Ordering::SeqCst);
                    snapshot()
                }
            ),
            Err(NativeJobEventError::Capacity)
        ));
        assert!(matches!(
            reference.prepare_snapshot(profile().bootstrap.live_bytes - 1, || {
                called.fetch_add(1, Ordering::SeqCst);
                snapshot()
            }),
            Err(NativeJobEventError::Capacity)
        ));
        assert_eq!(called.load(Ordering::SeqCst), 0);
        assert_eq!(handle.usage(), before);
        reference.seal_producer();
        drop(reference);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_snapshot_clone_and_encoded_owner_keep_same_prior_money_until_last_alias_and_keeper() {
        let (owner, handle, reference, mut keeper) = original();
        let canonical = snapshot();
        let heap = snapshot_heap(&canonical, false).unwrap();
        owner.burn();
        assert!(handle.check_current().is_err()); // no canceled-account new borrowing
        let snapshot = reference
            .prepare_snapshot(heap, || canonical.clone())
            .unwrap();
        assert_eq!(
            snapshot.snapshot().job.as_ref().unwrap().job_id.as_deref(),
            Some("job-native")
        );
        let mut frame = snapshot.into_encoded().unwrap();
        let actual_escrow_probe = reference
            .state()
            .escrow
            .as_ref()
            .unwrap()
            .reserve(Layout::new::<u8>(), 0)
            .expect("actual DTO-to-frame ownership transfer returns its loan exactly once");
        drop(actual_escrow_probe);
        let mut prelude = [0; protocol::FRAME_BYTES];
        frame.assign_channel_ordinal(3, 1, &mut prelude).unwrap();
        let read = protocol::Prelude::decode(&prelude).unwrap();
        let prefix =
            protocol::RawPrefix::decode(&frame.as_slice()[5..5 + protocol::RAW_PREFIX_BYTES])
                .unwrap();
        assert!(read.matches_raw(&prefix, &prelude));
        assert_eq!(read.job, Some("job-native"));
        assert!(frame.assign_channel_ordinal(4, 1, &mut prelude).is_err());
        reference.seal_producer();
        drop(reference);
        assert!(
            !keeper.try_retire(),
            "real raw frame's actual native owner is still an alias"
        );
        assert!(handle.usage().bootstrap_values_bytes > 0);
        drop(frame);
        assert!(keeper.try_retire());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert_eq!(handle.usage().bootstrap_ipc_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_dto_invoice_cross_thread_last_alias_frees_arc_before_original_credit() {
        use prisena_format_plugin_contract::grpc_wire::{JobReference, JobRequest, job_request};
        use prost::Message;
        let (_owner, handle, reference, mut keeper) = original();
        let raw = JobRequest {
            request: 1,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("invoice-job".into()),
            })),
        }
        .encode_to_vec();
        let scope = reference.state().escrow.as_ref().unwrap().clone();
        let parent = handle.usage().bootstrap_values_bytes;
        let before = scope.observed_source_subloans().0;
        let decoded = reference.decode_request(&raw).unwrap();
        // SAFETY: the SAME original invoice follows the whole moved real DTO
        // through the actual receiving thread and survives its final value Drop.
        let (request, payment) = unsafe { decoded.into_source_parts() };
        let after = scope.observed_source_subloans().0;
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            parent,
            "whole prior escrow remains reserved independently"
        );
        assert!(after > before);
        let address = payment.test_allocation_address();
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        let other = payment.clone();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::sync_channel(0);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
        std::thread::scope(|thread_scope| {
            let source_scope = &scope;
            thread_scope.spawn(move || {
                proceed_rx
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap();
                assert_eq!(
                    source_scope.observed_source_subloans().0,
                    after,
                    "earlier alias cannot return DTO invoice"
                );
                drop(request);
                EXPECT_CREDIT.with(|n| n.set(after - before));
                CREDIT_SEEN.with(|n| n.set(0));
                crate::hdfs_bootstrap::set_subloan_credit_observer(Some(observe_actual_credit));
                let _credit = CreditWatch;
                drop(other);
                assert_eq!(CREDIT_SEEN.with(|n| n.get()), 1);
                done_tx.send(()).unwrap();
            });
            drop(payment);
            proceed_tx.send(()).unwrap();
            done_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
        });
        assert_eq!(scope.observed_source_subloans().0, before);
        assert_eq!(handle.usage().bootstrap_values_bytes, parent);
        drop(scope);
        reference.close_if_never_started();
        drop(reference);
        assert!(keeper.try_retire());
        assert!(!handle.usage().fault);
    }
    #[test]
    fn actual_dto_invoice_panicking_nonlast_alias_faults_and_retains_whole_original_debt() {
        use prisena_format_plugin_contract::grpc_wire::{JobReference, JobRequest, job_request};
        use prost::Message;
        let (_owner, handle, reference, keeper) = original();
        let raw = JobRequest {
            request: 1,
            body: Some(job_request::Body::Release(JobReference {
                job_id: Some("invoice-job".into()),
            })),
        }
        .encode_to_vec();
        let decoded = reference.decode_request(&raw).unwrap();
        // SAFETY: keep original payment to the actual DTO's final Drop.
        let (request, payment) = unsafe { decoded.into_source_parts() };
        let other = payment.clone();
        struct PanicAlias(Option<NativeRequestPayment>);
        impl Drop for PanicAlias {
            fn drop(&mut self) {
                drop(self.0.take());
            }
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _alias = PanicAlias(Some(other));
            panic!("actual invoice alias unwind");
        }));
        assert!(result.is_err());
        assert!(handle.usage().fault);
        let debt = handle.usage().bootstrap_values_bytes;
        drop(request);
        drop(payment);
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            debt,
            "last normal alias cannot return earlier faulted constructor invoice"
        );
        drop(reference);
        drop(keeper);
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            profile().bootstrap.live_bytes
        );
    }
    mod unit_task_source {
        include!("native_job_events/unit_task_tests.rs");
    }
}
