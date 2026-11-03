use super::*;
use crate::connection_registry::hdfs_access::{retained_source_metadata_fixture, tests::TEST_LOCK};
use crate::hdfs_account::HdfsAggregate;
use std::time::{Duration, Instant};

struct Fixture {
    source_account: RootAccount,
    open_account: OperationAccount,
    observation_account: OperationAccount,
    source_baseline: crate::hdfs_account::Live,
    open_baseline: crate::hdfs_account::Live,
}
fn admission() -> (Fixture, HdfsSourceOpenAdmission) {
    let (observation, observation_account) = retained_source_metadata_fixture();
    let source_account = HdfsAggregate::global().begin_root().unwrap();
    let open_account = HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(15))
        .unwrap();
    let source_baseline = source_account.retained();
    let open_baseline = open_account.snapshot().live;
    // Test-only native admission stand-in. Production has no such constructor;
    // HD15/13b must supply its actual full-source/Open and Worker quote gates.
    let host_bytes =
        observation.retained_requested_bytes().unwrap() + shared_layout::<LocalSource>().unwrap();
    let identity = Identity {
        source_reference: "source.native.1".into(),
        worker_epoch: "worker.epoch.1".into(),
        readiness: [1; 32],
        release_nonce: [2; 32],
    };
    let control_bytes = shared_layout::<Debt>().unwrap()
        + MUTEX_BACKING_BYTES
        + identity.source_reference.capacity()
        + identity.worker_epoch.capacity();
    let admission = HdfsSourceOpenAdmission {
        identity,
        observation,
        source_account: source_account.clone(),
        original_open_account: open_account.clone(),
        host_payment: source_account.reserve_owned(host_bytes).unwrap(),
        worker_payment: source_account.reserve_ipc_owned(8192).unwrap(),
        control_payment: source_account.reserve_owned(control_bytes).unwrap(),
        retirement_queue: open_account
            .reserve_queue(std::mem::size_of::<HdfsSourceRetirement>())
            .unwrap(),
        worker_requested_backing: 8192,
    };
    (
        Fixture {
            source_account,
            open_account,
            observation_account,
            source_baseline,
            open_baseline,
        },
        admission,
    )
}
fn setup() -> (Fixture, HdfsRetainedSourceOwner, HdfsSourceRetirement) {
    let (fixture, admission) = admission();
    let (source, retirement) = HdfsRetainedSourceOwner::from_open(admission).unwrap();
    (fixture, source, retirement)
}
fn assert_observation_retired(fixture: &Fixture) {
    // Both real accounts have the same original inline account-control quote.
    assert_eq!(
        fixture.observation_account.snapshot().live,
        fixture.open_baseline
    );
    assert!(!fixture.observation_account.snapshot().accounting_fault);
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}
fn assert_returned(fixture: &Fixture) {
    assert_eq!(fixture.source_account.retained(), fixture.source_baseline);
    assert_eq!(fixture.open_account.snapshot().live, fixture.open_baseline);
    assert_observation_retired(fixture);
}

#[test]
fn source_admission_refuses_foreign_or_incomplete_original_payments() {
    let _serial = TEST_LOCK.blocking_lock();
    for case in 0..8 {
        let (fixture, mut admission) = admission();
        let foreign_source = HdfsAggregate::global().begin_root().unwrap();
        let foreign_open = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let foreign_source_baseline = foreign_source.retained();
        let foreign_open_baseline = foreign_open.snapshot().live;
        match case {
            0 => {
                admission.host_payment = foreign_source
                    .reserve_owned(admission.host_payment.claim().bytes)
                    .unwrap()
            }
            1 => {
                admission.worker_payment = foreign_source
                    .reserve_ipc_owned(admission.worker_requested_backing)
                    .unwrap()
            }
            2 => {
                admission.control_payment = foreign_source
                    .reserve_owned(admission.control_payment.claim().bytes)
                    .unwrap()
            }
            3 => {
                admission.retirement_queue = foreign_open
                    .reserve_queue(std::mem::size_of::<HdfsSourceRetirement>())
                    .unwrap()
            }
            4 => admission.host_payment = fixture.source_account.reserve_owned(1).unwrap(),
            5 => admission.control_payment = fixture.source_account.reserve_owned(1).unwrap(),
            6 => {
                admission.worker_payment = fixture
                    .source_account
                    .reserve_owned(admission.worker_requested_backing)
                    .unwrap()
            }
            7 => {
                // A short valid ID with larger retained backing still needs
                // its actual capacity covered by the original control share.
                admission.identity.source_reference.reserve_exact(8192);
            }
            _ => unreachable!(),
        }
        assert!(
            matches!(
                HdfsRetainedSourceOwner::from_open(admission),
                Err(SourceRetirementFailure::Funding)
            ),
            "case {case}"
        );
        assert_returned(&fixture);
        assert_eq!(foreign_source.retained(), foreign_source_baseline);
        assert_eq!(foreign_open.snapshot().live, foreign_open_baseline);
    }
}

#[test]
fn source_admission_requires_the_original_open_to_remain_live() {
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, admission) = admission();
    fixture.open_account.close_admission();
    assert!(matches!(
        HdfsRetainedSourceOwner::from_open(admission),
        Err(SourceRetirementFailure::Unavailable)
    ));
    assert_returned(&fixture);
}

#[test]
fn source_retirement_requires_actual_local_last_owner_and_remote_fact_in_either_order() {
    let _serial = TEST_LOCK.blocking_lock();
    for remote_first in [false, true] {
        let (fixture, source, mut retirement) = setup();
        let alias = source.clone();
        assert_eq!(
            source
                .observation()
                .content()
                .unwrap()
                .unwrap()
                .block_count(),
            2
        );
        let transfer = retirement.begin_transfer(&source).unwrap();
        assert!(matches!(
            retirement.begin_transfer(&source),
            Err(SourceRetirementFailure::AlreadyAttempted)
        ));
        drop(transfer);
        let paid = fixture.source_account.retained();
        if remote_first {
            retirement
                .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
                .unwrap();
        }
        drop(source);
        assert!(!retirement.ready());
        assert_eq!(
            fixture.source_account.retained(),
            paid,
            "a remaining local alias retains full Host ownership"
        );
        drop(alias);
        assert!(
            fixture.source_account.retained().bytes < paid.bytes,
            "actual Host payload Drop precedes Host refund"
        );
        assert!(
            fixture.source_account.retained().bytes > fixture.source_baseline.bytes,
            "Worker/control debt remains"
        );
        if !remote_first {
            assert!(!retirement.ready());
            retirement.record_worker_reap("worker.epoch.1").unwrap();
        }
        assert!(retirement.ready());
        assert!(retirement.settle().is_ok());
        assert_returned(&fixture);
    }
}

#[test]
fn source_transfer_binds_the_exact_original_owner_and_rejects_wrong_or_replayed_facts() {
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, source, mut retirement) = setup();
    let (foreign_fixture, foreign, foreign_retirement) = setup();
    assert!(matches!(
        retirement.begin_transfer(&foreign),
        Err(SourceRetirementFailure::Identity)
    ));
    drop(foreign);
    assert!(foreign_retirement.settle().is_ok());
    assert_returned(&foreign_fixture);
    let transfer = retirement.begin_transfer(&source).unwrap();
    assert_eq!(
        retirement.record_release("source.other", "worker.epoch.1", &[1; 32], &[2; 32]),
        Err(SourceRetirementFailure::Identity)
    );
    assert_eq!(
        retirement.record_release("source.native.1", "worker.old", &[1; 32], &[2; 32]),
        Err(SourceRetirementFailure::Identity)
    );
    assert_eq!(
        retirement.record_release("source.native.1", "worker.epoch.1", &[1; 32], &[3; 32]),
        Err(SourceRetirementFailure::Identity)
    );
    assert_eq!(
        retirement.record_worker_reap("worker.old"),
        Err(SourceRetirementFailure::Identity)
    );
    assert!(!retirement.ready());
    retirement
        .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
        .unwrap();
    let paid = fixture.source_account.retained();
    assert_eq!(
        retirement.record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32]),
        Err(SourceRetirementFailure::AlreadyAttempted)
    );
    assert_eq!(fixture.source_account.retained(), paid);
    drop(source);
    assert!(
        !retirement.ready(),
        "the sender's transfer owner is still a real local owner"
    );
    drop(transfer);
    assert!(retirement.settle().is_ok());
    assert_returned(&fixture);
}

#[test]
fn cancel_before_any_possible_source_transfer_releases_original_payments() {
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, source, retirement) = setup();
    drop(retirement);
    assert!(fixture.source_account.retained().bytes > fixture.source_baseline.bytes);
    drop(source);
    assert_returned(&fixture);
}

#[test]
fn independently_authenticated_source_release_and_worker_reap_can_arrive_in_either_order() {
    let _serial = TEST_LOCK.blocking_lock();
    for reap_first in [false, true] {
        let (fixture, source, mut retirement) = setup();
        drop(retirement.begin_transfer(&source).unwrap());
        if reap_first {
            retirement.record_worker_reap("worker.epoch.1").unwrap();
        }
        retirement
            .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
            .unwrap();
        if !reap_first {
            retirement.record_worker_reap("worker.epoch.1").unwrap();
        }
        assert_eq!(
            retirement.record_worker_reap("worker.epoch.1"),
            Err(SourceRetirementFailure::AlreadyAttempted)
        );
        assert_eq!(
            retirement.record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32]),
            Err(SourceRetirementFailure::AlreadyAttempted)
        );
        assert!(
            !retirement.ready(),
            "neither remote fact retires a real local alias"
        );
        drop(source);
        assert!(retirement.settle().is_ok());
        assert_returned(&fixture);
    }
    let (fixture, source, mut retirement) = setup();
    retirement.record_worker_reap("worker.epoch.1").unwrap();
    assert!(matches!(
        retirement.begin_transfer(&source),
        Err(SourceRetirementFailure::AlreadyAttempted)
    ));
    drop(source);
    assert!(retirement.settle().is_ok());
    assert_returned(&fixture);
}

/// Isolate intentional retained global debts in this same test executable.
/// No Reader/app/network starts; this only tests real metadata/account owners.
#[test]
fn lost_or_faulted_source_release_watch_retains_real_worker_control_and_queue_debt() {
    const MODE: &str = "PRISENA_RETAINED_SOURCE_LOSS_TEST";
    if let Some(mode) = std::env::var_os(MODE) {
        let _serial = TEST_LOCK.blocking_lock();
        let (fixture, source, mut retirement) = setup();
        drop(retirement.begin_transfer(&source).unwrap());
        if mode == "fault" {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _guard = retirement.debt.state.as_ref().unwrap().lock().unwrap();
                panic!("fictitious source debt fault");
            }));
            assert!(!retirement.ready());
        }
        drop(source);
        drop(retirement);
        assert!(fixture.source_account.retained().bytes > fixture.source_baseline.bytes);
        assert_eq!(
            fixture.open_account.snapshot().live.queued_operations,
            fixture.open_baseline.queued_operations + 1
        );
        assert_observation_retired(&fixture);
        return;
    }
    for mode in ["lost", "fault"] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("hdfs_reader_export::retained_source::tests::lost_or_faulted_source_release_watch_retains_real_worker_control_and_queue_debt")
            .arg("--test-threads=1").env(MODE, mode)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "isolated {mode} case failed");
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("isolated {mode} case timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
