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
/// Independently selected static descriptors. These numbers are NOT payment,
/// an input-defined expected producer, or a complete source qualification.
#[derive(Clone, Copy)]
pub struct NativeRetainedCurrentProfile {
    pub(super) digest: [u8; 32],
    pub(super) delegated_live_bytes: usize,
    pub(super) delegated_ipc_bytes: usize,
    pub(super) maximum_response_bytes: usize,
    /// Full separately inventoried caller/dispatch transient layout, including
    /// every old/native queue/control/growth overlap. It is not a measured
    /// price until the selected source/caller cohort is qualified.
    pub(super) native_bootstrap_layout: Layout,
}
pub trait NativeRetainedCurrentLoan: Send + 'static {
    fn poison_original(&self);
}
/// Actual Core implementation retains ONE preexisting source-free original and
/// actual retained Session binding. It cannot borrow Open/discovery/current of
/// another caller or turn a descriptor/echo into currency. No method defaults.
pub trait NativeRetainedCurrentFunding: Send + 'static {
    type Loan: NativeRetainedCurrentLoan;
    fn request(&self) -> NativeRetainedCurrentRequest<'_>;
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
