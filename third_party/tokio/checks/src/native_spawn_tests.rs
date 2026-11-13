//! Actual source-only native Task constructor/physical-frees tests. These
//! finite fixture scopes do not qualify an application caller/runtime/pool.
use super::*;
use bytes::native_funding::{RequestedLayout, Role};
use std::sync::atomic::AtomicBool;
fn layouts<F, R>(_: &F) -> tokio::native_current_funding::NativeBlockingTaskLayouts
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    tokio::native_current_funding::blocking_task_requested_layouts::<F, R>()
}
fn wait_zero(state: &State) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while state.live.load(Ordering::Acquire) != 0 {
        assert!(
            std::time::Instant::now() < until,
            "actual task last-reference free timeout"
        );
        std::thread::yield_now();
    }
}
fn wait_ordinary_idle_pool() {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !tokio::native_current_funding::blocking_pool_can_accept_native() {
        assert!(
            std::time::Instant::now() < until,
            "ordinary fixture blocking worker did not enter its existing wait"
        );
        std::thread::yield_now();
    }
}
fn exercise_prepaid_blocking(large: bool) {
    let _serial = SERIAL.lock().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    // Ordinary fixture: pre-existing thread and FIFO backing, before native
    // original ownership. The API itself refuses cold pools and queue growth.
    runtime.block_on(runtime.spawn_blocking(|| ())).unwrap();
    let _entered = runtime.enter();
    wait_ordinary_idle_pool();
    let (state, scope) = scope();
    let generation = GEN.load(Ordering::Acquire);
    let (publish, receive) = std::sync::mpsc::sync_channel(1);
    let (release, held) = std::sync::mpsc::sync_channel(1);
    fn spawn<F>(function: F, scope: &ScopeRef) -> tokio::task::JoinHandle<usize>
    where
        F: FnOnce() -> usize + Send + 'static,
    {
        let expected = layouts(&function);
        assert_eq!(expected.cell.role, Role::Shared);
        assert_eq!(expected.invoice.role, Role::Invoice);
        if let Some(closure) = expected.closure_box {
            MPSC_LAYOUTS[0]
                .0
                .store(closure.layout.size(), Ordering::Release);
            MPSC_LAYOUTS[0]
                .1
                .store(closure.layout.align(), Ordering::Release);
            MPSC_POINTERS[0].store(0, Ordering::Release);
            MPSC_FREED[0].store(0, Ordering::Release);
        } else {
            MPSC_LAYOUTS[0].0.store(0, Ordering::Release);
            MPSC_LAYOUTS[0].1.store(0, Ordering::Release);
        }
        // SAFETY: finite fixture's ordinary runtime/thread/FIFO are already
        // created; no source/capture or application admission is asserted.
        unsafe {
            tokio::native_current_funding::spawn_blocking_native(
                function,
                scope,
                IpcCharge::Control,
            )
        }
        .unwrap_or_else(|_| panic!("genuine fixture original before Task ctor"))
    }
    let capture_scope = scope.clone();
    let task = if large {
        let bytes = [7u8; 4096];
        let function = move || {
            let origin =
                unsafe { tokio::native_current_funding::capture_current_send_task_origin() }
                    .unwrap();
            assert!(
                origin.check_original(&capture_scope).unwrap(),
                "original invoice attached before first source poll"
            );
            publish.send(origin).unwrap();
            held.recv().unwrap();
            std::hint::black_box(bytes).len()
        };
        assert!(layouts(&function).closure_box.is_some());
        spawn(function, &scope)
    } else {
        let function = move || {
            let origin =
                unsafe { tokio::native_current_funding::capture_current_send_task_origin() }
                    .unwrap();
            assert!(
                origin.check_original(&capture_scope).unwrap(),
                "original invoice attached before first source poll"
            );
            publish.send(origin).unwrap();
            held.recv().unwrap();
            17
        };
        assert!(layouts(&function).closure_box.is_none());
        spawn(function, &scope)
    };
    let origin = receive
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let alias = origin.clone();
    assert!(origin.check_original(&scope).unwrap());
    assert_eq!(state.calls.load(Ordering::Acquire), 1);
    let foreign = unsafe {
        ScopeRef::from_prepaid_scope(Arc::new(State {
            live: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            faults: AtomicUsize::new(0),
        }))
    };
    assert_eq!(origin.check_original(&foreign), Err(Error::ScopeMismatch));
    let abort = task.abort_handle();
    abort.abort(); // running blocking work is not canceled or physically free
    assert!(state.live.load(Ordering::Acquire) > 0);
    release.send(()).unwrap();
    assert_eq!(
        runtime.block_on(task).unwrap(),
        if large { 4096 } else { 17 }
    );
    assert!(
        state.live.load(Ordering::Acquire) > 0,
        "Join/Ready/abort do not free actual retained Task Cell"
    );
    assert_ne!(FREED.load(Ordering::Acquire), generation);
    if large {
        assert_ne!(MPSC_POINTERS[0].load(Ordering::Acquire), 0);
        assert_eq!(
            MPSC_FREED[0].load(Ordering::Acquire),
            1,
            "actual large closure Box physically free before Cell invoice credit"
        );
    }
    drop(origin);
    drop(alias);
    assert!(
        state.live.load(Ordering::Acquire) > 0,
        "actual AbortHandle is still a physical task owner"
    );
    drop(abort);
    wait_zero(&state);
    assert_eq!(FREED.load(Ordering::Acquire), generation);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    MPSC_LAYOUTS[0].0.store(0, Ordering::Release);
    MPSC_LAYOUTS[0].1.store(0, Ordering::Release);
    WANT_SIZE.store(0, Ordering::Release);
    TARGET.store(0, Ordering::Release);
}
#[test]
fn actual_prepaid_blocking_task_ctor_invoice_and_aliases_wait_for_real_system_free() {
    exercise_prepaid_blocking(false);
}
#[test]
fn actual_prepaid_large_blocking_closure_box_and_cell_are_both_covered_before_ctor() {
    exercise_prepaid_blocking(true);
}
struct Refuse {
    calls: Arc<AtomicUsize>,
}
unsafe impl AllocationScope for Refuse {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        Err(Error::Refused)
    }
}
#[test]
fn actual_prepaid_blocking_refusal_returns_same_uncalled_function_before_any_task_or_closure_box() {
    let _serial = SERIAL.lock().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _entered = runtime.enter();
    runtime.block_on(runtime.spawn_blocking(|| ())).unwrap();
    wait_ordinary_idle_pool();
    let calls = Arc::new(AtomicUsize::new(0));
    let ran = Arc::new(AtomicBool::new(false));
    let marker = ran.clone();
    let bytes = [9u8; 4096];
    let function = move || {
        marker.store(true, Ordering::Release);
        std::hint::black_box(bytes).len()
    };
    let expected = layouts(&function);
    WANT_SIZE.store(expected.cell.layout.size(), Ordering::Release);
    WANT_ALIGN.store(expected.cell.layout.align(), Ordering::Release);
    TARGET.store(0, Ordering::Release);
    let scope = unsafe {
        ScopeRef::from_prepaid_scope(Arc::new(Refuse {
            calls: calls.clone(),
        }))
    };
    let (error, function) = match unsafe {
        tokio::native_current_funding::spawn_blocking_native(function, &scope, IpcCharge::Control)
    } {
        Err(refused) => refused,
        Ok(_) => panic!("must refuse before ctor"),
    };
    assert_eq!(error, Error::Refused);
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert!(!ran.load(Ordering::Acquire));
    assert_eq!(TARGET.load(Ordering::Acquire), 0);
    assert_eq!(function(), 4096);
    assert!(ran.load(Ordering::Acquire));
    WANT_SIZE.store(0, Ordering::Release);
    TARGET.store(0, Ordering::Release);
}
struct UnusedScope {
    live: Arc<AtomicUsize>,
}
struct UnusedReceipt {
    live: Arc<AtomicUsize>,
    bytes: usize,
}
unsafe impl AllocationOwner for UnusedReceipt {
    fn destroy(self: Box<Self>) {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<UnusedReceipt>) -> UnusedReceipt {
            *value
        }
        let value = unbox(self);
        assert_eq!(
            TARGET.load(Ordering::Acquire),
            0,
            "no Task Cell was actually constructed; no synthetic free event"
        );
        value.live.fetch_sub(value.bytes, Ordering::AcqRel);
    }
}
unsafe impl AllocationScope for UnusedScope {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        let total = request.actual.iter().map(|part| part.layout.size()).sum();
        self.live.fetch_add(total, Ordering::AcqRel);
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(UnusedReceipt {
                live: self.live.clone(),
                bytes: total,
            }))
        })
    }
}
#[test]
fn native_task_cold_pool_refuses_before_ctor_without_new_thread_queue_or_lost_original() {
    let _serial = SERIAL.lock().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _entered = runtime.enter();
    let live = Arc::new(AtomicUsize::new(0));
    let scope =
        unsafe { ScopeRef::from_prepaid_scope(Arc::new(UnusedScope { live: live.clone() })) };
    let function = || 23usize;
    let expected = layouts(&function);
    WANT_SIZE.store(expected.cell.layout.size(), Ordering::Release);
    WANT_ALIGN.store(expected.cell.layout.align(), Ordering::Release);
    TARGET.store(0, Ordering::Release);
    let (failure, function) = match unsafe {
        tokio::native_current_funding::spawn_blocking_native(function, &scope, IpcCharge::Control)
    } {
        Err(refused) => refused,
        Ok(_) => panic!("cold native pool must not create a source-unqualified OS thread"),
    };
    assert_eq!(failure, Error::Capacity);
    assert_eq!(function(), 23);
    assert_eq!(TARGET.load(Ordering::Acquire), 0);
    assert_eq!(live.load(Ordering::Acquire), 0);
    WANT_SIZE.store(0, Ordering::Release);
    TARGET.store(0, Ordering::Release);
}
