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
        source_epoch: 1,
        readiness: [1; 32],
        release_nonce: [2; 32],
        pregrant_nonce: [3; 32],
        metadata_profile_digest: [4; 32],
        witness_fingerprint: [5; 32],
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
fn canonical_reader_source_aliases_share_the_original_witness_without_a_wire_grant() {
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, source, retirement) = setup();
    let expected_witness = std::ptr::from_ref(source.observation());
    let delegated = crate::source_authority::DelegatedSource::reader(source);
    let paid = fixture.source_account.retained();
    let open_paid = fixture.open_account.snapshot().live;
    let alias = delegated.clone();
    assert_eq!(fixture.source_account.retained(), paid);
    assert_eq!(fixture.open_account.snapshot().live, open_paid);
    assert_eq!(alias.source_reference(), "source.native.1");
    let canonical = alias.retained_reader().unwrap().metadata_header();
    assert_eq!(canonical.metadata_profile_digest, [4; 32]);
    assert_eq!(canonical.witness_fingerprint, [5; 32]);
    assert_eq!(canonical.source_correlation_epoch, 1);
    assert_eq!(canonical.initial_source_pregrant_nonce, [3; 32]);
    assert_eq!(
        canonical.display_path,
        alias
            .retained_reader()
            .unwrap()
            .observation()
            .path()
            .as_str()
    );
    assert_eq!(
        fixture.source_account.retained(),
        paid,
        "borrowed header creates no new source capacity"
    );
    assert_eq!(
        std::ptr::from_ref(alias.retained_reader().unwrap().observation()),
        expected_witness,
        "a Session alias retains the exact paid immutable observation"
    );
    assert!(
        alias.wire().is_err(),
        "each Job needs its own original grant"
    );
    assert!(alias.prepare_local_grant().is_err());
    assert!(
        alias
            .clone()
            .with_reference("source.replacement".into())
            .is_err()
    );
    drop(delegated);
    assert_eq!(fixture.source_account.retained(), paid);
    assert_eq!(
        std::ptr::from_ref(alias.retained_reader().unwrap().observation()),
        expected_witness
    );
    drop(alias);
    drop(retirement);
    assert_returned(&fixture);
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
fn source_admission_rejects_unbound_native_epoch_pregrant_and_profile_identity() {
    let _serial = TEST_LOCK.blocking_lock();
    for missing in 0..4 {
        let (fixture, mut admission) = admission();
        match missing {
            0 => admission.identity.source_epoch = 0,
            1 => admission.identity.pregrant_nonce = [0; 32],
            2 => admission.identity.metadata_profile_digest = [0; 32],
            _ => admission.identity.witness_fingerprint = [0; 32],
        }
        assert!(matches!(
            HdfsRetainedSourceOwner::from_open(admission),
            Err(SourceRetirementFailure::Identity)
        ));
        assert_returned(&fixture);
    }
}

#[test]
fn source_receiver_debt_is_independent_in_every_local_remote_order() {
    let _serial = TEST_LOCK.blocking_lock();
    // These are the debt's internal state transitions, not fake native proof
    // constructors or qualification. The real entrance accepts only the Host's
    // opaque proof after its actual Node/Weak/frame storage is destroyed.
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let (fixture, source, mut retirement) = setup();
        drop(retirement.begin_transfer(&source).unwrap());
        let mut source = Some(source);
        for (index, transition) in order.into_iter().enumerate() {
            match transition {
                0 => drop(source.take()),
                1 => retirement
                    .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
                    .unwrap(),
                2 => retirement
                    .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
                    .unwrap(),
                _ => unreachable!(),
            }
            assert_eq!(
                retirement.ready(),
                index == 2,
                "debt order {order:?}, transition {index}"
            );
            if index < 2 {
                assert!(fixture.source_account.retained().bytes > fixture.source_baseline.bytes);
                assert_eq!(
                    fixture.open_account.snapshot().live.queued_operations,
                    fixture.open_baseline.queued_operations + 1
                );
            }
        }
        assert!(retirement.settle().is_ok());
        assert_returned(&fixture);
    }
}

#[test]
fn receiver_retirement_refuses_foreign_or_duplicate_original_source_tuples() {
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, source, mut retirement) = setup();
    drop(retirement.begin_transfer(&source).unwrap());
    let paid = fixture.source_account.retained();
    for (source, epoch, nonce) in [
        ("other-source", "worker.epoch.1", [3; 32]),
        ("source.native.1", "other-epoch", [3; 32]),
        ("source.native.1", "worker.epoch.1", [4; 32]),
    ] {
        assert_eq!(
            retirement.record_receiver_retired(source, epoch, &nonce),
            Err(SourceRetirementFailure::Identity)
        );
        assert_eq!(fixture.source_account.retained(), paid);
    }
    retirement
        .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
        .unwrap();
    assert_eq!(
        retirement.record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32]),
        Err(SourceRetirementFailure::AlreadyAttempted)
    );
    assert!(
        !retirement.ready(),
        "receiver retirement is not Source release"
    );
    retirement
        .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
        .unwrap();
    drop(source);
    assert!(retirement.settle().is_ok());
    assert_returned(&fixture);
}

#[test]
fn real_format_epoch_exit_can_resolve_unknown_source_supervision_after_local_receiver_destruction()
{
    let _serial = TEST_LOCK.blocking_lock();
    let (fixture, source, mut retirement) = setup();
    drop(retirement.begin_transfer(&source).unwrap());
    retirement.unresolved();
    drop(source);
    assert!(!retirement.ready());
    retirement.record_worker_reap("worker.epoch.1").unwrap();
    assert!(
        !retirement.ready(),
        "even a genuine epoch exit does not destroy its local receiver"
    );
    retirement
        .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
        .unwrap();
    assert!(retirement.settle().is_ok());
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
        assert!(
            !retirement.ready(),
            "remote source facts do not retire the local receiver"
        );
        retirement
            .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
            .unwrap();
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
    assert!(!retirement.ready());
    retirement
        .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
        .unwrap();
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
        assert!(!retirement.ready());
        retirement
            .record_receiver_retired("source.native.1", "worker.epoch.1", &[3; 32])
            .unwrap();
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
        } else if mode == "receiver-lost" {
            retirement
                .record_release("source.native.1", "worker.epoch.1", &[1; 32], &[2; 32])
                .unwrap();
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
    for mode in ["lost", "fault", "receiver-lost"] {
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
