//! Synthetic native caller fixtures for the actual Runtime Open callback.
//! These finite original fixture shares are not a production profile, platform
//! census, Host qualification or native HDFS acceptance.
use super::*;
use prisena_format_plugin_contract::grpc_wire::{
    ReaderRangeSourceAuthority, SupplyReaderPartitionRequest,
};
use prisena_format_plugin_contract::hdfs_reader_source::Block;
use prisena_format_plugin_contract::hdfs_source_metadata::MetadataSpec;
use std::os::fd::AsFd;

fn metadata() -> (File, usize, [u8; 32]) {
    let blocks = [Block {
        pool: "BP-fixture",
        id: 1,
        generation: 2,
        offset: 0,
        length: 8,
    }];
    let spec = MetadataSpec {
        file_id: 7,
        length: 8,
        modified: 11,
        blocks: blocks.iter().copied(),
    };
    let mut bytes = vec![0; spec.encoded_len().unwrap()];
    spec.encode(&mut bytes).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("metadata");
    std::fs::write(&path, &bytes).unwrap();
    let file = File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    (file, bytes.len(), spec.fingerprint().unwrap())
}
fn reader_open(
    runtime: &JobRuntime,
    catalog: &OperationCatalogV1,
    sequence: u64,
    file: &File,
    bytes: usize,
    fingerprint: [u8; 32],
) -> SubmitJobRequest {
    let mut request = request(
        catalog,
        sequence,
        "lifecycle.open",
        owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
        None,
        b"open",
    );
    let Some(source_authority::Scope::Local(local)) = request
        .source_authority
        .as_ref()
        .and_then(|source| source.scope.as_ref())
    else {
        panic!("local fixture grant");
    };
    drop(
        runtime
            .descriptors
            .claim(local.descriptor_ticket.as_deref().unwrap())
            .unwrap(),
    );
    let ticket = format!("{:032x}", (0xe7_u128 << 64) | u128::from(sequence));
    use prisena_format_plugin_contract::reader_metadata_header::{
        ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation, SourceHeaderSpec,
    };
    use std::os::unix::fs::FileExt;
    let source = format!("reader-source-{sequence}");
    let header = HeaderSpec {
        source: SourceHeaderSpec {
            source_reference: &source,
            connection_revision: "original-opaque-revision",
            connection_id: "original-connection",
            credential_binding_id: "original-binding",
            worker_epoch: "test-epoch",
            source_correlation_epoch: 29,
            source_readiness: [2; 32],
            release_nonce: [3; 32],
            initial_source_pregrant_nonce: [4; 32],
            metadata_profile_digest: [5; 32],
            witness_fingerprint: fingerprint,
            display_name: "fixture.parquet",
            display_path: "/fixture/fixture.parquet",
        },
        operation: OperationHeaderSpec {
            window_id: "window-1",
            operation_key: "lifecycle.open",
            operation: ReadingOperation::Open,
            operation_pregrant_nonce: [4; 32],
            absolute_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
            witness_predebited_bytes: 64 * 1024,
            import_control_predebited_bytes: 64 * 1024,
            bootstrap_values_predebited_bytes: 32 * 1024,
            bootstrap_ipc_predebited_bytes: 16 * 1024,
            execution: ExecutionRequirements {
                profile_digest: [6; 32],
                planning_bytes: 512,
                working_bytes: 512,
                quarantine_bytes: 512,
                control_bytes: 2048,
                control_ipc_bytes: 512,
                output_ipc_bytes: 256,
            },
        },
    };
    let n = header.encoded_header_len().unwrap();
    let mut encoded = vec![0; header.whole_input_len(bytes).unwrap()];
    header.encode_header(&mut encoded[..n], bytes).unwrap();
    file.read_exact_at(&mut encoded[n..], 0).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("combined-metadata");
    std::fs::write(&path, &encoded).unwrap();
    let supplied = File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    HOST_LANE.with(|lane| {
        crate::descriptor_lane::tests::send(
            lane.borrow().as_ref().unwrap(),
            ticket.as_bytes(),
            &[supplied.as_fd()],
        )
    });
    request.source_authority = Some(SourceAuthority {
        source_reference: Some(format!("reader-source-{sequence}")),
        scope: Some(source_authority::Scope::ReaderRange(Box::new(
            ReaderRangeSourceAuthority {
                metadata_descriptor_ticket: Some(ticket),
            },
        ))),
    });
    request
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_open_callback_imports_full_original_witness_before_distinct_readiness_and_burns_wrong_supply()
 {
    let adapter = TestAdapter::new();
    adapter.fund_hdfs.store(true, Ordering::Release);
    let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter.clone());
    let (file, bytes, fingerprint) = metadata();
    let job = submit(
        &runtime,
        reader_open(&runtime, &catalog, 55, &file, bytes, fingerprint),
    )
    .unwrap();
    let readiness = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(readiness) = snapshot(&runtime, &job).reader_readiness {
                break readiness;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        readiness.source_reference.as_deref(),
        Some("reader-source-55")
    );
    assert_eq!(readiness.witness_fingerprint, fingerprint);
    assert_eq!(adapter.executions.load(Ordering::Acquire), 0);
    {
        let state = runtime.lock().unwrap();
        let record = &state.jobs[&job];
        assert!(record.query_memory.is_none());
        assert!(record.local_execution.is_none());
        let source = record.source.as_ref().unwrap();
        let witness = source.reader_content_witness().unwrap();
        assert_eq!(witness.file_id(), 7);
        assert_eq!(witness.length(), 8);
        assert_eq!(witness.block_count(), 1);
        assert_eq!(
            source.connection_revision(),
            Some("original-opaque-revision")
        );
        let usage = record.reader.as_ref().unwrap().execution.handle().usage();
        assert!(usage.witness_bytes >= bytes);
        assert!(usage.open_control_bytes > 0);
        assert_eq!(usage.values_bytes, 0);
    }
    let refused = runtime
        .supply_reader_partition(SupplyReaderPartitionRequest {
            context: None,
            job: Some(JobReference {
                job_id: Some(job.clone()),
            }),
            readiness_nonce: vec![99; 32],
            partition_grant: Vec::new(),
        })
        .unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    wait_for_state(&runtime, &job, JobState::Failed).await;
    assert_eq!(adapter.executions.load(Ordering::Acquire), 0);
    let facts = native_retirements(&runtime);
    assert_eq!(
        facts
            .iter()
            .map(|(role, kind, _)| (*role, *kind))
            .collect::<Vec<_>>(),
        [
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::ImportWorkRetired
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::BootstrapValuesRetired
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::ControlRetired
            ),
        ]
    );
    assert!(native_retirements(&runtime).is_empty());
    runtime.close_channel_job(&job);
    let facts = native_retirements(&runtime);
    assert_eq!(
        facts
            .iter()
            .map(|(role, kind, _)| (*role, *kind))
            .collect::<Vec<_>>(),
        [
            (
                prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
                prisena_format_plugin_contract::reader_retirement::Kind::SourceReleased
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
                prisena_format_plugin_contract::reader_retirement::Kind::ControlRetired
            ),
        ]
    );
    assert!(native_retirements(&runtime).is_empty());
    assert!(
        runtime
            .lock()
            .unwrap()
            .reader_retirements
            .iter()
            .all(Option::is_none)
    );
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ordinary_profile_cannot_convert_a_metadata_fd_and_numeric_predebits_into_a_reader_source()
{
    let adapter = TestAdapter::new();
    let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter.clone());
    let (file, bytes, fingerprint) = metadata();
    let refused = submit(
        &runtime,
        reader_open(&runtime, &catalog, 56, &file, bytes, fingerprint),
    )
    .unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    let state = runtime.lock().unwrap();
    assert!(state.jobs.is_empty());
    assert!(state.reader_retirements.iter().all(Option::is_none));
    assert_eq!(adapter.executions.load(Ordering::Acquire), 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_open_cancel_retires_real_unlaunched_controls_without_fabricating_a_join() {
    let adapter = TestAdapter::new();
    adapter.fund_hdfs.store(true, Ordering::Release);
    let policy = JobRuntimePolicy {
        open_concurrency: 1,
        ..JobRuntimePolicy::default()
    };
    let (runtime, shutdown, catalog) = runtime(policy, adapter.clone());
    struct ReleaseBlockedAdapter(Arc<TestAdapter>);
    impl Drop for ReleaseBlockedAdapter {
        fn drop(&mut self) {
            self.0.release();
        }
    }
    // A failed ownership/counter assertion must not strand the deliberately
    // blocked callback and hang Tokio's real blocking-task shutdown barrier.
    let _release_on_failure = ReleaseBlockedAdapter(adapter.clone());
    async fn bounded_state(runtime: &JobRuntime, id: &str, expected: JobState, stage: &str) {
        let mut last = None;
        let result = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                last = JobState::try_from(snapshot(runtime, id).state).ok();
                if last == Some(expected) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await;
        assert!(
            result.is_ok(),
            "{stage}: {id} expected {expected:?}, last actual {last:?}"
        );
    }

    let running = submit(
        &runtime,
        request(
            &catalog,
            57,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-running"),
            None,
            b"block",
        ),
    )
    .unwrap();
    wait_for_adapter_entry(&adapter).await;
    let (file, bytes, fingerprint) = metadata();
    let queued = submit(
        &runtime,
        reader_open(&runtime, &catalog, 58, &file, bytes, fingerprint),
    )
    .unwrap();
    bounded_state(
        &runtime,
        &queued,
        JobState::Queued,
        "before unlaunched cancellation",
    )
    .await;
    let admitted_header_bytes = {
        let state = runtime.lock().unwrap();
        let reader = state.jobs[&queued].reader.as_ref().unwrap();
        let plan = reader
            .plan
            .as_ref()
            .expect("queued original FD has not entered a producer");
        let expected = plan.header_bytes() as u64;
        assert!(
            expected > 0
                && expected
                    <= prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES
                        as u64
        );
        assert_eq!(
            reader.execution.handle().usage().metadata_received_bytes,
            expected,
            "actual header is read at admission; no witness body can run while original plan remains queued"
        );
        assert!(reader.readiness.is_none());
        assert_eq!(adapter.executions.load(Ordering::Acquire), 1);
        expected
    };
    runtime
        .cancel(CancelJobRequest {
            context: Some(runtime.context.clone()),
            job: Some(JobReference {
                job_id: Some(queued.clone()),
            }),
            cancellation_nonce: Some("cancel-unlaunched-reader".into()),
        })
        .unwrap();
    bounded_state(
        &runtime,
        &queued,
        JobState::Canceled,
        "after unlaunched cancellation",
    )
    .await;
    {
        let state = runtime.lock().unwrap();
        let record = &state.jobs[&queued];
        let reader = record.reader.as_ref().unwrap();
        assert!(reader.plan.is_none());
        assert!(reader.gate.is_none());
        assert!(reader.control.is_none());
        assert!(reader.readiness.is_none());
        let usage = reader.execution.handle().usage();
        assert!(!usage.producer_joined);
        assert!(usage.never_started_retired);
        assert_eq!(
            usage.metadata_received_bytes, admitted_header_bytes,
            "cancellation must not read any witness body or erase already delivered header bytes"
        );
        assert_eq!(usage.open_control_bytes, 0);
        assert!(!state.queue.iter().any(|id| id == &queued));
        assert!(!record.slot_reserved);
    }
    let facts = native_retirements(&runtime);
    assert_eq!(
        facts
            .iter()
            .map(|(role, kind, _)| (*role, *kind))
            .collect::<Vec<_>>(),
        [
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::ImportWorkRetired
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::BootstrapValuesRetired
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                prisena_format_plugin_contract::reader_retirement::Kind::ControlRetired
            ),
        ]
    );
    assert!(
        runtime
            .supply_reader_partition(SupplyReaderPartitionRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(queued.clone())
                }),
                readiness_nonce: vec![2; 32],
                partition_grant: Vec::new()
            })
            .is_err()
    );
    runtime.close_channel_job(&queued);
    let facts = native_retirements(&runtime);
    assert_eq!(
        facts
            .iter()
            .map(|(role, kind, _)| (*role, *kind))
            .collect::<Vec<_>>(),
        [
            (
                prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
                prisena_format_plugin_contract::reader_retirement::Kind::SourceReleased
            ),
            (
                prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
                prisena_format_plugin_contract::reader_retirement::Kind::ControlRetired
            ),
        ]
    );
    assert!(
        runtime
            .lock()
            .unwrap()
            .reader_retirements
            .iter()
            .all(Option::is_none)
    );
    adapter.release();
    bounded_state(
        &runtime,
        &running,
        JobState::Succeeded,
        "actual running callback cleanup",
    )
    .await;
    assert_eq!(adapter.executions.load(Ordering::Acquire), 1);
    assert!(!shutdown.is_cancelled());
}

#[test]
fn hdfs_readonly_description_is_startup_frozen_and_creates_no_original_job_or_source() {
    let adapter = TestAdapter::new();
    adapter.fund_hdfs.store(true, Ordering::Release);
    let (runtime, shutdown, _) = runtime(JobRuntimePolicy::default(), adapter.clone());
    let (profile, layouts) = runtime.describe_hdfs_open("lifecycle.open").unwrap();
    assert_eq!(profile.metadata_profile_digest, [5; 32]);
    let quote =
        prisena_format_plugin_contract::reader_open_requirements::import_quote(&layouts, 256)
            .unwrap();
    assert!(quote.witness_bytes > 256);
    assert!(quote.open_control_bytes > 0);
    // A mutable adapter answer after startup cannot change the selected source
    // requirements and the description does not re-enter any adapter callback.
    adapter.fund_hdfs.store(false, Ordering::Release);
    assert_eq!(
        runtime.describe_hdfs_open("lifecycle.open").unwrap(),
        (profile, layouts)
    );
    assert_eq!(
        runtime
            .describe_hdfs_open("missing.open")
            .unwrap_err()
            .code(),
        tonic::Code::NotFound
    );
    assert_eq!(
        runtime
            .describe_hdfs_open("lifecycle.query")
            .unwrap_err()
            .code(),
        tonic::Code::FailedPrecondition
    );
    assert_eq!(
        runtime.describe_hdfs_open("").unwrap_err().code(),
        tonic::Code::InvalidArgument
    );
    let state = runtime.lock().unwrap();
    assert_eq!(state.next_job, 1);
    assert_eq!(state.next_readiness, 1);
    assert!(state.jobs.is_empty());
    assert!(state.queue.is_empty());
    assert!(state.reader_retirements.iter().all(Option::is_none));
    assert!(state.staged_inputs.is_empty());
    assert_eq!(adapter.executions.load(Ordering::Acquire), 0);
    assert!(!shutdown.is_cancelled());
    drop(state);

    let (ordinary, _, _) =
        runtime_with_catalog(JobRuntimePolicy::default(), TestAdapter::new(), catalog());
    assert_eq!(
        ordinary
            .describe_hdfs_open("lifecycle.open")
            .unwrap_err()
            .code(),
        tonic::Code::FailedPrecondition
    );
}

// Existing fixture socket only; no credential, second lane, descriptor, task,
// Core account or source qualification is created by this component observer.
fn native_retirements(
    runtime: &Arc<JobRuntime>,
) -> Vec<(
    prisena_format_plugin_contract::reader_retirement::Role,
    prisena_format_plugin_contract::reader_retirement::Kind,
    Vec<u8>,
)> {
    use prisena_format_plugin_contract::reader_retirement::{Message, RETIREMENT_FRAME_BYTES};
    runtime.drive_retirements(TEST_CHANNEL).unwrap();
    HOST_LANE.with(|lane| {
        let lane = lane.borrow();
        let lane = lane.as_ref().unwrap();
        lane.set_nonblocking(true).unwrap();
        let mut result = Vec::new();
        loop {
            let mut bytes = [0; RETIREMENT_FRAME_BYTES + 1];
            match lane.recv(&mut bytes) {
                Ok(extent) => {
                    let value = Message::decode(&bytes[..extent]).unwrap();
                    result.push((value.role, value.kind, value.payload.to_vec()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => panic!("native fixture retirement receive: {error}"),
            }
        }
        result
    })
}
