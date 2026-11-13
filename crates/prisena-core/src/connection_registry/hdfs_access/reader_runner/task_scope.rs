//! SAME original Runner ticket, never a replacement budget or a Runtime/Node
//! backedge. Task Cell/Invoice/late Waker retain only this passive data owner.
use super::*;
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    ScopeRef,
};
use std::{mem::ManuallyDrop, sync::atomic::AtomicU8};

pub(crate) struct NativeReaderRunnerTaskSourceLayouts {
    pub scope_arc: Layout,
    pub charge_owner: Layout,
    pub original_working: Layout,
    pub join_handle: Layout,
    pub blocking: tokio::native_current_funding::NativeBlockingTaskLayouts,
    pub control_arc: Layout,
    pub state_box: Layout,
    pub running_working: Layout,
    pub closure_working: Layout,
    pub request_working: Layout,
    pub finish_future: Layout,
    pub bridge_future: Layout,
    pub joined_fact: Layout,
    pub unsubmitted_fact: Layout,
}
fn blocking_layouts() -> tokio::native_current_funding::NativeBlockingTaskLayouts {
    fn of<A, F>(_: fn(A) -> F) -> tokio::native_current_funding::NativeBlockingTaskLayouts
    where
        F: FnOnce() + Send + 'static,
    {
        tokio::native_current_funding::blocking_task_requested_layouts::<F, ()>()
    }
    of(runner_closure)
}
pub(crate) fn selected_native_runner_task_source_layouts()
-> super::super::Result<NativeReaderRunnerTaskSourceLayouts> {
    let scope_arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<TaskScope>())
        .map_err(|_| HdfsAccessFailure::Funding)?
        .0
        .pad_to_align();
    fn of<A, F>(_: fn(A) -> F) -> Layout {
        Layout::new::<F>()
    }
    let control_arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<RunnerControl>())
        .map_err(|_| HdfsAccessFailure::Funding)?
        .0
        .pad_to_align();
    Ok(NativeReaderRunnerTaskSourceLayouts {
        scope_arc,
        charge_owner: Layout::new::<TaskCharge>(),
        original_working: Layout::new::<RunnerOriginalPayment>(),
        join_handle: Layout::new::<JoinHandle<()>>(),
        blocking: blocking_layouts(),
        control_arc,
        state_box: Layout::new::<RunnerState>(),
        running_working: Layout::new::<RunningState>(),
        closure_working: of(runner_closure),
        request_working: Layout::new::<ReaderRunnerRequest>(),
        finish_future: of(ReaderRunnerRequest::finish),
        bridge_future: bridge_layout(),
        joined_fact: Layout::new::<ReaderRunnerJoined>(),
        unsubmitted_fact: Layout::new::<ReaderRunnerUnsubmitted>(),
    })
}
pub(super) fn requested_bytes() -> super::super::Result<usize> {
    let source = selected_native_runner_task_source_layouts()?;
    [
        source.scope_arc.size(),
        source.charge_owner.size(),
        source.original_working.size(),
        source.join_handle.size(),
        source.blocking.cell.layout.size(),
        source.blocking.invoice.layout.size(),
        source
            .blocking
            .closure_box
            .map_or(0, |part| part.layout.size()),
    ]
    .into_iter()
    .try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(HdfsAccessFailure::Funding)
    })
}
struct TaskScope {
    original: ManuallyDrop<RunnerOriginalPayment>,
    // 0 pending;1 actual no-submit/local/control free;2 actual join/control free.
    control_retired: AtomicU8,
    reserved: AtomicBool,
    fault: AtomicBool,
    #[cfg(test)]
    charge_pointer: std::sync::atomic::AtomicUsize,
}
impl TaskScope {
    fn original(&self) -> &RunnerOriginalPayment {
        &self.original
    }
    fn finish_after_actual_arc_free(self) {
        let original = ManuallyDrop::into_inner(self.original);
        let fact = self.control_retired.load(Ordering::Acquire);
        if std::thread::panicking() || self.fault.load(Ordering::Acquire) || !matches!(fact, 1 | 2)
        {
            std::mem::forget(original);
            return;
        }
        // Actual RunnerControl Arc/Mutex/Notify/owned work and actual Task Cell,
        // complete TaskInvoice/Charge Box plus this Source Arc are all free.
        let _ = original.retired(fact == 2);
    }
}
/// Affine concrete source keeper. No Weak or raw source capability escapes.
pub(super) struct RunnerPayment(Option<Arc<TaskScope>>);
impl Clone for RunnerPayment {
    fn clone(&self) -> Self {
        Self(Some(self.0.as_ref().expect("live runner source").clone()))
    }
}
impl RunnerPayment {
    fn new(original: RunnerOriginalPayment) -> Self {
        // Native/intention/retained's genuine ticket already prepays this exact
        // Scope and full fixed Task source in selected_runner_bytes BEFORE here.
        Self(Some(Arc::new(TaskScope {
            original: ManuallyDrop::new(original),
            control_retired: AtomicU8::new(0),
            reserved: AtomicBool::new(false),
            fault: AtomicBool::new(false),
            #[cfg(test)]
            charge_pointer: std::sync::atomic::AtomicUsize::new(0),
        })))
    }
    pub(super) fn native(payment: NativeReaderRunnerPayment) -> Self {
        Self::new(RunnerOriginalPayment::native(payment))
    }
    pub(super) fn intention(payment: OriginalReaderHostTask) -> Self {
        Self::new(RunnerOriginalPayment::intention(payment))
    }
    pub(super) fn retained(payment: crate::host::NativeRetainedRunnerPayment) -> Self {
        Self::new(RunnerOriginalPayment::retained(payment))
    }
    fn source(&self) -> &TaskScope {
        self.0.as_ref().expect("actual runner source")
    }
    pub(super) fn intention_task(&self) -> Option<&OriginalReaderHostTask> {
        self.source().original().intention_task()
    }
    pub(super) fn retained_payment(&self) -> Option<&crate::host::NativeRetainedRunnerPayment> {
        self.source().original().retained_payment()
    }
    pub(super) fn checkpoint(&self) -> ledger::BudgetResult<()> {
        self.source().original().checkpoint()
    }
    pub(super) fn deadline(&self) -> std::time::Instant {
        self.source().original().deadline()
    }
    pub(super) fn belongs_to(&self, original: &ledger::OperationAccount) -> bool {
        self.source().original().belongs_to(original)
    }
    pub(super) fn scope(&self) -> ScopeRef {
        // SAFETY: private fixed original/source only. Every erased alias is
        // paired with its typed charge and dies before that owner on free.
        unsafe { ScopeRef::from_prepaid_scope(self.0.as_ref().expect("actual source").clone()) }
    }
    #[cfg(all(test, not(feature = "storage-browser-measurements")))]
    pub(super) fn test_actual_allocations(&self) -> [(usize, Layout); 2] {
        let source = self.0.as_ref().unwrap();
        let (layout, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<TaskScope>())
            .unwrap();
        [
            (Arc::as_ptr(source) as usize - offset, layout.pad_to_align()),
            (
                source.charge_pointer.load(Ordering::Acquire),
                Layout::new::<TaskCharge>(),
            ),
        ]
    }
    pub(super) fn retired(self, joined: bool) -> ledger::BudgetResult<()> {
        self.source()
            .control_retired
            .compare_exchange(
                0,
                if joined { 2 } else { 1 },
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| ledger::BudgetFailure::Accounting)?;
        // Drop only a data alias. Actual final Task/late Waker free may follow.
        drop(self);
        Ok(())
    }
}
impl Drop for RunnerPayment {
    fn drop(&mut self) {
        if self
            .0
            .as_ref()
            .is_some_and(|source| Arc::weak_count(source) != 0)
        {
            if let Some(source) = self.0.take() {
                source.fault.store(true, Ordering::Release);
                std::mem::forget(source);
            }
            return;
        }
        if let Some(source) = self.0.take().and_then(Arc::into_inner) {
            source.finish_after_actual_arc_free();
        }
    }
}
struct TaskCharge(RunnerPayment);
// SAFETY: this exact charge-owner Box is part of the already owned original
// Runner quote; consuming unbox frees it before the typed Source/final credit.
unsafe impl AllocationOwner for TaskCharge {
    fn destroy(self: Box<Self>) {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<TaskCharge>) -> TaskCharge {
            *value
        }
        let charge = unbox(self); // physical Box before typed Source/final credit
        drop(charge.0);
    }
}
// SAFETY: only this closed caller's one fixed Task family can subdivide the
// genuine prepaid Runner ticket. Complete source layouts/IPC and before-Ctor
// single consumption are mandatory; no local allowance is minted.
unsafe impl AllocationScope for TaskScope {
    fn reserve(&self, _: &[RequestedLayout]) -> std::result::Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(
        self: Arc<Self>,
        request: AllocationRequest<'_>,
    ) -> std::result::Result<Charge, Error> {
        let source = blocking_layouts();
        let expected = [
            source.cell,
            source.invoice,
            source.closure_box.unwrap_or(source.invoice),
        ];
        let count = if source.closure_box.is_some() { 3 } else { 2 };
        if self.fault.load(Ordering::Acquire)
            || request.ipc != IpcCharge::Control
            || request.actual.len() != count
            || !request
                .actual
                .iter()
                .zip(&expected[..count])
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        {
            return Err(Error::ScopeMismatch);
        }
        self.original().checkpoint().map_err(|_| Error::Refused)?;
        // Exactly one actual Task in the already claimed source slot. No retry,
        // descriptor amount or unrelated generic F can consume this original.
        self.reserved
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::ScopeMismatch)?;
        let owner = Box::new(TaskCharge(RunnerPayment(Some(self))));
        #[cfg(test)]
        owner
            .0
            .source()
            .charge_pointer
            .store((&*owner as *const TaskCharge) as usize, Ordering::Release);
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
    fn mark_source_fault(&self) -> std::result::Result<(), Error> {
        self.fault.store(true, Ordering::Release);
        Ok(())
    }
}
