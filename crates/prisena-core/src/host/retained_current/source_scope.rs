//! The actual Core original payer and one canonical source Scope Arc. Unsafe
//! library custody imports/final proof stay here; the original bank stays safe.
use super::*;
use crate::hdfs_account::{CurrentNativeLoan, RetainedFuturePlan};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout, ScopeRef,
};
use prisena_format_plugin_host::{
    NativeRetainedCurrentHostScope, NativeRetainedCurrentScopeKeeper,
    NativeRetainedCurrentSourceScope,
};

/// No constructor/default/clone outside this module. Only the consuming
/// outside-keeper path can provide this actual Core physical-retirement fact.
pub(crate) struct NativeScopePhysicalRetired {
    _private: (),
}
struct Scope {
    original: OperationAccount,
}
struct ChargeOwner {
    scope: Option<Arc<Scope>>,
    loan: Option<CurrentNativeLoan>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
// SAFETY: exact source layouts + this actual owner Box are subdivided from one
// already-paid finite original escrow BEFORE constructing that Box. Explicit
// IPC shares are checked, never inferred from Role/shape or a legacy request.
unsafe impl AllocationScope for Scope {
    fn reserve(&self, _actual: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        let ipc = request.total_ipc_bytes()?;
        // Explicitly dispatch only independently source-selected private layout
        // families. Neither role/count nor equal sizes create a classifier.
        // HTTP/queue/future families stay refused until their selected exact
        // source validators and actual caller cohorts are integrated here.
        if !bytes::native_funding::matches_bytes_layouts(request.actual) {
            return Err(Error::ScopeMismatch);
        }
        let mut bytes = 0usize;
        for actual in request.actual {
            bytes = bytes
                .checked_add(actual.layout.size())
                .ok_or(Error::Capacity)?;
        }
        if bytes == 0 {
            return Err(Error::InvalidRequest);
        }
        let bytes = bytes
            .checked_add(Layout::new::<ChargeOwner>().size())
            .ok_or(Error::Capacity)?;
        let layout = Layout::from_size_align(bytes, 1).map_err(|_| Error::Capacity)?;
        // The owner Box contains bookkeeping only: its explicit IPC share is
        // zero. User/source layouts retain exactly their supplied subshares.
        let loan = self
            .original
            .reserve_retained_future(layout, ipc)
            .map_err(|_| Error::Refused)?;
        let owner = Box::new(ChargeOwner {
            scope: Some(self),
            loan: Some(loan),
        });
        #[cfg(test)]
        LAST_CHARGE.store(
            &*owner as *const ChargeOwner as usize,
            std::sync::atomic::Ordering::SeqCst,
        );
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
// SAFETY: this consuming finalizer physically unboxes first; only then drops
// the canonical Arc reference and actual original subdivision. Unknown/panic
// retains the complete concrete owner and its original debt.
unsafe impl AllocationOwner for ChargeOwner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            if let Some(scope) = &self.scope {
                scope.original.poison_retained_current();
            }
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox(self);
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        if CHECK_CHARGE_FREE.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            assert!(
                owner
                    .scope
                    .as_ref()
                    .unwrap()
                    .original
                    .retained_future_test_state()
                    .0
                    > 0
            );
        }
        let scope = owner.scope.take();
        let loan = owner.loan.take();
        drop(owner);
        drop(scope);
        drop(loan);
    }
}
// Private generic finalizer lets unit fixtures verify actual Core System free
// order without manufacturing a real native Host physical token.
trait PhysicalSink: Send + 'static {
    fn consume(self);
}
impl PhysicalSink for NativeRetainedCurrentHostScope<CurrentNativeLoan> {
    fn consume(self) {
        unsafe { self.physically_retired() };
    }
}
struct Keeper<P: PhysicalSink> {
    scope: Option<Arc<Scope>>,
    physical: Option<P>,
    original: Option<OperationAccount>,
}
impl<P: PhysicalSink> Drop for Keeper<P> {
    fn drop(&mut self) {
        if self.scope.is_some() || self.physical.is_some() {
            if let Some(original) = &self.original {
                original.poison_retained_current();
            }
            // Actual unknown ownership is retained; ordinary Box Drop cannot
            // be reinterpreted as the native/source physical callback.
            std::mem::forget(self.scope.take());
            std::mem::forget(self.physical.take());
            std::mem::forget(self.original.take());
        }
    }
}
impl<P: PhysicalSink> Keeper<P> {
    fn consume(mut self: Box<Self>) -> Result<(), Box<Self>> {
        let Some(original) = self.original.as_ref() else {
            return Err(self);
        };
        if std::thread::panicking() || original.retained_source_faulted() {
            original.poison_retained_current();
            return Err(self);
        }
        let Some(scope) = self.scope.take() else {
            return Err(self);
        };
        let scope = match Arc::try_unwrap(scope) {
            Ok(scope) => scope,
            Err(scope) => {
                self.scope = Some(scope);
                return Err(self);
            }
        };
        // No Weak/raw Arc is exported or retained. Consuming try_unwrap freed
        // the ACTUAL canonical Arc allocation before returning this value.
        drop(scope);
        let mut owner = unbox(self); // actual BridgeBox frees BEFORE token/proof
        let physical = owner
            .physical
            .take()
            .expect("genuine outside physical token");
        let original = owner.original.take().expect("genuine original payer");
        drop(owner);
        physical.consume();
        original.retained_source_controls_gone(NativeScopePhysicalRetired { _private: () });
        Ok(())
    }
}
// SAFETY: all consuming operations above require physical scope/Charge owners
// to be gone. Failed try_unwrap returns the SAME affine keeper to the actual
// Host registry, with no count-based receipt, callback alias or early credit.
unsafe impl<P: PhysicalSink> NativeRetainedCurrentScopeKeeper for Keeper<P> {
    fn try_retire(self: Box<Self>) -> Result<(), Box<dyn NativeRetainedCurrentScopeKeeper>> {
        self.consume()
            .map_err(|owner| owner as Box<dyn NativeRetainedCurrentScopeKeeper>)
    }
    fn poison_original(&self) {
        if let Some(original) = &self.original {
            original.poison_retained_current();
        }
    }
}
type ScopeConstruction<K, P> = Result<(ScopeRef, Box<K>), (crate::hdfs_account::BudgetFailure, P)>;
fn construct<P: PhysicalSink>(
    original: &OperationAccount,
    plan: RetainedFuturePlan,
    physical: P,
) -> ScopeConstruction<Keeper<P>, P> {
    let (arc, _) = match Layout::new::<[usize; 2]>().extend(Layout::new::<Scope>()) {
        Ok(layout) => layout,
        Err(_) => return Err((crate::hdfs_account::BudgetFailure::Limit, physical)),
    };
    let construction = match arc
        .pad_to_align()
        .size()
        .checked_add(Layout::new::<Keeper<P>>().size())
    {
        Some(bytes) => bytes,
        None => return Err((crate::hdfs_account::BudgetFailure::Limit, physical)),
    };
    if let Err(error) = original.install_retained_future(plan, construction) {
        return Err((error, physical));
    }
    // The Scope uses the EXISTING original account mutex/inline future record;
    // there is no second scope Mutex/Arc or self-owned account in that record.
    let scope = Arc::new(Scope {
        original: original.clone(),
    });
    let owner = Box::new(Keeper {
        scope: Some(scope.clone()),
        physical: Some(physical),
        original: Some(original.clone()),
    });
    let scope = unsafe { ScopeRef::from_prepaid_scope(scope) };
    Ok((scope, owner))
}
pub(super) fn prepare(
    original: &OperationAccount,
    plan: RetainedFuturePlan,
    physical: NativeRetainedCurrentHostScope<CurrentNativeLoan>,
) -> Result<
    NativeRetainedCurrentSourceScope,
    (
        prisena_format_plugin_host::WorkerConnectionError,
        NativeRetainedCurrentHostScope<CurrentNativeLoan>,
    ),
> {
    construct(original, plan, physical)
        .map(|(scope, keeper)| NativeRetainedCurrentSourceScope { scope, keeper })
        .map_err(|(_, physical)| {
            (
                prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded,
                physical,
            )
        })
}

#[cfg(test)]
static LAST_CHARGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(all(test, not(feature = "storage-browser-measurements")))]
static CHECK_CHARGE_FREE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    use crate::hdfs_account::{BudgetFailure, HdfsAggregate};
    use bytes::native_funding::{IpcCharge, IpcSubshare, Role};
    use std::{
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };
    struct ObservedPhysical {
        original: OperationAccount,
        parent_bytes: usize,
    }
    impl PhysicalSink for ObservedPhysical {
        fn consume(self) {
            #[cfg(not(feature = "storage-browser-measurements"))]
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            // Pure Core physical-order fixture: this constructs NO Host token
            // and cannot set a native Host physical flag or qualify a profile.
            assert_eq!(self.original.snapshot().live.bytes, self.parent_bytes);
        }
    }
    fn bytes_layouts(scope: &ScopeRef, capacity: usize) -> [RequestedLayout; 3] {
        // Source-owned actual private Shared/Invoice quotes, never reconstructed
        // from guessed sizes or a synthetic [Backing] request. This temporary
        // is independently real and fully retired before each fixture begins.
        let actual =
            bytes::BytesMut::try_with_native_capacity_request(capacity, scope, IpcCharge::Control)
                .unwrap();
        let layouts = actual.native_requested_layouts().unwrap();
        drop(actual);
        layouts
    }
    fn original() -> OperationAccount {
        HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap()
    }
    fn plan() -> RetainedFuturePlan {
        RetainedFuturePlan {
            capacity: Layout::from_size_align(8192, 1).unwrap(),
            ipc_bytes: 4096,
        }
    }
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn controls(owner: &Keeper<ObservedPhysical>) -> [(usize, Layout); 2] {
        let scope = owner.scope.as_ref().unwrap();
        let (layout, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .unwrap();
        [
            (Arc::as_ptr(scope) as usize - offset, layout.pad_to_align()),
            (
                owner as *const Keeper<ObservedPhysical> as usize,
                Layout::new::<Keeper<ObservedPhysical>>(),
            ),
        ]
    }
    fn fixture(original: &OperationAccount) -> (ScopeRef, Box<Keeper<ObservedPhysical>>) {
        let sink = ObservedPhysical {
            original: original.clone(),
            parent_bytes: 0,
        };
        let (scope, mut owner) = match construct(original, plan(), sink) {
            Ok(v) => v,
            Err(_) => panic!("actual Core parent reservation"),
        };
        owner.physical.as_mut().unwrap().parent_bytes = original.snapshot().live.bytes;
        (scope, owner)
    }
    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn actual_scope_arc_and_bridge_box_system_frees_precede_parent_credit() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let baseline = original.snapshot().live;
        let (scope, owner) = fixture(&original);
        let held = original.snapshot().live;
        let owner = match owner.consume() {
            Ok(()) => panic!("live genuine ScopeRef cannot retire"),
            Err(owner) => owner,
        };
        assert_eq!(original.snapshot().live, held);
        drop(scope);
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        crate::retained_ingress_allocator::clear();
        assert_eq!(original.snapshot().live, baseline);
    }
    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn actual_charge_box_and_backing_free_before_scope_reference_and_future_return() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let baseline = original.snapshot().live;
        let (scope, owner) = fixture(&original);
        let actual = bytes_layouts(&scope, 1024);
        let shares = [IpcSubshare {
            layout_index: 0,
            bytes: 512,
        }];
        let charge = scope
            .reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Subshares(&shares),
            })
            .unwrap();
        let backing = Box::new([0u8; 1024]);
        let used = original.retained_future_test_state();
        assert_eq!(used.1, 512);
        assert_eq!(used.2, 1);
        let parent = original.snapshot().live;
        crate::retained_ingress_allocator::watch_all(&[
            (
                LAST_CHARGE.load(Ordering::SeqCst),
                Layout::new::<ChargeOwner>(),
            ),
            (
                &*backing as *const [u8; 1024] as usize,
                Layout::new::<[u8; 1024]>(),
            ),
        ]);
        CHECK_CHARGE_FREE.store(true, Ordering::SeqCst);
        drop(backing);
        drop(charge);
        CHECK_CHARGE_FREE.store(false, Ordering::SeqCst);
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        crate::retained_ingress_allocator::clear();
        assert_eq!(original.retained_future_test_state(), (0, 0, 0, false));
        assert_eq!(original.snapshot().live, parent);
        drop(scope);
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        crate::retained_ingress_allocator::clear();
        assert_eq!(original.snapshot().live, baseline);
    }
    #[test]
    fn explicit_ipc_validation_refuses_without_mutation_and_seal_reuses_only_prior_parent() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let (scope, owner) = fixture(&original);
        let actual = bytes_layouts(&scope, 256);
        let before = original.snapshot().live;
        assert!(scope.reserve(&actual).is_err());
        for shares in [
            vec![IpcSubshare {
                layout_index: 3,
                bytes: 1,
            }],
            vec![IpcSubshare {
                layout_index: 0,
                bytes: 257,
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
            assert!(
                scope
                    .reserve_request(AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Subshares(&shares)
                    })
                    .is_err()
            );
            assert_eq!(original.retained_future_test_state(), (0, 0, 0, false));
        }
        assert_eq!(original.snapshot().live, before);
        original.close_admission();
        assert!(matches!(
            original.reserve_retained_current(Layout::new::<u8>(), 0),
            Err(BudgetFailure::Closed)
        ));
        for _ in 0..64 {
            let charge = scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                })
                .unwrap();
            assert_eq!(original.retained_future_test_state().1, 0);
            drop(charge);
        }
        assert_eq!(original.retained_future_test_state(), (0, 0, 0, false));
        assert_eq!(original.snapshot().live, before);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn unknown_layout_family_refuses_before_owner_allocation_and_original_mutation() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let (scope, owner) = fixture(&original);
        let before = original.retained_future_test_state();
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<[u8; 1024]>(),
        }];
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(matches!(
            scope.reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            }),
            Err(Error::ScopeMismatch)
        ));
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        assert_eq!(original.retained_future_test_state(), before);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn closed_entry_refuses_before_scope_construction_and_keeps_original_sink() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let before = original.snapshot().live;
        original.close_admission();
        let sink = ObservedPhysical {
            original: original.clone(),
            parent_bytes: before.bytes,
        };
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        let result = construct(&original, plan(), sink);
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        match result {
            Err((BudgetFailure::Closed, sink)) => assert_eq!(sink.original.snapshot().live, before),
            _ => panic!("closed actual issuer must refuse before constructor"),
        }
        assert_eq!(original.snapshot().live, before);
    }
    #[test]
    fn poison_preserves_complete_actual_parent_and_charge_debt() {
        const MODE: &str = "PRISENA_CURRENT_SCOPE_POISON";
        if std::env::var_os(MODE).is_some() {
            let _serial = TEST_LOCK.blocking_lock();
            let original = original();
            let (scope, owner) = fixture(&original);
            let actual = bytes_layouts(&scope, 512);
            let charge = scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                })
                .unwrap();
            let held = original.snapshot().live;
            original.poison_retained_current();
            drop(charge);
            assert_eq!(original.snapshot().live, held);
            assert!(original.snapshot().accounting_fault);
            assert!(
                scope
                    .reserve_request(AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Control
                    })
                    .is_err()
            );
            let owner = match owner.consume() {
                Err(owner) => owner,
                Ok(()) => panic!("poison cannot produce physical retirement"),
            };
            drop(scope);
            std::mem::forget(owner);
            assert_eq!(original.snapshot().live, held);
            return;
        }
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","host::retained_current::source_scope::tests::poison_preserves_complete_actual_parent_and_charge_debt","--test-threads=1"])
            .env(MODE,"1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if Instant::now() >= until {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("isolated scope poison fixture timeout");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
