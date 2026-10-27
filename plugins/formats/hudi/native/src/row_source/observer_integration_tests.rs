//! The native allocator and retained alias observer must remain isolated after unwind.
use super::*;

#[test]
fn measured_panic_restores_native_allocator_routing() {
    let result = std::panic::catch_unwind(|| {
        observe(usize::MAX, || panic!("deliberate measured unwind"));
    });
    assert!(result.is_err());
    assert!(!observing());
    let (bytes, peak, _) = crate::test_alloc::measure(|| vec![7_u8; 113]);
    assert!(peak >= bytes.capacity());
    assert!(crate::test_alloc::requests() > 0);
    assert!(!observing());
    assert!(!crate::test_alloc::is_measuring());
}

#[test]
fn fallible_panic_restores_prior_flag_before_following_request() {
    let ((bytes, marked), observation) = observe(usize::MAX, || {
        let result = std::panic::catch_unwind(|| fallible(|| panic!("fallible unwind")));
        assert!(result.is_err());
        let bytes = vec![3_u8; 67];
        (bytes, OBS.with(|cell| cell.get().fallible))
    });
    assert!(!marked);
    let allocation = observation.events[..observation.ordinal]
        .iter()
        .find(|event| event.ptr == bytes.as_ptr() as usize)
        .unwrap();
    assert!(!allocation.fallible);
    assert!(!observing());
}

#[test]
fn alias_observer_refuses_overlap_and_restores_native_parent() {
    let (_, _, _) = crate::test_alloc::measure(|| {
        let result = std::panic::catch_unwind(|| observe(usize::MAX, || ()));
        assert!(result.is_err());
        assert!(crate::test_alloc::is_measuring());
        assert!(!observing());
    });
    assert!(!crate::test_alloc::is_measuring());
}

#[test]
fn native_observer_refuses_overlap_and_restores_alias_parent() {
    let (_, _) = observe(usize::MAX, || {
        let result = std::panic::catch_unwind(|| crate::test_alloc::measure(|| ()));
        assert!(result.is_err());
        assert!(observing());
        assert!(!crate::test_alloc::is_measuring());
    });
    assert!(!observing());
}
