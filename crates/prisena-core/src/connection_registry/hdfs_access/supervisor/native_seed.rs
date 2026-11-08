//! Fixed actual runtime-seed and SAME four-slot blocking-pool persistent source. No per-Job bank, Runtime/Task
//! backedge, new aggregate or allowance is introduced. ScopeRef never escapes
//! this private caller except paired with this exact source's real ChargeOwner.
use super::super::HdfsAccessFailure;
use crate::hdfs_account::{HdfsAggregate, PersistentReservation};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    ScopeRef, SourceAllocationRequest, SourceOperation,
};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{Arc, OnceLock},
};
use tokio::runtime::Handle;

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
use crate::hdfs_account::{NativeReaderTestChannelAdoptionPayer, NativeReaderTestLoan};
enum Source {
    BlockingPool {
        aggregate: &'static HdfsAggregate,
        runtime: OnceLock<tokio::runtime::Id>,
    },
    Seed {
        aggregate: &'static HdfsAggregate,
        runtime: tokio::runtime::Id,
    },
    #[cfg(all(
        feature = "host-test-support",
        feature = "hdfs-reader-test-barriers",
        target_os = "macos"
    ))]
    Parker {
        payer: NativeReaderTestChannelAdoptionPayer,
    },
}
enum Loan {
    Persistent(Option<PersistentReservation>),
    #[cfg(all(
        feature = "host-test-support",
        feature = "hdfs-reader-test-barriers",
        target_os = "macos"
    ))]
    Parker(Option<NativeReaderTestLoan>),
}
impl Loan {
    fn poison(&self) {
        match self {
            Self::Persistent(Some(payment)) => payment.abandon(),
            #[cfg(all(
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos"
            ))]
            Self::Parker(Some(payment)) => payment.poison_original(),
            _ => {}
        }
    }
    fn release(mut self) {
        match &mut self {
            Self::Persistent(payment) => {
                #[cfg(all(
                    test,
                    feature = "host-test-support",
                    feature = "hdfs-reader-test-barriers",
                    target_os = "macos",
                    not(feature = "storage-browser-measurements")
                ))]
                tests::before_seed_credit();
                if let Some(mut payment) = payment.take() {
                    payment.retired_after_owned_drop();
                    drop(payment);
                }
            }
            #[cfg(all(
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos"
            ))]
            Self::Parker(payment) => drop(payment.take()),
        }
    }
}
impl Source {
    fn reserve(&self, layout: Layout) -> Result<Loan, Error> {
        match self {
            Self::Seed { aggregate, .. } | Self::BlockingPool { aggregate, .. } => aggregate
                .reserve_persistent_owned(layout)
                .map(|payment| Loan::Persistent(Some(payment)))
                .map_err(|_| Error::Refused),
            #[cfg(all(
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos"
            ))]
            Self::Parker { payer } => payer
                .reserve_live(layout, 0)
                .map(|payment| Loan::Parker(Some(payment)))
                .map_err(|_| Error::Refused),
        }
    }
    fn matches(&self, source: SourceAllocationRequest<'_>) -> Result<bool, Error> {
        match self {
            Self::BlockingPool { .. } => {
                if source.request().ipc != IpcCharge::Control {
                    return Ok(false);
                }
                // Closed actual Host configuration, never a caller cap/layout.
                // This source pays no Runner F/Task or unrelated operation.
                let quote = tokio::native_current_funding::native_blocking_pool_source_layouts(
                    crate::connection_registry::hdfs_access::reader_runner::RUNNER_SLOTS,
                )?;
                let actual = source.request().actual;
                Ok(match source.operation() {
                    SourceOperation::TokioBlockingPool => {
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
                    SourceOperation::TokioBlockingWorker => same(actual, &quote.worker),
                    SourceOperation::TokioOneshot => same(actual, &[quote.shutdown_channel]),
                    SourceOperation::TokioNativeParker => same(
                        actual,
                        &tokio::native_current_funding::native_parker_requested_layouts()?,
                    ),
                    SourceOperation::TokioRuntimeSeed => same(
                        actual,
                        &tokio::native_current_funding::native_runtime_seed_requested_layouts()?,
                    ),
                    _ => false,
                })
            }
            Self::Seed { .. } if source.operation() == SourceOperation::TokioRuntimeSeed => {
                let expected =
                    tokio::native_current_funding::native_runtime_seed_requested_layouts()?;
                Ok(source.request().ipc == IpcCharge::Control
                    && same(source.request().actual, &expected))
            }
            #[cfg(all(
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos"
            ))]
            Self::Parker { .. } if source.operation() == SourceOperation::TokioNativeParker => {
                let expected = tokio::native_current_funding::native_parker_requested_layouts()?;
                // This finite component fixture accepts only the fixed small
                // Future family. Optional generic F Box is not source proof.
                Ok(source.request().ipc == IpcCharge::Control
                    && same(source.request().actual, &expected))
            }
            _ => Ok(false),
        }
    }
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(actual, expected)| {
            actual.role == expected.role && actual.layout == expected.layout
        })
}
fn scope_arc_layout() -> Result<Layout, HdfsAccessFailure> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<State>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| HdfsAccessFailure::Funding)
}
fn source_charge_layout(actual: &[RequestedLayout]) -> Result<Layout, Error> {
    let mut bytes = Layout::new::<ChargeOwner>().size();
    let mut align = Layout::new::<ChargeOwner>().align();
    for requested in actual {
        bytes = bytes
            .checked_add(requested.layout.size())
            .ok_or(Error::Capacity)?;
        align = align.max(requested.layout.align());
    }
    Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)
}
/// Test-only source quote of the exact LIVE claims after the closed Builder
/// drops and before the Runner registry is constructed. Same constructors and
/// charge-owner layout helper as production; no warmup or derived price table.
#[cfg(test)]
pub(super) fn blocking_pool_live_before_registry_bytes() -> Result<usize, HdfsAccessFailure> {
    let quote = tokio::native_current_funding::native_blocking_pool_source_layouts(
        crate::connection_registry::hdfs_access::reader_runner::RUNNER_SLOTS,
    )
    .map_err(|_| HdfsAccessFailure::Funding)?;
    let mut total = scope_arc_layout()?.size();
    let mut add = |actual: &[RequestedLayout]| -> Result<(), HdfsAccessFailure> {
        total = total
            .checked_add(
                source_charge_layout(actual)
                    .map_err(|_| HdfsAccessFailure::Funding)?
                    .size(),
            )
            .ok_or(HdfsAccessFailure::Funding)?;
        Ok(())
    };
    add(&quote.inner)?;
    add(&[quote.fifo])?;
    add(&[quote.registry])?;
    add(&[
        quote.shutdown_sender,
        quote.shutdown_working[0],
        quote.shutdown_working[1],
    ])?;
    add(
        &tokio::native_current_funding::native_parker_requested_layouts()
            .map_err(|_| HdfsAccessFailure::Funding)?,
    )?;
    add(&[quote.shutdown_channel])?;
    let seed = tokio::native_current_funding::native_runtime_seed_requested_layouts()
        .map_err(|_| HdfsAccessFailure::Funding)?;
    // The actual Builder's parent seed has already physically retired. The
    // two SAME current-thread Handle/Config child seed invoices remain live.
    add(&seed)?;
    add(&seed)?;
    Ok(total)
}

struct State {
    source: Source,
    construction: ManuallyDrop<Option<Loan>>,
}
impl State {
    fn poison(&self) {
        if let Some(loan) = self.construction.as_ref() {
            loan.poison();
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        // An unpaired erased Arc last-drop is never a physical-free receipt.
        // The exact closed source protocol must finalize through release_arc.
        if self.construction.is_some() {
            self.poison();
        }
    }
}
fn release_arc(owner: Arc<State>) {
    if std::thread::panicking() {
        owner.poison();
    }
    let Some(mut state) = Arc::into_inner(owner) else {
        return;
    };
    // Real Arc shell is physically free now; no Weak/raw strong owner exists.
    let construction = unsafe { ManuallyDrop::take(&mut state.construction) };
    state.construction = ManuallyDrop::new(None);
    drop(state);
    if let Some(payment) = construction {
        if std::thread::panicking() {
            payment.poison();
            std::mem::forget(payment);
        } else {
            payment.release();
        }
    }
}
struct ChargeOwner {
    state: Option<Arc<State>>,
    payment: ManuallyDrop<Option<Loan>>,
}
impl Drop for ChargeOwner {
    fn drop(&mut self) {
        if self.payment.is_some() {
            if let Some(state) = &self.state {
                state.poison();
            }
            if let Some(payment) = self.payment.as_ref() {
                payment.poison();
            }
        }
    }
}
#[inline(never)]
fn take_owner(slot: &mut Option<Box<ChargeOwner>>) -> ChargeOwner {
    *slot.take().expect("one actual runtime source charge owner")
}
// SAFETY: actual owner Box was included in the SAME selected source reserve.
// Its consuming outline frees the Box; Tokio drops its erased ScopeRef FIRST,
// so this private typed owner can be the last actual State Arc finalizer.
unsafe impl AllocationOwner for ChargeOwner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            if let Some(state) = &self.state {
                state.poison();
            }
            if let Some(payment) = self.payment.as_ref() {
                payment.poison();
            }
            std::mem::forget(self);
            return;
        }
        #[cfg(all(
            test,
            feature = "host-test-support",
            feature = "hdfs-reader-test-barriers",
            target_os = "macos",
            not(feature = "storage-browser-measurements")
        ))]
        let actual_owner = &*self as *const ChargeOwner as usize;
        let mut slot = Some(self);
        let mut owner = take_owner(&mut slot);
        if let Some(state) = owner.state.take() {
            release_arc(state);
        }
        let payment = unsafe { ManuallyDrop::take(&mut owner.payment) };
        owner.payment = ManuallyDrop::new(None);
        drop(owner);
        if let Some(payment) = payment {
            #[cfg(all(
                test,
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos",
                not(feature = "storage-browser-measurements")
            ))]
            tests::before_actual_seed_owner_credit(actual_owner);
            payment.release();
        }
    }
}
// SAFETY: exact source constructors below alone expose this State, with one
// real construction reserve before Arc creation. Only pinned seed/Parker code
// receives ScopeRef; all such persistent aliases are paired with ChargeOwner.
unsafe impl AllocationScope for State {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.poison();
        Ok(())
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if !self.source.matches(source)? {
            return Err(Error::ScopeMismatch);
        }
        let layout = source_charge_layout(source.request().actual)?;
        let payment = self.source.reserve(layout)?;
        let owner = Box::new(ChargeOwner {
            state: Some(self),
            payment: ManuallyDrop::new(Some(payment)),
        });
        #[cfg(all(
            test,
            feature = "host-test-support",
            feature = "hdfs-reader-test-barriers",
            target_os = "macos",
            not(feature = "storage-browser-measurements")
        ))]
        tests::record_charge(&owner);
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
pub(super) struct SeedSource(Option<Arc<State>>);
impl SeedSource {
    fn new(source: Source) -> Result<Self, HdfsAccessFailure> {
        let arc = scope_arc_layout()?;
        let construction = source
            .reserve(arc)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let state = Arc::new(State {
            source,
            construction: ManuallyDrop::new(Some(construction)),
        });
        #[cfg(all(
            test,
            feature = "host-test-support",
            feature = "hdfs-reader-test-barriers",
            target_os = "macos",
            not(feature = "storage-browser-measurements")
        ))]
        tests::record_scope(&state);
        Ok(Self(Some(state)))
    }
    pub(super) fn scope(&self) -> ScopeRef {
        // SAFETY: actual construction above precedes Arc allocation, private
        // caller lifetime prevents a failed-reserve temporary from escaping.
        unsafe {
            ScopeRef::from_prepaid_scope(
                Arc::clone(self.0.as_ref().expect("seed source")) as Arc<dyn AllocationScope>
            )
        }
    }
    /// Actual fixed Host pool source is established BEFORE Builder construction.
    /// Every concrete pool/worker/seed/Parker invoice borrows this SAME original
    /// persistent aggregate; no Job, first Open or warm worker pays for it.
    pub(super) fn prepare_blocking_pool() -> Result<Self, HdfsAccessFailure> {
        tokio::native_current_funding::native_blocking_pool_source_layouts(
            crate::connection_registry::hdfs_access::reader_runner::RUNNER_SLOTS,
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
        Self::new(Source::BlockingPool {
            aggregate: HdfsAggregate::global(),
            runtime: OnceLock::new(),
        })
    }
    pub(super) fn bind_blocking_pool(&self, handle: &Handle) -> Result<(), HdfsAccessFailure> {
        let Some(Source::BlockingPool { runtime, .. }) = self.0.as_ref().map(|state| &state.source)
        else {
            return Err(HdfsAccessFailure::Authority);
        };
        runtime
            .set(handle.id())
            .map_err(|_| HdfsAccessFailure::Authority)
    }
    pub(super) unsafe fn prepare(handle: &Handle) -> Result<Self, HdfsAccessFailure> {
        let owner = Self::new(Source::Seed {
            aggregate: HdfsAggregate::global(),
            runtime: handle.id(),
        })?;
        {
            let _ended_seed_proof_borrow = owner.proof(handle)?;
        }
        Ok(owner)
    }
    pub(super) fn proof<'a>(
        &self,
        handle: &'a Handle,
    ) -> Result<tokio::native_current_funding::NativeRuntimeSeedProof<'a>, HdfsAccessFailure> {
        let same_runtime = match self.0.as_ref().map(|state| &state.source) {
            Some(Source::Seed { runtime, .. }) => *runtime == handle.id(),
            Some(Source::BlockingPool { runtime, .. }) => runtime.get() == Some(&handle.id()),
            _ => false,
        };
        if !same_runtime {
            return Err(HdfsAccessFailure::Authority);
        }
        let scope = self.scope();
        // SAFETY: the private same-runtime source constructor names only the
        // real fixed persistent aggregate. Complete source qualification is an
        // independent precondition of the outer runtime's unsafe entry.
        let proof = unsafe { handle.adopt_native_runtime_seed(&scope) }
            .map_err(|_| HdfsAccessFailure::Funding)?;
        drop(scope); // no unpaired erased alias leaves this private call
        Ok(proof)
    }
}
impl Drop for SeedSource {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            release_arc(owner);
        }
    }
}
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub(super) unsafe fn block_on_component<F: std::future::Future>(
    handle: &Handle,
    seed: &tokio::native_current_funding::NativeRuntimeSeedProof<'_>,
    payer: &NativeReaderTestChannelAdoptionPayer,
    future: F,
) -> Result<F::Output, HdfsAccessFailure> {
    let payer = payer
        .retain_for_fixed_metadata_construction()
        .map_err(|_| HdfsAccessFailure::Funding)?;
    let owner = SeedSource::new(Source::Parker { payer })?;
    let scope = owner.scope();
    let result = unsafe { handle.block_on_native(future, &scope, seed) }
        .map_err(|_| HdfsAccessFailure::Funding);
    drop(scope);
    drop(owner);
    result
}

#[cfg(all(
    test,
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos",
    not(feature = "storage-browser-measurements")
))]
mod tests {
    use super::*;
    use crate::{
        hdfs_account::NativeMetadataFinancialFixture,
        retained_ingress_allocator::{self as system, minimum_backend as backend},
    };
    use std::{
        cell::Cell,
        future::poll_fn,
        task::{Poll, Waker},
    };
    std::thread_local! {
        static SCOPE:Cell<Option<(usize,Layout)>>=const{Cell::new(None)};
        static CHARGE:Cell<Option<(usize,Layout)>>=const{Cell::new(None)};
        static CREDIT:Cell<usize>=const{Cell::new(0)};
        static EPOCH:Cell<usize>=const{Cell::new(0)};
        static SEED_TRACE:Cell<bool>=const{Cell::new(false)};
        static SEED_BACKEND_CREDIT_OWNER:Cell<usize>=const{Cell::new(0)};
        static HOST_ENVELOPE_TRACE:Cell<bool>=const{Cell::new(false)};
        static HOST_ENVELOPE_CREDIT:Cell<usize>=const{Cell::new(0)};
    }
    pub(super) fn record_scope(state: &Arc<State>) {
        let (arc, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .unwrap();
        SCOPE.with(|slot| {
            slot.set(Some((
                (Arc::as_ptr(state) as usize).checked_sub(offset).unwrap(),
                arc.pad_to_align(),
            )))
        });
    }
    pub(super) fn record_charge(owner: &ChargeOwner) {
        CHARGE.with(|slot| {
            slot.set(Some((
                owner as *const ChargeOwner as usize,
                Layout::new::<ChargeOwner>(),
            )))
        });
    }
    fn before_task_credit() {
        assert!(
            system::watched_allocation_freed(),
            "actual Parker Arc, source Arc and source ChargeOwner Box System.free BEFORE sameTask loan credit"
        );
        before_backend_credit();
    }
    fn before_backend_credit() {
        let first = CREDIT.with(|count| {
            let n = count.get();
            count.set(n + 1);
            n == 0
        });
        if first {
            backend::before_controller_return(EPOCH.with(Cell::get));
        }
    }
    pub(super) fn before_host_seed_envelope_credit() {
        if HOST_ENVELOPE_TRACE.with(Cell::get) {
            assert!(
                system::watched_allocation_freed(),
                "actual HostSeedOwner Box Systemfree BEFORE envelope persistent credit"
            );
            HOST_ENVELOPE_CREDIT.with(|n| n.set(n.get() + 1));
        }
    }
    pub(super) fn before_actual_seed_owner_credit(actual_owner: usize) {
        if SEED_BACKEND_CREDIT_OWNER.with(Cell::get) == actual_owner {
            assert_ne!(actual_owner, 0);
            SEED_BACKEND_CREDIT_OWNER.with(|slot| slot.set(0));
            // Called by the genuine paired ChargeOwner AFTER its Box free and
            // immediately BEFORE its original PersistentReservation release.
            // Only the captured real seed invoice's charge address selects it;
            // other pool/seed/Parker credits cannot satisfy this oracle.
            backend::before_controller_return(EPOCH.with(Cell::get));
        }
    }
    pub(super) fn before_seed_credit() {
        if !SEED_TRACE.with(Cell::get) {
            return;
        }
        assert!(
            system::watched_allocation_freed(),
            "actual persistent source Arc and ChargeOwner Box free before persistent credit"
        );
        before_backend_credit();
    }
    struct TaskObserver;
    impl Drop for TaskObserver {
        fn drop(&mut self) {
            NativeMetadataFinancialFixture::set_credit_observer(None);
        }
    }
    static POOL_CTORS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe extern "C" fn observe_pool_ctor(tag: u32, _: usize, _: usize, _: usize, _: usize) {
        if [20, 22, 30].contains(&tag) {
            POOL_CTORS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
    #[test]
    fn actual_host_cold_pool_same_original_late_handle_and_preconstructor_zero() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_host_cold_pool_same_original_late_handle_and_preconstructor_zero"
            );
            return;
        }
        const FLAG: &str = "PRISENA_HOST_COLD_POOL_FINANCIAL_CASE";
        let Ok(case) = std::env::var(FLAG) else {
            let name = concat!(
                module_path!(),
                "::actual_host_cold_pool_same_original_late_handle_and_preconstructor_zero"
            );
            let name = name.split_once("::").unwrap().1;
            for case in ["normal", "zero"] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", name, "--nocapture", "--test-threads=1"])
                    .env(FLAG, case)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "actual Host cold {case}: {} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(
                    String::from_utf8_lossy(&output.stdout)
                        .contains("HOST_COLD_POOL_FINANCIAL_VERIFIED"),
                    "no silent child/filter success"
                );
            }
            return;
        };
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        if case == "zero" {
            // Real pressure on the original fixed aggregate. No replacement
            // bank, allowance, Scope, pool, queue or worker is constructed.
            let bytes = (256 * 1024 * 1024usize)
                .checked_sub(baseline.bytes)
                .unwrap();
            let mut pressure = aggregate
                .reserve_persistent_owned(Layout::from_size_align(bytes, 1).unwrap())
                .unwrap();
            let paid = aggregate.snapshot().live;
            POOL_CTORS.store(0, std::sync::atomic::Ordering::Release);
            unsafe {
                tokio::native_current_funding::set_native_blocking_source_observer(Some(
                    observe_pool_ctor,
                ))
            };
            let before = system::allocations();
            assert!(super::super::HdfsHostRuntime::test_new_prepaid_native_component().is_err());
            assert_eq!(
                system::allocations(),
                before,
                "zero original capacity refuses before actual Source/Builder/pool/FIFO/worker constructors"
            );
            assert_eq!(POOL_CTORS.load(std::sync::atomic::Ordering::Acquire), 0);
            assert_eq!(aggregate.snapshot().live, paid);
            unsafe { tokio::native_current_funding::set_native_blocking_source_observer(None) };
            pressure.retired_after_owned_drop();
            drop(pressure); // unused source pressure; no actual backing existed
            assert_eq!(aggregate.snapshot().live, baseline);
        } else {
            assert_eq!(case, "normal");
            let mut runtime =
                super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
            assert!(
                runtime.native_seed_proof().is_err(),
                "paying a cold source does not enable the explicit native seed entry"
            );
            let original = aggregate.snapshot().live;
            unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
            {
                let _ended_seed_proof = runtime.native_seed_proof().unwrap();
            }
            assert_eq!(
                aggregate.snapshot().live,
                original,
                "native seed enable reuses SAME cold source, no second import/reserve"
            );
            let late = runtime.handle().clone();
            let pool = late.native_blocking_pool_observation().unwrap();
            assert_eq!(
                pool.thread_cap,
                crate::connection_registry::hdfs_access::reader_runner::RUNNER_SLOTS
            );
            assert_eq!(pool.queue_capacity, 64);
            assert_eq!(pool.queue_len, 0);
            assert_eq!(
                pool.threads, 0,
                "actual SAME selected pool remains genuinely cold"
            );
            let source = SCOPE.with(Cell::get).unwrap();
            let charge = CHARGE.with(Cell::get).unwrap();
            system::watch_all(&[
                (pool.inner_address, pool.inner_layout),
                pool.fifo,
                source,
                charge,
            ]);
            let paid = aggregate.snapshot().live;
            assert!(paid.bytes > baseline.bytes);
            assert_eq!(paid.tasks, baseline.tasks);
            assert_eq!(paid.queued_operations, baseline.queued_operations);
            drop(runtime); // actual closed registry shutdown, real Runtime Drop
            assert!(
                !system::watched_allocation_freed(),
                "late actual Handle preserves actual pool/source backing and original debt"
            );
            assert!(aggregate.snapshot().live.bytes > baseline.bytes);
            drop(late); // actual last Handle, not EOF/count/Ready or a receipt
            assert!(
                system::watched_allocation_freed(),
                "actual Inner Arc, FIFO, Scope Arc and ChargeOwner Box all System-freed"
            );
            assert_eq!(aggregate.snapshot().live, baseline);
            system::clear();
        }
        assert!(!aggregate.snapshot().accounting_fault);
        println!("HOST_COLD_POOL_FINANCIAL_VERIFIED case={case}");
    }
    #[test]
    fn actual_partial_cold_builder_seed_refusal_in_async_context_retires_without_workers() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_partial_cold_builder_seed_refusal_in_async_context_retires_without_workers"
            );
            return;
        }
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let outer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        // This exact old post-Builder live amount is genuinely insufficient
        // at the third seed's constructor peak. The production path must return
        // Funding safely even inside async entry, not just hide this boundary
        // by increasing a fixture's headroom.
        let available = super::super::HdfsHostRuntime::test_cold_live_before_registry_bytes();
        let bytes = (256 * 1024 * 1024usize)
            .checked_sub(baseline.bytes)
            .and_then(|n| n.checked_sub(available))
            .unwrap();
        let mut pressure = aggregate
            .reserve_persistent_owned(Layout::from_size_align(bytes, 1).unwrap())
            .unwrap();
        let original_pressure = aggregate.snapshot().live;
        POOL_CTORS.store(0, std::sync::atomic::Ordering::Release);
        unsafe {
            tokio::native_current_funding::set_native_blocking_source_observer(Some(
                observe_pool_ctor,
            ))
        };
        let refused = outer.block_on(async {
            matches!(
                super::super::HdfsHostRuntime::test_new_prepaid_native_component(),
                Err(HdfsAccessFailure::Funding)
            )
        });
        unsafe { tokio::native_current_funding::set_native_blocking_source_observer(None) };
        let constructors = POOL_CTORS.load(std::sync::atomic::Ordering::Acquire);
        let after_constructor = aggregate.snapshot();
        pressure.retired_after_owned_drop();
        drop(pressure); // unused test pressure owns no backing; production debt is untouched
        let after_pressure = aggregate.snapshot();
        assert!(refused);
        assert_eq!(
            constructors, 2,
            "real FIFO and registry were constructed; no Worker packet was created"
        );
        assert_eq!(
            after_constructor.live, original_pressure,
            "unpublished never-launched partial pool really retires before its original claims return"
        );
        assert!(!after_constructor.accounting_fault);
        assert_eq!(after_pressure.live, baseline);
        assert!(!after_pressure.accounting_fault);
        drop(outer);
    }

    #[test]
    fn actual_host_seed_bridge_same_multi2_foreign_refusal_outer_system_free_and_late_handle() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let baseline = HdfsAggregate::global().snapshot().live;
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        let task_before = fixture.snapshot().live;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let foreign = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Actual typed bridge called by QualifiedRaw EventKeeper. This test is
        // genuine persistent financial/physical coverage, not cold-runtime or
        // Source8/native workflow qualification of this ordinary-built fixture.
        let epoch = backend::begin();
        EPOCH.with(|v| v.set(epoch));
        let owner = backend::capture(|| unsafe {
            super::super::HdfsHostRuntime::prepare_connection_seed(runtime.handle())
        })
        .unwrap();
        assert!(owner.proof(runtime.handle()).is_ok());
        assert_eq!(
            owner.proof(foreign.handle()).err().unwrap(),
            prisena_format_plugin_host::WorkerConnectionError::PermissionDenied
        );
        assert_eq!(
            fixture.snapshot().live,
            task_before,
            "same Task original never buys RuntimeSeed"
        );
        let late = runtime.handle().clone();
        let scope = SCOPE.with(Cell::get).unwrap();
        let charge = CHARGE.with(Cell::get).unwrap();
        let address = (&*owner as *const dyn prisena_format_plugin_host::NativeHostRuntimeSeedOwner
            as *const ()) as usize;
        system::watch_all(&[(address, Layout::new::<HostSeedOwner>())]);
        HOST_ENVELOPE_CREDIT.with(|n| n.set(0));
        HOST_ENVELOPE_TRACE.with(|b| b.set(true));
        owner.destroy();
        HOST_ENVELOPE_TRACE.with(|b| b.set(false));
        assert_eq!(HOST_ENVELOPE_CREDIT.with(Cell::get), 1);
        assert!(system::watched_allocation_freed());
        system::clear();
        system::watch_all(&[scope, charge]);
        drop(runtime);
        drop(foreign);
        assert!(
            !system::watched_allocation_freed(),
            "late actual Handle retains invoice/source after outside HostSeedOwner physical free"
        );
        assert_eq!(
            fixture.snapshot().live,
            task_before,
            "Raw/Parker task budgets not charged for seed"
        );
        CREDIT.with(|n| n.set(0));
        SEED_TRACE.with(|b| b.set(true));
        drop(late);
        SEED_TRACE.with(|b| b.set(false));
        assert_eq!(
            CREDIT.with(Cell::get),
            2,
            "construction and actualseed backend credits after physical final aliases"
        );
        assert!(system::watched_allocation_freed());
        let actual = backend::end(epoch);
        assert_eq!(
            actual.0, 4,
            "full typed bridge captures actual SourceScope Arc + ChargeOwner Box + SeedInvoice Box + HostSeedOwner Box"
        );
        assert!(actual.1 > 0);
        system::clear();
        drop(fixture);
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    #[test]
    fn actual_same_runtime_two_native_calls_late_waker_backend_systemfree_and_job_zero() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_same_runtime_two_native_calls_late_waker_backend_systemfree_and_job_zero"
            );
            return;
        }
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let mut runtime =
            super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        assert_eq!(
            runtime.block_on(async { 11 }).unwrap(),
            11,
            "ordinary API remains ordinary"
        );
        // Financial component only: source/cold-runtime qualification remains
        // closed, independently of this genuine persistent payer proof.
        unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
        let aggregate_before_job = HdfsAggregate::global().snapshot().live;
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        let before = fixture.snapshot().live;
        let (send, receive) = std::sync::mpsc::sync_channel::<Waker>(1);
        let waking = std::thread::spawn(move || {
            let waker = receive
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                let actual =
                    tokio::native_current_funding::native_parker_waker_observation(&waker).unwrap();
                if actual.parked {
                    break;
                }
                assert!(
                    std::time::Instant::now() < until,
                    "actual source Parker never parked"
                );
                std::thread::yield_now();
            }
            waker.wake();
        });
        let mut kept = None;
        let mut first = true;
        let mut span = None;
        fixture
            .with_constructor_finance(|payer| {
                assert_eq!(
                    unsafe {
                        runtime.block_on_native_financial_component(payer, std::future::ready(19))
                    }
                    .unwrap(),
                    19
                );
                assert_eq!(
                    fixture.snapshot().live,
                    before,
                    "first invocation cannot charge seed to the Job"
                );
                let future = poll_fn(|cx| {
                    if first {
                        first = false;
                        let observed =
                            tokio::native_current_funding::native_parker_waker_observation(
                                cx.waker(),
                            )
                            .unwrap();
                        assert!(!observed.parked);
                        assert!(
                            tokio::native_current_funding::native_parker_waker_observation(
                                Waker::noop()
                            )
                            .is_none()
                        );
                        system::watch_all(&[
                            SCOPE.with(Cell::get).unwrap(),
                            CHARGE.with(Cell::get).unwrap(),
                            (observed.allocation_address, observed.allocation_layout),
                        ]);
                        kept = Some(cx.waker().clone());
                        send.send(cx.waker().clone()).unwrap();
                        let epoch = backend::begin();
                        EPOCH.with(|slot| slot.set(epoch));
                        span = Some(backend::begin_capture_span());
                        Poll::Pending
                    } else {
                        drop(span.take());
                        Poll::Ready(23)
                    }
                });
                assert_eq!(
                    unsafe { runtime.block_on_native_financial_component(payer, future) }.unwrap(),
                    23
                );
            })
            .unwrap();
        waking.join().unwrap();
        assert!(
            fixture.snapshot().live.bytes > before.bytes,
            "same real original follows escaped Waker beyond finance close"
        );
        assert!(!system::watched_allocation_freed());
        CREDIT.with(|slot| slot.set(0));
        NativeMetadataFinancialFixture::set_credit_observer(Some(before_task_credit));
        let _observer = TaskObserver;
        drop(kept.take());
        assert_eq!(
            CREDIT.with(Cell::get),
            2,
            "both actual scope-construction and backing loans return after their physical frees"
        );
        NativeMetadataFinancialFixture::set_credit_observer(None);
        let physical = backend::end(EPOCH.with(Cell::get));
        assert_eq!(
            physical,
            (2, 64 + 48),
            "actual selected mutex and condvar heaps, not a parked/counter proxy"
        );
        system::clear();
        assert_eq!(fixture.snapshot().live, before);
        drop(fixture);
        assert_eq!(
            HdfsAggregate::global().snapshot().live,
            aggregate_before_job,
            "Job original retires while SAME process runtime seed stays alive"
        );
        assert_eq!(runtime.block_on(async { 31 }).unwrap(), 31);
    }
    #[test]
    fn actual_persistent_seed_invoice_waits_for_true_late_runtime_handle_and_systemfree() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let baseline = HdfsAggregate::global().snapshot().live;
        // Ordinary-born seed bridge component only. The genuine cold Host path
        // is independently exercised above and cannot issue a second source.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = SeedSource::new(Source::Seed {
            aggregate: HdfsAggregate::global(),
            runtime: runtime.handle().id(),
        })
        .unwrap();
        let epoch = backend::begin();
        EPOCH.with(|slot| slot.set(epoch));
        let proof = backend::capture(|| owner.proof(runtime.handle())).unwrap();
        {
            let _ended_seed_proof = proof;
        }
        system::watch_all(&[
            SCOPE.with(Cell::get).unwrap(),
            CHARGE.with(Cell::get).unwrap(),
        ]);
        let late = runtime.handle().clone();
        drop(owner);
        drop(runtime);
        assert!(
            !system::watched_allocation_freed(),
            "actual late Handle retains generator/invoice/source, without a Job payer"
        );
        assert!(HdfsAggregate::global().snapshot().live.bytes > baseline.bytes);
        CREDIT.with(|slot| slot.set(0));
        SEED_TRACE.with(|slot| slot.set(true));
        drop(late);
        SEED_TRACE.with(|slot| slot.set(false));
        assert_eq!(CREDIT.with(Cell::get), 2);
        let actual = backend::end(epoch);
        assert_eq!(
            actual.0, 2,
            "exact source ChargeOwner and Tokio SeedInvoice constructor heaps"
        );
        assert!(actual.1 > 0);
        system::clear();
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    #[test]
    fn actual_stable_seed_sequence_four_entries_and_native_mutex_system_free() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_stable_seed_sequence_four_entries_and_native_mutex_system_free"
            );
            return;
        }
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let baseline = HdfsAggregate::global().snapshot().live;
        let mut runtime =
            super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        let source = SCOPE.with(Cell::get).unwrap();
        let charge = CHARGE.with(Cell::get).unwrap();
        let foreign = super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
        let proof = runtime.native_seed_proof().unwrap();
        let epoch = backend::begin();
        EPOCH.with(|slot| slot.set(epoch));
        // The actual first lock occurs AFTER this real persistent source paid
        // the selected native mutex. No ordinary warm lock or fake Scope.
        let initial =
            backend::capture(|| runtime.handle().native_runtime_seed_observation(&proof)).unwrap();
        let after_read = runtime
            .handle()
            .native_runtime_seed_observation(&proof)
            .unwrap();
        assert_eq!(
            initial.next_seed_pairs, after_read.next_seed_pairs,
            "peek must not advance the real generator"
        );
        system::watch_all(&[
            source,
            charge,
            (initial.invoice_address, initial.invoice_layout),
        ]);
        let allocations = system::allocations();
        assert!(
            foreign
                .handle()
                .native_runtime_seed_observation(&proof)
                .is_err()
        );
        assert_eq!(
            system::allocations(),
            allocations,
            "foreign proof cannot lock/construct another runtime's seed backend"
        );
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        let before = fixture.snapshot().live;
        fixture.with_constructor_finance(|payer|{
            for native in [false,true,true,false] {
                let expected=runtime.handle().native_runtime_seed_observation(&proof).unwrap().next_seed_pairs;
                let future=async {tokio::native_current_funding::current_runtime_rng_source_pair().expect("actual entered runtime RNG")};
                let actual=if native {
                    unsafe{runtime.block_on_native_financial_component(payer,future)}.unwrap()
                } else {runtime.handle().block_on(future)};
                assert_eq!(actual,expected[0],"ordinary/native entry uses the same real next_seed value");
                let next=runtime.handle().native_runtime_seed_observation(&proof).unwrap();
                assert_eq!(next.next_seed_pairs[0],expected[1],"each actual entry advances exactly one real seed, without algorithm replacement");
                assert_eq!(fixture.snapshot().live,before,"native caller cannot pay persistent seed from Job money");
            }
        }).unwrap();
        drop(fixture);
        {
            let _ended_seed_proof = proof;
        }
        drop(foreign);
        assert!(!system::watched_allocation_freed());
        SEED_BACKEND_CREDIT_OWNER.with(|slot| {
            assert_eq!(slot.replace(charge.0), 0);
        });
        // SAME cold source also owns pool/shutdown/child-seed invoices, so its
        // exact positive credits are not the old standalone bridge's two.
        // Independent allocator identities and final original baseline cover
        // this whole production owner; the ordinary-born bridge above retains
        // its separate before-credit source/owner System-free oracle.
        drop(runtime);
        assert_eq!(
            SEED_BACKEND_CREDIT_OWNER.with(Cell::get),
            0,
            "actual selected seed original credit edge was observed"
        );
        assert!(system::watched_allocation_freed());
        assert_eq!(
            backend::end(epoch),
            (1, 64),
            "same actual native seed mutex System.free precedes persistent original credit"
        );
        system::clear();
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }

    #[test]
    fn actual_closed_original_refuses_native_parker_before_any_constructor() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_closed_original_refuses_native_parker_before_any_constructor"
            );
            return;
        }
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let mut runtime =
            super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        fixture
            .with_constructor_finance(|payer| {
                fixture.close_admission();
                let before = system::allocations();
                let result = unsafe {
                    runtime.block_on_native_financial_component(payer, std::future::ready(7))
                };
                assert!(result.is_err());
                assert_eq!(
                    system::allocations(),
                    before,
                    "no source Arc, ChargeOwner, Parker Arc or backend ctor after original close"
                );
            })
            .unwrap();
        assert!(!fixture.snapshot().accounting_fault);
    }
    #[test]
    fn actual_original_quota_zero_refuses_native_parker_before_any_constructor() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_original_quota_zero_refuses_native_parker_before_any_constructor"
            );
            return;
        }
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let mut runtime =
            super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        fixture
            .with_constructor_finance(|payer| {
                // Saturate the UNCHANGED Core original OPERATION_LIMITS byte
                // ceiling with its own real permit; no backing or larger cap is
                // manufactured. This is not a FrozenReader Source qualification.
                let ceiling = 128 * 1024 * 1024;
                let payload = ceiling
                    - fixture.snapshot().live.bytes
                    - size_of::<crate::hdfs_account::Permit>();
                let held = payer
                    .reserve_live(Layout::from_size_align(payload, 1).unwrap(), 0)
                    .unwrap();
                assert_eq!(fixture.snapshot().live.bytes, ceiling);
                let before = system::allocations();
                let result = unsafe {
                    runtime.block_on_native_financial_component(payer, std::future::ready(17))
                };
                assert!(result.is_err());
                assert_eq!(
                    system::allocations(),
                    before,
                    "actual original quota refusal precedes source/Parker/backends constructors"
                );
                assert_eq!(fixture.snapshot().live.bytes, ceiling);
                drop(held);
            })
            .unwrap();
        assert!(!fixture.snapshot().accounting_fault);
    }

    #[test]
    fn actual_nonlast_panic_waker_poison_keeps_same_original_whole_debt_isolated() {
        // This is a verified unsupported-backend contract branch, not positive native evidence.
        let supported = {
            let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
        };
        if !supported {
            println!(
                "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_nonlast_panic_waker_poison_keeps_same_original_whole_debt_isolated"
            );
            return;
        }
        const FLAG: &str = "PRISENA_NATIVE_PARKER_FAULT_CHILD";
        if std::env::var_os(FLAG).is_none() {
            let name = concat!(
                module_path!(),
                "::actual_nonlast_panic_waker_poison_keeps_same_original_whole_debt_isolated"
            );
            let name = name.split_once("::").unwrap().1;
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name, "--nocapture", "--test-threads=1"])
                .env(FLAG, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stderr).contains("PARKER_FAULT_CHILD_EXECUTED")
            );
            return;
        }
        eprintln!("PARKER_FAULT_CHILD_EXECUTED");
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let mut runtime =
            super::super::HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
        unsafe { runtime.prepare_source_qualified_native_seed() }.unwrap();
        let fixture = NativeMetadataFinancialFixture::new().unwrap();
        let mut kept = None;
        fixture
            .with_constructor_finance(|payer| {
                unsafe {
                    runtime.block_on_native_financial_component(
                        payer,
                        poll_fn(|cx| {
                            kept = Some(cx.waker().clone());
                            Poll::Ready(())
                        }),
                    )
                }
                .unwrap();
            })
            .unwrap();
        let before = fixture.snapshot().live;
        let observed =
            tokio::native_current_funding::native_parker_waker_observation(kept.as_ref().unwrap())
                .unwrap();
        system::watch(observed.allocation_address, observed.allocation_layout);
        struct CloneDuringUnwind(std::task::Waker);
        impl Drop for CloneDuringUnwind {
            fn drop(&mut self) {
                assert!(std::thread::panicking());
                // Real native RawWaker clone enters Owner::into_raw while the
                // thread is already unwinding. Its transferred empty temporary
                // must not poison/expect(None); the still-owned clone below
                // must nevertheless fault this SAME original when it drops.
                drop(self.0.clone());
            }
        }
        let alias = kept.as_ref().unwrap().clone();
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _alias = CloneDuringUnwind(alias);
            panic!("actual escaped nonlast Waker panic");
        }));
        assert!(panic.is_err());
        assert!(fixture.snapshot().accounting_fault);
        assert_eq!(fixture.snapshot().live, before);
        assert!(
            !system::watched_allocation_freed(),
            "real retained Waker still owns Parker backing after the caught panic"
        );
        drop(kept.take());
        assert!(
            system::watched_allocation_freed(),
            "real last Waker physically frees Parker Arc while its faulted original debt remains"
        );
        system::clear();
        assert_eq!(
            fixture.snapshot().live,
            before,
            "normal final alias cannot refund an earlier owning panic"
        );
    }
}

// A fixed outside owner in the existing Host epoch Registry. No Runtime Arc
// or Job original is retained by this data-only persistent seed source.
struct HostSeedOwner {
    seed: Option<SeedSource>,
    envelope: ManuallyDrop<Option<PersistentReservation>>,
}
impl Drop for HostSeedOwner {
    fn drop(&mut self) {
        if let Some(seed) = self.seed.take() {
            if let Some(state) = &seed.0 {
                state.poison();
            }
            std::mem::forget(seed);
        }
        if let Some(payment) = self.envelope.as_ref() {
            payment.abandon();
        }
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_host_seed(owner: Box<HostSeedOwner>) -> HostSeedOwner {
    *owner
}
unsafe impl prisena_format_plugin_host::NativeHostRuntimeSeedOwner for HostSeedOwner {
    fn proof<'a>(
        &self,
        handle: &'a Handle,
    ) -> Result<
        tokio::native_current_funding::NativeRuntimeSeedProof<'a>,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        self.seed
            .as_ref()
            .ok_or(prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition)?
            .proof(handle)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::PermissionDenied)
    }
    fn poison(&self) {
        if let Some(seed) = &self.seed
            && let Some(state) = &seed.0
        {
            state.poison();
        }
        if let Some(payment) = self.envelope.as_ref() {
            payment.abandon();
        }
    }
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            <Self as prisena_format_plugin_host::NativeHostRuntimeSeedOwner>::poison(&self);
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox_host_seed(self);
        drop(owner.seed.take()); // paired runtime invoice still holds source.
        let envelope = unsafe { ManuallyDrop::take(&mut owner.envelope) };
        owner.envelope = ManuallyDrop::new(None);
        drop(owner);
        if let Some(mut payment) = envelope {
            #[cfg(all(
                test,
                feature = "host-test-support",
                feature = "hdfs-reader-test-barriers",
                target_os = "macos",
                not(feature = "storage-browser-measurements")
            ))]
            tests::before_host_seed_envelope_credit();
            payment.retired_after_owned_drop();
            drop(payment);
        }
    }
}
pub(super) unsafe fn prepare_host_connection(
    handle: &Handle,
) -> Result<
    Box<dyn prisena_format_plugin_host::NativeHostRuntimeSeedOwner>,
    prisena_format_plugin_host::WorkerConnectionError,
> {
    use prisena_format_plugin_host::WorkerConnectionError as E;
    let work = Layout::new::<HostSeedOwner>();
    let amount = work.size().checked_mul(2).ok_or(E::CapacityExceeded)?;
    let mut payment = HdfsAggregate::global()
        .reserve_persistent_owned(
            Layout::from_size_align(amount, work.align()).map_err(|_| E::CapacityExceeded)?,
        )
        .map_err(|_| E::CapacityExceeded)?;
    let seed = match unsafe { SeedSource::prepare(handle) } {
        Ok(seed) => seed,
        Err(_) => {
            payment.retired_after_owned_drop();
            return Err(E::CapacityExceeded);
        }
    };
    Ok(Box::new(HostSeedOwner {
        seed: Some(seed),
        envelope: ManuallyDrop::new(Some(payment)),
    }))
}
