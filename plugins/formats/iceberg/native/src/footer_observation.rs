//! Test-support observation of the REAL synchronous callback only. No native
//! issuer, Task/source constructor, replacement account or policy override.
//! Ordinary None performs one atomic null check: no Mutex/TLS/heap bootstrap.
use super::source::{Borrowed, check_task_receipt};
use datafusion::execution::{
    TaskContext,
    memory_pool::{MemoryConsumer, MemoryLimit, MemoryReservation},
};
use prisena_format_worker_runtime::JobExecutionContext;
use prisena_plugin_sdk::{
    local_table::query_reads::QueryReadSnapshot, query_funding::PlanningLease,
};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
};

pub use super::document::Kind;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    BeforeAdmission {
        bytes: usize,
    },
    AfterAdmission {
        bytes: usize,
        accepted: bool,
    },
    Bound,
    AfterRangeReturned,
    AfterPrepared,
    BeforeModelReserve {
        kind: Kind,
        bytes: usize,
    },
    AfterModelReserve {
        kind: Kind,
        bytes: usize,
        accepted: bool,
    },
    BeforeConstructor {
        kind: Kind,
        bytes: usize,
    },
    AfterConstructor {
        kind: Kind,
        bytes: usize,
        accepted: bool,
    },
    BeforeFinal,
    AfterFinal {
        accepted: bool,
    },
    BeforeEncoding,
}
pub type Handler = dyn for<'a> Fn(Stage, &mut View<'a>) + Send + Sync;
/// Only borrowed facets of the current actual callback. Temporary loans are
/// private stack fields and cannot be returned/retained by a handler.
pub struct View<'a> {
    source: Option<Borrowed<'a>>,
    actual: Option<&'a Arc<TaskContext>>,
    current: &'a JobExecutionContext,
    original_loan: &'a mut Option<PlanningLease>,
    pool_loan: &'a mut Option<MemoryReservation>,
}
impl View<'_> {
    pub fn task(&self) -> Weak<TaskContext> {
        self.actual.map_or_else(
            || self.source.expect("source facet").task.clone(),
            Arc::downgrade,
        )
    }
    pub fn snapshot(&self) -> Option<QueryReadSnapshot> {
        self.source.map(|s| s.source.snapshot())
    }
    pub fn source_identity(&self) -> Option<usize> {
        self.source.map(|s| s.identity)
    }
    pub fn validate_task_receipt(&self, receipt: &Weak<TaskContext>) -> Result<(), &'static str> {
        let expected = self.task();
        check_task_receipt(&expected, receipt).map_err(|_| {
            if receipt.strong_count() == 0 {
                "retired actual footer Task"
            } else {
                "different actual footer Task"
            }
        })
    }
    /// Use the actual current pool. The one scoped reservation is dropped by
    /// the observation driver immediately after the real admission result.
    pub fn leave_pool_available(&mut self, bytes: usize) -> Result<(), &'static str> {
        if self.current.is_cancelled() || self.pool_loan.is_some() {
            return Err("invalid pool loan phase");
        }
        let actual = self.actual.ok_or("pool facet only before admission")?;
        let pool = actual.memory_pool();
        let MemoryLimit::Finite(limit) = pool.memory_limit() else {
            return Err("actual pool must be finite");
        };
        let hold = limit
            .checked_sub(pool.reserved())
            .and_then(|n| n.checked_sub(bytes))
            .ok_or("actual pool already below boundary")?;
        let loan = MemoryConsumer::new("FooterBoundaryObservation").register(pool);
        loan.try_grow(hold)
            .map_err(|_| "actual pool loan refused")?;
        *self.pool_loan = Some(loan);
        Ok(())
    }
    /// Search using real zero-allocation reservations on the SAME nominal P.
    /// Each trial immediately drops. No raw P escapes and no amount is changed.
    pub fn planning_available(&self) -> Result<usize, &'static str> {
        if self.current.is_cancelled() {
            return Err("current Job canceled");
        }
        let source = self.source.ok_or("source facet required")?;
        let total = source.total.ok_or("model phase required")?;
        let mut low = 0;
        let mut high = total;
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            match source.source.planning().reserve(mid) {
                Ok(lease) => {
                    drop(lease);
                    low = mid;
                }
                Err(_) => high = mid - 1,
            }
        }
        Ok(low)
    }
    /// Hold an actual original-P debit until after this exact real reserve.
    /// It can reduce available credit but never grant credit or source rights.
    pub fn leave_planning_available(&mut self, bytes: usize) -> Result<(), &'static str> {
        if self.original_loan.is_some() {
            return Err("one scoped P loan only");
        }
        let available = self.planning_available()?;
        let amount = available
            .checked_sub(bytes)
            .ok_or("P already below boundary")?;
        let source = self.source.ok_or("source facet required")?;
        *self.original_loan = Some(
            source
                .source
                .planning()
                .reserve(amount)
                .map_err(|_| "actual P loan refused")?,
        );
        Ok(())
    }
}
/// Handler storage is made by the Host observer before entering the generated
/// callback; it never enters ordinary factory state or an encoded result.
pub struct Observer {
    expected: JobExecutionContext,
    handler: Arc<Handler>,
}
impl Observer {
    pub fn new(expected: JobExecutionContext, handler: Arc<Handler>) -> Self {
        Self { expected, handler }
    }
    pub fn with<T>(&self, f: impl FnOnce() -> T) -> Result<T, &'static str> {
        ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| "one scoped footer observer at a time")?;
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                POINTER.store(std::ptr::null_mut(), Ordering::SeqCst);
                while READERS.load(Ordering::SeqCst) != 0 {
                    std::thread::yield_now();
                }
                ACTIVE.store(false, Ordering::SeqCst);
            }
        }
        let guard = Clear;
        POINTER.store(self as *const Self as *mut Self, Ordering::SeqCst);
        let value = f();
        drop(guard);
        Ok(value)
    }
}
/// Scalar scoped-state observation; no source/Task/issuer is returned.
pub fn is_clear() -> bool {
    !ACTIVE.load(Ordering::SeqCst)
        && POINTER.load(Ordering::SeqCst).is_null()
        && READERS.load(Ordering::SeqCst) == 0
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static POINTER: AtomicPtr<Observer> = AtomicPtr::new(std::ptr::null_mut());
static READERS: AtomicUsize = AtomicUsize::new(0);
fn with_observer<T>(
    current: &JobExecutionContext,
    visit: impl FnOnce(&Observer) -> T,
) -> Option<T> {
    if POINTER.load(Ordering::SeqCst).is_null() {
        return None;
    }
    struct Reading;
    impl Drop for Reading {
        fn drop(&mut self) {
            READERS.fetch_sub(1, Ordering::SeqCst);
        }
    }
    READERS.fetch_add(1, Ordering::SeqCst);
    let reader = Reading;
    // Reload only AFTER registering the reader. Clear first publishes null,
    // then waits for readers0 before the caller may destroy its borrowed
    // Observer. SeqCst orders both races; the initial fast-load is never used
    // as a pointer. Reading's Drop also covers a handler panic. ACTIVE blocks
    // replacement until that grace period ends. No observer outlives with().
    let pointer = POINTER.load(Ordering::SeqCst);
    let value = if pointer.is_null() {
        None
    } else {
        // SAFETY: reader registration/grace-period protocol above and with's
        // borrow keep this shared Sync Observer alive through this call.
        let observer = unsafe { &*pointer };
        observer
            .expected
            .is_same_execution(current)
            .then(|| visit(observer))
    };
    drop(reader);
    value
}
fn dispatch(stage: Stage, view: &mut View<'_>) {
    let current = view.current;
    let _ = with_observer(current, |observer| (observer.handler)(stage, view));
}
pub(super) fn admission<T, E>(
    current: &JobExecutionContext,
    actual: &Arc<TaskContext>,
    bytes: usize,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let mut original = None;
    let mut pool = None;
    let result = {
        let mut view = View {
            source: None,
            actual: Some(actual),
            current,
            original_loan: &mut original,
            pool_loan: &mut pool,
        };
        dispatch(Stage::BeforeAdmission { bytes }, &mut view);
        let result = run();
        dispatch(
            Stage::AfterAdmission {
                bytes,
                accepted: result.is_ok(),
            },
            &mut view,
        );
        result
    };
    drop(original);
    drop(pool);
    result
}
pub(super) fn reserve<T, E>(
    current: &JobExecutionContext,
    source: Borrowed<'_>,
    kind: Kind,
    bytes: usize,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let mut original = None;
    let mut pool = None;
    let result = {
        let mut view = View {
            source: Some(source),
            actual: None,
            current,
            original_loan: &mut original,
            pool_loan: &mut pool,
        };
        dispatch(Stage::BeforeModelReserve { kind, bytes }, &mut view);
        let result = run();
        dispatch(
            Stage::AfterModelReserve {
                kind,
                bytes,
                accepted: result.is_ok(),
            },
            &mut view,
        );
        result
    };
    drop(original);
    drop(pool);
    result
}
pub(super) fn constructor<T, E>(
    current: &JobExecutionContext,
    source: Borrowed<'_>,
    kind: Kind,
    bytes: usize,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let mut original = None;
    let mut pool = None;
    let mut view = View {
        source: Some(source),
        actual: None,
        current,
        original_loan: &mut original,
        pool_loan: &mut pool,
    };
    // The ordinary empty slot uses the original direct run, without catch.
    if POINTER.load(Ordering::SeqCst).is_null() {
        return run();
    }
    let mut run = Some(run);
    let observed = with_observer(current, |observer| {
        let run = run.take().expect("one actual constructor");
        // ONE reader registration covers the entire pair. Clear cannot end
        // this borrowed observer between Before/run/After, even if another
        // thread ends the scope. No second pointer lookup selects After.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (observer.handler)(Stage::BeforeConstructor { kind, bytes }, &mut view);
            run()
        }));
        match outcome {
            Ok(result) => {
                (observer.handler)(
                    Stage::AfterConstructor {
                        kind,
                        bytes,
                        accepted: result.is_ok(),
                    },
                    &mut view,
                );
                result
            }
            Err(original) => {
                // Only an ALREADY-existing original panic permits suppressing
                // a secondary measurement-cleanup panic. Resume that exact
                // original payload into the runtime's unchanged panic route.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    (observer.handler)(
                        Stage::AfterConstructor {
                            kind,
                            bytes,
                            accepted: false,
                        },
                        &mut view,
                    );
                }));
                std::panic::resume_unwind(original)
            }
        }
    });
    // A foreign actual Job has no matching observer, no catch or trace init.
    observed.unwrap_or_else(|| run.take().expect("unobserved actual constructor")())
}
pub(super) fn point(current: &JobExecutionContext, source: Borrowed<'_>, stage: Stage) {
    let mut original = None;
    let mut pool = None;
    let mut view = View {
        source: Some(source),
        actual: None,
        current,
        original_loan: &mut original,
        pool_loan: &mut pool,
    };
    dispatch(stage, &mut view);
}
