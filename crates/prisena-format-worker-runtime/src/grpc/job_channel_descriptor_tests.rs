use super::*;
use crate::descriptor_lane::DescriptorInbox;
use crate::grpc::{BindingState, GrpcWorkerRuntimeConfig};
use crate::job::{JobRuntime, JobRuntimePolicy, rejecting_adapter};
use prisena_format_plugin_contract::grpc::AGGREGATE_BULK_BUFFER_BYTES;
use prisena_format_plugin_contract::grpc_wire::{
    LocalSourceAuthority, LocalSourceForm, SourceAuthority, SubmitJobRequest, source_authority,
};
use prisena_format_plugin_contract::{PlatformIdentity, lifecycle_test_operation_catalog_v1};
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

fn state() -> (Arc<SharedState>, UnixDatagram) {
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
    let (host, worker) = UnixDatagram::pair().unwrap();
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
    (
        Arc::new(SharedState {
            expected,
            binding: Some(Box::new(std::sync::Mutex::new(BindingState {
                bootstrap_nonce: Some("4".repeat(64)),
                control_bound: true,
                bulk_bound: true,
                server_origins: [None, None],
                generation_labels: [None, None],
                partial_base: None,
            }))),
            shutdown,
            jobs,
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            job_channel: JobChannelSlot::default(),
            source_payment: std::mem::ManuallyDrop::new(None),
            bulk_payment: std::mem::ManuallyDrop::new(None),
        }),
        host,
    )
}

fn delivery(host: &UnixDatagram, ticket: &str) -> UnixStream {
    let (observer, right) = UnixStream::pair().unwrap();
    observer.set_nonblocking(true).unwrap();
    crate::descriptor_lane::tests::send(host, ticket.as_bytes(), &[right.as_fd()]);
    observer
}

fn submit_request(sequence: u64, context: CallContext, ticket: String) -> JobRequest {
    JobRequest {
        request: sequence,
        body: Some(job_request::Body::Submit(Box::new(SubmitJobRequest {
            context: Some(context),
            // Missing owner deliberately rejects before operation/source-kind
            // validation. The right must already belong to the Submit guard.
            source_authority: Some(SourceAuthority {
                source_reference: Some("source-1".into()),
                scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                    form: LocalSourceForm::StandaloneFile as i32,
                    canonical_path: b"/display-only".to_vec(),
                    descriptor_ticket: Some(ticket),
                    ..Default::default()
                })),
            }),
            ..Default::default()
        }))),
    }
}

#[tokio::test]
async fn ordinary_authenticated_rejection_closes_its_right_without_closing_the_epoch() {
    let (shared, host) = state();
    let ticket = "1".repeat(32);
    let mut observer = delivery(&host, &ticket);
    let (requests, stream) = mpsc::channel(1);
    let (events, mut received) = mpsc::channel(1);
    let channel = shared.job_channel.claim().unwrap();
    let served = tokio::spawn(serve(
        Arc::clone(&shared),
        channel,
        ReceiverStream::new(stream),
        events,
    ));
    requests
        .send(Ok(submit_request(1, shared.call_context(), ticket)))
        .await
        .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(2), received.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let ChannelEvent::Ordinary(event) = event else {
        panic!("ordinary descriptor rejection event")
    };
    assert!(matches!(
        event.event,
        Some(job_event::Event::Ack(JobAck {
            outcome: Some(job_ack::Outcome::Rejected(_)),
            ..
        }))
    ));
    assert_eq!(observer.read(&mut [0]).unwrap(), 0);
    assert!(!shared.shutdown.is_cancelled());
    drop(requests);
    served.await.unwrap();
    assert!(shared.shutdown.is_cancelled());
}

#[tokio::test]
async fn duplicate_and_unauthenticated_submits_close_received_and_unread_rights() {
    for unauthorized in [false, true] {
        let (shared, host) = state();
        let ticket = "1".repeat(32);
        let mut named = delivery(&host, &ticket);
        let mut unrelated = delivery(&host, &"2".repeat(32));
        let (requests, stream) = mpsc::channel(1);
        let (events, mut received) = mpsc::channel(1);
        let channel = shared.job_channel.claim().unwrap();
        let served = tokio::spawn(serve(
            Arc::clone(&shared),
            channel,
            ReceiverStream::new(stream),
            events,
        ));
        let mut context = shared.call_context();
        if unauthorized {
            context.worker_epoch = Some("foreign-epoch".into());
        }
        // Request zero is a sequence replay. A foreign context must be fenced
        // before the guard claims anything; lane teardown closes both rights.
        requests
            .send(Ok(submit_request(0, context, ticket)))
            .await
            .unwrap();
        let event = tokio::time::timeout(Duration::from_secs(2), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(event.is_err());
        served.await.unwrap();
        assert_eq!(named.read(&mut [0]).unwrap(), 0);
        assert_eq!(unrelated.read(&mut [0]).unwrap(), 0);
        assert!(shared.shutdown.is_cancelled());
    }
}

#[tokio::test]
async fn ending_the_channel_without_submit_releases_unread_rights_and_the_epoch() {
    let (shared, host) = state();
    let mut observer = delivery(&host, &"1".repeat(32));
    let (requests, stream) = mpsc::channel(1);
    let (events, _received) = mpsc::channel(1);
    let channel = shared.job_channel.claim().unwrap();
    let served = tokio::spawn(serve(
        Arc::clone(&shared),
        channel,
        ReceiverStream::new(stream),
        events,
    ));
    drop(requests);
    served.await.unwrap();
    assert!(shared.shutdown.is_cancelled());
    assert_eq!(observer.read(&mut [0]).unwrap(), 0);
}
