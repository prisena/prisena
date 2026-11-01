//! Native-only facts for one acquisition; never reuse this state across
//! operations. These flags never carry request/reply bytes.
use krb5::host::HostIo;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct DispatchState {
    preauth_sent: AtomicBool,
    result_known: AtomicBool,
}
impl DispatchState {
    /// Called only after the complete preauthentication request has been sent.
    pub(super) fn preauth_sent(&self) {
        self.preauth_sent.store(true, Ordering::Release);
    }
    pub(super) fn result_known(&self) {
        self.result_known.store(true, Ordering::Release);
    }
    pub(super) fn uncertain(&self) -> bool {
        self.preauth_sent.load(Ordering::Acquire) && !self.result_known.load(Ordering::Acquire)
    }
}
pub(super) trait TrackedIo: HostIo {
    fn dispatch(&self) -> &DispatchState;
}
