//! External-source visibility only. Fixture payer, never production currency.
use bytes::native_funding::{
    AllocationOwner, AllocationScope, Charge, Error, RequestedLayout, Role, ScopeRef,
};
use std::{
    alloc::Layout,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
struct Scope {
    calls: AtomicUsize,
    returned: Arc<AtomicUsize>,
}
struct Owner(Arc<AtomicUsize>);
#[inline(never)]
#[expect(
    clippy::boxed_local,
    reason = "physical concrete owner shell precedes refund"
)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        let owner = unbox(self);
        owner.0.fetch_add(1, Ordering::SeqCst);
    }
}
unsafe impl AllocationScope for Scope {
    fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(actual.len(), 2);
        assert_eq!(actual[0].role, Role::Backing);
        assert_eq!(actual[0].layout, Layout::new::<[u64; 7]>());
        assert_eq!(actual[1].role, Role::Invoice);
        assert_eq!(actual[1].layout, Layout::new::<Owner>());
        // Fixture-only prior-debit contract. No production scope is constructed.
        Ok(unsafe { Charge::from_prepaid_owner(Box::new(Owner(self.returned.clone()))) })
    }
}
#[test]
fn external_source_reserve_forwards_actual_non_bytes_layouts_without_another_scope_or_credit() {
    let returned = Arc::new(AtomicUsize::new(0));
    let source = Arc::new(Scope {
        calls: AtomicUsize::new(0),
        returned: returned.clone(),
    });
    let scope = unsafe { ScopeRef::from_prepaid_scope(source.clone()) };
    let alias = scope.clone();
    assert!(scope.is_same_scope(&alias));
    let charge = alias
        .reserve(&[
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<[u64; 7]>(),
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<Owner>(),
            },
        ])
        .unwrap();
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
    assert_eq!(returned.load(Ordering::SeqCst), 0);
    drop(alias);
    assert_eq!(returned.load(Ordering::SeqCst), 0);
    drop(charge);
    assert_eq!(returned.load(Ordering::SeqCst), 1);
}
