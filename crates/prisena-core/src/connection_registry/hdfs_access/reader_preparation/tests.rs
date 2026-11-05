//! Original-account/acquisition kernel evidence. These finite KDC/vault peers
//! do not manufacture a confined-Hello proof, successful source qualification,
//! Reader, application Open, or a fake Source constructor.
use super::*;
use crate::connection_registry::hdfs_access::tests::{Fixture, TEST_LOCK, peer, poll};
use crate::hdfs_account::reading::FrozenReadingOperation;
use prisena_format_plugin_contract::hdfs_reader::Operation;

fn original() -> ReadingOperationAccount {
    let now = Instant::now();
    ledger::HdfsAggregate::global()
        .begin_reading_operation(
            FrozenReadingOperation::freeze(
                now,
                now + Duration::from_secs(60),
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
            .unwrap(),
        )
        .unwrap()
}
fn operation(
    fixture: &mut Fixture,
    original: &ReadingOperationAccount,
    observation: &HdfsFileObservation,
) -> HdfsCheckOperation {
    let identity = observation.identity();
    let mut operation = fixture
        .authority
        .reserve_hdfs_operation_until(
            &identity.connection_id,
            &identity.connection_revision,
            HdfsAcquisitionKind::ForegroundDirect,
            original.preparation_account().clone(),
            Instant::now() + Duration::from_secs(15),
        )
        .unwrap();
    operation.close_account_on_drain = false;
    operation
}

#[tokio::test]
async fn exact_observed_nn_dn_services_use_one_original_acquisition_and_keep_reading_live_after_drain()
 {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let (observation, observation_account) =
        super::super::observation::tests::retained_source_metadata_for(&mut fixture);
    let original = original();
    let baseline = original.preparation_account().snapshot().live;
    let mut operation = operation(&mut fixture, &original, &observation);
    let config = operation.config.clone();
    let io = peer::Peer::for_reader("alice");
    let services = operation
        .acquire_reader_services(&observation, &io, &config)
        .await
        .unwrap();
    assert_eq!(services.len(), 2);
    assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 1);
    assert_eq!(io.calls.load(Ordering::SeqCst), 3);
    let requested: Vec<_> = io
        .requested_services
        .lock()
        .unwrap()
        .iter()
        .map(|p| p.components.join("/"))
        .collect();
    assert_eq!(
        requested,
        ["krbtgt/PRISENA.TEST", "nn/fixture.test", "dn/fixture.test"]
    );
    let drain = operation.drain().await;
    assert!(
        drain.vault_read_requested && drain.vault_future_completed && drain.vault_owner_retired
    );
    assert!(!original.preparation_account().snapshot().admission_closed);
    drop(operation);
    assert!(
        original
            .preparation_account()
            .snapshot()
            .live
            .kerberos_bytes
            > baseline.kerberos_bytes
    );
    drop(services);
    drop(config);
    assert_eq!(original.preparation_account().snapshot().live, baseline);
    drop(observation);
    assert!(!observation_account.snapshot().accounting_fault);
}

#[tokio::test]
async fn a_different_original_binding_refuses_before_vault_or_kdc() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let mut foreign = Fixture::new();
    let (observation, _account) =
        super::super::observation::tests::retained_source_metadata_for(&mut foreign);
    let original = original();
    let mut operation = fixture
        .authority
        .reserve_hdfs_operation_until(
            "alice",
            "revision.alice",
            HdfsAcquisitionKind::ForegroundDirect,
            original.preparation_account().clone(),
            Instant::now() + Duration::from_secs(15),
        )
        .unwrap();
    operation.close_account_on_drain = false;
    let config = operation.config.clone();
    let io = peer::Peer::for_reader("alice");
    assert!(matches!(
        operation
            .acquire_reader_services(&observation, &io, &config)
            .await,
        Err(HdfsAccessFailure::Authority)
    ));
    assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 0);
    assert_eq!(io.calls.load(Ordering::SeqCst), 0);
    assert!(!operation.drain().await.vault_read_requested);
}

#[tokio::test]
async fn reader_preparation_cancel_keeps_original_vault_owner_until_actual_drain() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let (observation, _account) =
        super::super::observation::tests::retained_source_metadata_for(&mut fixture);
    let original = original();
    let mut operation = operation(&mut fixture, &original, &observation);
    let cancellation = operation.cancel_handle();
    let config = operation.config.clone();
    let io = peer::Peer::for_reader("alice");
    fixture.vault.hold.store(true, Ordering::Release);
    let mut acquire = Box::pin(operation.acquire_reader_services(&observation, &io, &config));
    assert!(poll(acquire.as_mut()).is_pending());
    assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 1);
    cancellation.cancel();
    assert!(matches!(acquire.await, Err(HdfsAccessFailure::Canceled)));
    let mut drain = Box::pin(operation.drain());
    assert!(poll(drain.as_mut()).is_pending());
    fixture.vault.gate.release();
    let drained = drain.await;
    assert!(
        drained.vault_read_requested
            && drained.vault_future_completed
            && drained.vault_owner_retired
    );
    assert_eq!(io.calls.load(Ordering::SeqCst), 0);
    assert!(!original.preparation_account().snapshot().admission_closed);
}
