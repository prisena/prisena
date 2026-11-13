//! Finite future subdivision of one EXISTING root-free Host operation. No new
//! issuer/account/pool, Self-Arc, external amount importer or physical fact.
use super::*;
use prisena_format_plugin_host::NativeRetainedCurrentLoan;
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
    source_constructed: bool,
    request_gone: bool,
    controller_expected: bool,
    controller_gone: bool,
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
    /// An adapter to this SAME real original's already reserved future escrow.
    /// No account, issuer, ScopeArc, deadline reset or allowance is created.
    pub fn native_response_payer(&self) -> NativeRetainedResponsePayer {
        NativeRetainedResponsePayer {
            original: self.original().clone(),
        }
    }

    fn original(&self) -> &OperationAccount {
        match self.kind.as_ref().expect("live original current loan") {
            Kind::Direct(v) => &v.operation,
            Kind::Future { original, .. } => original,
        }
    }
    // Readonly original identity observer for the real-loan component test;
    // production no longer exposes a per-CALL persistent-base payer capability.
    #[cfg(test)]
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
/// Strong original-account adapter for a controlled native response. It never
/// holds a response/Scope/connection, so native aliases cannot create a cycle.
#[derive(Clone)]
pub struct NativeRetainedResponsePayer {
    original: OperationAccount,
}
impl NativeRetainedResponsePayer {
    pub fn reserve_future(&self, layout: Layout, ipc: usize) -> BudgetResult<CurrentNativeLoan> {
        self.original.reserve_retained_future(layout, ipc)
    }
    pub fn poison_original(&self) {
        self.original.poison_retained_current();
    }
}
impl NativeRetainedCurrentLoan for CurrentNativeLoan {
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
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        crate::retained_ingress_allocator::before_current_loan_credit(self);
        match self.kind.take().expect("actual original loan") {
            Kind::Direct(permit) => drop(permit),
            Kind::Future { original, claim } => original.return_retained_future(claim),
        }
    }
}
impl OperationAccount {
    // Readonly component observation, never a loan/Source/physical receipt.
    #[cfg(all(
        feature = "host-test-support",
        feature = "hdfs-reader-test-barriers",
        target_os = "macos"
    ))]
    pub(crate) fn retained_financial_state(&self) -> Option<(usize, usize, usize, bool, bool)> {
        let state = lock(&self.0.state);
        state.retained_future.as_ref().map(|future| {
            (
                future.used.bytes,
                future.used.ipc_bytes,
                future.loans,
                future.control_gone,
                future.parent.is_none(),
            )
        })
    }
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
    pub(crate) fn install_retained_ui_future(&self, plan: RetainedFuturePlan) -> BudgetResult<()> {
        self.install_future_once(plan, 0, false)
    }
    pub(crate) fn install_retained_future(
        &self,
        plan: RetainedFuturePlan,
        construction: usize,
    ) -> BudgetResult<()> {
        self.install_future_once(plan, construction, true)
    }
    fn install_future_once(
        &self,
        plan: RetainedFuturePlan,
        construction: usize,
        source_constructed: bool,
    ) -> BudgetResult<()> {
        if self.0.root.is_some()
            || plan.capacity.size() == 0
            || plan.ipc_bytes > plan.capacity.size()
            || plan.ipc_bytes > CURRENT_IPC_CEILING
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.checkpoint()?;
        let existing = {
            let operation = lock(&self.0.state);
            if let Some(old) = &operation.retained_future {
                if !source_constructed
                    || old.source_constructed
                    || old.control_gone
                    || old.capacity.bytes != plan.capacity.size()
                    || old.capacity.ipc_bytes != plan.ipc_bytes
                {
                    return Err(BudgetFailure::InvalidClaim);
                }
                true
            } else {
                false
            }
        };
        let bytes = construction
            .checked_add(if existing { 0 } else { plan.capacity.size() })
            .ok_or(BudgetFailure::Limit)?;
        let mut permit = self.reserve_live_with_ipc_ceiling(
            Live {
                bytes,
                ipc_bytes: if existing { 0 } else { plan.ipc_bytes },
                ..Live::default()
            },
            Reservation::None,
            CURRENT_IPC_CEILING,
        )?;
        let mut operation = lock(&self.0.state);
        if existing {
            let Some(old) = operation.retained_future.as_mut() else {
                drop(operation);
                drop(permit);
                return Err(BudgetFailure::Accounting);
            };
            if old.source_constructed
                || old.control_gone
                || old.capacity.bytes != plan.capacity.size()
                || old.capacity.ipc_bytes != plan.ipc_bytes
            {
                drop(operation);
                drop(permit);
                return Err(BudgetFailure::InvalidClaim);
            }
            let Some(parent) = old.parent.and_then(|parent| parent.add(permit.claim)) else {
                drop(operation);
                drop(permit);
                return Err(BudgetFailure::Accounting);
            };
            old.parent = Some(parent);
            old.source_constructed = true;
            permit.claim = Live::default();
        } else {
            if operation.retained_future.is_some() {
                drop(operation);
                drop(permit);
                return Err(BudgetFailure::InvalidClaim);
            }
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
                source_constructed,
                request_gone: false,
                controller_expected: false,
                controller_gone: false,
            });
        }
        drop(operation);
        drop(permit);
        Ok(())
    }
    pub(crate) fn retained_ui_controller_expected(&self) -> BudgetResult<()> {
        let mut operation = lock(&self.0.state);
        let state = operation
            .retained_future
            .as_mut()
            .ok_or(BudgetFailure::Closed)?;
        if state.control_gone || state.controller_expected {
            return Err(BudgetFailure::InvalidClaim);
        }
        state.controller_expected = true;
        Ok(())
    }
    /// Only the original-paid controller loan's exact source consuming unbox
    /// path calls this; no amount/peer ID can establish the actual Box fact.
    pub(crate) fn retained_ui_controller_box_gone(&self) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            return;
        }
        if let Some(state) = operation.retained_future.as_mut() {
            state.controller_gone = true;
            known_unpublished(&mut aggregate, &mut operation);
        }
    }
    /// PreparedIngress calls only AFTER its actual RequestBacking Box is gone.
    pub(crate) fn retained_ui_request_box_gone(&self) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            return;
        }
        if let Some(state) = operation.retained_future.as_mut() {
            state.request_gone = true;
            known_unpublished(&mut aggregate, &mut operation);
        }
    }
    /// Check delivery of an already produced response backed by this sealed
    /// current. Its future remains owned through the response's source scope.
    pub(crate) fn check_retained_response_delivery(&self) -> BudgetResult<()> {
        let aggregate = lock(&self.0.aggregate.state);
        let operation = lock(&self.0.state);
        if aggregate.fault || operation.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !operation.closed
            || !operation.retained_future.as_ref().is_some_and(|future| {
                future.source_constructed && future.parent.is_some() && !future.control_gone
            })
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        if Instant::now() >= self.0.deadline {
            return Err(BudgetFailure::Deadline);
        }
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
        if state.control_gone || !state.source_constructed {
            aggregate.fault = true;
            operation.fault = true;
            return;
        }
        state.control_gone = true;
        retire_parent(&mut aggregate, &mut operation);
    }
}
fn known_unpublished(aggregate: &mut AggregateState, operation: &mut OperationState) {
    let Some(state) = operation.retained_future.as_mut() else {
        return;
    };
    if !state.source_constructed
        && state.request_gone
        && (!state.controller_expected || state.controller_gone)
    {
        state.control_gone = true;
        retire_parent(aggregate, operation);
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
    fn early_same_future_survives_seal_until_real_request_controller_and_last_value_are_gone() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let original = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        let plan = RetainedFuturePlan {
            capacity: Layout::from_size_align(65536, 1).unwrap(),
            ipc_bytes: 32768,
        };
        original.install_retained_ui_future(plan).unwrap();
        original.retained_ui_controller_expected().unwrap();
        let req_payment = original
            .reserve_retained_current(Layout::new::<[u8; 32]>(), 32)
            .unwrap();
        let ctl_payment = original
            .reserve_retained_current(Layout::new::<[u8; 48]>(), 0)
            .unwrap();
        let request = Box::new([0u8; 32]);
        let controller = Box::new([0u8; 48]);
        let held = original
            .reserve_retained_future(Layout::new::<[u8; 128]>(), 128)
            .unwrap();
        original.close_admission();
        assert!(
            original
                .reserve_retained_current(Layout::new::<u8>(), 0)
                .is_err()
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&[
            (
                &*request as *const [u8; 32] as usize,
                Layout::new::<[u8; 32]>(),
            ),
            (
                &*controller as *const [u8; 48] as usize,
                Layout::new::<[u8; 48]>(),
            ),
        ]);
        drop(request);
        drop(controller);
        #[cfg(not(feature = "storage-browser-measurements"))]
        {
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            crate::retained_ingress_allocator::clear();
        }
        original.retained_ui_request_box_gone();
        original.retained_ui_controller_box_gone();
        drop(req_payment);
        drop(ctl_payment);
        assert!(
            original.snapshot().live.bytes > baseline.bytes,
            "late real value retains SAME parent after seal"
        );
        drop(held);
        assert_eq!(original.snapshot().live, baseline);
    }
    #[test]
    fn early_plan_duplicate_or_changed_capacity_refuses_without_reminting() {
        let _serial = TEST_LOCK.blocking_lock();
        let a = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let before = a.snapshot().live;
        let plan = RetainedFuturePlan {
            capacity: Layout::from_size_align(8192, 1).unwrap(),
            ipc_bytes: 4096,
        };
        a.install_retained_ui_future(plan).unwrap();
        let held = a.snapshot().live;
        assert!(a.install_retained_ui_future(plan).is_err());
        assert!(
            a.install_retained_future(
                RetainedFuturePlan {
                    capacity: Layout::from_size_align(8193, 1).unwrap(),
                    ipc_bytes: 4096
                },
                64
            )
            .is_err()
        );
        assert_eq!(a.snapshot().live, held);
        a.retained_ui_request_box_gone();
        assert_eq!(a.snapshot().live, before);
    }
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
