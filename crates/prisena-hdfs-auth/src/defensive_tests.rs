//! T-N2 / B-HD4: defensive AS/TGS and strict-keytab checks of Prisena's native
//! adapter, with a fictitious in-process KDC. No network, files, real identities,
//! credentials or runtime tasks are used. Pending futures are polled explicitly;
//! no sleep, timer race or change to the production random source is needed.
//!
//! Host TCP-prefix validation, endpoint failover, Binding pause/budget policy and
//! actual socket/task retirement belong to HD-1/T-N3, outside this leaf's IO API.
//! These counters prove test-permit/reply/exchange-owner retirement only.
//!
//! Coordinator-only T-N4 cases on the HD-8 fixture: integrity-only NN, wrong SPN,
//! a principal without enctype20 (PREAUTH_REQUIRED with empty ETYPE-INFO2), and a
//! rotated current kvno with an old keytab. Each explicit Check must refuse with
//! the appropriate Host class and bounded KDC log count. Never save key material
//! in the evidence. The empty-INFO2 reply is also constructed locally below.

mod peer;

use super::*;
use krb5::checked::CheckedError;
use krb5::host::{FailureCheckpoint, HostResult, KdcPhase, WORKING_RESERVATION_BYTES};
use peer::{Mutation, Step, TestIo};
use prisena_hdfs_contract::{DataNodeMappingInput, EndpointInput, ServiceBindingInput};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct TestFunding {
    bytes: Arc<AtomicUsize>,
    permits: Arc<AtomicUsize>,
}
struct TestPermit {
    bytes: usize,
    live_bytes: Arc<AtomicUsize>,
    live_permits: Arc<AtomicUsize>,
}
impl Drop for TestPermit {
    fn drop(&mut self) {
        self.live_bytes.fetch_sub(self.bytes, Ordering::SeqCst);
        self.live_permits.fetch_sub(1, Ordering::SeqCst);
    }
}
impl HostFunding for TestFunding {
    type Permit = TestPermit;
    fn reserve(&self, _: AllocationKind, bytes: usize) -> HostResult<Self::Permit> {
        self.bytes.fetch_add(bytes, Ordering::SeqCst);
        self.permits.fetch_add(1, Ordering::SeqCst);
        Ok(TestPermit {
            bytes,
            live_bytes: Arc::clone(&self.bytes),
            live_permits: Arc::clone(&self.permits),
        })
    }
}
impl TestFunding {
    fn assert_live(&self, bytes: usize, permits: usize) {
        assert_eq!(self.bytes.load(Ordering::SeqCst), bytes);
        assert_eq!(self.permits.load(Ordering::SeqCst), permits);
    }
}

fn config(instance: &str) -> HdfsConnectionConfigV1 {
    let endpoint = EndpointInput {
        host: "127.0.0.1",
        port: 18020,
    };
    HdfsConnectionConfigV1::new(
        "PRISENA.TEST",
        "reader@PRISENA.TEST",
        &[EndpointInput {
            host: "127.0.0.1",
            port: 18088,
        }],
        ServiceBindingInput {
            endpoint,
            principal: instance,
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
            principal: "dn/fixture.test@PRISENA.TEST",
        }],
    )
    .unwrap()
}

// Hand-encoded fixed timestamp avoids reading a clock while making a keytab.
fn keytab_entry(client: &str, realm: &str, version: u32, enctype: u16, key: &[u8]) -> Vec<u8> {
    let mut entry = 1u16.to_be_bytes().to_vec();
    for text in [realm, client] {
        entry.extend_from_slice(&u16::try_from(text.len()).unwrap().to_be_bytes());
        entry.extend_from_slice(text.as_bytes());
    }
    entry.extend_from_slice(&1u32.to_be_bytes());
    entry.extend_from_slice(&u32::try_from(peer::NOW).unwrap().to_be_bytes());
    entry.push(version.to_be_bytes()[3]);
    entry.extend_from_slice(&enctype.to_be_bytes());
    entry.extend_from_slice(&u16::try_from(key.len()).unwrap().to_be_bytes());
    entry.extend_from_slice(key);
    entry.extend_from_slice(&version.to_be_bytes());
    let mut record = i32::try_from(entry.len()).unwrap().to_be_bytes().to_vec();
    record.extend(entry);
    record
}

fn raw_keytab(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![5, 2];
    bytes.extend(entries.concat());
    bytes
}

fn valid_keytab() -> Vec<u8> {
    raw_keytab(&[keytab_entry(
        "reader",
        "PRISENA.TEST",
        1,
        20,
        &peer::LONG_TERM_KEY,
    )])
}

fn limits() -> AcquisitionLimits {
    AcquisitionLimits {
        // Only a test watchdog, not a newly selected application limit.
        deadline: Instant::now() + Duration::from_secs(3600),
        max_exchanges: krb5::host::MAX_EXCHANGES,
        max_logical_bytes: 16 * 1024 * 1024,
        lifetime: Duration::from_secs(3600),
    }
}

fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

fn complete<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let Poll::Ready(output) = poll(future.as_mut()) else {
        panic!("in-process peer unexpectedly retained a pending exchange");
    };
    output
}

fn assert_redacted(diagnostic: &str) {
    assert!(!diagnostic.contains(peer::PRIVATE_PEER_TEXT));
    for secret in [
        &peer::LONG_TERM_KEY[..],
        &peer::TGT_KEY,
        &peer::SERVICE_KEY,
        &peer::OTHER_KEY,
        &peer::TICKET_CIPHER,
        &valid_keytab(),
    ] {
        let hex: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        assert!(!diagnostic.to_ascii_lowercase().contains(&hex));
        assert!(!diagnostic.contains(&format!("{secret:?}")));
    }
}

fn assert_refused_script(
    steps: Vec<Step>,
    expected: HostFailure,
    exchanges: usize,
    checkpoint: FailureCheckpoint,
    checked: Option<CheckedError>,
    phase: KdcPhase,
) {
    assert_refused_script_with_rejected_reply(
        steps, expected, exchanges, checkpoint, checked, phase, 0,
    );
}

fn assert_refused_script_with_rejected_reply(
    steps: Vec<Step>,
    expected: HostFailure,
    exchanges: usize,
    checkpoint: FailureCheckpoint,
    checked: Option<CheckedError>,
    phase: KdcPhase,
    rejected_reply_bytes: usize,
) {
    let config = config("nn/fixture.test@PRISENA.TEST");
    let raw = valid_keytab();
    let funding = TestFunding::default();
    let io = TestIo::new(steps);
    let guarded_io = AcquisitionIo::new(&io);
    let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
    let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
    let error = complete(owner.run()).err();
    assert_eq!(error, Some(AuthFailure::Provider(expected)));
    let progress = owner.progress();
    let diagnostic = owner.provider.failure_diagnostic().unwrap();
    assert_eq!(diagnostic.failure, expected);
    assert_eq!(diagnostic.checkpoint, checkpoint);
    assert_eq!(diagnostic.checked, checked);
    assert_eq!(diagnostic.phase, phase);
    io.assert_idle();
    funding.assert_live(PREPARATION_RESERVATION_BYTES + WORKING_RESERVATION_BYTES, 2);
    assert_redacted(&format!(
        "{error:?} {} {diagnostic:?} {progress:?}",
        error.unwrap()
    ));
    assert_eq!(
        complete(owner.run()).err(),
        Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
    );
    assert_eq!(owner.progress(), progress);
    assert_eq!(owner.provider.failure_diagnostic(), Some(diagnostic));
    drop(owner);
    funding.assert_live(PREPARATION_RESERVATION_BYTES, 1);
    assert_eq!(
        prepared.begin(&guarded_io, &funding, limits()).err(),
        Some(AuthFailure::AlreadyStarted)
    );
    drop(prepared);
    funding.assert_live(0, 0);
    io.assert_idle();
    assert_eq!(io.calls.load(Ordering::SeqCst), exchanges);
    assert_eq!(progress.exchanges, exchanges);
    assert_eq!(
        progress.request_bytes,
        u64::try_from(io.request_bytes.load(Ordering::SeqCst)).unwrap()
    );
    assert_eq!(
        progress.reply_bytes + u64::try_from(rejected_reply_bytes).unwrap(),
        u64::try_from(io.reply_bytes.load(Ordering::SeqCst)).unwrap()
    );
}

// A complete AS/TGS positive control qualifies the local peer before its reply
// fields are varied. The requested nonce and all enctypes are checked by peer.
fn assert_peer_baseline(preauthenticate: bool) {
    let config = config("nn/fixture.test@PRISENA.TEST");
    let raw = valid_keytab();
    let mut steps = Vec::new();
    if preauthenticate {
        steps.push(Step::Bytes(peer::krb_error(25, Some(&[20]))));
    }
    steps.extend([Step::Reply(Mutation::None), Step::Reply(Mutation::None)]);
    let expected_exchanges = if preauthenticate { 3 } else { 2 };
    let io = TestIo::new(steps);
    let funding = TestFunding::default();
    let guarded_io = AcquisitionIo::new(&io);
    let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
    assert!(prepared.selected_key.bytes == peer::LONG_TERM_KEY);
    let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
    let result = complete(owner.run());
    assert!(
        result.is_ok(),
        "in-process positive control was refused: {:?} {:?}",
        owner.provider.failure_diagnostic(),
        owner.progress()
    );
    let services = result.unwrap();
    assert_eq!(services.len(), 1);
    assert_eq!(services.progress().exchanges, expected_exchanges);
    assert_eq!(services.key_confirmation().current_kvno, 1);
    for facts in [services.tgt_facts(), services.facts(0).unwrap()] {
        assert_eq!(facts.session_key_enctype, 20);
        assert_eq!(facts.ticket_enctype, 20);
        assert_eq!(facts.session_key_bytes, 32);
        assert_eq!(facts.endtime, peer::NOW + 3600);
    }
    let credential = services.credential(0).unwrap();
    assert!(credential.client().components == ["reader"]);
    assert!(credential.service().components == ["nn", "fixture.test"]);
    assert_eq!(
        complete(owner.run()).err(),
        Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
    );
    drop(owner);
    drop(prepared);
    assert!(funding.bytes.load(Ordering::SeqCst) > 0);
    drop(services);
    funding.assert_live(0, 0);
    io.assert_idle();
    assert_eq!(io.calls.load(Ordering::SeqCst), expected_exchanges);
}

/// ADR-0224 exact result admission and ADR-0225 all-role enctype20: the
/// adapter refuses each independently changed AS/TGS reply without service output.
#[test]
fn refuses_invalid_as_and_tgs_replies() {
    assert_peer_baseline(false);
    assert_peer_baseline(true);
    for tgs in [false, true] {
        let processing = if tgs {
            FailureCheckpoint::TgsProcessing
        } else {
            FailureCheckpoint::AsProcessing
        };
        let returned = if tgs {
            FailureCheckpoint::ReturnedService
        } else {
            FailureCheckpoint::ReturnedTgt
        };
        let cases = [
            (
                Mutation::WrongPhase,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Encoding),
            ),
            (
                Mutation::Client,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::ClientRealm,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::MissingClient,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Encoding),
            ),
            (
                Mutation::TicketService,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::TicketRealm,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::MissingService,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Encoding),
            ),
            (
                Mutation::Referral,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::TicketEnctype(17),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::TicketEnctype(18),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::TicketEnctype(19),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::ReplyEnctype(17),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::ReplyEnctype(18),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::ReplyEnctype(19),
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::SessionEnctype(17),
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::SessionEnctype(18),
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::SessionEnctype(19),
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::ShortSessionKey,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Algorithm),
            ),
            (
                Mutation::InnerService,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (
                Mutation::InnerRealm,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Identity),
            ),
            (Mutation::Nonce, processing, None),
            (Mutation::ChangedCipher, processing, None),
            (Mutation::WrongKeyVersion, processing, None),
            (Mutation::Expired, returned, None),
            (Mutation::FutureStart, returned, None),
            (
                Mutation::Flags,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Flags),
            ),
            (
                Mutation::RenewTill,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Flags),
            ),
            (
                Mutation::Renewable,
                FailureCheckpoint::DecryptedReplyPreflight,
                Some(CheckedError::Flags),
            ),
        ];
        for (mutation, checkpoint, checked) in cases {
            let mut steps = Vec::new();
            if tgs {
                steps.push(Step::Reply(Mutation::None));
            }
            steps.push(Step::Reply(mutation));
            assert_refused_script(
                steps,
                HostFailure::Protocol,
                if tgs { 2 } else { 1 },
                checkpoint,
                checked,
                if tgs { KdcPhase::Tgs } else { KdcPhase::As },
            );
        }
    }
}

/// ADR-0224 refusal and ADR-0245 D-H7: a complete KRB-ERROR ends acquisition;
/// it cannot trigger another exchange. These are the leaf's fixed Protocol
/// class; Host AuthPaused/environment/policy classification is a separate gate.
#[test]
fn refuses_krb_errors_without_another_exchange() {
    for code in [6, 18, 23, 14, 37, 52] {
        assert_refused_script(
            vec![Step::Bytes(peer::krb_error(code, None))],
            HostFailure::Protocol,
            1,
            FailureCheckpoint::AsProcessing,
            None,
            KdcPhase::As,
        );
    }
    // A peer-provided enctype number24 in METHOD-DATA is not error-code24.
    assert_refused_script(
        vec![Step::Bytes(peer::krb_error(14, Some(&[24])))],
        HostFailure::Protocol,
        1,
        FailureCheckpoint::AsProcessing,
        None,
        KdcPhase::As,
    );
}

/// ADR-0245 D-H7 and ADR-0225 terminal refusal: even the first PREAUTH_FAILED
/// must end this attempt instead of resending without informational PA-DATA.
#[test]
fn refuses_initial_preauth_failed_without_another_exchange() {
    for reply in [peer::krb_error(24, None), peer::krb_error(24, Some(&[20]))] {
        let rejected_bytes = reply.len();
        assert_refused_script_with_rejected_reply(
            vec![Step::Bytes(reply)],
            HostFailure::Protocol,
            1,
            FailureCheckpoint::ExternalIo,
            None,
            KdcPhase::As,
            rejected_bytes,
        );
    }
}

/// ADR-0224 no repeated acquisition: short-form DER terminal errors are refused
/// in either AS or TGS, without issuing a service set or a second failed leg.
#[test]
fn refuses_short_preauth_failed_replies_in_as_and_tgs() {
    for tgs in [false, true] {
        let reply = peer::minimal_preauth_failed(tgs);
        assert!(reply[1] < 128);
        let rejected_bytes = reply.len();
        let mut steps = Vec::new();
        if tgs {
            steps.push(Step::Reply(Mutation::None));
        }
        steps.push(Step::Bytes(reply));
        assert_refused_script_with_rejected_reply(
            steps,
            HostFailure::Protocol,
            if tgs { 2 } else { 1 },
            if tgs {
                FailureCheckpoint::TgsProcessing
            } else {
                FailureCheckpoint::ExternalIo
            },
            None,
            if tgs { KdcPhase::Tgs } else { KdcPhase::As },
            if tgs { 0 } else { rejected_bytes },
        );
    }
}

/// ADR-0224 bounded refusal: incomplete, noncanonical and duplicate-field
/// code24 messages reach a fixed refusal without confusing the IO guard.
#[test]
fn refuses_noncanonical_preauth_failed_replies_without_retry() {
    let minimal = peer::minimal_preauth_failed(false);
    let mut trailing = minimal.clone();
    trailing.push(0);
    let mut noncanonical = vec![0x7e, 0x81];
    noncanonical.extend_from_slice(&minimal[1..]);
    let duplicate = peer::tlv(
        0x7e,
        &peer::seq(&[peer::field(6, peer::int(24)), peer::field(6, peer::int(24))]),
    );
    for reply in [
        minimal[..minimal.len() - 1].to_vec(),
        trailing,
        noncanonical,
        duplicate,
        vec![0x7e, 0x80, 0x30, 0, 0, 0],
        vec![0x7e, 0x89, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    ] {
        assert_refused_script(
            vec![Step::Bytes(reply)],
            HostFailure::Protocol,
            1,
            FailureCheckpoint::OuterReplyPreflight,
            Some(CheckedError::Encoding),
            KdcPhase::As,
        );
    }
}

/// ADR-0224 no restarted preauth: one normal challenge is allowed, but a
/// repeated PREAUTH_REQUIRED after the timestamp cannot start a third exchange.
#[test]
fn refuses_repeated_preauth_challenges_without_restart() {
    assert_refused_script(
        vec![Step::Bytes(peer::krb_error(25, Some(&[20])))],
        HostFailure::Protocol,
        2,
        FailureCheckpoint::AsProcessing,
        None,
        KdcPhase::As,
    );
}

/// ADR-0225 20-only admission and HD-8's empty-ETYPE-INFO2 observation: no
/// supported preauth enctype must refuse with no weaker request or retry.
#[test]
fn refuses_preauth_required_without_enctype20() {
    assert_refused_script(
        vec![Step::Bytes(peer::krb_error(25, None))],
        HostFailure::Protocol,
        1,
        FailureCheckpoint::AsProcessing,
        None,
        KdcPhase::As,
    );
    for enctypes in [vec![], vec![17], vec![18], vec![19], vec![17, 18, 19]] {
        assert_refused_script(
            vec![Step::Bytes(peer::krb_error(25, Some(&enctypes)))],
            HostFailure::Protocol,
            1,
            FailureCheckpoint::AsProcessing,
            None,
            KdcPhase::As,
        );
    }
    // A normal challenge followed by a refused timestamp is two protocol legs,
    // with no third exchange or replacement credential acquisition.
    let refused = peer::krb_error(24, None);
    let rejected_bytes = refused.len();
    assert_refused_script_with_rejected_reply(
        vec![
            Step::Bytes(peer::krb_error(25, Some(&[20]))),
            Step::Bytes(refused),
        ],
        HostFailure::Protocol,
        2,
        FailureCheckpoint::ExternalIo,
        None,
        KdcPhase::As,
        rejected_bytes,
    );
}

/// ADR-0224 exact principal/service authority: missing, foreign or changed
/// KRB-ERROR identities may not influence the provider's preauth state.
#[test]
fn refuses_krb_errors_with_unadmitted_identities() {
    for code in [24, 25] {
        let error = peer::krb_error(code, Some(&[20]));
        for (original, replacement) in [
            (&b"PRISENA.TEST"[..], &b"FOREIGN.TEST"[..]),
            (&b"reader"[..], &b"others"[..]),
            (&b"krbtgt"[..], &b"others"[..]),
        ] {
            let mut changed = error.clone();
            let position = changed
                .windows(original.len())
                .position(|bytes| bytes == original)
                .unwrap();
            changed[position..position + replacement.len()].copy_from_slice(replacement);
            assert_refused_script(
                vec![Step::Bytes(changed)],
                HostFailure::Protocol,
                1,
                FailureCheckpoint::OuterReplyPreflight,
                Some(CheckedError::Identity),
                KdcPhase::As,
            );
        }
    }
    let mut reply = peer::minimal_preauth_failed(true);
    let position = reply
        .windows(b"fixture.test".len())
        .position(|bytes| bytes == b"fixture.test")
        .unwrap();
    reply[position..position + b"foreign.test".len()].copy_from_slice(b"foreign.test");
    assert_refused_script(
        vec![Step::Reply(Mutation::None), Step::Bytes(reply)],
        HostFailure::Protocol,
        2,
        FailureCheckpoint::OuterReplyPreflight,
        Some(CheckedError::Identity),
        KdcPhase::Tgs,
    );
}

/// ADR-0224 exact identity: a foreign-realm PREAUTH_FAILED must retain the
/// provider's Identity diagnostic rather than being treated as a bound refusal.
#[test]
fn refuses_foreign_realm_preauth_failed_with_identity_diagnostic() {
    let mut reply = peer::krb_error(24, None);
    let original = b"PRISENA.TEST";
    let replacement = b"FOREIGN.TEST";
    let mut start = 0;
    while let Some(position) = reply[start..]
        .windows(original.len())
        .position(|bytes| bytes == original)
    {
        let at = start + position;
        reply[at..at + original.len()].copy_from_slice(replacement);
        start = at + original.len();
    }
    assert_refused_script(
        vec![Step::Bytes(reply)],
        HostFailure::Protocol,
        1,
        FailureCheckpoint::OuterReplyPreflight,
        Some(CheckedError::Identity),
        KdcPhase::As,
    );
}

/// ADR-0224 bounded input: empty, oversized, truncated and duplicate DER bodies
/// refuse before output. TCP length-prefix IO itself is the Host's contract.
#[test]
fn refuses_malformed_kdc_bodies() {
    let error = peer::krb_error(14, None);
    let mut duplicate = error.clone();
    duplicate.extend_from_slice(&error);
    let cases = [
        (
            vec![],
            HostFailure::Protocol,
            FailureCheckpoint::OuterReplyPreflight,
            Some(CheckedError::Bounds),
        ),
        (
            vec![0; 64 * 1024 + 1],
            HostFailure::Budget,
            FailureCheckpoint::ReplyOwnership,
            None,
        ),
        (
            error[..error.len() - 1].to_vec(),
            HostFailure::Protocol,
            FailureCheckpoint::OuterReplyPreflight,
            Some(CheckedError::Encoding),
        ),
        (
            duplicate,
            HostFailure::Protocol,
            FailureCheckpoint::OuterReplyPreflight,
            Some(CheckedError::Encoding),
        ),
        (
            vec![0x7e, 0x80, 0, 0],
            HostFailure::Protocol,
            FailureCheckpoint::OuterReplyPreflight,
            Some(CheckedError::Encoding),
        ),
    ];
    for (body, expected, checkpoint, checked) in cases {
        assert_refused_script(
            vec![Step::Bytes(body)],
            expected,
            1,
            checkpoint,
            checked,
            KdcPhase::As,
        );
    }
}

/// ADR-0224 deadline/cancellation and ADR-0232 externally driven IO: fixed
/// transport/control failures are preserved, never retried within the leaf.
#[test]
fn refuses_external_io_failures_without_retrying() {
    for failure in [
        HostFailure::Transport,
        HostFailure::Deadline,
        HostFailure::Canceled,
    ] {
        assert_refused_script(
            vec![Step::IoFailure(failure)],
            failure,
            1,
            FailureCheckpoint::ExternalIo,
            None,
            KdcPhase::As,
        );
    }
}

/// ADR-0224 lifecycle: cancellation/deadline at each reachable exchange await
/// returns no service set. The original owner holds its Working permit until
/// it is explicitly dropped after the in-process exchange has retired.
#[test]
fn refuses_pending_as_preauth_and_tgs_on_cancellation_or_deadline() {
    for leg in 0..3 {
        for (signal, expected) in [(1, HostFailure::Canceled), (2, HostFailure::Deadline)] {
            let config = config("nn/fixture.test@PRISENA.TEST");
            let raw = valid_keytab();
            let funding = TestFunding::default();
            let mut io = TestIo::new(match leg {
                1 => vec![Step::Bytes(peer::krb_error(25, Some(&[20])))],
                _ => vec![Step::Reply(Mutation::None)],
            });
            io.hold_at = if leg == 0 { 1 } else { 2 };
            let guarded_io = AcquisitionIo::new(&io);
            let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
            let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
            {
                let mut future = std::pin::pin!(owner.run());
                assert!(poll(future.as_mut()).is_pending());
                assert_eq!(io.active.load(Ordering::SeqCst), 1);
                io.signal.store(signal, Ordering::SeqCst);
                let Poll::Ready(result) = poll(future.as_mut()) else {
                    panic!("test cancellation must retire the exchange");
                };
                assert_eq!(result.err(), Some(AuthFailure::Provider(expected)));
            }
            io.assert_idle();
            let diagnostic = owner.provider.failure_diagnostic().unwrap();
            assert_eq!(diagnostic.failure, expected);
            assert_eq!(diagnostic.checkpoint, FailureCheckpoint::ExternalIo);
            assert_eq!(
                diagnostic.phase,
                if leg == 2 {
                    KdcPhase::Tgs
                } else {
                    KdcPhase::As
                }
            );
            funding.assert_live(PREPARATION_RESERVATION_BYTES + WORKING_RESERVATION_BYTES, 2);
            assert_eq!(
                complete(owner.run()).err(),
                Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
            );
            assert_eq!(io.calls.load(Ordering::SeqCst), io.hold_at);
            assert_redacted(&format!("{diagnostic:?}"));
            drop(owner);
            drop(prepared);
            funding.assert_live(0, 0);
        }
    }
}

/// ADR-0224 abandonment: dropping a pending run cannot authorize a second run
/// or refund its retained acquisition/preparation payments ahead of owner Drop.
#[test]
fn refuses_restart_after_a_pending_future_is_dropped() {
    for tgs in [false, true] {
        let config = config("nn/fixture.test@PRISENA.TEST");
        let raw = valid_keytab();
        let funding = TestFunding::default();
        let mut io = TestIo::new(vec![Step::Reply(Mutation::None)]);
        io.hold_at = if tgs { 2 } else { 1 };
        let guarded_io = AcquisitionIo::new(&io);
        let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
        let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
        {
            let mut future = std::pin::pin!(owner.run());
            assert!(poll(future.as_mut()).is_pending());
        }
        io.assert_idle();
        // The TGS future can retain its collection payment in the abandoned
        // future only until that future is dropped; Working remains with owner.
        funding.assert_live(PREPARATION_RESERVATION_BYTES + WORKING_RESERVATION_BYTES, 2);
        assert_eq!(
            complete(owner.run()).err(),
            Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
        );
        assert_eq!(io.calls.load(Ordering::SeqCst), io.hold_at);
        drop(owner);
        drop(prepared);
        funding.assert_live(0, 0);
    }
}

/// ADR-0224 clock validity: a backward trusted time and pre-dispatch control
/// refusal end acquisition before any request reaches even the test peer.
#[test]
fn refuses_clock_and_control_anomalies_before_dispatch() {
    for (signal, clock, expected) in [
        (0, peer::NOW - 1, HostFailure::Clock),
        (1, peer::NOW, HostFailure::Canceled),
        (2, peer::NOW, HostFailure::Deadline),
    ] {
        let config = config("nn/fixture.test@PRISENA.TEST");
        let raw = valid_keytab();
        let funding = TestFunding::default();
        let io = TestIo::new(vec![]);
        let guarded_io = AcquisitionIo::new(&io);
        let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
        let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
        io.signal.store(signal, Ordering::SeqCst);
        io.now.store(clock, Ordering::SeqCst);
        assert_eq!(
            complete(owner.run()).err(),
            Some(AuthFailure::Provider(expected))
        );
        assert_eq!(
            complete(owner.run()).err(),
            Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
        );
        assert_eq!(io.calls.load(Ordering::SeqCst), 0);
        drop(owner);
        drop(prepared);
        funding.assert_live(0, 0);
        io.assert_idle();
    }
}

/// ADR-0224 exact client and ADR-0225 current all-role key policy: older usable
/// keys, foreign principals and malformed complete inventories confer no access.
#[test]
fn refuses_missing_wrong_or_weaker_current_keytab_entries() {
    let good = keytab_entry("reader", "PRISENA.TEST", 1, 20, &peer::LONG_TERM_KEY);
    let current = keytab_entry("reader", "PRISENA.TEST", 2, 20, &peer::OTHER_KEY);
    let cases = [
        (raw_keytab(&[]), AuthFailure::ClientMissing),
        (
            raw_keytab(&[keytab_entry(
                "other",
                "PRISENA.TEST",
                1,
                20,
                &peer::LONG_TERM_KEY,
            )]),
            AuthFailure::ClientMissing,
        ),
        (
            raw_keytab(&[keytab_entry(
                "reader",
                "FOREIGN.TEST",
                1,
                20,
                &peer::LONG_TERM_KEY,
            )]),
            AuthFailure::ClientMissing,
        ),
        (
            raw_keytab(&[keytab_entry(
                "reader",
                "PRISENA.TEST",
                0,
                20,
                &peer::LONG_TERM_KEY,
            )]),
            AuthFailure::CurrentVersionMissing,
        ),
        (
            raw_keytab(&[
                good.clone(),
                keytab_entry("reader", "PRISENA.TEST", 2, 17, &[0x12; 16]),
            ]),
            AuthFailure::CurrentKeyMissing,
        ),
        (
            raw_keytab(&[
                good.clone(),
                keytab_entry("reader", "PRISENA.TEST", 2, 18, &peer::OTHER_KEY),
            ]),
            AuthFailure::CurrentKeyMissing,
        ),
        (
            raw_keytab(&[
                good.clone(),
                keytab_entry("reader", "PRISENA.TEST", 2, 19, &[0x12; 16]),
            ]),
            AuthFailure::CurrentKeyMissing,
        ),
        (
            raw_keytab(&[current.clone(), current]),
            AuthFailure::CurrentKeyAmbiguous,
        ),
        (
            raw_keytab(&[keytab_entry(
                "reader",
                "PRISENA.TEST",
                1,
                20,
                &peer::LONG_TERM_KEY[..31],
            )]),
            AuthFailure::CurrentKeyShape,
        ),
        (
            raw_keytab(&[good.clone(), vec![0, 0, 0, 1, 0]]),
            AuthFailure::KeytabFormat,
        ),
        (
            raw_keytab(&[good[..good.len() - 1].to_vec()]),
            AuthFailure::KeytabFormat,
        ),
    ];
    let config = config("nn/fixture.test@PRISENA.TEST");
    for (raw, expected) in cases {
        let funding = TestFunding::default();
        assert_eq!(
            confirm_keytab(config.client_principal(), &raw),
            Err(expected)
        );
        assert_eq!(
            prepare(&config, &raw, &[config.namenode()], &funding).err(),
            Some(expected)
        );
        funding.assert_live(0, 0);
        assert_redacted(&format!("{expected:?} {expected}"));
    }
}

/// ADR-0224 current key binding and ADR-0225 no key fallback: when the current
/// kvno cannot decrypt the peer's reply, an older valid key in the same borrowed
/// keytab must not be tried, and no service credential may be returned.
#[test]
fn refuses_reply_for_an_older_key_version_without_key_fallback() {
    let config = config("nn/fixture.test@PRISENA.TEST");
    let raw = raw_keytab(&[
        keytab_entry("reader", "PRISENA.TEST", 1, 20, &peer::LONG_TERM_KEY),
        keytab_entry("reader", "PRISENA.TEST", 2, 20, &peer::OTHER_KEY),
    ]);
    let funding = TestFunding::default();
    let io = TestIo::new(vec![Step::Reply(Mutation::None)]);
    let guarded_io = AcquisitionIo::new(&io);
    let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
    assert_eq!(prepared.key_confirmation().current_kvno, 2);
    assert!(prepared.selected_key.bytes == peer::OTHER_KEY);
    let mut owner = prepared.begin(&guarded_io, &funding, limits()).unwrap();
    let error = complete(owner.run()).err();
    assert_eq!(error, Some(AuthFailure::Provider(HostFailure::Protocol)));
    let diagnostic = owner.provider.failure_diagnostic().unwrap();
    assert_eq!(diagnostic.checkpoint, FailureCheckpoint::AsProcessing);
    assert_redacted(&format!("{error:?} {} {diagnostic:?}", error.unwrap()));
    assert_eq!(
        complete(owner.run()).err(),
        Some(AuthFailure::Provider(HostFailure::AlreadyStarted))
    );
    assert_eq!(io.calls.load(Ordering::SeqCst), 1);
    assert_eq!(owner.progress().exchanges, 1);
    io.assert_idle();
    drop(owner);
    drop(prepared);
    funding.assert_live(0, 0);
}

/// ADR-0224 finite exact service authority: missing, foreign and oversized
/// binding subsets fail before provider construction or preparation payment.
#[test]
fn refuses_unconfigured_or_missing_service_subsets() {
    let config = config("nn/fixture.test@PRISENA.TEST");
    let other = self::config("nn/other.test@PRISENA.TEST");
    let raw = valid_keytab();
    for (subset, expected) in [
        (vec![], AuthFailure::ServiceCount),
        (vec![other.namenode()], AuthFailure::ServiceNotConfigured),
        (
            vec![config.namenode(); MAX_SELECTED_BINDINGS + 1],
            AuthFailure::ServiceCount,
        ),
    ] {
        let funding = TestFunding::default();
        assert_eq!(
            prepare(&config, &raw, &subset, &funding).err(),
            Some(expected)
        );
        funding.assert_live(0, 0);
        assert_redacted(&format!("{expected:?} {expected}"));
    }
}

/// ADR-0224 nonrenewable finite acquisition: invalid or already-expired limits
/// consume the single preparation attempt without dispatching a KDC request.
#[test]
fn refuses_invalid_or_expired_acquisition_limits() {
    let valid = limits();
    let cases = [
        (
            AcquisitionLimits {
                max_exchanges: 0,
                ..valid
            },
            AuthFailure::OperationLimits,
        ),
        (
            AcquisitionLimits {
                max_exchanges: krb5::host::MAX_EXCHANGES + 1,
                ..valid
            },
            AuthFailure::OperationLimits,
        ),
        (
            AcquisitionLimits {
                max_logical_bytes: 0,
                ..valid
            },
            AuthFailure::OperationLimits,
        ),
        (
            AcquisitionLimits {
                lifetime: Duration::ZERO,
                ..valid
            },
            AuthFailure::OperationLimits,
        ),
        (
            AcquisitionLimits {
                lifetime: Duration::from_millis(1001),
                ..valid
            },
            AuthFailure::OperationLimits,
        ),
        (
            AcquisitionLimits {
                deadline: Instant::now() - Duration::from_secs(1),
                ..valid
            },
            AuthFailure::Provider(HostFailure::Deadline),
        ),
    ];
    for (limits, expected) in cases {
        let config = config("nn/fixture.test@PRISENA.TEST");
        let raw = valid_keytab();
        let funding = TestFunding::default();
        let io = TestIo::new(vec![]);
        let guarded_io = AcquisitionIo::new(&io);
        let mut prepared = prepare(&config, &raw, &[config.namenode()], &funding).unwrap();
        assert_eq!(
            prepared.begin(&guarded_io, &funding, limits).err(),
            Some(expected)
        );
        assert_eq!(
            prepared.begin(&guarded_io, &funding, valid).err(),
            Some(AuthFailure::AlreadyStarted)
        );
        assert_eq!(io.calls.load(Ordering::SeqCst), 0);
        drop(prepared);
        funding.assert_live(0, 0);
        assert_redacted(&format!("{expected:?} {expected}"));
    }
}
