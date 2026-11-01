//! Finite in-memory KDC test peer. Only fictitious material is constructed here.
//! The production nonce is read from each request, never replaced or predicted.
//! Fixed cases and assertions are independent of provider crypto randomness.

use krb5::checked::CheckedTime;
use krb5::host::{ExchangeAllowance, HostFailure, HostIo, HostResult};
use krb5::{Key, Principal};
use std::future::poll_fn;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU8, AtomicUsize, Ordering};
use std::task::Poll;

pub(super) const NOW: i64 = 1_700_000_000;
pub(super) const LONG_TERM_KEY: [u8; 32] = [0x41; 32];
pub(super) const TGT_KEY: [u8; 32] = [0x51; 32];
pub(super) const SERVICE_KEY: [u8; 32] = [0x61; 32];
pub(super) const OTHER_KEY: [u8; 32] = [0x71; 32];
pub(super) const TICKET_CIPHER: [u8; 40] = [0x6b; 40];
pub(super) const PRIVATE_PEER_TEXT: &str = "fictitious-peer-private-detail";

pub(super) fn tlv(tag: u8, bytes: &[u8]) -> Vec<u8> {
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

pub(super) fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}

pub(super) fn field(index: u8, bytes: Vec<u8>) -> Vec<u8> {
    tlv(0xa0 | index, &bytes)
}

pub(super) fn int(value: u32) -> Vec<u8> {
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

fn encrypted(enctype: u32, kvno: u32, bytes: &[u8]) -> Vec<u8> {
    seq(&[
        field(0, int(enctype)),
        field(1, int(kvno)),
        field(2, tlv(4, bytes)),
    ])
}

fn client() -> Principal {
    Principal::new(1, ["reader"], "PRISENA.TEST")
}

fn service(tgs: bool) -> Principal {
    if tgs {
        Principal::new(1, ["nn", "fixture.test"], "PRISENA.TEST")
    } else {
        Principal::krbtgt("PRISENA.TEST")
    }
}

// This reader consumes only locally generated requests. It has no production
// parsing/transport role and returns no request bytes to diagnostics.
fn take(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let tag = bytes[0];
    let first = bytes[1];
    let (header, length) = if first < 128 {
        (2, usize::from(first))
    } else {
        let count = usize::from(first & 0x7f);
        let length = bytes[2..2 + count]
            .iter()
            .fold(0usize, |n, byte| n * 256 + usize::from(*byte));
        (2 + count, length)
    };
    (
        tag,
        &bytes[header..header + length],
        &bytes[header + length..],
    )
}

fn contents(bytes: &[u8], expected: u8) -> &[u8] {
    let (tag, body, rest) = take(bytes);
    assert_eq!(tag, expected);
    assert!(rest.is_empty());
    body
}

fn member(mut fields: &[u8], index: u8) -> &[u8] {
    loop {
        assert!(!fields.is_empty(), "test peer requires a request field");
        let (tag, value, rest) = take(fields);
        if tag == 0xa0 | index {
            return value;
        }
        fields = rest;
    }
}

fn request_facts(request: &[u8]) -> (bool, u32) {
    let tgs = request[0] == 0x6c;
    let outer = contents(contents(request, if tgs { 0x6c } else { 0x6a }), 0x30);
    let body = contents(member(outer, 4), 0x30);
    assert_eq!(member(body, 8), seq(&[int(20)]));
    assert_eq!(member(body, 3), name(&service(tgs)));
    assert_eq!(member(body, 2), tlv(0x1b, b"PRISENA.TEST"));
    if !tgs {
        assert_eq!(member(body, 1), name(&client()));
    }
    let nonce = contents(member(body, 7), 2)
        .iter()
        .fold(0u32, |n, byte| n * 256 + u32::from(*byte));
    (tgs, nonce)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Mutation {
    None,
    Client,
    ClientRealm,
    WrongPhase,
    MissingClient,
    TicketService,
    TicketRealm,
    MissingService,
    Referral,
    TicketEnctype(u32),
    ReplyEnctype(u32),
    SessionEnctype(u32),
    ShortSessionKey,
    InnerService,
    InnerRealm,
    Nonce,
    Expired,
    FutureStart,
    Flags,
    RenewTill,
    Renewable,
    ChangedCipher,
    WrongKeyVersion,
}

fn reply(tgs: bool, nonce: u32, mutation: Mutation) -> Vec<u8> {
    let mut client = client();
    let mut ticket_service = service(tgs);
    let mut inner_service = service(tgs);
    let mut ticket_enctype = 20;
    let mut reply_enctype = 20;
    let mut session_enctype = 20;
    let mut nonce = nonce;
    match mutation {
        Mutation::Client => client.components[0] = "other-reader".into(),
        Mutation::ClientRealm => client.realm = "OTHER.TEST".into(),
        Mutation::TicketService => ticket_service.components[0] = "other-service".into(),
        Mutation::TicketRealm => ticket_service.realm = "OTHER.TEST".into(),
        Mutation::Referral => {
            ticket_service = Principal::new(1, ["krbtgt", "OTHER.TEST"], "PRISENA.TEST")
        }
        Mutation::TicketEnctype(enctype) => ticket_enctype = enctype,
        Mutation::ReplyEnctype(enctype) => reply_enctype = enctype,
        Mutation::SessionEnctype(enctype) => session_enctype = enctype,
        Mutation::InnerService => inner_service.components[0] = "other-service".into(),
        Mutation::InnerRealm => inner_service.realm = "OTHER.TEST".into(),
        Mutation::Nonce => nonce ^= 1,
        _ => {}
    }
    let session_key = if tgs { &SERVICE_KEY } else { &TGT_KEY };
    let session_key = if matches!(mutation, Mutation::ShortSessionKey) {
        &session_key[..31]
    } else {
        &session_key[..]
    };
    let mut inner = vec![
        field(
            0,
            seq(&[
                field(0, int(session_enctype)),
                field(1, tlv(4, session_key)),
            ]),
        ),
        field(1, seq(&[])),
        field(2, int(nonce)),
        field(
            4,
            tlv(
                3,
                if matches!(mutation, Mutation::Flags) {
                    &[0, 0x40, 0, 0, 0]
                } else if matches!(mutation, Mutation::Renewable) {
                    &[0, 0, 0x80, 0, 0]
                } else {
                    &[0; 5]
                },
            ),
        ),
        field(5, tlv(0x18, b"20231114221320Z")),
    ];
    if matches!(mutation, Mutation::FutureStart) {
        inner.push(field(6, tlv(0x18, b"20231114221321Z")));
    }
    inner.push(field(
        7,
        tlv(
            0x18,
            if matches!(mutation, Mutation::Expired) {
                b"20231114221320Z"
            } else {
                b"20231114231320Z"
            },
        ),
    ));
    if matches!(mutation, Mutation::RenewTill) {
        inner.push(field(8, tlv(0x18, b"20231114231320Z")));
    }
    inner.extend([
        field(9, tlv(0x1b, inner_service.realm.as_bytes())),
        field(10, name(&inner_service)),
    ]);
    let reply_key = if matches!(mutation, Mutation::WrongKeyVersion) {
        &OTHER_KEY
    } else if tgs {
        &TGT_KEY
    } else {
        &LONG_TERM_KEY
    };
    let mut cipher = Key::new(20, reply_key.to_vec())
        .unwrap()
        .encrypt(
            if tgs { 8 } else { 3 },
            &tlv(if tgs { 0x7a } else { 0x79 }, &seq(&inner)),
        )
        .unwrap();
    if matches!(mutation, Mutation::ChangedCipher) {
        *cipher.last_mut().unwrap() ^= 1;
    }
    let mut ticket_fields = vec![
        field(0, int(5)),
        field(1, tlv(0x1b, ticket_service.realm.as_bytes())),
    ];
    if !matches!(mutation, Mutation::MissingService) {
        ticket_fields.push(field(2, name(&ticket_service)));
    }
    ticket_fields.push(field(3, encrypted(ticket_enctype, 1, &TICKET_CIPHER)));
    let mut outer = vec![
        field(0, int(5)),
        field(1, int(if tgs { 13 } else { 11 })),
        field(3, tlv(0x1b, client.realm.as_bytes())),
    ];
    if !matches!(mutation, Mutation::MissingClient) {
        outer.push(field(4, name(&client)));
    }
    outer.extend([
        field(5, tlv(0x61, &seq(&ticket_fields))),
        field(
            6,
            encrypted(
                reply_enctype,
                if matches!(mutation, Mutation::WrongKeyVersion) {
                    2
                } else {
                    1
                },
                &cipher,
            ),
        ),
    ]);
    let reply_is_tgs = if matches!(mutation, Mutation::WrongPhase) {
        !tgs
    } else {
        tgs
    };
    tlv(if reply_is_tgs { 0x6d } else { 0x6b }, &seq(&outer))
}

pub(super) fn krb_error(code: u32, enctypes: Option<&[u32]>) -> Vec<u8> {
    krb_error_for(false, code, enctypes, true)
}

pub(super) fn minimal_preauth_failed(tgs: bool) -> Vec<u8> {
    krb_error_for(tgs, 24, None, false)
}

fn krb_error_for(tgs: bool, code: u32, enctypes: Option<&[u32]>, details: bool) -> Vec<u8> {
    let service = service(tgs);
    let mut fields = vec![
        field(0, int(5)),
        field(1, int(30)),
        field(4, tlv(0x18, b"20231114221320Z")),
        field(5, int(0)),
        field(6, int(code)),
    ];
    if details {
        fields.extend([
            field(7, tlv(0x1b, b"PRISENA.TEST")),
            field(8, name(&client())),
        ]);
    }
    fields.extend([
        field(9, tlv(0x1b, b"PRISENA.TEST")),
        field(10, name(&service)),
    ]);
    if details {
        fields.push(field(11, tlv(0x1b, PRIVATE_PEER_TEXT.as_bytes())));
    }
    if let Some(enctypes) = enctypes {
        let info = seq(&enctypes
            .iter()
            .map(|enctype| seq(&[field(0, int(*enctype))]))
            .collect::<Vec<_>>());
        let methods = seq(&[seq(&[field(1, int(19)), field(2, tlv(4, &info))])]);
        fields.push(field(12, tlv(4, &methods)));
    }
    tlv(0x7e, &seq(&fields))
}

pub(super) enum Step {
    Reply(Mutation),
    Bytes(Vec<u8>),
    IoFailure(HostFailure),
}

pub(super) struct TestReply {
    bytes: Vec<u8>,
    live: Arc<AtomicUsize>,
}
impl AsRef<[u8]> for TestReply {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl Drop for TestReply {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

struct ExchangeGuard<'a>(&'a AtomicUsize);
impl Drop for ExchangeGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) struct TestIo {
    steps: Vec<Step>,
    pub calls: AtomicUsize,
    pub active: AtomicUsize,
    pub live_replies: Arc<AtomicUsize>,
    pub request_bytes: AtomicUsize,
    pub reply_bytes: AtomicUsize,
    pub now: AtomicI64,
    pub signal: AtomicU8,
    pub hold_at: usize,
}
impl TestIo {
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            calls: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            live_replies: Arc::default(),
            request_bytes: AtomicUsize::new(0),
            reply_bytes: AtomicUsize::new(0),
            now: AtomicI64::new(NOW),
            signal: AtomicU8::new(0),
            hold_at: 0,
        }
    }
    fn control(&self) -> HostResult<()> {
        match self.signal.load(Ordering::SeqCst) {
            0 => Ok(()),
            1 => Err(HostFailure::Canceled),
            _ => Err(HostFailure::Deadline),
        }
    }
    pub fn assert_idle(&self) {
        assert_eq!(self.active.load(Ordering::SeqCst), 0);
        assert_eq!(self.live_replies.load(Ordering::SeqCst), 0);
    }
}
impl HostIo for TestIo {
    type Reply = TestReply;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        self.control()?;
        CheckedTime::new(self.now.load(Ordering::SeqCst), 0).map_err(|_| HostFailure::Clock)
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<TestReply> {
        self.control()?;
        let ordinal = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(allowance.ordinal, ordinal);
        assert!(allowance.max_reply_bytes <= 64 * 1024);
        self.request_bytes
            .fetch_add(request.len(), Ordering::SeqCst);
        let (tgs, nonce) = request_facts(request);
        self.active.fetch_add(1, Ordering::SeqCst);
        let _guard = ExchangeGuard(&self.active);
        if self.hold_at == ordinal {
            return poll_fn(|_| match self.control() {
                Ok(()) => Poll::Pending,
                Err(failure) => Poll::Ready(Err(failure)),
            })
            .await;
        }
        let step = self.steps.get(ordinal - 1).or_else(|| self.steps.last());
        let bytes = match step {
            Some(Step::Reply(mutation)) => reply(tgs, nonce, *mutation),
            Some(Step::Bytes(bytes)) => bytes.clone(),
            Some(Step::IoFailure(failure)) => return Err(*failure),
            None => return Err(HostFailure::Protocol),
        };
        self.reply_bytes.fetch_add(bytes.len(), Ordering::SeqCst);
        self.live_replies.fetch_add(1, Ordering::SeqCst);
        Ok(TestReply {
            bytes,
            live: Arc::clone(&self.live_replies),
        })
    }
}

// Borrow the test peer so its independent IO counters remain observable while
// the actual acquisition entry point requires the production refusal wrapper.
impl HostIo for &TestIo {
    type Reply = TestReply;

    fn checkpoint(&self) -> HostResult<CheckedTime> {
        <TestIo as HostIo>::checkpoint(self)
    }

    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<TestReply> {
        <TestIo as HostIo>::exchange(self, request, allowance).await
    }
}
