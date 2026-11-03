//! Subdivision of the ONE already-imported original HDFS fixed WORK loan.
//! A clone retains the same loan; it cannot create capacity, a task, source or
//! qualification. Kernel/future holders own their exact allocation subloan.
use crate::{HdfsAllocationLoan, HdfsExecutionError};
use std::alloc::Layout;
use std::sync::{Arc, Mutex};

struct Counter {
    used: usize,
    fault: bool,
}
pub(crate) struct ScopeState {
    counter: Mutex<Counter>,
    capacity: usize,
    construction: usize,
    original: Option<HdfsAllocationLoan>,
}
/// Only these private strong wrappers exist. The last wrapper frees ArcInner
/// before the moved finalizer destroys its Mutex and retires original WORK.
pub(crate) struct ScopeOwner(Option<Arc<ScopeState>>);
impl ScopeOwner {
    pub(crate) fn layout() -> Result<Layout, HdfsExecutionError> {
        let native = crate::source_range::hdfs_native_mutex_layout()?;
        let native = native
            .size()
            .checked_add(native.align() - 1)
            .ok_or(HdfsExecutionError::Capacity)?;
        let bytes = size_of::<ScopeState>()
            .checked_add(2 * size_of::<usize>() + native)
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<ScopeState>())
            .map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn new(
        original: HdfsAllocationLoan,
        capacity: usize,
    ) -> Result<Self, HdfsExecutionError> {
        let construction = Self::layout()?.size();
        if capacity < construction {
            return Err(HdfsExecutionError::Capacity);
        }
        let state = ScopeState {
            counter: Mutex::new(Counter {
                used: construction,
                fault: false,
            }),
            capacity,
            construction,
            original: Some(original),
        };
        // Its requested platform backing is prepaid in the SAME fixed WORK.
        drop(
            state
                .counter
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Ok(Self(Some(Arc::new(state))))
    }
    pub(crate) fn downgrade(&self) -> std::sync::Weak<ScopeState> {
        Arc::downgrade(self.0.as_ref().expect("control scope"))
    }
    pub(crate) fn upgrade(weak: &std::sync::Weak<ScopeState>) -> Option<Self> {
        weak.upgrade().map(|scope| Self(Some(scope)))
    }
    pub(crate) fn reserve(&self, layout: Layout) -> Result<HdfsControlLoan, HdfsExecutionError> {
        let state = self.0.as_deref().ok_or(HdfsExecutionError::Invariant)?;
        let mut counter = state
            .counter
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if counter.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        let next = counter
            .used
            .checked_add(layout.size())
            .filter(|next| *next <= state.capacity)
            .ok_or(HdfsExecutionError::Capacity)?;
        counter.used = next;
        drop(counter);
        Ok(HdfsControlLoan {
            owner: self.clone(),
            bytes: layout.size(),
        })
    }
}
impl Clone for ScopeOwner {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(self.0.as_ref().expect("control scope"))))
    }
}
impl Drop for ScopeOwner {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            let identity = Arc::as_ptr(&owner);
            let Some(mut state) = Arc::into_inner(owner) else {
                return;
            };
            let shell_retired = state
                .original
                .as_ref()
                .is_some_and(|original| original.clear_control_identity(identity).is_ok());
            let valid = shell_retired
                && state
                    .counter
                    .lock()
                    .is_ok_and(|counter| !counter.fault && counter.used == state.construction);
            let original = state.original.take();
            // Destroy the complete selected mutex/control backing before its
            // original loan. On an invariant fault retain the real debt.
            drop(state);
            if valid {
                drop(original);
            } else if let Some(original) = original {
                original.poison_account();
                std::mem::forget(original);
            }
        }
    }
}

/// Move-only real WORK allocation hold, suitable for the external kernel's
/// original fixed-control lifetime. Forgetting a future/kernel retains this
/// original loan and prevents a false actual-join/WORK-zero notification.
pub struct HdfsControlLoan {
    owner: ScopeOwner,
    bytes: usize,
}
impl Drop for HdfsControlLoan {
    fn drop(&mut self) {
        let Some(state) = self.owner.0.as_deref() else {
            return;
        };
        let mut counter = state.counter.lock().unwrap_or_else(|poison| {
            let mut counter = poison.into_inner();
            counter.fault = true;
            counter
        });
        if let Some(next) = counter.used.checked_sub(self.bytes) {
            counter.used = next;
        } else {
            counter.fault = true;
        }
        let fault = counter.fault;
        drop(counter);
        if fault && let Some(original) = &state.original {
            original.poison_account();
        }
    }
}
