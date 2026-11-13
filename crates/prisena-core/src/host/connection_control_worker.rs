//! Actual ADR-0266 Worker base debit on the existing Host aggregate. This is
//! not a CALL, OperationAccount, Scope, grant, process or additional allowance.
//! ADR-0276 selects only actual Record/three Scope shells and per-lane h2
//! pointer Store4/8 and TWO distinct receive/send pointer arrays4/8 overlap. Full Source/Ready composition remains closed.
use super::connection_control_base::HostConnectionControlLoan;
use crate::hdfs_account::{BudgetFailure, HdfsAggregate, PersistentReservation};
use prisena_format_plugin_host::{
    NativeConnectionControlIdentity, NativeConnectionControlProfileView,
    NativeConnectionControlWorkerLease, WorkerConnectionError as E,
};
use std::{
    alloc::Layout,
    any::Any,
    mem::ManuallyDrop,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy)]
struct CompiledParts {
    digest: [u8; 32],
    control: Layout,
    bulk: Layout,
    shared: Layout,
    metadata_ipc: usize,
}
fn selected_parts() -> Result<CompiledParts, E> {
    use prisena_format_plugin_contract::connection_control_base::{
        StructuralChargeStorage, StructuralRecordStorage, StructuralScopeStorage,
    };
    use sha2::{Digest, Sha256};
    let scope = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<StructuralScopeStorage>())
        .map_err(|_| E::CapacityExceeded)?
        .0
        .pad_to_align();
    let record = Layout::new::<StructuralRecordStorage>();
    let charge = Layout::new::<StructuralChargeStorage>();
    let mut lane = scope.size();
    let mut digest = Sha256::new();
    digest.update(b"prisena/known-structural-subset/h2-inner-store-receive-send-pointer-4-8-metadata-epilogue/v5");
    digest.update(prisena_format_plugin_contract::BUILD_ID.as_bytes());
    digest.update(std::env::consts::OS.as_bytes());
    digest.update(std::env::consts::ARCH.as_bytes());
    for layout in [scope, record, charge] {
        digest.update((layout.size() as u64).to_be_bytes());
        digest.update((layout.align() as u64).to_be_bytes());
    }
    let inner =
        prisena_format_plugin_host::WorkerConnection::known_h2_inner_control_requested_layouts()?;
    lane = lane.checked_add(charge.size()).ok_or(E::CapacityExceeded)?;
    for part in inner {
        lane = lane
            .checked_add(part.layout.size())
            .ok_or(E::CapacityExceeded)?;
        digest.update((part.layout.size() as u64).to_be_bytes());
        digest.update((part.layout.align() as u64).to_be_bytes());
    }
    for capacity in [4, 8] {
        let store=prisena_format_plugin_host::WorkerConnection::known_worker_stream_store_requested_layouts(capacity).map_err(|_|E::FailedPrecondition)?;
        let receive =
            prisena_format_plugin_host::WorkerConnection::known_frame_buffer_requested_layouts(
                capacity,
            )
            .map_err(|_| E::FailedPrecondition)?;
        let send=prisena_format_plugin_host::WorkerConnection::known_send_frame_buffer_requested_layouts(capacity).map_err(|_|E::FailedPrecondition)?;
        for family in [store, receive, send] {
            lane = lane.checked_add(charge.size()).ok_or(E::CapacityExceeded)?;
            for part in family {
                lane = lane
                    .checked_add(part.layout.size())
                    .ok_or(E::CapacityExceeded)?;
                digest.update((part.layout.size() as u64).to_be_bytes());
                digest.update((part.layout.align() as u64).to_be_bytes());
            }
        }
    }
    let mut shared = record
        .size()
        .checked_add(scope.size())
        .ok_or(E::CapacityExceeded)?;
    for layout in
        prisena_format_plugin_host::WorkerConnection::known_worker_shared_root_requested_layouts()?
    {
        shared = shared
            .checked_add(layout.size())
            .ok_or(E::CapacityExceeded)?;
        digest.update((layout.size() as u64).to_be_bytes());
        digest.update((layout.align() as u64).to_be_bytes());
    }
    for layout in prisena_format_plugin_host::WorkerConnection::known_worker_metadata_epilogue_requested_layouts(){
        shared=shared.checked_add(layout.size()).ok_or(E::CapacityExceeded)?;
        digest.update((layout.size()as u64).to_be_bytes());digest.update((layout.align()as u64).to_be_bytes());
    }
    let metadata_ipc=prisena_format_plugin_contract::connection_control_base::metadata_epilogue_ipc_overlap_bytes();
    digest.update((metadata_ipc as u64).to_be_bytes());
    let parts = [lane, lane, shared];
    for part in parts {
        digest.update((part as u64).to_be_bytes());
    }
    Ok(CompiledParts {
        digest: digest.finalize().into(),
        control: Layout::from_size_align(parts[0], 1).map_err(|_| E::CapacityExceeded)?,
        bulk: Layout::from_size_align(parts[1], 1).map_err(|_| E::CapacityExceeded)?,
        shared: Layout::from_size_align(parts[2], 1).map_err(|_| E::CapacityExceeded)?,
        metadata_ipc,
    })
}
/// Called only by the actual first-Open metadata owner after its own original
/// checkpoint. The Host installer must match its real fee before reading the
/// profile. An authenticated identity alone is not evidence of paid Host bytes.
pub(super) fn prepare(
    identity: NativeConnectionControlIdentity,
) -> Result<Box<dyn NativeConnectionControlWorkerLease>, E> {
    let parts = selected_parts()?;
    let host = prisena_format_plugin_host::WorkerConnection::host_native_base_layout::<
        HostConnectionControlLoan,
    >()?;
    let owner = construct(HdfsAggregate::global(), identity, host, parts).map_err(map_error)?;
    Ok(owner)
}
fn map_error(error: BudgetFailure) -> E {
    match error {
        BudgetFailure::Limit => E::CapacityExceeded,
        BudgetFailure::Deadline => E::ControlTimeout,
        BudgetFailure::Closed => E::FailedPrecondition,
        BudgetFailure::InvalidClaim => E::InvalidRequest,
        BudgetFailure::Accounting => E::ProtocolFailure,
    }
}
struct WorkerLease<I> {
    identity: I,
    parts: CompiledParts,
    host_layout: Layout,
    verified_host: AtomicBool,
    fault: AtomicBool,
    partitions: [Option<PersistentReservation>; 3],
    shell: Option<PersistentReservation>,
}
fn construct<I>(
    aggregate: &'static HdfsAggregate,
    identity: I,
    host_layout: Layout,
    parts: CompiledParts,
) -> Result<Box<WorkerLease<I>>, BudgetFailure> {
    construct_with_shell(
        aggregate,
        identity,
        host_layout,
        parts,
        Layout::new::<WorkerLease<I>>(),
    )
}
fn construct_with_shell<I>(
    aggregate: &'static HdfsAggregate,
    identity: I,
    host_layout: Layout,
    parts: CompiledParts,
    shell_layout: Layout,
) -> Result<Box<WorkerLease<I>>, BudgetFailure> {
    let layouts = [parts.control, parts.bulk, parts.shared];
    let total = layouts
        .iter()
        .try_fold(0usize, |n, l| n.checked_add(l.size()))
        .ok_or(BudgetFailure::Limit)?;
    if parts.digest == [0; 32]
        || host_layout.size() == 0
        || layouts.iter().any(|l| l.size() == 0)
        || u64::try_from(total).map_err(|_| BudgetFailure::Limit)?
            > prisena_format_plugin_contract::connection_control_base::WORKER_SHARED_CEILING
    {
        return Err(BudgetFailure::InvalidClaim);
    }
    // Four genuine original claims precede the ONE actual lease Box. A failed
    // unpublished prefix has no constructed owner and is retired exactly once.
    let mut partitions: [Option<PersistentReservation>; 3] = [None, None, None];
    let mut shell = None;
    let result = (|| {
        for (index, (slot, layout)) in partitions.iter_mut().zip(layouts).enumerate() {
            *slot = Some(if index == 2 {
                aggregate.reserve_persistent_control_owned(layout, parts.metadata_ipc)?
            } else {
                aggregate.reserve_persistent_owned(layout)?
            });
        }
        shell = Some(aggregate.reserve_persistent_owned(shell_layout)?);
        Ok(())
    })();
    if let Err(error) = result {
        for mut payment in partitions.into_iter().flatten().chain(shell) {
            payment.retired_after_owned_drop();
            drop(payment);
        }
        return Err(error);
    }
    Ok(Box::new(WorkerLease {
        identity,
        parts,
        host_layout,
        verified_host: AtomicBool::new(false),
        fault: AtomicBool::new(false),
        partitions,
        shell,
    }))
}
impl<I> WorkerLease<I> {
    fn live(&self) -> bool {
        !self.fault.load(Ordering::Acquire)
            && self.shell.as_ref().is_some_and(|p| p.checkpoint().is_ok())
            && self.partitions.iter().enumerate().all(|(index, p)| {
                p.as_ref().is_some_and(|p| {
                    p.checkpoint().is_ok()
                        && p.claim().ipc_bytes
                            == if index == 2 {
                                self.parts.metadata_ipc
                            } else {
                                0
                            }
                })
            })
    }
    fn poison(&self) {
        self.fault.store(true, Ordering::Release);
        for payment in self.partitions.iter().flatten().chain(self.shell.iter()) {
            payment.abandon();
        }
    }
    fn view(&self) -> Option<NativeConnectionControlProfileView> {
        if !self.verified_host.load(Ordering::Acquire) || !self.live() {
            return None;
        }
        Some(NativeConnectionControlProfileView {
            digest: self.parts.digest,
            host_bytes: u64::try_from(self.host_layout.size()).ok()?,
            worker_control: u64::try_from(self.parts.control.size()).ok()?,
            worker_bulk: u64::try_from(self.parts.bulk.size()).ok()?,
            worker_shared: u64::try_from(self.parts.shared.size()).ok()?,
        })
    }
    fn retire(self: Box<Self>) {
        let owner = ManuallyDrop::new(self);
        if std::thread::panicking() || !owner.verified_host.load(Ordering::Acquire) || !owner.live()
        {
            owner.poison();
            return;
        }
        // The production regression may not have installed a financial
        // fixture oracle. Bind this ACTUAL still-live Box before its real free;
        // never accept an unrelated/already-freed watch as this owner's proof.
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        let own_watch = {
            let pointer = &**owner as *const Self as usize;
            let layout = Layout::new::<Self>();
            if crate::retained_ingress_allocator::watch_is_active() {
                assert!(crate::retained_ingress_allocator::watching_exact_live(
                    pointer, layout
                ));
                false
            } else {
                crate::retained_ingress_allocator::watch(pointer, layout);
                true
            }
        };
        let mut owner = unbox(ManuallyDrop::into_inner(owner));
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        {
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            if own_watch {
                crate::retained_ingress_allocator::clear();
            }
        }
        let partitions = std::mem::take(&mut owner.partitions);
        let shell = owner.shell.take();
        drop(owner);
        // Caller already proved actual matching Worker reap and all Host
        // Registry/final-Weak destruction. The lease shell itself is now gone.
        for mut payment in partitions.into_iter().flatten().chain(shell) {
            payment.retired_after_owned_drop();
            drop(payment);
        }
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(owner: Box<T>) -> T {
    *owner
}
impl<I> Drop for WorkerLease<I> {
    fn drop(&mut self) {
        if self.shell.is_some() || self.partitions.iter().any(Option::is_some) {
            self.poison();
            for payment in &mut self.partitions {
                std::mem::forget(payment.take());
            }
            std::mem::forget(self.shell.take());
        }
    }
}
// SAFETY: genuine same-aggregate payments precede this exact Box. Host matches
// an actual fee loan (not the early identity) before profile publication; its
// sole matching epoch reap path alone consumes the full external owning Box.
unsafe impl NativeConnectionControlWorkerLease for WorkerLease<NativeConnectionControlIdentity> {
    fn identity(&self) -> Option<NativeConnectionControlIdentity> {
        Some(self.identity)
    }
    fn matches_host_loan(&self, loan: &dyn Any) -> bool {
        let matches = self.live()
            && loan
                .downcast_ref::<HostConnectionControlLoan>()
                .is_some_and(|loan| {
                    loan.proves_paid_host_partition(self.identity, self.host_layout)
                });
        if matches {
            self.verified_host.store(true, Ordering::Release);
        }
        matches
    }
    fn profile(&self) -> Option<NativeConnectionControlProfileView> {
        self.view()
    }
    fn poison_original(&self) {
        self.poison();
    }
    unsafe fn retire_after_worker_reap(self: Box<Self>) {
        self.retire();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    // Mechanism fixtures only. Independently selected actual quantities above
    // never derive from these fixtures or qualify full Source/Ready.
    fn parts() -> CompiledParts {
        CompiledParts {
            metadata_ipc: 0,
            digest: [29; 32],
            control: Layout::new::<[u64; 3]>(),
            bulk: Layout::new::<[usize; 9]>(),
            shared: Layout::new::<[u8; 16]>(),
        }
    }
    fn host() -> Layout {
        Layout::new::<[u64; 12]>()
    }
    fn fixture_match(
        owner: &WorkerLease<u64>,
        identity: u64,
        actual: &PersistentReservation,
    ) -> bool {
        let result = identity == owner.identity
            && actual.checkpoint().is_ok()
            && actual.claim().bytes == owner.host_layout.size()
            && actual.claim().ipc_bytes == 0;
        if result {
            owner.verified_host.store(true, Ordering::Release);
        }
        result
    }
    #[test]
    fn worker_partitions_wait_for_paid_host_and_actual_lease_box_free() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let mut actual_host = aggregate.reserve_persistent_owned(host()).unwrap();
        let lease = construct(aggregate, 7u64, host(), parts()).unwrap();
        let expected = host().size()
            + parts().control.size()
            + parts().bulk.size()
            + parts().shared.size()
            + Layout::new::<WorkerLease<u64>>().size();
        assert_eq!(aggregate.snapshot().live.bytes, baseline.bytes + expected);
        assert_eq!(aggregate.snapshot().live.ipc_bytes, baseline.ipc_bytes);
        assert_eq!(aggregate.snapshot().live.tasks, baseline.tasks);
        assert!(lease.view().is_none());
        assert!(!fixture_match(&lease, 8, &actual_host));
        assert!(lease.view().is_none());
        assert!(fixture_match(&lease, 7, &actual_host));
        let view = lease.view().unwrap();
        assert_eq!(view.host_bytes, actual_host.claim().bytes as u64);
        assert_eq!(
            view.worker_control + view.worker_bulk + view.worker_shared,
            (parts().control.size() + parts().bulk.size() + parts().shared.size()) as u64
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch(
            &*lease as *const WorkerLease<u64> as usize,
            Layout::new::<WorkerLease<u64>>(),
        );
        lease.retire();
        assert_eq!(
            aggregate.snapshot().live.bytes,
            baseline.bytes + host().size()
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        {
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            crate::retained_ingress_allocator::clear();
        }
        actual_host.retired_after_owned_drop();
        drop(actual_host);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    #[test]
    fn idle_system_oracle_binds_actual_lease_box_before_retirement_and_restores_baseline() {
        let _serial = TEST_LOCK.blocking_lock();
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert!(!crate::retained_ingress_allocator::watch_is_active());
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let mut actual_host = aggregate.reserve_persistent_owned(host()).unwrap();
        let lease = construct(aggregate, 7u64, host(), parts()).unwrap();
        assert!(fixture_match(&lease, 7, &actual_host));
        lease.retire();
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert!(!crate::retained_ingress_allocator::watch_is_active());
        assert_eq!(
            aggregate.snapshot().live.bytes,
            baseline.bytes + host().size()
        );
        actual_host.retired_after_owned_drop();
        drop(actual_host);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    #[test]
    fn worker_partition_prefix_refusal_rolls_back_before_box_constructor() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let ceiling = usize::try_from(
            prisena_format_plugin_contract::connection_control_base::HOST_AGGREGATE_CEILING,
        )
        .unwrap();
        let mut fill = aggregate
            .reserve_persistent_owned(
                Layout::from_size_align(ceiling - baseline.bytes - parts().control.size(), 1)
                    .unwrap(),
            )
            .unwrap();
        let filled = aggregate.snapshot().live;
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(matches!(
            construct(aggregate, 7u64, host(), parts()),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(aggregate.snapshot().live, filled);
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations
        );
        fill.retired_after_owned_drop();
        drop(fill);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    #[test]
    fn independent_known_subset_quantities_create_no_payment_or_full_source() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let before = aggregate.snapshot().live;
        let known = selected_parts().unwrap();
        assert_ne!(known.digest, [0; 32]);
        assert!(known.control.size() > 0);
        assert_eq!(known.control, known.bulk);
        assert!(known.shared.size() >= size_of::<prisena_format_plugin_contract::connection_control_base::StructuralRecordStorage>());
        assert_eq!(aggregate.snapshot().live, before);
        let mut invalid = parts();
        invalid.digest = [0; 32];
        assert!(matches!(
            construct(aggregate, 7u64, host(), invalid),
            Err(BudgetFailure::InvalidClaim)
        ));
        assert_eq!(aggregate.snapshot().live, before);
    }
    #[test]
    fn exact_selected_known_parts_prefix_pressure_returns_only_unused_original_without_box() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let selected = selected_parts().unwrap();
        let ceiling = usize::try_from(
            prisena_format_plugin_contract::connection_control_base::HOST_AGGREGATE_CEILING,
        )
        .unwrap();
        // Exact actual Control fits. The actual Bulk prefix refuses before
        // constructing WorkerLease; no fixture-sized structural subtotal.
        let fill_bytes = ceiling - baseline.bytes - selected.control.size();
        let mut fill = aggregate
            .reserve_persistent_owned(Layout::from_size_align(fill_bytes, 1).unwrap())
            .unwrap();
        let filled = aggregate.snapshot().live;
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(matches!(
            construct(aggregate, 7u64, host(), selected),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(
            aggregate.snapshot().live,
            filled,
            "only unpublished genuinely unused prefix returns"
        );
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations,
            "no lease Box before all actual parts and shell are paid"
        );
        fill.retired_after_owned_drop();
        drop(fill);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
}

mod raw_process;

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub(super) fn prepare_financial_raw_channel()
-> Result<prisena_format_plugin_host::NativeJobEventScopePair, E> {
    // The fixture opens the actual reserved HTTP stream, with the same
    // persistent structural owner and price as the production opener.
    raw_process::Prepared::before_spawn()?.activate()
}
struct OnceTake<T> {
    taken: AtomicBool,
    value: std::cell::UnsafeCell<Option<T>>,
}
unsafe impl<T: Send> Send for OnceTake<T> {}
unsafe impl<T: Send> Sync for OnceTake<T> {}
impl<T> OnceTake<T> {
    fn new(value: T) -> Self {
        Self {
            taken: AtomicBool::new(false),
            value: std::cell::UnsafeCell::new(Some(value)),
        }
    }
    fn empty() -> Self {
        Self {
            taken: AtomicBool::new(false),
            value: std::cell::UnsafeCell::new(None),
        }
    }
    fn take(&self) -> Option<T> {
        if self.taken.swap(true, Ordering::AcqRel) {
            return None;
        }
        unsafe { &mut *self.value.get() }.take()
    }
    fn take_unique(&mut self) -> Option<T> {
        self.taken.store(true, Ordering::Release);
        self.value.get_mut().take()
    }
}
struct StartupIdentity {
    grant: prisena_format_plugin_contract::NativeWorkerProcessSourceGrant,
    bound: Option<NativeConnectionControlIdentity>,
    host: Option<PersistentReservation>,
    job_changes: Option<PersistentReservation>,
    stages: [OnceTake<bytes::native_funding::Charge>; 4],
    raw: OnceTake<raw_process::Prepared>,
}
struct ProcessFactory;
static PROCESS_FACTORY: ProcessFactory = ProcessFactory;
/// Static source selector has no factory Arc/account allocation. The actual
/// immutable common table, not a peer description, selects a supported source.
pub(super) fn process_source_factory()
-> &'static dyn prisena_format_plugin_host::NativeWorkerProcessSourceFactory {
    &PROCESS_FACTORY
}
impl prisena_format_plugin_host::NativeWorkerProcessSourceFactory for ProcessFactory {
    fn selects(&self, plugin: &str) -> bool {
        prisena_format_plugin_contract::native_source_layouts::compiled_native_worker_process_source_requirements(plugin).is_ok()
            && tokio::native_current_funding::native_parker_requested_layouts().is_ok()
    }
    fn prepare(
        &self,
        context: prisena_format_plugin_host::NativeWorkerProcessSourceContext<'_>,
    ) -> Result<Box<dyn prisena_format_plugin_host::NativeWorkerProcessSourceLease>, E> {
        let expected=prisena_format_plugin_contract::native_source_layouts::compiled_native_worker_process_source_requirements(context.plugin_id).map_err(|_|E::FailedPrecondition)?;
        prepare_from_actual_source_inputs(context, expected)
    }
}
fn prepare_from_actual_source_inputs(
    context: prisena_format_plugin_host::NativeWorkerProcessSourceContext<'_>,
    expected: prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
) -> Result<Box<dyn prisena_format_plugin_host::NativeWorkerProcessSourceLease>, E> {
    use prisena_format_plugin_contract::{
        NativeWorkerProcessSourceGrant,
        grpc::{valid_sha256_hex, valid_wire_id},
    };
    use sha2::{Digest, Sha256};
    expected.validate().map_err(|_| E::CapacityExceeded)?;
    if context.connection_epoch == 0
        || !valid_wire_id(
            context.process_epoch,
            prisena_format_plugin_contract::MAX_ID_BYTES,
        )
        || !valid_sha256_hex(context.launch_nonce)
    {
        return Err(E::InvalidRequest);
    }
    // The same actual native Parker source used by the raw opener and reader
    // refuses unsupported synchronization backends before any original claim
    // or constructor. Ordinary Worker selection does not install this source.
    tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let host_layout = prisena_format_plugin_host::WorkerConnection::host_native_base_layout::<
        HostConnectionControlLoan,
    >()?;
    let watch_layout =
        prisena_format_plugin_host::WorkerConnection::job_changes_watch_source_layout::<
            HostConnectionControlLoan,
        >()?;
    let aggregate = HdfsAggregate::global();
    // This SAME Host invoice is genuinely debited before spawn. It stays
    // unused until the real opaque Host root identity exists after connect.
    let parts = CompiledParts {
        digest: expected.digest,
        control: Layout::from_size_align(expected.parts[0], 1).map_err(|_| E::CapacityExceeded)?,
        bulk: Layout::from_size_align(expected.parts[1], 1).map_err(|_| E::CapacityExceeded)?,
        shared: Layout::from_size_align(expected.parts[2], 1).map_err(|_| E::CapacityExceeded)?,
        metadata_ipc: expected.shared_ipc_bytes,
    };
    let strings = context
        .process_epoch
        .len()
        .checked_add(context.launch_nonce.len())
        .and_then(|n| n.checked_mul(2))
        .ok_or(E::CapacityExceeded)?;
    let shell = Layout::new::<WorkerLease<StartupIdentity>>();
    let shell_layout = Layout::from_size_align(
        shell
            .size()
            .checked_add(strings)
            .and_then(|n| n.checked_add(Layout::new::<Sha256>().size()))
            .and_then(|n| {
                n.checked_add(
                        Layout::new::<
                            super::connection_control_base::PrepaidHostConnectionControlPayer,
                        >()
                        .size(),
                    )
            })
            .ok_or(E::CapacityExceeded)?,
        shell.align(),
    )
    .map_err(|_| E::CapacityExceeded)?;
    // Every prefix claim precedes the actual lease Box and both grant DTO
    // String constructors. A refusal returns only proven unused originals.
    // All fallible Layout/checked computations above precede both claims.
    let mut host = aggregate
        .reserve_persistent_owned(host_layout)
        .map_err(map_error)?;
    // Exact existing u64 watch source, independently paid BEFORE child spawn.
    // No first-Open/metadata account or new allowance participates.
    let mut job_changes = match aggregate.reserve_persistent_owned(watch_layout) {
        Ok(payment) => payment,
        Err(error) => {
            host.retired_after_owned_drop();
            drop(host);
            return Err(map_error(error));
        }
    };
    let identity = StartupIdentity {
        grant: NativeWorkerProcessSourceGrant {
            version: 1,
            process_epoch: String::new(),
            connection_epoch: context.connection_epoch,
            launch_nonce: String::new(),
            original_nonce: [0; 32],
            source_profile_digest: expected.digest,
            partition_bytes: expected.parts.map(|n| n as u64),
        },
        bound: None,
        host: None,
        job_changes: None,
        stages: std::array::from_fn(|_| OnceTake::empty()),
        raw: OnceTake::empty(),
    };
    let mut owner =
        match construct_with_shell(aggregate, identity, host_layout, parts, shell_layout) {
            Ok(owner) => owner,
            Err(error) => {
                host.retired_after_owned_drop();
                drop(host);
                job_changes.retired_after_owned_drop();
                drop(job_changes);
                return Err(map_error(error));
            }
        };
    owner.identity.host = Some(host);
    owner.identity.job_changes = Some(job_changes);
    let mut nonce = Sha256::new();
    nonce.update(b"prisena/actual-worker-process-original/v1");
    nonce.update(context.launch_nonce.as_bytes());
    nonce.update(context.process_epoch.as_bytes());
    nonce.update(context.connection_epoch.to_be_bytes());
    nonce.update(expected.digest);
    owner.identity.grant.original_nonce = nonce.finalize().into();

    owner
        .identity
        .grant
        .process_epoch
        .try_reserve_exact(context.process_epoch.len())
        .map_err(|_| E::CapacityExceeded)?;
    owner
        .identity
        .grant
        .process_epoch
        .push_str(context.process_epoch);
    owner
        .identity
        .grant
        .launch_nonce
        .try_reserve_exact(context.launch_nonce.len())
        .map_err(|_| E::CapacityExceeded)?;
    owner
        .identity
        .grant
        .launch_nonce
        .push_str(context.launch_nonce);
    let source_result = (|| {
        owner.identity.raw = OnceTake::new(raw_process::Prepared::before_spawn()?);
        for (slot, family) in owner.identity.stages.iter_mut().zip([
            prisena_format_plugin_host::NativeEpochStageFamily::DispatchHighwater,
            prisena_format_plugin_host::NativeEpochStageFamily::PingStages,
            prisena_format_plugin_host::NativeEpochStageFamily::LocalRawStage,
            prisena_format_plugin_host::NativeEpochStageFamily::RemoteRawStage,
        ]) {
            *slot = OnceTake::new(prepare_epoch_stage_charge(family)?);
        }
        Ok::<(), E>(())
    })();
    if let Err(error) = source_result {
        owner.retire_unattached();
        return Err(error);
    }
    Ok(owner)
}
/// Financial-only test cohort: same actual constructor and genuine aggregate
/// claims; raw quantities come from the actual two exporters. This creates no
/// Source8/caller qualification or production Some and never changes MISSING.
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub(super) fn financial_process_source(
    context: prisena_format_plugin_host::NativeWorkerProcessSourceContext<'_>,
    expected: prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
) -> Result<Box<dyn prisena_format_plugin_host::NativeWorkerProcessSourceLease>, E> {
    prepare_from_actual_source_inputs(context, expected)
}

impl WorkerLease<StartupIdentity> {
    fn retire_unattached(self: Box<Self>) {
        let owner = ManuallyDrop::new(self);
        if std::thread::panicking()
            || owner.identity.bound.is_some()
            || owner.identity.host.is_none()
            || !owner.live()
        {
            owner.poison();
            return;
        }
        let mut owner = unbox(ManuallyDrop::into_inner(owner));
        let host = owner.identity.host.take();
        let job_changes = owner.identity.job_changes.take();
        for token in &mut owner.identity.stages {
            drop(token.take_unique());
        }
        if let Some(raw) = owner.identity.raw.take_unique() {
            raw.unused();
        }
        let partitions = std::mem::take(&mut owner.partitions);
        let shell = owner.shell.take();
        drop(owner); // actual lease Box, grant String backings and fields gone
        for mut payment in partitions
            .into_iter()
            .flatten()
            .chain(shell)
            .chain(host)
            .chain(job_changes)
        {
            payment.retired_after_owned_drop();
            drop(payment);
        }
    }
}
unsafe impl NativeConnectionControlWorkerLease for WorkerLease<StartupIdentity> {
    fn identity(&self) -> Option<NativeConnectionControlIdentity> {
        self.identity.bound
    }
    fn matches_host_loan(&self, loan: &dyn Any) -> bool {
        let matches = self.live()
            && self.identity.bound.is_some_and(|identity| {
                loan.downcast_ref::<HostConnectionControlLoan>()
                    .is_some_and(|loan| loan.proves_paid_host_partition(identity, self.host_layout))
            });
        if matches {
            self.verified_host.store(true, Ordering::Release)
        }
        matches
    }
    fn profile(&self) -> Option<NativeConnectionControlProfileView> {
        self.view()
    }
    fn epoch_stage_original(
        &self,
    ) -> Option<&dyn prisena_format_plugin_host::NativeEpochStageOriginal> {
        Some(self)
    }
    fn process_startup_grant(
        &self,
    ) -> Option<&prisena_format_plugin_contract::NativeWorkerProcessSourceGrant> {
        Some(&self.identity.grant)
    }
    fn reserve_process_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, E> {
        if !self.live()
            || !self.verified_host.load(Ordering::Acquire)
            || self.identity.bound.is_none()
        {
            return Err(E::FailedPrecondition);
        }
        process_preparation_charge(request)
    }
    fn poison_original(&self) {
        self.poison()
    }
    unsafe fn retire_after_worker_reap(self: Box<Self>) {
        self.retire()
    }
}
unsafe impl prisena_format_plugin_host::NativeWorkerProcessSourceLease
    for WorkerLease<StartupIdentity>
{
    fn grant(&self) -> &prisena_format_plugin_contract::NativeWorkerProcessSourceGrant {
        &self.identity.grant
    }
    fn bind_host_root(
        &mut self,
        connection: &prisena_format_plugin_host::WorkerConnection,
    ) -> Result<(), E> {
        if self.identity.bound.is_some() {
            return Err(E::Conflict);
        }
        let identity = connection.native_connection_control_identity()?;
        // Inspect BOTH affine slots before moving the first loan. No partial
        // take can lose its unused original if the second slot is absent.
        if self.identity.host.is_none() || self.identity.job_changes.is_none() {
            return Err(E::FailedPrecondition);
        }
        let payment = self.identity.host.take().ok_or(E::FailedPrecondition)?;
        self.identity.bound = Some(identity); // actual opaque identity, never labels
        let payer = super::connection_control_base::PrepaidHostConnectionControlPayer::new(
            identity, payment,
        );
        let prepared = connection.prepare_native_connection_control_base(&payer);
        drop(payer); // unused slot only; issued/unknown Root debt is untouched
        match prepared {
            Ok(scope) => drop(scope),
            Err(error) => {
                // This specific watch loan is still provably unissued. Retire
                // only it through the unused-slot guard; never the Root debt.
                if let Some(watch) = self.identity.job_changes.take() {
                    drop(super::connection_control_base::PrepaidHostConnectionControlPayer::job_changes(identity, watch));
                }
                return Err(error);
            }
        }
        // Connection is not published yet. The fixed ordinary-born watch is
        // adopted before its raw reader can run. Root payer is already gone,
        // so the single quoted working value covers these two separate roles.
        let watch = self
            .identity
            .job_changes
            .take()
            .ok_or(E::FailedPrecondition)?;
        let watch_payer =
            super::connection_control_base::PrepaidHostConnectionControlPayer::job_changes(
                identity, watch,
            );
        connection.adopt_job_changes_watch(&watch_payer)?;
        Ok(())
    }
    unsafe fn retire_unused_before_spawn(self: Box<Self>) {
        self.retire_unattached()
    }
    unsafe fn retire_unattached_after_reap(self: Box<Self>) {
        self.retire_unattached()
    }
}
struct ProcessPreparationOwner {
    payment: ManuallyDrop<Option<PersistentReservation>>,
}
unsafe impl bytes::native_funding::AllocationOwner for ProcessPreparationOwner {
    fn destroy(self: Box<Self>) {
        let mut owner = unbox(self);
        if std::thread::panicking() {
            if let Some(payment) = owner.payment.as_ref() {
                payment.abandon()
            }
            return;
        }
        if let Some(mut payment) = unsafe { ManuallyDrop::take(&mut owner.payment) } {
            payment.retired_after_owned_drop();
            drop(payment)
        }
    }
}
fn process_preparation_charge(
    request: bytes::native_funding::AllocationRequest<'_>,
) -> Result<bytes::native_funding::Charge, E> {
    use bytes::native_funding::{Charge, IpcCharge, Role};
    let transport =
        prisena_format_plugin_host::WorkerConnection::native_process_base_send_layouts();
    let expected = [
        Layout::new::<[u8; 512]>(),
        Layout::new::<prisena_format_plugin_contract::connection_control_base::Frame<'static>>(),
        transport[0],
        transport[1],
    ];
    if request.actual.len() != expected.len()
        || !request
            .actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == Role::Backing && a.layout == b)
        || request.total_ipc_bytes().map_err(|_| E::InvalidRequest)? != 512
        || !matches!(request.ipc,IpcCharge::Subshares(shares) if shares.len()==1&&shares[0].layout_index==0&&shares[0].bytes==512)
    {
        return Err(E::InvalidRequest);
    }
    let bytes = request
        .actual
        .iter()
        .try_fold(Layout::new::<ProcessPreparationOwner>().size(), |n, p| {
            n.checked_add(p.layout.size())
        })
        .ok_or(E::CapacityExceeded)?;
    let align = request
        .actual
        .iter()
        .fold(Layout::new::<ProcessPreparationOwner>().align(), |a, p| {
            a.max(p.layout.align())
        });
    let payment = HdfsAggregate::global()
        .reserve_persistent_control_owned(
            Layout::from_size_align(bytes, align).map_err(|_| E::CapacityExceeded)?,
            512,
        )
        .map_err(map_error)?;
    Ok(unsafe {
        Charge::from_prepaid_owner(Box::new(ProcessPreparationOwner {
            payment: ManuallyDrop::new(Some(payment)),
        }))
    })
}

unsafe impl prisena_format_plugin_host::NativeEpochStageOriginal for WorkerLease<StartupIdentity> {
    fn check_epoch(&self, identity: NativeConnectionControlIdentity) -> Result<(), E> {
        if self.identity.bound != Some(identity)
            || !self.live()
            || !self.verified_host.load(Ordering::Acquire)
        {
            return Err(E::PermissionDenied);
        }
        Ok(())
    }
    fn take_epoch_stage_charge(
        &self,
        family: prisena_format_plugin_host::NativeEpochStageFamily,
    ) -> Result<bytes::native_funding::Charge, E> {
        let identity = self.identity.bound.ok_or(E::FailedPrecondition)?;
        self.check_epoch(identity)?;
        self.identity.stages[family as usize]
            .take()
            .ok_or(E::Conflict)
    }
    fn prepare_raw_channel_source(
        &self,
    ) -> Result<prisena_format_plugin_host::NativeJobEventScopePair, E> {
        let identity = self.identity.bound.ok_or(E::FailedPrecondition)?;
        self.check_epoch(identity)?;
        self.identity.raw.take().ok_or(E::Conflict)?.activate()
    }
    fn prepare_host_runtime_seed(
        &self,
        handle: &tokio::runtime::Handle,
    ) -> Result<Box<dyn prisena_format_plugin_host::NativeHostRuntimeSeedOwner>, E> {
        let identity = self.identity.bound.ok_or(E::FailedPrecondition)?;
        self.check_epoch(identity)?;
        // Existing independent persistent SeedSource, NOT the Shared domain.
        unsafe {
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::prepare_connection_seed(handle)
        }
    }
}
struct EpochStageOwner {
    payment: ManuallyDrop<Option<PersistentReservation>>,
}
unsafe impl bytes::native_funding::AllocationOwner for EpochStageOwner {
    fn destroy(self: Box<Self>) {
        let mut owner = unbox(self);
        if std::thread::panicking() {
            if let Some(p) = owner.payment.as_ref() {
                p.abandon()
            }
            return;
        }
        if let Some(mut p) = unsafe { ManuallyDrop::take(&mut owner.payment) } {
            p.retired_after_owned_drop();
            drop(p)
        }
    }
}
fn prepare_epoch_stage_charge(
    family: prisena_format_plugin_host::NativeEpochStageFamily,
) -> Result<bytes::native_funding::Charge, E> {
    let (items, count) = prisena_format_plugin_host::native_epoch_stage_requested_layouts(family);
    let bytes = items[..count]
        .iter()
        .try_fold(Layout::new::<EpochStageOwner>().size(), |n, p| {
            n.checked_add(p.layout.size())
        })
        .ok_or(E::CapacityExceeded)?;
    let align = items[..count]
        .iter()
        .fold(Layout::new::<EpochStageOwner>().align(), |n, p| {
            n.max(p.layout.align())
        });
    let ipc = prisena_format_plugin_host::native_epoch_stage_ipc_bytes(family);
    // Fixed exact source family and its actual controller, before Box/source
    // construction. No stage token stores a Lease/Root/Job or current issuer.
    let payment = HdfsAggregate::global()
        .reserve_persistent_control_owned(
            Layout::from_size_align(bytes, align).map_err(|_| E::CapacityExceeded)?,
            ipc,
        )
        .map_err(map_error)?;
    Ok(unsafe {
        bytes::native_funding::Charge::from_prepaid_owner(Box::new(EpochStageOwner {
            payment: ManuallyDrop::new(Some(payment)),
        }))
    })
}
/// Actual new constructor/owner shapes for the common source artifact. These
/// are pure quantities, never an account, amount-selected payer or Source8.
pub(super) fn process_factory_source_layouts() -> Result<[Layout; 10], E> {
    let raw = raw_process::source_layouts()?;
    Ok([
        Layout::new::<WorkerLease<StartupIdentity>>(),
        Layout::new::<EpochStageOwner>(),
        Layout::new::<ProcessPreparationOwner>(),
        Layout::new::<super::connection_control_base::PrepaidHostConnectionControlPayer>(),
        raw[0],
        raw[1],
        raw[2],
        raw[3],
        raw[4],
        raw[5],
    ])
}

#[cfg(test)]
mod process_source_tests {
    use super::*;
    use prisena_format_plugin_host::NativeWorkerProcessSourceFactory;
    #[test]
    fn actual_process_backend_selection_and_direct_refusal_precede_original_claims() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        match tokio::native_current_funding::native_parker_requested_layouts() {
            Ok(_) => {
                assert!(PROCESS_FACTORY.selects("parquet"));
                println!(
                    "PROCESS_SOURCE_SUPPORTED_SELECTION_VERIFIED existing_std_raw_positives_required"
                );
            }
            Err(bytes::native_funding::Error::ScopeMismatch) => {
                let aggregate = HdfsAggregate::global();
                let before = aggregate.snapshot();
                assert!(!before.accounting_fault);
                #[cfg(not(feature = "storage-browser-measurements"))]
                let allocations = crate::retained_ingress_allocator::allocations();
                assert!(!PROCESS_FACTORY.selects("parquet"));
                let result = PROCESS_FACTORY.prepare(
                    prisena_format_plugin_host::NativeWorkerProcessSourceContext {
                        plugin_id: "parquet",
                        provider_id: "prisena.default-worker",
                        process_epoch: "worker-epoch",
                        launch_nonce: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        connection_epoch: 1,
                    },
                );
                #[cfg(not(feature = "storage-browser-measurements"))]
                let after_allocations = crate::retained_ingress_allocator::allocations();
                assert!(matches!(result, Err(E::CapacityExceeded)));
                #[cfg(not(feature = "storage-browser-measurements"))]
                assert_eq!(after_allocations, allocations);
                let after = aggregate.snapshot();
                assert_eq!(after.live, before.live);
                assert_eq!(after.peak, before.peak);
                assert_eq!(after.spent, before.spent);
                assert_eq!(after.accounting_fault, before.accounting_fault);
                println!(
                    "PROCESS_SOURCE_UNSUPPORTED_REFUSAL_VERIFIED selected=false allocations=0 originalClaims=0 newTasks=0"
                );
            }
            Err(error) => panic!("unexpected actual native Parker source error: {error:?}"),
        }
    }
    #[test]
    fn before_spawn_watch_quota_refusal_returns_unused_host_before_lease_constructor() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if tokio::native_current_funding::native_parker_requested_layouts().is_err() {
            return;
        }
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let host = prisena_format_plugin_host::WorkerConnection::host_native_base_layout::<
            HostConnectionControlLoan,
        >()
        .unwrap();
        let watch =
            prisena_format_plugin_host::WorkerConnection::job_changes_watch_source_layout::<
                HostConnectionControlLoan,
            >()
            .unwrap();
        let ceiling = usize::try_from(
            prisena_format_plugin_contract::connection_control_base::HOST_AGGREGATE_CEILING,
        )
        .unwrap();
        let mut fill = aggregate
            .reserve_persistent_owned(
                Layout::from_size_align(
                    ceiling - baseline.bytes - host.size() - watch.size() + 1,
                    1,
                )
                .unwrap(),
            )
            .unwrap();
        let filled = aggregate.snapshot().live;
        #[cfg(not(feature = "storage-browser-measurements"))]
        let allocations = crate::retained_ingress_allocator::allocations();
        let result = PROCESS_FACTORY.prepare(
            prisena_format_plugin_host::NativeWorkerProcessSourceContext {
                plugin_id: "parquet",
                provider_id: "prisena.default-worker",
                process_epoch: "worker-epoch",
                launch_nonce: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                connection_epoch: 1,
            },
        );
        assert!(matches!(result, Err(E::CapacityExceeded)));
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations,
            "no lease/Grant/Watch native constructor after second prefix refusal"
        );
        assert_eq!(aggregate.snapshot().live, filled);
        assert!(!aggregate.snapshot().accounting_fault);
        fill.retired_after_owned_drop();
        drop(fill);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    #[test]
    fn unselected_process_source_refuses_before_any_claim_or_owner_constructor() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let result = PROCESS_FACTORY.prepare(
            prisena_format_plugin_host::NativeWorkerProcessSourceContext {
                plugin_id: "not-a-selected-process-source",
                provider_id: "prisena.default-worker",
                process_epoch: "worker-epoch",
                launch_nonce: &"a".repeat(64),
                connection_epoch: 1,
            },
        );
        assert!(result.is_err());
        assert_eq!(aggregate.snapshot().live, baseline);
    }
}
