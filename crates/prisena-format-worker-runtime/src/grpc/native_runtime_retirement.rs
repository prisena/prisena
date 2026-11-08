//! Actual outer consumer for the metadata source's RuntimeState allocation.
//! Exclusive Arc access only admits the consuming leaf. Positive retirement
//! consumes the real Arc shell, Mutex/backend and inner state before credit.
//! No Task, thread, queue, lane or replacement source is constructed here.
use super::{GrpcRuntimeError, SharedState};
use crate::{
    job::JobRuntime,
    projection_memory::{NativeConnectionBaseCustody, NativeMetadataEpiloguePermit},
};
use std::{mem::ManuallyDrop, sync::Arc, time::Duration};
struct RuntimeKeeper {
    jobs: Option<Arc<JobRuntime>>,
    custody: ManuallyDrop<Option<NativeConnectionBaseCustody>>,
    permit: ManuallyDrop<Option<NativeMetadataEpiloguePermit>>,
    bulk: Option<Arc<tokio::sync::Semaphore>>,
    bulk_payment:
        ManuallyDrop<Option<crate::projection_memory::connection_base::NativeConnectionBaseLoan>>,
}
impl Drop for RuntimeKeeper {
    fn drop(&mut self) {
        // Unknown/panic cannot release the whole independent epoch invoice.
        // Keep the actual owner with it for genuine epoch/reap recovery.
        if let Some(jobs) = self.jobs.take() {
            std::mem::forget(jobs);
        }
        if let Some(bulk) = self.bulk.take() {
            std::mem::forget(bulk);
        }
    }
}
fn has_metadata_source(shared: &SharedState) -> Result<bool, GrpcRuntimeError> {
    shared
        .binding()
        .lock()
        .map(|binding| {
            binding
                .partial_base
                .as_ref()
                .is_some_and(|storage| storage.metadata_epilogue_payment.is_some())
        })
        .map_err(|_| GrpcRuntimeError::TransportFailure)
}
/// Replaces the run actor's final drop only for the installed metadata source.
/// Ordinary Local/S3 preserve their existing drop path. Pending source aliases
/// reuse this actor's existing 25ms retirement cadence, not another cleanup Task.
pub(super) async fn finish(shared: Arc<SharedState>) -> Result<(), GrpcRuntimeError> {
    let retirement = finish_inner(shared, false).await?;
    drop(retirement);
    Ok(())
}
pub(super) async fn finish_for_process(
    shared: Arc<SharedState>,
) -> Result<ProcessBaseRetirement, GrpcRuntimeError> {
    finish_inner(shared, true).await
}
async fn finish_inner(
    mut shared: Arc<SharedState>,
    defer_process_base: bool,
) -> Result<ProcessBaseRetirement, GrpcRuntimeError> {
    if !has_metadata_source(&shared)? {
        drop(shared);
        return Ok(ProcessBaseRetirement::empty());
    }
    shared.jobs.stop_after_native_transport();
    loop {
        // get_mut is the standard library's synchronized exclusive admission:
        // BOTH other Strong and Weak owners refuse. Once it succeeds, this
        // private consumer calls no creator before consuming the sole Arc.
        // It reports no free; actual try_unwrap below deallocates the shell.
        if Arc::get_mut(&mut shared).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let value = Arc::try_unwrap(shared).map_err(|owner| {
        std::mem::forget(owner);
        GrpcRuntimeError::TransportFailure
    })?;
    let mut keeper = take_shared(value)?; // SharedState Arc shell really freed.
    loop {
        // Inner keepers can own actual registry/IO Strong aliases to Jobs.
        // Progress physical sources first. The metadata MD invoice stays held.
        if let Some(custody) = keeper.custody.as_mut() {
            custody
                .try_retire()
                .map_err(|_| GrpcRuntimeError::TransportFailure)?;
        }
        if let Some(jobs) = keeper.jobs.as_mut()
            && Arc::get_mut(jobs).is_some()
        {
            let jobs = keeper.jobs.take().expect("exclusive actual runtime");
            let runtime = Arc::try_unwrap(jobs).map_err(|owner| {
                std::mem::forget(owner);
                GrpcRuntimeError::TransportFailure
            })?;
            // No RuntimeState guard is held. The actual Arc shell is gone;
            // inner Mutex/native backend, fixed slot and every field free now.
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(runtime))).is_err() {
                return Err(GrpcRuntimeError::TransportFailure);
            }
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    while keeper.bulk.is_some() {
        let bulk = keeper.bulk.as_mut().expect("held existing semaphore");
        if Arc::get_mut(bulk).is_some() {
            let bulk = keeper.bulk.take().expect("exclusive existing semaphore");
            {
                // End the extracted value before its same original payment on
                // both std and parking_lot backends, including no-Drop values.
                let _semaphore = Arc::into_inner(bulk).expect("exclusive existing semaphore");
            }
            drop(unsafe { ManuallyDrop::take(&mut keeper.bulk_payment) });
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let permit = keeper
        .permit
        .take()
        .ok_or(GrpcRuntimeError::TransportFailure)?;
    let custody = keeper
        .custody
        .as_mut()
        .ok_or(GrpcRuntimeError::TransportFailure)?;
    // SAFETY: the consuming exclusive Arc leaf physically freed the actual
    // JobRuntime allocation, RuntimeState/Mutex/backend/fields and fixed slot.
    // Slot clear, BindingBox free, ACK, EOF or count reads alone cannot get here.
    #[cfg(test)]
    tests::actual_metadata_credit_phase();
    unsafe { custody.metadata_epilogue_after_actual_runtime_free(permit) }
        .map_err(|_| GrpcRuntimeError::TransportFailure)?;
    if defer_process_base {
        // Runtime-owned SAME pool/Launch/thread invoices are legitimately still
        // live here. Move existing custody outside block_on; no count/terminal
        // refund and no new cleanup task can substitute for actual joins.
        return Ok(ProcessBaseRetirement {
            custody: unsafe { ManuallyDrop::take(&mut keeper.custody) },
        });
    }
    loop {
        if custody
            .try_retire()
            .map_err(|_| GrpcRuntimeError::TransportFailure)?
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let custody = unsafe { ManuallyDrop::take(&mut keeper.custody) };
    drop(custody);
    Ok(ProcessBaseRetirement::empty())
}
fn take_shared(value: SharedState) -> Result<RuntimeKeeper, GrpcRuntimeError> {
    let value = ManuallyDrop::new(value);
    // Exhaustive source shape: a new SharedState field must update this fixed
    // consumer instead of silently leaking/destroying an unaccounted child.
    let SharedState {
        expected: _,
        binding: _,
        shutdown: _,
        jobs: _,
        bulk_buffer: _,
        job_channel: _,
        source_payment: _,
        bulk_payment: _,
    } = &*value;
    // SAFETY: consuming Arc::try_unwrap moved exactly this value out. Every
    // concrete field is moved ONCE under ManuallyDrop. No Arc/raw reconstruction
    // or second automatic Drop occurs.
    let (expected, binding, shutdown, jobs, bulk_buffer, job_channel, source_payment, bulk_payment) = unsafe {
        (
            std::ptr::read(&value.expected),
            std::ptr::read(&value.binding),
            std::ptr::read(&value.shutdown),
            std::ptr::read(&value.jobs),
            std::ptr::read(&value.bulk_buffer),
            std::ptr::read(&value.job_channel),
            std::ptr::read(&value.source_payment),
            std::ptr::read(&value.bulk_payment),
        )
    };
    let mut keeper = RuntimeKeeper {
        jobs: Some(jobs),
        custody: ManuallyDrop::new(None),
        permit: ManuallyDrop::new(None),
        bulk: Some(bulk_buffer),
        bulk_payment,
    };
    let controller = binding.ok_or(GrpcRuntimeError::TransportFailure)?;
    if controller.is_poisoned() {
        std::mem::forget(controller);
        return Err(GrpcRuntimeError::TransportFailure);
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox(
        value: Box<std::sync::Mutex<super::BindingState>>,
    ) -> std::sync::Mutex<super::BindingState> {
        *value
    }
    let mut binding = unbox(controller).into_inner().map_err(|poison| {
        std::mem::forget(poison.into_inner());
        GrpcRuntimeError::TransportFailure
    })?;
    let storage = binding
        .partial_base
        .take()
        .ok_or(GrpcRuntimeError::TransportFailure)?;
    keeper.custody = ManuallyDrop::new(Some(NativeConnectionBaseCustody::from_storage(storage)));
    let context = keeper
        .jobs
        .as_ref()
        .expect("actual Jobs")
        .metadata_runtime_context();
    let permit = keeper
        .custody
        .as_ref()
        .expect("actual custody")
        .metadata_epilogue_permit(context)
        .map_err(|_| GrpcRuntimeError::TransportFailure)?;
    permit
        .validate(
            Arc::as_ptr(keeper.jobs.as_ref().expect("actual Jobs")) as usize,
            context,
        )
        .map_err(|_| GrpcRuntimeError::TransportFailure)?;
    keeper.permit = ManuallyDrop::new(Some(permit));
    drop(binding); // real controller/native backend/remaining source children.
    // SAFETY: this returns ONLY the actual binding Box/backend invoice.
    // Metadata RuntimeState's independent invoice is still MD and held above.
    unsafe {
        keeper
            .custody
            .as_mut()
            .expect("actual custody")
            .shared_root_physically_freed();
    }
    {
        let _ended_expected_borrow = expected;
    }
    drop(shutdown);
    {
        let _ended_job_channel = job_channel;
    }
    // The exact SharedState Arc shell, every pointer field and controller
    // Box/backend are now gone. Return only that original SharedState invoice.
    drop(ManuallyDrop::into_inner(source_payment));
    Ok(keeper)
}

/// Outside owning continuation of SAME actual base custody, not another role.
pub(super) struct ProcessBaseRetirement {
    custody: Option<NativeConnectionBaseCustody>,
}
impl ProcessBaseRetirement {
    pub(super) fn empty() -> Self {
        Self { custody: None }
    }
    pub(super) fn finish_after_runtime(mut self, drain: Duration) -> Result<(), GrpcRuntimeError> {
        let Some(custody) = self.custody.as_mut() else {
            return Ok(());
        };
        let start = std::time::Instant::now();
        loop {
            if custody
                .try_retire()
                .map_err(|_| GrpcRuntimeError::TransportFailure)?
            {
                self.custody = None;
                return Ok(());
            }
            if start.elapsed() >= drain {
                return Err(GrpcRuntimeError::TransportFailure);
            }
            std::thread::yield_now();
        }
    }
}
impl Drop for ProcessBaseRetirement {
    fn drop(&mut self) {
        if let Some(custody) = self.custody.take() {
            std::mem::forget(custody)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        descriptor_lane::DescriptorInbox,
        job::{JobRuntimePolicy, rejecting_adapter},
        projection_memory::{
            AuthenticatedBaseImport, ConnectionBaseIdentity, KnownStructuralSubset,
        },
    };
    use prisena_format_plugin_contract::{
        PlatformIdentity, grpc_wire::CallContext, lifecycle_test_operation_catalog_v1,
    };
    use std::alloc::Layout;
    use tokio_util::sync::CancellationToken;
    thread_local! {static META_CREDIT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
    pub(super) fn actual_metadata_credit_phase() {
        META_CREDIT.with(|phase| phase.set(true));
    }
    fn before_real_base_credit() {
        if META_CREDIT.with(|phase| phase.get()) {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual JobRuntime Arc allocation AND its native state Mutex must free before metadata epoch credit"
            );
        }
    }
    #[tokio::test]
    async fn actual_outer_runtime_consumer_keeps_epoch_invoice_through_late_weak_then_system_free()
    {
        // Financial/source-control component only. The fixture imports no native
        // Reader Source, accepted Job, SDK Session or application profile.
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        });
        let context = CallContext {
            worker_epoch: Some("epoch".into()),
            connection_epoch: 1,
        };
        let jobs = JobRuntime::new(
            &catalog,
            JobRuntimePolicy::default(),
            rejecting_adapter(),
            context.clone(),
            "test.worker".into(),
            CancellationToken::new(),
            DescriptorInbox::default(),
        )
        .unwrap();
        let ledger = jobs.metadata_runtime_test_ledger();
        let state = super::super::tests::financial_raw_shared(jobs, context.clone());
        let runtime_identity = Arc::as_ptr(&state.jobs) as usize;
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<JobRuntime>())
            .unwrap();
        let address = runtime_identity - offset;
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_box_and_native(
            address,
            crate::source_range::hdfs_native_mutex_layout().unwrap(),
        );
        state.jobs.metadata_runtime_test_warm();
        assert!(crate::hdfs_execution::tests::sender_deallocation::finish_native_capture());
        let profile = KnownStructuralSubset::compiled().unwrap();
        let mut epoch = [0; 128];
        epoch[..5].copy_from_slice(b"epoch");
        let identity = ConnectionBaseIdentity {
            worker_epoch: epoch,
            worker_epoch_len: 5,
            connection_epoch: 1,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            nonce: [3; 32],
            profile: profile.digest,
        };
        let base = ledger
            .import_original_connection_base(unsafe {
                AuthenticatedBaseImport::from_source_checked_original(identity, profile.parts)
            })
            .unwrap();
        let mut custody = NativeConnectionBaseCustody::new(base);
        custody.prepare_source_scopes().unwrap();
        custody
            .prepare_metadata_epilogue_source(runtime_identity, &context)
            .unwrap();
        custody.adopt_shared_root().unwrap();
        state.binding().lock().unwrap().partial_base = Some(custody.into_storage());
        ledger.observe_base_release_for_test(before_real_base_credit);
        let weak = Arc::downgrade(&state.jobs);
        let future = finish(state);
        tokio::pin!(future);
        assert!(futures_util::poll!(&mut future).is_pending());
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert!(
            ledger.native_base_usage().unwrap().is_some(),
            "a real late Weak keeps the whole original epoch invoice"
        );
        drop(weak);
        tokio::time::timeout(Duration::from_secs(2), future)
            .await
            .unwrap()
            .unwrap();
        assert!(META_CREDIT.with(|phase| phase.get()));
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert!(ledger.native_base_usage().unwrap().is_none());
    }
}
