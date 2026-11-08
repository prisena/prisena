//! Actual SAME raw starter, queue8, serve_raw Future and boxed response body.
//! Ordinary fixture networking/configuration is not Source8/cold qualification.
use super::*;
use crate::grpc::{raw_request::tests as transport, raw_router::RunJobsRouter};
use crate::job::tests::ReaderJoinFixture;
use http_body::Body;
use hyper::body::Incoming;
use std::{pin::Pin, sync::Mutex, task::Poll};
use tokio::native_current_funding::NativeSendTaskOrigin;
use tonic::codegen::Service;
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static OBS: Mutex<Option<Observed>> = Mutex::new(None);
type ObservedTask = (NativeSendTaskOrigin, std::task::Waker, [(usize, Layout); 2]);
struct Observed {
    expected: HdfsExecutionHandle,
    scope: Option<(usize, Layout)>,
    body: Option<(usize, Layout)>,
    task: Option<ObservedTask>,
    join: Option<tokio::task::JoinHandle<()>>,
    reserved: [usize; 3],
    credits: [usize; 3],
    body_credits: usize,
    scope_credits: usize,
    armed: bool,
}
impl Observed {
    fn new(expected: HdfsExecutionHandle) -> Self {
        Self {
            expected,
            scope: None,
            body: None,
            task: None,
            join: None,
            reserved: [0; 3],
            credits: [0; 3],
            body_credits: 0,
            scope_credits: 0,
            armed: false,
        }
    }
}
fn index(operation: SourceOperation) -> usize {
    match operation {
        SourceOperation::TokioMpscChannel => 0,
        SourceOperation::TokioMpscBlock => 1,
        SourceOperation::TokioUnitTask => 2,
        _ => panic!("actual fixed raw source operation"),
    }
}
pub(super) fn source_reserved(operation: SourceOperation) {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        obs.reserved[index(operation)] += 1;
    }
}
pub(super) fn source_credit(operation: SourceOperation) {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        if obs.armed && operation == SourceOperation::TokioUnitTask {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0),
                "actual raw serve Task Cell/invoice System-free before same bank loan"
            );
        }
        obs.credits[index(operation)] += 1;
    }
}
pub(super) fn scope_created(control: &RawControl) {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        let state = control.0.as_ref().unwrap();
        assert!(state.bank.belongs_to_original(&obs.expected));
        assert!(state.original.is_same_original(&obs.expected));
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .unwrap();
        obs.scope = Some((
            (Arc::as_ptr(state) as usize) - offset,
            RawControl::arc_layout().unwrap(),
        ));
    }
}
pub(super) fn scope_credit() {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        if obs.armed {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3),
                "actual data-only source Arc must System-free before its loan"
            );
        }
        obs.scope_credits += 1;
    }
}
pub(in crate::grpc) fn body_created(pointer: usize, layout: Layout) {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        assert!(obs.body.is_none());
        obs.body = Some((pointer, layout));
    }
}
pub(super) fn body_credit() {
    if let Some(obs) = OBS.lock().unwrap().as_mut() {
        if obs.armed {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::source_index_freed(2),
                "actual raw body Box must System-free before body loan"
            );
        }
        obs.body_credits += 1;
    }
}
pub(in crate::grpc) fn spawned(join: tokio::task::JoinHandle<()>) {
    let mut obs = OBS.lock().unwrap();
    if let Some(obs) = obs.as_mut() {
        assert!(obs.join.is_none());
        obs.join = Some(join);
    } else {
        drop(join);
    }
}
pub(in crate::grpc) async fn entered(control: &RawControl) {
    std::future::poll_fn(|cx| {
        let mut obs = OBS.lock().unwrap();
        if let Some(obs) = obs.as_mut() {
            let state = control.0.as_ref().unwrap();
            assert!(state.original.is_same_original(&obs.expected));
            if obs.task.is_none() {
                let task = unsafe {
                    tokio::native_current_funding::capture_current_send_task_origin().unwrap()
                };
                let allocations = task.allocation_observations().unwrap();
                obs.task = Some((task, cx.waker().clone(), allocations));
            }
        }
        Poll::Ready(())
    })
    .await
}
pub(crate) fn financial_profile() -> crate::HdfsOpenResourceProfile {
    let mut profile = transport::fixture_profile();
    let source = RawControl::required_bootstrap().unwrap();
    profile.bootstrap.live_bytes += source.live_bytes;
    profile.bootstrap.ipc_bytes += source.ipc_bytes;
    profile
}
pub(crate) fn predecode_profile(operation: &str) -> Option<crate::HdfsOpenResourceProfile> {
    (operation == "fixture.open").then(financial_profile)
}
pub(crate) fn reader_profile(operation: &str) -> Option<crate::HdfsOpenResourceProfile> {
    (operation == "fixture.open").then(transport::fixture_profile)
}
async fn case(production: bool) {
    let fixture = Arc::new(ReaderJoinFixture::raw_caller());
    let (hook, outer, shim, structural_keeper, _) = transport::financial_hook(&fixture);
    let shared =
        crate::grpc::tests::financial_raw_shared(fixture.runtime.clone(), fixture.context());
    *OBS.lock().unwrap() = Some(Observed::new(fixture.handle_a.clone()));
    let baseline = fixture.bank.observed_source_subloans();
    let (client_io, server_io) = tokio::io::duplex(256 * 1024);
    let service_shared = shared.clone();
    let service_fixture = fixture.clone();
    let service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
        let shared = service_shared.clone();
        let fixture = service_fixture.clone();
        async move {
            if production {
                let ordinary=prisena_format_plugin_contract::grpc_wire::control_lane_server::ControlLaneServer::new(crate::grpc::ControlService(shared.clone()));
                let mut router = RunJobsRouter::new(shared, ordinary);
                return router.call(request).await;
            }
            let binding = request
                .body()
                .native_raw_job_stream_binding()
                .expect("actual raw route binding");
            let channel = shared.job_channel.claim_raw().unwrap();
            shared
                .jobs
                .bind_raw_job_channel(binding.origin(), binding.stream_id(), channel)
                .unwrap();
            // Direct SAME private starter after its production source boundary:
            // genuine prior bank/account, not an invented scope/Some factory.
            let control = RawControl::new(fixture.bank.clone(), fixture.handle_a.clone()).unwrap();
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
    let mut server_builder = hyper::server::conn::http2::Builder::new(transport::Exec);
    server_builder.native_current_read_hook(hook);
    let server = server_builder.serve_connection(transport::io(server_io, 11), service);
    drop(server_builder);
    let server = tokio::spawn(server);
    let (mut client, connection) = hyper::client::conn::http2::Builder::new(transport::Exec)
        .handshake(transport::io(client_io, 4096))
        .await
        .unwrap();
    let driver = tokio::spawn(connection);
    let (input, received) = tokio::sync::mpsc::channel(16);
    let request = hyper::Request::builder()
        .method("POST")
        .uri("http://fixture/prisena.format_worker.v2.ControlLane/RunJobs")
        .header("content-type", "application/grpc")
        .header("x-prisena-job-channel-source-mode", "raw-v1")
        .body(transport::Input(received))
        .unwrap();
    let mut response = client.send_request(request).await.unwrap();
    drop(client);
    assert_eq!(response.status(), 200);
    if production {
        assert_eq!(response.headers().get("grpc-status").unwrap(), "9");
        let obs = OBS.lock().unwrap();
        let obs = obs.as_ref().unwrap();
        assert_eq!(obs.reserved, [0; 3]);
        assert!(
            obs.scope.is_none() && obs.body.is_none() && obs.task.is_none() && obs.join.is_none(),
            "Legacy/closed Source8 cannot reach ANY native queue/task/body constructor"
        );
    } else {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let ready = {
                let obs = OBS.lock().unwrap();
                let obs = obs.as_ref().unwrap();
                obs.task.is_some()
                    && obs.body.is_some()
                    && obs.scope.is_some()
                    && obs.join.is_some()
            };
            if ready {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "actual serve_raw task did not enter"
            );
            tokio::task::yield_now().await;
        }
        let (task, waker, allocations, body, scope, join) = {
            let mut obs = OBS.lock().unwrap();
            let obs = obs.as_mut().unwrap();
            assert_eq!(obs.reserved, [1, 1, 1]);
            assert_eq!(obs.credits, [0; 3]);
            let (task, waker, allocations) = obs.task.take().unwrap();
            (
                task,
                waker,
                allocations,
                obs.body.unwrap(),
                obs.scope.unwrap(),
                obs.join.take().unwrap(),
            )
        };
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_exact_four([
            allocations[0],
            allocations[1],
            body,
            scope,
        ]);
        OBS.lock().unwrap().as_mut().unwrap().armed = true;
        drop(input); // real physical HTTP EOF, never a scripted body or fake ACK
        loop {
            match std::future::poll_fn(|cx| Pin::new(response.body_mut()).poll_frame(cx)).await {
                None => break,
                Some(frame) => {
                    if let Ok(data) = frame.unwrap().into_data() {
                        // HTTP/2 may deliver an empty DATA frame carrying
                        // END_STREAM. That is physical EOF, not a Job event.
                        // Any actual payload remains forbidden in this fixture.
                        assert!(
                            data.is_empty(),
                            "empty real request yields no fabricated data event"
                        );
                    }
                }
            }
        }
        tokio::time::timeout(std::time::Duration::from_secs(3), join)
            .await
            .unwrap()
            .unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let done = OBS.lock().unwrap().as_ref().unwrap().body_credits == 1;
            if done {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "actual raw body owner did not drop"
            );
            tokio::task::yield_now().await;
        }
        assert!(!crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0));
        assert!(!crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3));
        assert!(
            fixture.bank.observed_source_subloans().0 > baseline.0,
            "true late task references hold prior bank debt"
        );
        drop(task);
        drop(waker);
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0));
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_index_freed(2));
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3));
        let obs = OBS.lock().unwrap();
        let obs = obs.as_ref().unwrap();
        assert_eq!(obs.credits, [1, 1, 1]);
        assert_eq!(obs.body_credits, 1);
        assert_eq!(obs.scope_credits, 1);
        assert!(!fixture.bank.observed_source_subloans().2);
    }
    drop(response);
    driver.abort();
    let _ = driver.await;
    server.abort();
    let _ = server.await;
    transport::finish_financial_hook(outer, shim, structural_keeper);
    *OBS.lock().unwrap() = None;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_raw_starter_native_queue8_serve_task_body_box_and_late_refs_use_same_prior_bank() {
    let _serial = SERIAL.lock().await;
    case(false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_production_raw_router_legacy_source_gate_refuses_before_all_native_constructors() {
    let _serial = SERIAL.lock().await;
    case(true).await;
}

#[cfg(feature = "hdfs-reader-test-barriers")]
mod host_joined;
