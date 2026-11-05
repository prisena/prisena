//! Real selected-runtime task/join tests, with private paid probe captures.
//! No actual Source/Job admission, credential, Reader process or IO is faked.
use super::*;
use crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime;
use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
use crate::hdfs_account::reading::{FrozenReadingOperation, ReadingOperationAccount};
use crate::hdfs_account::{HdfsAggregate, Live, OperationAccount};
use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum SubmitFault {
    None,
    BeforeSubmit,
    AfterSubmit,
}

#[derive(Default)]
pub(super) struct Gate {
    open: AtomicBool,
    changed: Notify,
    started: AtomicUsize,
    after_timer: AtomicUsize,
}
impl Gate {
    fn release(&self) {
        self.open.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    async fn wait(&self, control: &RunnerControl) -> Result<()> {
        loop {
            let changed = self.changed.notified();
            let cancel = control.changed().notified();
            tokio::pin!(changed);
            tokio::pin!(cancel);
            changed.as_mut().enable();
            cancel.as_mut().enable();
            if control.canceled.load(Ordering::Acquire) {
                return Err(ReaderRunnerFailure::Canceled);
            }
            if self.open.load(Ordering::Acquire) {
                return Ok(());
            }
            tokio::select! { _ = changed => {}, _ = cancel => {} }
        }
    }
}
pub(super) struct Probe {
    pub startup: NativeReaderStartupHold,
    _original: ReadingOperationAccount,
    gate: Arc<Gate>,
    panic: bool,
    independent: Option<Handle>,
}
pub(super) struct IntentionProbe {
    task: OriginalReaderHostTask,
    _original: ReadingOperationAccount,
    gate: Arc<Gate>,
    bind_ledger: bool,
}
impl IntentionProbe {
    pub(super) fn begin_task(&self, bytes: usize) -> Result<OriginalReaderHostTask> {
        self.task
            .begin(bytes)
            .map_err(|_| ReaderRunnerFailure::Funding)?;
        Ok(self.task.retain())
    }
    pub(super) async fn run_async(&self, control: &RunnerControl) -> Result<()> {
        // A real registered blocking task, intentionally without any fabricated
        // Job/correlation/Reader process or successful native qualification.
        assert!(matches!(
            control.payment.as_ref(),
            Some(RunnerPayment::Intention(_))
        ));
        let foreign = reading();
        let before_wrong = self._original.preparation_account().snapshot().live;
        assert!(matches!(
            self.task.physical_retired(ReaderOriginalTaskRetired {
                original: foreign.preparation_account().clone(),
                joined: true,
            }),
            Err(ledger::BudgetFailure::InvalidClaim)
        ));
        assert_eq!(
            self._original.preparation_account().snapshot().live,
            before_wrong
        );
        drop(foreign);
        let baseline_tasks = self._original.preparation_account().snapshot().live.tasks;
        let hold = self.bind_ledger.then(|| {
            self._original
                .test_native_intention_hold(
                    correlation(17),
                    &self.task,
                    selected_runner_bytes().unwrap(),
                )
                .unwrap()
        });
        if let Some(hold) = &hold {
            assert_eq!(
                self._original.preparation_account().snapshot().live.tasks,
                baseline_tasks
            );
            assert!(matches!(
                hold.begin_runner(),
                Err(ledger::BudgetFailure::Closed)
            ));
            assert!(matches!(
                self._original.test_native_intention_hold(
                    correlation(18),
                    &self.task,
                    selected_runner_bytes().unwrap(),
                ),
                Err(ledger::BudgetFailure::InvalidClaim)
            ));
            assert_eq!(
                self._original.preparation_account().snapshot().live.tasks,
                baseline_tasks
            );
            // Existing private ledger stand-in for an already authenticated
            // physical Reader reap. The Host task below really runs/joins;
            // this fixture creates no opaque process proof or native acceptance.
            hold.test_observed_process_retired();
            assert_eq!(
                self._original.preparation_account().snapshot().live.readers,
                0
            );
        }
        self.gate.started.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(2)).await;
        let result = self.gate.wait(control).await;
        drop(hold);
        result
    }
}
impl Probe {
    pub(super) async fn run_async(&self, control: &RunnerControl) -> Result<()> {
        self.gate.started.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(2)).await;
        // This independent executor is a test analogue of the source-verified
        // Tauri global vault pool, never another production HDFS runtime.
        if let Some(handle) = &self.independent {
            handle
                .spawn_blocking(|| 7)
                .await
                .map_err(|_| ReaderRunnerFailure::Runtime)?;
        }
        self.gate.after_timer.fetch_add(1, Ordering::SeqCst);
        self.gate.wait(control).await?;
        assert!(!self.panic, "injected fixed runner panic");
        Ok(())
    }
}

fn correlation(n: u8) -> Correlation {
    Correlation {
        launch_nonce: [n; 32],
        reader_epoch: [n; 32],
        format_worker_epoch: [3; 32],
        format_worker_readiness: [4; 32],
        job: [n; 32],
        connection: [6; 32],
        binding: [7; 32],
        source: [8; 32],
        source_readiness: [9; 32],
        witness_fingerprint: [10; 32],
        credential_generation: [11; 32],
        funding_partition: [n; 32],
        connection_revision: 1,
    }
}
fn reading() -> ReadingOperationAccount {
    let start = Instant::now();
    let budget = Budget {
        operation: Operation::Open,
        live_bytes: 8 * 1024 * 1024,
        kerberos_bytes: 1024 * 1024,
        decoded_dn_bytes: 1024,
        socket_stream_bytes: 4096,
        final_control_stream_bytes: 1024,
        ipc_live_bytes: 1024 * 1024,
        logical_calls_and_segments: 4,
        physical_attempts: 4,
        namenode_channels: 1,
        datanode_attempts: 1,
        queued_operations: 2,
        owned_tasks: 2,
        final_control_calls: 1,
        final_control_attempts: 1,
    };
    HdfsAggregate::global()
        .begin_reading_operation(
            FrozenReadingOperation::freeze(start, start + Duration::from_secs(60), budget).unwrap(),
        )
        .unwrap()
}
fn probe(
    n: u8,
    gate: Arc<Gate>,
    panic: bool,
    independent: Option<Handle>,
    bytes: usize,
) -> (Work, OperationAccount, Live, NativeReaderStartupHold) {
    let original = reading();
    let account = original.preparation_account().clone();
    let baseline = account.snapshot().live;
    let startup = original
        .test_native_runner_hold(correlation(n), bytes)
        .unwrap();
    let observer = startup.test_alias();
    (
        Work::Probe(Probe {
            startup,
            _original: original,
            gate,
            panic,
            independent,
        }),
        account,
        baseline,
        observer,
    )
}
fn returned(account: &OperationAccount, baseline: Live) {
    assert_eq!(account.snapshot().live, baseline);
    assert!(!account.snapshot().accounting_fault);
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}
async fn until_count(value: &AtomicUsize, wanted: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while value.load(Ordering::SeqCst) != wanted {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
}

#[test]
fn pre_ack_task_has_no_job_and_refunds_only_after_real_join_and_last_control_alias() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            for bind_ledger in [false, true] {
                let mut original = reading();
                let account = original.preparation_account().clone();
                let baseline = account.snapshot().live;
                let task = original
                    .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                    .unwrap();
                let before_duplicate = account.snapshot().live;
                assert!(matches!(
                    original.test_reserve_reader_intention_task(selected_runner_bytes().unwrap()),
                    Err(ledger::BudgetFailure::Closed)
                ));
                assert_eq!(account.snapshot().live, before_duplicate);
                let alias = task.retain();
                let gate = Arc::new(Gate::default());
                let work = Work::IntentionProbe(IntentionProbe {
                    task,
                    _original: original,
                    gate: gate.clone(),
                    bind_ledger,
                });
                let request = runners.submit_work(work, None, SubmitFault::None).unwrap();
                until_count(&gate.started, 1).await;
                assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
                gate.release();
                runners.drive_one().await.unwrap();
                assert_eq!(request.finish().await, Ok(()));
                assert!(runners.is_drained());
                let before_replay = account.snapshot().live;
                assert!(matches!(
                    alias.physical_retired(ReaderOriginalTaskRetired {
                        original: account.clone(),
                        joined: true,
                    }),
                    Err(ledger::BudgetFailure::InvalidClaim)
                ));
                assert_eq!(account.snapshot().live, before_replay);
                assert_eq!(
                    account.snapshot().live.tasks,
                    baseline.tasks + 1,
                    "the joined task's actual shared control alias still owns its debit"
                );
                drop(alias);
                returned(&account, baseline);
            }
        })
        .unwrap();
}

#[test]
fn original_host_task_reservation_stays_once_only_after_unused_drop() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut original = reading();
    let account = original.preparation_account().clone();
    let baseline = account.snapshot().live;
    assert!(matches!(
        original.test_reserve_reader_intention_task(0),
        Err(ledger::BudgetFailure::InvalidClaim)
    ));
    returned(&account, baseline);
    let task = original
        .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
        .unwrap();
    drop(task); // Physically never scheduled; this is not a joined task fact.
    returned(&account, baseline);
    assert!(matches!(
        original.test_reserve_reader_intention_task(selected_runner_bytes().unwrap()),
        Err(ledger::BudgetFailure::Closed)
    ));
    returned(&account, baseline);
}

#[test]
fn missing_source_or_insufficient_original_payment_refuses_before_submission() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    let baseline = HdfsAggregate::global().snapshot().live;
    assert!(matches!(
        runners.dispatch(None),
        Err(ReaderRunnerFailure::Unavailable)
    ));
    assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    let (work, account, baseline, observer) = probe(
        1,
        Arc::new(Gate::default()),
        false,
        None,
        selected_runner_bytes().unwrap() - 1,
    );
    assert!(matches!(
        runners.submit(work, correlation(1)),
        Err(ReaderRunnerFailure::Funding)
    ));
    assert!(runners.is_drained());
    drop(observer);
    returned(&account, baseline);
}

#[test]
fn four_real_blocking_runners_leave_io_and_independent_vault_executor_driving_and_refuse_fifth() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    let independent = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let gate = Arc::new(Gate::default());
    runtime
        .block_on(async {
            let mut fixtures = Vec::new();
            let mut requests = Vec::new();
            for n in 1..=4 {
                let (work, account, baseline, observer) = probe(
                    n,
                    gate.clone(),
                    false,
                    Some(independent.handle().clone()),
                    selected_runner_bytes().unwrap(),
                );
                requests.push(runners.submit(work, correlation(n)).unwrap());
                fixtures.push((account, baseline, observer));
            }
            until_count(&gate.after_timer, 4).await;
            // Simulated already-verified process retirement isolates the registry
            // cap from the Reader4 ledger. No native process/reap is claimed here.
            for (_, _, observer) in &fixtures {
                observer.test_observed_process_retired();
            }
            let (work, account, baseline, observer) = probe(
                5,
                gate.clone(),
                false,
                None,
                selected_runner_bytes().unwrap(),
            );
            assert!(matches!(
                runners.submit(work, correlation(5)),
                Err(ReaderRunnerFailure::Funding)
            ));
            drop(observer);
            returned(&account, baseline);
            gate.release();
            for _ in 0..4 {
                runners.drive_one().await.unwrap();
            }
            for request in requests {
                assert_eq!(request.finish().await, Ok(()));
            }
            for (account, baseline, observer) in fixtures {
                drop(observer);
                returned(&account, baseline);
            }
            assert!(runners.is_drained());
        })
        .unwrap();
    drop(independent);
}

#[test]
fn requester_drop_and_shutdown_still_observe_real_joins_before_refund() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            for shutdown in [false, true] {
                let gate = Arc::new(Gate::default());
                let (work, account, baseline, observer) = probe(
                    7,
                    gate.clone(),
                    false,
                    None,
                    selected_runner_bytes().unwrap(),
                );
                let request = runners.submit(work, correlation(7)).unwrap();
                until_count(&gate.started, 1).await;
                if shutdown {
                    runners.shutdown().await.unwrap();
                    assert_eq!(request.finish().await, Err(ReaderRunnerFailure::Canceled));
                } else {
                    drop(request);
                    assert!(
                        account.snapshot().live.tasks > baseline.tasks,
                        "request Drop alone is not a join"
                    );
                    runners.drive_one().await.unwrap();
                }
                drop(observer);
                returned(&account, baseline);
            }
        })
        .unwrap();
}

#[test]
fn panicking_real_task_retires_its_box_and_join_without_creating_reader_success() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            let gate = Arc::new(Gate::default());
            gate.release();
            let (work, account, baseline, observer) =
                probe(9, gate, true, None, selected_runner_bytes().unwrap());
            let request = runners.submit(work, correlation(9)).unwrap();
            runners.drive_one().await.unwrap();
            assert_eq!(request.finish().await, Err(ReaderRunnerFailure::Panicked));
            drop(observer);
            returned(&account, baseline);
        })
        .unwrap();
}

#[test]
fn owning_runtime_drop_drives_cancel_and_join_instead_of_detaching_active_work() {
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::new().unwrap();
    let runners = runtime.reader_runners();
    let gate = Arc::new(Gate::default());
    let (work, account, baseline, observer) = probe(
        10,
        gate.clone(),
        false,
        None,
        selected_runner_bytes().unwrap(),
    );
    let request = runners.submit(work, correlation(10)).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while gate.started.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until, "blocking runner did not start");
        std::thread::sleep(Duration::from_millis(1));
    }
    // No outer application Future drives this runtime now. Its actual native
    // owner still performs cancel/join while IO is live before Runtime Drop.
    drop(runtime);
    assert!(runners.is_drained());
    assert!(
        account.snapshot().live.tasks > baseline.tasks,
        "real requester control is still held"
    );
    drop(request);
    drop(observer);
    returned(&account, baseline);
}

#[test]
fn ambiguous_submission_cancels_and_drains_existing_work_before_quarantining_missing_join() {
    const MODE: &str = "PRISENA_READER_SUBMISSION_FAULT_TEST";
    if let Some(mode) = std::env::var_os(MODE) {
        let _serial = TEST_LOCK.blocking_lock();
        let runtime = HdfsHostRuntime::new().unwrap();
        let runners = runtime.reader_runners();
        runtime
            .block_on(async {
                let gate = Arc::new(Gate::default());
                let (work, known, baseline, observer) = probe(
                    11,
                    gate.clone(),
                    false,
                    None,
                    selected_runner_bytes().unwrap(),
                );
                let request = runners.submit(work, correlation(11)).unwrap();
                until_count(&gate.after_timer, 1).await;
                let (work, unknown, unknown_baseline, unknown_observer) =
                    probe(12, gate, false, None, selected_runner_bytes().unwrap());
                let fault = if mode == "before" {
                    SubmitFault::BeforeSubmit
                } else {
                    SubmitFault::AfterSubmit
                };
                assert!(matches!(
                    runners.submit_inner(work, correlation(12), fault),
                    Err(ReaderRunnerFailure::Panicked)
                ));
                let result = tokio::time::timeout(Duration::from_secs(5), runners.shutdown())
                    .await
                    .unwrap();
                assert_eq!(result, Err(HdfsAccessFailure::TaskFailed));
                assert!(
                    runners.ready_for_runtime_shutdown(),
                    "all app captures retired and known tasks actually joined"
                );
                assert_eq!(request.finish().await, Err(ReaderRunnerFailure::Canceled));
                drop(observer);
                returned(&known, baseline);
                drop(unknown_observer);
                assert!(
                    unknown.snapshot().live.tasks > unknown_baseline.tasks,
                    "no handle means no invented join/refund"
                );
                assert!(runners.dispatch(None).is_err());
            })
            .unwrap();
        drop(runners);
        drop(runtime);
        return;
    }
    // These deliberate lost-handle debts are isolated from the other global
    // ledger tests; neither child starts a Reader or touches a credential.
    for mode in ["before", "after"] {
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("connection_registry::hdfs_access::reader_runner::tests::ambiguous_submission_cancels_and_drains_existing_work_before_quarantining_missing_join")
            .arg("--test-threads=1").env(MODE,mode)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "{mode} fault case failed");
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{mode} fault case timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn exhaust_registry_room() -> crate::hdfs_account::PersistentReservation {
    let aggregate = HdfsAggregate::global();
    // Leave exactly the selected Runtime owner's real claim. Its construction
    // succeeds; the subsequent real registry reservation must fail. This is a
    // pure original-ledger boundary test, not an allocated 256 MiB fixture.
    let bytes = 256 * 1024 * 1024
        - aggregate.snapshot().live.bytes
        - HdfsHostRuntime::test_owner_layout().size();
    aggregate
        .reserve_persistent_owned(Layout::from_size_align(bytes, 1).unwrap())
        .unwrap()
}

#[test]
fn runtime_drop_retains_async_and_same_runtime_owners_without_panicking() {
    const MODE: &str = "PRISENA_READER_ASYNC_RUNTIME_DROP_TEST";
    if let Some(mode) = std::env::var_os(MODE) {
        let _serial = TEST_LOCK.blocking_lock();
        let outer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let baseline = HdfsAggregate::global().snapshot().live;
        if mode == "empty" {
            // Exact regression: even zero runners reached Runtime::drop while
            // Tokio forbids blocking. The old candidate panics out of this call.
            outer.block_on(async { drop(HdfsHostRuntime::new().unwrap()) });
        } else if mode == "joined" {
            let runtime = HdfsHostRuntime::new().unwrap();
            let runners = runtime.reader_runners();
            let gate = Arc::new(Gate::default());
            let (work, account, before, observer) = probe(
                13,
                gate.clone(),
                false,
                None,
                selected_runner_bytes().unwrap(),
            );
            let request = runners.submit(work, correlation(13)).unwrap();
            gate.release();
            runtime
                .block_on(async {
                    runners.drive_one().await.unwrap();
                    assert_eq!(request.finish().await, Ok(()));
                })
                .unwrap();
            assert!(runners.is_drained());
            drop(observer);
            returned(&account, before);
            drop(runners);
            outer.block_on(async { drop(runtime) });
        } else if mode == "same-pool" {
            let runtime = HdfsHostRuntime::new().unwrap();
            let handle = runtime.handle().clone();
            let dropping = handle.spawn_blocking(move || drop(runtime));
            outer.block_on(async { dropping.await.unwrap() });
            drop(handle);
            // A ready preflight alone would allow this blocking thread to
            // self-join in Runtime::drop. The exact-runtime guard must retain.
        } else if mode == "own-enter" {
            let runtime = HdfsHostRuntime::new().unwrap();
            let handle = runtime.handle().clone();
            {
                let _entered = handle.enter();
                drop(runtime);
            }
            drop(handle);
            // The same-ID guard intentionally retains this synchronous case
            // too: the public API cannot distinguish it from self-pool Drop.
        } else {
            assert_eq!(mode, "registry-failure");
            let mut padding = exhaust_registry_room();
            outer.block_on(async {
                assert!(matches!(
                    HdfsHostRuntime::new(),
                    Err(HdfsAccessFailure::Funding)
                ));
            });
            padding.retired_after_owned_drop();
            drop(padding);
            assert_eq!(
                HdfsAggregate::global().snapshot().live.bytes,
                baseline.bytes + HdfsHostRuntime::test_owner_layout().size(),
                "failed registry retains its actual Runtime and original payment"
            );
        }
        let after = HdfsAggregate::global().snapshot();
        assert!(after.live.bytes > baseline.bytes);
        assert!(!after.accounting_fault);
        // These deliberately retained original owners die with this isolated
        // test process. No source, credential or Reader process was admitted.
        return;
    }
    for mode in [
        "empty",
        "joined",
        "registry-failure",
        "same-pool",
        "own-enter",
    ] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("connection_registry::hdfs_access::reader_runner::tests::runtime_drop_retains_async_and_same_runtime_owners_without_panicking")
            .arg("--test-threads=1")
            .env(MODE, mode)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "{mode} runtime Drop case failed");
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{mode} runtime Drop case timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn registry_failure_retires_in_blocking_context() {
    let baseline = HdfsAggregate::global().snapshot().live;
    let mut padding = exhaust_registry_room();
    assert!(matches!(
        HdfsHostRuntime::new(),
        Err(HdfsAccessFailure::Funding)
    ));
    padding.retired_after_owned_drop();
    drop(padding);
    assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
}

#[test]
fn runtime_drop_retires_sync_entered_and_real_spawn_blocking_owners() {
    let _serial = TEST_LOCK.blocking_lock();
    let baseline = HdfsAggregate::global().snapshot().live;
    drop(HdfsHostRuntime::new().unwrap());
    assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    registry_failure_retires_in_blocking_context();
    for multi_thread in [false, true] {
        let mut builder = if multi_thread {
            tokio::runtime::Builder::new_multi_thread()
        } else {
            tokio::runtime::Builder::new_current_thread()
        };
        let outer = builder
            .worker_threads(1)
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        {
            let _entered = outer.enter();
            assert!(Handle::try_current().is_ok());
            drop(HdfsHostRuntime::new().unwrap());
        }
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
        outer.block_on(async {
            tokio::task::spawn_blocking(|| {
                assert!(Handle::try_current().is_ok());
                drop(HdfsHostRuntime::new().unwrap());
                registry_failure_retires_in_blocking_context();
                let runtime = HdfsHostRuntime::new().unwrap();
                let runners = runtime.reader_runners();
                let gate = Arc::new(Gate::default());
                let (work, account, before, observer) = probe(
                    14,
                    gate.clone(),
                    false,
                    None,
                    selected_runner_bytes().unwrap(),
                );
                let request = runners.submit(work, correlation(14)).unwrap();
                let deadline = Instant::now() + Duration::from_secs(5);
                while gate.started.load(Ordering::SeqCst) == 0 {
                    assert!(Instant::now() < deadline, "runner did not start");
                    std::thread::sleep(Duration::from_millis(1));
                }
                // This is a real Tokio blocking thread with a current Handle,
                // including Tauri's multi-threaded executor shape. Drop must
                // drive cancellation/real joins and actually retire the Runtime.
                drop(runtime);
                assert!(runners.is_drained());
                drop(request);
                drop(observer);
                returned(&account, before);
            })
            .await
            .unwrap();
        });
        drop(outer);
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}
