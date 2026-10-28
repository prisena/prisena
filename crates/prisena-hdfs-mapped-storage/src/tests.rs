use super::*;
use prisena_hdfs_file_observation::ResourceKind;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

struct Payment {
    live: Arc<AtomicUsize>,
    bytes: usize,
}
impl Drop for Payment {
    fn drop(&mut self) {
        self.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[test]
fn initialized_native_storage_retains_its_original_payment_until_drop() {
    let live = Arc::new(AtomicUsize::new(0));
    let claim = AllocationClaim {
        kind: ResourceKind::Content,
        elements: 128,
        element_bytes: 8,
        element_alignment: 8,
        layout_bytes: 1024,
        max_charged_bytes: 65536,
        sensitive: false,
    };
    let mut storage = allocate(claim, 42_u64, |bytes| {
        assert!((1024..=65536).contains(&bytes));
        live.fetch_add(bytes, Ordering::AcqRel);
        Ok(Payment {
            live: live.clone(),
            bytes,
        })
    })
    .expect("ordinary anonymous mapping");
    assert_eq!(storage.values(), &[42_u64; 128]);
    assert_eq!(storage.charged_bytes(), live.load(Ordering::Acquire));
    storage.values_mut()[7] = 99;
    assert_eq!(storage.values()[7], 99);
    assert_eq!(storage.values()[8], 42);
    drop(storage);
    assert_eq!(live.load(Ordering::Acquire), 0);
    assert!(!release_failed());
}

#[test]
fn empty_extent_has_no_mapping_or_backing_payment() {
    let claim = AllocationClaim {
        kind: ResourceKind::Content,
        elements: 0,
        element_bytes: 8,
        element_alignment: 8,
        layout_bytes: 0,
        max_charged_bytes: 0,
        sensitive: false,
    };
    let storage =
        allocate::<u64, ()>(claim, 0, |_| panic!("no backing allocation")).expect("empty extent");
    assert!(storage.values().is_empty());
    assert_eq!(storage.charged_bytes(), 0);
}

#[test]
fn page_rounding_is_admitted_before_payment_or_mapping() {
    let claim = AllocationClaim {
        kind: ResourceKind::PrivateAccess,
        elements: 1,
        element_bytes: 1,
        element_alignment: 1,
        layout_bytes: 1,
        max_charged_bytes: 1,
        sensitive: true,
    };
    let result = allocate::<u8, ()>(claim, 0, |_| {
        panic!("over-cap claim must not request payment")
    });
    assert!(matches!(result, Err(Failure::Limit)));
}
