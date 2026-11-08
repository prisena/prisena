//! One named event-future subdivision of the SAME actual operation bank.
//! Record data holds no Arc, Permit, Scope, Node or other strong back edge.
//! Capacity is installed from the independent compiled Host source plan before
//! cancellation. Message fields can select an existing original, never mint it.
use super::*;
use crate::host::{NativeJobChannelControlsRetired, NativeJobEventControlsRetired};
use std::{
    alloc::Layout,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy)]
pub(crate) struct NativeJobEventFuturePlan {
    pub capacity: Layout,
    pub ipc_bytes: usize,
}
#[derive(Clone, Copy)]
pub(super) struct State {
    parent: Option<Live>,
    capacity: Live,
    used: Live,
    loans: usize,
    controls_gone: bool,
    raw_domain_registered: bool,
    raw_controls_gone: bool,
}
#[derive(Clone, Copy)]
enum Domain {
    Event,
    RawChannel,
}

/// This domain cannot turn into the ordinary retained-response payer or be
/// reconstructed from a wire amount. Its original remains outside bank State.
pub(crate) struct NativeJobEventLoan {
    original: Option<OperationAccount>,
    claim: Live,
    poisoned: AtomicBool,
}
impl NativeJobEventLoan {
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.original.as_ref().is_some_and(|owned| {
            Arc::ptr_eq(
                owned.0.0.as_ref().expect("actual event original"),
                original.0.0.as_ref().expect("actual target original"),
            )
        })
    }
    pub(crate) fn poison(&self) {
        self.poisoned.store(true, Ordering::Release);
        if let Some(original) = &self.original {
            original.poison_native_job_event();
        }
    }
}
impl Drop for NativeJobEventLoan {
    fn drop(&mut self) {
        let Some(original) = self.original.take() else {
            return;
        };
        if std::thread::panicking()
            || self.poisoned.load(Ordering::Acquire)
            || original.retained_source_faulted()
        {
            original.poison_native_job_event();
            std::mem::forget(original);
            return;
        }
        original.return_native_job_event(self.claim);
    }
}
impl OperationAccount {
    /// Install exactly once, while the actual original is live. The call site
    /// independently quotes all real source allocations and overlap; this
    /// record is neither a second account nor an allowance beyond existing caps.
    pub(crate) fn install_native_job_event_future(
        &self,
        plan: NativeJobEventFuturePlan,
    ) -> BudgetResult<()> {
        if plan.capacity.size() == 0 || plan.ipc_bytes > plan.capacity.size() {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.checkpoint()?;
        if lock(&self.0.state).native_job_event_future.is_some() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut parent = self.reserve_live(
            Live {
                bytes: plan.capacity.size(),
                ipc_bytes: plan.ipc_bytes,
                ..Live::default()
            },
            Reservation::None,
        )?;
        let mut state = lock(&self.0.state);
        if state.native_job_event_future.is_some() || state.closed || state.fault {
            drop(state);
            drop(parent);
            return Err(BudgetFailure::InvalidClaim);
        }
        state.native_job_event_future = Some(State {
            parent: Some(std::mem::take(&mut parent.claim)),
            capacity: Live {
                bytes: plan.capacity.size(),
                ipc_bytes: plan.ipc_bytes,
                ..Live::default()
            },
            used: Live::default(),
            loans: 0,
            controls_gone: false,
            raw_domain_registered: false,
            raw_controls_gone: false,
        });
        drop(state);
        drop(parent);
        Ok(())
    }
    /// Source-validating scopes call only after independently checking their
    /// fixed constructor family. There is intentionally no new checkpoint or
    /// reserve_live: cancellation can drain previously reserved events only.
    pub(crate) fn reserve_native_job_event_future(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<NativeJobEventLoan> {
        self.reserve_native_job_event_domain(layout, ipc, Domain::Event)
    }
    /// Exact epoch structure only, independently source-checked before ctor.
    /// This borrows the SAME previously installed parent/capacity, not an
    /// operation's body/current or a new account, allowance or deadline.
    pub(crate) fn reserve_native_job_channel_future(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<NativeJobEventLoan> {
        self.reserve_native_job_event_domain(layout, ipc, Domain::RawChannel)
    }
    fn reserve_native_job_event_domain(
        &self,
        layout: Layout,
        ipc: usize,
        domain: Domain,
    ) -> BudgetResult<NativeJobEventLoan> {
        if layout.size() == 0 || ipc > layout.size() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let aggregate = lock(&self.0.aggregate.state);
        let root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault || root.as_ref().is_some_and(|r| r.fault) {
            return Err(BudgetFailure::Accounting);
        }
        let state = operation
            .native_job_event_future
            .as_mut()
            .ok_or(BudgetFailure::Closed)?;
        if state.parent.is_none()
            || match domain {
                Domain::Event => state.controls_gone,
                Domain::RawChannel => !state.raw_domain_registered || state.raw_controls_gone,
            }
        {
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
            .filter(|v| v.fits(state.capacity))
            .ok_or(BudgetFailure::Limit)?;
        let loans = state
            .loans
            .checked_add(1)
            .ok_or(BudgetFailure::Accounting)?;
        state.used = used;
        state.loans = loans;
        Ok(NativeJobEventLoan {
            original: Some(self.clone()),
            claim,
            poisoned: AtomicBool::new(false),
        })
    }
    /// Register the one physical epoch source while this original is current.
    /// The source must already have quoted its potential storage in the SAME
    /// parent. This flag grants no money, source scope or physical free fact.
    /// It is set only after all possible pre-ctor source refusals are resolved.
    pub(crate) fn register_native_job_channel_future(&self) -> BudgetResult<()> {
        self.checkpoint()?;
        let aggregate = lock(&self.0.aggregate.state);
        let root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault || root.as_ref().is_some_and(|root| root.fault) {
            return Err(BudgetFailure::Accounting);
        }
        if operation.closed {
            return Err(BudgetFailure::Closed);
        }
        let state = operation
            .native_job_event_future
            .as_mut()
            .ok_or(BudgetFailure::Closed)?;
        if state.parent.is_none() || state.controls_gone || state.raw_domain_registered {
            return Err(BudgetFailure::Closed);
        }
        state.raw_domain_registered = true;
        Ok(())
    }
    /// Consumes only the sealed source bridge's actual Raw Scope Arc and
    /// outside-keeper physical retirement. Event retirement is independent.
    pub(crate) fn native_job_channel_controls_gone(
        &self,
        _physical: NativeJobChannelControlsRetired,
    ) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault || root.as_ref().is_some_and(|root| root.fault) {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        }
        let Some(state) = operation.native_job_event_future.as_mut() else {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        };
        if !state.raw_domain_registered || state.raw_controls_gone || state.parent.is_none() {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        }
        state.raw_controls_gone = true;
        retire(&mut aggregate, root.as_deref_mut(), &mut operation);
    }
    pub(crate) fn poison_native_job_event(&self) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        poison(&mut aggregate, root.as_deref_mut(), &mut operation);
    }
    fn return_native_job_event(&self, claim: Live) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault || root.as_ref().is_some_and(|r| r.fault) {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        }
        let Some(state) = operation.native_job_event_future.as_mut() else {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        };
        let (Some(used), Some(loans)) = (state.used.subtract(claim), state.loans.checked_sub(1))
        else {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        };
        state.used = used;
        state.loans = loans;
        retire(&mut aggregate, root.as_deref_mut(), &mut operation);
    }
    pub(crate) fn native_job_event_controls_gone(&self, _physical: NativeJobEventControlsRetired) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        if aggregate.fault || operation.fault || root.as_ref().is_some_and(|r| r.fault) {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        }
        let Some(state) = operation.native_job_event_future.as_mut() else {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        };
        if state.controls_gone {
            poison(&mut aggregate, root.as_deref_mut(), &mut operation);
            return;
        }
        state.controls_gone = true;
        retire(&mut aggregate, root.as_deref_mut(), &mut operation);
    }
}
fn poison(
    aggregate: &mut AggregateState,
    root: Option<&mut RootState>,
    operation: &mut OperationState,
) {
    aggregate.fault = true;
    operation.fault = true;
    if let Some(root) = root {
        root.fault = true;
    }
}
fn retire(
    aggregate: &mut AggregateState,
    root: Option<&mut RootState>,
    operation: &mut OperationState,
) {
    let Some(state) = operation.native_job_event_future.as_ref() else {
        return;
    };
    if !state.controls_gone
        || (state.raw_domain_registered && !state.raw_controls_gone)
        || state.loans != 0
    {
        return;
    }
    if state.used != Live::default() {
        poison(aggregate, root, operation);
        return;
    }
    let Some(parent) = state.parent else { return };
    let root_claim = parent.root_projection();
    let root_next = if root_claim == Live::default() {
        Some(Live::default())
    } else {
        root.as_ref().and_then(|r| r.live.subtract(root_claim))
    };
    let (Some(global), Some(local), Some(root_next)) = (
        aggregate.live.subtract(parent),
        operation.live.subtract(parent),
        root_next,
    ) else {
        poison(aggregate, root, operation);
        return;
    };
    aggregate.live = global;
    operation.live = local;
    if root_claim != Live::default()
        && let Some(root) = root
    {
        root.live = root_next;
    }
    operation
        .native_job_event_future
        .as_mut()
        .expect("actual event record")
        .parent = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    #[test]
    fn native_event_future_is_distinct_once_and_survives_cancel_with_same_root_original() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let root = aggregate.begin_root().unwrap();
        let original = aggregate
            .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(15))
            .unwrap();
        let foreign = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        let plan = NativeJobEventFuturePlan {
            capacity: Layout::from_size_align(4096, 1).unwrap(),
            ipc_bytes: 2048,
        };
        original.install_native_job_event_future(plan).unwrap();
        let held = original.snapshot().live;
        assert!(original.install_native_job_event_future(plan).is_err());
        assert_eq!(original.snapshot().live, held);
        assert!(
            original
                .reserve_retained_future(Layout::new::<u64>(), 0)
                .is_err()
        );
        original.close_admission();
        assert!(original.checkpoint().is_err());
        let loan = original
            .reserve_native_job_event_future(Layout::new::<[u8; 128]>(), 128)
            .unwrap();
        assert!(loan.belongs_to(&original));
        assert!(!loan.belongs_to(&foreign));
        assert!(
            foreign
                .reserve_native_job_event_future(Layout::new::<u64>(), 0)
                .is_err()
        );
        assert!(
            original
                .reserve_native_job_event_future(Layout::from_size_align(4097, 1).unwrap(), 0)
                .is_err()
        );
        // Accounting-only finite fixture: no source Scope/physical allocation is
        // asserted. Production token is private to the source finalizer.
        original.native_job_event_controls_gone(crate::host::native_job_event_accounting_test_receipt());
        assert_eq!(
            original.snapshot().live,
            held,
            "late source loan retains full parent"
        );
        assert!(
            original
                .reserve_native_job_event_future(Layout::new::<u8>(), 0)
                .is_err()
        );
        drop(loan);
        assert_eq!(original.snapshot().live, baseline);
        assert!(original.install_native_job_event_future(plan).is_err());
    }
    #[test]
    fn native_event_future_and_retained_ui_have_independent_used_and_close_domains() {
        let _serial = TEST_LOCK.blocking_lock();
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        original
            .install_retained_ui_future(super::super::RetainedFuturePlan {
                capacity: Layout::from_size_align(4096, 1).unwrap(),
                ipc_bytes: 1024,
            })
            .unwrap();
        let ui_parent = original.snapshot().live;
        original
            .install_native_job_event_future(NativeJobEventFuturePlan {
                capacity: Layout::from_size_align(4096, 1).unwrap(),
                ipc_bytes: 2048,
            })
            .unwrap();
        let ui = original
            .reserve_retained_future(Layout::new::<[u8; 64]>(), 64)
            .unwrap();
        let event = original
            .reserve_native_job_event_future(Layout::new::<[u8; 128]>(), 128)
            .unwrap();
        original.close_admission();
        original.native_job_event_controls_gone(crate::host::native_job_event_accounting_test_receipt());
        drop(event);
        assert_eq!(original.snapshot().live, ui_parent);
        original.retained_ui_request_box_gone();
        assert!(original.snapshot().live.bytes > baseline.bytes);
        drop(ui);
        assert_eq!(original.snapshot().live, baseline);
    }
}

#[cfg(test)]
mod raw_domain_tests;
