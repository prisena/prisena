use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, OPERATION_CATALOG_ARTIFACT_ID_V1, PACKAGE_SCHEMA_V1, PlatformIdentity,
    PluginInventoryV1, RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1,
    SelectedPackageV1, Sha256Digest, SourceMode, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
    grpc_wire::{
        AckDisposition, AwsRegionalEndpoint, ConnectionDefaultRegion, CredentialAvailability,
        CredentialKind, CredentialMaterial, JobState, LocalSourceAuthority, LocalSourceForm,
        OwnerKind, OwnerReference, RemoteAddressing, RemoteEndpoint, RemoteRegionBinding,
        RemoteSelectionKind, RemoteSourceAuthority, RemoteTransportSecurity, ResultDisposition,
        SourceAuthority, SubmissionDisposition, SupplyCredentialsRequest, remote_endpoint,
        remote_region_binding, source_authority,
    },
    lifecycle_test_operation_catalog_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, FrozenHostJobPolicy, FunctionRuntimeStatus, HostCatalog,
    HostJobRequest, StartedInventory, StartupOutcome, WorkerConnection, WorkerConnectionError,
    start_inventory_with_operations,
};
use sha2::{Digest, Sha256};

const PACKAGE_DIRECTORY: &str = "packages/lifecycle-test";
const MANIFEST_PATH: &str = "packages/lifecycle-test/manifest.json";
const OPERATION_CATALOG_PATH: &str = "packages/lifecycle-test/operation-catalog.json";
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

#[test]
fn prelaunch_policy_token_keeps_its_document_and_open_read_snapshot() {
    let frozen = FrozenHostJobPolicy::new(
        1,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            open_deadline_seconds: 45,
            evidence_window_rows: 120,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    let (_root, started) = started_sidecar("worker-good");
    let connection = &started.worker_connections()[0].1;
    connection
        .apply_worker_job_settings(
            2,
            WorkerJobSettingsV1 {
                queued_jobs: 63,
                ..WorkerJobSettingsV1::default()
            },
        )
        .unwrap();

    let prepared = connection
        .prepare_job_with_policy(
            HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-1", "open-prelaunch"),
                session_id: None,
                private_request: request("prelaunch-policy", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            },
            frozen,
        )
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let result = connection.wait_for_terminal(&job).unwrap().result.unwrap();
    let decoded: serde_json::Value = serde_json::from_slice(
        &connection
            .fetch_result(result.clone())
            .unwrap()
            .private_result,
    )
    .unwrap();
    assert_eq!(decoded["policyRevision"], "settings-1");
    assert_eq!(decoded["openDeadlineSeconds"], 45);
    assert_eq!(decoded["evidenceWindowRows"], 120);
    connection.discard_result(result).unwrap();
}

#[test]
fn supervised_sidecar_uses_bounded_grpc_lanes_without_replacement() {
    let (_root, started) = started_sidecar("worker-good");
    let connections = started.worker_connections();
    assert_eq!(connections.len(), 1);
    let connection = &connections[0].1;

    assert_eq!(connection.operation_declarations().len(), 6);
    assert_eq!(
        connection.cancel_job(None, None).unwrap_err(),
        WorkerConnectionError::InvalidRequest
    );
    assert!(connection.is_live());
    let policy = connection
        .apply_worker_job_settings(1, WorkerJobSettingsV1::default())
        .unwrap();
    assert_eq!(
        AckDisposition::try_from(policy.acknowledgement.unwrap().disposition).unwrap(),
        AckDisposition::Accepted
    );
    let open_source = local_source();
    let session_1_source = open_source.source_reference.clone().unwrap();
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-1"),
            session_id: None,
            private_request: request("open-result", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(open_source),
            output_authority: None,
        })
        .unwrap();
    let submitted = connection.submit_prepared(&prepared).unwrap();
    assert_eq!(submitted.disposition, SubmissionDisposition::Accepted);
    let job = submitted.job.unwrap();
    let terminal = connection.wait_for_terminal(&job).unwrap();
    assert_eq!(
        JobState::try_from(terminal.state).unwrap(),
        JobState::Succeeded
    );
    assert_eq!(
        ResultDisposition::try_from(terminal.result_disposition).unwrap(),
        ResultDisposition::Available
    );
    assert_eq!(
        terminal
            .progress
            .as_ref()
            .and_then(|progress| progress.completed.as_deref()),
        Some("1")
    );
    let result = terminal.result.unwrap();
    let session_1 = result
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    let first = connection.fetch_result(result.clone()).unwrap();
    let second = connection.fetch_result(result.clone()).unwrap();
    assert_eq!(first.private_result, second.private_result);
    let decoded: serde_json::Value = serde_json::from_slice(&first.private_result).unwrap();
    assert_eq!(decoded["value"], "open-result");
    assert_eq!(decoded["policyRevision"], "settings-1");
    assert_eq!(decoded["resultRows"], 500);
    assert_eq!(
        connection.acknowledge_result(result.clone()).unwrap(),
        AckDisposition::Claimed
    );
    assert_eq!(
        connection.acknowledge_result(result).unwrap(),
        AckDisposition::AlreadyApplied
    );
    assert_eq!(
        connection
            .retire_submissions(prepared.submission().sequence)
            .unwrap(),
        AckDisposition::Retired
    );

    let staged = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-2"),
            session_id: None,
            private_request: request_with_sizes("staged", 0, 128 * 1024, 1024 * 1024),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    let staged_job = connection.submit_prepared(&staged).unwrap().job.unwrap();
    let staged_terminal = connection.wait_for_terminal(&staged_job).unwrap();
    let staged_reference = staged_terminal.result.unwrap();
    let staged_result = connection.fetch_result(staged_reference.clone()).unwrap();
    let staged_value: serde_json::Value =
        serde_json::from_slice(&staged_result.private_result).unwrap();
    assert_eq!(staged_value["inputBytes"], 128 * 1024);
    assert_eq!(staged_value["payload"].as_str().unwrap().len(), 1024 * 1024);
    let mut stalled_bulk = connection
        .begin_fetch_result(staged_reference.clone())
        .unwrap();
    assert!(stalled_bulk.next_chunk().unwrap().is_some());
    let control_started = Instant::now();
    connection
        .apply_worker_job_settings(2, WorkerJobSettingsV1::default())
        .unwrap();
    assert!(control_started.elapsed() < Duration::from_secs(1));
    drop(stalled_bulk);
    assert_eq!(
        connection
            .fetch_result(staged_reference)
            .unwrap()
            .private_result,
        staged_result.private_result
    );

    let query = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-1", &session_1),
            session_id: Some(session_1.clone()),
            private_request: request("query", 250),
            source_reference: Some(session_1_source.clone()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let query = connection.submit_prepared(&query).unwrap();
    let query_job = query.job.unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let same_session = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-1", &session_1),
            session_id: Some(session_1.clone()),
            private_request: request("duplicate", 0),
            source_reference: Some(session_1_source),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    assert_eq!(
        connection.submit_prepared(&same_session).unwrap_err(),
        WorkerConnectionError::Conflict
    );
    let session_3 = open_remote_session(connection, "window-3", "open-3", "revision-3");
    let remote = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.remote-read".into(),
            owner: owner(OwnerKind::Session, "window-3", &session_3.id),
            session_id: Some(session_3.id.clone()),
            private_request: request("remote", 0),
            source_reference: Some(session_3.source_reference.clone()),
            connection_revision: session_3.connection_revision.clone(),
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let remote_job = connection.submit_prepared(&remote).unwrap().job.unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let readiness = connection
        .poll_jobs(vec![remote_job.clone()])
        .unwrap()
        .jobs
        .pop()
        .unwrap()
        .credential_request
        .unwrap();
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(remote_job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: None,
                availability: CredentialAvailability::Unavailable as i32,
                material: None,
                unavailable_code: Some("deviceLocked".into()),
            })
            .unwrap(),
        AckDisposition::Unavailable
    );
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&remote_job).unwrap().state).unwrap(),
        JobState::Failed
    );

    let session_4 = open_remote_session(connection, "window-4", "open-4", "revision-4");
    let remote_ready = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.remote-read".into(),
            owner: owner(OwnerKind::Session, "window-4", &session_4.id),
            session_id: Some(session_4.id.clone()),
            private_request: request("remote-ready", 0),
            source_reference: Some(session_4.source_reference.clone()),
            connection_revision: session_4.connection_revision.clone(),
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let remote_ready_job = connection
        .submit_prepared(&remote_ready)
        .unwrap()
        .job
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let readiness = connection
        .poll_jobs(vec![remote_ready_job.clone()])
        .unwrap()
        .jobs
        .pop()
        .unwrap()
        .credential_request
        .unwrap();
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(remote_ready_job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some("generation-4".into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap(),
        AckDisposition::Installed
    );
    assert_eq!(
        JobState::try_from(
            connection
                .wait_for_terminal(&remote_ready_job)
                .unwrap()
                .state
        )
        .unwrap(),
        JobState::Succeeded
    );
    let session_2 = open_session(connection, "window-2", "open-peer");
    let peer = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-2", &session_2.id),
            session_id: Some(session_2.id.clone()),
            private_request: request("peer", 0),
            source_reference: Some(session_2.source_reference.clone()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let peer_job = connection.submit_prepared(&peer).unwrap().job.unwrap();
    assert_eq!(
        connection
            .cancel_job(None, Some(query_job.clone()))
            .unwrap(),
        AckDisposition::Fenced
    );
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&query_job).unwrap().state).unwrap(),
        JobState::Canceled
    );
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&peer_job).unwrap().state).unwrap(),
        JobState::Succeeded
    );
    let projection = connection
        .project_retained(
            "lifecycle.project",
            session_2.id.clone(),
            br#"{"page":1}"#.to_vec(),
        )
        .unwrap();
    let projection: serde_json::Value = serde_json::from_slice(&projection).unwrap();
    assert_eq!(projection["sessionId"], session_2.id);
    let staged_projection_request = serde_json::to_vec(&serde_json::json!({
        "padding": "p".repeat(128 * 1024),
    }))
    .unwrap();
    let staged_projection = connection
        .project_retained(
            "lifecycle.project",
            session_2.id.clone(),
            staged_projection_request,
        )
        .unwrap();
    let staged_projection: serde_json::Value = serde_json::from_slice(&staged_projection).unwrap();
    assert_eq!(
        staged_projection["request"]["padding"]
            .as_str()
            .unwrap()
            .len(),
        128 * 1024
    );
    assert_eq!(
        connection
            .release_session(
                owner(OwnerKind::Session, "window-2", &session_2.id),
                session_2.id.clone(),
            )
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        connection
            .project_retained("lifecycle.project", session_2.id, br#"{}"#.to_vec(),)
            .unwrap_err(),
        WorkerConnectionError::NotFound
    );
    let uncertain = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-uncertain"),
            session_id: None,
            private_request: request("never-run", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    assert_eq!(
        connection
            .cancel_job(Some(uncertain.submission().clone()), None)
            .unwrap(),
        AckDisposition::Fenced
    );
    assert_eq!(
        connection.submit_prepared(&uncertain).unwrap().disposition,
        SubmissionDisposition::Fenced
    );
    let released_owner = owner(OwnerKind::Open, "window-1", "open-released");
    let released = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: released_owner.clone(),
            session_id: None,
            private_request: request("never-run", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    assert_eq!(
        connection.release_owner(released_owner).unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        connection.submit_prepared(&released).unwrap().disposition,
        SubmissionDisposition::Fenced
    );
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
    assert!(!connection.is_live());
    for _ in 0..3 {
        assert_eq!(
            connection
                .apply_worker_job_settings(3, WorkerJobSettingsV1::default())
                .unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
}

#[test]
fn timed_out_submit_reconciles_and_retries_the_same_job() {
    let (_root, started) = started_sidecar("worker-slow-submit");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-uncertain"),
            session_id: None,
            private_request: request("uncertain", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    assert_eq!(
        connection
            .submit_prepared_with_timeout(&prepared, Duration::from_millis(25))
            .unwrap_err(),
        WorkerConnectionError::ControlTimeout
    );
    std::thread::sleep(Duration::from_millis(250));
    let reconciled = connection.lookup_submission(&prepared).unwrap();
    let reconciled_job = reconciled.job.unwrap();
    let retried = connection.submit_prepared(&prepared).unwrap();
    assert_eq!(retried.disposition, SubmissionDisposition::Duplicate);
    assert_eq!(retried.job, Some(reconciled_job.clone()));
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&reconciled_job).unwrap().state).unwrap(),
        JobState::Succeeded
    );
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn staged_input_can_be_restaged_under_the_same_immutable_submission() {
    let (_root, started) = started_sidecar("worker-short-staged-input");
    let connection = started.worker_connections().pop().unwrap().1;
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-staged-retry"),
            session_id: None,
            private_request: request_with_sizes("staged-retry", 0, 128 * 1024, 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(40));
    prepared.expire_staged_input_for_test();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&job).unwrap().state).unwrap(),
        JobState::Succeeded
    );
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn host_pending_requests_are_bounded_per_window_before_submit() {
    let (_root, started) = started_sidecar("worker-good");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    for index in 0..32 {
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-capacity", &format!("open-{index}")),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap();
    }
    assert_eq!(
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-capacity", "open-overflow"),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap_err(),
        WorkerConnectionError::CapacityExceeded
    );
    for index in 0..32 {
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(
                    OwnerKind::Open,
                    "window-capacity-2",
                    &format!("open-{index}"),
                ),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap();
    }
    assert_eq!(
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-capacity-3", "open-overflow"),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap_err(),
        WorkerConnectionError::CapacityExceeded
    );
    assert_eq!(
        connection
            .release_owner(owner(
                OwnerKind::Process,
                "window-capacity",
                "window-capacity",
            ))
            .unwrap(),
        AckDisposition::Released
    );
    assert_eq!(
        connection
            .release_owner(owner(
                OwnerKind::Process,
                "window-capacity-2",
                "window-capacity-2",
            ))
            .unwrap(),
        AckDisposition::Released
    );
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn acknowledged_settings_replace_host_queue_admission_without_clamping() {
    let (_root, started) = started_sidecar("worker-good");
    let connection = started.worker_connections().pop().unwrap().1;
    let settings = WorkerJobSettingsV1 {
        queued_jobs: 2,
        queued_jobs_per_window: 1,
        ..WorkerJobSettingsV1::default()
    };
    connection.apply_worker_job_settings(1, settings).unwrap();
    for (window, owner_id) in [("window-1", "open-1"), ("window-2", "open-2")] {
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, window, owner_id),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap();
    }
    assert_eq!(
        connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: owner(OwnerKind::Open, "window-1", "open-overflow"),
                session_id: None,
                private_request: request("queued", 0),
                source_reference: None,
                connection_revision: None,
                source_authority: Some(local_source()),
                output_authority: None,
            })
            .unwrap_err(),
        WorkerConnectionError::CapacityExceeded
    );
    assert_eq!(
        connection
            .apply_worker_job_settings(0, WorkerJobSettingsV1::default())
            .unwrap_err(),
        WorkerConnectionError::Conflict
    );
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn retirement_rejects_an_unresolved_earlier_submission() {
    let (_root, started) = started_sidecar("worker-good");
    let connection = started.worker_connections().pop().unwrap().1;
    let unresolved = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-1", "open-unresolved"),
            session_id: None,
            private_request: request("unresolved", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    let resolved = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, "window-2", "open-resolved"),
            session_id: None,
            private_request: request("resolved", 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(local_source()),
            output_authority: None,
        })
        .unwrap();
    connection.submit_prepared(&resolved).unwrap();
    assert_eq!(
        connection
            .retire_submissions(resolved.submission().sequence)
            .unwrap_err(),
        WorkerConnectionError::FailedPrecondition
    );
    assert_eq!(
        connection
            .cancel_job(Some(unresolved.submission().clone()), None)
            .unwrap(),
        AckDisposition::Fenced
    );
    assert_eq!(
        connection
            .retire_submissions(resolved.submission().sequence)
            .unwrap(),
        AckDisposition::Retired
    );
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn missing_cancel_acknowledgement_fails_the_worker_epoch() {
    let (_root, started) = started_sidecar("worker-slow-cancel-ack");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    let session_id = open_session(connection, "window-1", "open-cancel");
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-1", &session_id.id),
            session_id: Some(session_id.id.clone()),
            private_request: request("cancel", 1_000),
            source_reference: Some(session_id.source_reference.clone()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(
        connection
            .cancel_job_with_timeout(None, Some(job), Duration::from_millis(25))
            .unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    assert!(!connection.is_live());
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    let _ = started.shutdown();
}

#[test]
fn acknowledged_revision_revocation_fences_remote_io_and_keeps_retained_evidence() {
    let (_root, started) = started_sidecar("worker-good");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    let remote_session = open_remote_session(
        connection,
        "window-remote",
        "open-remote-revoke",
        "revision-revoke",
    );
    let local_session = open_session(connection, "window-local", "open-local-peer");

    assert_eq!(
        connection
            .revoke_connection_revision("revision-revoke".into(), "revoke-nonce-1".into())
            .unwrap(),
        AckDisposition::Installed
    );
    assert_eq!(
        connection
            .revoke_connection_revision("revision-revoke".into(), "revoke-nonce-2".into())
            .unwrap(),
        AckDisposition::AlreadyApplied
    );
    let retained = connection
        .project_retained(
            "lifecycle.project",
            remote_session.id.clone(),
            br#"{"page":1}"#.to_vec(),
        )
        .unwrap();
    let retained: serde_json::Value = serde_json::from_slice(&retained).unwrap();
    assert_eq!(retained["sessionId"], remote_session.id);

    let remote_read = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.remote-read".into(),
            owner: owner(OwnerKind::Session, "window-remote", &remote_session.id),
            session_id: Some(remote_session.id.clone()),
            private_request: request("must-be-fenced", 0),
            source_reference: Some(remote_session.source_reference.clone()),
            connection_revision: remote_session.connection_revision.clone(),
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    assert_eq!(
        connection.submit_prepared(&remote_read).unwrap_err(),
        WorkerConnectionError::PermissionDenied
    );

    let local_query = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-local", &local_session.id),
            session_id: Some(local_session.id.clone()),
            private_request: request("local-peer", 0),
            source_reference: Some(local_session.source_reference.clone()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let local_job = connection
        .submit_prepared(&local_query)
        .unwrap()
        .job
        .unwrap();
    assert_eq!(
        JobState::try_from(connection.wait_for_terminal(&local_job).unwrap().state).unwrap(),
        JobState::Succeeded
    );
    assert!(connection.is_live());
    connection.shutdown().unwrap();
    started.shutdown().unwrap();
}

#[test]
fn missing_revision_revocation_acknowledgement_fails_the_worker_epoch() {
    let (_root, started) = started_sidecar("worker-slow-revoke-ack");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    assert_eq!(
        connection
            .revoke_connection_revision_with_timeout(
                "revision-timeout".into(),
                "revoke-timeout".into(),
                Duration::from_millis(25),
            )
            .unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    assert!(!connection.is_live());
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    let _ = started.shutdown();
}

#[test]
fn mismatched_revision_revocation_acknowledgement_fails_the_worker_epoch() {
    let (_root, started) = started_sidecar("worker-wrong-revoke-nonce");
    let connections = started.worker_connections();
    let connection = &connections[0].1;
    assert_eq!(
        connection
            .revoke_connection_revision("revision-wrong-ack".into(), "revoke-expected".into(),)
            .unwrap_err(),
        WorkerConnectionError::WorkerLost
    );
    assert!(!connection.is_live());
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    let _ = started.shutdown();
}

#[test]
fn shutdown_gives_running_jobs_their_cancel_drain_before_process_reap() {
    let (_root, started) = started_sidecar("worker-good");
    let connection = started.worker_connections().pop().unwrap().1;
    let session_id = open_session(&connection, "window-1", "open-shutdown");
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.query".into(),
            owner: owner(OwnerKind::Session, "window-1", &session_id.id),
            session_id: Some(session_id.id.clone()),
            private_request: serde_json::to_vec(&serde_json::json!({
                "value": "shutdown",
                "delayMillis": 10_000,
                "cancelDrainMillis": 2_500,
            }))
            .unwrap(),
            source_reference: Some(session_id.source_reference.clone()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        })
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(
        JobState::try_from(
            connection
                .poll_jobs(vec![job])
                .unwrap()
                .jobs
                .pop()
                .unwrap()
                .state
        )
        .unwrap(),
        JobState::Running
    );
    let started_at = Instant::now();
    started.shutdown().unwrap();
    assert!(started_at.elapsed() >= Duration::from_secs(2));
    assert!(started_at.elapsed() < Duration::from_secs(5));
}

#[test]
fn unexpected_child_loss_never_reconnects_either_grpc_lane() {
    let (_root, mut started) = started_sidecar("worker-exit-after-ready");
    let connection = started.worker_connections().pop().unwrap().1;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        started.function_runtime_status("parquet.recognize"),
        FunctionRuntimeStatus::WorkerEpochFailed
    );
    for _ in 0..3 {
        assert_eq!(
            connection
                .apply_worker_job_settings(3, WorkerJobSettingsV1::default())
                .unwrap_err(),
            WorkerConnectionError::WorkerLost
        );
    }
    let ((_, control_supplied), (_, bulk_supplied)) = connection.connector_counts();
    assert_eq!((control_supplied, bulk_supplied), (1, 1));
    assert!(started.shutdown().is_err());
}

fn owner(kind: OwnerKind, window_id: &str, owner_id: &str) -> OwnerReference {
    OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    }
}

fn request(value: &str, delay_millis: u64) -> Vec<u8> {
    request_with_sizes(value, delay_millis, 0, 0)
}

fn local_source() -> SourceAuthority {
    let sequence = NEXT_SOURCE.fetch_add(1, Ordering::Relaxed);
    let path = std::env::current_exe().unwrap().canonicalize().unwrap();
    SourceAuthority {
        source_reference: Some(format!("source-{sequence}")),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: LocalSourceForm::StandaloneFile as i32,
            canonical_path: path.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: Vec::new(),
        })),
    }
}

fn remote_source(revision: &str) -> SourceAuthority {
    let sequence = NEXT_SOURCE.fetch_add(1, Ordering::Relaxed);
    SourceAuthority {
        source_reference: Some(format!("source-{sequence}")),
        scope: Some(source_authority::Scope::Remote(Box::new(
            RemoteSourceAuthority {
                connection_id: Some(format!("connection-{sequence}")),
                connection_revision: Some(revision.into()),
                credential_binding_id: Some(format!("binding-{sequence}")),
                mount_id: Some(format!("mount-{sequence}")),
                endpoint: Some(RemoteEndpoint {
                    kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                        region: Some("us-east-1".into()),
                    })),
                }),
                addressing: RemoteAddressing::PathStyle as i32,
                transport: RemoteTransportSecurity::HttpsSystemTrust as i32,
                region_binding: Some(RemoteRegionBinding {
                    kind: Some(remote_region_binding::Kind::ConnectionDefault(
                        ConnectionDefaultRegion {},
                    )),
                }),
                bucket: Some("bucket".into()),
                authorized_prefix: Some(String::new()),
                selection_kind: RemoteSelectionKind::Object as i32,
                selected_key: Some("data.parquet".into()),
            },
        ))),
    }
}

fn request_with_sizes(
    value: &str,
    delay_millis: u64,
    input_bytes: usize,
    result_bytes: usize,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "value": value,
        "delayMillis": delay_millis,
        "padding": "p".repeat(input_bytes),
        "resultBytes": result_bytes,
    }))
    .unwrap()
}

struct OpenedSession {
    id: String,
    source_reference: String,
    connection_revision: Option<String>,
}

fn open_session(connection: &WorkerConnection, window_id: &str, open_id: &str) -> OpenedSession {
    let source = local_source();
    let source_reference = source.source_reference.clone().unwrap();
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, window_id, open_id),
            session_id: None,
            private_request: request(open_id, 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        })
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let result = connection.wait_for_terminal(&job).unwrap().result.unwrap();
    let session_id = result
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    connection.fetch_result(result.clone()).unwrap();
    assert_eq!(
        connection.acknowledge_result(result).unwrap(),
        AckDisposition::Claimed
    );
    OpenedSession {
        id: session_id,
        source_reference,
        connection_revision: None,
    }
}

fn open_remote_session(
    connection: &WorkerConnection,
    window_id: &str,
    open_id: &str,
    revision: &str,
) -> OpenedSession {
    let source = remote_source(revision);
    let source_reference = source.source_reference.clone().unwrap();
    let prepared = connection
        .prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: owner(OwnerKind::Open, window_id, open_id),
            session_id: None,
            private_request: request(open_id, 0),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(source),
            output_authority: None,
        })
        .unwrap();
    let job = connection.submit_prepared(&prepared).unwrap().job.unwrap();
    let readiness = loop {
        let snapshot = connection
            .poll_jobs(vec![job.clone()])
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        if let Some(readiness) = snapshot.credential_request {
            break readiness;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        connection
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(job.clone()),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some(format!("generation-{open_id}")),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap(),
        AckDisposition::Installed
    );
    let result = connection.wait_for_terminal(&job).unwrap().result.unwrap();
    let session_id = result
        .published_session
        .as_ref()
        .and_then(|session| session.session_id.clone())
        .unwrap();
    connection.fetch_result(result.clone()).unwrap();
    assert_eq!(
        connection.acknowledge_result(result).unwrap(),
        AckDisposition::Claimed
    );
    OpenedSession {
        id: session_id,
        source_reference,
        connection_revision: Some(revision.into()),
    }
}

fn started_sidecar(executable_name: &str) -> (tempfile::TempDir, StartedInventory) {
    let root = tempfile::tempdir().unwrap();
    let worker_path = format!("{PACKAGE_DIRECTORY}/{executable_name}");
    std::fs::create_dir_all(root.path().join(PACKAGE_DIRECTORY)).unwrap();
    std::fs::copy(
        env!("CARGO_BIN_EXE_prisena-format-plugin-test-sidecar"),
        root.path().join(&worker_path),
    )
    .unwrap();
    std::fs::set_permissions(
        root.path().join(&worker_path),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();

    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let operation_catalog = lifecycle_test_operation_catalog_v1(&platform);
    let operation_catalog_bytes = serde_json::to_vec_pretty(&operation_catalog).unwrap();
    std::fs::write(
        root.path().join(OPERATION_CATALOG_PATH),
        &operation_catalog_bytes,
    )
    .unwrap();
    let worker = artifact(
        "worker.main",
        ArtifactFileRole::Worker,
        &worker_path,
        0o700,
        &std::fs::read(root.path().join(&worker_path)).unwrap(),
    );
    let operation_catalog_artifact = artifact(
        OPERATION_CATALOG_ARTIFACT_ID_V1,
        ArtifactFileRole::PrivateSchema,
        OPERATION_CATALOG_PATH,
        0o644,
        &operation_catalog_bytes,
    );
    let host_catalog = HostCatalog::managed(Vec::new()).unwrap();
    let format = host_catalog.format("parquet").unwrap();
    let function = host_catalog.function("parquet.recognize").unwrap();
    let query_function = host_catalog.function("parquet.query").unwrap();
    let generate_function = host_catalog.function("parquet.generate").unwrap();
    let mut compiled_private_roles = function.uses.clone();
    compiled_private_roles.extend(query_function.uses.clone());
    compiled_private_roles.extend(generate_function.uses.clone());
    compiled_private_roles.sort();
    compiled_private_roles.dedup();
    let manifest = FormatPackageManifestV1 {
        schema_version: PACKAGE_SCHEMA_V1.into(),
        package_id: "prisena.lifecycle.test.v1".into(),
        startup_contract: managed_startup_contract_identity_v1(&platform),
        platform: platform.clone(),
        provider: FormatProviderV1::WorkerGroup {
            worker_group_id: "test.parquet.worker".into(),
            build_groups: vec![
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Inspect,
                },
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Query,
                },
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Generate,
                },
            ],
            compiled_private_roles,
            executable_path: worker_path,
        },
        artifact_files: vec![worker.clone(), operation_catalog_artifact.clone()],
        formats: vec![FormatContributionV1 {
            format_id: "parquet".into(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
            provided_functions: vec![
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ],
            source_modes: vec![SourceMode::LocalFd],
            recognizers: vec![RecognizerDeclarationV1 {
                candidate_kind: RecognitionCandidateKind::File,
                all: vec![RecognitionRuleV1::Extension {
                    extension: ".parquet".into(),
                }],
            }],
        }],
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    std::fs::write(root.path().join(MANIFEST_PATH), &manifest_bytes).unwrap();
    let inventory = PluginInventoryV1 {
        schema_version: INVENTORY_SCHEMA_V1.into(),
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: host_catalog.sha256().clone(),
        packages: vec![SelectedPackageV1 {
            entry_id: "lifecycle-test-worker".into(),
            display_name: "Lifecycle Test Worker".into(),
            launch_policy: prisena_format_plugin_host::contract::WorkerLaunchPolicyV1::Eager,
            manifest_path: MANIFEST_PATH.into(),
            expected_artifact: ArtifactIdentity {
                manifest_sha256: digest(&manifest_bytes),
                content_sha256: artifact_content_identity(&[worker, operation_catalog_artifact]),
            },
            selected_functions: vec![
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ],
            expected_worker: None,
        }],
    };
    std::fs::write(
        root.path().join("inventory.json"),
        serde_json::to_vec_pretty(&inventory).unwrap(),
    )
    .unwrap();
    let provider = ExplicitInventoryProvider::new(
        root.path().to_path_buf(),
        "inventory.json".into(),
        managed_startup_contract_identity_v1(&platform),
        host_catalog.sha256().clone(),
        platform,
    );
    let StartupOutcome::Ready(started) = start_inventory_with_operations(&provider, &host_catalog)
    else {
        panic!("the lifecycle sidecar did not reach operation-ready")
    };
    (root, started)
}

fn artifact(
    artifact_id: &str,
    role: ArtifactFileRole,
    path: &str,
    mode: u32,
    bytes: &[u8],
) -> ArtifactFileDeclarationV1 {
    ArtifactFileDeclarationV1 {
        artifact_id: artifact_id.into(),
        role,
        path: path.into(),
        bytes: bytes.len().to_string(),
        unix_mode: format!("{mode:04o}"),
        sha256: digest(bytes),
    }
}

fn artifact_content_identity(artifacts: &[ArtifactFileDeclarationV1]) -> Sha256Digest {
    let mut artifacts = artifacts.iter().collect::<Vec<_>>();
    artifacts.sort_by(|left, right| left.path.cmp(&right.path));
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update((artifacts.len() as u64).to_be_bytes());
    for artifact in artifacts {
        let role = match artifact.role {
            ArtifactFileRole::Worker => "worker",
            ArtifactFileRole::Helper => "helper",
            ArtifactFileRole::PrivateSchema => "privateSchema",
            ArtifactFileRole::Resource => "resource",
            ArtifactFileRole::Notice => "notice",
            ArtifactFileRole::Provenance => "provenance",
        };
        for value in [
            artifact.artifact_id.as_bytes(),
            role.as_bytes(),
            artifact.path.as_bytes(),
            artifact.sha256.0.as_bytes(),
        ] {
            material.update((value.len() as u64).to_be_bytes());
            material.update(value);
        }
        material.update(artifact.bytes.parse::<u64>().unwrap().to_be_bytes());
        material.update(
            u32::from_str_radix(&artifact.unix_mode, 8)
                .unwrap()
                .to_be_bytes(),
        );
    }
    Sha256Digest(format!("{:x}", material.finalize()))
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}
