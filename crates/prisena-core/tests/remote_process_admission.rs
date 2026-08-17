use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
    TransportSecurity,
};
use prisena_core::connection_registry::{
    AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
    ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
};
use prisena_core::remote_access::{
    RemoteAccessErrorCode, RemoteReadBudgetPolicy, RemoteReadPurpose, S3ConnectionClient,
};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinSet;

const PROCESS_ACTIVE_ATTEMPTS: usize = 32;
const PROCESS_PENDING_ATTEMPTS: usize = 64;
const CLIENT_ACTIVE_ATTEMPTS: usize = 8;
const CLIENT_PENDING_ATTEMPTS: usize = 16;

struct BlockingHeadFixture {
    endpoint: String,
    calls: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
    released: Arc<AtomicBool>,
    changed: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl BlockingHeadFixture {
    async fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind isolated process-admission fixture");
        let address = listener.local_addr().expect("read fixture address");
        let calls = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let released = Arc::new(AtomicBool::new(false));
        let changed = Arc::new(Notify::new());
        let task = {
            let calls = Arc::clone(&calls);
            let active = Arc::clone(&active);
            let max_active = Arc::clone(&max_active);
            let released = Arc::clone(&released);
            let changed = Arc::clone(&changed);
            tokio::spawn(async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        break;
                    };
                    let calls = Arc::clone(&calls);
                    let active = Arc::clone(&active);
                    let max_active = Arc::clone(&max_active);
                    let released = Arc::clone(&released);
                    let changed = Arc::clone(&changed);
                    tokio::spawn(async move {
                        serve_blocked_head(stream, calls, active, max_active, released, changed)
                            .await;
                    });
                }
            })
        };
        Self {
            endpoint: format!("http://{address}"),
            calls,
            active,
            max_active,
            released,
            changed,
            task,
        }
    }

    async fn wait_for_calls(&self, expected: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.calls.load(Ordering::Acquire) != expected {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the exact active process allowance reaches the HTTP seam");
    }

    fn release(&self) {
        self.released.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
}

impl Drop for BlockingHeadFixture {
    fn drop(&mut self) {
        self.release();
        self.task.abort();
    }
}

async fn serve_blocked_head(
    mut stream: TcpStream,
    calls: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
    released: Arc<AtomicBool>,
    changed: Arc<Notify>,
) {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 2_048];
    loop {
        let read = stream
            .read(&mut buffer)
            .await
            .expect("read process-admission request");
        assert_ne!(read, 0, "request ended before its headers");
        request.extend_from_slice(&buffer[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    assert!(request.starts_with(b"HEAD "));
    calls.fetch_add(1, Ordering::AcqRel);
    let now_active = active.fetch_add(1, Ordering::AcqRel) + 1;
    max_active.fetch_max(now_active, Ordering::AcqRel);
    loop {
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if released.load(Ordering::Acquire) {
            break;
        }
        notified.await;
    }
    stream
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nETag: \"process-etag\"\r\nx-amz-version-id: process-version\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("write process-admission response");
    stream.shutdown().await.expect("close fixture response");
    active.fetch_sub(1, Ordering::AcqRel);
}

async fn five_connection_clients(endpoint: &str) -> Vec<S3ConnectionClient> {
    let config = tempfile::tempdir().expect("create isolated app config directory");
    let settings = match NativeSettings::open(config.path()).expect("open isolated settings") {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("isolated settings begin at first run"),
    };
    let mut authority = ConnectionAuthority::new(settings);
    let mut document_revision = 0_u64;
    let mut bindings = Vec::new();
    for ordinal in 0..5_u32 {
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: document_revision,
                display_name: format!("Process connection {ordinal}"),
                presentation_order: ordinal,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: endpoint.to_owned(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .expect("create one anonymous Connection");
        document_revision += 1;
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous Connection needs no native handoff")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("Connection mutation returns its identity")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: document_revision,
                connection_id: connection_id.clone(),
                display_name: format!("Process root {ordinal}"),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one Mounted Root Specification");
        document_revision += 1;
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mounted Root creation needs no native handoff")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mounted Root mutation returns its identity")
        };
        bindings.push((connection_id, connection_revision, mount_id));
    }

    let mut clients = Vec::new();
    for (connection_id, connection_revision, mount_id) in bindings {
        let lease = authority
            .acquire(AccessIntent {
                connection_id,
                connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire one exact mounted-root lease");
        clients.push(
            S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
                .expect("construct one lease-bound S3 client"),
        );
    }
    clients
}

type ObservationFuture =
    Pin<Box<dyn Future<Output = Result<(), RemoteAccessErrorCode>> + Send + 'static>>;

fn observation(client: S3ConnectionClient, key: String) -> ObservationFuture {
    Box::pin(async move {
        client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe(&key)
            .await
            .map(|_| ())
            .map_err(|error| error.code())
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn process_admission_caps_thirty_two_active_and_sixty_four_pending_without_leaks() {
    let fixture = BlockingHeadFixture::spawn().await;
    let clients = five_connection_clients(&fixture.endpoint).await;
    let admitted_per_connection = CLIENT_ACTIVE_ATTEMPTS + CLIENT_PENDING_ATTEMPTS;
    assert_eq!(
        4 * admitted_per_connection,
        PROCESS_ACTIVE_ATTEMPTS + PROCESS_PENDING_ATTEMPTS
    );

    let mut admitted = JoinSet::new();
    for (connection_ordinal, client) in clients.iter().take(4).enumerate() {
        for request_ordinal in 0..admitted_per_connection {
            let mut future = observation(
                client.clone(),
                format!("process-{connection_ordinal}-{request_ordinal}.parquet"),
            );
            let first_poll = poll_fn(|context| Poll::Ready(future.as_mut().poll(context))).await;
            assert!(
                first_poll.is_pending(),
                "all 96 process active/pending items must be admitted before release"
            );
            admitted.spawn(future);
        }
    }
    fixture.wait_for_calls(PROCESS_ACTIVE_ATTEMPTS).await;
    assert_eq!(
        fixture.active.load(Ordering::Acquire),
        PROCESS_ACTIVE_ATTEMPTS
    );

    let over_capacity = observation(
        clients[4].clone(),
        "process-over-capacity.parquet".to_owned(),
    )
    .await;
    assert_eq!(over_capacity, Err(RemoteAccessErrorCode::ConcurrencyLimit));
    assert_eq!(
        fixture.calls.load(Ordering::Acquire),
        PROCESS_ACTIVE_ATTEMPTS,
        "the sixty-fifth pending item fails before HTTP dispatch"
    );

    fixture.release();
    let mut completed = 0_usize;
    while let Some(result) = admitted.join_next().await {
        result
            .expect("admitted observation task remains joinable")
            .expect("all 96 admitted observations drain after release");
        completed += 1;
    }
    assert_eq!(
        completed,
        PROCESS_ACTIVE_ATTEMPTS + PROCESS_PENDING_ATTEMPTS
    );
    assert_eq!(
        fixture.calls.load(Ordering::Acquire),
        PROCESS_ACTIVE_ATTEMPTS + PROCESS_PENDING_ATTEMPTS
    );
    assert!(fixture.max_active.load(Ordering::Acquire) <= PROCESS_ACTIVE_ATTEMPTS);

    observation(clients[4].clone(), "process-after-drain.parquet".to_owned())
        .await
        .expect("drain returns every process active/pending permit for a clean retry");
    assert_eq!(
        fixture.calls.load(Ordering::Acquire),
        PROCESS_ACTIVE_ATTEMPTS + PROCESS_PENDING_ATTEMPTS + 1
    );
}
