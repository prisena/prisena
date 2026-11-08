//! Source-neutral API draft for the actual source-free Host current caller.
//! No Source/profile qualification, original account, credit or Vec conversion.
use super::super::WorkerConnectionError;
use std::alloc::Layout;

pub struct NativeRetainedCurrentRequest<'a> {
    pub worker_epoch: &'a str,
    pub window: &'a str,
    pub operation: &'a str,
    pub session: &'a str,
    pub private_json: &'a [u8],
}
/// Source-owned immutable input borrowed from the same actual current funding.
/// No variant/identifier/profile descriptor can mint a payer or Source.
pub enum NativeRetainedCurrentInput<'a> {
    Projection(NativeRetainedCurrentRequest<'a>),
    FetchResult {
        common: NativeRetainedCurrentRequest<'a>,
        result: &'a prisena_format_plugin_contract::grpc_wire::ResultReference,
        evidence_chunk: Option<u32>,
    },
}
impl<'a> NativeRetainedCurrentInput<'a> {
    pub(super) fn common(&self) -> &NativeRetainedCurrentRequest<'a> {
        match self {
            Self::Projection(common) | Self::FetchResult { common, .. } => common,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CurrentOperation {
    Projection,
    FetchResult,
}
/// Independently selected static descriptors. These numbers are NOT payment,
/// an input-defined expected producer, or a complete source qualification.
#[derive(Clone, Copy)]
pub struct NativeRetainedCurrentProfile {
    pub(super) operation: CurrentOperation,
    pub(super) digest: [u8; 32],
    pub(super) delegated_live_bytes: usize,
    pub(super) delegated_ipc_bytes: usize,
    pub(super) maximum_response_bytes: usize,
}
pub trait NativeRetainedCurrentLoan: Send + 'static {
    fn poison_original(&self);
}
/// Actual outside keeper of ONE canonical original-paid source scope.
///
/// # Safety
/// A successful consuming retirement must first prove no source aliases/Weak
/// owners remain, physically free the canonical scope Arc and every covered
/// source/charge controller, then physically unbox its Bridge before consuming
/// the existing HostScope token. Counts are readiness, never a refund fact.
/// Unknown/panic retains the exact owning Box and its original debt.
pub unsafe trait NativeRetainedCurrentScopeKeeper: Send {
    fn try_retire(self: Box<Self>) -> Result<(), Box<dyn NativeRetainedCurrentScopeKeeper>>;
    fn poison_original(&self);
}
/// Paired actual source reference and its independently held concrete keeper.
/// Both are created and prepaid by the SAME original/future escrow; no new
/// account or second scope Arc/currency is constructed by this carrier.
pub struct NativeRetainedCurrentSourceScope {
    pub scope: bytes::native_funding::ScopeRef,
    pub keeper: Box<dyn NativeRetainedCurrentScopeKeeper>,
}
/// Actual Core implementation retains ONE preexisting source-free original and
/// actual retained Session binding. It cannot borrow Open/discovery/current of
/// another caller or turn a descriptor/echo into currency. No method defaults.
pub trait NativeRetainedCurrentFunding: Send + 'static {
    type Loan: NativeRetainedCurrentLoan;
    /// Actual caller's additional future destination quantities. This static
    /// getter creates no current, payer, native owner or qualification. The
    /// complete Core factory checks the concrete actual caller's rows; an
    /// empty source cannot supply a missing production output family.
    fn visit_native_future_source_layouts(
        _kind: prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind,
        _maximum_response_bytes: usize,
        _visitor: impl FnMut(super::NativeRetainedHostSourceRow),
    ) -> Result<(), WorkerConnectionError> {
        Err(WorkerConnectionError::FailedPrecondition)
    }
    /// Construct ONE actual concrete source scope/keeper using this original's
    /// prepaid finite future escrow. Pay actual Arc/Bridge/controller layouts
    /// before construction. Refusal returns the exact existing physical token.
    fn prepare_source_scope(
        &self,
        physical: super::NativeRetainedCurrentHostScope<Self::Loan>,
    ) -> Result<
        NativeRetainedCurrentSourceScope,
        (
            WorkerConnectionError,
            super::NativeRetainedCurrentHostScope<Self::Loan>,
        ),
    >;
    /// Borrow ONLY the actual original-paid request URI. Absence keeps the
    /// native UI route closed; it is never reconstructed from command or IDs.
    fn native_response_uri(&self) -> Option<&str> {
        None
    }
    fn request(&self) -> NativeRetainedCurrentRequest<'_>;
    /// Default retains the existing projection producer. FetchResult callers
    /// own and price their exact ResultReference before providing this borrow.
    /// Same source-issued action must independently bind its real result Job,
    /// owner/session, complete reference and immutable current policy. Default
    /// cannot turn a readonly record into an original/current payer.
    fn check_result_reference(
        &self,
        _reference: &prisena_format_plugin_contract::grpc_wire::ResultReference,
    ) -> Result<(), WorkerConnectionError> {
        Err(WorkerConnectionError::FailedPrecondition)
    }
    fn retained_request(&self) -> NativeRetainedCurrentInput<'_> {
        NativeRetainedCurrentInput::Projection(self.request())
    }

    fn absolute_deadline_ns(&self) -> u64;
    fn expected_profile(&self) -> Option<NativeRetainedCurrentProfile>;
    fn check_current(&self) -> Result<(), WorkerConnectionError>;
    fn reserve_host(
        &self,
        requested: Layout,
        ipc_bytes: usize,
    ) -> Result<Self::Loan, WorkerConnectionError>;
    fn reserve_worker(
        &self,
        live_bytes: usize,
        ipc_bytes: usize,
    ) -> Result<Self::Loan, WorkerConnectionError>;
    /// Spend ONLY the bounded, genuinely prepaid SAME-original future escrow.
    /// It cannot revive checkpoint or start a fresh reservation after sealing.
    fn reserve_future_host(
        &self,
        requested: Layout,
        ipc_bytes: usize,
    ) -> Result<Self::Loan, WorkerConnectionError>;
    fn seal_new_reservations(&mut self);
    fn poison_original(&self);
}
