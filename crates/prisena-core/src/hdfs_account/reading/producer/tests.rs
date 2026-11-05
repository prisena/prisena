//! Pure original-ledger transitions. Private retirement calls stand for the
//! already verified native facts; no successful qualification, Reader, fake
//! joined producer or remote Source/Job constructor is supplied.
use super::*;
use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
use prisena_format_plugin_contract::hdfs_reader::Operation;
use std::time::{Duration, Instant};

fn new_reading(class: Operation) -> ReadingOperationAccount {
    let start = Instant::now();
    HdfsAggregate::global()
        .begin_reading_operation(
            FrozenReadingOperation::freeze(
                start,
                start + Duration::from_nanos(class.wall_nanos()),
                Budget {
                    operation: class,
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
                },
            )
            .unwrap(),
        )
        .unwrap()
}
fn future() -> Live {
    Live {
        bytes: 8192,
        ipc_bytes: 4096,
        queued_operations: 1,
        ..Live::default()
    }
}
fn correlation() -> Correlation {
    Correlation {
        launch_nonce: [1; 32],
        reader_epoch: [2; 32],
        format_worker_epoch: [3; 32],
        format_worker_readiness: [4; 32],
        job: [5; 32],
        connection: [6; 32],
        binding: [7; 32],
        source: [8; 32],
        source_readiness: [9; 32],
        witness_fingerprint: [10; 32],
        credential_generation: [11; 32],
        funding_partition: [12; 32],
        connection_revision: 1,
    }
}

#[test]
fn one_pre_submit_task_and_future_control_are_reserved_once_per_real_reading_operation() {
    let _serial = TEST_LOCK.blocking_lock();
    for class in [
        Operation::Open,
        Operation::Preview,
        Operation::Query,
        Operation::Detail,
    ] {
        let mut first = new_reading(class);
        let mut later = new_reading(class);
        let a = first.preparation_account().clone();
        let b = later.preparation_account().clone();
        let baseline_a = a.snapshot().live;
        let baseline_b = b.snapshot().live;
        let p = first.prepay_format_producer(future()).unwrap();
        let q = later.prepay_format_producer(future()).unwrap();
        assert_eq!(a.snapshot().live.tasks, baseline_a.tasks + 1);
        assert_eq!(
            a.snapshot().live.queued_operations,
            baseline_a.queued_operations + 1
        );
        assert_eq!(b.snapshot().live.tasks, baseline_b.tasks + 1);
        assert_eq!(a.snapshot().live.retained_bytes, baseline_a.retained_bytes);
        assert!(matches!(
            first.prepay_format_producer(future()),
            Err(BudgetFailure::Closed)
        ));
        drop(p);
        drop(q);
        assert_eq!(a.snapshot().live, baseline_a);
        assert_eq!(b.snapshot().live, baseline_b);
        assert!(
            matches!(
                first.prepay_format_producer(future()),
                Err(BudgetFailure::Closed)
            ),
            "freeing unused backing cannot mint a second producer for this same operation"
        );
    }
}

#[test]
fn readiness_moves_the_exact_task_without_refund_second_task_or_fictitious_join() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = new_reading(Operation::Open);
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading.prepay_format_producer(future()).unwrap();
    let import_keeper = producer.retain();
    producer.dispatch_possible().unwrap();
    let before = original.snapshot().live;
    let binding = correlation();
    let control = producer
        .control_transfer_inner(&original, 8192, 4096)
        .unwrap()
        .commit(binding);
    assert_eq!(original.snapshot().live, before);
    let task = producer
        .work_transfer(&original, &binding)
        .unwrap()
        .commit();
    assert!(task.belongs_to(&original));
    assert_eq!(task.claim().tasks, 1);
    assert_eq!(
        original.snapshot().live,
        before,
        "ownership move changes neither live nor task count"
    );
    assert!(matches!(
        producer.work_transfer(&original, &binding),
        Err(BudgetFailure::InvalidClaim)
    ));
    import_keeper.record_retired().unwrap();
    assert_eq!(
        original.snapshot().live.tasks,
        baseline.tasks + 1,
        "Import's actual retirement cannot return WORK's moved task"
    );
    drop(producer);
    drop(import_keeper);
    assert_eq!(original.snapshot().live.tasks, baseline.tasks + 1);
    drop(task); // verified WORK retirement in this private ledger fixture
    drop(control); // separately verified Format receiver destruction
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn future_worker_sender_moves_once_and_outlives_import_join_and_host_control() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = new_reading(Operation::Open);
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading
        .prepay_format_producer_with_worker(future(), Some(2048))
        .unwrap();
    let keeper = producer.retain();
    producer.dispatch_possible().unwrap();
    let paid = original.snapshot().live;
    let control = producer
        .control_transfer_inner(&original, 8192, 4096)
        .unwrap()
        .commit(correlation());
    let worker = control
        .worker
        .expect("distinct original Worker sender permit");
    assert!(worker.belongs_to(&original));
    assert_eq!(worker.claim().ipc_bytes, 2048);
    assert_eq!(
        original.snapshot().live,
        paid,
        "move creates no credit or debit"
    );
    assert!(matches!(
        producer.control_transfer_inner(&original, 8192, 4096),
        Err(BudgetFailure::InvalidClaim)
    ));
    keeper.record_retired().unwrap(); // genuine never-partitioned cleanup in this ledger fixture
    drop((keeper, producer));
    assert_eq!(original.snapshot().live.tasks, baseline.tasks);
    drop(control.host); // physically retired Host receiver, separately from Worker
    assert_eq!(
        original.snapshot().live.ipc_bytes,
        baseline.ipc_bytes + 2048
    );
    drop(worker); // private stand-in for the real Worker sender's physical retirement
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn wrong_account_or_correlation_cannot_consume_the_original_task() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = new_reading(Operation::Preview);
    let foreign = new_reading(Operation::Preview);
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading.prepay_format_producer(future()).unwrap();
    producer.dispatch_possible().unwrap();
    let binding = correlation();
    let control = producer
        .control_transfer_inner(&original, 8192, 4096)
        .unwrap()
        .commit(binding);
    let paid = original.snapshot().live;
    assert!(matches!(
        producer.work_transfer(foreign.preparation_account(), &binding),
        Err(BudgetFailure::InvalidClaim)
    ));
    let mut wrong = binding;
    wrong.connection_revision += 1;
    assert!(matches!(
        producer.work_transfer(&original, &wrong),
        Err(BudgetFailure::InvalidClaim)
    ));
    assert_eq!(original.snapshot().live, paid);
    producer.record_retired().unwrap();
    assert!(matches!(
        producer.work_transfer(&original, &binding),
        Err(BudgetFailure::InvalidClaim)
    ));
    drop(producer);
    drop(control);
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn actual_never_registered_retirement_releases_task_without_a_join_and_keeps_control_separate() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = new_reading(Operation::Detail);
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading.prepay_format_producer(future()).unwrap();
    let receiver_keeper = producer.retain();
    producer.dispatch_possible().unwrap();
    original.close_admission();
    // The private transition represents the opaque native never-registered/
    // partial-owner destruction fact, not merely a Rejected ACK or last Drop.
    producer.record_retired().unwrap();
    assert_eq!(original.snapshot().live.tasks, baseline.tasks);
    assert_eq!(
        original.snapshot().live.queued_operations,
        baseline.queued_operations + 1
    );
    drop(producer);
    assert_eq!(
        original.snapshot().live.queued_operations,
        baseline.queued_operations + 1
    );
    drop(receiver_keeper);
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn real_epoch_exit_resolves_unknown_supervision_after_genuine_retirement() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = new_reading(Operation::Open);
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading.prepay_format_producer(future()).unwrap();
    producer.dispatch_possible().unwrap();
    producer.unresolved();
    assert!(matches!(
        producer.record_retired(),
        Err(BudgetFailure::Closed)
    ));
    assert_eq!(original.snapshot().live.tasks, baseline.tasks + 1);
    // Private pure-ledger stand-in for the role-bound sole-waiter fact.
    producer.record_epoch_retired().unwrap();
    assert_eq!(original.snapshot().live.tasks, baseline.tasks);
    drop(producer);
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn lost_or_poisoned_producer_ownership_retains_actual_task_and_future_control_debt() {
    const MODE: &str = "PRISENA_FORMAT_PRODUCER_LOSS_TEST";
    if let Some(mode) = std::env::var_os(MODE) {
        let _serial = TEST_LOCK.blocking_lock();
        let mut reading = new_reading(Operation::Open);
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let producer = reading
            .prepay_format_producer_with_worker(future(), Some(2048))
            .unwrap();
        producer.dispatch_possible().unwrap();
        if mode == "poison" {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _guard = producer.0.state.as_ref().unwrap().lock().unwrap();
                panic!("fictitious producer state corruption");
            }));
            assert!(matches!(
                producer.record_epoch_retired(),
                Err(BudgetFailure::Accounting)
            ));
        } else {
            producer.unresolved();
        }
        drop(producer);
        assert_eq!(original.snapshot().live.tasks, baseline.tasks + 1);
        assert_eq!(
            original.snapshot().live.queued_operations,
            baseline.queued_operations + 1
        );
        assert_eq!(
            original.snapshot().live.ipc_bytes,
            baseline.ipc_bytes + future().ipc_bytes + 2048
        );
        assert!(!original.snapshot().accounting_fault);
        return;
    }
    for mode in ["lost", "poison"] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hdfs_account::reading::producer::tests::lost_or_poisoned_producer_ownership_retains_actual_task_and_future_control_debt", "--test-threads=1"])
            .env(MODE, mode).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "isolated {mode} debt case");
                break;
            }
            if Instant::now() >= until {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("isolated debt case timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
