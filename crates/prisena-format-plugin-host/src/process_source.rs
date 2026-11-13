//! Before-spawn custody of the SAME persistent Worker base, not a new account.
use crate::{NativeConnectionControlWorkerLease, WorkerConnection, WorkerConnectionError};
use prisena_format_plugin_contract::worker_process_source::NativeWorkerProcessSourceGrant;

/// Borrowed actual source/launch facts. No physical connection identity exists
/// before spawn, so none is synthesized from these labels.
pub struct NativeWorkerProcessSourceContext<'a> {
    pub plugin_id: &'a str,
    pub provider_id: &'a str,
    pub process_epoch: &'a str,
    pub launch_nonce: &'a str,
    pub connection_epoch: u64,
}
/// Source-selected constructor. Static data-only implementations require no
/// per-Job bank, process, task, queue or additional factory Arc allocation.
pub trait NativeWorkerProcessSourceFactory: Send + Sync + 'static {
    fn selects(&self, plugin_id: &str) -> bool;
    fn prepare(
        &self,
        context: NativeWorkerProcessSourceContext<'_>,
    ) -> Result<Box<dyn NativeWorkerProcessSourceLease>, WorkerConnectionError>;
}
/// The SAME actual owned Worker lease moves PendingStart -> Bound and then
/// into the existing Host Registry's worker_lease slot. No extra lease/account.
///
/// # Safety
/// Actual aggregate persistent originals cover all three partitions, the Host
/// root invoice and complete owner before allocation/child spawn. Unknown Drop
/// retains the entire debt. Binding uses the real source's opaque identity.
pub unsafe trait NativeWorkerProcessSourceLease: NativeConnectionControlWorkerLease {
    fn grant(&self) -> &NativeWorkerProcessSourceGrant;
    fn bind_host_root(
        &mut self,
        connection: &WorkerConnection,
    ) -> Result<(), WorkerConnectionError>;
    /// # Safety
    /// No child was ever started and no startup grant was sent/imported. These
    /// are truly unconstructed/unused originals, not a timeout or EOF receipt.
    unsafe fn retire_unused_before_spawn(self: Box<Self>);
    /// # Safety
    /// Supervisor proved the actual matching child/group was truly reaped;
    /// no Host root was published or any original Host root invoice consumed.
    unsafe fn retire_unattached_after_reap(self: Box<Self>);
}
