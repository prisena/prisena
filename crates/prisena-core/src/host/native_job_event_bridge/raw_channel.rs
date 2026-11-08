//! Independent physical source of the SAME original's epoch raw channel.
//! State is data-only original/loans/counters: no Event scope, Node, Channel,
//! Preparation, source authority, refreshed deadline or account factory.
use super::*;
use prisena_format_plugin_host::NativeRawJobChannelSourceFamily as F;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
const FAMILIES: usize = 8;
struct RawState {
    original: OperationAccount,
    construction: ManuallyDrop<Option<NativeJobEventLoan>>,
    finalizer: ManuallyDrop<Option<NativeJobEventLoan>>,
    live: [AtomicUsize; FAMILIES],
    fault: AtomicBool,
}
struct RawKeeper {
    state: Option<Arc<RawState>>,
    retired: Option<RawState>,
}
struct RawSourceOwner {
    state: ManuallyDrop<Arc<RawState>>,
    payment: ManuallyDrop<NativeJobEventLoan>,
    family: F,
    released: bool,
}
impl Drop for RawSourceOwner {
    fn drop(&mut self) {
        if !self.released {
            self.payment.poison();
        }
    }
}
impl Drop for RawState {
    fn drop(&mut self) {
        if let Some(loan) = self.construction.as_ref() {
            loan.poison();
        }
    }
}
fn raw_scope_layout() -> Result<Layout, E> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<RawState>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
fn raw_finalizer_bytes() -> Result<usize, E> {
    prisena_format_plugin_host::native_job_view_finalizer_requested_layouts()
        .iter()
        .try_fold(Layout::new::<FinalizerWorkOwner>().size(), |sum, item| {
            sum.checked_add(item.size())
        })
        .ok_or(E::CapacityExceeded)
}
fn raw_control_bytes() -> Result<usize, E> {
    raw_scope_layout()?
        .size()
        .checked_add(Layout::new::<RawState>().size())
        .and_then(|sum| sum.checked_add(2 * Layout::new::<RawKeeper>().size()))
        .ok_or(E::CapacityExceeded)
}

fn limit(family: F) -> Result<usize, E> {
    Ok(match family {
        F::QueueBlock => prisena_format_plugin_host::native_raw_job_queue_max_live_blocks()?,
        _ => 1,
    })
}
pub(super) fn future_capacity_bytes() -> Result<usize, E> {
    let mut total = raw_control_bytes()?
        .checked_add(raw_finalizer_bytes()?)
        .ok_or(E::CapacityExceeded)?;
    let owner = Layout::new::<RawSourceOwner>().size();
    let mut add = |items: &[RequestedLayout], count: usize| -> Result<(), E> {
        let one = items
            .iter()
            .try_fold(owner, |sum, item| sum.checked_add(item.layout.size()))
            .ok_or(E::CapacityExceeded)?;
        total = total
            .checked_add(one.checked_mul(count).ok_or(E::CapacityExceeded)?)
            .ok_or(E::CapacityExceeded)?;
        Ok(())
    };
    let queue = prisena_format_plugin_host::native_raw_job_queue_requested_layouts()?;
    add(&queue[0], 1)?;
    add(&queue[1], limit(F::QueueBlock)?)?;
    add(
        &prisena_format_plugin_host::native_raw_job_queue_construction_requested_layouts(),
        1,
    )?;
    add(
        &prisena_format_plugin_host::native_raw_job_channel_container_requested_layouts()?,
        1,
    )?;
    add(&prisena_format_plugin_host::native_raw_job_channel_container_construction_requested_layouts(),1)?;
    add(
        &prisena_format_plugin_host::native_raw_job_reader_working_requested_layouts(),
        1,
    )?;
    add(
        &prisena_format_plugin_host::native_raw_reader_thread_requested_layouts()?,
        1,
    )?;
    let (parker, n) = prisena_format_plugin_host::native_raw_job_reader_parker_requested_layouts()?;
    add(&parker[..n], 1)?;
    Ok(total)
}
pub(super) fn prepare(original: &OperationAccount) -> Result<NativeJobEventScopePair, E> {
    let (scope, keeper) = prepare_parts(original)?;
    Ok(unsafe { NativeJobEventScopePair::from_prepaid(scope, keeper) })
}
fn prepare_parts(original: &OperationAccount) -> Result<(ScopeRef, Box<RawKeeper>), E> {
    original.checkpoint().map_err(|_| E::FailedPrecondition)?;
    let control = raw_control_bytes()?;
    let finalizer = raw_finalizer_bytes()?;
    // Both exact controls/working owner loans are issued while Event is live;
    // refused source registration drops UNUSED loans before ANY constructor.
    let payment = original
        .reserve_native_job_event_future(
            Layout::from_size_align(control, 1).map_err(|_| E::CapacityExceeded)?,
            0,
        )
        .map_err(|_| E::CapacityExceeded)?;
    let work = original
        .reserve_native_job_event_future(
            Layout::from_size_align(finalizer, 1).map_err(|_| E::CapacityExceeded)?,
            0,
        )
        .map_err(|_| E::CapacityExceeded)?;
    if !payment.belongs_to(original) || !work.belongs_to(original) {
        payment.poison();
        work.poison();
        return Err(E::PermissionDenied);
    }
    original
        .register_native_job_channel_future()
        .map_err(|_| E::FailedPrecondition)?;
    // Registration is the genuine current-once source linearization. From
    // this point fixed infallible constructors own the two already paid loans.
    let state = Arc::new(RawState {
        original: original.clone(),
        construction: ManuallyDrop::new(Some(payment)),
        finalizer: ManuallyDrop::new(Some(work)),
        live: std::array::from_fn(|_| AtomicUsize::new(0)),
        fault: AtomicBool::new(false),
    });
    let keeper = Box::new(RawKeeper {
        state: Some(state.clone()),
        retired: None,
    });
    let scope = unsafe { ScopeRef::from_prepaid_scope(state) };
    Ok((scope, keeper))
}
unsafe impl AllocationScope for RawState {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.fault.store(true, Ordering::Release);
        self.construction
            .as_ref()
            .ok_or(Error::UnknownOwnership)?
            .poison();
        Ok(())
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        let family =
            prisena_format_plugin_host::classify_native_raw_job_channel_source_request(source)
                .ok_or(Error::ScopeMismatch)?;
        if self.fault.load(Ordering::Acquire) {
            return Err(Error::UnknownOwnership);
        }
        let count = &self.live[family as usize];
        let max = limit(family).map_err(|_| Error::Capacity)?;
        let mut prior = count.load(Ordering::Acquire);
        loop {
            if prior >= max {
                return Err(Error::Capacity);
            }
            match count.compare_exchange_weak(prior, prior + 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(next) => prior = next,
            }
        }
        let request = source.request();
        let ipc = request.total_ipc_bytes()?;
        let bytes = request
            .actual
            .iter()
            .try_fold(Layout::new::<RawSourceOwner>().size(), |sum, item| {
                sum.checked_add(item.layout.size())
            })
            .ok_or(Error::Capacity)?;
        let payment = match self.original.reserve_native_job_channel_future(
            Layout::from_size_align(bytes, 1).map_err(|_| Error::Capacity)?,
            ipc,
        ) {
            Ok(payment) => payment,
            Err(_) => {
                count.fetch_sub(1, Ordering::AcqRel);
                return Err(Error::Refused);
            }
        };
        if !payment.belongs_to(&self.original) {
            payment.poison();
            return Err(Error::ScopeMismatch);
        }
        let owner = Box::new(RawSourceOwner {
            state: ManuallyDrop::new(self),
            payment: ManuallyDrop::new(payment),
            family,
            released: false,
        });
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
unsafe impl AllocationOwner for RawSourceOwner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            self.payment.poison();
            std::mem::forget(self);
            return;
        }
        let mut value = unbox(self);
        value.released = true;
        let state = unsafe { ManuallyDrop::take(&mut value.state) };
        let previous = state.live[value.family as usize].fetch_sub(1, Ordering::AcqRel);
        if previous == 0 {
            let _ = state.mark_source_fault();
            value.payment.poison();
            std::mem::forget(state);
            std::mem::forget(value);
            return;
        }
        drop(state);
        drop(unsafe { ManuallyDrop::take(&mut value.payment) });
    }
}
unsafe impl NativeJobEventScopeKeeper for RawKeeper {
    fn reserve_event_source(&self, _: &NativeJobEventQuote<'_>) -> Result<Charge, E> {
        Err(E::PermissionDenied)
    }
    fn prepare_event_publication(&self, _: &NativeJobEventQuote<'_>) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn poison(&self) {
        if let Some(state) = self.state.as_deref().or(self.retired.as_ref()) {
            let _ = state.mark_source_fault();
        }
    }
    fn try_retire(&mut self) -> Result<bool, E> {
        if self.retired.is_some() {
            return Ok(true);
        }
        let state = self.state.take().ok_or(E::ProtocolFailure)?;
        if state.fault.load(Ordering::Acquire) {
            self.state = Some(state);
            return Err(E::ProtocolFailure);
        }
        match Arc::try_unwrap(state) {
            Ok(state) => {
                self.retired = Some(state);
                Ok(true)
            }
            Err(state) => {
                self.state = Some(state);
                Ok(false)
            }
        }
    }
    fn destroy(self: Box<Self>) -> Result<Box<dyn NativeJobEventFinalizerWork>, E> {
        if std::thread::panicking() {
            self.poison();
            std::mem::forget(self);
            return Err(E::ProtocolFailure);
        }
        let mut keeper = unbox(self);
        let mut state = keeper.retired.take().ok_or(E::ProtocolFailure)?;
        if keeper.state.is_some() || state.live.iter().any(|n| n.load(Ordering::Acquire) != 0) {
            let _ = state.mark_source_fault();
            std::mem::forget(state);
            std::mem::forget(keeper);
            return Err(E::ProtocolFailure);
        }
        drop(keeper); // actual outside KeeperBoxfree after actualScopeArcfree
        let finalizer =
            unsafe { ManuallyDrop::take(&mut state.finalizer) }.ok_or(E::ProtocolFailure)?;
        state.finalizer = ManuallyDrop::new(None);
        let work = Box::new(FinalizerWorkOwner {
            payment: ManuallyDrop::new(Some(finalizer)),
        });
        let construction = unsafe { ManuallyDrop::take(&mut state.construction) };
        state.construction = ManuallyDrop::new(None);
        let original = state.original.clone();
        drop(state);
        drop(construction);
        // ONLY production constructor: realRawScopeArc+KeeperBox physically
        // free, countersallzero. RawFinalWork still holds SAME parent principal.
        original.native_job_channel_controls_gone(super::NativeJobChannelControlsRetired {
            _private: (),
        });
        Ok(work)
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod actual_raw_original_tests {
    use super::*;
    #[test]
    fn same_original_raw_scope_busy_preserves_keeper_and_real_system_free_precedes_domain_and_work()
    {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = crate::hdfs_account::HdfsAggregate::global();
        let root = aggregate.begin_root().unwrap();
        let original = aggregate
            .begin_discovery_operation(
                &root,
                std::time::Instant::now() + std::time::Duration::from_secs(15),
            )
            .unwrap();
        let baseline = original.snapshot().live;
        match tokio::native_current_funding::native_parker_requested_layouts() {
            Ok(_) => {}
            Err(bytes::native_funding::Error::ScopeMismatch) => {
                let before = original.snapshot();
                let global_before = aggregate.snapshot();
                assert!(!before.accounting_fault && !global_before.accounting_fault);
                let allocations = crate::retained_ingress_allocator::allocations();
                // This is the existing actual caller's financial boundary, not
                // a forged complete qualification or a partial-price plan.
                let result = super::super::prepare_parts(
                    &original,
                    super::super::SourcePlan::QualifiedRaw,
                    None,
                );
                let after_allocations = crate::retained_ingress_allocator::allocations();
                assert!(matches!(result, Err(E::CapacityExceeded)));
                assert_eq!(after_allocations, allocations);
                let after = original.snapshot();
                assert_eq!(after.live, before.live);
                assert_eq!(after.peak, before.peak);
                assert_eq!(after.spent, before.spent);
                assert_eq!(after.assigned, before.assigned);
                assert_eq!(after.admission_closed, before.admission_closed);
                assert_eq!(after.accounting_fault, before.accounting_fault);
                let global_after = aggregate.snapshot();
                assert_eq!(global_after.live, global_before.live);
                assert_eq!(global_after.peak, global_before.peak);
                assert_eq!(global_after.spent, global_before.spent);
                assert_eq!(
                    global_after.accounting_fault,
                    global_before.accounting_fault
                );
                // No ScopePair exists, so no raw receiver/publication route or
                // message can be issued. The genuine original stays unclaimed.
                println!(
                    "RAW_CHANNEL_UNSUPPORTED_EARLY_REFUSAL_VERIFIED allocations=0 originalClaims=0 scopePair=absent"
                );
                return;
            }
            Err(error) => panic!("unexpected actual native Parker source error: {error:?}"),
        }
        let capacity = future_capacity_bytes().unwrap();
        original
            .install_native_job_event_future(NativeJobEventFuturePlan {
                capacity: Layout::from_size_align(capacity, 1).unwrap(),
                ipc_bytes: 0,
            })
            .unwrap();
        let (scope, mut keeper) = prepare_parts(&original).unwrap();
        let pointer = Arc::as_ptr(keeper.state.as_ref().unwrap()).cast::<u8>();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<RawState>())
            .unwrap();
        let arc = unsafe { pointer.sub(offset) } as usize;
        let outside = &*keeper as *const RawKeeper as usize;
        crate::retained_ingress_allocator::watch_all(&[
            (arc, raw_scope_layout().unwrap()),
            (outside, Layout::new::<RawKeeper>()),
        ]);
        // Event domain is a ledger-only fixture here; no actual Event control
        // object/Source was constructed. This is never a native qualification.
        original.native_job_event_controls_gone(
            crate::host::native_job_event_accounting_test_receipt(),
        );
        original.close_admission();
        assert!(!keeper.try_retire().unwrap());
        assert_eq!(
            Arc::as_ptr(keeper.state.as_ref().unwrap()).cast::<u8>(),
            pointer
        );
        drop(scope);
        assert!(keeper.try_retire().unwrap());
        let work = keeper.destroy().unwrap();
        assert!(
            crate::retained_ingress_allocator::watched_allocation_freed(),
            "real RawScope Arc+outsideKeeperBox Systemfree beforeRawControlsGone"
        );
        assert_ne!(
            original.snapshot().live,
            baseline,
            "samebank parent staysheld by outsideaffine finalizer work"
        );
        crate::retained_ingress_allocator::clear();
        let address = (&*work as *const dyn NativeJobEventFinalizerWork as *const ()) as usize;
        crate::retained_ingress_allocator::watch(address, Layout::new::<FinalizerWorkOwner>());
        work.destroy();
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        assert_eq!(
            original.snapshot().live,
            baseline,
            "lastactualoutsideWorkBox free returns SAME original parent afterbothphysical domains"
        );
        crate::retained_ingress_allocator::clear();
    }
}
