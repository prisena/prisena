use super::*;
use prisena_storage_access::{
    AuthenticationMethod, Backend, BackendFuture, DirectoryBatch, EntryStat, IoContext,
    LIST_DIRECTORY_ENVELOPE, ListRequest, NegotiatedProtection, OPEN_ENVELOPE, OperationEnvelope,
    PHYSICAL_READ_ENVELOPE, Protection, RemoteLocator, RevisionWitness, StatRequest,
    StorageSessionKey, UnsupportedSource,
};
use std::future::{Future, pending};
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use tokio::io::DuplexStream;

const DEADLINE_NS: u64 = 123_456;
const WAIT: Duration = Duration::from_secs(3);

struct Fixture {
    service: HostRangeService,
    peer: DuplexStream,
    calls: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    owner_released: CancellationToken,
}

struct Probe {
    blocked: bool,
    calls: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
}

struct Reading<'a>(&'a AtomicUsize);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Backend for Probe {
    fn list(&self, _: ListRequest, _: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async { Err(StorageFailure::Protocol) })
    }

    fn stat(&self, _: StatRequest, _: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async { Err(StorageFailure::Protocol) })
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async move {
            io.request()?;
            io.attempt()?;
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.active.fetch_add(1, Ordering::AcqRel);
            let _reading = Reading(&self.active);
            if self.blocked {
                return pending().await;
            }
            let mut allowance = io.source_io(u64::from(request.length))?;
            allowance.consumed(u64::from(request.length))?;
            Ok(vec![request.offset as u8; request.length as usize].into_boxed_slice())
        })
    }
}

impl Fixture {
    fn new(
        envelope: OperationEnvelope,
        deadline: Option<Instant>,
        blocked: bool,
        capacity: usize,
    ) -> Self {
        let storage = Arc::new(StorageAccess::new().unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let session = storage
            .session(
                StorageSessionKey {
                    connection_id: "fixture".into(),
                    connection_revision: "revision".into(),
                    credential_binding: "binding".into(),
                    trust_epoch: 1,
                },
                || Probe {
                    blocked,
                    calls: calls.clone(),
                    active: active.clone(),
                },
            )
            .unwrap();
        let operation = storage
            .begin_operation(session, envelope, deadline)
            .unwrap();
        let scope = RequestScope { session, operation };
        let file = BoundFile {
            locator: RemoteLocator::relative("data".into()).unwrap(),
            witness: RevisionWitness::Loopback {
                device: 1,
                inode: 1,
                len: 8 * 1024 * 1024,
                mtime_seconds: 0,
                mtime_nanoseconds: 0,
                ctime_seconds: 0,
                ctime_nanoseconds: 0,
            },
        };
        let (endpoint, peer) = tokio::io::duplex(capacity);
        let owner_released = CancellationToken::new();
        let service = HostRangeService::start(
            endpoint,
            storage,
            scope,
            file,
            DEADLINE_NS,
            owner_released.clone(),
        );
        Self {
            service,
            peer,
            calls,
            active,
            owner_released,
        }
    }

    async fn send(&mut self, id: u64, offset: u64, length: u32) -> Request {
        let request = Request {
            id,
            offset,
            length,
            deadline_ns: DEADLINE_NS,
        };
        within(
            self.peer.write_all(
                &Header {
                    kind: Kind::Read,
                    request,
                }
                .encode()
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        request
    }

    async fn receive(&mut self) -> (Header, Vec<u8>) {
        let mut bytes = [0; HEADER_BYTES];
        within(self.peer.read_exact(&mut bytes)).await.unwrap();
        let header = Header::decode(&bytes).unwrap();
        let mut body = vec![0; header.body_len() as usize];
        within(self.peer.read_exact(&mut body)).await.unwrap();
        (header, body)
    }

    async fn wait_calls(&self, count: usize) {
        within(async {
            while self.calls.load(Ordering::Acquire) < count {
                tokio::task::yield_now().await;
            }
        })
        .await;
    }

    async fn eof(&mut self) {
        let mut byte = [0];
        assert_eq!(within(self.peer.read(&mut byte)).await.unwrap(), 0);
    }
}

#[tokio::test]
async fn owner_release_closes_the_host_endpoint_without_waiting_for_a_supply_answer() {
    let mut fixture = Fixture::new(OPEN_ENVELOPE, None, false, 128);
    fixture.owner_released.cancel();
    assert_eq!(
        within(fixture.service.ended()).await,
        RangeServiceEnd::Released
    );
    assert_eq!(within(fixture.peer.read(&mut [0])).await.unwrap(), 0);
    assert_eq!(fixture.calls.load(Ordering::Acquire), 0);
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(WAIT, future)
        .await
        .expect("Host range service stalled")
}

#[tokio::test]
async fn replies_hold_exact_range_identity_and_drain_normally() {
    let mut fixture = Fixture::new(OPEN_ENVELOPE, None, false, 1024);
    let first = fixture.send(1, 4, 8).await;
    let second = fixture.send(2, 7, 3).await;
    let (header, bytes) = fixture.receive().await;
    let (other, more) = fixture.receive().await;
    for (header, bytes) in [(header, bytes), (other, more)] {
        let expected = if header.request.id == 1 {
            first
        } else {
            second
        };
        header.validate_response(expected).unwrap();
        assert_eq!(bytes, vec![expected.offset as u8; expected.length as usize]);
    }
    assert_eq!(
        within(fixture.service.drain()).await,
        RangeServiceEnd::Drained
    );
    fixture.eof().await;
}

#[tokio::test]
async fn capacity_refusal_is_one_failed_read_and_leaves_the_channel_open() {
    let mut fixture = Fixture::new(PHYSICAL_READ_ENVELOPE, None, false, 1024);
    let requested = fixture.send(1, 0, 8 * 1024 * 1024).await;
    let (header, bytes) = fixture.receive().await;
    header.validate_response(requested).unwrap();
    assert_eq!(
        header.kind,
        Kind::Failed(Failure {
            code: FailureCode::Limit,
            axis: Some(LimitAxis::SourceBytes)
        })
    );
    assert!(bytes.is_empty());
    fixture.send(2, 0, 3).await;
    assert_eq!(fixture.receive().await.1, vec![0; 3]);
    assert_eq!(
        within(fixture.service.drain()).await,
        RangeServiceEnd::Drained
    );
}

#[tokio::test]
async fn idle_deadline_does_not_depend_on_a_read() {
    let deadline = Instant::now() + Duration::from_millis(100);
    let mut fixture = Fixture::new(LIST_DIRECTORY_ENVELOPE, Some(deadline), false, 1024);
    assert_eq!(
        within(fixture.service.ended()).await,
        RangeServiceEnd::Failed(StorageFailure::Deadline)
    );
    fixture.eof().await;
    assert_eq!(fixture.calls.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn host_fences_fail_every_read_then_join_and_close() {
    for reason in [
        StorageFailure::Deadline,
        StorageFailure::Revoked,
        StorageFailure::TrustChanged,
        StorageFailure::PermissionDenied,
        StorageFailure::Protocol,
        StorageFailure::Unauthorized {
            method_mismatch: true,
        },
        StorageFailure::UnsupportedSource(UnsupportedSource::EncryptionZone),
        StorageFailure::ProtectionInsufficient(Some(NegotiatedProtection {
            authentication: AuthenticationMethod::Simple,
            responding_name_node: None,
            service_principal: None,
            ticket_encryption_type: None,
            name_node: Protection::None,
            data_node: Some(Protection::None),
            data_node_cipher: None,
        })),
    ] {
        let mut fixture = Fixture::new(OPEN_ENVELOPE, None, true, 1024);
        let first = fixture.send(1, 0, 4).await;
        let second = fixture.send(2, 4, 4).await;
        fixture.wait_calls(2).await;
        fixture.service.fail(reason.clone());
        for expected in [first, second] {
            let (reply, bytes) = fixture.receive().await;
            reply.validate_response(expected).unwrap();
            assert_eq!(reply.kind, Kind::Failed(range_failure(&reason)));
            assert!(bytes.is_empty());
        }
        assert_eq!(
            within(fixture.service.ended()).await,
            RangeServiceEnd::Failed(reason)
        );
        assert_eq!(fixture.active.load(Ordering::Acquire), 0);
        fixture.eof().await;
    }
}

#[test]
fn protection_refusal_diagnostic_reports_only_observed_links() {
    let reason = StorageFailure::ProtectionInsufficient(Some(NegotiatedProtection {
        authentication: AuthenticationMethod::Kerberos,
        responding_name_node: Some("namenode.internal.example:8020".into()),
        service_principal: Some("hdfs/internal.example@EXAMPLE".into()),
        ticket_encryption_type: Some(20),
        name_node: Protection::Privacy,
        data_node: Some(Protection::Privacy),
        data_node_cipher: Some(prisena_storage_access::DataNodeCipher::AesCtr),
    }));
    let public = range_job_failure(&reason);
    assert_eq!(public.code, "sourceProtectionInsufficient");
    assert_eq!(
        public.diagnostic.unwrap().message,
        "Observed NameNode protection was privacy.\nObserved DataNode protection was privacy with AES/CTR."
    );
    assert!(
        range_job_failure(&StorageFailure::ProtectionInsufficient(None))
            .diagnostic
            .is_none()
    );
}

#[tokio::test]
async fn invalid_request_closes_the_lane_and_fails_the_admitted_read() {
    let mut fixture = Fixture::new(OPEN_ENVELOPE, None, true, 1024);
    let read = fixture.send(1, 0, 4).await;
    fixture.wait_calls(1).await;
    fixture.send(1, 4, 4).await;
    let (reply, _) = fixture.receive().await;
    reply.validate_response(read).unwrap();
    assert_eq!(
        reply.kind,
        Kind::Failed(range_failure(&StorageFailure::Protocol))
    );
    assert_eq!(
        within(fixture.service.ended()).await,
        RangeServiceEnd::Failed(StorageFailure::Protocol)
    );
    fixture.eof().await;
}

#[tokio::test]
async fn partial_response_cannot_block_cancellation() {
    let fixture = Fixture::new(OPEN_ENVELOPE, None, false, 8);
    let (service, mut peer) = (fixture.service, fixture.peer);
    let read = Request {
        id: 1,
        offset: 0,
        length: 4,
        deadline_ns: DEADLINE_NS,
    };
    let sending = async {
        peer.write_all(
            &Header {
                kind: Kind::Read,
                request: read,
            }
            .encode()
            .unwrap(),
        )
        .await
        .unwrap();
        let mut one = [0];
        peer.read_exact(&mut one).await.unwrap();
    };
    within(sending).await;
    service.cancel();
    assert_eq!(within(service.ended()).await, RangeServiceEnd::Canceled);
    let mut remainder = Vec::new();
    within(peer.read_to_end(&mut remainder)).await.unwrap();
    assert!(remainder.len() < HEADER_BYTES);
}
