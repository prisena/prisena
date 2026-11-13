//! Explicit IPC API fixture; never a production original/source/profile.
use bytes::BytesMut;
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, IpcSubshare,
    RequestedLayout, Role, ScopeRef,
};
use std::{
    alloc::Layout,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
#[derive(Default)]
struct Current {
    live: AtomicUsize,
    ipc: AtomicUsize,
    calls: AtomicUsize,
}
struct Owner {
    current: Arc<Current>,
    live: usize,
    ipc: usize,
}
#[inline(never)]
#[expect(
    clippy::boxed_local,
    reason = "physical payer Box must free before its original debit"
)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        let owner = unbox(self);
        owner.current.live.fetch_sub(owner.live, Ordering::SeqCst);
        owner.current.ipc.fetch_sub(owner.ipc, Ordering::SeqCst);
    }
}
unsafe impl AllocationScope for Current {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        // Genuine current adapters MUST reject ambiguous legacy bootstrap calls.
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        let ipc = request.total_ipc_bytes()?;
        self.calls.fetch_add(1, Ordering::SeqCst);
        let live = request
            .actual
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |sum, item| {
                sum.checked_add(item.layout.size()).ok_or(Error::Capacity)
            })?;
        // This is the SAME canonical Arc supplied by ScopeRef dispatch.
        // No raw self recreation, Weak, second Arc or currency is constructed.
        self.live.fetch_add(live, Ordering::SeqCst);
        self.ipc.fetch_add(ipc, Ordering::SeqCst);
        let current = self;
        Ok(unsafe { Charge::from_prepaid_owner(Box::new(Owner { current, live, ipc })) })
    }
}
fn scope(current: &Arc<Current>) -> ScopeRef {
    unsafe { ScopeRef::from_prepaid_scope(current.clone()) }
}
#[test]
fn current_rejects_unclassified_legacy_and_keeps_explicit_control_and_wire_debits_distinct() {
    let current = Arc::new(Current::default());
    let source = scope(&current);
    assert!(BytesMut::try_with_native_capacity(17, &source).is_err());
    assert_eq!(current.calls.load(Ordering::SeqCst), 0);
    let control =
        BytesMut::try_with_native_capacity_request(17, &source, IpcCharge::Control).unwrap();
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert!(current.live.load(Ordering::SeqCst) > 0);
    drop(control);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
    let shares = [IpcSubshare {
        layout_index: 0,
        bytes: 37,
    }];
    let mut wire =
        BytesMut::try_with_native_capacity_request(37, &source, IpcCharge::Subshares(&shares))
            .unwrap();
    wire.extend_from_slice(b"abc");
    let alias = wire.split_off(3).freeze();
    let grown = [IpcSubshare {
        layout_index: 0,
        bytes: 67,
    }];
    wire.try_reserve_native_request(64, &source, IpcCharge::Subshares(&grown))
        .unwrap();
    assert_eq!(current.ipc.load(Ordering::SeqCst), 37 + 67);
    assert_eq!(
        wire.native_requested_layouts().unwrap()[0].layout.size(),
        67
    );
    drop(alias);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 67);
    drop(wire);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 0);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}
#[test]
fn explicit_second_original_attaches_full_real_backing_and_aliases_keep_both_originals() {
    let first = Arc::new(Current::default());
    let first_scope = scope(&first);
    let share = [IpcSubshare {
        layout_index: 0,
        bytes: 19,
    }];
    let mut bytes =
        BytesMut::try_with_native_capacity_request(19, &first_scope, IpcCharge::Subshares(&share))
            .unwrap();
    bytes.extend_from_slice(b"value");
    let value = bytes.freeze().slice(0..1);
    let second = Arc::new(Current::default());
    let second_scope = scope(&second);
    let actual = value.native_requested_layouts().unwrap();
    let explicit = [IpcSubshare {
        layout_index: 0,
        bytes: actual[0].layout.size(),
    }];
    value
        .try_attach_native_scope_request(&second_scope, IpcCharge::Subshares(&explicit))
        .unwrap();
    assert_eq!(value.len(), 1);
    assert_eq!(first.ipc.load(Ordering::SeqCst), 19);
    assert_eq!(second.ipc.load(Ordering::SeqCst), 19);
    let alias = value.clone();
    drop(value);
    assert_eq!(second.ipc.load(Ordering::SeqCst), 19);
    drop(alias);
    assert_eq!(first.live.load(Ordering::SeqCst), 0);
    assert_eq!(second.live.load(Ordering::SeqCst), 0);
}
#[test]
fn invalid_indices_duplicates_extents_and_overflow_refuse_before_payer_or_constructor() {
    let current = Arc::new(Current::default());
    let source = scope(&current);
    for shares in [
        vec![IpcSubshare {
            layout_index: 99,
            bytes: 1,
        }],
        vec![IpcSubshare {
            layout_index: 0,
            bytes: 9,
        }],
        vec![
            IpcSubshare {
                layout_index: 0,
                bytes: 1,
            },
            IpcSubshare {
                layout_index: 0,
                bytes: 1,
            },
        ],
    ] {
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<u64>(),
        }];
        assert!(
            source
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&shares),
                })
                .is_err()
        );
    }
    let huge = Layout::from_size_align(isize::MAX as usize, 1).unwrap();
    let actual = [RequestedLayout {
        role: Role::Backing,
        layout: huge,
    }; 3];
    let shares = [
        IpcSubshare {
            layout_index: 0,
            bytes: huge.size(),
        },
        IpcSubshare {
            layout_index: 1,
            bytes: huge.size(),
        },
        IpcSubshare {
            layout_index: 2,
            bytes: huge.size(),
        },
    ];
    assert!(matches!(
        source.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&shares),
        }),
        Err(Error::Capacity)
    ));
    assert_eq!(current.calls.load(Ordering::SeqCst), 0);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}
#[test]
fn legacy_scope_default_request_is_refusal_and_tagged_adoption_preserves_actual_capacity() {
    struct Legacy;
    unsafe impl AllocationScope for Legacy {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::Refused)
        }
    }
    let legacy = unsafe { ScopeRef::from_prepaid_scope(Arc::new(Legacy)) };
    assert!(matches!(
        BytesMut::try_with_native_capacity_request(8, &legacy, IpcCharge::Control),
        Err(Error::ScopeMismatch)
    ));
    let current = Arc::new(Current::default());
    let source = scope(&current);
    let mut ordinary = BytesMut::with_capacity(55);
    ordinary.extend_from_slice(b"before native first use");
    let shares = [IpcSubshare {
        layout_index: 0,
        bytes: 55,
    }];
    unsafe {
        ordinary
            .try_adopt_native_request(&source, IpcCharge::Subshares(&shares))
            .unwrap();
    }
    assert_eq!(
        ordinary.native_requested_layouts().unwrap()[0]
            .layout
            .size(),
        55
    );
    assert_eq!(current.ipc.load(Ordering::SeqCst), 55);
    let full = ordinary.freeze();
    let alias = full.clone();
    drop(full);
    assert_eq!(current.ipc.load(Ordering::SeqCst), 55);
    drop(alias);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}


#[test]
fn bytes_family_uses_exact_source_private_controls_and_full_backing_layout() {
    use bytes::native_funding::matches_bytes_layouts;
    let current = Arc::new(Current::default());
    let source = scope(&current);
    let value = BytesMut::try_with_native_capacity_request(53, &source, IpcCharge::Control).unwrap();
    let actual = value.native_requested_layouts().unwrap();
    assert!(matches_bytes_layouts(&actual));
    assert!(!matches_bytes_layouts(&actual[..2]));
    let mut wrong = actual;
    wrong[0].layout = Layout::from_size_align(53, 2).unwrap();
    assert!(!matches_bytes_layouts(&wrong));
    wrong = actual;
    wrong[1].layout = Layout::new::<u8>();
    assert!(!matches_bytes_layouts(&wrong));
    wrong = actual;
    wrong[2].role = Role::Shared;
    assert!(!matches_bytes_layouts(&wrong));
    wrong = actual;
    wrong[2].layout = Layout::new::<u8>();
    assert!(!matches_bytes_layouts(&wrong));
    assert_eq!(current.calls.load(Ordering::SeqCst), 1);
    drop(value);
    assert_eq!(current.live.load(Ordering::SeqCst), 0);
}
