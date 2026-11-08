use super::*;
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
};

// Called by the existing test System allocator, after System::dealloc. These
// exact pointer observations prove physical shells, not merely owner Drop.
static POINTERS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static FREED: [AtomicBool; 4] = [const { AtomicBool::new(false) }; 4];
thread_local! {
    static WATCH_ALLOCATION: Cell<bool> = const { Cell::new(false) };
    static ORIGINAL_PAID: Cell<bool> = const { Cell::new(false) };
}
static UNPAID_CONSTRUCTOR: AtomicBool = AtomicBool::new(false);
static PAID_TRACKING_CONSTRUCTORS: AtomicUsize = AtomicUsize::new(0);
static NATIVE_MUTEX_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn observe_allocation(layout: Layout) {
    if !WATCH_ALLOCATION.try_with(Cell::get).unwrap_or(false) {
        return;
    }
    let native_mutex = layout == Layout::new::<libc::pthread_mutex_t>();
    let tracking =
        layout == Layout::new::<Registry>() || layout == Layout::new::<OriginalFee<Loan>>();
    if native_mutex {
        NATIVE_MUTEX_ALLOCATIONS.fetch_add(1, Ordering::AcqRel);
    }
    if tracking {
        PAID_TRACKING_CONSTRUCTORS.fetch_add(1, Ordering::AcqRel);
    }
    if (native_mutex || tracking) && !ORIGINAL_PAID.try_with(Cell::get).unwrap_or(false) {
        UNPAID_CONSTRUCTOR.store(true, Ordering::Release);
    }
}
pub(crate) fn observe_deallocation(pointer: usize) {
    for (watch, freed) in POINTERS.iter().zip(&FREED) {
        if watch.load(Ordering::Acquire) == pointer {
            freed.store(true, Ordering::Release);
        }
    }
}
struct Watch;
impl Watch {
    fn new(pointers: [usize; 4]) -> Self {
        for ((watch, freed), pointer) in POINTERS.iter().zip(&FREED).zip(pointers) {
            freed.store(false, Ordering::Release);
            watch.store(pointer, Ordering::Release);
        }
        Self
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        for pointer in &POINTERS {
            pointer.store(0, Ordering::Release);
        }
    }
}
#[derive(Default)]
pub(crate) struct Original {
    debits: AtomicUsize,
    live: AtomicUsize,
    released: AtomicUsize,
    poisoned: AtomicUsize,
    fail: AtomicBool,
    closed: AtomicBool,
    verify_physical: AtomicBool,
    panic_poison: AtomicBool,
    panic_release: AtomicBool,
    requested: AtomicU64,
}
pub(crate) struct Loan(Arc<Original>);
impl NativeHostBaseLoan for Loan {
    fn poison_original(&self) {
        self.0.poisoned.fetch_add(1, Ordering::AcqRel);
        assert!(
            !self.0.panic_poison.load(Ordering::Acquire),
            "injected original callback panic"
        );
    }
}
impl Drop for Loan {
    fn drop(&mut self) {
        if self.0.verify_physical.load(Ordering::Acquire) {
            assert!(
                FREED.iter().all(|flag| flag.load(Ordering::Acquire)),
                "original fee returned before outer/inner/registry/fee System deallocation"
            );
        }
        self.0.live.fetch_sub(1, Ordering::AcqRel);
        self.0.released.fetch_add(1, Ordering::AcqRel);
        assert!(
            !self.0.panic_release.load(Ordering::Acquire),
            "injected loan destructor panic"
        );
    }
}
impl NativeHostBasePayer for Arc<Original> {
    type Loan = Loan;
    fn check_current(&self) -> Result<()> {
        if self.closed.load(Ordering::Acquire) {
            Err(Error::Conflict)
        } else {
            Ok(())
        }
    }
    fn matches(&self, loan: &dyn Any) -> bool {
        loan.downcast_ref::<Loan>()
            .is_some_and(|loan| Arc::ptr_eq(&loan.0, self))
    }
    fn reserve(&self, requested: Layout) -> Result<Loan> {
        self.requested
            .store(requested.size() as u64, Ordering::Release);
        if self.fail.load(Ordering::Acquire) {
            return Err(Error::CapacityExceeded);
        }
        ORIGINAL_PAID.with(|paid| paid.set(true));
        self.debits.fetch_add(1, Ordering::AcqRel);
        self.live.fetch_add(1, Ordering::AcqRel);
        Ok(Loan(self.clone()))
    }
}
fn owner() -> NativeHostBaseOwner {
    NativeHostBaseOwner::new_non_hdfs(super::super::tests::reader_cleanup_test_connection())
        .unwrap()
}
fn arc_pointer<T>(arc: &Arc<T>) -> usize {
    let (_, offset) = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap();
    Arc::as_ptr(arc) as usize - offset
}
// Share the existing physical-allocator observer's serialization; tests in the
// older retirement module can run concurrently without overwriting watches.
pub(crate) fn serial() -> std::sync::MutexGuard<'static, ()> {
    super::super::retirement::tests::watch_two(0, 0)
}

#[test]
fn original_payment_precedes_every_hdfs_registry_fee_weak_and_lazy_native_control() {
    let _serial = serial();
    let owner = owner();
    assert!(
        owner
            .inner
            .native_host_base
            .registry
            .load(Ordering::Acquire)
            .is_null()
    );
    assert_eq!(Arc::weak_count(owner.root.as_ref().unwrap()), 0);
    assert_eq!(Arc::weak_count(&owner.inner), 0);
    let original = Arc::new(Original::default());
    original.fail.store(true, Ordering::Release);
    ORIGINAL_PAID.with(|paid| paid.set(false));
    UNPAID_CONSTRUCTOR.store(false, Ordering::Release);
    WATCH_ALLOCATION.with(|watch| watch.set(true));
    let before = NATIVE_MUTEX_ALLOCATIONS.load(Ordering::Acquire);
    assert_eq!(
        owner.adopt_host_native_base(&original),
        Err(Error::CapacityExceeded)
    );
    WATCH_ALLOCATION.with(|watch| watch.set(false));
    assert_eq!(NATIVE_MUTEX_ALLOCATIONS.load(Ordering::Acquire), before);
    assert!(
        owner
            .inner
            .native_host_base
            .registry
            .load(Ordering::Acquire)
            .is_null()
    );
    assert_eq!(Arc::weak_count(owner.root.as_ref().unwrap()), 0);
    assert_eq!(Arc::weak_count(&owner.inner), 0);
    assert_eq!(original.live.load(Ordering::Acquire), 0);
    let exact = arc_layout::<WorkerConnection>().unwrap().size()
        + arc_layout::<ConnectionInner>().unwrap().size()
        + Layout::new::<Registry>().size()
        + Layout::new::<OriginalFee<Loan>>().size()
        + 8 * Layout::new::<libc::pthread_mutex_t>().size()
        // The connection-wide changes Sender now has its own outside Arc;
        // measure that real source shell independently of invoice::<Loan>().
        + arc_layout::<super::super::native_job_changes::Sender>().unwrap().size();
    assert_eq!(original.requested.load(Ordering::Acquire), exact as u64);
    original.fail.store(false, Ordering::Release);
    let before = PAID_TRACKING_CONSTRUCTORS.load(Ordering::Acquire);
    WATCH_ALLOCATION.with(|watch| watch.set(true));
    owner.adopt_host_native_base(&original).unwrap();
    WATCH_ALLOCATION.with(|watch| watch.set(false));
    assert!(PAID_TRACKING_CONSTRUCTORS.load(Ordering::Acquire) >= before + 2);
    assert!(!UNPAID_CONSTRUCTOR.load(Ordering::Acquire));
}

#[test]
fn different_originals_pay_full_actual_invoice_and_same_original_reuses_without_quota() {
    let _serial = serial();
    let mut owner = owner();
    let first = Arc::new(Original::default());
    let second = Arc::new(Original::default());
    owner.adopt_host_native_base(&first).unwrap();
    first.fail.store(true, Ordering::Release);
    owner.adopt_host_native_base(&first).unwrap();
    owner.adopt_host_native_base(&second).unwrap();
    assert_eq!(first.debits.load(Ordering::Acquire), 1);
    assert_eq!(second.debits.load(Ordering::Acquire), 1);
    assert_eq!(
        first.requested.load(Ordering::Acquire),
        second.requested.load(Ordering::Acquire)
    );
    // Physical cleanup is independent of live-source/admission validity.
    first.closed.store(true, Ordering::Release);
    second.closed.store(true, Ordering::Release);
    owner.try_retire().unwrap();
    assert_eq!(first.live.load(Ordering::Acquire), 0);
    assert_eq!(second.live.load(Ordering::Acquire), 0);
}

#[test]
fn actual_system_deallocator_observes_outer_inner_final_weak_registry_and_fee_before_refund() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    let registry = owner
        .inner
        .native_host_base
        .registry
        .load(Ordering::Acquire);
    let fee = unsafe { &*registry }.fees.as_deref().unwrap();
    let _watch = Watch::new([
        arc_pointer(owner.root.as_ref().unwrap()),
        arc_pointer(&owner.inner),
        registry as usize,
        fee as *const dyn Fee as *const () as usize,
    ]);
    original.verify_physical.store(true, Ordering::Release);
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn borrowed_outer_strong_inner_clone_and_weak_aliases_each_preserve_original_debt() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    let outer = owner.alias();
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    let weak_outer = Arc::downgrade(&outer);
    drop(outer);
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    drop(weak_outer);
    let inner_clone = WorkerConnection::clone(&owner);
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    drop(inner_clone);
    let weak_inner = Arc::downgrade(&owner.inner);
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    assert_eq!(original.live.load(Ordering::Acquire), 1);
    drop(weak_inner);
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn actual_kept_monitor_handle_requires_join_not_lane_abort_or_empty_weak_count() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    let weak = Arc::downgrade(&owner.inner);
    let (finish, wait) = std::sync::mpsc::sync_channel(0);
    owner
        .inner
        .native_host_threads
        .start(HostThreadRole::Control, move || {
            wait.recv().unwrap();
            drop(weak);
        })
        .unwrap();
    owner.abort();
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    assert_eq!(original.released.load(Ordering::Acquire), 0);
    finish.send(()).unwrap();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    assert!(
        owner
            .inner
            .native_host_threads
            .state
            .lock()
            .unwrap()
            .handles
            .iter()
            .all(Option::is_none)
    );
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn poisoned_control_and_panicking_original_callback_preserve_real_debt() {
    let _serial = serial();
    let owner = owner();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = owner.inner.control.lock().unwrap();
        panic!("injected native mutex poison");
    }));
    let original = Arc::new(Original::default());
    original.panic_poison.store(true, Ordering::Release);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || owner.adopt_host_native_base(&original)
        ))
        .is_err()
    );
    drop(owner);
    assert_eq!(original.poisoned.load(Ordering::Acquire), 1);
    assert_eq!(original.released.load(Ordering::Acquire), 0);
    assert_eq!(original.live.load(Ordering::Acquire), 1);
}

#[test]
fn panicking_consumed_loan_callback_cannot_double_consume_root_or_release_later_fee_boxes() {
    let _serial = serial();
    let mut owner = owner();
    let first = Arc::new(Original::default());
    let last = Arc::new(Original::default());
    owner.adopt_host_native_base(&first).unwrap();
    owner.adopt_host_native_base(&last).unwrap();
    last.panic_release.store(true, Ordering::Release);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| owner.try_retire())).is_err());
    assert!(owner.root.is_none());
    drop(owner);
    assert_eq!(last.released.load(Ordering::Acquire), 1);
    assert_eq!(first.released.load(Ordering::Acquire), 0);
    assert_eq!(first.live.load(Ordering::Acquire), 1);
}

#[test]
fn unknown_owner_binding_refuses_adoption_and_ordinary_drop_has_no_hdfs_storage() {
    let _serial = serial();
    let connection = super::super::tests::reader_cleanup_test_connection();
    let original = Arc::new(Original::default());
    assert_eq!(
        connection.adopt_host_native_base(&original),
        Err(Error::FailedPrecondition)
    );
    assert_eq!(original.debits.load(Ordering::Acquire), 0);
    let owner = NativeHostBaseOwner::new_non_hdfs(connection).unwrap();
    assert!(
        owner
            .inner
            .native_host_base
            .registry
            .load(Ordering::Acquire)
            .is_null()
    );
    let duplicate = WorkerConnection::clone(&owner);
    assert!(NativeHostBaseOwner::new_non_hdfs(duplicate).is_err());
    drop(owner);
    assert_eq!(original.debits.load(Ordering::Acquire), 0);
}

#[test]
fn ordinary_owner_destruction_closes_the_raw_outer_binding_before_later_clone_adoption() {
    let _serial = serial();
    let owner = owner();
    let later = WorkerConnection::clone(&owner);
    drop(owner);
    let original = Arc::new(Original::default());
    assert_eq!(
        later.adopt_host_native_base(&original),
        Err(Error::FailedPrecondition)
    );
    assert_eq!(original.debits.load(Ordering::Acquire), 0);
}

#[test]
fn real_job_channel_reader_stops_and_joins_before_actual_connection_body_refund() {
    let _serial = serial();
    let mut owner = owner();
    // Real existing JobChannel::open/RunJobs and actual existing reader thread.
    drop(owner.job_channel().unwrap());
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    owner.abort();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    assert!(owner.inner.job_channel.lock().unwrap().is_none());
    assert!(
        owner
            .inner
            .native_host_threads
            .state
            .lock()
            .unwrap()
            .handles
            .iter()
            .all(Option::is_none)
    );
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn unknown_thread_completion_retains_handle_and_debt_without_a_replacement_task() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    let (finish, wait) = std::sync::mpsc::sync_channel(0);
    owner
        .inner
        .native_host_threads
        .start(HostThreadRole::Bulk, move || {
            wait.recv().unwrap();
        })
        .unwrap();
    owner.abort();
    assert_eq!(
        owner.close_host_threads_until(std::time::Instant::now()),
        Err(Error::Conflict)
    );
    assert_eq!(
        owner
            .inner
            .native_host_threads
            .start(HostThreadRole::Bulk, || {}),
        Err(Error::Conflict)
    );
    assert_eq!(original.released.load(Ordering::Acquire), 0);
    finish.send(()).unwrap();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn actual_join_panic_fault_never_refunds_original_debt() {
    let _serial = serial();
    let owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    owner
        .inner
        .native_host_threads
        .start(HostThreadRole::Control, || {
            panic!("actual worker-thread panic")
        })
        .unwrap();
    owner.abort();
    assert_eq!(
        owner.close_host_threads_until(
            std::time::Instant::now() + std::time::Duration::from_secs(1)
        ),
        Err(FAILURE)
    );
    drop(owner);
    assert_eq!(original.released.load(Ordering::Acquire), 0);
    assert_eq!(original.live.load(Ordering::Acquire), 1);
}

impl Original {
    pub(crate) fn live_body_loans(&self) -> usize {
        self.live.load(Ordering::Acquire)
    }
    pub(crate) fn close_admission(&self) {
        self.closed.store(true, Ordering::Release);
    }
}
pub(crate) fn paid_stopped_root_for_test() -> (NativeHostBaseOwner, Arc<Original>) {
    let owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    owner.abort();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    (owner, original)
}

#[test]
fn deferred_busy_head_preserves_all_later_real_roots_then_physically_retires_after_late_alias() {
    let _serial = serial();
    let (mut first, first_original) = paid_stopped_root_for_test();
    let first_alias = first.alias();
    let first = first.take_after_stop().unwrap();
    let (mut second, second_original) = paid_stopped_root_for_test();
    let second_alias = second.alias();
    let second = second.take_after_stop().unwrap();
    let mut pending = NativeHostPendingRoots::default();
    pending.retain(first);
    pending.retain(second);
    drop(first_alias);
    pending.retry_physical_retirement();
    assert_eq!(first_original.live_body_loans(), 1);
    assert_eq!(second_original.live_body_loans(), 1);
    first_original.close_admission();
    second_original.close_admission();
    drop(second_alias);
    pending.retry_physical_retirement();
    assert!(pending.is_empty());
    assert_eq!(first_original.live_body_loans(), 0);
    assert_eq!(second_original.live_body_loans(), 0);
}

#[test]
fn deferred_consumed_callback_panic_preserves_later_roots_without_pointer_replay() {
    let _serial = serial();
    let (mut first, first_original) = paid_stopped_root_for_test();
    let first_alias = first.alias();
    let first = first.take_after_stop().unwrap();
    let (mut second, second_original) = paid_stopped_root_for_test();
    let second_alias = second.alias();
    let second = second.take_after_stop().unwrap();
    let mut pending = NativeHostPendingRoots::default();
    pending.retain(first);
    pending.retain(second);
    second_original.panic_release.store(true, Ordering::Release);
    drop(first_alias);
    drop(second_alias);
    pending.retry_physical_retirement();
    assert_eq!(second_original.released.load(Ordering::Acquire), 1);
    assert_eq!(first_original.live_body_loans(), 1);
    pending.retry_physical_retirement();
    assert!(pending.is_empty());
    assert_eq!(second_original.released.load(Ordering::Acquire), 1);
    assert_eq!(first_original.live_body_loans(), 0);
}

#[test]
fn shutdown_helper_channel_reply_precedes_real_join_and_cannot_refund_connection_body() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    let connection = owner.alias();
    let (reply, replied) = std::sync::mpsc::sync_channel(1);
    let (finish, wait) = std::sync::mpsc::sync_channel(0);
    owner
        .start_host_shutdown_thread(move || {
            // Same original helper shape: reply may be observed while its actual
            // connection alias and native thread still exist.
            reply.send(()).unwrap();
            wait.recv().unwrap();
            drop(connection);
        })
        .unwrap();
    replied.recv().unwrap();
    owner.abort();
    assert_eq!(
        owner.close_host_threads_until(std::time::Instant::now()),
        Err(Error::Conflict)
    );
    assert_eq!(owner.try_retire(), Err(Error::Conflict));
    assert_eq!(original.live.load(Ordering::Acquire), 1);
    finish.send(()).unwrap();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    assert!(
        owner
            .inner
            .native_host_threads
            .state
            .lock()
            .unwrap()
            .handles
            .iter()
            .all(Option::is_none)
    );
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn actual_shutdown_helper_role_is_consumed_once_without_a_replacement_task() {
    let _serial = serial();
    let mut owner = owner();
    let original = Arc::new(Original::default());
    owner.adopt_host_native_base(&original).unwrap();
    owner.start_host_shutdown_thread(|| {}).unwrap();
    owner.abort();
    owner
        .close_host_threads_until(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        owner.start_host_shutdown_thread(|| {}),
        Err(Error::Conflict)
    );
    owner.try_retire().unwrap();
    assert_eq!(original.released.load(Ordering::Acquire), 1);
}

#[test]
fn actual_named_inherited_driver_fourth_family_rejects_old_three_and_unknown_same_task_quantity() {
    use bytes::native_funding::{RequestedLayout, Role};
    let families = WorkerConnection::known_inherited_host_driver_requested_layouts();
    for actual in families {
        assert!(WorkerConnection::matches_known_host_connection_layouts(
            &actual
        ));
        assert!(
            !WorkerConnection::matches_known_host_connection_layouts(&actual[..3]),
            "old three pieces do not pay the actual fourth service Box"
        );
        let mut unknown = actual;
        unknown[3] = RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(actual[3].layout.size() + 1, actual[3].layout.align())
                .unwrap(),
        };
        assert!(
            !WorkerConnection::matches_known_host_connection_layouts(&unknown),
            "same source task triple cannot mint payment for an unknown nested service quantity"
        );
        unknown[3] = RequestedLayout {
            role: Role::Shared,
            layout: actual[3].layout,
        };
        assert!(
            !WorkerConnection::matches_known_host_connection_layouts(&unknown),
            "same amount with a foreign private source Role is not the actual named service family"
        );
    }
}
