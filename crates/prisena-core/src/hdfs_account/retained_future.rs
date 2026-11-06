//! Finite future subdivision of one EXISTING root-free Host operation. No new
//! issuer/account/pool, Self-Arc, external amount importer or physical fact.
use super::*;
use prisena_format_plugin_host::{NativeHostBaseLoan, NativeRetainedCurrentLoan};
use std::{
    alloc::Layout,
    sync::atomic::{AtomicBool, Ordering},
};
const CURRENT_IPC_CEILING: usize = 64 * 1024 * 1024;
#[derive(Clone, Copy)]
pub(crate) struct RetainedFuturePlan {
    pub capacity: Layout,
    pub ipc_bytes: usize,
}
#[derive(Clone, Copy)]
pub(super) struct State {
    parent: Option<Live>,
    capacity: Live,
    used: Live,
    loans: usize,
    control_gone: bool,
}
enum Kind {
    Direct(Permit),
    Future {
        original: OperationAccount,
        claim: Live,
    },
}
/// Opaque genuine original loan; no Clone/Default/serde/amount constructor.
/// Direct loans and escrow subdivisions both belong to the SAME original bank.
pub struct CurrentNativeLoan {
    kind: Option<Kind>,
    poisoned: AtomicBool,
}
impl CurrentNativeLoan {
    fn original(&self) -> &OperationAccount {
        match self.kind.as_ref().expect("live original current loan") {
            Kind::Direct(v) => &v.operation,
            Kind::Future { original, .. } => original,
        }
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        match self.kind.as_ref() {
            Some(Kind::Direct(v)) => v.belongs_to(original),
            Some(Kind::Future {
                original: owned, ..
            }) => Arc::ptr_eq(
                owned.0.0.as_ref().expect("actual original"),
                original.0.0.as_ref().expect("actual original"),
            ),
            None => false,
        }
    }
    pub(crate) fn poison(&self) {
        self.poisoned.store(true, Ordering::Release);
        self.original().poison_retained_current();
    }
}
impl NativeRetainedCurrentLoan for CurrentNativeLoan {
    fn poison_original(&self) {
        self.poison();
    }
}
impl NativeHostBaseLoan for CurrentNativeLoan {
    fn poison_original(&self) {
        self.poison();
    }
}
impl Drop for CurrentNativeLoan {
    fn drop(&mut self) {
        if self.kind.is_none() {
            return;
        }
        if std::thread::panicking()
            || self.poisoned.load(Ordering::Acquire)
            || self.original().retained_source_faulted()
        {
            self.original().poison_retained_current();
            std::mem::forget(self.kind.take());
            return;
        }
        match self.kind.take().expect("actual original loan") {
            Kind::Direct(permit) => drop(permit),
            Kind::Future { original, claim } => original.return_retained_future(claim),
        }
    }
}
impl OperationAccount {
    #[cfg(test)]
    pub(crate) fn retained_future_test_state(&self) -> (usize, usize, usize, bool) {
        let state = lock(&self.0.state);
        let future = state.retained_future.as_ref().expect("fixture future");
        (
            future.used.bytes,
            future.used.ipc_bytes,
            future.loans,
            future.control_gone,
        )
    }
    pub(crate) fn poison_retained_current(&self) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        aggregate.fault = true;
        operation.fault = true;
    }
    pub(crate) fn retained_source_faulted(&self) -> bool {
        let aggregate = lock(&self.0.aggregate.state);
        let operation = lock(&self.0.state);
        aggregate.fault || operation.fault
    }
    pub(crate) fn reserve_retained_current(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<CurrentNativeLoan> {
        if self.0.root.is_some() || ipc > layout.size() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let permit = self.reserve_live_with_ipc_ceiling(
            Live {
                bytes: layout.size(),
                ipc_bytes: ipc,
                ..Live::default()
            },
            Reservation::None,
            CURRENT_IPC_CEILING,
        )?;
        Ok(CurrentNativeLoan {
            kind: Some(Kind::Direct(permit)),
            poisoned: AtomicBool::new(false),
        })
    }
    pub(crate) fn install_retained_future(
        &self,
        plan: RetainedFuturePlan,
        construction: usize,
    ) -> BudgetResult<()> {
        if self.0.root.is_some()
            || plan.capacity.size() == 0
            || plan.ipc_bytes > plan.capacity.size()
            || plan.ipc_bytes > CURRENT_IPC_CEILING
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.checkpoint()?;
        if lock(&self.0.state).retained_future.is_some() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let bytes = plan
            .capacity
            .size()
            .checked_add(construction)
            .ok_or(BudgetFailure::Limit)?;
        let mut permit = self.reserve_live_with_ipc_ceiling(
            Live {
                bytes,
                ipc_bytes: plan.ipc_bytes,
                ..Live::default()
            },
            Reservation::None,
            CURRENT_IPC_CEILING,
        )?;
        let mut operation = lock(&self.0.state);
        if operation.retained_future.is_some() {
            drop(operation);
            drop(permit);
            return Err(BudgetFailure::InvalidClaim);
        }
        // This is the ACTUAL once-reserved claim, including the existing
        // reserve_live loan bookkeeping. Move it inline without a Self-Arc or
        // a refund; generic host caps/assignment/spent remain unchanged.
        let parent = std::mem::take(&mut permit.claim);
        operation.retained_future = Some(State {
            parent: Some(parent),
            capacity: Live {
                bytes: plan.capacity.size(),
                ipc_bytes: plan.ipc_bytes,
                ..Live::default()
            },
            used: Live::default(),
            loans: 0,
            control_gone: false,
        });
        drop(operation);
        drop(permit);
        Ok(())
    }
    /// Previously reserved finite storage can finish after seal/deadline. This
    /// never invokes reserve_live, checkpoint, or starts a new operation.
    pub(crate) fn reserve_retained_future(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<CurrentNativeLoan> {
        if ipc > layout.size() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            return Err(BudgetFailure::Accounting);
        }
        let state = operation
            .retained_future
            .as_mut()
            .ok_or(BudgetFailure::Closed)?;
        if state.parent.is_none() || state.control_gone {
            return Err(BudgetFailure::Closed);
        }
        let claim = Live {
            bytes: layout.size(),
            ipc_bytes: ipc,
            ..Live::default()
        };
        let used = state
            .used
            .add(claim)
            .filter(|n| n.fits(state.capacity))
            .ok_or(BudgetFailure::Limit)?;
        let loans = state
            .loans
            .checked_add(1)
            .ok_or(BudgetFailure::Accounting)?;
        state.used = used;
        state.loans = loans;
        Ok(CurrentNativeLoan {
            kind: Some(Kind::Future {
                original: self.clone(),
                claim,
            }),
            poisoned: AtomicBool::new(false),
        })
    }
    fn return_retained_future(&self, claim: Live) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            aggregate.fault = true;
            operation.fault = true;
            return;
        }
        let Some(state) = operation.retained_future.as_mut() else {
            aggregate.fault = true;
            operation.fault = true;
            return;
        };
        let Some(used) = state.used.subtract(claim) else {
            aggregate.fault = true;
            operation.fault = true;
            return;
        };
        let Some(loans) = state.loans.checked_sub(1) else {
            aggregate.fault = true;
            operation.fault = true;
            return;
        };
        state.used = used;
        state.loans = loans;
        retire_parent(&mut aggregate, &mut operation);
    }
    /// Only the private genuine outside-wrapper finalizer can construct this
    /// proof, after scope Arc and BridgeBox are actually freed and the real
    /// Host physical token is consumed. Counts alone cannot call this method.
    pub(crate) fn retained_source_controls_gone(
        &self,
        _proof: crate::host::NativeScopePhysicalRetired,
    ) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            aggregate.fault = true;
            operation.fault = true;
            return;
        }
        let Some(state) = operation.retained_future.as_mut() else {
            aggregate.fault = true;
            operation.fault = true;
            return;
        };
        if state.control_gone {
            aggregate.fault = true;
            operation.fault = true;
            return;
        }
        state.control_gone = true;
        retire_parent(&mut aggregate, &mut operation);
    }
}
fn retire_parent(aggregate: &mut AggregateState, operation: &mut OperationState) {
    let Some(state) = operation.retained_future.as_ref() else {
        return;
    };
    if !state.control_gone || state.loans != 0 {
        return;
    }
    if state.used != Live::default() {
        aggregate.fault = true;
        operation.fault = true;
        return;
    }
    let Some(parent) = state.parent else { return };
    let (Some(global), Some(local)) = (
        aggregate.live.subtract(parent),
        operation.live.subtract(parent),
    ) else {
        aggregate.fault = true;
        operation.fault = true;
        return;
    };
    aggregate.live = global;
    operation.live = local;
    operation
        .retained_future
        .as_mut()
        .expect("actual parent claim")
        .parent = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    #[test]
    fn current_ipc_policy_does_not_change_generic_host_limits_or_issue_another_account() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let current = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let generic = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        // Accounting-only capacity fixture: no backing constructor/publication
        // occurs; these opaque loans do not qualify a native source/profile.
        let current_loan = current
            .reserve_retained_current(
                Layout::from_size_align(CURRENT_IPC_CEILING, 1).unwrap(),
                CURRENT_IPC_CEILING,
            )
            .unwrap();
        assert!(current_loan.belongs_to(&current) && !current_loan.belongs_to(&generic));
        let before = current.snapshot().live;
        assert!(matches!(
            current.reserve_retained_current(Layout::new::<u8>(), 1),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(current.snapshot().live, before);
        let ordinary = generic.reserve_ipc_owned(CURRENT_IPC_CEILING + 1).unwrap();
        assert_eq!(ordinary.claim().ipc_bytes, CURRENT_IPC_CEILING + 1);
        drop(ordinary);
        drop(current_loan);
        drop((current, generic));
        assert_eq!(aggregate.snapshot().live, baseline);
    }
}
