//! HD-11 review regressions. All peers and credentials are fictitious; no
//! socket, task, fixture, ambient credential or external host is used.
use super::*;
use std::collections::VecDeque;

struct ClockControl {
    times: Mutex<VecDeque<CheckedTime>>,
    fallback: CheckedTime,
}
impl ClockControl {
    fn scripted(times: impl IntoIterator<Item = CheckedTime>) -> Self {
        Self {
            times: Mutex::new(times.into_iter().collect()),
            fallback: time(fixture::NOW, fixture::MICROSECONDS),
        }
    }
}
impl Control for ClockControl {
    fn checkpoint(&self) -> Result<CheckedTime> {
        Ok(self
            .times
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(self.fallback))
    }
    async fn changed(&self) {
        std::future::pending::<()>().await;
    }
}
fn time(seconds: i64, micros: u32) -> CheckedTime {
    CheckedTime::new(seconds, micros).unwrap()
}
fn no_delivery(funding: &TestFunding, observer: &fixture::Observer) {
    assert_eq!(
        funding.sum(|e| if let Spending::Delivered(n) = e { n } else { 0 }),
        0
    );
    assert_eq!(observer.counts().live_streams, 0);
    assert_io_spending(funding, observer);
    funding.baseline();
}

/// P2-1: Ok-valued clocks exercise DN's own fractional rollback and exact
/// endtime comparisons during negotiation, rather than injected Control errors.
#[tokio::test(flavor = "current_thread")]
async fn refuses_leaf_clock_regression_and_credential_expiry() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    for (changed, expected) in [
        (
            time(fixture::NOW, fixture::MICROSECONDS - 1),
            Failure::Clock,
        ),
        (time(fixture::END, 0), Failure::Expired),
    ] {
        let initial = time(fixture::NOW, fixture::MICROSECONDS);
        let control = ClockControl::scripted([initial, initial, initial, initial, changed]);
        let funding = TestFunding::new();
        let peer = Peer::default();
        let observer = peer.observer.clone();
        assert_eq!(
            peer.read(
                binding(&config),
                fixture::segment(1537, 0, 512),
                &fixture::credential(),
                &control,
                &funding,
                limits()
            )
            .await
            .err(),
            Some(expected)
        );
        no_delivery(&funding, &observer);
    }
}

/// P2-1/P3-4: native and mock entry points both refuse invalid time/deadline
/// before connection funding, with no mock stream, admission or data returned.
#[tokio::test(flavor = "current_thread")]
async fn refuses_expired_credentials_and_deadlines_before_connection_admission() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    for (now, expired_deadline, expected) in [
        (fixture::NOW - 1, false, Failure::Expired),
        (fixture::END, false, Failure::Expired),
        (fixture::NOW, true, Failure::Deadline),
    ] {
        for memory in [false, true] {
            let control = ClockControl {
                fallback: time(now, fixture::MICROSECONDS),
                ..ClockControl::scripted([])
            };
            let funding = TestFunding::new();
            let peer = Peer::default();
            let observer = peer.observer.clone();
            let mut limited = limits();
            if expired_deadline {
                limited.deadline = Instant::now() - Duration::from_secs(1);
            }
            let result = if memory {
                peer.read(
                    binding(&config),
                    fixture::segment(1537, 0, 512),
                    &fixture::credential(),
                    &control,
                    &funding,
                    limited,
                )
                .await
            } else {
                read_segment(
                    binding(&config),
                    fixture::segment(1537, 0, 512),
                    &fixture::credential(),
                    &control,
                    &funding,
                    limited,
                )
                .await
            };
            assert_eq!(result.err(), Some(expected));
            assert_eq!(
                funding.0.connections.load(Ordering::SeqCst),
                0,
                "memory={memory}"
            );
            assert!(funding.0.events.lock().unwrap().is_empty());
            assert_eq!(observer.counts().attempts, 0);
            no_delivery(&funding, &observer);
        }
    }
}

/// P2-1: DN's checkpoint independently refuses exactly at its absolute deadline.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn refuses_leaf_monotonic_deadline_at_the_boundary() {
    let control = TestControl::default();
    let mut last = wall_tick(control.checkpoint().unwrap());
    let deadline = monotonic_now();
    assert_eq!(
        checkpoint(&control, &mut last, fixture::END, deadline).err(),
        Some(Failure::Deadline)
    );
}

/// P3-7: a benign level-triggered wake while closing writes must recheck live
/// authority and continue to the same socket's EOF, rather than report Terminal.
#[tokio::test(flavor = "current_thread")]
async fn finishes_after_a_benign_control_wake() {
    struct BenignWake;
    impl Control for BenignWake {
        fn checkpoint(&self) -> Result<CheckedTime> {
            Ok(time(fixture::NOW, fixture::MICROSECONDS))
        }
        async fn changed(&self) {
            std::future::ready(()).await;
        }
    }
    struct CloseIo;
    impl Io for CloseIo {
        async fn ready(&self, _: bool) -> io::Result<()> {
            Ok(())
        }
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            unreachable!()
        }
        async fn shutdown_write(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    // Test a one-shot notification independently of the peer; no packet or
    // authentication code is needed to reproduce this closing-state defect.
    struct OnceWake(AtomicUsize);
    impl Control for OnceWake {
        fn checkpoint(&self) -> Result<CheckedTime> {
            BenignWake.checkpoint()
        }
        async fn changed(&self) {
            if self.0.fetch_add(1, Ordering::SeqCst) != 0 {
                std::future::pending::<()>().await;
            }
        }
    }
    let funding = TestFunding::new();
    let control = OnceWake(AtomicUsize::new(0));
    let permit = funding
        .reserve_connection(
            Claim {
                kind: ResourceKind::Connection,
                bytes: CONNECTION_BYTES,
            },
            limits().allowance,
        )
        .unwrap();
    let mut connection = Connection::new(
        CloseIo,
        &fixture::credential(),
        &control,
        &funding,
        limits(),
        permit,
        0,
        1537,
    )
    .unwrap();
    assert_eq!(connection.finish().await, Ok(()));
    assert_eq!(connection.progress.completed_acknowledgements, 0);
    assert_eq!(connection.progress.observed_eofs, 1);
    drop(connection);
    funding.baseline();
}

/// P3-8: opaque explanatory text cannot turn terminal access-token refusal
/// into a different failure class; envelope/field-set preflight still applies.
#[test]
fn preserves_access_token_classification_with_private_error_text() {
    for message in [vec![0xff], vec![b'x'; 4097]] {
        let mut response = Builder::new();
        response.uint(1, 5).unwrap();
        response.bytes(5, &message).unwrap();
        assert_eq!(
            Packets::response(&response.finish(), fixture::segment(1537, 0, 512)).err(),
            Some(Failure::AccessToken)
        );
    }
}

/// P3-4: the shared admission retains a shorter original deadline, clamps a
/// longer one once, and commits segment/data admissions in the native order.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn shares_deadline_clamping_and_admission_order() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    for (caller_seconds, expected_seconds) in [(3, 3), (30, 15)] {
        let funding = TestFunding::new();
        let control = TestControl::default();
        let started = monotonic_now();
        let limited = Limits {
            deadline: started + Duration::from_secs(caller_seconds),
            ..limits()
        };
        let admission = admit(
            binding(&config),
            fixture::segment(1537, 0, 512),
            &fixture::credential(),
            &control,
            &funding,
            limited,
        )
        .unwrap();
        assert_eq!(
            admission.limits.deadline,
            started + Duration::from_secs(expected_seconds)
        );
        assert_eq!(
            *funding.0.events.lock().unwrap(),
            [Spending::SegmentAdmitted, Spending::DataAdmitted(1537)]
        );
        drop(admission);
        funding.baseline();
    }
}

/// P2-1/P3-4: a silent in-memory peer reaches DN's actual sleep_until branch
/// at the 15s segment clamp, despite the caller's 30s range deadline. Virtual
/// time and explicit polling keep the outcome deterministic without a real wait.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn refuses_silent_peer_at_the_segment_deadline() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let control = TestControl::default();
    let credential = fixture::credential();
    let funding = TestFunding::new();
    let peer = Peer {
        case: Case::StopBeforeReply,
        ..Peer::default()
    };
    let observer = peer.observer.clone();
    let limited = Limits {
        deadline: monotonic_now() + Duration::from_secs(30),
        ..limits()
    };
    let mut future = Box::pin(peer.read(
        binding(&config),
        fixture::segment(1537, 0, 512),
        &credential,
        &control,
        &funding,
        limited,
    ));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut cx).is_pending());
    tokio::time::advance(Duration::from_secs(14)).await;
    assert!(future.as_mut().poll(&mut cx).is_pending());
    tokio::time::advance(Duration::from_secs(1)).await;
    let Poll::Ready(result) = future.as_mut().poll(&mut cx) else {
        panic!("DN segment deadline must wake the original attempt");
    };
    assert_eq!(result.err(), Some(Failure::Deadline));
    drop(future);
    no_delivery(&funding, &observer);
}

/// P3-5: many legitimate one-byte protected records must stop exactly at the
/// per-segment ceiling, before reading/reserving the next record. Each decoded
/// record uses NN's 64KiB quote and keeps its original purpose and owner.
#[tokio::test(flavor = "current_thread")]
async fn refuses_private_record_work_beyond_the_segment_ceiling() {
    let funding = TestFunding::new();
    let control = TestControl::default();
    let credential = fixture::credential();
    let peer = Peer {
        block_length: MAX_PRIVATE_RECORDS as usize,
        record_bytes: 1,
        io_bytes: 65_536,
        ..Peer::default()
    };
    let observer = peer.observer.clone();
    let permit = funding
        .reserve_connection(
            Claim {
                kind: ResourceKind::Connection,
                bytes: CONNECTION_BYTES,
            },
            limits().allowance,
        )
        .unwrap();
    let mut client = Connection::new(
        peer.into_io(),
        &credential,
        &control,
        &funding,
        limits(),
        permit,
        0,
        MAX_PRIVATE_RECORDS,
    )
    .unwrap();
    let result = client
        .run(fixture::segment(
            MAX_PRIVATE_RECORDS as usize,
            0,
            MAX_PRIVATE_RECORDS,
        ))
        .await;
    assert_eq!(result.err(), Some(Failure::PrivateRecordLimit));
    assert_eq!(
        client.progress.received_private_records,
        MAX_PRIVATE_RECORDS
    );
    assert_eq!(client.mechanism.phase(), Phase::Terminal);
    assert_eq!(
        client
            .run(fixture::segment(
                MAX_PRIVATE_RECORDS as usize,
                0,
                MAX_PRIVATE_RECORDS
            ))
            .await
            .err(),
        Some(Failure::Terminal)
    );
    let claims = funding.0.reservations.lock().unwrap();
    let decoded = claims
        .iter()
        .filter(|c| c.kind == ResourceKind::DecodedRecord)
        .collect::<Vec<_>>();
    assert_eq!(decoded.len(), MAX_PRIVATE_RECORDS as usize);
    assert!(decoded.iter().all(|c| c.bytes == 64 * 1024));
    drop(claims);
    assert_wire_excludes_secrets(&observer);
    drop(client);
    no_delivery(&funding, &observer);
}

/// P3-2: coherent PLEN/checksum counts isolate the nonfinal partial-chunk
/// rule. The same 700-byte payload is valid only when it ends at the block tail.
#[test]
fn refuses_partial_checksum_chunks_before_the_block_tail() {
    let mut header = Builder::new();
    header.fixed64(1, 0);
    header.fixed64(2, 0);
    header.uint(3, 0).unwrap();
    header.fixed32(4, 700);
    let bytes = header.finish();
    // Fields are private to packet.rs; construct the same state from an ordinary
    // response rather than inventing a parser test hook.
    let mut checksum = Builder::new();
    checksum.uint(1, 2).unwrap();
    checksum.uint(2, 512).unwrap();
    let mut info = Builder::new();
    info.bytes(1, &checksum.finish()).unwrap();
    info.uint(2, 0).unwrap();
    let mut response = Builder::new();
    response.uint(1, 0).unwrap();
    response.bytes(4, &info.finish()).unwrap();
    let response = response.finish();
    let packets = Packets::response(&response, fixture::segment(4096, 0, 1024)).unwrap();
    assert_eq!(
        packets.header(&bytes, 4 + 8 + 700, 4096).err(),
        Some(Failure::Protocol)
    );
    let tail = Packets::response(&response, fixture::segment(700, 0, 700)).unwrap();
    assert_eq!(tail.header(&bytes, 4 + 8 + 700, 700).unwrap().data_len, 700);
}

/// P3-2: WouldBlock and Interrupted are retried only as readiness/syscall
/// continuations on the original stream; they cannot create another request.
#[tokio::test(flavor = "current_thread")]
async fn continues_partial_io_after_transient_syscall_results() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let funding = TestFunding::new();
    let peer = Peer {
        transient_io: true,
        ..Peer::default()
    };
    let observer = peer.observer.clone();
    let output = peer
        .read(
            binding(&config),
            fixture::segment(1537, 0, 512),
            &fixture::credential(),
            &TestControl::default(),
            &funding,
            limits(),
        )
        .await
        .unwrap();
    assert_eq!(output.as_bytes(), fixture::oracle(0, 512));
    let counts = observer.counts();
    assert_eq!(
        (
            counts.would_block,
            counts.interrupted,
            counts.attempts,
            counts.read_requests,
            counts.acknowledgements
        ),
        (2, 2, 1, 1, 1)
    );
    assert_wire_excludes_secrets(&observer);
    assert_io_spending(&funding, &observer);
    drop(output);
    funding.baseline();
}

/// P3-2: token/field/range/budget shapes are all rejected before a socket or
/// mock stream, so malformed native requests cannot consume a new attempt.
#[tokio::test(flavor = "current_thread")]
async fn refuses_unadmitted_field_shapes_ranges_and_budgets() {
    let config = config("reader@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
    let credential = fixture::credential();
    let control = TestControl::default();
    let long_identifier = vec![1; 4097];
    let long_pool = "p".repeat(4097);
    let long_service = "s".repeat(1025);
    for case in 0..17 {
        let mut segment = fixture::segment(1537, 0, 512);
        let mut limited = limits();
        let expected = match case {
            0 => {
                segment.token.identifier = &long_identifier;
                Failure::InvalidRequest
            }
            1 => {
                segment.token.identifier = &[];
                Failure::InvalidRequest
            }
            2 => {
                segment.block.pool = "";
                Failure::InvalidRequest
            }
            3 => {
                segment.block.pool = &long_pool;
                Failure::InvalidRequest
            }
            4 => {
                segment.block.pool = "fictitious\n";
                Failure::InvalidRequest
            }
            5 => {
                segment.token.service = &long_service;
                Failure::InvalidRequest
            }
            6 => {
                segment.token.service = "fictitious\n";
                Failure::InvalidRequest
            }
            7 => {
                segment.token.kind = "fictitious-other-kind";
                Failure::InvalidRequest
            }
            8 => {
                segment.length = 0;
                Failure::InvalidRequest
            }
            9 => {
                segment.offset = 1537;
                Failure::InvalidRequest
            }
            10 => {
                segment.offset = u64::MAX;
                Failure::InvalidRequest
            }
            11 => {
                segment.block.id = 0;
                Failure::InvalidRequest
            }
            12 => {
                segment.block.generation = 0;
                Failure::InvalidRequest
            }
            13 => {
                segment.block.length = i64::MAX as u64 + 1;
                Failure::InvalidRequest
            }
            14 => {
                segment.length = MAX_RANGE_BYTES as u64 + 1;
                Failure::InvalidRequest
            }
            15 => {
                limited.allowance.max_stream_bytes = 0;
                Failure::StreamLimit
            }
            16 => {
                limited.allowance.max_stream_bytes = 3 * 1024 * 1024 * 1024 + 1;
                Failure::StreamLimit
            }
            _ => unreachable!(),
        };
        let funding = TestFunding::new();
        let peer = Peer::default();
        let observer = peer.observer.clone();
        assert_eq!(
            peer.read(
                binding(&config),
                segment,
                &credential,
                &control,
                &funding,
                limited
            )
            .await
            .err(),
            Some(expected),
            "shape case {case}"
        );
        assert_eq!(funding.0.connections.load(Ordering::SeqCst), 0);
        assert_eq!(observer.counts().attempts, 0);
        no_delivery(&funding, &observer);
    }
}

/// P3-9: ACK/EOF facts change only at their actual protocol boundaries, even
/// when a later tail check fails. A valid proof mirrors both observations and
/// the live AuthConf phase; fields do not substitute for these independent facts.
#[tokio::test(flavor = "current_thread")]
async fn observes_acknowledgement_and_eof_before_issuing_proof() {
    for case in [
        Case::Normal,
        Case::ChecksumChanged,
        Case::TrailingPlaintext,
        Case::TrailingWire,
    ] {
        let funding = TestFunding::new();
        let control = TestControl::default();
        let credential = fixture::credential();
        let peer = Peer {
            case,
            ..Peer::default()
        };
        let observer = peer.observer.clone();
        let permit = funding
            .reserve_connection(
                Claim {
                    kind: ResourceKind::Connection,
                    bytes: CONNECTION_BYTES,
                },
                limits().allowance,
            )
            .unwrap();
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
        assert_eq!(client.progress.completed_acknowledgements, 0);
        assert_eq!(client.progress.observed_eofs, 0);
        let result = client.run(fixture::segment(1537, 13, 1524)).await;
        let counts = observer.counts();
        assert_eq!(
            client.progress.completed_acknowledgements,
            counts.acknowledgements as u32
        );
        assert_eq!(client.progress.observed_eofs, counts.eof as u32);
        if case == Case::Normal {
            let output = result.unwrap();
            let proof = output.proof();
            assert!(proof.auth_conf);
            assert_eq!(proof.acknowledged, counts.acknowledgements == 1);
            assert_eq!(proof.eof, counts.eof == 1);
            assert_eq!(proof.progress.completed_acknowledgements, 1);
            assert_eq!(proof.progress.observed_eofs, 1);
        } else {
            assert_eq!(
                result.err(),
                Some(if case == Case::ChecksumChanged {
                    Failure::Checksum
                } else {
                    Failure::TrailingData
                })
            );
        }
        drop(client);
        assert_io_spending(&funding, &observer);
        funding.baseline();
    }
}
