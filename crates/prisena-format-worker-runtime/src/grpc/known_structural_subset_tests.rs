//! Actual source/caller component test. The trusted Host512 side is a finite
//! transport fixture; Core's SAME aggregate predebit remains independently tested.
//! This never qualifies the paired artifact/native workflow or full Source.
trait SharedCustodyTestExt {
    fn source_scopes(
        &self,
    ) -> Result<[bytes::native_funding::ConnectionControlScopeRef; 3], crate::PayloadMemoryError>;
}
impl SharedCustodyTestExt
    for prisena_format_plugin_contract::connection_control_base::StructuralCustodyStorage
{
    fn source_scopes(
        &self,
    ) -> Result<[bytes::native_funding::ConnectionControlScopeRef; 3], crate::PayloadMemoryError>
    {
        crate::projection_memory::NativeConnectionBaseCustody::storage_source_scopes(self)
    }
}
use super::*;
use crate::job::NativeServerOriginSink;
use prisena_format_plugin_contract::{
    connection_control_base as base,
    grpc_wire::{bulk_lane_server::BulkLaneServer, control_lane_server::ControlLaneServer},
};
use std::os::fd::AsFd;
use tokio::io::AsyncWriteExt;

/// Ordinary startup frames create the real source Store's first four-slot
/// backing before HDFS adoption. No native current/Source/Ready is fabricated.
async fn open_ordinary_stream(client: &mut UnixStream) {
    client
        .write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n")
        .await
        .unwrap();
    client
        .write_all(&[0, 0, 0, 4, 0, 0, 0, 0, 0])
        .await
        .unwrap();
    // HPACK static GET, '/', 'http', and a literal indexed-name authority.
    let headers = [
        0x82, 0x84, 0x86, 0x01, 9, b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't',
    ];
    let frame = [0, 0, headers.len() as u8, 1, 5, 0, 0, 0, 1];
    client.write_all(&frame).await.unwrap();
    client.write_all(&headers).await.unwrap();
}

#[tokio::test]
async fn actual144_512_original_import_three_scopes_two_origins_unavailable_aliases_and_nonce_retry()
 {
    use prisena_format_plugin_contract::{PlatformIdentity, lifecycle_test_operation_catalog_v1};
    use tonic::transport::server::{NativeCurrentReadHook, NativeCurrentReadResolver};
    let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
        operating_system: "macos".into(),
        architecture: "aarch64".into(),
    });
    let expected = GrpcWorkerRuntimeConfig {
        operation_contract: catalog.operation_contract.clone(),
        operation_catalog: catalog,
        worker_group_id: "test.worker".into(),
        launch_nonce: "1".repeat(64),
        process_epoch: "epoch".into(),
        connection_epoch: 1,
    };
    let shutdown = CancellationToken::new();
    let (host, worker) = StdUnixDatagram::pair().unwrap();
    host.set_nonblocking(true).unwrap();
    let jobs = JobRuntime::new(
        &expected.operation_catalog,
        JobRuntimePolicy::default(),
        rejecting_adapter(),
        CallContext {
            worker_epoch: Some("epoch".into()),
            connection_epoch: 1,
        },
        expected.worker_group_id.clone(),
        shutdown.clone(),
        DescriptorInbox::new(worker).unwrap(),
    )
    .unwrap();
    jobs.set_native_predecode_profile(crate::source_metadata::tests::compiled_predecode);
    let state = Arc::new(SharedState {
        expected,
        binding: Some(Box::new(std::sync::Mutex::new(BindingState::default()))),
        shutdown: shutdown.clone(),
        jobs: jobs.clone(),
        bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
        job_channel: job_channel::JobChannelSlot::default(),
        source_payment: std::mem::ManuallyDrop::new(None),
        bulk_payment: std::mem::ManuallyDrop::new(None),
    });
    let sink: Arc<dyn NativeServerOriginSink> = state.clone();
    jobs.set_native_origin_sink(Arc::downgrade(&sink)).unwrap();
    drop(sink);
    // Real source-owned Origins are captured only by the explicit existing
    // Control/Bulk server hooks, not constructed from labels or fixture numbers.
    let (mut control_client, control_io) = UnixStream::pair().unwrap();
    let (mut bulk_client, bulk_io) = UnixStream::pair().unwrap();
    let control_registry: Arc<dyn NativeCurrentReadResolver> = jobs.clone();
    let bulk_registry: Arc<dyn NativeCurrentReadResolver> = jobs.clone();
    let control_hook =
        unsafe { NativeCurrentReadHook::from_existing_control_registry(control_registry) };
    let bulk_hook = unsafe { NativeCurrentReadHook::from_existing_bulk_registry(bulk_registry) };
    let control_incoming =
        stream::once(async move { Ok::<_, io::Error>(control_io) }).chain(stream::pending());
    let bulk_incoming =
        stream::once(async move { Ok::<_, io::Error>(bulk_io) }).chain(stream::pending());
    let control_shutdown = shutdown.clone();
    let control_service = ControlLaneServer::new(ControlService(state.clone()));
    let control_task = tokio::spawn(async move {
        Server::builder()
            .native_current_read_hook(control_hook)
            .add_service(control_service)
            .serve_with_incoming_shutdown(control_incoming, control_shutdown.cancelled_owned())
            .await
    });
    let bulk_shutdown = shutdown.clone();
    let bulk_service = BulkLaneServer::new(BulkService(state.clone()));
    let bulk_task = tokio::spawn(async move {
        Server::builder()
            .native_current_read_hook(bulk_hook)
            .add_service(bulk_service)
            .serve_with_incoming_shutdown(bulk_incoming, bulk_shutdown.cancelled_owned())
            .await
    });
    // The real ordinary binding validator supplies each exact label. The
    // source Origin itself came from actual independently constructed servers.
    let bootstrap = "4".repeat(64);
    for lane in [Lane::Control, Lane::Bulk] {
        let config = &state.expected;
        let contract = &config.operation_contract;
        let binding = LaneBinding {
            contract: Some(ContractIdentity {
                version: Some(contract.operation_contract_version.clone()),
                descriptor_sha256: Some(contract.protobuf_descriptor_sha256.0.clone()),
                semantic_sha256: Some(contract.semantic_revisions_sha256.0.clone()),
                contract_sha256: Some(contract.operation_contract_digest_sha256.0.clone()),
            }),
            catalog_sha256: Some(operation_catalog_sha256(&config.operation_catalog).0),
            launch_nonce: Some(config.launch_nonce.clone()),
            worker_epoch: Some(config.process_epoch.clone()),
            bootstrap_nonce: Some(bootstrap.clone()),
            lane: lane as i32,
            connection_epoch: config.connection_epoch,
        };
        state
            .hello(
                LaneHelloRequest {
                    binding: Some(binding),
                },
                lane,
            )
            .await
            .unwrap();
    }
    open_ordinary_stream(&mut control_client).await;
    open_ordinary_stream(&mut bulk_client).await;
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let ready = {
                let binding = state.binding().lock().unwrap();
                binding.server_origins.iter().all(|origin| {
                    origin
                        .as_ref()
                        .is_some_and(|origin| origin.stream_store_capacity().unwrap() == 4)
                })
            };
            if ready {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("both actual source stores constructed ordinary capacity4");
    let deadline = crate::source_range::monotonic_ns().unwrap() + 10_000_000_000;
    let (fd, metadata) =
        crate::source_metadata::tests::pregrant_fixture_with(Some(deadline), Some("epoch"));
    let mut metadata_wire =
        [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
    metadata.encode(&mut metadata_wire).unwrap();
    crate::descriptor_lane::tests::send(&host, &metadata_wire, &[fd.as_fd()]);
    drop(fd);
    jobs.before_control_copy().unwrap();
    let mut received = [0; base::FRAME_BYTES];
    assert_eq!(host.recv(&mut received).unwrap(), metadata_wire.len());
    let ready = prisena_format_plugin_contract::reader_pregrant::PregrantFrame::decode(
        &received[..metadata_wire.len()],
        0,
    )
    .unwrap();
    assert_eq!(
        ready.kind,
        prisena_format_plugin_contract::reader_pregrant::Kind::Ready
    );
    assert_eq!(
        jobs.payload_reserved_for_test(),
        0,
        "metadata original is not a second payload ledger"
    );
    let profile = crate::projection_memory::KnownStructuralSubset::compiled().unwrap();
    let labels = state
        .binding()
        .lock()
        .unwrap()
        .generation_labels
        .map(Option::unwrap);
    let frame = base::Frame {
        kind: base::Kind::Prepare,
        worker_epoch: "epoch",
        connection_epoch: 1,
        control_generation: labels[0],
        bulk_generation: labels[1],
        base_nonce: [3; 32],
        profile_digest: profile.digest,
        // Trusted Host-side transport fixture only. This scalar is never used
        // to set Worker capacity or claim an actual Core aggregate prepayment.
        host_predebited_bytes: size_of::<base::Frame<'static>>() as u64,
        worker_predebited_bytes: profile.parts.iter().sum::<usize>() as u64,
        worker_control_bytes: profile.parts[0] as u64,
        worker_bulk_bytes: profile.parts[1] as u64,
        worker_shared_bytes: profile.parts[2] as u64,
        preparation_owner: base::PreparationOwnerKind::OriginalOpenPreJob,
        preparation_nonce: metadata.operation_pregrant,
        preparation_deadline_ns: deadline,
        rejection: None,
    };
    // Wrong exact Hello generation, original nonce, immutable deadline and
    // digest all refuse before import, leaving the SAME original node live.
    for field in 0..4 {
        let mut wrong = frame;
        match field {
            0 => wrong.control_generation[0] ^= 1,
            1 => wrong.preparation_nonce[0] ^= 1,
            2 => wrong.preparation_deadline_ns += 1,
            _ => wrong.profile_digest[0] ^= 1,
        }
        let mut wire = [0; base::FRAME_BYTES];
        wrong.encode(&mut wire).unwrap();
        crate::descriptor_lane::tests::send(&host, &wire, &[]);
        assert!(
            jobs.before_control_copy().is_err(),
            "wrong original field {field}"
        );
        assert_eq!(jobs.payload_reserved_for_test(), 0);
    }
    let mut wire = [0; base::FRAME_BYTES];
    frame.encode(&mut wire).unwrap();
    crate::descriptor_lane::tests::send(&host, &wire, &[]);
    jobs.before_control_copy().unwrap();
    assert_eq!(host.recv(&mut received).unwrap(), base::FRAME_BYTES);
    let reply = base::Frame::decode(&received, 0, false).unwrap();
    assert!(reply.is_reply_for(&frame));
    assert_eq!(reply.kind, base::Kind::Rejected);
    assert_eq!(reply.rejection, Some(base::Rejection::Unavailable));
    assert_eq!(
        jobs.payload_reserved_for_test(),
        frame.worker_predebited_bytes
    );
    let alias = state
        .binding()
        .lock()
        .unwrap()
        .partial_base
        .as_ref()
        .unwrap()
        .source_scopes()
        .unwrap()[0]
        .clone();
    // SAME actual Store now owns its genuine lane scope: foreign re-adoption
    // refuses and retains the entire original backing/invoice/custodian.
    {
        let binding = state.binding().lock().unwrap();
        let scopes = binding
            .partial_base
            .as_ref()
            .unwrap()
            .source_scopes()
            .unwrap();
        assert!(
            binding.server_origins[0]
                .as_ref()
                .unwrap()
                .try_install_known_stream_and_frame_base_4_8(&scopes[1])
                .is_err()
        );
    }
    let mut retry = frame;
    retry.base_nonce[0] ^= 1;
    retry.encode(&mut wire).unwrap();
    crate::descriptor_lane::tests::send(&host, &wire, &[]);
    assert!(
        jobs.before_control_copy().is_err(),
        "new nonce cannot refinance SAME epoch"
    );
    assert_eq!(
        jobs.payload_reserved_for_test(),
        frame.worker_predebited_bytes
    );
    assert!(
        !shutdown.is_cancelled(),
        "component refusal does not cancel ordinary shared Worker"
    );
    drop((control_client, bulk_client));
    shutdown.cancel();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), control_task)
        .await
        .unwrap()
        .unwrap();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), bulk_task)
        .await
        .unwrap()
        .unwrap();
    jobs.detach_native_origin_sink();
    let origins = {
        let mut binding = state.binding().lock().unwrap();
        let origins = std::mem::take(&mut binding.server_origins);
        let mut custody = crate::projection_memory::NativeConnectionBaseCustody::from_storage(
            binding.partial_base.take().unwrap(),
        );
        assert!(
            !custody.try_retire().unwrap(),
            "actual source backing/Scope aliases are still live"
        );
        binding.partial_base = Some(custody.into_storage());
        origins
    };
    drop(origins); // actual h2 Store pointer backing+Invoice frees before its fee
    let ledger = jobs.metadata_runtime_test_ledger();
    let physical = super::native_runtime_retirement::finish(state);
    tokio::pin!(physical);
    assert!(
        futures_util::poll!(&mut physical).is_pending(),
        "actual external Runtime owner prevents its fields/shell credit"
    );
    assert_eq!(
        jobs.payload_reserved_for_test(),
        frame.worker_predebited_bytes
    );
    drop(jobs);
    assert!(
        futures_util::poll!(&mut physical).is_pending(),
        "separate real caller Scope alias retains original debt"
    );
    assert_eq!(ledger.usage().reserved, frame.worker_predebited_bytes);
    drop(alias);
    let completed = tokio::time::timeout(std::time::Duration::from_secs(2), physical)
        .await
        .unwrap();
    assert!(
        completed.is_ok(),
        "actual Scope Arcs then actual Record Box physically free after whole RuntimeState consumer"
    );
    assert_eq!(ledger.usage().reserved, 0);
    assert!(ledger.native_base_usage().unwrap().is_none());
}
