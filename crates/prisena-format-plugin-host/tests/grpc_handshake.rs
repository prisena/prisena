use std::{collections::BTreeSet, os::unix::net::UnixStream, sync::mpsc, thread, time::Duration};

use prisena_format_plugin_contract::{
    ArtifactIdentity, PlatformIdentity, Sha256Digest, lifecycle_test_operation_catalog_v1,
    managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{WorkerConnection, WorkerConnectionConfig, WorkerConnectionError};
use prisena_format_worker_runtime::{GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};

fn platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn artifact(byte: char) -> ArtifactIdentity {
    ArtifactIdentity {
        manifest_sha256: Sha256Digest(byte.to_string().repeat(64)),
        content_sha256: Sha256Digest(if byte == 'a' { "c" } else { "d" }.repeat(64)),
    }
}

fn host_config(artifact: ArtifactIdentity) -> WorkerConnectionConfig {
    let catalog = lifecycle_test_operation_catalog_v1(&platform());
    WorkerConnectionConfig {
        operation_contract: catalog.operation_contract.clone(),
        operation_catalog: catalog,
        artifact,
        launch_nonce: "1".repeat(64),
        process_epoch: "epoch-grpc-test".into(),
        connection_epoch: 1,
        selected_function_ids: BTreeSet::from([
            "parquet.generate".into(),
            "parquet.query".into(),
            "parquet.recognize".into(),
        ]),
        policy: managed_operation_protocol_policy_v1(),
    }
}

#[test]
fn mismatched_artifact_fences_the_two_lane_handshake() {
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
    let catalog = lifecycle_test_operation_catalog_v1(&platform());
    let runtime = GrpcWorkerRuntime::new(
        worker_control,
        worker_bulk,
        GrpcWorkerRuntimeConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog,
            artifact: artifact('a'),
            worker_group_id: "test.worker".into(),
            launch_nonce: "1".repeat(64),
            process_epoch: "epoch-grpc-test".into(),
            connection_epoch: 1,
            submit_reply_delay: None,
            cancel_reply_delay: None,
            revoke_reply_delay: None,
            revoke_reply_nonce_override: None,
        },
    )
    .unwrap();
    let (finished, completion) = mpsc::channel();
    thread::spawn(move || {
        let _ = finished.send(runtime.run());
    });
    assert!(matches!(
        WorkerConnection::connect(host_control, host_bulk, host_config(artifact('b'))),
        Err(WorkerConnectionError::HandshakeMismatch) | Err(WorkerConnectionError::ProtocolFailure)
    ));
    assert_eq!(
        completion.recv_timeout(Duration::from_secs(3)).unwrap(),
        Ok(())
    );
}

#[test]
fn one_physical_socket_cannot_satisfy_both_lanes() {
    let (host, _worker) = UnixStream::pair().unwrap();
    let duplicate = host.try_clone().unwrap();
    assert!(matches!(
        WorkerConnection::connect(host, duplicate, host_config(artifact('a'))),
        Err(WorkerConnectionError::InvalidConfiguration)
    ));
}

#[test]
fn dropping_the_host_connection_closes_both_required_lanes() {
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
    let catalog = lifecycle_test_operation_catalog_v1(&platform());
    let runtime = GrpcWorkerRuntime::new(
        worker_control,
        worker_bulk,
        GrpcWorkerRuntimeConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog,
            artifact: artifact('a'),
            worker_group_id: "test.worker".into(),
            launch_nonce: "1".repeat(64),
            process_epoch: "epoch-grpc-test".into(),
            connection_epoch: 1,
            submit_reply_delay: None,
            cancel_reply_delay: None,
            revoke_reply_delay: None,
            revoke_reply_nonce_override: None,
        },
    )
    .unwrap();
    let (finished, completion) = mpsc::channel();
    thread::spawn(move || {
        let _ = finished.send(runtime.run());
    });
    let connection =
        WorkerConnection::connect(host_control, host_bulk, host_config(artifact('a'))).unwrap();
    let wire = connection.wire_counts();
    if std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some() {
        assert!(wire.control_read_bytes > 0 && wire.control_written_bytes > 0);
        assert!(wire.bulk_read_bytes > 0 && wire.bulk_written_bytes > 0);
    } else {
        assert_eq!(
            wire,
            prisena_format_plugin_host::WorkerWireCounts::default()
        );
    }
    drop(connection);
    assert_eq!(
        completion.recv_timeout(Duration::from_secs(3)).unwrap(),
        Ok(())
    );
}

#[test]
fn losing_one_lane_before_hello_retires_the_worker_epoch() {
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
    let catalog = lifecycle_test_operation_catalog_v1(&platform());
    let runtime = GrpcWorkerRuntime::new(
        worker_control,
        worker_bulk,
        GrpcWorkerRuntimeConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog,
            artifact: artifact('a'),
            worker_group_id: "test.worker".into(),
            launch_nonce: "1".repeat(64),
            process_epoch: "epoch-grpc-test".into(),
            connection_epoch: 1,
            submit_reply_delay: None,
            cancel_reply_delay: None,
            revoke_reply_delay: None,
            revoke_reply_nonce_override: None,
        },
    )
    .unwrap();
    let (finished, completion) = mpsc::channel();
    thread::spawn(move || {
        let _ = finished.send(runtime.run());
    });

    drop(host_control);
    assert_eq!(
        completion.recv_timeout(Duration::from_secs(3)).unwrap(),
        Ok(())
    );
    drop(host_bulk);
}
