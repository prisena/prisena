//! True source financial component, isolated parent/child SAME executable.
//! No dummy AllocationScope, first-Job bank or production Source8/profile use.
use super::*;
use crate::projection_memory::{PayloadMemoryLedger, connection_base::BaseSubowner};
use std::{
    cell::UnsafeCell,
    process::Command,
    sync::atomic::{AtomicBool, AtomicUsize},
};
use tokio::native_current_funding::{self as source, NativeSendTaskOrigin};
use tokio_util::sync::CancellationToken;
const PREFIX: &str = "projection_memory::process_source::financial_tests::";
const CASE: &str = "PRISENA_TEST_PROCESS_FINANCE_CASE";
const WORKER: &str = "PRISENA_TEST_PROCESS_FINANCE_WORKER";
const GRANT: &str = "PRISENA_TEST_PROCESS_FINANCE_GRANT";
const EPOCH: &str = "financial-real-process-epoch";
const NONCE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
static ENTERED: AtomicBool = AtomicBool::new(false);
static RELEASE: AtomicBool = AtomicBool::new(false);
static PANIC: AtomicBool = AtomicBool::new(false);
static CHECK_TASK_CREDIT: AtomicBool = AtomicBool::new(false);
static CTORS: AtomicUsize = AtomicUsize::new(0);
struct Slot(UnsafeCell<Option<NativeSendTaskOrigin>>);
unsafe impl Sync for Slot {}
static ORIGIN: Slot = Slot(UnsafeCell::new(None));
fn callback() {
    let origin =
        unsafe { source::capture_current_send_task_origin() }.expect("actual blocking Task origin");
    unsafe { *ORIGIN.0.get() = Some(origin) };
    ENTERED.store(true, Ordering::Release);
    while !RELEASE.load(Ordering::Acquire) {
        std::thread::yield_now()
    }
    assert!(
        !PANIC.load(Ordering::Acquire),
        "actual financially owned blocking callback panic"
    );
}
struct PanicOutput;
impl Drop for PanicOutput {
    fn drop(&mut self) {
        panic!("actual financially owned Task output destructor panic")
    }
}
fn output_callback() -> PanicOutput {
    let origin =
        unsafe { source::capture_current_send_task_origin() }.expect("actual output Task origin");
    unsafe { *ORIGIN.0.get() = Some(origin) };
    ENTERED.store(true, Ordering::Release);
    while !RELEASE.load(Ordering::Acquire) {
        std::thread::yield_now()
    }
    PanicOutput
}
struct DropPanicFuture;
impl std::future::Future for DropPanicFuture {
    type Output = ();
    fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        if !ENTERED.swap(true, Ordering::AcqRel) {
            let origin = unsafe { source::capture_current_send_task_origin() }
                .expect("actual cancellable Task origin");
            unsafe { *ORIGIN.0.get() = Some(origin) };
            // Publish the actual retained origin before the main thread reads.
            RELEASE.store(true, Ordering::Release);
        }
        std::task::Poll::Pending
    }
}
impl Drop for DropPanicFuture {
    fn drop(&mut self) {
        panic!("actual financially owned cancelled Future destructor panic")
    }
}
pub(super) fn callback_layouts_match(actual: &[RequestedLayout]) -> bool {
    fn quote<F: FnOnce() -> R + Send + 'static, R: Send + 'static>(
        _: F,
    ) -> source::NativeBlockingTaskLayouts {
        source::blocking_task_requested_layouts::<F, R>()
    }
    [quote(callback), quote(output_callback)]
        .into_iter()
        .any(|q| {
            let all = [q.cell, q.invoice, q.closure_box.unwrap_or(q.invoice)];
            same(actual, &all[..if q.closure_box.is_some() { 3 } else { 2 }])
        })
}
pub(super) fn drop_future_layouts_match(actual: &[RequestedLayout]) -> bool {
    let q = source::unit_task_multi_thread_requested_layouts::<DropPanicFuture>();
    let all = [q.cell, q.invoice, q.future_box.unwrap_or(q.invoice)];
    same(actual, &all[..if q.future_box.is_some() { 3 } else { 2 }])
}
pub(super) fn before_actual_credit() {
    if CHECK_TASK_CREDIT.load(Ordering::Acquire) {
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "actual Task Cell AND invoice Systemfree before same persistent process source credit"
        )
    }
}
unsafe extern "C" fn observe(tag: u32, _a: usize, _b: usize, _c: usize, _d: usize) {
    if [20, 22, 30].contains(&tag) {
        CTORS.fetch_add(1, Ordering::AcqRel);
    }
}
fn expected() -> prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements {
    let host = prisena_core::native_worker_process_source_factory_layouts().unwrap();
    crate::native_worker_process_source_raw_inputs()
        .unwrap()
        .requirements_with_host_source(host)
        .unwrap()
}
fn child_command(entry: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", &format!("{PREFIX}{entry}"), "--nocapture"]);
    command
}
fn supported_backend_or_verify_unsupported_financial_contract() -> bool {
    match source::native_parker_requested_layouts() {
        Ok(_) => true,
        Err(bytes::native_funding::Error::ScopeMismatch) => {
            assert!(matches!(
                source::native_blocking_pool_source_layouts(514),
                Err(bytes::native_funding::Error::ScopeMismatch)
            ));
            let aggregate = prisena_core::hdfs_account::HdfsAggregate::global();
            let before = aggregate.snapshot();
            assert!(!before.accounting_fault);
            CTORS.store(0, Ordering::Release);
            // SAFETY: fixed test observer on this early-refusal path; no native
            // source constructor or other observer is installed by this helper.
            unsafe { source::set_native_blocking_source_observer(Some(observe)) };
            let inputs = crate::native_worker_process_source_raw_inputs();
            let factory = prisena_core::native_worker_process_source_factory();
            let selected = factory.selects("parquet");
            let result = factory.prepare(
                prisena_format_plugin_host::NativeWorkerProcessSourceContext {
                    plugin_id: "parquet",
                    provider_id: "financial.same.worker",
                    process_epoch: EPOCH,
                    launch_nonce: NONCE,
                    connection_epoch: 7,
                },
            );
            // SAFETY: remove this same fixed test observer before assertions.
            unsafe { source::set_native_blocking_source_observer(None) };
            assert!(matches!(inputs, Err(crate::HdfsExecutionError::Authority)));
            assert!(!selected);
            assert!(matches!(
                result,
                Err(prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)
            ));
            assert_eq!(CTORS.load(Ordering::Acquire), 0);
            let after = aggregate.snapshot();
            assert_eq!(after.live, before.live);
            assert_eq!(after.peak, before.peak);
            assert_eq!(after.spent, before.spent);
            assert_eq!(after.accounting_fault, before.accounting_fault);
            assert!(std::env::var_os(GRANT).is_none());
            println!(
                "PROCESS_SOURCE_UNSUPPORTED_FINANCIAL_CONTRACT_VERIFIED rawInputs=Authority selected=false originalClaims=0 nativeCtors=0 grant=absent childSpawn=notAttempted"
            );
            false
        }
        Err(error) => panic!("unexpected actual native Parker source error: {error:?}"),
    }
}

#[test]
fn genuine_before_spawn_original_child_cold_pool_financial_cases() {
    if !supported_backend_or_verify_unsupported_financial_contract() {
        return;
    }
    for case in [
        "normal",
        "cancel",
        "zero",
        "foreign",
        "panic",
        "output-panic",
        "drop-panic",
    ] {
        let output = child_command("financial_parent_entry")
            .env(CASE, case)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "actual source-parent {case}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("PROCESS_SOURCE_PARENT_VERIFIED"),
            "no silent child/filter success"
        );
    }
}
#[test]
fn financial_parent_entry() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    if std::env::var_os(WORKER).is_some() {
        return;
    }
    if !supported_backend_or_verify_unsupported_financial_contract() {
        return;
    }
    let aggregate = prisena_core::hdfs_account::HdfsAggregate::global();
    let baseline = aggregate.snapshot().live;
    let expected = expected();
    let context = prisena_format_plugin_host::NativeWorkerProcessSourceContext {
        plugin_id: "parquet",
        provider_id: "financial.same.worker",
        process_epoch: EPOCH,
        launch_nonce: NONCE,
        connection_epoch: 7,
    };
    // Explicit financial-only API calls SAME real production constructor and
    // all genuine persistent claims, never a fake AllocationScope/test price.
    let lease = prisena_core::native_worker_process_financial_original(context, expected).unwrap();
    let paid = aggregate.snapshot().live;
    assert!(paid.bytes > baseline.bytes);
    assert_eq!(paid.tasks, baseline.tasks);
    assert_eq!(paid.queued_operations, baseline.queued_operations);
    let grant = serde_json::to_string(lease.grant()).unwrap();
    let mut child = child_command("financial_worker_entry")
        .env(CASE, &case)
        .env(WORKER, "1")
        .env(GRANT, grant)
        .spawn()
        .unwrap();
    let pid = child.id();
    assert!(pid > 0);
    let status = child.wait().unwrap(); // real OS PID reap, not EOF/Ready/marker
    assert!(
        status.success(),
        "actual financial worker child failed: {case}"
    );
    if matches!(case.as_str(), "panic" | "output-panic" | "drop-panic") {
        // Unknown owning panic must preserve whole original even though this
        // isolated source-parent can prove the child died. No normal refund.
        lease.poison_original();
        std::mem::forget(lease);
        assert!(aggregate.snapshot().accounting_fault);
        assert_eq!(aggregate.snapshot().live, paid);
    } else {
        // No Host root invoice was consumed/published; actual matching child
        // really reaped. This is exactly the production unattached-reap route.
        unsafe { lease.retire_unattached_after_reap() };
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    println!("PROCESS_SOURCE_PARENT_VERIFIED case={case} reaped_pid={pid}");
}
#[test]
fn financial_worker_entry() {
    if std::env::var_os(WORKER).is_none() {
        return;
    }
    let case = std::env::var(CASE).unwrap();
    if !supported_backend_or_verify_unsupported_financial_contract() {
        return;
    }
    let expected = expected();
    let mut grant: prisena_format_plugin_contract::NativeWorkerProcessSourceGrant =
        serde_json::from_str(&std::env::var(GRANT).unwrap()).unwrap();
    let shutdown = CancellationToken::new();
    let changed = Arc::new(tokio::sync::Notify::new());
    let bank = PayloadMemoryLedger::new(64 * 1024 * 1024, 64, shutdown, changed);
    if case == "foreign" {
        grant.connection_epoch += 1;
        assert!(
            unsafe { bank.import_original_process_base(&grant, expected, EPOCH, 7, NONCE) }
                .is_err()
        );
        assert_eq!(bank.usage().reserved, 0);
        assert!(bank.native_base_usage().unwrap().is_none());
        return;
    }
    let base =
        unsafe { bank.import_original_process_base(&grant, expected, EPOCH, 7, NONCE) }.unwrap();
    let funding = ProcessSourceFunding::for_financial_probe(base).unwrap();
    let scope = funding.scope();
    unsafe { source::set_native_blocking_source_observer(Some(observe)) };
    CTORS.store(0, Ordering::Release);
    // SAME production helper prepays actual Builder work before its ctor;
    // zero below exhausts only remaining actual native pool room.
    let builder_work = funding.reserve_runtime_builder_work().unwrap();
    if case == "zero" {
        let usage = bank.native_base_usage().unwrap().unwrap();
        let remaining = expected.parts[2] - usage.used[2];
        // Existing genuine source subloan pressure; no constructor/extra bank,
        // cap change or new money. This unused loan returns after refusal.
        let pressure = unsafe {
            funding.base().reserve_structural(
                BaseSubowner::Shared,
                Layout::from_size_align(remaining, 1).unwrap(),
            )
        }
        .unwrap();
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(2);
        unsafe { builder.native_blocking_pool_source(&scope) };
        assert!(builder.build().is_err());
        assert_eq!(
            CTORS.load(Ordering::Acquire),
            0,
            "zero source room refuses BEFORE actual FIFO/registry/thread constructors"
        );
        drop(builder);
        drop(builder_work); // actual Builder name Arc is gone before its loan
        drop(pressure);
        drop(scope);
        drop(funding);
        assert!(bank.native_base_usage().unwrap().is_none());
        assert_eq!(bank.usage().reserved, 0);
        return;
    }
    let runtime = {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(2).enable_all();
        unsafe { builder.native_blocking_pool_source(&scope) };
        builder.build().unwrap()
    };
    drop(builder_work); // SAME original after actual closed Builder physical drop
    if matches!(case.as_str(), "output-panic" | "drop-panic") {
        actual_other_owning_boundary(&case, runtime, scope, funding, bank);
        return;
    }
    let info = runtime.handle().native_blocking_pool_observation().unwrap();
    assert_eq!(info.thread_cap, 514);
    assert_eq!(info.queue_capacity, 64);
    assert!(
        CTORS.load(Ordering::Acquire) >= 4,
        "actual source cold constructors, no prewarm"
    );
    let handle = runtime.handle().clone();
    ENTERED.store(false, Ordering::Release);
    RELEASE.store(false, Ordering::Release);
    PANIC.store(case == "panic", Ordering::Release);
    let task = {
        let _enter = handle.enter();
        unsafe { source::spawn_blocking_native(callback, &scope, IpcCharge::Control) }
            .unwrap_or_else(|_| panic!("true source cold callback failed"))
    };
    while !ENTERED.load(Ordering::Acquire) {
        std::thread::yield_now()
    }
    let origin = unsafe { &mut *ORIGIN.0.get() }.take().unwrap();
    let pair = origin.allocation_observations().unwrap();
    let watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(pair[0].0, pair[1].0);
    if case == "cancel" {
        task.abort();
        assert!(
            !task.is_finished(),
            "running blocking callback cannot fake cancellation/join"
        )
    }
    let proof = unsafe { handle.adopt_native_runtime_seed(&scope) }.unwrap();
    let joined = unsafe {
        // Actual Parker construction/invoice precedes releasing an owning
        // callback that may panic and seal the SAME process source. No new
        // source borrow is permitted after that true fault transition.
        handle.block_on_native(
            async {
                RELEASE.store(true, Ordering::Release);
                task.await
            },
            &scope,
            &proof,
        )
    }
    .unwrap();
    assert_eq!(joined.is_err(), case == "panic");
    assert!(
        !crate::hdfs_execution::tests::sender_deallocation::both_freed(),
        "actual late task ref retains Cell and original invoice past Join"
    );
    if case != "panic" {
        CHECK_TASK_CREDIT.store(true, Ordering::Release)
    }
    drop(origin);
    CHECK_TASK_CREDIT.store(false, Ordering::Release);
    assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
    drop(watch);
    let pool = handle.native_blocking_pool_observation().unwrap();
    let workers: [tokio::native_current_funding::NativeBlockingWorkerObservation; 3] =
        std::array::from_fn(|index| handle.native_blocking_worker_observation(index).unwrap());
    let registry = pool.registry.unwrap();
    let watch = crate::hdfs_execution::tests::sender_deallocation::watch_exact_four([
        (pool.inner_address, pool.inner_layout),
        pool.fifo,
        registry,
        workers[2].packet,
    ]);
    drop(runtime); // true SAME threads joins, real shutdown FIFO, moved map owner
    assert!(
        crate::hdfs_execution::tests::sender_deallocation::source_index_freed(2),
        "moved registry actual backing free"
    );
    assert!(
        crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3),
        "worker packet free follows true native join"
    );
    assert!(!crate::hdfs_execution::tests::sender_deallocation::source_index_freed(0));
    assert!(!crate::hdfs_execution::tests::sender_deallocation::source_index_freed(1));
    for worker in workers {
        assert!(
            crate::native_operation_thread::financial_worker_regions_unmapped(worker),
            "actual complete stack/TCB and alternate VM ranges unmapped after real pool joins"
        )
    }
    drop(handle);
    assert!(
        crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0),
        "real late Handle lastfree physically frees actual Inner Arc AND FIFO before their own original credit"
    );
    drop(watch);
    drop(scope);
    drop(funding);
    if case == "panic" {
        assert!(bank.usage().fault);
        assert!(
            bank.usage().reserved > 0,
            "owning panic retains whole original debt"
        )
    } else {
        assert!(bank.native_base_usage().unwrap().is_none());
        assert_eq!(bank.usage().reserved, 0);
        assert_eq!(bank.usage().leases, 0)
    }
    unsafe { source::set_native_blocking_source_observer(None) };
}

fn actual_other_owning_boundary(
    case: &str,
    runtime: tokio::runtime::Runtime,
    scope: ScopeRef,
    funding: ProcessSourceFunding,
    bank: Arc<PayloadMemoryLedger>,
) {
    let handle = runtime.handle().clone();
    ENTERED.store(false, Ordering::Release);
    RELEASE.store(false, Ordering::Release);
    let proof = unsafe { handle.adopt_native_runtime_seed(&scope) }.unwrap();
    if case == "output-panic" {
        let task = {
            let _enter = handle.enter();
            unsafe { source::spawn_blocking_native(output_callback, &scope, IpcCharge::Control) }
                .unwrap_or_else(|_| panic!("true source output callback failed"))
        };
        while !ENTERED.load(Ordering::Acquire) {
            std::thread::yield_now()
        }
        let origin = unsafe { &mut *ORIGIN.0.get() }.take().unwrap();
        let pair = origin.allocation_observations().unwrap();
        let watch =
            crate::hdfs_execution::tests::sender_deallocation::watch_two(pair[0].0, pair[1].0);
        RELEASE.store(true, Ordering::Release);
        while !task.is_finished() {
            std::thread::yield_now()
        }
        // Real completed Join owner destruction asks the actual harness to
        // destroy its still-owned output. Its panic is caught by Tokio itself.
        drop(task);
        assert!(
            bank.usage().fault,
            "actual output destructor fault before any Task fee return"
        );
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(origin);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(watch);
    } else {
        assert_eq!(case, "drop-panic");
        let task = {
            let _enter = handle.enter();
            unsafe { source::spawn_unit_native(DropPanicFuture, &scope) }
                .unwrap_or_else(|_| panic!("true source cancellable Future failed"))
        };
        while !RELEASE.load(Ordering::Acquire) {
            std::thread::yield_now()
        }
        let origin = unsafe { &mut *ORIGIN.0.get() }.take().unwrap();
        let pair = origin.allocation_observations().unwrap();
        let watch =
            crate::hdfs_execution::tests::sender_deallocation::watch_two(pair[0].0, pair[1].0);
        let result = unsafe {
            // Actual Parker original precedes the async abort/destructor fault;
            // no source borrow is reopened after owning fault seals the base.
            handle.block_on_native(
                async {
                    task.abort();
                    task.await
                },
                &scope,
                &proof,
            )
        }
        .unwrap();
        assert!(result.is_err());
        assert!(
            bank.usage().fault,
            "actual cancellation Future destructor panic marks original"
        );
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(origin);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(watch);
    }
    {
        let _ended_seed_borrow = proof;
    }
    drop(runtime); // true existing pool/scheduler worker joins
    drop(handle); // actual late Handle, no receipt/count/EOF substitute
    drop(scope);
    drop(funding);
    assert!(bank.usage().fault);
    assert!(
        bank.usage().reserved > 0,
        "owning fault retains SAME full source original after physical cleanup"
    );
    unsafe { source::set_native_blocking_source_observer(None) };
}
