//! Census the actual selected native Driver lease headers, not a dummy source.
use super::*;

#[test]
fn resident_ring_selected_lease_headers_fit_original_control_allowance() {
    fn check<D: NamespaceDriver + 'static>(source: &str) {
        let (projection, lease) = StorageBrowser::<D>::test_fixed_control_shape();
        let other_lease = lease.checked_sub(projection).unwrap();
        // Policy::lease_bytes funds a 16KiB fixed control/header component
        // before its bounded locator/metadata copies and 64KiB floor. The
        // Projection is embedded in Lease; do not count it a second time.
        assert!(
            lease <= LEASE_CONTROL_HEADER_BYTES,
            "{source}: actual lease header {lease}"
        );
        assert_eq!(projection + other_lease, lease);
        println!(
            "RESIDENT_RING_HEADER source={source} projection={projection} lease_including_projection={lease} lease_excluding_projection={other_lease} paid_control_allowance={LEASE_CONTROL_HEADER_BYTES}"
        );
    }
    check::<WakeDriver<LocalDriver>>("local");
}
