//! The SAME original Open's separate bootstrap VALUES/control-retention escrow.
//! It is not WORK, Q, output, an account or source qualification. Every alias
//! retains prior original payment; no post-join current check remints capacity.
use crate::{HdfsAllocationLoan, HdfsExecutionError};
use std::{
    alloc::Layout,
    sync::{Arc, Mutex},
};

#[cfg(test)]
type SubloanCreditObserver = fn(usize, usize);
#[cfg(test)]
std::thread_local! {static SUBLOAN_CREDIT_OBSERVER:std::cell::Cell<Option<SubloanCreditObserver>>=const{std::cell::Cell::new(None)};}
#[cfg(test)]
pub(crate) fn set_subloan_credit_observer(observer: Option<fn(usize, usize)>) {
    SUBLOAN_CREDIT_OBSERVER.with(|value| value.set(observer));
}
struct Counter {
    live: usize,
    ipc: usize,
    fault: bool,
}
struct ScopeState {
    counter: Mutex<Counter>,
    live_capacity: usize,
    ipc_capacity: usize,
    construction: usize,
    original: Option<HdfsAllocationLoan>,
    #[cfg(test)]
    before_credit: Option<fn()>,
}
/// Private strong wrappers only: no Arc, Weak or raw ownership escapes.
/// The final wrapper frees its actual Arc shell before the state/mutex and
/// before the original debt. The account retains no strong/Weak scope link.
pub struct HdfsBootstrapScope(Option<Arc<ScopeState>>);
impl HdfsBootstrapScope {
    #[cfg(test)]
    pub(crate) fn observed_source_subloans(&self) -> (usize, usize, bool) {
        let counter = self
            .0
            .as_ref()
            .expect("actual scope")
            .counter
            .lock()
            .unwrap();
        (counter.live, counter.ipc, counter.fault)
    }
    #[cfg(test)]
    pub(crate) fn reserve_remaining_source_for_test(
        &self,
    ) -> Result<HdfsBootstrapLoan, HdfsExecutionError> {
        let remaining = {
            let scope = self.0.as_ref().ok_or(HdfsExecutionError::Invariant)?;
            let counter = scope
                .counter
                .lock()
                .map_err(|_| HdfsExecutionError::Invariant)?;
            scope
                .live_capacity
                .checked_sub(counter.live)
                .ok_or(HdfsExecutionError::Invariant)?
        };
        self.reserve(
            Layout::from_size_align(remaining, 1).map_err(|_| HdfsExecutionError::Capacity)?,
            0,
        )
    }
    pub(crate) fn belongs_to_original(&self, original: &crate::HdfsExecutionHandle) -> bool {
        self.0
            .as_ref()
            .and_then(|scope| scope.original.as_ref())
            .is_some_and(|loan| loan.belongs_to_original(original))
    }
    pub fn requested_layout() -> Result<Layout, HdfsExecutionError> {
        let native = crate::source_range::hdfs_native_mutex_layout()?;
        let native = native
            .size()
            .checked_add(native.align() - 1)
            .ok_or(HdfsExecutionError::Capacity)?;
        let bytes = size_of::<ScopeState>()
            .checked_add(2 * size_of::<usize>())
            .and_then(|n| n.checked_add(native))
            .ok_or(HdfsExecutionError::Capacity)?;
        Layout::from_size_align(bytes, align_of::<ScopeState>())
            .map_err(|_| HdfsExecutionError::Capacity)
    }
    pub(crate) fn new(
        original: HdfsAllocationLoan,
        live_capacity: usize,
        ipc_capacity: usize,
    ) -> Result<Self, HdfsExecutionError> {
        let construction = Self::requested_layout()?.size();
        if live_capacity < construction || ipc_capacity == 0 || ipc_capacity > live_capacity {
            return Err(HdfsExecutionError::Capacity);
        }
        let state = ScopeState {
            counter: Mutex::new(Counter {
                live: construction,
                ipc: 0,
                fault: false,
            }),
            live_capacity,
            ipc_capacity,
            construction,
            original: Some(original),
            #[cfg(test)]
            before_credit: None,
        };
        // Selected native mutex requested backing is paid before its real lazy
        // allocation; do not race the constructor using an unfunded alias.
        drop(
            state
                .counter
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Ok(Self(Some(Arc::new(state))))
    }
    /// Reserve only from this already prepaid bounded future escrow. Permits
    /// remain move-only and may retire after producer join. The caller destroys
    /// the actual backing AND owner shell before dropping the returned loan.
    pub fn reserve(
        &self,
        layout: Layout,
        ipc_bytes: usize,
    ) -> Result<HdfsBootstrapLoan, HdfsExecutionError> {
        let scope = self.0.as_deref().ok_or(HdfsExecutionError::Invariant)?;
        let mut counter = scope
            .counter
            .lock()
            .map_err(|_| HdfsExecutionError::Invariant)?;
        if counter.fault {
            return Err(HdfsExecutionError::Invariant);
        }
        if ipc_bytes > layout.size() {
            return Err(HdfsExecutionError::Capacity);
        }
        let live = counter
            .live
            .checked_add(layout.size())
            .filter(|n| *n <= scope.live_capacity)
            .ok_or(HdfsExecutionError::Capacity)?;
        let ipc = counter
            .ipc
            .checked_add(ipc_bytes)
            .filter(|n| *n <= scope.ipc_capacity)
            .ok_or(HdfsExecutionError::Capacity)?;
        counter.live = live;
        counter.ipc = ipc;
        drop(counter);
        Ok(HdfsBootstrapLoan {
            scope: self.clone(),
            live: layout.size(),
            ipc: ipc_bytes,
        })
    }
}
impl Clone for HdfsBootstrapScope {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(self.0.as_ref().expect("bootstrap scope"))))
    }
}
impl Drop for HdfsBootstrapScope {
    fn drop(&mut self) {
        let Some(owner) = self.0.take() else {
            return;
        };
        let Some(mut state) = Arc::into_inner(owner) else {
            return;
        };
        // Arc::into_inner has physically freed its shell; no Weak exists.
        let valid = !std::thread::panicking()
            && state.counter.lock().is_ok_and(|counter| {
                !counter.fault && counter.live == state.construction && counter.ipc == 0
            });
        let original = state.original.take();
        #[cfg(test)]
        let before_credit = state.before_credit;
        drop(state); // actual native mutex/control before original loan
        if valid {
            #[cfg(test)]
            if let Some(before_credit) = before_credit {
                before_credit();
            }
            drop(original);
        } else if let Some(original) = original {
            original.poison_account();
            std::mem::forget(original);
        }
    }
}
pub struct HdfsBootstrapLoan {
    scope: HdfsBootstrapScope,
    live: usize,
    ipc: usize,
}
impl Drop for HdfsBootstrapLoan {
    fn drop(&mut self) {
        let Some(scope) = self.scope.0.as_deref() else {
            return;
        };
        let mut counter = scope.counter.lock().unwrap_or_else(|poison| {
            let mut counter = poison.into_inner();
            counter.fault = true;
            counter
        });
        if std::thread::panicking() {
            counter.fault = true;
        }
        if !counter.fault {
            #[cfg(test)]
            SUBLOAN_CREDIT_OBSERVER.with(|value| {
                if let Some(observe) = value.get() {
                    observe(self.live, self.ipc);
                }
            });
            match (
                counter.live.checked_sub(self.live),
                counter.ipc.checked_sub(self.ipc),
            ) {
                (Some(live), Some(ipc)) if live >= scope.construction => {
                    counter.live = live;
                    counter.ipc = ipc;
                }
                _ => counter.fault = true,
            }
        }
        let fault = counter.fault;
        drop(counter);
        if fault && let Some(original) = &scope.original {
            original.poison_account();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_execution::{
        HdfsExecutionOwner,
        tests::{info, profile, sender_deallocation},
    };
    use tokio_util::sync::CancellationToken;
    #[test]
    fn actual_bootstrap_arc_shell_is_freed_before_original_credit_and_last_alias_controls_it() {
        let info = info();
        let original = HdfsExecutionOwner::import_prejob_original_open(
            profile(),
            &info,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle = original.handle();
        let mut scope = handle.bootstrap_scope().unwrap();
        fn before_credit() {
            assert!(
                sender_deallocation::both_freed(),
                "actual original bootstrap Arc shell must free before its payment"
            );
        }
        Arc::get_mut(scope.0.as_mut().unwrap())
            .unwrap()
            .before_credit = Some(before_credit);
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<ScopeState>())
            .unwrap();
        let address = (Arc::as_ptr(scope.0.as_ref().unwrap()) as usize)
            .checked_sub(offset)
            .unwrap();
        let _watch = sender_deallocation::watch_two(address, address);
        let alias = scope.clone();
        let paid = scope
            .reserve(Layout::array::<u8>(128).unwrap(), 128)
            .unwrap();
        drop(scope);
        drop(alias);
        assert!(!sender_deallocation::both_freed());
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            info.bootstrap_values_predebited_bytes
        );
        drop(paid);
        assert!(sender_deallocation::both_freed());
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert_eq!(handle.usage().bootstrap_ipc_bytes, 0);
    }
    #[test]
    fn panic_during_bootstrap_owner_destruction_preserves_original_debt_and_fault() {
        let info = info();
        let original = HdfsExecutionOwner::import_prejob_original_open(
            profile(),
            &info,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle = original.handle();
        let scope = handle.bootstrap_scope().unwrap();
        let paid = scope
            .reserve(Layout::array::<u8>(128).unwrap(), 128)
            .unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _scope = scope;
            let _paid = paid;
            panic!("injected actual bootstrap caller unwind");
        }));
        assert!(result.is_err());
        assert!(handle.usage().fault);
        assert_eq!(
            handle.usage().bootstrap_values_bytes,
            info.bootstrap_values_predebited_bytes
        );
        assert_eq!(
            handle.usage().bootstrap_ipc_bytes,
            info.bootstrap_ipc_predebited_bytes
        );
    }
}
