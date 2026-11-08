//! Real SAME Host control-origin HTTP -> SAME Worker raw starter -> actual
//! Host named pthread work. Financial/physical caller mechanism only; all
//! production Source8/RawReading/managed-profile gates remain unchanged.
use super::*;
use prisena_format_plugin_contract::{
    grpc_wire::{bulk_lane_server::BulkLaneServer, control_lane_server::ControlLaneServer},
    managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{WorkerConnection, WorkerConnectionConfig};
use std::{
    os::unix::net::UnixStream as StdUnixStream,
    time::{Duration, Instant},
};

/// Ordinary setup bytes only: a real encoded witness plus actual source-derived
/// Worker requirements and real Host epoch. Core then validates this read-only
/// unlinked File and independently pays its immutable owned header/stage loan.
/// The FinancialPrepare operation deliberately has NO selected reading profile.
fn immutable_financial_header_file(connection:&WorkerConnection,fixture:&ReaderJoinFixture)->(std::fs::File,prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements){
    use prisena_format_plugin_contract::{
        hdfs_reader_source::Block,
        hdfs_source_metadata::MetadataSpec,
        reader_metadata_header::{
            ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation,
            SourceHeaderSpec,
        },
        reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION,
    };
    use sha2::{Digest, Sha256};
    let requirements = crate::known_structural_preparation_requirements().unwrap();
    let blocks = [Block {
        pool: "BP-financial-fixture",
        id: 7,
        generation: 11,
        offset: 0,
        length: 8,
    }];
    let witness = MetadataSpec {
        file_id: 7,
        length: 8,
        modified: 11,
        blocks: blocks.iter().copied(),
    };
    let mut nonce = Sha256::new();
    nonce.update(b"same-actual-Host-financial-header-stage/v1");
    nonce.update(fixture.header_sha);
    nonce.update(requirements.digest());
    nonce.update(connection.process_epoch().unwrap().as_bytes());
    let nonce: [u8; 32] = nonce.finalize().into();
    let bootstrap = requirements.bootstrap();
    let header = HeaderSpec {
        source: SourceHeaderSpec {
            source_reference: "financial-source",
            connection_revision: "financial-revision",
            connection_id: "financial-connection",
            credential_binding_id: "financial-binding",
            worker_epoch: connection.process_epoch().unwrap(),
            source_correlation_epoch: fixture.context().connection_epoch,
            source_readiness: nonce,
            release_nonce: Sha256::digest(nonce).into(),
            initial_source_pregrant_nonce: fixture.header_sha,
            metadata_profile_digest: requirements.digest(),
            witness_fingerprint: witness.fingerprint().unwrap(),
            display_name: "financial-metadata",
            display_path: "/financial-fixture/metadata",
        },
        operation: OperationHeaderSpec {
            window_id: "financial-window",
            operation_key: KNOWN_STRUCTURAL_PREPARATION_OPERATION,
            operation: ReadingOperation::FinancialPrepare,
            operation_pregrant_nonce: nonce,
            absolute_deadline_ns: prisena_format_plugin_host::diagnostic_monotonic_ns()
                + 5_000_000_000,
            witness_predebited_bytes: requirements.metadata_control_bytes() as u64,
            import_control_predebited_bytes: requirements.initial_control_bytes() as u64,
            bootstrap_values_predebited_bytes: bootstrap.live_bytes as u64,
            bootstrap_ipc_predebited_bytes: bootstrap.ipc_bytes as u64,
            execution: ExecutionRequirements {
                profile_digest: [0; 32],
                planning_bytes: 0,
                working_bytes: 0,
                quarantine_bytes: 0,
                control_bytes: 0,
                control_ipc_bytes: 0,
                output_ipc_bytes: 0,
            },
        },
    };
    let body_bytes = witness.encoded_len().unwrap();
    let header_bytes = header.encoded_header_len().unwrap();
    let mut encoded = vec![0; header.whole_input_len(body_bytes).unwrap()];
    header
        .encode_header(&mut encoded[..header_bytes], body_bytes)
        .unwrap();
    witness.encode(&mut encoded[header_bytes..]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("financial-header");
    std::fs::write(&path, &encoded).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    (file, requirements)
}

// Optional allocation-free collector symbols are resolved BEFORE any capture
// or genuine source constructors. No injected library means exact same test.
struct RawThreadProbe {
    dump: Option<unsafe extern "C" fn(i32)>,
}
impl RawThreadProbe {
    fn new() -> Self {
        let event = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"native_raw_thread_probe_event".as_ptr(),
            )
        };
        let dump =
            unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_raw_thread_probe_dump".as_ptr()) };
        if event.is_null() || dump.is_null() {
            return Self { dump: None };
        }
        let observer: prisena_format_plugin_host::NativeRawThreadFinancialObserver =
            unsafe { std::mem::transmute(event) };
        let dump: unsafe extern "C" fn(i32) = unsafe { std::mem::transmute(dump) };
        unsafe {
            prisena_format_plugin_host::set_native_raw_thread_financial_observer(Some(observer))
        };
        Self { dump: Some(dump) }
    }
}
impl Drop for RawThreadProbe {
    fn drop(&mut self) {
        unsafe { prisena_format_plugin_host::set_native_raw_thread_financial_observer(None) };
        if let Some(dump) = self.dump {
            unsafe { dump(2) }
        }
    }
}

#[test]
fn same_actual_host_control_origin_worker_raw_queue_task_and_native_pthread_join_without_fake_stage()
 {
    let _serial = SERIAL.blocking_lock();
    let _probe = RawThreadProbe::new();
    // No nested Tokio block_on/drop. This runtime owns ordinary fixture
    // networking only; actual Host native work uses its SAME own runtime.
    let networking = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let fixture = Arc::new(ReaderJoinFixture::raw_caller());
    let (hook, outer, shim, structural_keeper, _) = transport::financial_hook(&fixture);
    let shared =
        crate::grpc::tests::financial_raw_shared(fixture.runtime.clone(), fixture.context());
    {
        // The public Host connect runs the real existing two-lane Hello.
        let mut binding = shared.binding().lock().unwrap();
        binding.control_bound = false;
        binding.bulk_bound = false;
    }
    *OBS.lock().unwrap() = Some(Observed::new(fixture.handle_a.clone()));
    let expected = &shared.expected;
    let config = WorkerConnectionConfig {
        operation_contract: expected.operation_contract.clone(),
        operation_catalog: expected.operation_catalog.clone(),
        launch_nonce: expected.launch_nonce.clone(),
        process_epoch: expected.process_epoch.clone(),
        connection_epoch: expected.connection_epoch,
        expected_worker_pid: Some(std::process::id()),
        selected_function_ids: expected
            .operation_catalog
            .operations
            .iter()
            .map(|declaration| declaration.function_id.clone())
            .collect(),
        policy: managed_operation_protocol_policy_v1(),
    };
    let (host_control, worker_control) = StdUnixStream::pair().unwrap();
    let (host_bulk, worker_bulk) = StdUnixStream::pair().unwrap();
    worker_control.set_nonblocking(true).unwrap();
    worker_bulk.set_nonblocking(true).unwrap();
    let (server, bulk) = networking.block_on(async {
        let worker_control = tokio::net::UnixStream::from_std(worker_control).unwrap();
        let worker_bulk = tokio::net::UnixStream::from_std(worker_bulk).unwrap();
        let service_shared = shared.clone();
        let service_fixture = fixture.clone();
        let service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
            let shared = service_shared.clone();
            let fixture = service_fixture.clone();
            async move {
                if request.uri().path() != "/prisena.format_worker.v2.ControlLane/RunJobs" {
                    let mut ordinary = ControlLaneServer::new(crate::grpc::ControlService(shared));
                    return ordinary
                        .call(request)
                        .await
                        .map(|response| response.map(crate::grpc::raw_router::WorkerBody::Ordinary))
                        .map_err(|never| -> tonic::codegen::StdError { match never {} });
                }
                let binding = request
                    .body()
                    .native_raw_job_stream_binding()
                    .expect("actual same-source raw request binding");
                let channel = shared.job_channel.claim_raw().unwrap();
                shared
                    .jobs
                    .bind_raw_job_channel(binding.origin(), binding.stream_id(), channel)
                    .unwrap();
                let control =
                    RawControl::new(fixture.bank.clone(), fixture.handle_a.clone()).unwrap();
                // SAME source paid starter used in production after its source
                // gate. This financial call never flips Legacy/RawReading.
                RunJobsRouter::start_prepaid(
                    shared,
                    request,
                    channel,
                    control,
                    binding.origin().clone(),
                )
                .await
            }
        });
        let mut builder = hyper::server::conn::http2::Builder::new(transport::Exec);
        builder.native_current_read_hook(hook);
        let server = builder.serve_connection(transport::io(worker_control, 11), service);
        drop(builder); // no Hook -> Shim -> scope alias survives transport
        let server = tokio::spawn(server);
        let bulk_shared = shared.clone();
        let bulk_service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
            let mut service = BulkLaneServer::new(crate::grpc::BulkService(bulk_shared.clone()));
            async move { service.call(request).await }
        });
        let bulk = tokio::spawn(
            hyper::server::conn::http2::Builder::new(transport::Exec)
                .serve_connection(transport::io(worker_bulk, 4096), bulk_service),
        );
        (server, bulk)
    });
    let connection = WorkerConnection::connect(host_control, host_bulk, config).unwrap();
    let persistent_before = prisena_core::hdfs_account::HdfsAggregate::global()
        .snapshot()
        .live;
    let late_changes = connection.job_changes();
    let late_changes_clone = late_changes.clone();
    let (metadata, requirements) = immutable_financial_header_file(&connection, &fixture);
    let mut original = prisena_core::NativeRawJobsFinancialOriginal::prepare(connection).unwrap();
    original
        .sponsor_immutable_stage(metadata, requirements)
        .expect("same original validated immutableHeaderA/exactpriorStage must precedeHTTP");
    original.seal_constructor_window().unwrap();

    let connection = original.connection();
    // This method must send via the SAME actual native_control_channel. An
    // unrelated fixture client can never satisfy the unchanged origin check.
    let incoming = unsafe {
        connection.open_native_raw_jobs_financial_http(Instant::now() + Duration::from_secs(3))
    }
    .expect(
        "genuine prepared immutable-header stage and SAME actual control-origin HTTP must open",
    );
    connection
        .start_native_raw_jobs_financial_response(incoming)
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        if OBS
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|obs| obs.task.is_some() && obs.join.is_some())
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "actual SAME Worker serve_raw task never entered"
        );
        std::thread::yield_now();
    }
    connection
        .stop_native_raw_jobs_financial_fixture(Instant::now() + Duration::from_secs(3))
        .unwrap();
    drop(connection);
    // Actual Host root/VM/TLS owners and connection aliases must disappear;
    // joining a pthread or observing EOF alone is insufficient.
    let until = Instant::now() + Duration::from_secs(3);
    while !original.try_retire().unwrap() {
        assert!(
            Instant::now() < until,
            "actual Host source root still owns native aliases"
        );
        std::thread::yield_now();
    }
    // This private typed witness exists only AFTER the SAME actual peer Root
    // was consumed, its covered transport fields destroyed and bank zero
    // checked. It is not EOF, a caller flag or an application/native End.
    struct ActualPairedHostPhysicallyClosed;
    let closed = match original.finish() {
        Ok(()) => ActualPairedHostPhysicallyClosed,
        Err((error, _same_owner)) => panic!("genuine Host original cannot settle: {error:?}"),
    };
    // The genuine same-aggregate persistent watch original is independent of
    // this closed Original/HostRoot. Existing ordinary receiver clones retain
    // its realShared/backends after allphysicalHostfields disappeared.
    assert!(
        prisena_core::hdfs_account::HdfsAggregate::global()
            .snapshot()
            .live
            .bytes
            > persistent_before.bytes,
        "lateactualwatchreceiver keepsitsindependent original afterHostRoot bankzero"
    );
    assert!(
        *late_changes.borrow() > 0,
        "sameoldwatchcounter semantics survivedRoot closure"
    );
    drop(late_changes);
    assert!(
        prisena_core::hdfs_account::HdfsAggregate::global()
            .snapshot()
            .live
            .bytes
            > persistent_before.bytes
    );
    drop(late_changes_clone);
    assert_eq!(
        prisena_core::hdfs_account::HdfsAggregate::global()
            .snapshot()
            .live,
        persistent_before,
        "lastactualReceiver SourceShared/9Notify/Lifetime/Fee physicallyfree beforeindependentpersistentoriginalcredit; marker20 notThreadfee"
    );
    let (join, task, waker) = {
        let mut observed = OBS.lock().unwrap();
        let observed = observed.as_mut().unwrap();
        let (task, waker, _) = observed.task.take().unwrap();
        (observed.join.take().unwrap(), task, waker)
    };
    let (control_result, bulk_result) = networking.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), join)
            .await
            .unwrap()
            .unwrap();
        // Both actual driver futures are joined and their Results retained.
        // Darwin can report ENOTCONN when Root's deliberate lane shutdown
        // wins against an in-flight control/bulk driver read/write.
        let control = tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .unwrap()
            .unwrap();
        let bulk = tokio::time::timeout(Duration::from_secs(3), bulk)
            .await
            .unwrap()
            .unwrap();
        (control, bulk)
    });
    // Both late Task references are genuine, and are released only AFTER the
    // actual serve_raw join and true transport close above.
    drop(task);
    drop(waker);
    transport::finish_financial_hook(outer, shim, structural_keeper);
    *OBS.lock().unwrap() = None;
    assert!(!fixture.handle_a.usage().fault);
    assert!(!fixture.bank.observed_source_subloans().2);
    let check_actual_closed_driver =
        |result: Result<(), hyper::Error>, _closed: &ActualPairedHostPhysicallyClosed| {
            if let Err(error) = result {
                use std::error::Error as _;
                assert!(
                    error
                        .source()
                        .and_then(|source| source.downcast_ref::<std::io::Error>())
                        .is_some_and(|io| matches!(
                            io.kind(),
                            std::io::ErrorKind::NotConnected | std::io::ErrorKind::BrokenPipe
                        )),
                    "only the exact typed peer-shutdown ENOTCONN/EPIPE after true HostRoot/WorkerTask/transport joins is expected; other protocol/IO errors fail: {error:?}"
                );
            }
        };
    check_actual_closed_driver(control_result, &closed);
    check_actual_closed_driver(bulk_result, &closed);
    drop(networking);
}
