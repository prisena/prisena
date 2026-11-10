//! ADR-0266 aggregate-only structural control ownership. No OperationAccount,
//! CALL issuer, IPC allowance, Source, Job, new mutex or connection back-edge.
use crate::hdfs_account::{BudgetFailure, HdfsAggregate, PersistentReservation};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, ConnectionControlScopeRef, Error,
    RequestedLayout, ScopeRef,
};
use prisena_format_plugin_host::{
    NativeConnectionControlHostScope, NativeConnectionControlIdentity,
    NativeConnectionControlScopeKeeper, NativeConnectionControlSourceScope, NativeHostBaseLoan,
    NativeHostBasePayer, WorkerConnection, WorkerConnectionError,
};
use std::{
    alloc::Layout,
    any::Any,
    mem::{self, ManuallyDrop},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type HostResult<T> = Result<T, WorkerConnectionError>;
fn host_error(error: BudgetFailure) -> WorkerConnectionError {
    match error {
        BudgetFailure::Accounting => WorkerConnectionError::ProtocolFailure,
        BudgetFailure::InvalidClaim => WorkerConnectionError::InvalidRequest,
        BudgetFailure::Closed => WorkerConnectionError::FailedPrecondition,
        BudgetFailure::Deadline => WorkerConnectionError::ControlTimeout,
        BudgetFailure::Limit => WorkerConnectionError::CapacityExceeded,
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
fn aggregate_live(aggregate: &'static HdfsAggregate) -> bool {
    !aggregate.snapshot().accounting_fault
}

/// Zero-allocation adapter to the EXISTING aggregate, minted only from the
/// Host's sealed actual connection/epoch identity. This is not another issuer,
/// account, byte pool, reading authority or qualifier. Host keeps its one
/// affine connection/epoch singleton and checks actual source generations.
pub struct HostConnectionControlPayer {
    aggregate: &'static HdfsAggregate,
    identity: NativeConnectionControlIdentity,
}
impl HostConnectionControlPayer {
    /// The opaque identity can be minted only by the existing affine Host owner
    /// after genuine logical owner/epoch and Control/Bulk generation binding.
    /// No Registry allocation, source Scope or new bank is constructed here.
    pub fn from_authenticated_identity(identity: NativeConnectionControlIdentity) -> Self {
        Self {
            aggregate: HdfsAggregate::global(),
            identity,
        }
    }
    /// Bind this SAME aggregate payer to the already stable, original-paid
    /// Registry. Token mismatch refuses before reservation or construction.
    /// Only ADR-0276's exact named structural helpers are selected. Every
    /// actual constructor separately reserves this SAME aggregate before use;
    /// this does not qualify the complete Host source/codec/Reader path.
    pub fn prepare_source_scope(
        &self,
        physical: NativeConnectionControlHostScope,
    ) -> Result<
        NativeConnectionControlSourceScope,
        (WorkerConnectionError, NativeConnectionControlHostScope),
    > {
        if let Err(error) = physical.check_identity(self.identity) {
            return Err((error, physical));
        }
        construct(
            self.aggregate,
            self.identity,
            Families::KnownStructuralSubset,
            physical,
        )
        .map(|(scope, keeper)| NativeConnectionControlSourceScope {
            scope: unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope) },
            keeper,
        })
        .map_err(|(error, token)| (host_error(error), token))
    }
}
/// Actual aggregate persistent debit, with a sealed non-owning identity only.
/// It deliberately contains NO Scope Arc, operation/account or connection. A
/// Registry fee waiting for source-physical retirement must not prevent that
/// source's actual Arc retirement. Unknown Drop preserves the original claim.
pub struct HostConnectionControlLoan {
    identity: NativeConnectionControlIdentity,
    payment: Option<PersistentReservation>,
    unresolved: AtomicBool,
}
impl HostConnectionControlLoan {
    pub(super) fn proves_paid_host_partition(
        &self,
        identity: NativeConnectionControlIdentity,
        layout: Layout,
    ) -> bool {
        self.identity == identity
            && !self.unresolved.load(Ordering::Acquire)
            && WorkerConnection::host_native_base_layout::<Self>().ok() == Some(layout)
            && self.payment.as_ref().is_some_and(|payment| {
                payment.checkpoint().is_ok()
                    && payment.claim().bytes == layout.size()
                    && payment.claim().ipc_bytes == 0
                    && payment.claim().tasks == 0
            })
    }
}
impl NativeHostBaseLoan for HostConnectionControlLoan {
    fn poison_original(&self) {
        self.unresolved.store(true, Ordering::Release);
        if let Some(payment) = &self.payment {
            payment.abandon();
        }
    }
}
impl Drop for HostConnectionControlLoan {
    fn drop(&mut self) {
        let Some(mut payment) = self.payment.take() else {
            return;
        };
        if std::thread::panicking()
            || self.unresolved.load(Ordering::Acquire)
            || payment.checkpoint().is_err()
        {
            payment.abandon();
            mem::forget(payment);
            return;
        }
        // The sole native Host fee release physically unboxes its envelope and
        // frees the actual covered Root/Mutex/Registry/Weak shells first. An
        // unpublished unused reservation also has no constructed owner. The
        // Host's unknown-drop path keeps the WHOLE fee box/loan ManuallyDrop.
        payment.retired_after_owned_drop();
        drop(payment);
    }
}
impl NativeHostBasePayer for HostConnectionControlPayer {
    type Loan = HostConnectionControlLoan;
    fn check_current(&self) -> HostResult<()> {
        if aggregate_live(self.aggregate) {
            Ok(())
        } else {
            Err(WorkerConnectionError::ProtocolFailure)
        }
    }
    fn matches(&self, loan: &dyn Any) -> bool {
        loan.downcast_ref::<HostConnectionControlLoan>()
            .is_some_and(|loan| {
                loan.identity == self.identity
                    && loan.payment.is_some()
                    && !loan.unresolved.load(Ordering::Acquire)
            })
    }
    fn reserve(&self, requested: Layout) -> HostResult<Self::Loan> {
        self.check_current()?;
        // One concrete inventoried empty Host root/control family, with this
        // actual loan type's complete OriginalFee/Registry/Weak layouts. No
        // arbitrary Layout, generic F/T or Control label can select this payer.
        if requested != WorkerConnection::host_native_base_layout::<HostConnectionControlLoan>()?
            && requested
                != WorkerConnection::job_changes_watch_source_layout::<HostConnectionControlLoan>()?
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let payment = self
            .aggregate
            .reserve_persistent_owned(requested)
            .map_err(host_error)?;
        Ok(HostConnectionControlLoan {
            identity: self.identity,
            payment: Some(payment),
            unresolved: AtomicBool::new(false),
        })
    }
}

#[derive(Clone, Copy)]
enum Families {
    KnownStructuralSubset,
    #[cfg(test)]
    Closed,
    #[cfg(test)]
    SystemControlFixture,
}
impl Families {
    fn matches(self, _actual: &[RequestedLayout]) -> bool {
        match self {
            // Concrete named inherited Tonic default-driver/Buffer Handle and
            // fixed pointer queue/acquire constructors only. Full Source/codec,
            // arbitrary connector/F/T and all current/error families stay closed.
            Self::KnownStructuralSubset => {
                WorkerConnection::matches_known_host_connection_layouts(_actual)
            }
            #[cfg(test)]
            Self::Closed => false,
            #[cfg(test)]
            Self::SystemControlFixture => {
                use bytes::native_funding::Role;
                let actual = _actual;
                actual.len() == 2
                    && actual[0].role == Role::Backing
                    && actual[0].layout == Layout::new::<FixtureControl>()
                    && actual[1].role == Role::Invoice
                    && actual[1].layout == Layout::new::<FixtureInvoice>()
            }
        }
    }
}
struct Scope<I> {
    aggregate: &'static HdfsAggregate,
    _identity: I,
    closed: AtomicBool,
    families: Families,
}
struct ChargeOwner<I> {
    scope: Option<Arc<Scope<I>>>,
    payment: Option<PersistentReservation>,
}
// SAFETY: exact source-selected structural requests only, zero IPC, no data
// family or unknown generic layout. Full allocator and actual charge Box paid
// by the same existing aggregate before constructor; no new allowance/account.
unsafe impl<I: Copy + Eq + Send + Sync + 'static> AllocationScope for Scope<I> {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if request.total_ipc_bytes()? != 0 || !self.families.matches(request.actual) {
            return Err(Error::ScopeMismatch);
        }
        if self.closed.load(Ordering::Acquire) || !aggregate_live(self.aggregate) {
            return Err(Error::Refused);
        }
        let mut bytes = Layout::new::<ChargeOwner<I>>().size();
        for requested in request.actual {
            bytes = bytes
                .checked_add(requested.layout.size())
                .ok_or(Error::Capacity)?;
        }
        let layout = Layout::from_size_align(bytes, 1).map_err(|_| Error::Capacity)?;
        let mut payment = self
            .aggregate
            .reserve_persistent_owned(layout)
            .map_err(|_| Error::Refused)?;
        // Closing can race the real aggregate reservation. Nothing was created
        // or published yet, so this exact unused reservation can retire.
        if self.closed.load(Ordering::Acquire) {
            payment.retired_after_owned_drop();
            drop(payment);
            return Err(Error::Refused);
        }
        let owner = Box::new(ChargeOwner {
            scope: Some(self),
            payment: Some(payment),
        });
        #[cfg(test)]
        LAST_CHARGE.store(&*owner as *const ChargeOwner<I> as usize, Ordering::SeqCst);
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
// SAFETY: all selected source backing and shells must already have physically
// freed when its Charge is destroyed. This exact ChargeOwner Box is unboxed
// before its real original reservation; no inner Drop is a refund fact.
unsafe impl<I: Copy + Eq + Send + Sync + 'static> AllocationOwner for ChargeOwner<I> {
    fn destroy(self: Box<Self>) {
        let owner = ManuallyDrop::new(self); // protect WHOLE allocation on panic
        let scope = owner.scope.as_ref().expect("actual base source");
        if std::thread::panicking() || !aggregate_live(scope.aggregate) {
            if let Some(payment) = &owner.payment {
                payment.abandon();
            }
            return;
        }
        let mut owner = unbox(ManuallyDrop::into_inner(owner));
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        if CHECK_CHARGE.load(Ordering::Acquire) {
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        }
        let scope = owner.scope.take();
        let mut payment = owner.payment.take().expect("actual base debit");
        drop(owner);
        drop(scope);
        payment.retired_after_owned_drop();
        drop(payment);
    }
}
trait PhysicalSink<I>: Send + 'static {
    fn identity(&self) -> I;
    fn consume(self);
}
impl PhysicalSink<NativeConnectionControlIdentity> for NativeConnectionControlHostScope {
    fn identity(&self) -> NativeConnectionControlIdentity {
        self.identity()
    }
    fn consume(self) {
        unsafe { self.physically_retired() };
    }
}
struct Keeper<I, P> {
    scope: Option<Arc<Scope<I>>>,
    physical: Option<P>,
    construction: Option<PersistentReservation>,
}
impl<I, P> Drop for Keeper<I, P> {
    fn drop(&mut self) {
        // Host's owning wrapper must preserve the WHOLE Keeper Box before
        // poisoning. This defensive inner path still never manufactures credit.
        if let Some(payment) = self.construction.take() {
            payment.abandon();
            mem::forget(payment);
        }
        mem::forget(self.scope.take());
        mem::forget(self.physical.take());
    }
}
impl<I: Copy + Eq + Send + Sync + 'static, P: PhysicalSink<I>> Keeper<I, P> {
    fn consume(self: Box<Self>) -> Result<(), Box<Self>> {
        let mut owner = ManuallyDrop::new(self); // panic retains complete BridgeBox
        let Some(scope) = owner.scope.as_ref() else {
            return Err(ManuallyDrop::into_inner(owner));
        };
        scope.closed.store(true, Ordering::Release);
        if !aggregate_live(scope.aggregate) {
            return Err(ManuallyDrop::into_inner(owner));
        }
        let scope = owner.scope.take().expect("canonical base Arc");
        let _scope = match Arc::try_unwrap(scope) {
            Ok(scope) => scope,
            Err(scope) => {
                owner.scope = Some(scope);
                return Err(ManuallyDrop::into_inner(owner));
            }
        };
        // Consuming try_unwrap already freed the actual Arc; its plain
        // value has no owning Drop, and no Weak is exported.
        let mut owner = unbox(ManuallyDrop::into_inner(owner)); // BridgeBox free
        let physical = owner.physical.take().expect("genuine Host physical token");
        let construction = ManuallyDrop::new(
            owner
                .construction
                .take()
                .expect("actual construction debit"),
        );
        drop(owner);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| physical.consume()));
        if let Err(panic) = outcome {
            construction.abandon();
            std::panic::resume_unwind(panic);
        }
        let mut construction = ManuallyDrop::into_inner(construction);
        construction.retired_after_owned_drop();
        drop(construction);
        Ok(())
    }
}
// SAFETY: only the consuming above path physically frees the actual canonical
// Scope Arc and BridgeBox before invoking the genuine Host token. Err returns
// the SAME complete Box. It creates no CALL or Worker retirement receipt.
unsafe impl<I: Copy + Eq + Send + Sync + 'static, P: PhysicalSink<I>>
    NativeConnectionControlScopeKeeper for Keeper<I, P>
{
    fn try_retire(self: Box<Self>) -> Result<(), Box<dyn NativeConnectionControlScopeKeeper>> {
        self.consume()
            .map_err(|owner| owner as Box<dyn NativeConnectionControlScopeKeeper>)
    }
    fn poison_original(&self) {
        if let Some(payment) = &self.construction {
            payment.abandon();
        }
    }
}
type Construction<I, P> = Result<(ScopeRef, Box<Keeper<I, P>>), (BudgetFailure, P)>;
fn construct<I: Copy + Eq + Send + Sync + 'static, P: PhysicalSink<I>>(
    aggregate: &'static HdfsAggregate,
    identity: I,
    families: Families,
    physical: P,
) -> Construction<I, P> {
    if physical.identity() != identity {
        return Err((BudgetFailure::InvalidClaim, physical));
    }
    let (arc, _) = match Layout::new::<[usize; 2]>().extend(Layout::new::<Scope<I>>()) {
        Ok(v) => v,
        Err(_) => return Err((BudgetFailure::Limit, physical)),
    };
    let bytes = match arc
        .pad_to_align()
        .size()
        .checked_add(Layout::new::<Keeper<I, P>>().size())
    {
        Some(v) => v,
        None => return Err((BudgetFailure::Limit, physical)),
    };
    let layout = match Layout::from_size_align(bytes, 1) {
        Ok(v) => v,
        Err(_) => return Err((BudgetFailure::Limit, physical)),
    };
    let construction = match aggregate.reserve_persistent_owned(layout) {
        Ok(v) => v,
        Err(e) => return Err((e, physical)),
    };
    let scope = Arc::new(Scope {
        aggregate,
        _identity: identity,
        closed: AtomicBool::new(false),
        families,
    });
    let keeper = Box::new(Keeper {
        scope: Some(scope.clone()),
        physical: Some(physical),
        construction: Some(construction),
    });
    Ok((unsafe { ScopeRef::from_prepaid_scope(scope) }, keeper))
}

#[cfg(test)]
struct FixtureControl {
    _state: std::sync::atomic::AtomicUsize,
}
#[cfg(test)]
struct FixtureInvoice {
    _generation: u64,
}
#[cfg(test)]
static LAST_CHARGE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(all(test, not(feature = "storage-browser-measurements")))]
static CHECK_CHARGE: AtomicBool = AtomicBool::new(false);

impl prisena_format_plugin_host::NativeConnectionControlFunding for HostConnectionControlPayer {
    fn connection_identity(&self) -> NativeConnectionControlIdentity {
        self.identity
    }
    fn prepare_connection_source_scope(
        &self,
        physical: NativeConnectionControlHostScope,
    ) -> Result<
        NativeConnectionControlSourceScope,
        (WorkerConnectionError, NativeConnectionControlHostScope),
    > {
        self.prepare_source_scope(physical)
    }
}
impl HostConnectionControlPayer {
    /// Actual production entry from the supervised two-origin connection into
    /// the existing aggregate and same fixed Host base slot. No Ready/IO is
    /// emitted and original preparation-owner binding remains independently required.
    pub fn prepare_connection(
        connection: &WorkerConnection,
    ) -> HostResult<ConnectionControlScopeRef> {
        let identity = connection.native_connection_control_identity()?;
        let payer = Self::from_authenticated_identity(identity);
        let scope = connection.prepare_native_connection_control_base(&payer)?;
        connection.adopt_job_changes_watch(&payer)?;
        Ok(scope)
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
mod financial_test;

/// SAME already-reserved Host root invoice, moved out of its before-spawn
/// process lease. No new issuer/debit/Source or physical identity is invented.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrepaidHostRole {
    Root,
    JobChanges,
}
pub(super) struct PrepaidHostConnectionControlPayer {
    // This role comes from the two fixed source constructors below, never a
    // Layout/amount/peer label. Each instance owns exactly one original loan.
    role: PrepaidHostRole,
    payer: HostConnectionControlPayer,
    initial: std::cell::RefCell<Option<PersistentReservation>>,
}
impl PrepaidHostConnectionControlPayer {
    pub(super) fn new(
        identity: NativeConnectionControlIdentity,
        payment: PersistentReservation,
    ) -> Self {
        Self {
            role: PrepaidHostRole::Root,
            payer: HostConnectionControlPayer::from_authenticated_identity(identity),
            initial: std::cell::RefCell::new(Some(payment)),
        }
    }
    pub(super) fn job_changes(
        identity: NativeConnectionControlIdentity,
        payment: PersistentReservation,
    ) -> Self {
        Self {
            role: PrepaidHostRole::JobChanges,
            payer: HostConnectionControlPayer::from_authenticated_identity(identity),
            initial: std::cell::RefCell::new(Some(payment)),
        }
    }
}
// A loan still in this private slot has NEVER been issued to a source owner.
// Issued/unknown Root debt is absent from the slot and is never credited here.
impl Drop for PrepaidHostConnectionControlPayer {
    fn drop(&mut self) {
        if let Some(mut payment) = self.initial.get_mut().take() {
            if std::thread::panicking() || payment.checkpoint().is_err() {
                payment.abandon();
                std::mem::forget(payment);
            } else {
                payment.retired_after_owned_drop();
                drop(payment);
            }
        }
    }
}
impl NativeHostBasePayer for PrepaidHostConnectionControlPayer {
    type Loan = HostConnectionControlLoan;
    fn check_current(&self) -> HostResult<()> {
        self.payer.check_current()
    }
    fn matches(&self, loan: &dyn Any) -> bool {
        self.payer.matches(loan)
    }
    fn reserve(&self, requested: Layout) -> HostResult<Self::Loan> {
        self.check_current()?;
        let expected = match self.role {
            PrepaidHostRole::Root => {
                WorkerConnection::host_native_base_layout::<HostConnectionControlLoan>()?
            }
            PrepaidHostRole::JobChanges => {
                WorkerConnection::job_changes_watch_source_layout::<HostConnectionControlLoan>()?
            }
        };
        if requested != expected {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let payment = self
            .initial
            .borrow_mut()
            .take()
            .ok_or(WorkerConnectionError::Conflict)?;
        if payment.checkpoint().is_err()
            || payment.claim().bytes != requested.size()
            || payment.claim().ipc_bytes != 0
        {
            payment.abandon();
            std::mem::forget(payment);
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(HostConnectionControlLoan {
            identity: self.payer.identity,
            payment: Some(payment),
            unresolved: AtomicBool::new(false),
        })
    }
}
impl prisena_format_plugin_host::NativeConnectionControlFunding
    for PrepaidHostConnectionControlPayer
{
    fn connection_identity(&self) -> NativeConnectionControlIdentity {
        self.payer.identity
    }
    fn prepare_connection_source_scope(
        &self,
        physical: NativeConnectionControlHostScope,
    ) -> Result<
        NativeConnectionControlSourceScope,
        (WorkerConnectionError, NativeConnectionControlHostScope),
    > {
        if self.role != PrepaidHostRole::Root {
            return Err((WorkerConnectionError::PermissionDenied, physical));
        }
        self.payer.prepare_source_scope(physical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    use bytes::native_funding::{IpcCharge, IpcSubshare, Role};
    struct Observed {
        identity: u64,
        aggregate: &'static HdfsAggregate,
    }
    impl PhysicalSink<u64> for Observed {
        fn identity(&self) -> u64 {
            self.identity
        }
        fn consume(self) {
            #[cfg(not(feature = "storage-browser-measurements"))]
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            assert!(self.aggregate.snapshot().live.bytes > 0);
        }
    }
    fn fixture(families: Families) -> (ScopeRef, Box<Keeper<u64, Observed>>) {
        let a = HdfsAggregate::global();
        construct(
            a,
            7,
            families,
            Observed {
                identity: 7,
                aggregate: a,
            },
        )
        .unwrap_or_else(|_| panic!("real aggregate base payment"))
    }
    fn actual() -> [RequestedLayout; 2] {
        [
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<FixtureControl>(),
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<FixtureInvoice>(),
            },
        ]
    }
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn controls(owner: &Keeper<u64, Observed>) -> [(usize, Layout); 2] {
        let scope = owner.scope.as_ref().unwrap();
        let (layout, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope<u64>>())
            .unwrap();
        [
            (Arc::as_ptr(scope) as usize - offset, layout.pad_to_align()),
            (
                owner as *const Keeper<u64, Observed> as usize,
                Layout::new::<Keeper<u64, Observed>>(),
            ),
        ]
    }
    #[test]
    fn one_base_survives_129_independent_calls_without_another_base_or_operation() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let before = a.snapshot().live;
        let (scope, keeper) = fixture(Families::SystemControlFixture);
        let baseline = a.snapshot().live;
        assert_eq!(baseline.ipc_bytes, before.ipc_bytes);
        assert_eq!(baseline.tasks, before.tasks);
        assert_eq!(baseline.readers, before.readers);
        assert_eq!(baseline.retained_bytes, before.retained_bytes);
        for _ in 0..129 {
            // Ordinary per-CALL account fixture remains separate; this base
            // constructor never creates or retains an OperationAccount.
            let current = a
                .begin_host_operation(
                    std::time::Instant::now() + std::time::Duration::from_secs(15),
                )
                .unwrap();
            let bytes = current.reserve_owned(32).unwrap();
            drop(bytes);
            drop(current);
            assert_eq!(a.snapshot().live, baseline);
        }
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
        assert_eq!(a.snapshot().live, before);
    }
    #[test]
    fn known_host_family_dispatch_never_accepts_current_or_arbitrary_layout_and_ipc() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let before = a.snapshot().live;
        let (scope, keeper) = fixture(Families::KnownStructuralSubset);
        let unknown = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<[u8; 128]>(),
        }];
        let after_shell = a.snapshot().live;
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &unknown,
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        assert_eq!(a.snapshot().live, after_shell);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
        assert_eq!(a.snapshot().live, before);
    }

    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn actual_receive_and_send_slot_eight_pay_and_grow_sixteen_refuses_before_constructor() {
        let _serial = TEST_LOCK.blocking_lock();
        // This is the real canonical aggregate/source-scope financial gate,
        // not a native Reader/connection/profile or a private h2 object ctor.
        // Exact destination storage is allocated with each source Layout and
        // System-freed before the genuine same-source charge may retire.
        struct Destination {
            pointer: std::ptr::NonNull<u8>,
            layout: Layout,
        }
        impl Destination {
            fn after_payment(layout: Layout) -> Self {
                assert!(layout.size() != 0);
                // SAFETY: this exact nonzero source Layout was prepaid by the
                // live charge above. Raw uninitialized storage is never read
                // or treated as an initialized private h2 Slot/Invoice value.
                let pointer = std::ptr::NonNull::new(unsafe { std::alloc::alloc(layout) })
                    .expect("paid financial destination");
                Self { pointer, layout }
            }
        }
        impl Drop for Destination {
            fn drop(&mut self) {
                // SAFETY: this is the same unique raw allocation and exact
                // checked Layout; it was never exposed or dereferenced.
                unsafe { std::alloc::dealloc(self.pointer.as_ptr(), self.layout) };
            }
        }
        let aggregate = HdfsAggregate::global();
        let before = aggregate.snapshot().live;
        let (scope, keeper) = fixture(Families::KnownStructuralSubset);
        let baseline = aggregate.snapshot().live;
        let families = [
            (
                "receive",
                WorkerConnection::known_frame_buffer_requested_layouts(8).unwrap(),
            ),
            (
                "send",
                WorkerConnection::known_send_frame_buffer_requested_layouts(8).unwrap(),
            ),
        ];
        for (label, actual) in families {
            let charge = scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                })
                .expect("actual eight-slot source request");
            let destinations = actual.map(|part| Destination::after_payment(part.layout));
            crate::retained_ingress_allocator::watch_all(&[
                (
                    LAST_CHARGE.load(Ordering::SeqCst),
                    Layout::new::<ChargeOwner<u64>>(),
                ),
                (
                    destinations[0].pointer.as_ptr() as usize,
                    destinations[0].layout,
                ),
                (
                    destinations[1].pointer.as_ptr() as usize,
                    destinations[1].layout,
                ),
            ]);
            CHECK_CHARGE.store(true, Ordering::Release);
            drop(destinations);
            drop(charge);
            CHECK_CHARGE.store(false, Ordering::Release);
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            crate::retained_ingress_allocator::clear();
            assert_eq!(aggregate.snapshot().live, baseline);
            let mut grown = actual;
            grown[0].layout = Layout::from_size_align(
                actual[0].layout.size().checked_mul(2).unwrap(),
                actual[0].layout.align(),
            )
            .unwrap();
            // Real ensure_slot doubles ONLY the Slot array and keeps this
            // same private invoice type. The complete OR-family gate, rather
            // than a shape-specific source helper, must reject it before alloc.
            let allocations = crate::retained_ingress_allocator::allocations();
            assert!(
                scope
                    .reserve_request(AllocationRequest {
                        actual: &grown,
                        ipc: IpcCharge::Control,
                    })
                    .is_err(),
                "{label} actual source must refuse grow-to-sixteen"
            );
            assert_eq!(
                crate::retained_ingress_allocator::allocations(),
                allocations
            );
            assert_eq!(aggregate.snapshot().live, baseline);
        }
        drop(scope);
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        crate::retained_ingress_allocator::clear();
        assert_eq!(aggregate.snapshot().live, before);
    }
    #[test]
    fn payload_ipc_unknown_family_and_closed_base_refuse_before_constructor() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let (scope, keeper) = fixture(Families::SystemControlFixture);
        let baseline = a.snapshot().live;
        let actual = actual();
        let ipc = [IpcSubshare {
            layout_index: 0,
            bytes: 1,
        }];
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Subshares(&ipc)
                })
                .is_err()
        );
        assert!(scope.reserve(&actual).is_err());
        let unknown = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<[u8; 256]>(),
        }];
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &unknown,
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        assert_eq!(a.snapshot().live, baseline);
        let keeper = match keeper.consume() {
            Err(keeper) => keeper,
            Ok(()) => panic!("live actual ScopeRef"),
        };
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn actual_source_charge_box_backings_scope_arc_and_bridge_free_before_credit() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let before = a.snapshot().live;
        let (scope, keeper) = fixture(Families::SystemControlFixture);
        let base = a.snapshot().live;
        let actual = actual();
        let charge = scope
            .reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            })
            .unwrap();
        let backing = Box::new(FixtureControl {
            _state: std::sync::atomic::AtomicUsize::new(1),
        });
        let invoice = Box::new(FixtureInvoice { _generation: 2 });
        assert_eq!(backing._state.load(Ordering::SeqCst), 1);
        assert_eq!(invoice._generation, 2);
        crate::retained_ingress_allocator::watch_all(&[
            (
                LAST_CHARGE.load(Ordering::SeqCst),
                Layout::new::<ChargeOwner<u64>>(),
            ),
            (
                &*backing as *const FixtureControl as usize,
                Layout::new::<FixtureControl>(),
            ),
            (
                &*invoice as *const FixtureInvoice as usize,
                Layout::new::<FixtureInvoice>(),
            ),
        ]);
        CHECK_CHARGE.store(true, Ordering::Release);
        drop(backing);
        drop(invoice);
        drop(charge);
        CHECK_CHARGE.store(false, Ordering::Release);
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        crate::retained_ingress_allocator::clear();
        assert_eq!(a.snapshot().live, base);
        drop(scope);
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        crate::retained_ingress_allocator::clear();
        assert_eq!(a.snapshot().live, before);
    }
    #[test]
    fn aggregate_pressure_refuses_before_actual_source_owner_box_constructor() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let (scope, keeper) = fixture(Families::SystemControlFixture);
        let baseline = a.snapshot().live;
        // Accounting-only unused fill; no backing or transport is constructed.
        let remaining = 256 * 1024 * 1024 - baseline.bytes;
        let mut fill = a
            .reserve_persistent_owned(Layout::from_size_align(remaining, 1).unwrap())
            .unwrap();
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual(),
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        fill.retired_after_owned_drop();
        drop(fill);
        assert_eq!(a.snapshot().live, baseline);
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn poison_preserves_complete_real_charge_and_keeper_boxes() {
        const MODE: &str = "PRISENA_CONNECTION_BASE_POISON";
        if std::env::var_os(MODE).is_some() {
            let _serial = TEST_LOCK.blocking_lock();
            let a = HdfsAggregate::global();
            let (scope, keeper) = fixture(Families::SystemControlFixture);
            let charge = scope
                .reserve_request(AllocationRequest {
                    actual: &actual(),
                    ipc: IpcCharge::Control,
                })
                .unwrap();
            let held = a.snapshot().live;
            keeper.poison_original();
            drop(charge);
            assert_eq!(a.snapshot().live, held);
            let keeper = match keeper.consume() {
                Err(v) => v,
                Ok(()) => panic!("poison cannot retire base"),
            };
            drop(scope);
            // Host's actual opaque owner protects the whole Box before poison.
            let keeper = ManuallyDrop::new(keeper);
            keeper.poison_original();
            assert_eq!(a.snapshot().live, held);
            assert!(a.snapshot().accounting_fault);
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "host::connection_control_base::tests::poison_preserves_complete_real_charge_and_keeper_boxes", "--test-threads=1"])
            .env(MODE, "1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if std::time::Instant::now() >= until {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("isolated base poison timeout");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    #[test]
    fn foreign_identity_and_closed_production_census_never_reserve_or_allocate() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global();
        let before = a.snapshot().live;
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        let result = construct(
            a,
            7u64,
            Families::Closed,
            Observed {
                identity: 8,
                aggregate: a,
            },
        );
        assert!(matches!(result, Err((BudgetFailure::InvalidClaim, _))));
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        assert_eq!(a.snapshot().live, before);
        let (scope, keeper) = fixture(Families::Closed);
        assert!(
            scope
                .reserve_request(AllocationRequest {
                    actual: &actual(),
                    ipc: IpcCharge::Control
                })
                .is_err()
        );
        drop(scope);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&controls(&keeper));
        assert!(keeper.consume().is_ok());
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
}
