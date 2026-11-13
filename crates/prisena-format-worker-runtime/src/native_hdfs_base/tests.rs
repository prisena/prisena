use super::*;
use crate::projection_memory::PayloadMemoryLedger;
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicUsize},
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
thread_local! {static OBSERVE_MUTEX:Cell<bool>=const {Cell::new(false)};}
thread_local! {
    static OBSERVE_REGISTRATION_MUTEX: Cell<bool> = const { Cell::new(false) };
    static ROOT_MUTEX_POINTER: Cell<usize> = const { Cell::new(0) };
    static REGISTRATION_MUTEX_POINTER: Cell<usize> = const { Cell::new(0) };
}
pub(crate) struct ObserveRegistrationMutex(bool);
impl Drop for ObserveRegistrationMutex {
    fn drop(&mut self) {
        OBSERVE_REGISTRATION_MUTEX.with(|active| active.set(self.0));
    }
}
pub(crate) fn observe_registration_mutex_allocations() -> ObserveRegistrationMutex {
    ObserveRegistrationMutex(OBSERVE_REGISTRATION_MUTEX.with(|active| active.replace(true)))
}

static PAL_CONSTRUCTORS: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());
pub(crate) struct ObserveMutex(bool);
impl Drop for ObserveMutex {
    fn drop(&mut self) {
        OBSERVE_MUTEX.with(|active| active.set(self.0));
    }
}
pub(crate) fn observe_mutex_allocations() -> ObserveMutex {
    ObserveMutex(OBSERVE_MUTEX.with(|active| active.replace(true)))
}
pub(crate) fn observe_allocation(pointer: *mut u8, layout: Layout) {
    if !pointer.is_null() && layout == Layout::new::<libc::pthread_mutex_t>() {
        if OBSERVE_MUTEX.try_with(Cell::get).unwrap_or(false) {
            PAL_CONSTRUCTORS.fetch_add(1, Ordering::AcqRel);
            let _ = ROOT_MUTEX_POINTER.try_with(|actual| actual.set(pointer as usize));
        }
        if OBSERVE_REGISTRATION_MUTEX
            .try_with(Cell::get)
            .unwrap_or(false)
        {
            let _ = REGISTRATION_MUTEX_POINTER.try_with(|actual| actual.set(pointer as usize));
        }
    }
}
struct Root {
    tracker: NativeHdfsBaseTracker,
    mutex: Mutex<u64>,
    dropped: Arc<AtomicBool>,
    panic: bool,
}
impl Drop for Root {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
        if self.panic {
            panic!("injected native root destruction panic");
        }
    }
}
impl NativeHdfsBaseRoot for Root {
    fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker {
        &self.tracker
    }
    fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker {
        &mut self.tracker
    }
    fn native_hdfs_components(&self, census: &mut NativeHdfsBaseCensus) -> Result<(), Error> {
        census.eager_or_lazy_native_mutex(&self.mutex)
    }
}
fn new_owner(panic: bool) -> NativeHdfsBaseOwner<Root> {
    NativeHdfsBaseOwner::new_non_hdfs(Root {
        tracker: NativeHdfsBaseTracker::default(),
        mutex: Mutex::new(0),
        dropped: Arc::new(AtomicBool::new(false)),
        panic,
    })
    .unwrap()
}
fn memory(limit: u64) -> Arc<PayloadMemoryLedger> {
    PayloadMemoryLedger::new(limit, 4, CancellationToken::new(), Arc::new(Notify::new()))
}
fn quote(root: &Root) -> usize {
    let mut census = NativeHdfsBaseCensus::new();
    root.native_hdfs_components(&mut census).unwrap();
    root.tracker.quote(&census).unwrap().size()
}
#[test]
fn lazy_controls_are_absent_at_factory_and_exact_cap_same_original_reuse_needs_no_extra_quota() {
    let _serial = SERIAL.lock().unwrap();
    let owner = new_owner(false);
    let root = owner.alias();
    assert!(root.tracker.registration.load(Ordering::Acquire).is_null());
    assert_eq!(Arc::weak_count(&root), 0);
    let amount = quote(&root) as u64;
    let memory = memory(amount);
    let operation = memory.open(CancellationToken::new()).unwrap();
    let current = operation.context();
    let first = root.adopt_current_projection_base(&current).unwrap();
    assert_eq!(memory.usage().reserved, amount);
    let second = root.adopt_current_projection_base(&current).unwrap();
    assert_eq!(memory.usage().reserved, amount);
    assert_eq!(memory.usage().leases, 1);
    first.validate_mutex(&current, &root.mutex).unwrap();
    second.validate_mutex(&current, &root.mutex).unwrap();
    let foreign = memory.open(CancellationToken::new()).unwrap();
    assert_eq!(
        first.validate_mutex(&foreign.context(), &root.mutex),
        Err(crate::PayloadMemoryError::Foreign)
    );
    drop(first);
    drop(second);
    drop(root);
    owner.into_retirement().retire_after_join().unwrap();
    assert_eq!(memory.usage().reserved, 0);
}

#[test]
fn one_worker_factory_base_serves_sequential_calls_and_retires_after_the_roots() {
    use prisena_format_plugin_contract::{
        NativeWorkerProcessSourceGrant, NativeWorkerProcessSourceRequirements,
    };

    let _serial = SERIAL.lock().unwrap();
    let owner = new_owner(false);
    let root = owner.alias();
    let ledger = memory(256 * 1024);
    let mut info = crate::hdfs_execution::tests::info();
    info.worker_epoch = "epoch-factory".into();
    let parts = [1024, 1024, 64 * 1024];
    let expected = NativeWorkerProcessSourceRequirements {
        digest: [3; 32],
        parts,
        shared_ipc_bytes: 512,
    };
    let grant = NativeWorkerProcessSourceGrant {
        version: prisena_format_plugin_contract::worker_process_source::PROCESS_SOURCE_VERSION,
        process_epoch: "epoch-factory".into(),
        connection_epoch: 7,
        launch_nonce: "a".repeat(64),
        original_nonce: [4; 32],
        source_profile_digest: expected.digest,
        partition_bytes: parts.map(|n| n as u64),
    };
    // Component fixture supplies only the authenticated startup tuple.
    let mut base = unsafe {
        ledger.import_original_process_base(
            &grant,
            expected,
            &grant.process_epoch,
            7,
            &grant.launch_nonce,
        )
    }
    .unwrap();
    let capability = NativeFactoryBase(&base);
    let mut census = NativeHdfsBaseCensus::new();
    root.native_hdfs_components(&mut census).unwrap();
    drop(
        root.tracker
            .adopt_with(Original::Process(&capability), census)
            .unwrap(),
    );
    let initial = ledger.native_base_usage().unwrap().unwrap();
    assert_eq!(initial.loans, 1);

    let (_open, execution, _) = crate::hdfs_execution::tests::executing_with_changed(&info);
    let borrowed = root.adopt_current_native_base(&execution).unwrap();
    borrowed.validate_mutex(&execution, &root.mutex).unwrap();
    assert_eq!(execution.usage().values_bytes, 0);
    drop(borrowed);

    for _ in 0..70 {
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let use_ = root.adopt_current_projection_base(&current).unwrap();
        use_.validate_mutex(&current, &root.mutex).unwrap();
        drop(use_);
        drop(current);
        drop(operation);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.native_base_usage().unwrap().unwrap(), initial);
    }
    let foreign = memory(256 * 1024).open(CancellationToken::new()).unwrap();
    assert!(matches!(
        root.adopt_current_projection_base(&foreign.context()),
        Err(Error::Authority)
    ));
    assert_eq!(ledger.native_base_usage().unwrap().unwrap(), initial);

    base.close().unwrap();
    assert!(!base.try_retire().unwrap(), "the paid root still exists");
    drop(root);
    owner.into_retirement().retire_after_join().unwrap();
    assert!(base.try_retire().unwrap());
    assert_eq!(ledger.usage().reserved, 0);
}

#[test]
fn actual_root_registry_and_fee_boxes_free_before_original_fee_return() {
    use crate::hdfs_execution::tests::sender_deallocation as observed;
    let _serial = SERIAL.lock().unwrap();
    for watch_fee in [false, true] {
        let owner = new_owner(false);
        let root = owner.alias();
        let memory = memory(64 * 1024);
        let operation = memory.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let scope = root.adopt_current_projection_base(&current).unwrap();
        let registry = root.tracker.registration.load(Ordering::Acquire);
        let root_offset = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Root>())
            .unwrap()
            .1;
        let root_pointer = (Arc::as_ptr(&root) as usize) - root_offset;
        let other = if watch_fee {
            let state = unsafe { &*registry }.state.lock().unwrap();
            state.fees.as_ref().unwrap().as_ref() as *const Fee as usize
        } else {
            let offset = Layout::new::<[usize; 2]>()
                .extend(Layout::new::<Registration>())
                .unwrap()
                .1;
            (registry as usize) - offset
        };
        let _watch = observed::watch_two(root_pointer, other);
        fn assert_physical_free() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual System deallocation precedes original fee return"
            );
        }
        current.test_release_observer(Some(assert_physical_free));
        drop(scope);
        drop(root);
        owner.into_retirement().retire_after_join().unwrap();
        current.test_release_observer(None);
        assert!(observed::both_freed());
        assert_eq!(memory.usage().reserved, 0);
    }
}
#[test]
fn two_originals_first_use_share_no_loan_and_real_lazy_native_constructor_is_serialized() {
    let _serial = SERIAL.lock().unwrap();
    PAL_CONSTRUCTORS.store(0, Ordering::Release);
    let owner = new_owner(false);
    let root = owner.alias();
    let memory = memory(128 * 1024);
    let first = memory.open(CancellationToken::new()).unwrap();
    let second = memory.open(CancellationToken::new()).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let expected = quote(&root) as u64;
    let threads = [first.context(), second.context()].map(|current| {
        let root = root.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            let adopted = root.adopt_current_projection_base(&current).unwrap();
            adopted.validate_mutex(&current, &root.mutex).unwrap();
            adopted
        })
    });
    let [first_thread, second_thread] = threads;
    let one = first_thread.join().unwrap();
    let two = second_thread.join().unwrap();
    assert_eq!(memory.usage().reserved, 2 * expected);
    assert_eq!(memory.usage().leases, 2);
    assert_eq!(
        PAL_CONSTRUCTORS.load(Ordering::Acquire),
        1,
        "actual System allocation inside selected first-lock callback"
    );
    drop(one);
    drop(two);
    drop(root);
    owner.into_retirement().retire_after_join().unwrap();
    assert_eq!(memory.usage().reserved, 0);
}
#[test]
fn live_alias_refusal_returns_actual_root_owner_and_panic_retains_faulted_debt() {
    let _serial = SERIAL.lock().unwrap();
    let owner = new_owner(false);
    let root = owner.alias();
    let memory = memory(64 * 1024);
    let operation = memory.open(CancellationToken::new()).unwrap();
    let current = operation.context();
    let scope = root.adopt_current_projection_base(&current).unwrap();
    let debt = memory.usage().reserved;
    let refusal = owner.into_retirement().retire_after_join().unwrap_err();
    assert_eq!(refusal.error, Error::Authority);
    assert_eq!(memory.usage().reserved, debt);
    drop(scope);
    drop(root);
    refusal.owner.unwrap().retire_after_join().unwrap();
    assert_eq!(memory.usage().reserved, 0);
    let owner = new_owner(true);
    let root = owner.alias();
    let scope = root.adopt_current_projection_base(&current).unwrap();
    let debt = memory.usage().reserved;
    drop(scope);
    drop(root);
    let refusal = owner.into_retirement().retire_after_join().unwrap_err();
    assert_eq!(refusal.error, Error::Invariant);
    assert!(refusal.owner.is_none());
    assert_eq!(memory.usage().reserved, debt);
    assert!(memory.usage().fault);
}

#[test]
fn fee_callback_unwind_cannot_abandon_a_root_already_consumed_and_physically_freed() {
    let _serial = SERIAL.lock().unwrap();
    static ABANDONED: AtomicUsize = AtomicUsize::new(0);
    unsafe fn observe_abandon(_: NonNull<()>) {
        ABANDONED.fetch_add(1, Ordering::AcqRel);
    }
    fn panic_after_consumption() {
        panic!("injected original fee callback unwind after root consumption");
    }
    let owner = new_owner(false);
    let root = owner.alias();
    let memory = memory(64 * 1024);
    let operation = memory.open(CancellationToken::new()).unwrap();
    let current = operation.context();
    let scope = root.adopt_current_projection_base(&current).unwrap();
    let debt = memory.usage().reserved;
    let dropped = root.dropped.clone();
    drop(scope);
    drop(root);
    let mut retirement = owner.into_retirement();
    retirement.abandon = observe_abandon;
    ABANDONED.store(0, Ordering::Release);
    current.test_release_observer(Some(panic_after_consumption));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || retirement.retire_after_join()
        ))
        .is_err()
    );
    current.test_release_observer(None);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(
        ABANDONED.load(Ordering::Acquire),
        0,
        "unwind must not consume the stale raw root Arc again"
    );
    assert_eq!(memory.usage().reserved, debt);
    assert!(memory.usage().fault);
}

#[test]
fn two_actual_native_root_and_registration_mutex_system_frees_gate_original_credit_after_last_alias()
 {
    use crate::hdfs_execution::tests::sender_deallocation as observed;
    let _serial = SERIAL.lock().unwrap();
    assert_eq!(
        crate::source_range::hdfs_native_mutex_layout().unwrap(),
        Layout::new::<libc::pthread_mutex_t>()
    );
    ROOT_MUTEX_POINTER.with(|actual| actual.set(0));
    REGISTRATION_MUTEX_POINTER.with(|actual| actual.set(0));
    let owner = new_owner(false);
    let root = owner.alias();
    let memory = memory(64 * 1024);
    let operation = memory.open(CancellationToken::new()).unwrap();
    let current = operation.context();
    let scope = root.adopt_current_projection_base(&current).unwrap();
    let root_backend = ROOT_MUTEX_POINTER.with(Cell::get);
    let registry_backend = REGISTRATION_MUTEX_POINTER.with(Cell::get);
    assert_ne!(
        root_backend, 0,
        "actual source root first-lock System64/8 allocation"
    );
    assert_ne!(
        registry_backend, 0,
        "actual source Registration first-lock System64/8 allocation"
    );
    assert_ne!(root_backend, registry_backend);
    let _watch = observed::watch_two(root_backend, registry_backend);
    let debt = memory.usage().reserved;
    assert!(debt > 0);
    let late = root.clone();
    drop(scope);
    drop(root);
    let refused = owner.into_retirement().retire_after_join().unwrap_err();
    assert_eq!(refused.error, Error::Authority);
    assert_eq!(memory.usage().reserved, debt);
    assert!(!observed::both_freed());
    fn actual_mutexes_physically_free_before_credit() {
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "actual root AND registration native Mutex System.free precede original credit"
        );
    }
    current.test_release_observer(Some(actual_mutexes_physically_free_before_credit));
    drop(late);
    refused.owner.unwrap().retire_after_join().unwrap();
    current.test_release_observer(None);
    assert!(observed::both_freed());
    assert_eq!(memory.usage().reserved, 0);
}

#[test]
fn exact_native_root_quote_pressure_refuses_before_registry_weak_fee_or_either_mutex_constructor() {
    let _serial = SERIAL.lock().unwrap();
    ROOT_MUTEX_POINTER.with(|actual| actual.set(0));
    REGISTRATION_MUTEX_POINTER.with(|actual| actual.set(0));
    PAL_CONSTRUCTORS.store(0, Ordering::Release);
    let owner = new_owner(false);
    let root = owner.alias();
    let actual = quote(&root) as u64;
    assert!(actual > 0);
    let memory = memory(actual - 1);
    let operation = memory.open(CancellationToken::new()).unwrap();
    let current = operation.context();
    assert!(matches!(
        root.adopt_current_projection_base(&current),
        Err(Error::Capacity)
    ));
    assert_eq!(memory.usage().reserved, 0);
    assert!(root.tracker.registration.load(Ordering::Acquire).is_null());
    assert_eq!(Arc::weak_count(&root), 0);
    assert_eq!(PAL_CONSTRUCTORS.load(Ordering::Acquire), 0);
    assert_eq!(ROOT_MUTEX_POINTER.with(Cell::get), 0);
    assert_eq!(REGISTRATION_MUTEX_POINTER.with(Cell::get), 0);
    drop(root);
    owner.into_retirement().retire_after_join().unwrap();
    assert_eq!(memory.usage().reserved, 0);
}
