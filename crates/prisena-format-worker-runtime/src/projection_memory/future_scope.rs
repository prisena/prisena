//! Prior bounded future storage of the SAME existing retained current.
//! It is not an Open/bootstrap/Source loan, new issuer, pool or native qualifier.
use super::*;
use std::alloc::Layout;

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
    original: Option<RetainedProjectionPermit>,
    #[cfg(test)]
    before_credit: Option<fn()>,
}
/// Only private strong wrappers exist. No Arc/Weak/raw ownership escapes.
/// Final Arc, counter and native mutex free before the retained original fee.
pub struct RetainedProjectionFutureScope(Option<Arc<ScopeState>>);
impl RetainedProjectionFutureScope {
    pub fn requested_layout() -> Result<Layout, PayloadMemoryError> {
        let native = crate::source_range::hdfs_native_mutex_layout()
            .map_err(|_| PayloadMemoryError::Capacity)?;
        let native = native
            .size()
            .checked_add(native.align() - 1)
            .ok_or(PayloadMemoryError::Capacity)?;
        let (arc, _) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<ScopeState>())
            .map_err(|_| PayloadMemoryError::Capacity)?;
        let bytes = arc
            .pad_to_align()
            .size()
            .checked_add(native)
            .ok_or(PayloadMemoryError::Capacity)?;
        Layout::from_size_align(bytes, arc.align()).map_err(|_| PayloadMemoryError::Capacity)
    }
    /// Subdivide only a prior retained escrow; never checks or revives current.
    /// Actual backing AND its owner shell must free before dropping this loan.
    pub fn reserve(
        &self,
        layout: Layout,
        ipc_bytes: usize,
    ) -> Result<RetainedProjectionFutureLoan, PayloadMemoryError> {
        let scope = self.0.as_deref().ok_or(PayloadMemoryError::Invariant)?;
        let mut counter = match scope.counter.lock() {
            Ok(counter) => counter,
            Err(poisoned) => {
                let mut counter = poisoned.into_inner();
                counter.fault = true;
                drop(counter);
                self.poison_original();
                return Err(PayloadMemoryError::Invariant);
            }
        };
        if counter.fault {
            return Err(PayloadMemoryError::Invariant);
        }
        if ipc_bytes > layout.size() {
            return Err(PayloadMemoryError::Capacity);
        }
        let live = counter
            .live
            .checked_add(layout.size())
            .filter(|live| *live <= scope.live_capacity)
            .ok_or(PayloadMemoryError::Capacity)?;
        let ipc = counter
            .ipc
            .checked_add(ipc_bytes)
            .filter(|ipc| *ipc <= scope.ipc_capacity)
            .ok_or(PayloadMemoryError::Capacity)?;
        counter.live = live;
        counter.ipc = ipc;
        drop(counter);
        Ok(RetainedProjectionFutureLoan {
            scope: self.clone(),
            live: layout.size(),
            ipc: ipc_bytes,
        })
    }
    pub(crate) fn poison_original(&self) {
        if let Some(scope) = self.0.as_deref() {
            let mut counter = scope
                .counter
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            counter.fault = true;
            drop(counter);
            if let Some(original) = &scope.original {
                original.poison_original();
            }
        }
    }
}
impl Clone for RetainedProjectionFutureScope {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(
            self.0.as_ref().expect("live retained future scope"),
        )))
    }
}
impl Drop for RetainedProjectionFutureScope {
    fn drop(&mut self) {
        let Some(actual) = self.0.take() else {
            return;
        };
        let Some(mut state) = Arc::into_inner(actual) else {
            return;
        };
        let valid = !std::thread::panicking()
            && state.counter.lock().is_ok_and(|counter| {
                !counter.fault && counter.live == state.construction && counter.ipc == 0
            });
        let original = state.original.take();
        #[cfg(test)]
        let before_credit = state.before_credit;
        drop(state); // Actual mutex/control and Arc backing are physically gone.
        if valid {
            #[cfg(test)]
            if let Some(hook) = before_credit {
                hook();
            }
            drop(original);
        } else if let Some(original) = original {
            original.poison_original();
            std::mem::forget(original);
        }
    }
}
/// Move-only subdivision; its last owner retains the same prior escrow.
pub struct RetainedProjectionFutureLoan {
    scope: RetainedProjectionFutureScope,
    live: usize,
    ipc: usize,
}
impl Drop for RetainedProjectionFutureLoan {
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
        if fault {
            self.scope.poison_original();
        }
    }
}
impl RetainedProjectionContext {
    /// The actual current creates this scope BEFORE constructor/future use.
    /// Full escrow live/IPC competes in the SAME existing global/native limits.
    /// New scopes are refused after callback close/cancel/stop; prior aliases
    /// may consume only this already retained finite escrow thereafter.
    pub fn reserve_future_scope(
        &self,
        capacity: Layout,
        ipc_bytes: usize,
    ) -> Result<RetainedProjectionFutureScope, PayloadMemoryError> {
        let construction = RetainedProjectionFutureScope::requested_layout()?.size();
        if capacity.size() < construction || ipc_bytes == 0 || ipc_bytes > capacity.size() {
            return Err(PayloadMemoryError::Capacity);
        }
        self.operation.ledger.update(|state| {
            let current = state
                .operation(self.operation.operation)
                .ok_or(PayloadMemoryError::Closed)?;
            if current.native.is_none() {
                return Err(PayloadMemoryError::Foreign);
            }
            Ok(())
        })?;
        let original = self.reserve_native_layout(capacity, ipc_bytes as u64)?;
        let state = ScopeState {
            counter: Mutex::new(Counter {
                live: construction,
                ipc: 0,
                fault: false,
            }),
            live_capacity: capacity.size(),
            ipc_capacity: ipc_bytes,
            construction,
            original: Some(original),
            #[cfg(test)]
            before_credit: None,
        };
        // The exact selected native mutex is paid before its lazy allocation.
        drop(
            state
                .counter
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Ok(RetainedProjectionFutureScope(Some(Arc::new(state))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledger(bytes: u64) -> Arc<PayloadMemoryLedger> {
        PayloadMemoryLedger::new(bytes, 1, CancellationToken::new(), Arc::new(Notify::new()))
    }
    #[test]
    fn actual_current_ends_once_while_only_prior_finite_future_escrow_survives() {
        let node = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let capacity = RetainedProjectionFutureScope::requested_layout()
            .unwrap()
            .size()
            + 512;
        let ledger = ledger(node + capacity as u64);
        let owner = ledger
            .open_native_current(
                CancellationToken::new(),
                node + capacity as u64,
                capacity as u64,
            )
            .unwrap();
        let current = owner.context();
        let future = current
            .reserve_future_scope(Layout::array::<u8>(capacity).unwrap(), capacity)
            .unwrap();
        assert_eq!(ledger.usage().reserved, node + capacity as u64);
        drop(owner);
        assert_eq!(current.checkpoint(), Err(PayloadMemoryError::Closed));
        assert!(matches!(
            current.reserve_future_scope(Layout::array::<u8>(capacity).unwrap(), capacity),
            Err(PayloadMemoryError::Closed)
        ));
        let retained = future
            .reserve(Layout::array::<u8>(512).unwrap(), 512)
            .unwrap();
        assert!(matches!(
            future.reserve(Layout::array::<u8>(1).unwrap(), 1),
            Err(PayloadMemoryError::Capacity)
        ));
        drop(future);
        assert_eq!(ledger.usage().reserved, node + capacity as u64);
        assert_eq!(ledger.usage().operations, 1);
        drop(retained);
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
        assert!(!ledger.usage().fault);
    }
    #[test]
    fn actual_future_arc_and_mutex_retire_before_original_current_escrow_credit() {
        let node = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let capacity = RetainedProjectionFutureScope::requested_layout()
            .unwrap()
            .size()
            + 128;
        let ledger = ledger(node + capacity as u64);
        let owner = ledger
            .open_native_current(
                CancellationToken::new(),
                node + capacity as u64,
                capacity as u64,
            )
            .unwrap();
        let mut future = owner
            .context()
            .reserve_future_scope(Layout::array::<u8>(capacity).unwrap(), capacity)
            .unwrap();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<ScopeState>())
            .unwrap();
        let address = (Arc::as_ptr(future.0.as_ref().unwrap()) as usize)
            .checked_sub(offset)
            .unwrap();
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        fn before_credit() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual future Arc must free before current fee"
            );
        }
        Arc::get_mut(future.0.as_mut().unwrap())
            .unwrap()
            .before_credit = Some(before_credit);
        let alias = future.clone();
        let retained = alias
            .reserve(Layout::array::<u8>(128).unwrap(), 128)
            .unwrap();
        drop(owner);
        drop(future);
        drop(alias);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(retained);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
    }
    #[test]
    fn panic_in_future_owner_keeps_exact_original_current_debt_and_fault() {
        let node = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let capacity = RetainedProjectionFutureScope::requested_layout()
            .unwrap()
            .size()
            + 128;
        let ledger = ledger(node + capacity as u64);
        let owner = ledger
            .open_native_current(
                CancellationToken::new(),
                node + capacity as u64,
                capacity as u64,
            )
            .unwrap();
        let future = owner
            .context()
            .reserve_future_scope(Layout::array::<u8>(capacity).unwrap(), capacity)
            .unwrap();
        let retained = future
            .reserve(Layout::array::<u8>(128).unwrap(), 128)
            .unwrap();
        drop(owner);
        drop(future);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _retained = retained;
            panic!("actual future owner unwind");
        }));
        assert!(panic.is_err());
        assert!(ledger.usage().fault);
        assert_eq!(ledger.usage().reserved, node + capacity as u64);
        assert_eq!(ledger.usage().operations, 1);
    }
}
