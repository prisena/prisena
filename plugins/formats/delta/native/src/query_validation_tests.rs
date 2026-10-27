//! Exact private helper requests on original P; no replacement source/account.
use super::*;
use deltalake_core::datafusion::execution::memory_pool::{
    GreedyMemoryPool, MemoryPool, UnboundedMemoryPool,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Waker;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(in crate::checked_rows) struct Requests {
    pub(in crate::checked_rows) count: usize,
    pub(in crate::checked_rows) bytes: usize,
}
thread_local! {
    static REQUESTS: Cell<Option<Requests>> = const { Cell::new(None) };
    static DEALLOCATION: Cell<*const DeallocationWatch<'static>> = const { Cell::new(std::ptr::null()) };
}
// Stack-only, synchronous and thread-scoped. Only these locked concrete pools
// are accepted: both reserved() implementations are non-panicking atomic reads.
// An arbitrary MemoryPool callback must never run inside GlobalAlloc::dealloc.
enum ObservedPool<'a> {
    Unbounded(&'a UnboundedMemoryPool),
    Greedy(&'a GreedyMemoryPool),
}
impl ObservedPool<'_> {
    fn reserved(&self) -> usize {
        match self {
            Self::Unbounded(pool) => pool.reserved(),
            Self::Greedy(pool) => pool.reserved(),
        }
    }
}
struct DeallocationWatch<'a> {
    pointer: *const u8,
    pool: ObservedPool<'a>,
    reserved: Cell<Option<usize>>,
}
fn deallocated(pointer: *const u8) {
    let _ = DEALLOCATION.try_with(|slot| {
        let watch = slot.get();
        if !watch.is_null() {
            // SAFETY: observed_deallocation installs a live stack borrow only
            // on this thread and its RAII guard clears it before any unwind
            // can drop that stack frame. No pointer escapes the callback.
            let watch = unsafe { &*watch };
            if pointer == watch.pointer {
                watch.reserved.set(Some(watch.pool.reserved()));
            }
        }
    });
}
/// Observe the real same-pool charge immediately before System deallocates
/// one actual native cause Box. This never retains a payer or source itself.
pub(in crate::checked_rows) fn observed_deallocation<T>(
    pointer: *const u8,
    pool: &dyn MemoryPool,
    action: impl FnOnce() -> T,
) -> (T, Option<usize>) {
    struct Disarm;
    impl Drop for Disarm {
        fn drop(&mut self) {
            DEALLOCATION.with(|slot| slot.set(std::ptr::null()));
        }
    }
    let pool = if let Some(pool) = pool.downcast_ref::<UnboundedMemoryPool>() {
        ObservedPool::Unbounded(pool)
    } else {
        ObservedPool::Greedy(
            pool.downcast_ref::<GreedyMemoryPool>()
                .expect("dealloc observation requires a locked atomic reserved() implementation"),
        )
    };
    let watch = DeallocationWatch {
        pointer,
        pool,
        reserved: Cell::new(None),
    };
    // Erase only the scoped borrow's lifetime; the guard below cannot outlive
    // this stack frame, including action's panic path. Nested arms fail before
    // replacing the outer pointer.
    DEALLOCATION.with(|slot| {
        assert!(slot.get().is_null());
        slot.set((&watch as *const DeallocationWatch<'_>).cast());
    });
    let disarm = Disarm;
    let result = action();
    drop(disarm);
    (result, watch.reserved.get())
}
struct RequestedAllocator;
fn requested(bytes: usize) {
    let _ = REQUESTS.try_with(|slot| {
        if let Some(mut sample) = slot.get() {
            sample.count += 1;
            sample.bytes += bytes;
            slot.set(Some(sample));
        }
    });
}
// This is the native crate's only test allocator. Each observation uses only
// this thread's const TLS cells; fixtures/Task/observer Arcs precede arming.
unsafe impl GlobalAlloc for RequestedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() {
            requested(layout.size());
        }
        result
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() {
            requested(layout.size());
        }
        result
    }
    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, bytes: usize) -> *mut u8 {
        let result = unsafe { System.realloc(ptr, old, bytes) };
        if !result.is_null() {
            requested(bytes);
        }
        result
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        deallocated(ptr);
        unsafe { System.dealloc(ptr, layout) };
    }
}
#[global_allocator]
static ALLOCATOR: RequestedAllocator = RequestedAllocator;
pub(in crate::checked_rows) fn observed<T>(action: impl FnOnce() -> T) -> (T, Requests) {
    struct Disarm;
    impl Drop for Disarm {
        fn drop(&mut self) {
            REQUESTS.with(|slot| slot.set(None));
        }
    }
    REQUESTS.with(|slot| assert!(slot.replace(Some(Requests::default())).is_none()));
    let disarm = Disarm;
    let value = action();
    let requests = REQUESTS.with(|slot| slot.take().unwrap());
    drop(disarm);
    (value, requests)
}
struct Probe {
    polls: Arc<AtomicUsize>,
    drops: Arc<AtomicUsize>,
    held_at_drop: Arc<AtomicUsize>,
    planning: Option<QueryPlanningOwner>,
    check_payment: bool,
}
impl Future for Probe {
    type Output = Result<(), AdapterFailure>;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        self.polls.fetch_add(1, Ordering::AcqRel);
        Poll::Ready(Ok(()))
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        if self.check_payment && self.planning.as_ref().unwrap().reserve(1).is_err() {
            self.held_at_drop.fetch_add(1, Ordering::AcqRel);
        }
        self.drops.fetch_add(1, Ordering::AcqRel);
    }
}
#[test]
fn final_validation_exact_original_p_precedes_box_and_last_drop_and_one_use_take_cannot_reopen() {
    for short in [true, false] {
        let task = deltalake_core::datafusion::execution::TaskContext::default();
        let polls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let held_at_drop = Arc::new(AtomicUsize::new(0));
        let mut future = Probe {
            polls: polls.clone(),
            drops: drops.clone(),
            held_at_drop: held_at_drop.clone(),
            planning: None,
            check_payment: !short,
        };
        let q = validation_bytes(&future);
        // Actual guard adds this separate cold pthread OnceBox in provenance;
        // the existing Scope's three64B mutex terms cannot pay for this one.
        let cold_mutex = if short { 0 } else { 64 };
        let planning = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap() + q + cold_mutex - usize::from(short),
        )
        .unwrap();
        future.planning = Some(planning.clone());
        let (paid, requests) = observed(|| prepaid_validation(&planning, future));
        if short {
            assert!(matches!(paid, Err(FundingError::Capacity)));
            assert_eq!(
                requests,
                Requests::default(),
                "q-1 refuses before Box allocation"
            );
            assert_eq!(polls.load(Ordering::Acquire), 0);
            assert_eq!(drops.load(Ordering::Acquire), 1);
            drop(paid);
        } else {
            assert_eq!(requests, Requests { count: 1, bytes: q });
            let mutex_payment = planning.reserve(cold_mutex).unwrap();
            let slot = Mutex::new(Some(paid.unwrap()));
            let (_, cold) = observed(|| drop(slot.lock().unwrap()));
            assert_eq!(
                cold,
                Requests {
                    count: 1,
                    bytes: cold_mutex
                }
            );
            let (mut actual, taken) = observed(|| take_validation(&slot));
            assert_eq!(taken, Requests::default());
            assert!(planning.reserve(1).is_err());
            let repeated = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                drop(take_validation(&slot));
            }));
            assert!(
                repeated.is_err(),
                "second internal take is not a new success/fence"
            );
            assert_eq!(polls.load(Ordering::Acquire), 0);
            assert_eq!(drops.load(Ordering::Acquire), 0);
            assert!(
                planning.reserve(1).is_err(),
                "repeated take did not refund the original Box"
            );
            let (outcome, polled) = observed(|| {
                actual
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
            });
            assert!(matches!(outcome, Poll::Ready(Ok(()))));
            assert_eq!(polled, Requests::default());
            assert!(
                planning.reserve(1).is_err(),
                "Ready does not drop its allocation/payment"
            );
            drop(actual);
            assert_eq!(polls.load(Ordering::Acquire), 1);
            assert_eq!(drops.load(Ordering::Acquire), 1);
            assert_eq!(
                held_at_drop.load(Ordering::Acquire),
                1,
                "future Drop precedes Box refund"
            );
            assert!(planning.reserve(q).is_ok());
            drop(slot);
            drop(mutex_payment);
        }
        drop(planning);
        assert_eq!(task.memory_pool().reserved(), 0);
    }
}

#[test]
fn native_box_deallocation_watch_disarms_on_unwind_and_nested_refusal_keeps_outer() {
    let task = deltalake_core::datafusion::execution::TaskContext::default();
    let pool = task.memory_pool().clone();
    let first = Box::new(7u8);
    let pointer = (&*first) as *const u8;
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        observed_deallocation(pointer, pool.as_ref(), || panic!("original observer probe"));
    }));
    assert!(panic.is_err());
    DEALLOCATION.with(|slot| assert!(slot.get().is_null()));
    let (_, before) = observed_deallocation(pointer, pool.as_ref(), || {
        let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            observed_deallocation(pointer, pool.as_ref(), || ());
        }));
        assert!(nested.is_err());
        drop(first);
    });
    assert_eq!(before, Some(0));
    DEALLOCATION.with(|slot| assert!(slot.get().is_null()));
}
