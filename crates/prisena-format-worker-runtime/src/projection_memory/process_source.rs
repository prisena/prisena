//! The SAME three-part persistent base's actual process/epoch source payer.
//! Imported startup custody precedes Runtime/BlockingPool constructors. This
//! adapter creates no bank/allowance/Job and never chooses the first pending Job.
use super::{
    PayloadMemoryError,
    connection_base::{BaseSubowner, NativeConnectionBaseLease, NativeConnectionBaseLoan},
};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    Role, ScopeRef, SourceAllocationRequest, SourceOperation,
};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tonic::transport::server::{
    NativeConnectionTaskFunding, NativeConnectionTaskRequest, NativeCurrentReadError,
    NativeServerLane,
};

struct Scope {
    base: NativeConnectionBaseLease,
    shell: ManuallyDrop<Option<NativeConnectionBaseLoan>>,
    fault: AtomicBool,
    #[cfg(test)]
    financial_probe: bool,
}
/// Strong-only typed outside owner. Every charged source alias has a matching
/// typed ChargeOwner, which retires after that source's real backing free.
pub(crate) struct ProcessSourceFunding(Option<Arc<Scope>>);
impl Clone for ProcessSourceFunding {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl Drop for ProcessSourceFunding {
    fn drop(&mut self) {
        let Some(scope) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        // Actual Scope Arc shell is physically gone BEFORE original shell debt.
        let Scope {
            mut base,
            mut shell,
            fault,
            #[cfg(test)]
                financial_probe: _,
        } = scope;
        if std::thread::panicking() || fault.load(Ordering::Acquire) {
            base.poison_original();
            return;
        }
        drop(unsafe { ManuallyDrop::take(&mut shell) });
        // Canonical transport custody can remain outside until Runtime joins.
        // No new borrow/allowance occurs; close only this ended process source.
        let _ = base.close();
        let _ = base.try_retire();
        drop(base);
    }
}
struct Owner {
    source: ProcessSourceFunding,
    payment: ManuallyDrop<Option<NativeConnectionBaseLoan>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox(owner: Box<Owner>) -> Owner {
    *owner
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        let mut owner = unbox(self); // actual charge-owner Box is free FIRST
        #[cfg(test)]
        financial_tests::before_actual_credit();
        if std::thread::panicking() {
            owner.source.poison();
            return;
        }
        drop(owner.source); // erased source refs have already died in source finalizer
        drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    }
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
fn unit(
    actual: &[RequestedLayout],
    quote: tokio::native_current_funding::NativeUnitTaskLayouts,
) -> bool {
    let expected = [
        quote.cell,
        quote.invoice,
        quote.future_box.unwrap_or(quote.invoice),
    ];
    same(
        actual,
        &expected[..if quote.future_box.is_some() { 3 } else { 2 }],
    )
}
fn scheduler(actual: &[RequestedLayout]) -> bool {
    let quote = tokio::native_current_funding::native_source_scheduler_task_layouts();
    let expected = [
        quote.cell,
        quote.invoice,
        quote.closure_box.unwrap_or(quote.invoice),
    ];
    same(
        actual,
        &expected[..if quote.closure_box.is_some() { 3 } else { 2 }],
    )
}
fn fixed_server_families() -> [crate::NativeWorkerServerTaskRequirements; 2] {
    [
        crate::native_control_server_task_requirements(),
        crate::native_bulk_server_task_requirements(),
    ]
}
fn source_matches(operation: SourceOperation, actual: &[RequestedLayout]) -> Result<bool, Error> {
    use tokio::native_current_funding as source;
    Ok(match operation {
        SourceOperation::TokioBlockingPool => {
            // Actual application config remains two scheduler workers plus the
            // unchanged default512 blocking cap. No caller count selects price.
            let quote = source::native_blocking_pool_source_layouts(514)?;
            same(actual, &quote.inner)
                || same(actual, &[quote.fifo])
                || same(actual, &[quote.registry])
                || same(
                    actual,
                    &[
                        quote.shutdown_sender,
                        quote.shutdown_working[0],
                        quote.shutdown_working[1],
                    ],
                )
        }
        SourceOperation::NativeWorkerProcessThread => same(
            actual,
            &crate::native_operation_thread::native_operation_thread_requested_layouts()?,
        ),
        SourceOperation::TokioBlockingWorker => same(
            actual,
            &source::native_blocking_pool_source_layouts(514)?.worker,
        ),
        SourceOperation::TokioOneshot => same(
            actual,
            &[RequestedLayout {
                role: Role::Shared,
                layout: tokio::sync::oneshot::native_channel_layout::<()>()?,
            }],
        ),
        SourceOperation::TokioNativeParker => {
            let fixed = source::native_parker_requested_layouts()?;
            let extra = crate::grpc::native_grpc_serve_source_layouts().1;
            let all = [fixed[0], fixed[1], fixed[2], extra.unwrap_or(fixed[2])];
            same(actual, &fixed) || same(actual, &all[..if extra.is_some() { 4 } else { 3 }])
        }
        SourceOperation::TokioRuntimeSeed => {
            same(actual, &source::native_runtime_seed_requested_layouts()?)
        }
        SourceOperation::TonicServerConnection => fixed_server_families()
            .iter()
            .any(|family| same(actual, &[family.connection.constructor()])),
        SourceOperation::HyperServerStream => fixed_server_families().iter().any(|family| {
            same(
                actual,
                &[RequestedLayout {
                    role: Role::Backing,
                    layout: family.stream_constructor,
                }],
            )
        }),
        SourceOperation::TokioUnitTask => {
            crate::job::native_query_watcher_source_layouts()
                .1
                .into_iter()
                .chain(crate::grpc::native_abort_lanes_source_layouts().1)
                .any(|quote| unit(actual, quote))
                || fixed_server_families().iter().any(|family| {
                    family
                        .connection
                        .tasks()
                        .into_iter()
                        .chain(family.stream_tasks)
                        .any(|quote| unit(actual, quote))
                })
        }
        _ => false,
    } || crate::grpc::raw_control::process_source_matches(operation, actual)?)
}
impl Scope {
    fn charge(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if self.fault.load(Ordering::Acquire) {
            return Err(Error::Refused);
        }
        let bytes = request
            .actual
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |n, p| {
                n.checked_add(p.layout.size())
            })
            .ok_or(Error::Capacity)?;
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<Owner>().align(), |n, p| {
                n.max(p.layout.align())
            });
        let layout = Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)?;
        // SAME actual persistent Shared original, before this concrete owner
        // Box AND before the selected constructor. No local currency is minted.
        let header = crate::grpc::raw_control::process_response_header_request_matches(request);
        let ipc = request.total_ipc_bytes()?;
        let payment = if header {
            unsafe { self.base.reserve_raw_response_header_source(layout, ipc) }
        } else {
            if ipc != 0 {
                return Err(Error::ScopeMismatch);
            }
            unsafe { self.base.reserve_structural(BaseSubowner::Shared, layout) }
        }
        .map_err(|e| match e {
            PayloadMemoryError::Capacity => Error::Refused,
            _ => Error::ScopeMismatch,
        })?;
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                source: ProcessSourceFunding(Some(self)),
                payment: ManuallyDrop::new(Some(payment)),
            }))
        })
    }
}
unsafe impl AllocationScope for Scope {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.fault.store(true, Ordering::Release);
        self.base.poison_original();
        Ok(())
    }
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if !crate::grpc::raw_control::process_response_header_request_matches(request)
            && (request.ipc != IpcCharge::Control
                || !(scheduler(request.actual) || self.matches_financial_callback(request.actual)))
        {
            return Err(Error::ScopeMismatch);
        }
        self.charge(request)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        let request = source.request();
        let qualified = source_matches(source.operation(), request.actual)?;
        #[cfg(test)]
        let qualified = qualified
            || (source.operation() == SourceOperation::TokioUnitTask
                && self.financial_probe
                && financial_tests::drop_future_layouts_match(request.actual));
        if request.ipc != IpcCharge::Control || !qualified {
            return Err(Error::ScopeMismatch);
        }
        self.charge(request)
    }
}
unsafe impl NativeConnectionTaskFunding for Scope {
    fn prepare_connection_task(
        &self,
        request: &NativeConnectionTaskRequest,
    ) -> Result<ScopeRef, NativeCurrentReadError> {
        let expected = match request.lane() {
            NativeServerLane::Control => crate::native_control_server_task_requirements(),
            NativeServerLane::Bulk => crate::native_bulk_server_task_requirements(),
        };
        if self.fault.load(Ordering::Acquire)
            || !same(
                &[request.constructor()],
                &[expected.connection.constructor()],
            )
            || request
                .tasks()
                .into_iter()
                .zip(expected.connection.tasks())
                .any(|(a, b)| {
                    a.cell.role != b.cell.role
                        || a.cell.layout != b.cell.layout
                        || a.invoice.role != b.invoice.role
                        || a.invoice.layout != b.invoice.layout
                        || a.future_box.map(|l| l.layout) != b.future_box.map(|l| l.layout)
                })
        {
            return Err(NativeCurrentReadError);
        }
        // The caller owns this same canonical Arc through ProcessSourceFunding.
        // Take a real erased alias, paired by every following actual charge.
        // SAFETY: Scope exists ONLY as Arc from new below, held by the borrowed
        // actual funding Arc throughout this callback; no raw/Weak escapes.
        let pointer = self as *const Self;
        unsafe { Arc::increment_strong_count(pointer) };
        Ok(unsafe { ScopeRef::from_prepaid_scope(Arc::from_raw(pointer)) })
    }
}
impl ProcessSourceFunding {
    pub(crate) fn new(base: NativeConnectionBaseLease) -> Result<Self, PayloadMemoryError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .map_err(|_| PayloadMemoryError::Capacity)?
            .0
            .pad_to_align();
        let shell = unsafe { base.reserve_structural(BaseSubowner::Shared, arc) }?;
        Ok(Self(Some(Arc::new(Scope {
            base,
            shell: ManuallyDrop::new(Some(shell)),
            fault: AtomicBool::new(false),
            #[cfg(test)]
            financial_probe: false,
        }))))
    }
    pub(crate) fn scope(&self) -> ScopeRef {
        unsafe {
            ScopeRef::from_prepaid_scope(self.0.as_ref().expect("live process original").clone())
        }
    }
    pub(crate) fn server_funding(&self) -> Arc<dyn NativeConnectionTaskFunding> {
        self.0.as_ref().expect("live process original").clone()
    }
    pub(crate) fn poison(&self) {
        if let Some(scope) = &self.0 {
            let _ = scope.mark_source_fault();
        }
    }
    pub(crate) fn base(&self) -> &NativeConnectionBaseLease {
        &self.0.as_ref().expect("live process original").base
    }
}
/// Exact source shapes of this adapter, never an original/capacity grant.
pub fn native_process_source_scope_layouts() -> Result<[Layout; 2], crate::HdfsExecutionError> {
    Ok([
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .map_err(|_| crate::HdfsExecutionError::Capacity)?
            .0
            .pad_to_align(),
        Layout::new::<Owner>(),
    ])
}

impl ProcessSourceFunding {
    /// Actual SAME closed Builder default-name source and working value.
    /// This private entry accepts no caller Layout/F/amount or new allowance.
    pub(crate) fn reserve_runtime_builder_work(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        let shapes = tokio::native_current_funding::native_runtime_builder_working_layouts()
            .map_err(|_| PayloadMemoryError::Capacity)?;
        let bytes = shapes.into_iter().try_fold(0usize, |sum, shape| {
            sum.checked_add(shape.size())
                .ok_or(PayloadMemoryError::Capacity)
        })?;
        let align = shapes
            .into_iter()
            .fold(1usize, |old, shape| old.max(shape.align()));
        let working =
            Layout::from_size_align(bytes, align).map_err(|_| PayloadMemoryError::Capacity)?;
        unsafe {
            self.base()
                .reserve_structural(BaseSubowner::Shared, working)
        }
    }
    pub(crate) fn reserve_deferred_base(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        // Complete actual fixed synchronous temporary, reply512 and consuming
        // loan variant. This is source-owned Shared, never the first Open.
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::job::DeferredNativeBase::actual_layout(),
            )
        }
    }
}

impl ProcessSourceFunding {
    pub(crate) fn reserve_serve_work(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::grpc::native_grpc_serve_source_layouts().0,
            )
        }
    }
}

impl ProcessSourceFunding {
    pub(crate) fn reserve_query_watcher_work(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::job::native_query_watcher_source_layouts().0,
            )
        }
    }
    pub(crate) fn reserve_abort_lanes_work(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::grpc::native_abort_lanes_source_layouts().0,
            )
        }
    }
}

impl ProcessSourceFunding {
    pub(crate) fn reserve_shared_state(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::grpc::native_shared_state_source_layouts().0,
            )
        }
    }
    pub(crate) fn reserve_bulk_semaphore(
        &self,
    ) -> Result<NativeConnectionBaseLoan, PayloadMemoryError> {
        unsafe {
            self.base().reserve_structural(
                BaseSubowner::Shared,
                crate::grpc::native_shared_state_source_layouts().1,
            )
        }
    }
}

#[cfg(test)]
mod financial_tests;
impl Scope {
    #[cfg(test)]
    fn matches_financial_callback(&self, actual: &[RequestedLayout]) -> bool {
        self.financial_probe && financial_tests::callback_layouts_match(actual)
    }
    #[cfg(not(test))]
    fn matches_financial_callback(&self, _: &[RequestedLayout]) -> bool {
        false
    }
}
#[cfg(test)]
impl ProcessSourceFunding {
    fn for_financial_probe(base: NativeConnectionBaseLease) -> Result<Self, PayloadMemoryError> {
        let mut owner = Self::new(base)?;
        Arc::get_mut(owner.0.as_mut().unwrap())
            .unwrap()
            .financial_probe = true;
        Ok(owner)
    }
}
