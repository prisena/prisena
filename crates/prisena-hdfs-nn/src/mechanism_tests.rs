//! T-N1 / B-HD3: defensive checks of Prisena's mechanism with an in-process peer.
//! Identities, keys, times and payloads below are fictitious test values. The peer
//! uses fixed per-message confounders; protocol outcomes do not depend on the
//! provider's fresh AP-REP confounder or initiator sequence/subkey. No socket,
//! task, wall-clock read or credential lookup occurs.
//! These checks cover local state retirement, not native account or byte erasure.

use super::*;
use krb5::checked::{CheckedError, ServiceCredentialParts};

pub(crate) const NOW: i64 = 1_700_000_000;
pub(crate) const END: i64 = NOW + 3600;
const MICROSECONDS: u32 = 123_456;
const PEER_SEQUENCE: u32 = 41;
const SESSION_KEY: [u8; SESSION_KEY_BYTES] = [0x45; SESSION_KEY_BYTES];
const ACCEPTOR_KEY: [u8; SESSION_KEY_BYTES] = [0x53; SESSION_KEY_BYTES];
const TEST_TICKET_CIPHER: [u8; 40] = [0x6b; 40];
const MESSAGE: &[u8] = b"fictitious NN reply";

// Minimal DER constructors for this finite test peer, not a protocol reader.
fn tlv(tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut output = vec![tag];
    if bytes.len() < 128 {
        output.push(u8::try_from(bytes.len()).unwrap());
    } else {
        let length = bytes.len().to_be_bytes();
        let first = length.iter().position(|byte| *byte != 0).unwrap();
        output.push(0x80 | u8::try_from(length.len() - first).unwrap());
        output.extend_from_slice(&length[first..]);
    }
    output.extend_from_slice(bytes);
    output
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}

fn field(index: u8, bytes: Vec<u8>) -> Vec<u8> {
    tlv(0xa0 | index, &bytes)
}

fn int(value: u32) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(3);
    let mut content = bytes[first..].to_vec();
    if content[0] & 0x80 != 0 {
        content.insert(0, 0);
    }
    tlv(2, &content)
}

fn name(principal: &Principal) -> Vec<u8> {
    seq(&[
        field(0, int(u32::try_from(principal.name_type).unwrap())),
        field(
            1,
            seq(&principal
                .components
                .iter()
                .map(|part| tlv(0x1b, part.as_bytes()))
                .collect::<Vec<_>>()),
        ),
    ])
}

fn encrypted(enctype: u32, bytes: &[u8]) -> Vec<u8> {
    seq(&[field(0, int(enctype)), field(2, tlv(4, bytes))])
}

fn client() -> Principal {
    Principal::new(1, ["reader"], "PRISENA.TEST")
}

fn service() -> Principal {
    Principal::new(2, ["nn", "fixture.test"], "PRISENA.TEST")
}

fn ticket(service: &Principal, enctype: u32) -> Vec<u8> {
    tlv(
        0x61,
        &seq(&[
            field(0, int(5)),
            field(1, tlv(0x1b, service.realm.as_bytes())),
            field(2, name(service)),
            field(3, encrypted(enctype, &TEST_TICKET_CIPHER)),
        ]),
    )
}

fn parts<'a>(
    client: &'a Principal,
    service: &'a Principal,
    ticket: &'a [u8],
) -> ServiceCredentialParts<'a> {
    ServiceCredentialParts {
        client,
        service,
        ticket,
        ticket_enctype: ENCTYPE,
        session_key_enctype: ENCTYPE,
        session_key: &SESSION_KEY,
        flags: 0,
        authtime: NOW - 60,
        starttime: Some(NOW),
        endtime: END,
        renew_till: None,
    }
}

pub(crate) fn credential() -> CheckedServiceCredential {
    let client = client();
    let service = service();
    CheckedServiceCredential::import(
        parts(&client, &service, &ticket(&service, 20)),
        &client,
        &service,
        CheckedTime::new(NOW, MICROSECONDS).unwrap(),
    )
    .unwrap()
}

pub(crate) fn start() -> Mechanism {
    let (mechanism, initial) = Mechanism::start_pre_authorized(
        &credential(),
        CheckedTime::new(NOW, MICROSECONDS).unwrap(),
    )
    .unwrap();
    assert!(!initial.as_bytes().is_empty());
    assert_eq!(mechanism.phase(), Phase::AwaitApRep);
    assert!(mechanism.context_observation().is_none());
    mechanism
}

/// The peer returns an AP-REP for the exact explicit time passed to start.
/// It need not decrypt the opaque test ticket: the fictitious session key is
/// independently supplied to both test participants.
fn ap_rep(subkey: Option<(u32, &[u8])>, sequence: Option<u32>, usec: u32) -> Vec<u8> {
    let mut fields = vec![field(0, tlv(0x18, b"20231114221320Z")), field(1, int(usec))];
    if let Some((enctype, key)) = subkey {
        fields.push(field(
            2,
            seq(&[field(0, int(enctype)), field(1, tlv(4, key))]),
        ));
    }
    if let Some(sequence) = sequence {
        fields.push(field(3, int(sequence)));
    }
    let plain = tlv(0x7b, &seq(&fields));
    let cipher = krb5::Key::new(ENCTYPE, SESSION_KEY.to_vec())
        .unwrap()
        .encrypt(12, &plain)
        .unwrap();
    let reply = tlv(
        0x6f,
        &seq(&[
            field(0, int(5)),
            field(1, int(15)),
            field(2, encrypted(20, &cipher)),
        ]),
    );
    let mut body = vec![
        0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x12, 1, 2, 2, 2, 0,
    ];
    body.extend(reply);
    tlv(0x60, &body)
}

fn valid_ap_rep() -> Vec<u8> {
    ap_rep(Some((20, &ACCEPTOR_KEY)), Some(PEER_SEQUENCE), MICROSECONDS)
}

fn peer(role: Role, subkey: bool) -> MessageTokens {
    PerMessageTokens::new(
        ContextKey::new(ENCTYPE, &ACCEPTOR_KEY).unwrap(),
        role,
        subkey,
    )
}

fn offer() -> Vec<u8> {
    peer(Role::Acceptor, true)
        .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[0x04, 1, 0, 0], 0)
        .unwrap()
}

fn sealed(sequence: u64, message: &[u8]) -> Vec<u8> {
    peer(Role::Acceptor, true)
        .emit_wrap_full(sequence, message, 0, 0, Some(&[0x29; 16]))
        .unwrap()
}

// Every later-phase case first verifies the ordinary earlier transitions and
// the actual observation, so a malformed positive control cannot pass a case.
pub(crate) fn at_phase(phase: Phase) -> Mechanism {
    at_phase_with_profile(phase, false)
}
pub(crate) fn at_namenode_phase(phase: Phase) -> Mechanism {
    at_phase_with_profile(phase, true)
}
fn at_phase_with_profile(phase: Phase, namenode: bool) -> Mechanism {
    let mut mechanism = if namenode {
        Mechanism::start_namenode_pre_authorized(
            &credential(),
            CheckedTime::new(NOW, MICROSECONDS).unwrap(),
        )
        .unwrap()
        .0
    } else {
        start()
    };
    if phase == Phase::AwaitApRep {
        return mechanism;
    }
    assert!(
        mechanism
            .receive_ap_rep(&valid_ap_rep(), NOW)
            .unwrap()
            .as_bytes()
            .is_empty()
    );
    let observation = mechanism.context_observation().unwrap();
    assert_eq!(observation.requested_flags, REQUESTED_FLAGS);
    assert_eq!(observation.message_key_enctype, ENCTYPE);
    assert_eq!(observation.expected_encryption_key_bytes, SESSION_KEY_BYTES);
    assert!(observation.has_acceptor_subkey);
    assert_eq!(
        observation.initial_receive_sequence,
        u64::from(PEER_SEQUENCE)
    );
    assert_eq!(mechanism.phase(), Phase::AwaitLayerOffer);
    if phase == Phase::AwaitLayerOffer {
        return mechanism;
    }
    let selection = mechanism.receive_layer_offer(&offer(), NOW).unwrap();
    let verified = peer(Role::Acceptor, true)
        .verify_wrap_unsealed(selection.as_bytes())
        .unwrap();
    let local_max = u32::try_from(mechanism.receive_profile.token_bytes())
        .unwrap()
        .to_be_bytes();
    assert_eq!(
        verified.message,
        [0x04, local_max[1], local_max[2], local_max[3]]
    );
    assert_eq!(verified.seq, observation.initial_send_sequence);
    assert_eq!(verified.flags, FLAG_ACCEPTOR_SUBKEY);
    assert_eq!(mechanism.phase(), Phase::AwaitServerSuccess);
    if phase == Phase::AwaitServerSuccess {
        return mechanism;
    }
    mechanism.confirm_server_success(NOW).unwrap();
    assert_eq!(mechanism.phase(), Phase::AuthConf);
    mechanism
}

fn assert_redacted(diagnostic: &str, token: &[u8]) {
    for secret in [&SESSION_KEY[..], &ACCEPTOR_KEY, &TEST_TICKET_CIPHER, token] {
        let hex: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        if !hex.is_empty() {
            assert!(!diagnostic.to_ascii_lowercase().contains(&hex));
        }
        assert!(!diagnostic.contains(&format!("{secret:?}")));
    }
}

fn assert_refusal<T>(
    mechanism: &mut Mechanism,
    result: Result<T, Failure>,
    expected: Failure,
    token: &[u8],
) {
    // Err is also the assertion that neither plaintext nor a continuation token
    // was returned. No transport can reconnect inside this pure mechanism.
    assert_eq!(result.err(), Some(expected));
    assert_eq!(mechanism.phase(), Phase::Terminal);
    assert_eq!(mechanism.first_failure(), Some(expected));
    assert!(mechanism.context.is_none());
    assert!(mechanism.tokens.is_none());
    assert!(mechanism.send_sequence.is_none());
    assert!(mechanism.receive_sequence.is_none());
    assert!(mechanism.context_observation().is_none());
    assert!(mechanism.negotiated_limits().is_none());
    let diagnostic = format!("{expected} {expected:?} {:?}", mechanism.phase());
    assert_redacted(&diagnostic, token);

    // None of the entry points can revive a failed owner, even with a valid
    // control token, application token or a later clock value.
    assert_eq!(
        mechanism.receive_ap_rep(&valid_ap_rep(), NOW).err(),
        Some(expected)
    );
    assert_eq!(
        mechanism.receive_layer_offer(&offer(), NOW).err(),
        Some(expected)
    );
    assert_eq!(mechanism.confirm_server_success(NOW), Err(expected));
    assert_eq!(
        mechanism.seal_application(MESSAGE, NOW).err(),
        Some(expected)
    );
    assert_eq!(
        mechanism
            .open_application(&sealed(u64::from(PEER_SEQUENCE) + 1, MESSAGE), NOW)
            .err(),
        Some(expected)
    );
    assert_eq!(mechanism.transport_failed(), expected);
    mechanism.close();
    assert_eq!(mechanism.first_failure(), Some(expected));
    assert_eq!(mechanism.phase(), Phase::Terminal);
}

/// ADR-0225 mutual authentication: altered, incomplete and weaker AP-REPs
/// from the local test peer must return a fixed error and retire the context.
#[test]
fn refuses_invalid_ap_replies() {
    let mut changed = valid_ap_rep();
    *changed.last_mut().unwrap() ^= 1;
    let mut truncated = valid_ap_rep();
    truncated.pop();
    let cases = [
        ("changed cipher", changed, Failure::ContextReply),
        ("truncated DER", truncated, Failure::ContextReply),
        ("empty", vec![], Failure::ControlTokenBounds),
        (
            "oversized",
            vec![0; MAX_CONTROL_TOKEN_BYTES + 1],
            Failure::ControlTokenBounds,
        ),
        (
            "wrong mutual echo",
            ap_rep(
                Some((20, &ACCEPTOR_KEY)),
                Some(PEER_SEQUENCE),
                MICROSECONDS + 1,
            ),
            Failure::ContextReply,
        ),
        (
            "missing sequence",
            ap_rep(Some((20, &ACCEPTOR_KEY)), None, MICROSECONDS),
            Failure::ContextReply,
        ),
        (
            "enctype17",
            ap_rep(Some((17, &[0x31; 16])), Some(PEER_SEQUENCE), MICROSECONDS),
            Failure::ContextReply,
        ),
        (
            "enctype18",
            ap_rep(Some((18, &ACCEPTOR_KEY)), Some(PEER_SEQUENCE), MICROSECONDS),
            Failure::ContextReply,
        ),
        (
            "enctype19",
            ap_rep(Some((19, &[0x31; 16])), Some(PEER_SEQUENCE), MICROSECONDS),
            Failure::ContextReply,
        ),
        (
            "short subkey",
            ap_rep(
                Some((20, &ACCEPTOR_KEY[..31])),
                Some(PEER_SEQUENCE),
                MICROSECONDS,
            ),
            Failure::ContextReply,
        ),
        (
            "long subkey",
            ap_rep(Some((20, &[0x53; 33])), Some(PEER_SEQUENCE), MICROSECONDS),
            Failure::ContextReply,
        ),
        (
            "empty subkey",
            ap_rep(Some((20, &[])), Some(PEER_SEQUENCE), MICROSECONDS),
            Failure::ContextReply,
        ),
    ];
    for (purpose, token, expected) in cases {
        let mut mechanism = start();
        let result = mechanism.receive_ap_rep(&token, NOW);
        assert_eq!(result.as_ref().err(), Some(&expected), "{purpose}");
        assert_refusal(&mut mechanism, result, expected, &token);
    }
}

// Read only this test's locally generated AP-REQ. Its fictitious session key
// opens the authenticator so the peer can use the actual initiator subkey.
fn take_test_der(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let tag = bytes[0];
    let first = bytes[1];
    let (header, length) = if first < 128 {
        (2, usize::from(first))
    } else {
        let count = usize::from(first & 0x7f);
        let length = bytes[2..2 + count]
            .iter()
            .fold(0usize, |length, byte| length * 256 + usize::from(*byte));
        (2 + count, length)
    };
    (
        tag,
        &bytes[header..header + length],
        &bytes[header + length..],
    )
}

fn test_field(mut fields: &[u8], index: u8) -> &[u8] {
    loop {
        assert!(!fields.is_empty(), "test fixture requires a DER field");
        let (tag, value, rest) = take_test_der(fields);
        if tag == 0xa0 | index {
            return value;
        }
        fields = rest;
    }
}

fn initiator_context() -> (Mechanism, Vec<u8>) {
    let (mechanism, initial) = Mechanism::start_pre_authorized(
        &credential(),
        CheckedTime::new(NOW, MICROSECONDS).unwrap(),
    )
    .unwrap();
    let (tag, framed, rest) = take_test_der(initial.as_bytes());
    assert_eq!(tag, 0x60);
    assert!(rest.is_empty());
    let (tag, _, rest) = take_test_der(framed);
    assert_eq!(tag, 0x06);
    assert_eq!(&rest[..2], &[1, 0]);
    let (tag, ap_req, rest) = take_test_der(&rest[2..]);
    assert_eq!(tag, 0x6e);
    assert!(rest.is_empty());
    let (_, fields, _) = take_test_der(ap_req);
    let (_, encrypted, _) = take_test_der(test_field(fields, 4));
    let (_, cipher, _) = take_test_der(test_field(encrypted, 2));
    let plain = krb5::Key::new(ENCTYPE, SESSION_KEY.to_vec())
        .unwrap()
        .decrypt(11, cipher)
        .unwrap();
    let (tag, authenticator, _) = take_test_der(&plain);
    assert_eq!(tag, 0x62);
    let (_, fields, _) = take_test_der(authenticator);
    let (_, key, _) = take_test_der(test_field(fields, 6));
    assert_eq!(test_field(key, 0), int(20));
    let (_, bytes, _) = take_test_der(test_field(key, 1));
    assert_eq!(bytes.len(), SESSION_KEY_BYTES);
    (mechanism, bytes.to_vec())
}

fn initiator_peer(key: &[u8], acceptor_subkey: bool) -> MessageTokens {
    PerMessageTokens::new(
        ContextKey::new(ENCTYPE, key).unwrap(),
        Role::Acceptor,
        acceptor_subkey,
    )
}

fn establish_initiator_context(application: bool) -> (Mechanism, Vec<u8>) {
    let (mut mechanism, key) = initiator_context();
    assert!(
        mechanism
            .receive_ap_rep(&ap_rep(None, Some(PEER_SEQUENCE), MICROSECONDS), NOW)
            .unwrap()
            .as_bytes()
            .is_empty()
    );
    if application {
        let offer = initiator_peer(&key, false)
            .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
            .unwrap();
        mechanism.receive_layer_offer(&offer, NOW).unwrap();
        mechanism.confirm_server_success(NOW).unwrap();
    }
    (mechanism, key)
}

/// ADR-0225 actual protection-key policy and the D-H8 erratum: the default JDK
/// shape omits the optional acceptor subkey. RFC 4121 then uses the initiator
/// subkey, with no AcceptorSubkey bit, through negotiation and both directions.
#[test]
fn accepts_jdk_default_context_with_initiator_subkey() {
    let (mut mechanism, key) = establish_initiator_context(false);
    let peer = initiator_peer(&key, false);
    let observation = mechanism.context_observation().unwrap();
    assert!(!observation.has_acceptor_subkey);
    assert_eq!(observation.message_key_enctype, ENCTYPE);
    assert_eq!(observation.expected_encryption_key_bytes, SESSION_KEY_BYTES);
    let offer = peer
        .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
        .unwrap();
    let selection = mechanism.receive_layer_offer(&offer, NOW).unwrap();
    let selection = peer.verify_wrap_unsealed(selection.as_bytes()).unwrap();
    assert_eq!(selection.flags, 0);
    assert_eq!(selection.message[0], 4);
    assert_eq!(selection.seq, observation.initial_send_sequence);
    mechanism.confirm_server_success(NOW).unwrap();
    assert_eq!(mechanism.phase(), Phase::AuthConf);
    for offset in 1..=2 {
        let record = peer
            .emit_wrap_full(
                u64::from(PEER_SEQUENCE) + offset,
                MESSAGE,
                0,
                0,
                Some(&[0x29; 16]),
            )
            .unwrap();
        assert_eq!(
            mechanism.open_application(&record, NOW).unwrap().as_bytes(),
            MESSAGE
        );
        let outbound = mechanism.seal_application(MESSAGE, NOW).unwrap();
        let opened = peer.unwrap(outbound.as_bytes()).unwrap();
        assert_eq!(opened.flags, FLAG_SEALED);
        assert_eq!(opened.message, MESSAGE);
        assert_eq!(opened.seq, observation.initial_send_sequence + offset);
    }
}

/// ADR-0225: a verified token cannot claim an acceptor subkey when AP-REP did
/// not supply one, even when the token otherwise uses the correct message key.
#[test]
fn refuses_acceptor_subkey_flag_without_acceptor_subkey() {
    for application in [false, true] {
        let (mut mechanism, key) = establish_initiator_context(application);
        let peer = initiator_peer(&key, true);
        let (token, result, expected) = if application {
            let token = peer
                .emit_wrap_full(
                    u64::from(PEER_SEQUENCE) + 1,
                    MESSAGE,
                    0,
                    0,
                    Some(&[0x29; 16]),
                )
                .unwrap();
            let result = mechanism.open_application(&token, NOW).map(|_| ());
            (token, result, Failure::ApplicationProtection)
        } else {
            let token = peer
                .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
                .unwrap();
            let result = mechanism.receive_layer_offer(&token, NOW).map(|_| ());
            (token, result, Failure::NegotiationProtection)
        };
        assert_refusal(&mut mechanism, result, expected, &token);
    }
}

/// RFC 4121: in the initiator-subkey path the ticket session key does not
/// protect negotiation or application records; a peer using it is refused.
#[test]
fn refuses_tokens_keyed_by_ticket_session_key() {
    for application in [false, true] {
        let (mut mechanism, _) = establish_initiator_context(application);
        let peer = initiator_peer(&SESSION_KEY, false);
        let (token, result, expected) = if application {
            let token = peer
                .emit_wrap_full(
                    u64::from(PEER_SEQUENCE) + 1,
                    MESSAGE,
                    0,
                    0,
                    Some(&[0x29; 16]),
                )
                .unwrap();
            let result = mechanism.open_application(&token, NOW).map(|_| ());
            (token, result, Failure::ApplicationProtection)
        } else {
            let token = peer
                .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
                .unwrap();
            let result = mechanism.receive_layer_offer(&token, NOW).map(|_| ());
            (token, result, Failure::NegotiationProtection)
        };
        assert_refusal(&mut mechanism, result, expected, &token);
    }
}

/// ADR-0225 RFC 4752: only the exact integrity-only four-octet offer that
/// includes confidentiality and a usable peer maximum may select auth-conf.
#[test]
fn refuses_invalid_layer_offers() {
    let peer = peer(Role::Acceptor, true);
    let mut changed = offer();
    *changed.last_mut().unwrap() ^= 1;
    let cases = [
        ("changed integrity", changed, Failure::NegotiationProtection),
        (
            "auth only",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[1, 1, 0, 0], 0)
                .unwrap(),
            Failure::ConfidentialityUnavailable,
        ),
        (
            "auth-int only",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[2, 1, 0, 0], 0)
                .unwrap(),
            Failure::ConfidentialityUnavailable,
        ),
        (
            "sealed offer",
            sealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0]),
            Failure::NegotiationTokenBounds,
        ),
        ("empty", vec![], Failure::NegotiationTokenBounds),
        (
            "oversized",
            vec![0; MAX_CONTROL_TOKEN_BYTES + 1],
            Failure::NegotiationTokenBounds,
        ),
        (
            "three octets",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0], 0)
                .unwrap(),
            Failure::NegotiationTokenBounds,
        ),
        (
            "five octets",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0, 0], 0)
                .unwrap(),
            Failure::NegotiationTokenBounds,
        ),
        (
            "zero maximum",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 0, 0, 0], 0)
                .unwrap(),
            Failure::PeerMaximum,
        ),
        (
            "overhead-only maximum",
            peer.emit_wrap_unsealed(
                u64::from(PEER_SEQUENCE),
                &[4, 0, 0, u8::try_from(SEALED_OVERHEAD_BYTES).unwrap()],
                0,
            )
            .unwrap(),
            Failure::PeerMaximum,
        ),
        (
            "old sequence",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE) - 1, &[4, 1, 0, 0], 0)
                .unwrap(),
            Failure::Sequence,
        ),
        (
            "gap sequence",
            peer.emit_wrap_unsealed(u64::from(PEER_SEQUENCE) + 1, &[4, 1, 0, 0], 0)
                .unwrap(),
            Failure::Sequence,
        ),
        (
            "wrong direction",
            self::peer(Role::Initiator, true)
                .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
                .unwrap(),
            Failure::NegotiationProtection,
        ),
        (
            "missing subkey flag",
            self::peer(Role::Acceptor, false)
                .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 1, 0, 0], 0)
                .unwrap(),
            Failure::NegotiationProtection,
        ),
    ];
    for (purpose, token, expected) in cases {
        let mut mechanism = at_phase(Phase::AwaitLayerOffer);
        let result = mechanism.receive_layer_offer(&token, NOW);
        assert_eq!(result.as_ref().err(), Some(&expected), "{purpose}");
        assert_refusal(&mut mechanism, result, expected, &token);
    }
}

/// ADR-0225: after auth-conf, unsealed, altered, wrong-direction or oversized
/// records return no plaintext and permanently retire the message-key owner.
#[test]
fn refuses_invalid_application_records() {
    let next = u64::from(PEER_SEQUENCE) + 1;
    let mut changed = sealed(next, MESSAGE);
    *changed.last_mut().unwrap() ^= 1;
    let cases = [
        ("changed cipher", changed, Failure::ApplicationProtection),
        (
            "integrity-only data",
            peer(Role::Acceptor, true)
                .emit_wrap_unsealed(next, &[0x39; 64], 0)
                .unwrap(),
            Failure::ApplicationProtection,
        ),
        (
            "wrong direction",
            peer(Role::Initiator, true)
                .emit_wrap_full(next, MESSAGE, 0, 0, Some(&[0x29; 16]))
                .unwrap(),
            Failure::ApplicationProtection,
        ),
        (
            "missing subkey flag",
            peer(Role::Acceptor, false)
                .emit_wrap_full(next, MESSAGE, 0, 0, Some(&[0x29; 16]))
                .unwrap(),
            Failure::ApplicationProtection,
        ),
        (
            "short",
            vec![0; SEALED_OVERHEAD_BYTES - 1],
            Failure::ApplicationBounds,
        ),
        (
            "over local maximum",
            vec![0; LOCAL_RECEIVE_TOKEN_BYTES + 1],
            Failure::ApplicationBounds,
        ),
        (
            "over token maximum",
            vec![0; MAX_PROTECTED_TOKEN_BYTES + 1],
            Failure::ApplicationBounds,
        ),
        (
            "old layer sequence",
            sealed(u64::from(PEER_SEQUENCE), MESSAGE),
            Failure::Sequence,
        ),
        ("sequence gap", sealed(next + 1, MESSAGE), Failure::Sequence),
    ];
    for (purpose, token, expected) in cases {
        let mut mechanism = at_phase(Phase::AuthConf);
        let result = mechanism.open_application(&token, NOW);
        assert_eq!(result.as_ref().err(), Some(&expected), "{purpose}");
        assert_refusal(&mut mechanism, result, expected, &token);
    }
}

/// ADR-0225 directional sequencing: a verified record is delivered once;
/// duplicate, older and reordered records cannot yield a second plaintext.
#[test]
fn refuses_duplicate_old_and_reordered_records() {
    let first = u64::from(PEER_SEQUENCE) + 1;
    for sequence in [first, first - 1, first + 2] {
        let mut mechanism = at_phase(Phase::AuthConf);
        let valid = sealed(first, MESSAGE);
        assert_eq!(
            mechanism.open_application(&valid, NOW).unwrap().as_bytes(),
            MESSAGE
        );
        let initial_send = mechanism
            .context_observation()
            .unwrap()
            .initial_send_sequence;
        for offset in 1..=2 {
            let outbound = mechanism.seal_application(MESSAGE, NOW).unwrap();
            let verified = peer(Role::Acceptor, true)
                .unwrap(outbound.as_bytes())
                .unwrap();
            assert_eq!(verified.message, MESSAGE);
            assert_eq!(verified.flags, FLAG_ACCEPTOR_SUBKEY | FLAG_SEALED);
            assert_eq!(verified.seq, initial_send + offset);
        }
        let token = sealed(sequence, MESSAGE);
        let result = mechanism.open_application(&token, NOW);
        assert_refusal(&mut mechanism, result, Failure::Sequence, &token);
    }
}

/// ADR-0225 distinct phases: early application calls, repeated control
/// messages and an early/repeated server-success event must end the owner.
#[test]
fn refuses_calls_outside_their_phase() {
    for phase in [
        Phase::AwaitApRep,
        Phase::AwaitLayerOffer,
        Phase::AwaitServerSuccess,
        Phase::AuthConf,
    ] {
        for operation in 0..5 {
            let valid_phase = [
                Phase::AwaitApRep,
                Phase::AwaitLayerOffer,
                Phase::AwaitServerSuccess,
                Phase::AuthConf,
                Phase::AuthConf,
            ][operation];
            if phase == valid_phase {
                continue;
            }
            let mut mechanism = at_phase(phase);
            let result = match operation {
                0 => mechanism.receive_ap_rep(&valid_ap_rep(), NOW).map(|_| ()),
                1 => mechanism.receive_layer_offer(&offer(), NOW).map(|_| ()),
                2 => mechanism.confirm_server_success(NOW),
                3 => mechanism.seal_application(MESSAGE, NOW).map(|_| ()),
                _ => mechanism
                    .open_application(&sealed(u64::from(PEER_SEQUENCE) + 1, MESSAGE), NOW)
                    .map(|_| ()),
            };
            assert_refusal(&mut mechanism, result, Failure::WrongPhase, MESSAGE);
        }
    }
}

/// ADR-0224 validity and ADR-0245 D-H8: invalid/backward caller time and
/// issuer expiry refuse every live phase without accepting another token.
#[test]
fn refuses_time_anomalies_in_every_live_phase() {
    for phase in [
        Phase::AwaitApRep,
        Phase::AwaitLayerOffer,
        Phase::AwaitServerSuccess,
        Phase::AuthConf,
    ] {
        for (now, expected) in [
            (-1, Failure::InvalidTime),
            (NOW - 1, Failure::InvalidTime),
            (END, Failure::Expired),
            (END + 1, Failure::Expired),
        ] {
            let mut mechanism = at_phase(phase);
            let result = match phase {
                Phase::AwaitApRep => mechanism.receive_ap_rep(&valid_ap_rep(), now).map(|_| ()),
                Phase::AwaitLayerOffer => mechanism.receive_layer_offer(&offer(), now).map(|_| ()),
                Phase::AwaitServerSuccess => mechanism.confirm_server_success(now),
                _ => mechanism
                    .open_application(&sealed(u64::from(PEER_SEQUENCE) + 1, MESSAGE), now)
                    .map(|_| ()),
            };
            assert_refusal(&mut mechanism, result, expected, MESSAGE);
        }
    }
    for now in [NOW - 1, END, END + 1] {
        assert_eq!(
            Mechanism::start_pre_authorized(
                &credential(),
                CheckedTime::new(now, MICROSECONDS).unwrap()
            )
            .err(),
            Some(Failure::Expired)
        );
    }
}

/// ADR-0225 bounded output and strict sequence space: exhausted directions
/// or oversized plaintext cannot produce a token or leave keys usable.
#[test]
fn refuses_exhausted_sequences_and_oversized_plaintext() {
    for send in [false, true] {
        let mut mechanism = at_phase(Phase::AuthConf);
        let result = if send {
            mechanism.send_sequence = Some(u64::MAX);
            mechanism.seal_application(MESSAGE, NOW).map(|_| ())
        } else {
            mechanism.receive_sequence = Some(u64::MAX);
            mechanism
                .open_application(&sealed(u64::MAX, MESSAGE), NOW)
                .map(|_| ())
        };
        assert_refusal(&mut mechanism, result, Failure::SequenceExhausted, MESSAGE);
    }
    let mut mechanism = at_phase(Phase::AuthConf);
    let result = mechanism.seal_application(&vec![0; MAX_PLAINTEXT_BYTES + 1], NOW);
    assert_refusal(&mut mechanism, result, Failure::ApplicationBounds, MESSAGE);
}

/// RFC 4752: a smaller peer maximum constrains outbound ciphertext independently
/// of the local plaintext cap. A 256-byte token allows 184 plaintext bytes;
/// the next byte must be refused and terminalize the mechanism.
#[test]
fn refuses_plaintext_above_the_negotiated_peer_maximum() {
    let mut mechanism = at_phase(Phase::AwaitLayerOffer);
    let offer = peer(Role::Acceptor, true)
        .emit_wrap_unsealed(u64::from(PEER_SEQUENCE), &[4, 0, 1, 0], 0)
        .unwrap();
    mechanism.receive_layer_offer(&offer, NOW).unwrap();
    mechanism.confirm_server_success(NOW).unwrap();
    let limits = mechanism.negotiated_limits().unwrap();
    assert_eq!(limits.effective_send_token_max, 256);
    assert_eq!(limits.effective_send_plaintext_max, 184);
    let token = mechanism.seal_application(&[0x31; 184], NOW).unwrap();
    assert_eq!(token.as_bytes().len(), 256);
    assert_eq!(
        peer(Role::Acceptor, true)
            .unwrap(token.as_bytes())
            .unwrap()
            .message,
        [0x31; 184]
    );
    let result = mechanism.seal_application(&[0x31; 185], NOW);
    assert_refusal(&mut mechanism, result, Failure::ApplicationBounds, MESSAGE);
}

/// ADR-0224 exact independent identities and ADR-0225 all-role enctype20:
/// the checked constructor refuses unadmitted fields before a mechanism exists.
#[test]
fn refuses_unadmitted_service_credential_fields() {
    let client = client();
    let service = service();
    let ticket = ticket(&service, 20);
    for (purpose, expected) in [
        ("client", CheckedError::Identity),
        ("service", CheckedError::Identity),
        ("ticket enctype", CheckedError::Algorithm),
        ("key enctype", CheckedError::Algorithm),
        ("short key", CheckedError::Algorithm),
        ("missing realm", CheckedError::Bounds),
        ("missing client", CheckedError::Bounds),
        ("missing service", CheckedError::Bounds),
        ("renew-till", CheckedError::Flags),
        ("renewable", CheckedError::Flags),
    ] {
        let mut supplied = parts(&client, &service, &ticket);
        let mut other_client = client.clone();
        let mut other_service = service.clone();
        match purpose {
            "client" => {
                other_client.components[0] = "other-reader".into();
                supplied.client = &other_client;
            }
            "service" => {
                other_service.components[1] = "other.test".into();
                supplied.service = &other_service;
            }
            "ticket enctype" => supplied.ticket_enctype = 18,
            "key enctype" => supplied.session_key_enctype = 19,
            "short key" => supplied.session_key = &SESSION_KEY[..31],
            "missing realm" => {
                other_client.realm.clear();
                supplied.client = &other_client;
            }
            "missing client" => {
                other_client.components.clear();
                supplied.client = &other_client;
            }
            "renew-till" => supplied.renew_till = Some(END),
            "renewable" => supplied.flags = 0x0080_0000,
            _ => {
                other_service.components.clear();
                supplied.service = &other_service;
            }
        }
        let error = CheckedServiceCredential::import(
            supplied,
            &client,
            &service,
            CheckedTime::new(NOW, MICROSECONDS).unwrap(),
        )
        .err();
        assert_eq!(error, Some(expected), "{purpose}");
        assert_redacted(&format!("{:?} {}", error, error.unwrap()), &ticket);
    }
}

/// ADR-0224 terminal cleanup is local to one owner: transport failure or close
/// at any phase cannot revive it or invalidate an independent mechanism.
#[test]
fn refuses_use_after_transport_failure_or_close() {
    let mut independent = at_phase(Phase::AuthConf);
    for phase in [
        Phase::AwaitApRep,
        Phase::AwaitLayerOffer,
        Phase::AwaitServerSuccess,
        Phase::AuthConf,
    ] {
        for transport_failure in [false, true] {
            let mut mechanism = at_phase(phase);
            let expected = if transport_failure {
                mechanism.transport_failed()
            } else {
                mechanism.close();
                Failure::Closed
            };
            assert_refusal::<()>(&mut mechanism, Err(expected), expected, MESSAGE);
        }
    }
    let token = sealed(u64::from(PEER_SEQUENCE) + 1, MESSAGE);
    assert_eq!(
        independent
            .open_application(&token, NOW)
            .unwrap()
            .as_bytes(),
        MESSAGE
    );
}

/// The same authenticated mechanism retains all checks; only the private NN
/// constructor selects a larger advertised receive envelope (ADR-0250).
#[test]
fn namenode_receive_profile_advertises_and_accepts_bounded_records_only() {
    let mut nn = at_namenode_phase(Phase::AuthConf);
    let limits = nn.negotiated_limits().unwrap();
    assert_eq!(
        limits.local_advertised_receive_token_max,
        NAMENODE_RECEIVE_TOKEN_BYTES
    );
    assert_eq!(limits.effective_send_plaintext_max, MAX_PLAINTEXT_BYTES);
    for (index, length) in [70_041, NAMENODE_RECEIVE_PLAINTEXT_BYTES, 1]
        .into_iter()
        .enumerate()
    {
        let message = vec![0x39; length];
        let token = peer(Role::Acceptor, true)
            .emit_wrap_full(
                u64::from(PEER_SEQUENCE) + 1 + index as u64,
                &message,
                0,
                37,
                Some(&[0x29; 16]),
            )
            .unwrap();
        assert_eq!(token.len(), length + SEALED_OVERHEAD_BYTES);
        let plain = nn.open_application(&token, NOW).unwrap();
        assert_eq!(plain.as_bytes(), message);
        assert!(plain.into_bytes().capacity() <= length + 32);
    }
    // The existing default constructor used by DN retains its exact envelope.
    let mut dn = at_phase(Phase::AuthConf);
    assert_eq!(
        dn.negotiated_limits()
            .unwrap()
            .local_advertised_receive_token_max,
        LOCAL_RECEIVE_TOKEN_BYTES
    );
    let large = sealed(
        u64::from(PEER_SEQUENCE) + 1,
        &vec![0x39; MAX_PLAINTEXT_BYTES + 1],
    );
    assert_eq!(
        dn.open_application(&large, NOW).err(),
        Some(Failure::ApplicationBounds)
    );
    let mut nn = at_namenode_phase(Phase::AuthConf);
    assert_eq!(
        nn.open_application(&vec![0; NAMENODE_RECEIVE_TOKEN_BYTES + 1], NOW)
            .err(),
        Some(Failure::ApplicationBounds)
    );
    assert_eq!(nn.phase(), Phase::Terminal);
}

#[test]
fn namenode_receive_profile_preserves_integrity_sequence_and_handshake_checks() {
    let next = u64::from(PEER_SEQUENCE) + 1;
    let mut changed = sealed(next, &vec![0x39; 70_041]);
    *changed.last_mut().unwrap() ^= 1;
    for (token, expected) in [
        (changed, Failure::ApplicationProtection),
        (sealed(next + 1, MESSAGE), Failure::Sequence),
        (
            peer(Role::Initiator, true)
                .emit_wrap_full(next, MESSAGE, 0, 0, Some(&[0x29; 16]))
                .unwrap(),
            Failure::ApplicationProtection,
        ),
    ] {
        let mut nn = at_namenode_phase(Phase::AuthConf);
        assert_eq!(nn.open_application(&token, NOW).err(), Some(expected));
        assert_eq!(nn.phase(), Phase::Terminal);
    }
    let mut nn = at_namenode_phase(Phase::AuthConf);
    let token = sealed(next, MESSAGE);
    assert!(nn.open_application(&token, NOW).is_ok());
    assert_eq!(
        nn.open_application(&token, NOW).err(),
        Some(Failure::Sequence)
    );
    let mut nn = at_namenode_phase(Phase::AwaitApRep);
    assert_eq!(
        nn.receive_ap_rep(&vec![0; MAX_CONTROL_TOKEN_BYTES + 1], NOW)
            .err(),
        Some(Failure::ControlTokenBounds)
    );
}
