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
fn same_layouts(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
fn selected_current_family(request: AllocationRequest<'_>) -> bool {
    use prisena_format_plugin_host::WorkerConnection;
    // Native h2 source families require their actual constructor context.
    // Bare requests cannot infer Ping/Data/Continuation from coincident shapes.
    if h2_source_shape(request.actual) {
        return false;
    }
    if bytes::native_funding::matches_bytes_layouts(request.actual) {
        return true;
    }
    if request.ipc != bytes::native_funding::IpcCharge::Control {
        return false;
    }
    if same_layouts(
        request.actual,
        &WorkerConnection::known_current_stream_state_requested_layouts(),
    ) {
        return true;
    }
    // Actual HTTP producer reconstructs its complete private Bucket/Pos/Extra/
    // Invoice family. A single coincident Layout is insufficient: this
    // canonical source-bound Scope also requires the complete private family
    // and explicit Control IPC; matching quantities alone proves no origin.
    if http::native_funding::matches_header_map_layouts(request.actual) {
        return true;
    }
    same_layouts(
        request.actual,
        &WorkerConnection::known_host_current_command_future_requested_layouts(),
    ) || same_layouts(
        request.actual,
        &WorkerConnection::known_host_current_reserve_future_requested_layouts(),
    ) || same_layouts(
        request.actual,
        &WorkerConnection::known_host_current_dispatch_requested_layouts(),
    ) || WorkerConnection::known_host_current_command_reply_requested_layouts()
        .is_ok_and(|expected| same_layouts(request.actual, &expected))
        || same_layouts(
            request.actual,
            &WorkerConnection::known_host_current_hyper_dispatch_requested_layouts(),
        )
        || WorkerConnection::known_host_current_hyper_reply_requested_layouts().is_ok_and(
            |expected| {
                expected
                    .iter()
                    .any(|family| same_layouts(request.actual, family))
            },
        )
}
fn h2_source_shape(actual: &[RequestedLayout]) -> bool {
    use prisena_format_plugin_host::WorkerConnection;
    WorkerConnection::known_host_current_ping_ipc_bytes(actual).is_some()
        || same_layouts(
            actual,
            &WorkerConnection::known_current_recv_event_requested_layouts(),
        )
        || same_layouts(
            actual,
            &WorkerConnection::known_current_send_frame_requested_layouts(),
        )
        || same_layouts(
            actual,
            &WorkerConnection::known_current_decoder_partial_requested_layouts(),
        )
        || WorkerConnection::known_current_encoder_requested_layouts()
            .iter()
            .any(|part| same_layouts(actual, std::slice::from_ref(part)))
}
fn selected_source_family(source: bytes::native_funding::SourceAllocationRequest<'_>) -> bool {
    use bytes::native_funding::{IpcCharge, IpcSubshare, SourceOperation as Op};
    use prisena_format_plugin_host::WorkerConnection;
    let request = source.request();
    let ping = match source.operation() {
        Op::H2PingWake => Some((0, 17)),
        Op::H2PingPayload => Some((1, 8)),
        Op::H2PingAckStage => Some((2, 8)),
        _ => None,
    };
    if let Some((index, bytes)) = ping {
        let expected = WorkerConnection::known_host_current_ping_requested_layouts();
        return same_layouts(request.actual, &expected[index])
            && request.ipc
                == IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes,
                }]);
    }
    if request.ipc != IpcCharge::Control {
        return false;
    }
    match source.operation() {
        Op::TokioNativeParker => {
            prisena_format_plugin_host::matches_native_retained_parker_source_request(source)
        }
        Op::H2RecvEvent => same_layouts(
            request.actual,
            &WorkerConnection::known_current_recv_event_requested_layouts(),
        ),
        Op::H2SendFrame => same_layouts(
            request.actual,
            &WorkerConnection::known_current_send_frame_requested_layouts(),
        ),
        Op::H2EncoderData => same_layouts(
            request.actual,
            &WorkerConnection::known_current_encoder_requested_layouts()[..1],
        ),
        Op::H2DecoderPartial => same_layouts(
            request.actual,
            &WorkerConnection::known_current_decoder_partial_requested_layouts(),
        ),
        Op::H2EncoderContinuation => same_layouts(
            request.actual,
            &WorkerConnection::known_current_encoder_requested_layouts()[1..],
        ),
        _ => false,
    }
}
impl Scope {
    fn reserve_validated(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        let ipc = request.total_ipc_bytes()?;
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
// SAFETY: both paths validate source context before using the SAME genuine
// original escrow; operation names/amounts/layouts do not create a payer.
unsafe impl AllocationScope for Scope {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.original.poison_retained_current();
        Ok(())
    }

    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if !selected_current_family(request) {
            return Err(Error::ScopeMismatch);
        }
        self.reserve_validated(request)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if !selected_source_family(source) {
            return Err(Error::ScopeMismatch);
        }
        self.reserve_validated(source.request())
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
fn construction_layouts<P: PhysicalSink>() -> crate::hdfs_account::BudgetResult<[Layout; 2]> {
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Scope>())
        .map_err(|_| crate::hdfs_account::BudgetFailure::Limit)?
        .0
        .pad_to_align();
    Ok([arc, Layout::new::<Keeper<P>>()])
}
/// Concrete constructor/type quantities, not source permission or a price
/// supplied by a peer. Construction stays separately paid exactly once.
pub(super) fn visit_source_layouts(
    mut emit: impl FnMut(&'static str, Layout),
) -> crate::hdfs_account::BudgetResult<()> {
    let [arc, keeper] =
        construction_layouts::<NativeRetainedCurrentHostScope<CurrentNativeLoan>>()?;
    emit("scope-arc", arc);
    emit("scope-keeper", keeper);
    emit("charge-owner-type", Layout::new::<ChargeOwner>());
    emit("current-loan-type", Layout::new::<CurrentNativeLoan>());
    Ok(())
}
fn construct<P: PhysicalSink>(
    original: &OperationAccount,
    plan: RetainedFuturePlan,
    physical: P,
) -> ScopeConstruction<Keeper<P>, P> {
    let [arc, keeper] = match construction_layouts::<P>() {
        Ok(layouts) => layouts,
        Err(error) => return Err((error, physical)),
    };
    let construction = match arc.size().checked_add(keeper.size()) {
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
    #[cfg(not(feature = "storage-browser-measurements"))]
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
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
    fn real_source_scope_appends_only_actual_construction_to_early_same_future() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let before = original.snapshot().live;
        original.install_retained_ui_future(plan()).unwrap();
        let prepaid = original.snapshot().live;
        let (scope, owner) = fixture(&original);
        let with_source = original.snapshot().live;
        assert!(with_source.bytes > prepaid.bytes);
        assert_eq!(with_source.ipc_bytes, prepaid.ipc_bytes);
        original.retained_ui_request_box_gone();
        // Request gone can never retire an actually constructed Scope.
        assert_eq!(original.snapshot().live, with_source);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
        assert_eq!(original.snapshot().live, before);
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
    fn actual_http_map_family_is_prior_paid_and_wrong_ipc_or_parts_refuse() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let (scope, owner) = fixture(&original);
        let before = original.retained_future_test_state();
        let actual =
            http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(3, 0).unwrap();
        assert!(scope.reserve(&actual).is_err());
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&[IpcSubshare {
                        layout_index: 0,
                        bytes: 0
                    }]),
                })
                .is_err()
        );
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual[..3],
                    ipc: IpcCharge::Control,
                })
                .is_err()
        );
        let mut foreign = actual;
        foreign[3].layout = Layout::new::<u8>();
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &foreign,
                    ipc: IpcCharge::Control,
                })
                .is_err()
        );
        assert_eq!(original.retained_future_test_state(), before);
        let map =
            http::HeaderMap::<http::HeaderValue>::try_with_native_capacity(3, 0, &scope).unwrap();
        assert!(original.retained_future_test_state().0 > before.0);
        drop(map);
        assert_eq!(original.retained_future_test_state(), before);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn reserved_http2_stream_state_is_paid_by_the_actual_retained_current() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let (scope, owner) = fixture(&original);
        let actual =
            prisena_format_plugin_host::WorkerConnection::known_current_stream_state_requested_layouts();
        let before = original.retained_future_test_state();
        assert!(scope.reserve(&actual).is_err());
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&[IpcSubshare {
                        layout_index: 0,
                        bytes: 1,
                    }]),
                })
                .is_err()
        );
        assert_eq!(original.retained_future_test_state(), before);

        // This exact request precedes StreamOwner::new_native on the actual
        // reserved send. Refusal here prevents HTTP/2 HEADERS from leaving.
        let charge = scope
            .reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            })
            .expect("the reserved stream must be funded before HEADERS");
        let paid = original.retained_future_test_state();
        assert_eq!(
            paid.0,
            before.0 + actual[0].layout.size() + size_of::<ChargeOwner>()
        );
        assert_eq!(paid.1, before.1);
        drop(charge);
        assert_eq!(original.retained_future_test_state(), before);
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
    fn completed_retained_response_delivers_after_sealing_new_reservations() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let (scope, owner) = fixture(&original);
        let payment = super::super::NativeRetainedRunnerPayment::test_reserve(
            &original,
            "window",
            Layout::new::<usize>(),
        )
        .unwrap();

        let before_seal = payment.check_response_delivery();
        original.close_admission();
        let delivery = payment.check_response_delivery();
        let admission = payment.checkpoint();
        let new_reservation = original.reserve_owned(1).err();

        payment.physically_retired();
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();

        assert_eq!(delivery, Ok(()));
        assert_eq!(before_seal, Err(BudgetFailure::InvalidClaim));
        assert_eq!(admission, Err(BudgetFailure::Closed));
        assert_eq!(new_reservation, Some(BudgetFailure::Closed));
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
    #[test]
    fn exact_host_current_families_use_same_original_and_wrong_ipc_refuses_without_debit() {
        use prisena_format_plugin_host::WorkerConnection;
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        let baseline = original.snapshot().live;
        original.install_retained_ui_future(plan()).unwrap();
        let (scope, owner) = fixture(&original);
        let futures = WorkerConnection::known_host_current_reserve_future_requested_layouts();
        let before = original.retained_future_test_state();
        let wrong = [bytes::native_funding::IpcSubshare {
            layout_index: 0,
            bytes: 1,
        }];
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &futures,
                    ipc: IpcCharge::Subshares(&wrong)
                })
                .is_err()
        );
        assert_eq!(original.retained_future_test_state(), before);
        let charge = scope
            .reserve_request(AllocationRequest {
                actual: &futures,
                ipc: IpcCharge::Control,
            })
            .unwrap();
        assert!(original.retained_future_test_state().0 > before.0);
        drop(charge);
        let reply = WorkerConnection::known_host_current_command_reply_requested_layouts().unwrap();
        let charge = scope
            .reserve_request(AllocationRequest {
                actual: &reply,
                ipc: IpcCharge::Control,
            })
            .unwrap();
        drop(charge);
        let hyper_dispatch =
            WorkerConnection::known_host_current_hyper_dispatch_requested_layouts();
        let hyper_reply =
            WorkerConnection::known_host_current_hyper_reply_requested_layouts().unwrap();
        let receive_event = WorkerConnection::known_current_recv_event_requested_layouts();
        let send_frame = WorkerConnection::known_current_send_frame_requested_layouts();
        let encoder = WorkerConnection::known_current_encoder_requested_layouts();
        let data = [encoder[0]];
        let continuation = [encoder[1]];
        let decoder_partial = WorkerConnection::known_current_decoder_partial_requested_layouts();
        use bytes::native_funding::{SourceAllocationRequest, SourceOperation as Op};
        let reserve = |operation: Option<Op>, request: AllocationRequest<'_>| match operation {
            Some(operation) => scope.reserve_source_request(unsafe {
                SourceAllocationRequest::from_source(operation, request)
            }),
            None => scope.reserve_request(request),
        };
        for (family, actual, operation) in [
            ("hyper-dispatch", &hyper_dispatch, None),
            ("hyper-reply-response", &hyper_reply[0], None),
            ("hyper-reply-reserve", &hyper_reply[1], None),
            ("h2-receive-event", &receive_event, Some(Op::H2RecvEvent)),
            ("h2-send-frame", &send_frame, Some(Op::H2SendFrame)),
            ("h2-encoder-data", &data, Some(Op::H2EncoderData)),
            (
                "h2-decoder-partial",
                &decoder_partial,
                Some(Op::H2DecoderPartial),
            ),
            (
                "h2-encoder-continuation",
                &continuation,
                Some(Op::H2EncoderContinuation),
            ),
        ] {
            let before = original.retained_future_test_state();
            if operation.is_some() {
                assert!(
                    scope
                        .reserve_request(AllocationRequest {
                            actual,
                            ipc: IpcCharge::Control
                        })
                        .is_err(),
                    "native source operation cannot be inferred from bare shape"
                );
                assert_eq!(original.retained_future_test_state(), before);
                assert!(
                    reserve(
                        Some(Op::H2PingWake),
                        AllocationRequest {
                            actual,
                            ipc: IpcCharge::Control
                        }
                    )
                    .is_err(),
                    "same layout cannot turn actual Data/control context into Ping17"
                );
                assert_eq!(original.retained_future_test_state(), before);
            }
            let wrong = [bytes::native_funding::IpcSubshare {
                layout_index: 0,
                bytes: 1,
            }];
            assert!(
                reserve(
                    operation,
                    AllocationRequest {
                        actual,
                        ipc: IpcCharge::Subshares(&wrong)
                    }
                )
                .is_err(),
                "fixed Hyper control-only family cannot relabel IPC"
            );
            assert_eq!(original.retained_future_test_state(), before);
            let charge = reserve(operation,AllocationRequest {
                    actual,
                    ipc: IpcCharge::Control,
                })
                .unwrap_or_else(|error|panic!("fixed current family {family}: {error:?}; actual={actual:?}; ping_candidate={:?}",WorkerConnection::known_host_current_ping_ipc_bytes(actual)));
            assert!(original.retained_future_test_state().0 > before.0);
            drop(charge);
            assert_eq!(original.retained_future_test_state(), before);
        }
        for ((actual, ipc), operation) in
            WorkerConnection::known_host_current_ping_requested_layouts()
                .iter()
                .zip([17, 8, 8])
                .zip([Op::H2PingWake, Op::H2PingPayload, Op::H2PingAckStage])
        {
            let before = original.retained_future_test_state();
            assert!(
                reserve(
                    Some(operation),
                    AllocationRequest {
                        actual,
                        ipc: IpcCharge::Control
                    }
                )
                .is_err()
            );
            assert_eq!(original.retained_future_test_state(), before);
            let bare = [bytes::native_funding::IpcSubshare {
                layout_index: 0,
                bytes: ipc,
            }];
            assert!(
                scope
                    .reserve_request(AllocationRequest {
                        actual,
                        ipc: IpcCharge::Subshares(&bare)
                    })
                    .is_err()
            );
            assert!(
                reserve(
                    Some(Op::H2EncoderData),
                    AllocationRequest {
                        actual,
                        ipc: IpcCharge::Subshares(&bare)
                    }
                )
                .is_err(),
                "same shape + wrong source operation cannot select Control money"
            );
            assert_eq!(original.retained_future_test_state(), before);
            let share = [bytes::native_funding::IpcSubshare {
                layout_index: 0,
                bytes: ipc,
            }];
            let charge = reserve(
                Some(operation),
                AllocationRequest {
                    actual,
                    ipc: IpcCharge::Subshares(&share),
                },
            )
            .unwrap();
            drop(charge);
        }
        original.retained_ui_request_box_gone();
        drop(scope);
        assert_eq!(
            original.retained_future_test_state(),
            (0, 0, 0, false),
            "canonical control has not physically retired yet"
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&owner));
        assert!(owner.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
        assert_eq!(
            original.retained_future_test_state(),
            (0, 0, 0, true),
            "actual physical scope/keeper proof seals controls gone"
        );
        assert_eq!(original.snapshot().live, baseline);
        assert!(!original.snapshot().accounting_fault);
        assert!(!HdfsAggregate::global().snapshot().accounting_fault);
    }
}
