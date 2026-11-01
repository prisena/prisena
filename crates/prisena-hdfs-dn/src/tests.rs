//! B-HD32 / T-N5: deterministic defensive checks with the fictitious memory
//! peer. No sockets or tasks exist; live-stream counters describe test owners.
//! Native socket/Reader/Job account qualification remains separate evidence.
use super::*;
use crate::test_support::{self as fixture, Case, Peer};
use prisena_hdfs_contract::{DataNodeMappingInput, EndpointInput, ServiceBindingInput};
use prisena_hdfs_nn::sasl::Phase;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct Ledger {
    live: AtomicUsize,
    live_bytes: AtomicUsize,
    claims: AtomicUsize,
    connections: AtomicUsize,
    fail_claim: AtomicUsize,
    events: Mutex<Vec<Spending>>,
}
#[derive(Default)]
struct TestFunding(Arc<Ledger>);
struct Permit {
    ledger: Arc<Ledger>,
    bytes: usize,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.ledger.live.fetch_sub(1, Ordering::SeqCst);
        self.ledger
            .live_bytes
            .fetch_sub(self.bytes, Ordering::SeqCst);
    }
}
impl TestFunding {
    fn new() -> Self {
        let this = Self::default();
        *this.0.events.lock().unwrap() = Vec::with_capacity(200_000);
        this
    }
    fn baseline(&self) {
        assert_eq!(self.0.live.load(Ordering::SeqCst), 0);
        assert_eq!(self.0.live_bytes.load(Ordering::SeqCst), 0);
    }
    fn sum(&self, event: fn(Spending) -> u64) -> u64 {
        self.0
            .events
            .lock()
            .unwrap()
            .iter()
            .copied()
            .map(event)
            .sum()
    }
}
impl Funding for TestFunding {
    type Permit = Permit;
    fn reserve_connection(&self, claim: Claim, _: SegmentAllowance) -> Result<Permit> {
        self.0.connections.fetch_add(1, Ordering::SeqCst);
        self.reserve(claim)
    }
    fn reserve(&self, claim: Claim) -> Result<Permit> {
        let ordinal = self.0.claims.fetch_add(1, Ordering::SeqCst) + 1;
        if ordinal == self.0.fail_claim.load(Ordering::SeqCst) {
            return Err(Failure::Funding);
        }
        self.0.live.fetch_add(1, Ordering::SeqCst);
        self.0.live_bytes.fetch_add(claim.bytes, Ordering::SeqCst);
        Ok(Permit {
            ledger: Arc::clone(&self.0),
            bytes: claim.bytes,
        })
    }
    fn record(&self, spending: Spending) {
        self.0.events.lock().unwrap().push(spending);
    }
}
struct TestControl {
    now: AtomicI64,
    calls: AtomicUsize,
    fail_at: AtomicUsize,
    reason: Failure,
}
impl Default for TestControl {
    fn default() -> Self {
        Self {
            now: AtomicI64::new(fixture::NOW),
            calls: AtomicUsize::new(0),
            fail_at: AtomicUsize::new(usize::MAX),
            reason: Failure::Canceled,
        }
    }
}
impl Control for TestControl {
    fn checkpoint(&self) -> Result<CheckedTime> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call >= self.fail_at.load(Ordering::SeqCst) {
            return Err(self.reason);
        }
        CheckedTime::new(self.now.load(Ordering::SeqCst), fixture::MICROSECONDS)
            .map_err(|_| Failure::Clock)
    }
    async fn changed(&self) {
        std::future::poll_fn(|_| {
            if self.calls.load(Ordering::SeqCst) >= self.fail_at.load(Ordering::SeqCst) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    }
}
fn config(client: &str, service: &str) -> HdfsConnectionConfigV1 {
    HdfsConnectionConfigV1::new(
        "PRISENA.TEST",
        client,
        &[EndpointInput {
            host: "127.0.0.1",
            port: 18088,
        }],
        ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 18020,
            },
            principal: "nn/fixture.test@PRISENA.TEST",
        },
        &[DataNodeMappingInput {
            advertised: EndpointInput {
                host: "127.0.0.1",
                port: 19866,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port: 19868,
            },
            principal: service,
        }],
    )
    .unwrap()
}
fn binding(config: &HdfsConnectionConfigV1) -> DataNodeBinding<'_> {
    DataNodeBinding {
        config,
        mapping_ordinal: 0,
        numeric: "127.0.0.1:19868".parse().unwrap(),
    }
}
fn limits() -> Limits {
    Limits {
        deadline: Instant::now() + Duration::from_secs(3600),
        allowance: SegmentAllowance {
            max_stream_bytes: 16 * 1024 * 1024,
            max_data_bytes: MAX_SEGMENT_DATA_BYTES,
        },
    }
}
fn assert_redacted(error: Failure) {
    let diagnostic = format!("{error:?} {error}");
    for secret in [
        &fixture::SESSION_KEY[..],
        &fixture::ACCEPTOR_KEY,
        &fixture::TICKET_CIPHER,
        &fixture::TOKEN_PASSWORD,
        fixture::TOKEN_IDENTIFIER,
    ] {
        let hex = secret
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert!(!diagnostic.to_lowercase().contains(&hex));
        assert!(!diagnostic.contains(&format!("{secret:?}")));
    }
    assert!(!diagnostic.contains("fictitious private peer text"));
    assert!(!diagnostic.contains(fixture::POOL));
}
fn assert_io_spending(funding: &TestFunding, observer: &fixture::Observer) {
    let counts = observer.counts();
    assert_eq!(
        funding.sum(|e| if let Spending::StreamSent(n) = e {
            n
        } else {
            0
        }),
        counts.sent as u64
    );
    assert_eq!(
        funding.sum(|e| if let Spending::StreamReceived(n) = e {
            n
        } else {
            0
        }),
        counts.received as u64
    );
}

/// B-HD31 unit control: CRC32 and CRC32C, both subkey choices, arbitrary stream
/// fragmentation, checksum-aligned/discarded data and a partial final chunk all
/// yield exact oracle bytes only after CHECKSUM_OK, write EOF and peer EOF.
#[tokio::test(flavor = "current_thread")]
async fn reads_checked_segment_and_retains_original_output_payment() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    for (case, crc32c, stride, block_length, offset, length, fragment) in [
        (Case::Normal, true, 512, 1537, 13, 1524, 701),
        (Case::Normal, false, 512, 1537, 13, 701, 1),
        (Case::NoAcceptorSubkey, true, 512, 1537, 513, 701, 511),
        (
            Case::Normal,
            false,
            65_536,
            800_001,
            65_537,
            700_000,
            16 * 1024,
        ),
        (Case::Normal, true, 513, 4105, 514, 2000, 701),
    ] {
        let funding = TestFunding::new();
        let control = TestControl::default();
        let peer = Peer {
            case,
            checksum_crc32c: crc32c,
            stride,
            block_length,
            record_bytes: fragment,
            io_bytes: 4093,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        let output = peer
            .read(
                binding(&config),
                fixture::segment(block_length, offset, length),
                &fixture::credential(),
                &control,
                &funding,
                limits(),
            )
            .await
            .unwrap();
        assert_eq!(
            output.as_bytes(),
            fixture::oracle(offset as usize, length as usize)
        );
        let proof = output.proof();
        assert_eq!(proof.message_key_enctype, 20);
        assert_eq!(proof.expected_key_bytes, 32);
        assert_eq!(proof.acceptor_subkey, case != Case::NoAcceptorSubkey);
        assert_eq!(proof.requested_flags, 62);
        assert!(proof.auth_conf && proof.acknowledged && proof.eof);
        assert!(proof.progress.validated_checksums > 0);
        assert!(proof.progress.validated_packet_data_bytes >= length);
        let counts = observer.counts();
        assert_eq!(
            (
                counts.attempts,
                counts.read_requests,
                counts.acknowledgements,
                counts.write_eof,
                counts.eof,
                counts.live_streams
            ),
            (1, 1, 1, 1, 1, 0)
        );
        assert_eq!(proof.progress.sent_stream_bytes, counts.sent as u64);
        assert_eq!(proof.progress.received_stream_bytes, counts.received as u64);
        assert_eq!(
            funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
            length
        );
        assert_eq!(funding.0.live.load(Ordering::SeqCst), 1);
        drop(output);
        funding.baseline();
    }
}

/// T-N5 / D-H9: each fictitious malformed SASL or packet message gives the
/// specified refusal, ends the connection and returns no bytes. A second call
/// is Terminal; no reconnect, endpoint/mechanism/token change, task or live
/// owner remains. Diagnostics contain no fictitious secrets or peer text.
#[tokio::test(flavor = "current_thread")]
async fn refuses_invalid_sasl_and_packet_messages_and_ends_the_attempt() {
    let credential = fixture::credential();
    for (case, expected) in [
        (Case::ApRepChanged, Failure::Protection),
        (Case::ApRepNoSequence, Failure::Protection),
        (Case::ApRepWrongEnctype, Failure::Protection),
        (Case::ApRepShortKey, Failure::Protection),
        (Case::ApRepLongKey, Failure::Protection),
        (Case::ApRepTooLong, Failure::Protection),
        (Case::OfferChanged, Failure::Protection),
        (Case::OfferWithoutPrivacy, Failure::Protection),
        (Case::OfferSealed, Failure::Protection),
        (Case::OfferTooLong, Failure::Protection),
        (Case::OfferMaximumTooSmall, Failure::Protection),
        (Case::OfferWrongSubkeyFlag, Failure::Protection),
        (Case::SuccessWithPayload, Failure::Protocol),
        (Case::SuccessWrongStatus, Failure::Protection),
        (Case::SuccessExtraField, Failure::Protocol),
        (Case::RecordUnsealed, Failure::Protection),
        (Case::RecordChanged, Failure::Protection),
        (Case::RecordReplay, Failure::Protection),
        (Case::RecordJump, Failure::Protection),
        (Case::RecordReordered, Failure::Protection),
        (Case::RecordReflected, Failure::Protection),
        (Case::RecordWrongSubkeyFlag, Failure::Protection),
        (Case::RecordTooLong, Failure::Protection),
        (Case::RecordEmpty, Failure::Protocol),
        (Case::HeaderTooLong, Failure::PacketHeaderLimit),
        (Case::BodyTooLong, Failure::PacketBodyLimit),
        (Case::ChecksumChanged, Failure::Checksum),
        (Case::PacketSequenceJump, Failure::Protocol),
        (Case::PacketOffsetChanged, Failure::Protocol),
        (Case::PacketNegativeLength, Failure::Protocol),
        (Case::PacketDuplicateField, Failure::Protocol),
        (Case::PacketPartialChunk, Failure::Protocol),
        (Case::MissingLastPacket, Failure::Eof),
        (Case::ShortData, Failure::Eof),
        (Case::TrailingPlaintext, Failure::TrailingData),
        (Case::TrailingWire, Failure::TrailingData),
        (Case::AccessToken, Failure::AccessToken),
        (Case::UnsupportedChecksum, Failure::Protocol),
        (Case::StrideTooSmall, Failure::Protocol),
        (Case::StrideTooLarge, Failure::Protocol),
        (Case::ChecksumOffsetChanged, Failure::Protocol),
    ] {
        let peer = Peer {
            case,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        let funding = TestFunding::new();
        let control = TestControl::default();
        let permit = funding
            .reserve_connection(
                Claim {
                    kind: ResourceKind::Connection,
                    bytes: CONNECTION_BYTES,
                },
                limits().allowance,
            )
            .unwrap();
        funding.record(Spending::SegmentAdmitted);
        let mut client = Connection::new(
            peer.into_io(),
            &credential,
            &control,
            &funding,
            limits(),
            permit,
            0,
            1537,
        )
        .unwrap();
        let result = client.run(fixture::segment(1537, 13, 1524)).await;
        assert_eq!(result.err(), Some(expected), "{case:?}");
        assert_eq!(client.mechanism.phase(), Phase::Terminal, "{case:?}");
        assert!(client.pending.is_none() && client.initial.is_none() && client.io.is_none());
        assert_eq!(
            client.run(fixture::segment(1537, 13, 1524)).await.err(),
            Some(Failure::Terminal)
        );
        assert_eq!(
            funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
            0
        );
        drop(client);
        funding.baseline();
        let counts = observer.counts();
        assert_eq!(counts.attempts, 1, "{case:?}");
        assert!(counts.read_requests <= 1 && counts.acknowledgements <= 1);
        assert_eq!(counts.live_streams, 0);
        assert_eq!(funding.0.connections.load(Ordering::SeqCst), 1);
        assert_io_spending(&funding, &observer);
        assert_redacted(expected);
    }
}

/// HDFS packets do not echo a block ID. Check the request's captured extended
/// block, and model the server's original block-token association check: the
/// wrong ID receives ERROR_ACCESS_TOKEN, with no data, new token or retry.
#[tokio::test(flavor = "current_thread")]
async fn refuses_block_token_identity_mismatch_without_token_refresh() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let peer = Peer::default();
    let observer = peer.observer.clone();
    let funding = TestFunding::new();
    let mut segment = fixture::segment(1537, 13, 100);
    segment.block.id += 1;
    let result = peer
        .read(
            binding(&config),
            segment,
            &fixture::credential(),
            &TestControl::default(),
            &funding,
            limits(),
        )
        .await;
    assert_eq!(result.err(), Some(Failure::AccessToken));
    let counts = observer.counts();
    assert_eq!(
        (
            counts.attempts,
            counts.read_requests,
            counts.rejected_block_requests,
            counts.acknowledgements,
            counts.live_streams
        ),
        (1, 1, 1, 0, 0)
    );
    assert_eq!(
        funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
        0
    );
    funding.baseline();
}

/// Exact config/SPN, mapped GSS port, field widths and budgets are checked
/// before any connection, including ordinary-port and oversized-token input.
#[tokio::test(flavor = "current_thread")]
async fn refuses_wrong_binding_credentials_and_request_before_connect() {
    let credential = fixture::credential();
    let control = TestControl::default();
    for (client, service, numeric, expected) in [
        (
            "other@PRISENA.TEST",
            "dn/fixture.test@PRISENA.TEST",
            "127.0.0.1:19868",
            Failure::WrongCredential,
        ),
        (
            "reader@PRISENA.TEST",
            "dn/other.test@PRISENA.TEST",
            "127.0.0.1:19868",
            Failure::WrongCredential,
        ),
        (
            "reader@PRISENA.TEST",
            "dn/fixture.test@PRISENA.TEST",
            "127.0.0.1:19866",
            Failure::InvalidBinding,
        ),
        (
            "reader@PRISENA.TEST",
            "dn/fixture.test@PRISENA.TEST",
            "127.0.0.2:19868",
            Failure::InvalidBinding,
        ),
    ] {
        let config = config(client, service);
        let funding = TestFunding::new();
        let result = read_segment(
            DataNodeBinding {
                numeric: numeric.parse().unwrap(),
                ..binding(&config)
            },
            fixture::segment(1537, 0, 1),
            &credential,
            &control,
            &funding,
            limits(),
        )
        .await;
        assert_eq!(result.err(), Some(expected));
        assert_eq!(funding.0.connections.load(Ordering::SeqCst), 0);
        funding.baseline();
    }
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    for bad in [0, 31, 33, 1025] {
        let password = vec![0; bad];
        let mut segment = fixture::segment(1537, 0, 1);
        segment.token.password = &password;
        let funding = TestFunding::new();
        assert_eq!(
            read_segment(
                binding(&config),
                segment,
                &credential,
                &control,
                &funding,
                limits()
            )
            .await
            .err(),
            Some(Failure::InvalidRequest)
        );
        assert_eq!(funding.0.connections.load(Ordering::SeqCst), 0);
        funding.baseline();
    }
}

/// Every checkpoint and every allocation admission can refuse, including after
/// valid partial data. There is no successful delivery/refund and every test
/// stream/permit retires. Exhaustive positions use a short, deterministic peer.
#[tokio::test(flavor = "current_thread")]
async fn refuses_control_and_funding_at_every_progress_boundary() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let credential = fixture::credential();
    let funding = TestFunding::new();
    let control = TestControl::default();
    let segment = fixture::segment(1537, 0, 512);
    let output = Peer {
        io_bytes: 65_536,
        record_bytes: 16 * 1024,
        ..Peer::default()
    }
    .read(
        binding(&config),
        segment,
        &credential,
        &control,
        &funding,
        limits(),
    )
    .await
    .unwrap();
    drop(output);
    let calls = control.calls.load(Ordering::SeqCst);
    let claims = funding.0.claims.load(Ordering::SeqCst);
    funding.baseline();
    for fail_at in 1..=calls {
        let control = TestControl {
            fail_at: AtomicUsize::new(fail_at),
            ..TestControl::default()
        };
        let funding = TestFunding::new();
        let peer = Peer {
            io_bytes: 65_536,
            record_bytes: 16 * 1024,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        let result = peer
            .read(
                binding(&config),
                segment,
                &credential,
                &control,
                &funding,
                limits(),
            )
            .await;
        assert_eq!(
            result.err(),
            Some(Failure::Canceled),
            "checkpoint {fail_at}"
        );
        assert_eq!(
            funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
            0
        );
        assert_eq!(observer.counts().live_streams, 0);
        assert_io_spending(&funding, &observer);
        funding.baseline();
    }
    for fail_at in 1..=claims {
        let funding = TestFunding::new();
        funding.0.fail_claim.store(fail_at, Ordering::SeqCst);
        let peer = Peer {
            io_bytes: 65_536,
            record_bytes: 16 * 1024,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        assert_eq!(
            peer.read(
                binding(&config),
                segment,
                &credential,
                &TestControl::default(),
                &funding,
                limits()
            )
            .await
            .err(),
            Some(Failure::Funding),
            "claim {fail_at}"
        );
        assert_eq!(observer.counts().live_streams, 0);
        assert_io_spending(&funding, &observer);
        assert_eq!(
            funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
            0
        );
        funding.baseline();
    }
}

/// Dropping a waiting public future releases its real test stream and original
/// live permits, preserving admissions and all IO already observed externally.
#[tokio::test(flavor = "current_thread")]
async fn dropped_waiting_future_retires_owners_and_preserves_spending() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let funding = TestFunding::new();
    let control = TestControl::default();
    let credential = fixture::credential();
    let peer = Peer {
        case: Case::StopBeforeReply,
        ..Peer::default()
    };
    let observer = peer.observer.clone();
    let mut future = Box::pin(peer.read(
        binding(&config),
        fixture::segment(1537, 0, 512),
        &credential,
        &control,
        &funding,
        limits(),
    ));
    assert!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    assert_eq!(observer.counts().live_streams, 1);
    drop(future);
    assert_eq!(observer.counts().live_streams, 0);
    funding.baseline();
    assert_io_spending(&funding, &observer);
    assert_eq!(
        funding.sum(|e| u64::from(e == Spending::SegmentAdmitted)),
        1
    );
    assert!(
        funding.sum(|e| if let Spending::StreamSent(n) = e {
            n
        } else {
            0
        }) > 0
    );
    assert_eq!(
        funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
        0
    );
}

/// A disjoint stream share is an actual IO ceiling even on partial SASL input;
/// checksum alignment is reserved before admission and cannot borrow a new share.
#[tokio::test(flavor = "current_thread")]
async fn refuses_exhausted_stream_and_alignment_allowances_without_refund() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let credential = fixture::credential();
    for stream_bytes in [1, 3, 127, 513, 1025] {
        let funding = TestFunding::new();
        let peer = Peer::default();
        let observer = peer.observer.clone();
        let mut limited = limits();
        limited.allowance.max_stream_bytes = stream_bytes;
        let result = peer
            .read(
                binding(&config),
                fixture::segment(1537, 0, 512),
                &credential,
                &TestControl::default(),
                &funding,
                limited,
            )
            .await;
        assert_eq!(result.err(), Some(Failure::StreamLimit));
        let counts = observer.counts();
        assert_eq!((counts.sent + counts.received) as u64, stream_bytes);
        assert_eq!(
            (
                counts.attempts,
                counts.live_streams,
                counts.acknowledgements
            ),
            (1, 0, 0)
        );
        assert_io_spending(&funding, &observer);
        funding.baseline();
    }
    let funding = TestFunding::new();
    let peer = Peer::default();
    let observer = peer.observer.clone();
    let mut limited = limits();
    limited.allowance.max_data_bytes = 1536; // one byte below the clipped upper bound
    let result = peer
        .read(
            binding(&config),
            fixture::segment(1537, 0, 512),
            &credential,
            &TestControl::default(),
            &funding,
            limited,
        )
        .await;
    assert_eq!(result.err(), Some(Failure::DataLimit));
    assert_eq!(observer.counts().attempts, 0);
    assert_eq!(funding.0.connections.load(Ordering::SeqCst), 0);
    funding.baseline();
}

/// Original revocation/expiry/clock/deadline/cancellation ends a pending read,
/// including its level-triggered wake. No partial result is delivered.
#[tokio::test(flavor = "current_thread")]
async fn refuses_authority_changes_while_waiting_for_the_peer() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let credential = fixture::credential();
    for reason in [
        Failure::Canceled,
        Failure::Revoked,
        Failure::Expired,
        Failure::Clock,
        Failure::Deadline,
    ] {
        let control = TestControl {
            reason,
            ..TestControl::default()
        };
        let funding = TestFunding::new();
        let peer = Peer {
            case: Case::StopBeforeReply,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        let mut future = Box::pin(peer.read(
            binding(&config),
            fixture::segment(1537, 0, 512),
            &credential,
            &control,
            &funding,
            limits(),
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(future.as_mut().poll(&mut cx).is_pending());
        control.fail_at.store(0, Ordering::SeqCst);
        let Poll::Ready(result) = future.as_mut().poll(&mut cx) else {
            panic!("authority change must wake the original attempt");
        };
        assert_eq!(result.err(), Some(reason));
        drop(future);
        assert_eq!(observer.counts().live_streams, 0);
        assert_io_spending(&funding, &observer);
        funding.baseline();
    }
}

/// DN uses the shared state machine: wrong-phase calls and time outside the
/// credential lifetime refuse, terminate and never produce application bytes.
#[test]
fn refuses_wrong_phase_and_invalid_time_on_the_shared_mechanism() {
    for now in [fixture::NOW - 1, fixture::END] {
        let (mut mechanism, _) = Mechanism::start_pre_authorized(
            &fixture::credential(),
            CheckedTime::new(fixture::NOW, fixture::MICROSECONDS).unwrap(),
        )
        .unwrap();
        assert!(mechanism.receive_ap_rep(&[0], now).is_err());
        assert_eq!(mechanism.phase(), Phase::Terminal);
        assert!(
            mechanism
                .seal_application(b"fictitious", fixture::NOW)
                .is_err()
        );
    }
    let (mut mechanism, _) = Mechanism::start_pre_authorized(
        &fixture::credential(),
        CheckedTime::new(fixture::NOW, fixture::MICROSECONDS).unwrap(),
    )
    .unwrap();
    assert!(mechanism.open_application(&[0; 72], fixture::NOW).is_err());
    assert_eq!(mechanism.phase(), Phase::Terminal);
}

#[path = "fixture.rs"]
mod acceptance_fixture;
