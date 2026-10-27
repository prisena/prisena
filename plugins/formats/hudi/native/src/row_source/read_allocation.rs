//! Private native Hudi read-scope allocation ownership.
//!
//! This funds only the original Arc allocation and its payment holder. T's
//! payload must already have its own original admission. This is neither a
//! schema constructor nor source/Task verification. The native read facade must
//! independently reject closed state, foreign Tasks/members and stopped Jobs.
//!
//! Keep this module private. Never put ReadAllocation<T> in RetainedValueOwner:
//! T is operational read state. Only the later data-only schema owner belongs
//! in that canonical handoff.

use std::alloc::Layout;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Weak};

use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};

// No Session, source, guard, TaskContext or runtime can enter this type. Its one
// original non-cloneable subdivision covers both Arc allocations below.
struct AllocationPayment {
    _original: PlanningLease,
}

// Selected Rust 1.98.1 ArcInner repr(C), matching the existing SDK calculation.
// Requested-Layout tests must bind this assumption before native adoption.
fn arc_bytes<T>() -> Result<usize, FundingError> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| FundingError::ControlStorage)
}

/// Pure control quote; no allowance, source or Arc is constructed.
pub(super) fn allocation_quote<T>() -> Result<usize, FundingError> {
    arc_bytes::<T>()?
        .checked_add(arc_bytes::<AllocationPayment>()?)
        .ok_or(FundingError::ControlStorage)
}

/// The actual operational read-state Arc and its covering original payment.
/// Field order also preserves payment if T's Drop unwinds.
pub(super) struct ReadAllocation<T: Send + Sync + 'static> {
    allocation: Arc<T>,
    payment: Arc<AllocationPayment>,
}

impl<T: Send + Sync + 'static> ReadAllocation<T> {
    /// T is already constructed/admitted by its concrete producer; this admits
    /// only its enclosing Arc and payment Arc BEFORE either allocation occurs.
    pub(super) fn new(planning: &QueryPlanningOwner, value: T) -> Result<Self, FundingError> {
        let original = planning.reserve(allocation_quote::<T>()?)?;
        let payment = Arc::new(AllocationPayment {
            _original: original,
        });
        let allocation = Arc::new(value);
        Ok(Self {
            allocation,
            payment,
        })
    }

    pub(super) fn get(&self) -> &T {
        &self.allocation
    }

    pub(super) fn downgrade(&self) -> WeakReadAllocation<T> {
        WeakReadAllocation {
            allocation: Arc::downgrade(&self.allocation),
            payment: Arc::clone(&self.payment),
        }
    }
}

impl<T: Send + Sync + 'static> Clone for ReadAllocation<T> {
    fn clone(&self) -> Self {
        Self {
            allocation: Arc::clone(&self.allocation),
            payment: Arc::clone(&self.payment),
        }
    }
}

/// Suitable as one private field of the future closed range-source facade.
/// The Weak drops FIRST: its entire original Arc block can remain allocated
/// after T is gone, and must be freed before this last payment share drops.
/// No raw Arc/Weak extraction is exposed.
pub(super) struct WeakReadAllocation<T: Send + Sync + 'static> {
    allocation: Weak<T>,
    payment: Arc<AllocationPayment>,
}

impl<T: Send + Sync + 'static> WeakReadAllocation<T> {
    /// Borrow only during the caller's synchronous read/check. This does not
    /// check source liveness or authorize I/O; that belongs to concrete T.
    pub(super) fn with_live<R>(&self, operation: impl FnOnce(&T) -> R) -> Option<R> {
        let allocation = self.allocation.upgrade()?;
        let result = operation(&allocation);
        drop(allocation);
        Some(result)
    }
}

impl<T: Send + Sync + 'static> Clone for WeakReadAllocation<T> {
    fn clone(&self) -> Self {
        Self {
            allocation: self.allocation.clone(),
            payment: Arc::clone(&self.payment),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ReadState {
        dropped: Arc<AtomicBool>,
        fault_on_drop: bool,
    }
    impl Drop for ReadState {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
            assert!(!self.fault_on_drop, "deliberate read-state Drop fault");
        }
    }

    #[test]
    fn original_p_remains_subdivided_after_last_strong_until_last_weak() {
        let quote = allocation_quote::<ReadState>().unwrap();
        let total = QueryPlanningOwner::control_bytes().unwrap() + quote;
        // Type inference uses the actual SDK TaskContext parameter, not a mock
        // funding interface or a fabricated source/permission constructor.
        let current = Default::default();
        let planning = QueryPlanningOwner::admit(&current, total).unwrap();
        let pool = Arc::clone(current.memory_pool());
        let current = Arc::new(current);
        let task = Arc::downgrade(&current);
        let runtime = Arc::downgrade(&current.runtime_env());
        let dropped = Arc::new(AtomicBool::new(false));
        let strong = ReadAllocation::new(
            &planning,
            ReadState {
                dropped: dropped.clone(),
                fault_on_drop: false,
            },
        )
        .unwrap();
        let weak = strong.downgrade();
        let weak_copy = weak.clone();
        let strong_copy = strong.clone();
        assert!(!strong.get().dropped.load(Ordering::SeqCst));
        assert_eq!(weak.with_live(|_| 41), Some(41));
        assert!(planning.reserve(1).is_err());
        assert_eq!(pool.reserved(), total);
        drop(strong);
        assert!(!dropped.load(Ordering::SeqCst));
        drop(strong_copy);
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(weak.with_live::<()>(|_| unreachable!()), None::<()>);
        assert!(planning.reserve(1).is_err());
        drop(current);
        assert!(task.upgrade().is_none());
        assert!(runtime.upgrade().is_none());
        drop(weak_copy);
        assert!(planning.reserve(quote).is_err());
        drop(planning);
        assert_eq!(pool.reserved(), total);
        drop(weak);
        assert_eq!(pool.reserved(), 0);
    }

    #[test]
    fn ordinary_last_strong_returns_only_its_original_allocation_payment() {
        let quote = allocation_quote::<u64>().unwrap();
        let current = Default::default();
        let total = QueryPlanningOwner::control_bytes().unwrap() + quote;
        let planning = QueryPlanningOwner::admit(&current, total).unwrap();
        let strong = ReadAllocation::new(&planning, 8_u64).unwrap();
        assert!(planning.reserve(quote).is_err());
        drop(strong);
        let original = planning.reserve(quote).unwrap();
        assert!(planning.reserve(1).is_err());
        drop(original);
        assert!(planning.reserve(quote).is_ok());
    }

    #[test]
    fn refusal_precedes_arc_construction_and_drops_the_caller_value() {
        let current = Default::default();
        let planning =
            QueryPlanningOwner::admit(&current, QueryPlanningOwner::control_bytes().unwrap())
                .unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let denied = ReadAllocation::new(
            &planning,
            ReadState {
                dropped: dropped.clone(),
                fault_on_drop: false,
            },
        );
        assert!(matches!(denied, Err(FundingError::Capacity)));
        assert!(dropped.load(Ordering::SeqCst));
    }

    #[test]
    fn source_drop_unwind_keeps_weak_block_paid_until_its_actual_drop() {
        let current = Default::default();
        let quote = allocation_quote::<ReadState>().unwrap();
        let total = QueryPlanningOwner::control_bytes().unwrap() + quote;
        let planning = QueryPlanningOwner::admit(&current, total).unwrap();
        let pool = Arc::clone(current.memory_pool());
        let dropped = Arc::new(AtomicBool::new(false));
        let strong = ReadAllocation::new(
            &planning,
            ReadState {
                dropped: dropped.clone(),
                fault_on_drop: true,
            },
        )
        .unwrap();
        let weak = strong.downgrade();
        let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(strong)));
        assert!(fault.is_err());
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(weak.with_live::<()>(|_| unreachable!()), None::<()>);
        assert!(planning.reserve(quote).is_err());
        drop(planning);
        assert_eq!(pool.reserved(), total);
        drop(weak);
        assert_eq!(pool.reserved(), 0);
    }

    #[test]
    fn a_borrow_callback_unwind_does_not_retain_a_hidden_strong_source() {
        let current = Default::default();
        let quote = allocation_quote::<ReadState>().unwrap();
        let planning = QueryPlanningOwner::admit(
            &current,
            QueryPlanningOwner::control_bytes().unwrap() + quote,
        )
        .unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let strong = ReadAllocation::new(
            &planning,
            ReadState {
                dropped: dropped.clone(),
                fault_on_drop: false,
            },
        )
        .unwrap();
        let weak = strong.downgrade();
        let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            weak.with_live::<()>(|_| panic!("deliberate borrow fault"))
        }));
        assert!(fault.is_err());
        assert!(!dropped.load(Ordering::SeqCst));
        drop(strong);
        assert!(dropped.load(Ordering::SeqCst));
        assert!(planning.reserve(quote).is_err());
        drop(weak);
        assert!(planning.reserve(quote).is_ok());
    }
}
