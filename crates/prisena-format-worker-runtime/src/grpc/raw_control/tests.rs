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
fn index(operation: SourceOperation) -> Option<usize> {
    match operation {
        SourceOperation::TokioMpscChannel => Some(0),
        SourceOperation::TokioMpscBlock => Some(1),
        SourceOperation::TokioUnitTask => Some(2),
        _ => None,
    }
}
pub(super) fn source_reserved(operation: SourceOperation) {
    if let Some(obs) = OBS.lock().unwrap().as_mut()
        && let Some(index) = index(operation)
    {
        obs.reserved[index] += 1;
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
        if let Some(index) = index(operation) {
            obs.credits[index] += 1;
        }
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
#[derive(Debug)]
struct FixtureServiceError(Box<dyn std::error::Error + Send + Sync + 'static>);
impl std::fmt::Display for FixtureServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
impl std::error::Error for FixtureServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[derive(Clone, Default)]
struct JoinedExec(Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>);
impl<F> hyper::rt::Executor<F> for JoinedExec
where
    F: Future + Send + 'static,
    F::Output: Send,
{
    fn execute(&self, future: F) {
        self.0.lock().unwrap().push(tokio::spawn(async move {
            drop(future.await);
        }));
    }
}
impl JoinedExec {
    async fn join_all(&self) {
        loop {
            let tasks = std::mem::take(&mut *self.0.lock().unwrap());
            if tasks.is_empty() {
                break;
            }
            for task in tasks {
                tokio::time::timeout(std::time::Duration::from_secs(3), task)
                    .await
                    .unwrap()
                    .unwrap();
            }
        }
    }
}
struct ServiceDropped(Arc<std::sync::atomic::AtomicUsize>);
impl Drop for ServiceDropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

async fn case(production: bool, require_native_headers: bool, fail_after_binding: bool) {
    let fixture = Arc::new(ReaderJoinFixture::raw_caller());
    let clean_baseline = fixture.bank.observed_source_subloans();
    let (hook, outer, shim, structural_keeper, _) = transport::financial_hook(&fixture);
    let shared =
        crate::grpc::tests::financial_raw_shared(fixture.runtime.clone(), fixture.context());
    *OBS.lock().unwrap() = Some(Observed::new(fixture.handle_a.clone()));
    let baseline = fixture.bank.observed_source_subloans();
    use tokio::io::AsyncReadExt;
    let (client_socket, server_socket) = std::os::unix::net::UnixStream::pair().unwrap();
    let (bulk_socket, bulk_peer_socket) = std::os::unix::net::UnixStream::pair().unwrap();
    let control_abort = server_socket.try_clone().unwrap();
    let bulk_abort = bulk_socket.try_clone().unwrap();
    let control_probe_socket = client_socket.try_clone().unwrap();
    for socket in [
        &client_socket,
        &server_socket,
        &bulk_peer_socket,
        &control_probe_socket,
    ] {
        socket.set_nonblocking(true).unwrap();
    }
    let client_io = tokio::net::UnixStream::from_std(client_socket).unwrap();
    let server_io = tokio::net::UnixStream::from_std(server_socket).unwrap();
    let mut bulk_probe = tokio::net::UnixStream::from_std(bulk_peer_socket).unwrap();
    let mut control_probe = tokio::net::UnixStream::from_std(control_probe_socket).unwrap();
    let abort_lanes = tokio::spawn(crate::grpc::abort_lanes_source(
        shared.shutdown.clone(),
        control_abort,
        bulk_abort,
    ));
    let service_shared = shared.clone();
    let service_fixture = fixture.clone();
    let service_shim = shim.clone();
    let service_dropped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let service_dropped_probe = service_dropped.clone();
    let native_headers = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let service_native_headers = native_headers.clone();
    let service = hyper::service::service_fn(
        move |request: hyper::Request<Incoming>| -> Pin<
            Box<
                dyn Future<
                        Output = Result<
                            hyper::Response<crate::grpc::raw_router::WorkerBody>,
                            FixtureServiceError,
                        >,
                    > + Send
                    + 'static,
            >,
        > {
            let shared = service_shared.clone();
            let fixture = service_fixture.clone();
            let native_headers = service_native_headers.clone();
            let shim = service_shim.clone();
            let dropped = ServiceDropped(service_dropped_probe.clone());
            Box::pin(async move {
                let _dropped = dropped;
                if production {
                    let ordinary=prisena_format_plugin_contract::grpc_wire::control_lane_server::ControlLaneServer::new(crate::grpc::ControlService(shared.clone()));
                    let mut router = RunJobsRouter::new(shared, ordinary);
                    return router.call(request).await.map_err(FixtureServiceError);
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
                let control =
                    RawControl::new(fixture.bank.clone(), fixture.handle_a.clone()).unwrap();
                let expected = control.source();
                shim.bind_financial_response_headers(&binding, &control)
                    .unwrap();
                let pressure = if fail_after_binding {
                    Some(fixture.bank.reserve_remaining_source_for_test().unwrap())
                } else {
                    None
                };
                let response = RunJobsRouter::start_prepaid(
                    shared,
                    request,
                    channel,
                    control,
                    binding.origin().clone(),
                )
                .await;
                drop(pressure);
                if let Ok(response) = &response {
                    native_headers.store(
                        response.headers().validate_native_scope(&expected).is_ok(),
                        std::sync::atomic::Ordering::SeqCst,
                    );
                }
                response.map_err(FixtureServiceError)
            })
        },
    );
    let joined = JoinedExec::default();
    let mut server_builder = hyper::server::conn::http2::Builder::new(joined.clone());
    server_builder
        .native_current_read_hook(hook)
        .auto_date_header(false);
    let server = server_builder.serve_connection(transport::io(server_io, 11), service);
    drop(server_builder);
    let server = tokio::spawn(server);
    let (mut client, connection) = hyper::client::conn::http2::Builder::new(joined.clone())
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
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        client.send_request(request),
    )
    .await
    .unwrap();
    drop(client);
    if production || fail_after_binding {
        assert!(
            response.is_err(),
            "hard close emits no successful HTTP response headers"
        );
        assert!(shared.shutdown.is_cancelled());
        drop(input);
        tokio::time::timeout(std::time::Duration::from_secs(3), abort_lanes)
            .await
            .unwrap()
            .unwrap();
        let _driver_exit = tokio::time::timeout(std::time::Duration::from_secs(3), driver)
            .await
            .unwrap()
            .expect("actual client H2 Task did not panic");
        let _server_exit = tokio::time::timeout(std::time::Duration::from_secs(3), server)
            .await
            .unwrap()
            .expect("actual server H2 Task did not panic");
        joined.join_all().await;
        let mut eof = [0];
        assert_eq!(
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                control_probe.read(&mut eof)
            )
            .await
            .unwrap()
            .unwrap(),
            0
        );
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(3), bulk_probe.read(&mut eof))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        drop(bulk_socket);
        assert_eq!(
            service_dropped.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "actual pending service future dropped and its Task joined"
        );
        let scope = OBS.lock().unwrap().as_ref().unwrap().scope;
        let _watch = scope.map(|scope| {
            crate::hdfs_execution::tests::sender_deallocation::watch_exact_four([scope; 4])
        });
        if fail_after_binding {
            OBS.lock().unwrap().as_mut().unwrap().armed = true;
        }
        shim.release_financial_response_headers();
        {
            let obs = OBS.lock().unwrap();
            let obs = obs.as_ref().unwrap();
            assert_eq!(obs.reserved, [0; 3]);
            assert!(
                obs.body.is_none() && obs.task.is_none() && obs.join.is_none(),
                "failed construction creates no native queue/task/body"
            );
            assert_eq!(obs.scope_credits, usize::from(fail_after_binding));
        }
        drop(_watch);
        drop(shared);
        transport::finish_financial_hook(outer, shim, structural_keeper);
        assert_eq!(fixture.bank.observed_source_subloans(), clean_baseline);
        *OBS.lock().unwrap() = None;
        return;
    }
    let mut response = response.unwrap();
    assert_eq!(response.status(), 200);
    {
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
                Some(Err(_closed)) => {
                    assert!(
                        shared.shutdown.is_cancelled(),
                        "transport may end only after the real source shutdown"
                    );
                    break;
                }
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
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
        assert!(
            !crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3),
            "independent header custody still holds the original Scope"
        );
        drop(response);
        tokio::time::timeout(std::time::Duration::from_secs(3), abort_lanes)
            .await
            .unwrap()
            .unwrap();
        let _driver_exit = tokio::time::timeout(std::time::Duration::from_secs(3), driver)
            .await
            .unwrap()
            .expect("actual client H2 Task did not panic");
        let _server_exit = tokio::time::timeout(std::time::Duration::from_secs(3), server)
            .await
            .unwrap()
            .expect("actual server H2 Task did not panic");
        joined.join_all().await;
        let mut eof = [0];
        assert_eq!(
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                control_probe.read(&mut eof)
            )
            .await
            .unwrap()
            .unwrap(),
            0
        );
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(3), bulk_probe.read(&mut eof))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        drop(bulk_socket);
        shim.release_financial_response_headers();
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_index_freed(3));
        let obs = OBS.lock().unwrap();
        let obs = obs.as_ref().unwrap();
        assert_eq!(obs.credits, [1, 1, 1]);
        assert_eq!(obs.body_credits, 1);
        assert_eq!(obs.scope_credits, 1);
        assert!(!fixture.bank.observed_source_subloans().2);
    }
    drop(shared);
    transport::finish_financial_hook(outer, shim, structural_keeper);
    assert_eq!(fixture.bank.observed_source_subloans(), clean_baseline);
    *OBS.lock().unwrap() = None;
    if require_native_headers {
        assert!(
            native_headers.load(std::sync::atomic::Ordering::SeqCst),
            "the real raw starter's response headers retain the SAME prior original"
        );
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_raw_starter_native_queue8_serve_task_body_box_and_late_refs_use_same_prior_bank() {
    let _serial = SERIAL.lock().await;
    case(false, false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_production_raw_router_legacy_source_gate_refuses_before_all_native_constructors() {
    let _serial = SERIAL.lock().await;
    case(true, false, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_raw_starter_response_headers_use_same_prior_original() {
    let _serial = SERIAL.lock().await;
    case(false, true, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_raw_starter_after_header_binding_quota_refusal_hard_closes_without_http_success() {
    let _serial = SERIAL.lock().await;
    case(false, false, true).await;
}

#[test]
fn fixed_response_header_map_keeps_prior_original_through_late_name_alias() {
    let fixture = ReaderJoinFixture::raw_caller();
    let control = RawControl::new(fixture.bank.clone(), fixture.handle_a.clone()).unwrap();
    let scope = control.source();
    let baseline = fixture.bank.observed_source_subloans();
    let headers = control.response_headers().unwrap();
    headers.validate_native_scope(&scope).unwrap();
    assert_eq!(headers.len(), 2);
    let foreign_fixture = ReaderJoinFixture::raw_caller();
    let foreign_control = RawControl::new(
        foreign_fixture.bank.clone(),
        foreign_fixture.handle_a.clone(),
    )
    .unwrap();
    assert!(
        headers
            .validate_native_scope(&foreign_control.source())
            .is_err()
    );
    let alias = headers
        .keys()
        .find(|name| name.as_str() == RESPONSE_MODE_HEADER)
        .unwrap()
        .clone();
    drop(headers);
    assert!(
        fixture.bank.observed_source_subloans().0 > baseline.0,
        "the actual last custom-name alias still owns its prior original loan"
    );
    drop(alias);
    assert_eq!(fixture.bank.observed_source_subloans(), baseline);
    drop(scope);
    drop(control);
    drop(foreign_control);
}

#[cfg(feature = "hdfs-reader-test-barriers")]
mod host_joined;
