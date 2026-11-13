//! Accounting tests only. Private retirement calls stand in for already verified
//! physical facts; no platform qualification, process or source caller is faked.
use super::*;
use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
use crate::hdfs_account::reading::{FrozenReadingOperation, ReadEscrowPlan};
use crate::hdfs_account::{HdfsAggregate, OperationAccount};
use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
use std::time::{Duration, Instant};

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
fn fixture_claims() -> [Live; 3] {
    [
        Live {
            bytes: 8192,
            ipc_bytes: 4096,
            readers: 1,
            ..Live::default()
        },
        Live {
            bytes: 8192,
            ipc_bytes: 4096,
            tasks: 1,
            queued_operations: 1,
            ..Live::default()
        },
        Live {
            bytes: 4096,
            ipc_bytes: 1024,
            queued_operations: 1,
            ..Live::default()
        },
    ]
}
fn plan() -> ReadEscrowPlan {
    ReadEscrowPlan {
        reader_crypto_bytes: 1024 * 1024,
        reader_noncrypto_bytes: 7 * 1024 * 1024,
        format_bytes: 64 * 1024,
        format_work_bytes: 1024,
        format_work_ipc_bytes: 512,
        quarantine_bytes: 64 * 1024,
        quarantine_ipc_bytes: 0,
        control_bytes: 8192,
        reader_ipc_bytes: 1024 * 1024,
        format_ipc_bytes: 32 * 1024,
        reader_tasks: 2,
        format_tasks: 0,
        control_tasks: 0,
        reader_queues: 2,
        format_queues: 0,
        control_queues: 0,
        datanode_attempts: 1,
    }
}
fn hold(reading: &ReadingOperationAccount) -> NativeReaderStartupHold {
    // Private pure-ledger seam, not SelectedNativeStartupQualification.
    reading
        .reserve_native_domains(correlation(), fixture_claims())
        .unwrap()
}
fn assert_baseline(account: &OperationAccount, baseline: Live) {
    assert_eq!(account.snapshot().live, baseline);
    assert!(!account.snapshot().accounting_fault);
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}

#[test]
fn native_q_ipc_and_work_output_ipc_remain_disjoint_until_their_real_domains_retire() {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let hold = hold(&reading);
    let runner = hold.begin_runner().unwrap();
    let process = hold.begin_process().unwrap();
    let mut requested = plan();
    requested.quarantine_ipc_bytes = requested.quarantine_bytes;
    let budget = reading.frozen().requested_reader_budget();
    let escrow = reading
        .into_escrow_after_startup(correlation(), requested, hold.debit())
        .unwrap();
    let values = hold.begin_values_delivery().unwrap();
    {
        let state = hold.native().state();
        assert_eq!(
            state.domains[WORK].payments[0]
                .as_ref()
                .unwrap()
                .claim()
                .ipc_bytes,
            requested.format_work_ipc_bytes
        );
        assert_eq!(
            state.domains[VALUES].payments[0]
                .as_ref()
                .unwrap()
                .claim()
                .ipc_bytes,
            requested.format_ipc_bytes - requested.format_work_ipc_bytes
        );
        assert_eq!(
            state.domains[VALUES].payments[1]
                .as_ref()
                .unwrap()
                .claim()
                .ipc_bytes,
            requested.quarantine_ipc_bytes
        );
    }
    retire(&values.debit, WORK, &correlation()).unwrap();
    hold.retire(PROCESS, &correlation()).unwrap();
    retire(&runner.debit, RUNNER, &correlation()).unwrap();
    let late = original.snapshot().live;
    assert!(
        late.ipc_bytes
            >= requested.quarantine_ipc_bytes + requested.format_ipc_bytes
                - requested.format_work_ipc_bytes
    );
    retire(&values.debit, VALUES, &correlation()).unwrap();
    let released = original.snapshot().live;
    assert_eq!(
        late.ipc_bytes - released.ipc_bytes,
        requested.quarantine_ipc_bytes + requested.format_ipc_bytes
            - requested.format_work_ipc_bytes
    );
    values.retire_control(&correlation()).unwrap();
    drop((values, escrow, process, runner, hold));
    assert_baseline(&original, baseline);
    let mut invalid = requested;
    invalid.format_ipc_bytes = invalid.format_bytes + 1;
    assert!(matches!(
        invalid.claims(budget),
        Err(BudgetFailure::InvalidClaim)
    ));
}

#[test]
fn native_startup_is_atomic_and_never_uses_wire_budget_as_payment() {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let mut invalid = fixture_claims();
    invalid[STARTUP_SETTLEMENT].readers = 1;
    assert!(matches!(
        reading.reserve_native_domains(correlation(), invalid),
        Err(BudgetFailure::InvalidClaim)
    ));
    assert_baseline(&original, baseline);
    let mut too_large = fixture_claims();
    too_large[RUNNER].bytes = 128 * 1024 * 1024;
    assert!(matches!(
        reading.reserve_native_domains(correlation(), too_large),
        Err(BudgetFailure::Limit)
    ));
    assert_baseline(&original, baseline);
    let mut wrong = correlation();
    wrong.job = [0; 32];
    assert!(matches!(
        reading.reserve_native_domains(wrong, fixture_claims()),
        Err(BudgetFailure::InvalidClaim)
    ));
    assert_baseline(&original, baseline);
    let local = hold(&reading);
    assert_eq!(original.snapshot().live.readers, baseline.readers + 1);
    assert!(matches!(
        reading.reserve_native_domains(correlation(), fixture_claims()),
        Err(BudgetFailure::Closed)
    ));
    drop(local);
    assert_baseline(&original, baseline);
    assert!(
        matches!(
            reading.reserve_native_domains(correlation(), fixture_claims()),
            Err(BudgetFailure::Closed)
        ),
        "successful native reservation burns this original Job attempt even without dispatch"
    );
}

#[test]
fn pre_submit_task_and_future_control_move_into_native_domains_without_second_debit() {
    let _serial = TEST_LOCK.blocking_lock();
    let mut reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let producer = reading
        .prepay_format_producer_with_worker(fixture_claims()[STARTUP_SETTLEMENT], Some(1024))
        .unwrap();
    producer.dispatch_possible().unwrap();
    let transfer = producer
        .test_control_transfer(&original, 4096, 1024)
        .unwrap();
    let hold = reading
        .reserve_native_domains_prepaid(correlation(), fixture_claims(), Some(transfer))
        .unwrap();
    let startup_live = original.snapshot().live;
    assert_eq!(
        startup_live.tasks,
        baseline.tasks + 2,
        "only original producer and runner"
    );
    assert_eq!(
        startup_live.queued_operations,
        baseline.queued_operations + 2,
        "future Format control moved, not reserved twice"
    );
    let runner = hold.begin_runner().unwrap();
    let process = hold.begin_process().unwrap();
    let mut requested = plan();
    requested.format_tasks = 1;
    let escrow = reading
        .into_escrow_with_prepaid_producer(correlation(), requested, hold.debit(), &producer)
        .unwrap();
    assert_eq!(
        original.snapshot().live.tasks,
        startup_live.tasks + usize::from(requested.reader_tasks)
    );
    {
        let state = hold.native().state();
        assert!(
            state.domains[WORK].attempted,
            "the original producer can already be remote before partition"
        );
        assert_eq!(
            state.domains[WORK].payments[1]
                .as_ref()
                .unwrap()
                .claim()
                .tasks,
            1
        );
        assert_eq!(
            state.domains[WORK].payments[0]
                .as_ref()
                .unwrap()
                .claim()
                .tasks,
            0
        );
        let worker = state.domains[SETTLEMENT_CONTROL].payments[1]
            .as_ref()
            .expect("independent future Worker Format sender permit");
        assert!(worker.belongs_to(&original));
        assert_eq!(worker.claim().ipc_bytes, 1024);
    }
    let values = hold.prepare_values_settlement().unwrap();
    values.begin_receiver(512, 128).unwrap();
    assert!(
        !hold.native().state().domains[VALUES].attempted,
        "allocating a receiver is not a payload/partition dispatch"
    );
    hold.format_dispatch_possible().unwrap();
    assert!(matches!(
        hold.format_dispatch_possible(),
        Err(BudgetFailure::Closed)
    ));
    producer.test_record_retired().unwrap(); // actual Import join in this private ledger fixture
    assert!(hold.native().state().domains[WORK].retired);
    let joined = original.snapshot().live;
    assert_eq!(
        joined.tasks,
        baseline.tasks + 1 + usize::from(requested.reader_tasks)
    );
    values.record_import_work_retired().unwrap(); // independent genuine Format/Import join is idempotent
    assert_eq!(original.snapshot().live, joined);
    assert_eq!(
        hold.native().state().domains[SETTLEMENT_CONTROL].payments[1]
            .as_ref()
            .unwrap()
            .claim()
            .ipc_bytes,
        1024,
        "Import join leaves the SAME future Worker sender debit held by Format"
    );
    hold.retire(PROCESS, &correlation()).unwrap();
    hold.retire(RUNNER, &correlation()).unwrap();
    assert_eq!(original.snapshot().live.tasks, baseline.tasks);
    retire(&values.debit, VALUES, &correlation()).unwrap();
    let before_control = original.snapshot().live;
    values.retire_control(&correlation()).unwrap();
    assert!(before_control.ipc_bytes >= original.snapshot().live.ipc_bytes + 1024);
    drop(values);
    drop(runner);
    drop(process);
    drop(escrow);
    drop(hold);
    drop(producer);
    assert_baseline(&original, baseline);
}

#[test]
fn future_epoch_proof_backing_must_fit_the_original_format_control_share_before_receiver_allocation()
 {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    type Sink = crate::hdfs_reader_export::FormatRetirementSink;
    let required = Sink::requested_control_bytes().unwrap();
    let future_box =
        prisena_format_plugin_host::RetirementNode::<Sink>::epoch_proof_layout().size();
    let mut claims = fixture_claims();
    claims[STARTUP_SETTLEMENT].bytes = required - future_box;
    let hold = reading
        .reserve_native_domains(correlation(), claims)
        .unwrap();
    let runner = hold.begin_runner().unwrap();
    let process = hold.begin_process().unwrap();
    let escrow = reading
        .into_escrow_after_startup(correlation(), plan(), hold.debit())
        .unwrap();
    let receiver = hold.prepare_values_settlement().unwrap();
    let before = original.snapshot().live;
    assert!(matches!(
        receiver.begin_receiver(required, 0),
        Err(BudgetFailure::Limit)
    ));
    assert_eq!(original.snapshot().live, before);
    assert!(
        !hold.native().state().domains[SETTLEMENT_CONTROL].attempted,
        "a missing future proof payment refuses before receiver backing/attempt"
    );
    // All fixture domains are unused: no notification, FD, payload or native
    // peer was constructed, so this pure ledger cleanup does not mint a proof.
    hold.retire(PROCESS, &correlation()).unwrap();
    hold.retire(RUNNER, &correlation()).unwrap();
    drop(receiver);
    drop(escrow);
    drop(process);
    drop(runner);
    drop(hold);
    assert_baseline(&original, baseline);
}

#[test]
fn work_subdivision_is_inside_the_same_original_format_claim() {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot();
    let budget = reading.frozen().requested_reader_budget();
    let complete = plan();
    let claims = complete.claims(budget).unwrap();
    assert_eq!(claims[2].bytes, complete.format_bytes);
    assert_eq!(claims[2].ipc_bytes, complete.format_ipc_bytes);
    for case in 0..4 {
        let mut invalid = complete;
        match case {
            0 => invalid.format_work_bytes = 0,
            1 => invalid.format_work_bytes = invalid.format_bytes,
            2 => invalid.format_work_ipc_bytes = invalid.format_work_bytes + 1,
            _ => invalid.format_work_ipc_bytes = invalid.format_ipc_bytes + 1,
        }
        assert!(matches!(
            invalid.claims(budget),
            Err(BudgetFailure::InvalidClaim)
        ));
        assert_eq!(original.snapshot().live, baseline.live);
        assert_eq!(original.snapshot().spent, baseline.spent);
        assert_eq!(original.snapshot().assigned, baseline.assigned);
    }
}

#[test]
fn actual_reader_retirement_returns_reader_nn_dn_and_crypto_while_late_values_remain() {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let hold = hold(&reading);
    let runner = hold.begin_runner().unwrap();
    let process = hold.begin_process().unwrap();
    let escrow = reading
        .into_escrow_after_startup(correlation(), plan(), hold.debit())
        .unwrap();
    assert!(escrow.prepaid_reader_budget().is_ok());
    let values = hold.begin_values_delivery().unwrap();
    assert!(matches!(
        hold.begin_values_delivery(),
        Err(BudgetFailure::Closed)
    ));
    assert_eq!(original.snapshot().live.readers, baseline.readers + 1);
    hold.retire(PROCESS, &correlation()).unwrap();
    let reaped = original.snapshot().live;
    assert_eq!(
        (
            reaped.readers,
            reaped.nn_channels,
            reaped.dn_attempts,
            reaped.kerberos_bytes
        ),
        (
            baseline.readers,
            baseline.nn_channels,
            baseline.dn_attempts,
            baseline.kerberos_bytes
        )
    );
    assert_eq!(
        reaped.tasks,
        baseline.tasks + 1,
        "only the still-unjoined runner remains"
    );
    assert!(matches!(
        escrow.prepaid_reader_budget(),
        Err(BudgetFailure::Closed)
    ));
    retire(&runner.debit, RUNNER, &correlation()).unwrap();
    retire(&values.debit, WORK, &correlation()).unwrap();
    drop(runner);
    drop(process);
    drop(escrow);
    drop(hold);
    let late = original.snapshot().live;
    assert_eq!(
        (late.readers, late.tasks),
        (baseline.readers, baseline.tasks)
    );
    assert_eq!(late.queued_operations, baseline.queued_operations + 1);
    assert!(late.bytes > baseline.bytes);
    retire(&values.debit, VALUES, &correlation()).unwrap();
    values.retire_control(&correlation()).unwrap();
    drop(values);
    assert_baseline(&original, baseline);
}

#[test]
fn work_values_and_local_settlement_retire_from_separate_original_facts() {
    let _serial = TEST_LOCK.blocking_lock();
    for values_first in [false, true] {
        let reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let hold = hold(&reading);
        let runner = hold.begin_runner().unwrap();
        let process = hold.begin_process().unwrap();
        let mut plan = plan();
        plan.format_tasks = 1;
        plan.format_queues = 1;
        let escrow = reading
            .into_escrow_after_startup(correlation(), plan, hold.debit())
            .unwrap();
        let values = hold.begin_values_delivery().unwrap();
        let paid = original.snapshot();
        assert_eq!(
            values.retire_control(&correlation()),
            Err(BudgetFailure::Closed)
        );
        assert_eq!(original.snapshot().live, paid.live);
        hold.retire(PROCESS, &correlation()).unwrap();
        retire(&runner.debit, RUNNER, &correlation()).unwrap();
        let before = original.snapshot().live;
        assert_eq!(before.tasks, baseline.tasks + 1);
        assert_eq!(before.queued_operations, baseline.queued_operations + 2);
        original.close_admission();
        if values_first {
            retire(&values.debit, VALUES, &correlation()).unwrap();
            assert_eq!(original.snapshot().live.tasks, baseline.tasks + 1);
            assert_eq!(
                values.retire_control(&correlation()),
                Err(BudgetFailure::Closed)
            );
        }
        retire(&values.debit, WORK, &correlation()).unwrap();
        assert_eq!(original.snapshot().live.tasks, baseline.tasks);
        assert_eq!(
            original.snapshot().live.queued_operations,
            baseline.queued_operations + 1
        );
        assert_eq!(
            retire(&values.debit, WORK, &correlation()),
            Err(BudgetFailure::Closed)
        );
        if !values_first {
            assert!(original.snapshot().live.bytes > baseline.bytes);
            assert_eq!(
                values.retire_control(&correlation()),
                Err(BudgetFailure::Closed)
            );
            retire(&values.debit, VALUES, &correlation()).unwrap();
        }
        // Neither remote fact can return the receiver's queue/control. Only
        // its own physical-retirement seam discharges that separate owner.
        assert_eq!(
            original.snapshot().live.queued_operations,
            baseline.queued_operations + 1
        );
        values.retire_control(&correlation()).unwrap();
        assert_eq!(
            original.snapshot().live.queued_operations,
            baseline.queued_operations
        );
        assert_eq!(original.snapshot().assigned, paid.assigned);
        assert_eq!(original.snapshot().spent, paid.spent);
        drop((values, escrow, process, runner, hold));
        assert_baseline(&original, baseline);
    }
}

#[test]
fn actual_format_epoch_reap_retires_only_remote_work_and_values() {
    let _serial = TEST_LOCK.blocking_lock();
    let reading = reading();
    let original = reading.preparation_account().clone();
    let baseline = original.snapshot().live;
    let hold = hold(&reading);
    let runner = hold.begin_runner().unwrap();
    let process = hold.begin_process().unwrap();
    let mut plan = plan();
    plan.format_tasks = 1;
    plan.format_queues = 1;
    let escrow = reading
        .into_escrow_after_startup(correlation(), plan, hold.debit())
        .unwrap();
    let values = hold.begin_values_delivery().unwrap();
    let before = original.snapshot().live;
    let mut wrong = correlation();
    wrong.format_worker_epoch = [90; 32];
    assert_eq!(
        values.record_format_epoch_reaped(&wrong),
        Err(BudgetFailure::InvalidClaim)
    );
    assert_eq!(original.snapshot().live, before);
    // Private accounting stand-in for an already authenticated actual native
    // process fact. It does not fabricate the public opaque Host proof.
    values.record_format_epoch_reaped(&correlation()).unwrap();
    let reaped = original.snapshot().live;
    assert_eq!(reaped.readers, before.readers);
    assert_eq!(reaped.nn_channels, before.nn_channels);
    assert_eq!(reaped.dn_attempts, before.dn_attempts);
    assert_eq!(reaped.tasks, before.tasks - 1);
    assert_eq!(reaped.queued_operations, before.queued_operations - 1);
    assert_eq!(
        values.record_format_epoch_reaped(&correlation()),
        Err(BudgetFailure::Closed)
    );
    assert_eq!(
        retire(&values.debit, VALUES, &correlation()),
        Err(BudgetFailure::Closed)
    );
    values.retire_control(&correlation()).unwrap();
    // Reader process and runner still need their separate physical facts.
    assert_eq!(original.snapshot().live.readers, baseline.readers + 1);
    hold.retire(PROCESS, &correlation()).unwrap();
    retire(&runner.debit, RUNNER, &correlation()).unwrap();
    drop((values, escrow, process, runner, hold));
    assert_baseline(&original, baseline);
}

#[test]
fn actual_format_epoch_is_once_only_after_independent_import_join_and_values_cleanup() {
    let _serial = TEST_LOCK.blocking_lock();
    for values_released in [false, true] {
        let mut reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let producer = reading
            .prepay_format_producer(fixture_claims()[STARTUP_SETTLEMENT])
            .unwrap();
        producer.dispatch_possible().unwrap();
        let transfer = producer
            .test_control_transfer(&original, 4096, 1024)
            .unwrap();
        let hold = reading
            .reserve_native_domains_prepaid(correlation(), fixture_claims(), Some(transfer))
            .unwrap();
        let runner = hold.begin_runner().unwrap();
        let process = hold.begin_process().unwrap();
        let mut requested = plan();
        requested.format_tasks = 1;
        let escrow = reading
            .into_escrow_with_prepaid_producer(correlation(), requested, hold.debit(), &producer)
            .unwrap();
        let values = hold.prepare_values_settlement().unwrap();
        values.begin_receiver(512, 128).unwrap();
        if values_released {
            hold.format_dispatch_possible().unwrap();
            // Private ledger stand-in for the independent authenticated fact.
            retire(&values.debit, VALUES, &correlation()).unwrap();
        }
        producer.test_record_retired().unwrap(); // genuine Import join, not handoff
        assert!(hold.native().state().domains[WORK].retired);
        let before = original.snapshot().live;
        values.record_format_epoch_reaped(&correlation()).unwrap();
        let reaped = original.snapshot().live;
        assert_eq!(reaped.tasks, before.tasks);
        assert_eq!(reaped.readers, before.readers);
        assert_eq!(reaped.queued_operations, before.queued_operations);
        assert!(hold.native().state().domains[VALUES].retired);
        if values_released {
            assert_eq!(reaped, before, "no domain can be refunded twice");
        } else {
            assert!(
                reaped.bytes < before.bytes,
                "unused VALUES retire on real epoch loss"
            );
        }
        assert_eq!(
            values.record_format_epoch_reaped(&correlation()),
            Err(BudgetFailure::Closed)
        );
        assert_eq!(original.snapshot().live, reaped);
        values.retire_control(&correlation()).unwrap();
        hold.retire(PROCESS, &correlation()).unwrap();
        retire(&runner.debit, RUNNER, &correlation()).unwrap();
        drop((values, escrow, process, runner, hold, producer));
        assert_baseline(&original, baseline);
    }
}

#[test]
fn retirement_facts_accept_either_order_and_wrong_or_replayed_facts_retire_nothing() {
    let _serial = TEST_LOCK.blocking_lock();
    for values_first in [false, true] {
        let reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let hold = hold(&reading);
        let runner = hold.begin_runner().unwrap();
        let process = hold.begin_process().unwrap();
        let escrow = reading
            .into_escrow_after_startup(correlation(), plan(), hold.debit())
            .unwrap();
        let values = hold.begin_values_delivery().unwrap();
        let paid = original.snapshot().live;
        let mut wrong = correlation();
        wrong.reader_epoch = [99; 32];
        assert_eq!(
            hold.retire(PROCESS, &wrong),
            Err(BudgetFailure::InvalidClaim)
        );
        assert_eq!(original.snapshot().live, paid);
        original.close_admission(); // authentic cleanup still works after admission closes
        if values_first {
            retire(&values.debit, VALUES, &correlation()).unwrap();
        }
        hold.retire(PROCESS, &correlation()).unwrap();
        assert_eq!(
            hold.retire(PROCESS, &correlation()),
            Err(BudgetFailure::Closed)
        );
        if !values_first {
            retire(&values.debit, VALUES, &correlation()).unwrap();
        }
        retire(&runner.debit, RUNNER, &correlation()).unwrap();
        retire(&values.debit, WORK, &correlation()).unwrap();
        values.retire_control(&correlation()).unwrap();
        drop((values, process, runner, escrow, hold));
        assert_baseline(&original, baseline);
    }
}

#[test]
fn runner_join_without_process_or_delivery_returns_only_unattempted_domains() {
    let _serial = TEST_LOCK.blocking_lock();
    for process_attempted in [false, true] {
        let reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let hold = hold(&reading);
        assert!(matches!(hold.begin_process(), Err(BudgetFailure::Closed)));
        let runner = hold.begin_runner().unwrap();
        assert!(matches!(hold.begin_runner(), Err(BudgetFailure::Closed)));
        let process = if process_attempted {
            Some(hold.begin_process().unwrap())
        } else {
            None
        };
        retire(&runner.debit, RUNNER, &correlation()).unwrap();
        assert!(matches!(hold.begin_process(), Err(BudgetFailure::Closed)));
        assert_eq!(
            original.snapshot().live.readers,
            baseline.readers + usize::from(process_attempted)
        );
        if process_attempted {
            hold.retire(PROCESS, &correlation()).unwrap();
        }
        drop((process, runner, hold));
        assert_baseline(&original, baseline);
    }
}

#[test]
fn four_real_reader_slots_are_not_held_by_completed_startup_aliases() {
    let _serial = TEST_LOCK.blocking_lock();
    let readings: Vec<_> = (0..5).map(|_| reading()).collect();
    let original = readings[0].preparation_account().clone();
    let baseline = original.snapshot().live;
    let retained: Vec<_> = readings[..4].iter().map(hold).collect();
    let paid = HdfsAggregate::global().snapshot().live;
    assert!(matches!(
        readings[4].reserve_native_domains(correlation(), fixture_claims()),
        Err(BudgetFailure::Limit)
    ));
    assert_eq!(HdfsAggregate::global().snapshot().live, paid);
    let runner = retained[0].begin_runner().unwrap();
    let process = retained[0].begin_process().unwrap();
    retained[0].retire(PROCESS, &correlation()).unwrap();
    let next = hold(&readings[4]); // rejected precommit did not burn the new Job attempt
    assert_eq!(
        HdfsAggregate::global().snapshot().live.readers,
        paid.readers
    );
    retire(&runner.debit, RUNNER, &correlation()).unwrap();
    drop((next, process, runner, retained));
    assert_baseline(&original, baseline);
}

#[test]
fn unknown_started_domains_retain_original_debts_in_an_isolated_process() {
    const MODE: &str = "PRISENA_NATIVE_STARTUP_DEBT_TEST";
    if std::env::var_os(MODE).is_some() {
        let _serial = TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let hold = hold(&reading);
        let runner = hold.begin_runner().unwrap();
        let process = hold.begin_process().unwrap();
        drop((runner, process, hold));
        assert_eq!(original.snapshot().live.readers, baseline.readers + 1);
        assert_eq!(original.snapshot().live.tasks, baseline.tasks + 1);
        assert!(original.snapshot().live.bytes > baseline.bytes);
        return;
    }
    let mut child=std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact").arg("hdfs_account::reading::startup::native::tests::unknown_started_domains_retain_original_debts_in_an_isolated_process")
        .arg("--test-threads=1").env(MODE,"lost")
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("startup debt child timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn local_unused_format_observer_keeps_control_until_actual_work_and_process_retire() {
    let _serial = TEST_LOCK.blocking_lock();
    for (dispatched, kind) in [
        (false, LocalUnusedReceiver::Uninstalled),
        (true, LocalUnusedReceiver::Uninstalled),
        (true, LocalUnusedReceiver::NeverSupplied),
    ] {
        let mut reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let producer = reading
            .prepay_format_producer_with_worker(fixture_claims()[STARTUP_SETTLEMENT], Some(1024))
            .unwrap();
        producer.dispatch_possible().unwrap();
        let transfer = producer
            .test_control_transfer(&original, 4096, 1024)
            .unwrap();
        let hold = reading
            .reserve_native_domains_prepaid(correlation(), fixture_claims(), Some(transfer))
            .unwrap();
        let runner = hold.begin_runner().unwrap();
        let process = hold.begin_process().unwrap();
        let mut requested = plan();
        requested.format_tasks = 1;
        let escrow = reading
            .into_escrow_with_prepaid_producer(correlation(), requested, hold.debit(), &producer)
            .unwrap();
        let values = hold.prepare_values_settlement().unwrap();
        values.begin_receiver(512, 128).unwrap();
        if dispatched {
            hold.format_dispatch_possible().unwrap();
        }
        let before = original.snapshot().live;
        let mut wrong = correlation();
        wrong.source[0] ^= 1;
        assert_eq!(
            values.retire_local_unused_receiver(&wrong, kind),
            Err(BudgetFailure::InvalidClaim)
        );
        assert_eq!(original.snapshot().live, before);
        // Private ledger transition only. Production requires the sealed
        // native node/token/endpoint physical-retirement proof, never an ACK.
        values
            .retire_local_unused_receiver(&correlation(), kind)
            .unwrap();
        let after = original.snapshot().live;
        assert_eq!(
            after.tasks, before.tasks,
            "unused observer cleanup cannot join WORK"
        );
        assert_eq!(after.readers, before.readers);
        assert!(after.bytes < before.bytes);
        assert!(hold.native().state().domains[VALUES].retired);
        assert!(!hold.native().state().domains[SETTLEMENT_CONTROL].retired);
        assert!(hold.native().state().physical_control_retired);
        assert!(!hold.native().state().domains[WORK].retired);
        assert_eq!(
            values.retire_local_unused_receiver(&correlation(), kind),
            Err(BudgetFailure::Closed)
        );
        assert!(hold.format_dispatch_possible().is_err());
        producer.test_record_retired().unwrap();
        hold.retire(PROCESS, &correlation()).unwrap();
        retire(&runner.debit, RUNNER, &correlation()).unwrap();
        drop((values, escrow, process, runner, hold, producer));
        assert_baseline(&original, baseline);
    }
}

#[cfg(not(feature = "storage-browser-measurements"))]
#[test]
fn actual_system_fd_owners_keep_original_settlement_through_process_control_and_work_fact_orders() {
    use std::{alloc::Layout, os::fd::AsRawFd, os::unix::net::UnixStream};
    let _serial = TEST_LOCK.blocking_lock();
    // Original-ledger/physical-resource component only. The private accounting
    // transitions below stand for separately sealed native proofs; no complete
    // qualification, Reader caller, authority, profile or Source is fabricated.
    for unused in [
        None,
        Some(LocalUnusedReceiver::Uninstalled),
        Some(LocalUnusedReceiver::NeverSupplied),
    ] {
        for process_first in [false, true] {
            let reading = reading();
            let original = reading.preparation_account().clone();
            let baseline = original.snapshot().live;
            let hold = hold(&reading);
            let runner = hold.begin_runner().unwrap();
            let process = hold.begin_process().unwrap();
            let escrow = reading
                .into_escrow_after_startup(correlation(), plan(), hold.debit())
                .unwrap();
            let values = hold.prepare_values_settlement().unwrap();
            values.begin_receiver(512, 128).unwrap();
            hold.format_dispatch_possible().unwrap();
            let (host, worker) = UnixStream::pair().unwrap();
            let mut host = Some(Box::new(host));
            let mut worker = Some(Box::new(worker));
            let host_fd = host.as_ref().unwrap().as_raw_fd();
            let worker_fd = worker.as_ref().unwrap().as_raw_fd();
            crate::retained_ingress_allocator::watch_all(&[
                (
                    (&**host.as_ref().unwrap() as *const UnixStream) as usize,
                    Layout::new::<UnixStream>(),
                ),
                (
                    (&**worker.as_ref().unwrap() as *const UnixStream) as usize,
                    Layout::new::<UnixStream>(),
                ),
            ]);
            if unused.is_none() {
                retire(&values.debit, WORK, &correlation()).unwrap();
                retire(&values.debit, VALUES, &correlation()).unwrap();
            }
            let retained = hold.native().state().domains[SETTLEMENT_CONTROL].payments[0]
                .as_ref()
                .unwrap()
                .claim();
            let mut process_event = || {
                drop(host.take());
                assert!(crate::test_fd_observation::raw_fd_is_closed(host_fd));
                hold.retire(PROCESS, &correlation()).unwrap();
            };
            let mut control_event = || {
                drop(worker.take());
                assert!(crate::test_fd_observation::raw_fd_is_closed(worker_fd));
                match unused {
                    Some(kind) => values
                        .retire_local_unused_receiver(&correlation(), kind)
                        .unwrap(),
                    None => values.retire_control(&correlation()).unwrap(),
                }
            };
            if process_first {
                process_event();
                assert!(!hold.native().state().domains[SETTLEMENT_CONTROL].retired);
                assert!(!crate::retained_ingress_allocator::watched_allocation_freed());
                control_event();
            } else {
                control_event();
                assert!(!hold.native().state().domains[SETTLEMENT_CONTROL].retired);
                assert!(!crate::retained_ingress_allocator::watched_allocation_freed());
                process_event();
            }
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            if unused.is_some() {
                assert!(
                    !hold.native().state().domains[SETTLEMENT_CONTROL].retired,
                    "unused receiver cannot join actual Work"
                );
                assert!(original.snapshot().live.bytes >= retained.bytes);
                values.record_actual_work_join().unwrap();
            }
            assert!(
                hold.native().state().domains[SETTLEMENT_CONTROL].retired,
                "last actual fact settles in the same call without poll"
            );
            assert!(values.retire_control(&correlation()).is_err());
            crate::retained_ingress_allocator::clear();
            retire(&runner.debit, RUNNER, &correlation()).unwrap();
            drop((values, escrow, process, runner, hold));
            assert_baseline(&original, baseline);
        }
    }
}
