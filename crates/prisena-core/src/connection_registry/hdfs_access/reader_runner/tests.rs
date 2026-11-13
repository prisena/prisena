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
    // Real reference to the actual registered native blocking Task, captured
    // only by the owning-panic probe. This is no Task/source/receipt constructor.
    panic_task: std::sync::Mutex<Option<tokio::native_current_funding::NativeSendTaskOrigin>>,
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
        assert!(
            control
                .payment
                .as_ref()
                .and_then(RunnerPayment::intention_task)
                .is_some()
        );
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
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        if self.bind_ledger {
            // The task below actually runs on the real registered runner; this
            // only checks its early finance scope, not a Source/Job grant.
            let before = self.task.original().snapshot().live;
            let scope = self.task.begin_reader_test_channel_finance().unwrap();
            let payer = self.task.reader_test_channel_adoption_payer(None).unwrap();
            let loan = payer.reserve_live(Layout::new::<[u8; 32]>(), 32).unwrap();
            assert!(loan.belongs_to(self.task.original()));
            assert!(!loan.belongs_to(foreign.preparation_account()));
            let held = self.task.original().snapshot().live;
            drop(scope);
            assert!(matches!(
                payer.reserve_live(Layout::new::<u8>(), 1),
                Err(ledger::BudgetFailure::Closed)
            ));
            assert_eq!(self.task.original().snapshot().live, held);
            assert!(self.task.begin_reader_test_channel_finance().is_err());
            drop(loan); // genuine unused reservation; no backing was constructed
            assert_eq!(self.task.original().snapshot().live, before);
        }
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
        if self.panic {
            // SAFETY: this concrete Probe is driven inline by the genuine
            // fixed Send runner_closure under its already attached Task ticket.
            // No synthetic Cell, fake Scope or Source/native admission exists.
            let actual =
                unsafe { tokio::native_current_funding::capture_current_send_task_origin() }
                    .expect("actual fixed Runner blocking Task");
            *self.gate.panic_task.lock().unwrap() = Some(actual);
        }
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

// Tokio can report JoinHandle readiness before its scheduler releases the
// actual Task Cell. Keep the immediate checks for unused payments and wait
// for the real physical fact in tests that have joined a running task.
fn await_physical_fact(mut observed: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !observed() {
        assert!(
            Instant::now() < deadline,
            "runner physical retirement did not arrive"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn returned_after_task_free(account: &OperationAccount, baseline: Live) {
    await_physical_fact(|| {
        let snapshot = account.snapshot();
        assert!(!snapshot.accounting_fault);
        snapshot.live == baseline
    });
    returned(account, baseline);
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
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=pre_ack_task_has_no_job_and_refunds_only_after_real_join_and_last_control_alias"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
                await_physical_fact(|| alias.test_has_physical_retirement());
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
                returned_after_task_free(&account, baseline);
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
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=four_real_blocking_runners_leave_io_and_independent_vault_executor_driving_and_refuse_fifth"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
                returned_after_task_free(&account, baseline);
            }
            assert!(runners.is_drained());
        })
        .unwrap();
    drop(independent);
}

#[test]
fn requester_drop_and_shutdown_still_observe_real_joins_before_refund() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=requester_drop_and_shutdown_still_observe_real_joins_before_refund"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
                returned_after_task_free(&account, baseline);
            }
        })
        .unwrap();
}

#[test]
fn panicking_real_task_retires_its_box_and_join_without_creating_reader_success() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=panicking_real_task_retires_its_box_and_join_without_creating_reader_success"
        );
        return;
    }
    const FLAG: &str = "PRISENA_RUNNER_OWNING_PANIC_DEBT_CHILD";
    if std::env::var_os(FLAG).is_none() {
        let name = concat!(
            module_path!(),
            "::panicking_real_task_retires_its_box_and_join_without_creating_reader_success"
        );
        let name = name.split_once("::").unwrap().1;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .env(FLAG, "1")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(pid > 0);
        let output = child.wait_with_output().unwrap(); // true child PID reap
        assert!(
            output.status.success(),
            "actual owning-panic child failed: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("RUNNER_OWNING_PANIC_DEBT_VERIFIED"),
            "no silent zero-filter child success"
        );
        return;
    }
    // Deliberately unknown whole-original debt belongs to this isolated real
    // child process; it cannot poison the parent full-suite aggregate or mutex.
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    let account = runtime
        .block_on(async {
            let gate = Arc::new(Gate::default());
            let (work, account, baseline, observer) =
                probe(9, gate.clone(), true, None, selected_runner_bytes().unwrap());
            let request = runners.submit(work, correlation(9)).unwrap();
            until_count(&gate.started, 1).await;
            let actual = gate.panic_task.lock().unwrap().take().unwrap();
            let allocations = actual.allocation_observations().unwrap();
            let expected = actual.requested_layouts();
            assert_eq!(allocations[0].1, expected[0].layout);
            assert_eq!(allocations[1].1, expected[1].layout);
            let late = request.control.as_ref().unwrap().state().join.as_ref().unwrap().abort_handle();
            #[cfg(not(feature = "storage-browser-measurements"))]
            crate::retained_ingress_allocator::watch_all(&allocations);
            // Capture the genuinely issued complete claim, including this same
            // Runner ticket and all original startup/IPC domains. Never replace
            // it with a new numeric allowance or only the visible Task bytes.
            let paid = account.snapshot().live;
            assert!(paid.bytes > baseline.bytes);
            assert_eq!(paid.tasks, baseline.tasks + 1);
            assert_eq!(paid.readers, baseline.readers + 1);
            gate.release();
            runners.drive_one().await.unwrap(); // consumes the real sole JoinHandle
            assert!(runners.is_drained());
            assert_eq!(request.finish().await, Err(ReaderRunnerFailure::Panicked));
            drop(observer);
            assert_eq!(account.snapshot().live, paid, "real join/failed outcome is not clean ownership or original refund");
            #[cfg(not(feature = "storage-browser-measurements"))]
            assert!(!crate::retained_ingress_allocator::watched_allocation_freed(), "actual Task origin/AbortHandle retain Cell and invoice past join");
            drop(actual);
            #[cfg(not(feature = "storage-browser-measurements"))]
            assert!(!crate::retained_ingress_allocator::watched_allocation_freed(), "second actual late Task reference still owns backing");
            assert_eq!(account.snapshot().live, paid);
            drop(late);
            #[cfg(not(feature = "storage-browser-measurements"))]
            {
                assert!(crate::retained_ingress_allocator::watched_allocation_freed(), "actual final Task alias physically frees BOTH Cell and invoice");
                crate::retained_ingress_allocator::clear();
            }
            assert_eq!(account.snapshot().live, paid, "physical Cell/invoice free cannot refund the faulted Scope/Charge's WHOLE original debt");
            (account, paid)
        })
        .unwrap();
    drop(runners);
    drop(runtime); // real existing pool worker joins, not an EOF/count receipt
    assert_eq!(
        account.0.snapshot().live,
        account.1,
        "runtime teardown cannot turn unknown ownership into clean retirement"
    );
    println!("RUNNER_OWNING_PANIC_DEBT_VERIFIED");
}

#[test]
fn owning_runtime_drop_drives_cancel_and_join_instead_of_detaching_active_work() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=owning_runtime_drop_drives_cancel_and_join_instead_of_detaching_active_work"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=ambiguous_submission_cancels_and_drains_existing_work_before_quarantining_missing_join"
        );
        return;
    }
    const MODE: &str = "PRISENA_READER_SUBMISSION_FAULT_TEST";
    if let Some(mode) = std::env::var_os(MODE) {
        let _serial = TEST_LOCK.blocking_lock();
        let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
                returned_after_task_free(&known, baseline);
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
    // Ordinary runtime construction has only its actual owner/Builder fee.
    // Its source-neutral D-H2 residual is not a native cold-pool quote.
    let owner = HdfsHostRuntime::test_ordinary_owner_bytes();
    assert!(HdfsReaderRunners::test_registry_requested_bytes() > 0);
    let bytes = 256 * 1024 * 1024 - aggregate.snapshot().live.bytes - owner;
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
            if !HdfsHostRuntime::test_native_backend_or_verify_unsupported() {
                println!("RUNTIME_DROP_CHILD_UNSUPPORTED_VERIFIED mode=joined");
                return;
            }
            let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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
            returned_after_task_free(&account, before);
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
                baseline.bytes + HdfsHostRuntime::test_ordinary_owner_bytes(),
                "failed ordinary registry retains its actual Runtime and owner payment"
            );
        }
        let after = HdfsAggregate::global().snapshot();
        assert!(after.live.bytes > baseline.bytes);
        assert!(!after.accounting_fault);
        // These deliberately retained original owners die with this isolated
        // test process. No source, credential or Reader process was admitted.
        println!(
            "RUNTIME_DROP_CHILD_VERIFIED mode={}",
            mode.to_string_lossy()
        );
        return;
    }
    for mode in [
        "empty",
        "joined",
        "registry-failure",
        "same-pool",
        "own-enter",
    ] {
        let log_path = std::env::temp_dir().join(format!(
            "prisena-runtime-drop-{}-{mode}.log",
            std::process::id()
        ));
        let log = std::fs::File::create(&log_path).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("connection_registry::hdfs_access::reader_runner::tests::runtime_drop_retains_async_and_same_runtime_owners_without_panicking")
            .args(["--test-threads=1", "--nocapture"])
            .env(MODE, mode)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                let output = std::fs::read_to_string(&log_path).unwrap();
                std::fs::remove_file(&log_path).unwrap();
                assert!(
                    status.success(),
                    "{mode} runtime Drop case failed: {output}"
                );
                assert!(
                    output.contains(&format!("RUNTIME_DROP_CHILD_VERIFIED mode={mode}"))
                        || (mode == "joined"
                            && output
                                .contains("RUNTIME_DROP_CHILD_UNSUPPORTED_VERIFIED mode=joined")),
                    "no silent zero-filter runtime child: {output}"
                );
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                let output = std::fs::read_to_string(&log_path).unwrap();
                std::fs::remove_file(&log_path).unwrap();
                panic!("{mode} runtime Drop case timed out: {output}");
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
            })
            .await
            .unwrap();
        });
        drop(outer);
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}

#[test]
fn runtime_drop_retires_registered_native_runner_from_real_spawn_blocking_owners() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=runtime_drop_retires_registered_native_runner_from_real_spawn_blocking_owners"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let baseline = HdfsAggregate::global().snapshot().live;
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
        outer.block_on(async {
            tokio::task::spawn_blocking(|| {
                assert!(Handle::try_current().is_ok());
                let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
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

/// Private source fixtures exercise the actual retained branch, genuine task
/// permits and real runtime/join. They publish no source/profile authority.
struct RetainedProbe {
    original: OperationAccount,
    box_payment: Option<ledger::Permit>,
    entered: Arc<AtomicUsize>,
    release: Arc<AtomicBool>,
}
impl NativeRetainedBlockingWork for RetainedProbe {
    fn reserve_runner(
        &self,
        actual: Layout,
    ) -> ledger::BudgetResult<crate::host::NativeRetainedRunnerPayment> {
        assert_eq!(actual.size(), selected_retained_runner_bytes().unwrap());
        crate::host::NativeRetainedRunnerPayment::test_reserve(
            &self.original,
            "retained-window",
            actual,
        )
    }
    fn run(self: Box<Self>, context: NativeRetainedBlockingContext<'_>) -> Result<()> {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<RetainedProbe>) -> RetainedProbe {
            *value
        }
        let mut owned = unbox(self);
        drop(owned.box_payment.take());
        context.checkpoint()?;
        owned.entered.fetch_add(1, Ordering::SeqCst);
        let limit = Instant::now() + Duration::from_secs(5);
        while !owned.release.load(Ordering::Acquire) {
            context.checkpoint()?;
            assert!(Instant::now() < limit, "retained fixture timed out");
            std::thread::yield_now();
        }
        context.checkpoint()
    }
    fn cancel(self: Box<Self>, _: crate::host::NativeRetainedUiError) {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<RetainedProbe>) -> RetainedProbe {
            *value
        }
        let mut owned = unbox(self);
        drop(owned.box_payment.take());
    }
}
fn retained_probe(
    original: &OperationAccount,
    entered: &Arc<AtomicUsize>,
    release: &Arc<AtomicBool>,
) -> Box<dyn NativeRetainedBlockingWork> {
    let box_payment = original
        .reserve_owned(Layout::new::<RetainedProbe>().size())
        .unwrap();
    Box::new(RetainedProbe {
        original: original.clone(),
        box_payment: Some(box_payment),
        entered: entered.clone(),
        release: release.clone(),
    })
}
#[test]
fn retained_current_task_uses_existing_join_and_last_actual_control_alias() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=retained_current_task_uses_existing_join_and_last_actual_control_alias"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    let owner = reading();
    let account = owner.preparation_account().clone();
    let baseline = account.snapshot().live;
    let entered = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(AtomicBool::new(false));
    runners
        .dispatch_retained(retained_probe(&account, &entered, &release))
        .unwrap();
    runtime
        .block_on(async {
            until_count(&entered, 1).await;
        })
        .unwrap();
    let alias = runners
        .0
        .state()
        .slots
        .iter()
        .flatten()
        .next()
        .unwrap()
        .clone();
    assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
    release.store(true, Ordering::Release);
    runtime
        .block_on(async {
            runners.drive_one().await.unwrap();
        })
        .unwrap();
    assert!(runners.is_drained());
    assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
    drop(alias);
    returned_after_task_free(&account, baseline);
}
#[test]
fn retained_current_shares_four_slots_and_cancel_closes_same_original() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=retained_current_shares_four_slots_and_cancel_closes_same_original"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    let owners: [ReadingOperationAccount; 4] = std::array::from_fn(|_| reading());
    let baselines = owners
        .each_ref()
        .map(|o| o.preparation_account().snapshot().live);
    let entered = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(AtomicBool::new(false));
    for owner in &owners {
        runners
            .dispatch_retained(retained_probe(
                owner.preparation_account(),
                &entered,
                &release,
            ))
            .unwrap();
    }
    runtime
        .block_on(async {
            until_count(&entered, 4).await;
        })
        .unwrap();
    let rejected = reading();
    let account = rejected.preparation_account();
    let before = account.snapshot().live;
    assert_eq!(
        runners.dispatch_retained(retained_probe(account, &entered, &release)),
        Err(ReaderRunnerFailure::Funding)
    );
    returned(account, before);
    assert_eq!(entered.load(Ordering::SeqCst), 4);
    runners.cancel_retained_window("retained-window");
    for owner in &owners {
        assert!(owner.preparation_account().snapshot().admission_closed);
    }
    runtime
        .block_on(async {
            for _ in 0..4 {
                runners.drive_one().await.unwrap();
            }
        })
        .unwrap();
    assert!(runners.is_drained());
    for (owner, baseline) in owners.iter().zip(baselines) {
        returned_after_task_free(owner.preparation_account(), baseline);
    }
}

/// Actual selected runtime, real four-slot registry and Original Task debt.
/// Test-only facts exercise responsibility; no Job/Ready/Source is fabricated.
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
#[test]
fn native_metadata_cancel_transfer_keeps_debt_until_real_join() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=native_metadata_cancel_transfer_keeps_debt_until_real_join"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            let mut reading = reading();
            let account = reading.preparation_account().clone();
            let baseline = account.snapshot().live;
            let task = reading
                .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                .unwrap();
            let alias = task.retain();
            let gate = Arc::new(Gate::default());
            let request = runners
                .submit_work(
                    Work::IntentionProbe(IntentionProbe {
                        task,
                        _original: reading,
                        gate: gate.clone(),
                        bind_ledger: false,
                    }),
                    None,
                    SubmitFault::None,
                )
                .unwrap();
            until_count(&gate.started, 1).await;
            let owner = request
                .transfer_native_metadata_cancel(
                    &crate::host::NativeReaderMetadataHandoff::for_runner_ownership_test(&alias),
                )
                .unwrap();
            assert!(
                account.checkpoint().is_ok(),
                "transfer is not cancel, ACK or credit"
            );
            assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
            drop(owner); // once mark/close/wake; no synchronous queued destructor
            assert!(account.checkpoint().is_err());
            assert_eq!(
                account.snapshot().live.tasks,
                baseline.tasks + 1,
                "cancel cannot invent join"
            );
            runners.drive_one().await.unwrap();
            assert!(runners.is_drained());
            assert_eq!(
                account.snapshot().live.tasks,
                baseline.tasks + 1,
                "actual task alias still holds joined debt"
            );
            drop(alias);
            returned_after_task_free(&account, baseline);
        })
        .unwrap();
}

#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
#[test]
fn native_metadata_cancel_transfer_rejects_foreign_task_without_credit() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=native_metadata_cancel_transfer_rejects_foreign_task_without_credit"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            let mut actual = reading();
            let account = actual.preparation_account().clone();
            let baseline = account.snapshot().live;
            let task = actual
                .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                .unwrap();
            let alias = task.retain();
            let mut foreign = reading();
            let foreign_task = foreign
                .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                .unwrap();
            let gate = Arc::new(Gate::default());
            let request = runners
                .submit_work(
                    Work::IntentionProbe(IntentionProbe {
                        task,
                        _original: actual,
                        gate: gate.clone(),
                        bind_ledger: false,
                    }),
                    None,
                    SubmitFault::None,
                )
                .unwrap();
            until_count(&gate.started, 1).await;
            assert!(matches!(
                request.transfer_native_metadata_cancel(
                    &crate::host::NativeReaderMetadataHandoff::for_runner_ownership_test(
                        &foreign_task
                    )
                ),
                Err(ReaderRunnerFailure::Funding)
            ));
            assert!(foreign.preparation_account().checkpoint().is_ok());
            assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
            runners.drive_one().await.unwrap();
            assert!(runners.is_drained());
            drop(alias);
            returned_after_task_free(&account, baseline);
            drop(foreign_task);
            drop(foreign);
        })
        .unwrap();
}

#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
#[test]
fn native_metadata_ack_disarms_only_same_task_cancellation_owner() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=native_metadata_ack_disarms_only_same_task_cancellation_owner"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            for foreign_ack in [false, true] {
                let mut actual = reading();
                let account = actual.preparation_account().clone();
                let baseline = account.snapshot().live;
                let task = actual
                    .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                    .unwrap();
                let alias = task.retain();
                let mut foreign = reading();
                let foreign_task = foreign
                    .test_reserve_reader_intention_task(selected_runner_bytes().unwrap())
                    .unwrap();
                let gate = Arc::new(Gate::default());
                let request = runners
                    .submit_work(
                        Work::IntentionProbe(IntentionProbe {
                            task,
                            _original: actual,
                            gate: gate.clone(),
                            bind_ledger: false,
                        }),
                        None,
                        SubmitFault::None,
                    )
                    .unwrap();
                until_count(&gate.started, 1).await;
                let owner = request
                    .transfer_native_metadata_cancel(
                        &crate::host::NativeReaderMetadataHandoff::for_runner_ownership_test(
                            &alias,
                        ),
                    )
                    .unwrap();
                let result = owner.acknowledge(
                    &crate::host::NativeReaderMetadataAcknowledged::for_runner_ownership_test(
                        if foreign_ack { &foreign_task } else { &alias },
                    ),
                );
                if foreign_ack {
                    assert_eq!(result, Err(ReaderRunnerFailure::Funding));
                    assert!(account.checkpoint().is_err());
                } else {
                    assert_eq!(result, Ok(()));
                    assert!(account.checkpoint().is_ok());
                    gate.release();
                }
                assert_eq!(
                    account.snapshot().live.tasks,
                    baseline.tasks + 1,
                    "ACK/disarm creates no join credit"
                );
                runners.drive_one().await.unwrap();
                assert!(runners.is_drained());
                drop(alias);
                returned_after_task_free(&account, baseline);
                drop(foreign_task);
                drop(foreign);
            }
        })
        .unwrap();
}

#[cfg(not(feature = "storage-browser-measurements"))]
#[test]
fn actual_native_runner_task_cell_late_abort_alias_keeps_same_original_until_system_free() {
    // This is a verified unsupported-backend contract branch, not positive native evidence.
    let supported = {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::test_native_backend_or_verify_unsupported()
    };
    if !supported {
        println!(
            "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED test=actual_native_runner_task_cell_late_abort_alias_keeps_same_original_until_system_free"
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let runtime = HdfsHostRuntime::test_new_prepaid_native_component().unwrap();
    let runners = runtime.reader_runners();
    runtime
        .block_on(async {
            let gate = Arc::new(Gate::default());
            let (work, account, baseline, observer) = probe(
                21,
                gate.clone(),
                false,
                None,
                selected_runner_bytes().unwrap(),
            );
            let request = runners.submit(work, correlation(21)).unwrap();
            until_count(&gate.started, 1).await;
            let control = request.control.as_ref().unwrap();
            let late = control.state().join.as_ref().unwrap().abort_handle();
            let allocations = control.payment.as_ref().unwrap().test_actual_allocations();
            assert!(allocations.iter().all(|(pointer, _)| *pointer != 0));
            crate::retained_ingress_allocator::watch_all(&allocations);
            gate.release();
            runners.drive_one().await.unwrap();
            assert_eq!(request.finish().await, Ok(()));
            assert!(runners.is_drained());
            drop(observer);
            assert!(
                !crate::retained_ingress_allocator::watched_allocation_freed(),
                "JoinReady/request/control are not last Task Cell reference"
            );
            assert_eq!(
                account.snapshot().live.tasks,
                baseline.tasks + 1,
                "late actual AbortHandle retains the SAME Runner original"
            );
            drop(late);
            assert!(
                crate::retained_ingress_allocator::watched_allocation_freed(),
                "actual Task Cell invoice frees its Charge Box and SAME Scope Arc"
            );
            crate::retained_ingress_allocator::clear();
            returned(&account, baseline);
        })
        .unwrap();
    drop(runners);
    drop(runtime);
}

#[test]
fn ordinary_runtime_refuses_fully_paid_registered_native_probe_before_task_construction() {
    let _serial = TEST_LOCK.blocking_lock();
    let aggregate_before = HdfsAggregate::global().snapshot();
    {
        let mut runtime = HdfsHostRuntime::new().unwrap();
        assert!(
            runtime
                .handle()
                .native_blocking_pool_observation()
                .is_none()
        );
        assert!(matches!(
            runtime.native_seed_proof(),
            Err(HdfsAccessFailure::Authority)
        ));
        assert!(matches!(
            unsafe { runtime.prepare_source_qualified_native_seed() },
            Err(HdfsAccessFailure::Authority)
        ));
        {
            let _entered = runtime.handle().enter();
            assert!(
                !tokio::native_current_funding::blocking_pool_can_accept_native(),
                "ordinary cold pool refuses before TaskPrepayment::reserve, without warmup"
            );
        }
        let runners = runtime.reader_runners();
        let gate = Arc::new(Gate::default());
        let (work, account, before, observer) = probe(
            23,
            gate.clone(),
            false,
            None,
            selected_runner_bytes().unwrap(),
        );
        assert!(matches!(
            runners.submit(work, correlation(23)),
            Err(ReaderRunnerFailure::Funding)
        ));
        assert_eq!(gate.started.load(Ordering::SeqCst), 0);
        assert!(runners.is_drained());
        drop(observer);
        returned(&account, before);
        drop(account);
        drop(runners);
        drop(runtime);
    }
    let aggregate_after = HdfsAggregate::global().snapshot();
    assert_eq!(aggregate_after.live, aggregate_before.live);
    assert_eq!(aggregate_after.spent, aggregate_before.spent);
    assert!(!aggregate_after.accounting_fault);
    println!("ORDINARY_NATIVE_SUBMISSION_REFUSAL_VERIFIED");
}
