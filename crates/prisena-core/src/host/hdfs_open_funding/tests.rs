//! Native metadata/account lifetime tests. No Source authority, credential,
//! Reader, external service, or fake successful source-release proof.
use super::*;
use crate::connection_registry::hdfs_access::{retained_source_metadata_fixture, tests::TEST_LOCK};
use prisena_format_plugin_contract::hdfs_reader::Budget;
use prisena_format_plugin_contract::hdfs_source_metadata::MetadataView;

pub(super) fn frozen(duration: Duration) -> FrozenReadingOperation {
    let now = Instant::now();
    FrozenReadingOperation::freeze(
        now,
        now + duration,
        Budget {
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
        },
    )
    .unwrap()
}
fn workbench() -> Workbench {
    Arc::new(ProcessWorkbenchRuntime::default())
        .create_workbench("window-hdfs-funding")
        .unwrap()
}
fn accept(workbench: &Workbench, open: &str, deadline: Duration) -> (String, OperationAccount) {
    let (observation, account) = retained_source_metadata_fixture();
    let reference = workbench
        .accept_hdfs_open_funding_routed(
            OpeningRoute::AwaitingWorker("lifecycle.open".into()),
            open,
            observation,
            frozen(deadline),
            None,
        )
        .unwrap();
    (reference, account)
}
fn original(workbench: &Workbench, open: &str) -> HdfsOpenFundingOwner {
    lock(&workbench.state).unwrap().openings[open]
        .hdfs_funding
        .clone()
        .unwrap()
}

#[test]
fn native_open_owns_original_accounts_in_the_actual_opening_record() {
    let _serial = TEST_LOCK.blocking_lock();
    let baseline = HdfsAggregate::global().snapshot().live;
    let workbench = workbench();
    let (reference, observation_account) = accept(&workbench, "open-1", Duration::from_secs(60));
    let funding = original(&workbench, "open-1");
    assert!(funding.matches_open(&workbench.window_id, "open-1", &reference));
    assert!(!funding.matches_open("other-window", "open-1", &reference));
    assert_eq!(
        funding.0.original_job().snapshot().live.queued_operations,
        1
    );
    let state = lock(&workbench.state).unwrap();
    let opening = &state.openings["open-1"];
    assert!(opening.source.is_none());
    assert_eq!(
        opening.source().err().unwrap().code,
        SelectedHostErrorCode::InvalidAuthority
    );
    assert!(state.prepared.is_empty() && state.jobs.is_empty() && state.sessions.is_empty());
    drop(state);
    assert!(workbench.close_pending_opening("open-1").unwrap());
    assert!(funding.current().is_err());
    drop(funding);
    drop(observation_account);
    assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
}

#[cfg(target_os = "macos")]
#[test]
fn internal_accepted_failure_stops_admission_without_fencing_the_live_recipient() {
    use crate::hdfs_account::{NativeReaderTestChannelOriginal, NativeReaderTestLoan};
    use std::{
        alloc::Layout,
        any::Any,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Signal {
        original: NativeReaderTestChannelOriginal,
        calls: Arc<AtomicUsize>,
        fee: NativeReaderTestLoan,
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox(signal: Box<Signal>) -> Signal {
        *signal
    }
    impl NativeHdfsMetadataCloseSignal for Signal {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn original(&self) -> &NativeReaderTestChannelOriginal {
            &self.original
        }
        fn request_reached(&self) {}
        fn request_close(&self) {
            self.calls.fetch_add(1, Ordering::AcqRel);
        }
        fn poison_original(&self) {
            self.fee.poison_original();
        }
        fn destroy(self: Box<Self>) {
            let Signal {
                original,
                calls,
                fee,
            } = unbox(self);
            drop(original);
            drop(calls);
            drop(fee);
        }
    }

    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observed) = accept(&workbench, "open-failure", Duration::from_secs(60));
    let funding = original(&workbench, "open-failure");
    let task = funding
        .0
        .state()
        .unwrap()
        .reading
        .as_mut()
        .unwrap()
        .test_reserve_reader_intention_task(
            crate::connection_registry::hdfs_access::reader_runner::selected_runner_bytes()
                .unwrap(),
        )
        .unwrap();
    let finance = task.begin_reader_test_channel_before_attempt().unwrap();
    let payer = task.reader_test_channel_adoption_payer(None).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let fee = payer.reserve_live(Layout::new::<Signal>(), 0).unwrap();
    let signal = NativeHdfsMetadataCloseOwner::new(
        &payer,
        Box::new(Signal {
            original: payer.original_reference().unwrap(),
            calls: calls.clone(),
            fee,
        }),
    )
    .ok()
    .unwrap();
    drop(payer);
    drop(finance);
    funding.0.state().unwrap().early_reader_input = Some(EarlyReaderInput {
        task: None,
        phase: None,
        withhold_dispatch_ack: false,
        prepared: true,
        cancellation: None,
        acknowledged: true,
        native_metadata_close: Some(signal),
        channel_ended: false,
    });
    assert!(funding.current().is_ok());
    funding.stop_after_accepted_failure();
    assert!(funding.current().is_err());
    assert!(funding.0.original_job().snapshot().admission_closed);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    funding.cancel();
    assert_eq!(calls.load(Ordering::Acquire), 1);
    drop(funding);
    assert!(workbench.close_pending_opening("open-failure").unwrap());
    drop(task);
    drop(observed);
}

#[test]
fn duplicate_or_revoked_acceptance_cannot_replace_the_original_open_payer() {
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, first_observation) = accept(&workbench, "open-1", Duration::from_secs(60));
    let original = original(&workbench, "open-1");
    let source_live = original.0.source_account().retained();
    let job_live = original.0.original_job().snapshot().live;
    let (second, second_account) = retained_source_metadata_fixture();
    assert_eq!(
        workbench
            .accept_hdfs_open_funding_routed(
                OpeningRoute::AwaitingWorker("lifecycle.open".into()),
                "open-1",
                second,
                frozen(Duration::from_secs(60)),
                None,
            )
            .unwrap_err()
            .code,
        SelectedHostErrorCode::RequestConflict
    );
    assert!(original.0.same(&self::original(&workbench, "open-1").0));
    assert_eq!(original.0.source_account().retained(), source_live);
    assert_eq!(original.0.original_job().snapshot().live, job_live);
    let (third, third_account) = retained_source_metadata_fixture();
    lock(&workbench.state)
        .unwrap()
        .revoked_connection_revisions
        .insert(third.identity().connection_revision.clone());
    assert!(
        workbench
            .accept_hdfs_open_funding_routed(
                OpeningRoute::AwaitingWorker("lifecycle.open".into()),
                "open-2",
                third,
                frozen(Duration::from_secs(60)),
                None,
            )
            .is_err()
    );
    assert_eq!(lock(&workbench.state).unwrap().openings.len(), 1);
    workbench.close_opening("open-1").unwrap();
    drop((original, first_observation, second_account, third_account));
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}

#[test]
fn complete_metadata_encoding_is_paid_once_and_never_becomes_a_source_grant() {
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observation_account) = accept(&workbench, "open-1", Duration::from_secs(60));
    let funding = original(&workbench, "open-1");
    let before = funding.0.source_account().retained();
    let frame = workbench.encode_pending_hdfs_metadata("open-1").unwrap();
    let view = MetadataView::decode(frame.bytes(), &frame.fingerprint()).unwrap();
    let state = funding.0.state().unwrap();
    let original = state.observation.as_ref().unwrap().identity();
    let correlation = frame.source_correlation();
    assert_eq!(correlation.connection_id(), original.connection_id);
    assert_eq!(
        correlation.connection_revision(),
        original.connection_revision
    );
    assert_eq!(
        correlation.credential_binding_id(),
        original.credential_binding_id
    );
    assert_eq!(correlation.source_reference(), funding.identity().source);
    assert_ne!(correlation.source_epoch(), 0);
    drop(state);
    assert_eq!(view.fingerprint(), frame.fingerprint());
    assert_eq!(view.block_count(), 2);
    let held = funding.0.source_account().retained();
    assert!(held.bytes >= before.bytes + frame.bytes().len());
    assert!(held.ipc_bytes >= before.ipc_bytes + frame.bytes().len());
    assert_eq!(
        workbench
            .encode_pending_hdfs_metadata("open-1")
            .err()
            .unwrap()
            .code,
        SelectedHostErrorCode::RequestConflict
    );
    assert_eq!(funding.0.source_account().retained(), held);
    assert!(
        lock(&workbench.state).unwrap().openings["open-1"]
            .source
            .is_none()
    );
    drop(frame);
    assert_eq!(funding.0.source_account().retained(), before);
    workbench.close_opening("open-1").unwrap();
    drop((funding, observation_account));
}

#[test]
fn each_new_source_has_its_own_epoch_while_original_aliases_keep_the_full_tuple() {
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observation1) = accept(&workbench, "open-epoch-1", Duration::from_secs(60));
    let first = workbench
        .encode_pending_hdfs_metadata("open-epoch-1")
        .unwrap();
    let epoch = first.source_correlation().source_epoch();
    let (_, observation2) = accept(&workbench, "open-epoch-2", Duration::from_secs(60));
    let second = workbench
        .encode_pending_hdfs_metadata("open-epoch-2")
        .unwrap();
    assert!(second.source_correlation().source_epoch() > epoch);
    workbench.close_opening("open-epoch-1").unwrap();
    assert_eq!(first.source_correlation().source_epoch(), epoch);
    assert_ne!(
        first.source_correlation().source_reference(),
        second.source_correlation().source_reference()
    );
    workbench.close_opening("open-epoch-2").unwrap();
    drop((first, second, observation1, observation2));
}

#[test]
fn immutable_metadata_survives_open_terminal_but_no_new_work_is_admitted() {
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observation_account) = accept(&workbench, "open-1", Duration::from_secs(60));
    let funding = original(&workbench, "open-1");
    let frame = workbench.encode_pending_hdfs_metadata("open-1").unwrap();
    let source_live = funding.0.source_account().retained();
    // Original Job terminal closes future work. A passive retained value
    // still owns its actual backing; this does not fabricate a Session grant.
    funding.0.original_job().close_admission();
    assert!(funding.current().is_err());
    assert_eq!(funding.0.source_account().retained(), source_live);
    assert_eq!(
        MetadataView::decode(frame.bytes(), &frame.fingerprint())
            .unwrap()
            .block_count(),
        2
    );
    workbench.close_opening("open-1").unwrap();
    drop(funding);
    assert_eq!(
        MetadataView::decode(frame.bytes(), &frame.fingerprint())
            .unwrap()
            .block_count(),
        2
    );
    drop((frame, observation_account));
    assert!(!HdfsAggregate::global().snapshot().accounting_fault);
}

#[test]
fn original_deadline_expires_without_refunding_immutable_metadata() {
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observation_account) = accept(&workbench, "open-deadline", Duration::from_millis(200));
    let funding = original(&workbench, "open-deadline");
    let frame = workbench
        .encode_pending_hdfs_metadata("open-deadline")
        .unwrap();
    let held = funding.0.source_account().retained();
    let remaining = funding
        .0
        .original_job()
        .deadline()
        .saturating_duration_since(Instant::now());
    std::thread::sleep(remaining + Duration::from_millis(1));
    assert!(funding.current().is_err());
    assert_eq!(funding.0.source_account().retained(), held);
    assert_eq!(
        MetadataView::decode(frame.bytes(), &frame.fingerprint())
            .unwrap()
            .block_count(),
        2
    );
    workbench.close_opening("open-deadline").unwrap();
    drop((frame, funding, observation_account));
}

#[test]
fn close_revoke_and_window_fence_stop_pending_open_but_preserve_real_aliases() {
    let _serial = TEST_LOCK.blocking_lock();
    for mode in 0..3 {
        let workbench = workbench();
        let (_, observation_account) = accept(&workbench, "open-1", Duration::from_secs(60));
        let funding = original(&workbench, "open-1");
        let frame = workbench.encode_pending_hdfs_metadata("open-1").unwrap();
        let before = funding.0.source_account().retained();
        match mode {
            0 => {
                workbench.close_opening("open-1").unwrap();
            }
            1 => {
                workbench
                    .revoke_connection_revision(funding.revision())
                    .unwrap();
            }
            _ => workbench.fence(),
        }
        assert!(funding.current().is_err());
        assert_eq!(funding.0.source_account().retained(), before);
        assert_eq!(
            MetadataView::decode(frame.bytes(), &frame.fingerprint())
                .unwrap()
                .block_count(),
            2
        );
        drop((frame, funding, workbench, observation_account));
    }
}

#[test]
fn unknown_remote_custody_never_refunds_on_last_handle_loss() {
    const CHILD: &str = "PRISENA_HDFS_OPEN_CUSTODY_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "host::hdfs_open_funding::tests::unknown_remote_custody_never_refunds_on_last_handle_loss", "--test-threads=1", "--nocapture"])
            .env(CHILD, "1").output().unwrap();
        assert!(
            output.status.success(),
            "isolated custody child: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let _serial = TEST_LOCK.blocking_lock();
    let workbench = workbench();
    let (_, observation_account) = accept(&workbench, "open-1", Duration::from_secs(60));
    let funding = original(&workbench, "open-1");
    let root = funding.0.source_account().clone();
    let operation = funding.0.original_job().clone();
    // Test-only ambiguous-transfer fault injection. No production Source
    // constructor or Worker receipt exists, and no descriptor is sent here.
    funding.0.state().unwrap().remote_attempted = true;
    let held = root.retained();
    let job_held = operation.snapshot().live;
    workbench.close_opening("open-1").unwrap();
    drop((funding, observation_account, workbench));
    assert_eq!(root.retained(), held);
    assert_eq!(operation.snapshot().live, job_held);
    assert_eq!(operation.snapshot().live.queued_operations, 1);
    assert!(operation.snapshot().admission_closed);
    assert!(!operation.snapshot().accounting_fault);
    println!(
        "unknown custody retained actual Source and Open queue payment; no release/reap fabricated"
    );
}
