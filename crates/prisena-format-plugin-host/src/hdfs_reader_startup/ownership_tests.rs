//! Actual Rust guard destruction only; no Reader process, authority or IO.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Probe {
    local: Arc<AtomicUsize>,
    local_receipts: AtomicUsize,
    reap_receipts: AtomicUsize,
    permits: Arc<AtomicUsize>,
}
struct ProbePermit(Arc<AtomicUsize>);
impl Drop for ProbePermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
impl ReaderStartupAuthority for Probe {
    type Permit = ProbePermit;
    fn reserve_startup(&self, _: &Correlation) -> Result<ProbePermit> {
        self.permits.fetch_add(1, Ordering::SeqCst);
        Ok(ProbePermit(Arc::clone(&self.permits)))
    }
    fn checkpoint(&self, _: &Correlation) -> Result<()> {
        Err(ReaderStartupError::Authority)
    }
    fn record_unresolved_process(&self, _: i32) {
        panic!("this ownership test creates no process");
    }
    fn record_unknown_process_identity(&self, _: ReaderProcessIdentityUnknown) {
        panic!("this ownership test attempts no spawn");
    }
    fn record_process_reaped(&self, _: ReaderProcessReaped) {
        self.reap_receipts.fetch_add(1, Ordering::SeqCst);
    }
    fn record_startup_local_retired(&self, proof: ReaderStartupLocalRetired) {
        assert_eq!(proof.correlation(), &correlation());
        assert_eq!(
            self.local.load(Ordering::SeqCst),
            0,
            "local owners must be destroyed first"
        );
        self.local_receipts.fetch_add(1, Ordering::SeqCst);
    }
}
struct LocalOwner(Arc<AtomicUsize>);
impl Drop for LocalOwner {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
fn correlation() -> Correlation {
    Correlation {
        launch_nonce: [1; 32],
        reader_epoch: [2; 32],
        format_worker_epoch: [3; 32],
        format_worker_readiness: [4; 32],
        job: [5; 32],
        connection: [6; 32],
        binding: [7; 32],
        source: [8; 32],
        source_readiness: [9; 32],
        witness_fingerprint: [10; 32],
        credential_generation: [11; 32],
        funding_partition: [12; 32],
        connection_revision: 1,
    }
}
fn probe() -> Probe {
    Probe {
        local: Arc::new(AtomicUsize::new(0)),
        local_receipts: AtomicUsize::new(0),
        reap_receipts: AtomicUsize::new(0),
        permits: Arc::new(AtomicUsize::new(0)),
    }
}
#[test]
fn unspawned_guard_reports_local_drop_without_claiming_a_process_reap() {
    for panic in [false, true] {
        let authority = probe();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = UnspawnedReader {
                correlation: correlation(),
                permit: Some(authority.reserve_startup(&correlation()).unwrap()),
                authority: &authority,
            };
            authority.local.fetch_add(1, Ordering::SeqCst);
            let _local = LocalOwner(Arc::clone(&authority.local));
            if panic {
                panic!("injected pre-spawn failure");
            }
        }));
        assert_eq!(result.is_err(), panic);
        assert_eq!(authority.local_receipts.load(Ordering::SeqCst), 1);
        assert_eq!(authority.reap_receipts.load(Ordering::SeqCst), 0);
        assert_eq!(authority.permits.load(Ordering::SeqCst), 0);
    }
}
#[test]
fn moving_original_permit_to_a_process_guard_disarms_local_only_retirement() {
    let authority = probe();
    let mut guard = UnspawnedReader {
        correlation: correlation(),
        permit: Some(authority.reserve_startup(&correlation()).unwrap()),
        authority: &authority,
    };
    let original = guard.permit.take().unwrap();
    drop(guard);
    assert_eq!(authority.local_receipts.load(Ordering::SeqCst), 0);
    assert_eq!(authority.permits.load(Ordering::SeqCst), 1);
    // No actual child exists in this test, and no reap receipt is constructed.
    drop(original);
    assert_eq!(authority.permits.load(Ordering::SeqCst), 0);
}
