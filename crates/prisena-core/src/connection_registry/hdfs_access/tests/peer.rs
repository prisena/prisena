//! Deterministic in-process peer. Every key below is fictitious. The production
//! nonce is echoed from the request; no production random source is changed.
use super::*;
use krb5::host::{ExchangeAllowance, HostIo, HostResult};
use krb5::{Key, Principal};
pub(in crate::connection_registry::hdfs_access) const NOW: u64 = 1_700_000_000;
pub(in crate::connection_registry::hdfs_access) const KEY: [u8; 32] = [0x41; 32];
const TGT: [u8; 32] = [0x51; 32];
const SERVICE: [u8; 32] = [0x61; 32];
pub(in crate::connection_registry::hdfs_access) const PRIVATE_TEXT: &str =
    "fictitious-private-peer-detail";

pub(in crate::connection_registry::hdfs_access) fn tlv(tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut output = vec![tag];
    if bytes.len() < 128 {
        output.push(u8::try_from(bytes.len()).unwrap());
    } else {
        let encoded = bytes.len().to_be_bytes();
        let first = encoded.iter().position(|byte| *byte != 0).unwrap();
        output.push(0x80 | u8::try_from(encoded.len() - first).unwrap());
        output.extend_from_slice(&encoded[first..]);
    }
    output.extend_from_slice(bytes);
    output
}
pub(in crate::connection_registry::hdfs_access) fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}
pub(in crate::connection_registry::hdfs_access) fn field(index: u8, bytes: Vec<u8>) -> Vec<u8> {
    tlv(0xa0 | index, &bytes)
}
pub(in crate::connection_registry::hdfs_access) fn int(number: u32) -> Vec<u8> {
    let bytes = number.to_be_bytes();
    let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(3);
    let mut bytes = bytes[first..].to_vec();
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    tlv(2, &bytes)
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
fn encrypted(bytes: &[u8], enctype: u32) -> Vec<u8> {
    seq(&[
        field(0, int(enctype)),
        field(1, int(1)),
        field(2, tlv(4, bytes)),
    ])
}
fn service(tgs: bool) -> Principal {
    if tgs {
        Principal::new(1, ["nn", "fixture.test"], "PRISENA.TEST")
    } else {
        Principal::krbtgt("PRISENA.TEST")
    }
}
fn take(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let first = bytes[1];
    let (header, length) = if first < 128 {
        (2, usize::from(first))
    } else {
        let count = usize::from(first & 0x7f);
        (
            2 + count,
            bytes[2..2 + count]
                .iter()
                .fold(0, |n, b| n * 256 + usize::from(*b)),
        )
    };
    (
        bytes[0],
        &bytes[header..header + length],
        &bytes[header + length..],
    )
}
fn content(bytes: &[u8], tag: u8) -> &[u8] {
    let (actual, bytes, rest) = take(bytes);
    assert_eq!(actual, tag);
    assert!(rest.is_empty());
    bytes
}
fn member(mut bytes: &[u8], index: u8) -> &[u8] {
    loop {
        let (tag, value, rest) = take(bytes);
        if tag == 0xa0 | index {
            return value;
        }
        bytes = rest;
    }
}
#[derive(Clone, Copy)]
pub(in crate::connection_registry::hdfs_access) enum Case {
    Normal,
    Error(u32),
    NoncanonicalError(u32, Option<&'static str>),
    EmptyEnctypes,
    ForeignError(&'static str),
    Client,
    Realm,
    Service,
    Expired,
    WrongKey,
    Enctype,
}
fn reply(
    client: &Principal,
    tgs: bool,
    nonce: u32,
    case: Case,
    selected_service: &Principal,
) -> Vec<u8> {
    let mut client = client.clone();
    let mut service = selected_service.clone();
    match case {
        Case::Client => client.components[0] = "wrong-client".into(),
        Case::Realm => client.realm = "FOREIGN.TEST".into(),
        Case::Service => service.components[0] = "wrong-service".into(),
        _ => {}
    }
    let inner = seq(&[
        field(
            0,
            seq(&[
                field(0, int(20)),
                field(1, tlv(4, if tgs { &SERVICE } else { &TGT })),
            ]),
        ),
        field(1, seq(&[])),
        field(2, int(nonce)),
        field(4, tlv(3, &[0; 5])),
        field(5, tlv(0x18, b"20231114221320Z")),
        field(
            7,
            tlv(
                0x18,
                if matches!(case, Case::Expired) {
                    b"20231114221320Z"
                } else {
                    b"20231114221420Z"
                },
            ),
        ),
        field(9, tlv(0x1b, b"PRISENA.TEST")),
        field(10, name(&service)),
    ]);
    let key = if matches!(case, Case::WrongKey) {
        [0x71; 32]
    } else if tgs {
        TGT
    } else {
        KEY
    };
    let cipher = Key::new(20, key.to_vec())
        .unwrap()
        .encrypt(
            if tgs { 8 } else { 3 },
            &tlv(if tgs { 0x7a } else { 0x79 }, &inner),
        )
        .unwrap();
    let ticket = tlv(
        0x61,
        &seq(&[
            field(0, int(5)),
            field(1, tlv(0x1b, b"PRISENA.TEST")),
            field(2, name(&service)),
            field(3, encrypted(&[0x6b; 40], 20)),
        ]),
    );
    tlv(
        if tgs { 0x6d } else { 0x6b },
        &seq(&[
            field(0, int(5)),
            field(1, int(if tgs { 13 } else { 11 })),
            field(3, tlv(0x1b, client.realm.as_bytes())),
            field(4, name(&client)),
            field(5, ticket),
            field(
                6,
                encrypted(
                    &cipher,
                    if matches!(case, Case::Enctype) {
                        19
                    } else {
                        20
                    },
                ),
            ),
        ]),
    )
}
pub(in crate::connection_registry::hdfs_access) fn error_reply(
    client: &str,
    code: u32,
    empty: bool,
    foreign: Option<&str>,
    tgs: bool,
) -> Vec<u8> {
    let mut principal = Principal::new(1, [client], "PRISENA.TEST");
    let mut service = service(tgs);
    let mut realm = "PRISENA.TEST";
    match foreign {
        Some("client") => principal.components[0] = "wrong-client".into(),
        Some("service") => service.components[0] = "wrong-service".into(),
        Some("realm") => realm = "FOREIGN.TEST",
        _ => {}
    }
    let mut fields = vec![
        field(0, int(5)),
        field(1, int(30)),
        field(4, tlv(0x18, b"20231114221320Z")),
        field(5, int(0)),
        field(6, int(code)),
        field(7, tlv(0x1b, b"PRISENA.TEST")),
        field(8, name(&principal)),
        field(9, tlv(0x1b, realm.as_bytes())),
        field(10, name(&service)),
        field(11, tlv(0x1b, PRIVATE_TEXT.as_bytes())),
    ];
    if empty {
        fields.push(field(
            12,
            tlv(
                4,
                &seq(&[seq(&[field(1, int(19)), field(2, tlv(4, &seq(&[])))])]),
            ),
        ));
    }
    tlv(0x7e, &seq(&fields))
}
pub(in crate::connection_registry::hdfs_access) struct Peer {
    client: String,
    pub calls: AtomicUsize,
    pub hold_at: usize,
    pub hold_before_send_at: usize,
    dispatch: dispatch::DispatchState,
    pub preauth: bool,
    pub timestamp_requests: AtomicUsize,
    pub gate: Gate,
    pub case: Case,
    pub case_at: usize,
    allowed_services: Vec<Principal>,
    pub requested_services: Mutex<Vec<Principal>>,
}
impl Peer {
    pub fn new(client: &str) -> Self {
        Self {
            client: client.into(),
            calls: AtomicUsize::new(0),
            hold_at: 0,
            hold_before_send_at: 0,
            dispatch: dispatch::DispatchState::default(),
            preauth: false,
            timestamp_requests: AtomicUsize::new(0),
            gate: Gate::default(),
            case: Case::Normal,
            case_at: 1,
            allowed_services: vec![service(true)],
            requested_services: Mutex::new(Vec::new()),
        }
    }
    pub fn for_reader(client: &str) -> Self {
        let mut peer = Self::new(client);
        peer.allowed_services
            .push(Principal::new(1, ["dn", "fixture.test"], "PRISENA.TEST"));
        peer
    }
}
impl dispatch::TrackedIo for Peer {
    fn dispatch(&self) -> &dispatch::DispatchState {
        &self.dispatch
    }
}
impl HostIo for Peer {
    type Reply = Vec<u8>;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        Ok(CheckedTime::new(i64::try_from(NOW).unwrap(), 0).unwrap())
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<Self::Reply> {
        let ordinal = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        assert_eq!(ordinal, allowance.ordinal);
        if self.hold_before_send_at == ordinal {
            self.gate.wait().await;
        }
        let tgs = request[0] == 0x6c;
        let outer = content(content(request, if tgs { 0x6c } else { 0x6a }), 0x30);
        let body = content(member(outer, 4), 0x30);
        assert_eq!(member(body, 8), seq(&[int(20)]));
        let selected_service = if tgs {
            self.allowed_services
                .iter()
                .find(|service| member(body, 3) == name(service))
                .expect("only the finite configured service peers may be requested")
                .clone()
        } else {
            service(false)
        };
        assert_eq!(member(body, 3), name(&selected_service));
        self.requested_services
            .lock()
            .unwrap()
            .push(selected_service.clone());
        let client = Principal::new(1, [self.client.as_str()], "PRISENA.TEST");
        if !tgs {
            assert_eq!(member(body, 1), name(&client));
        }
        if self.preauth && !tgs {
            if ordinal == 1 {
                let reply = error_reply(&self.client, 25, false, None, false);
                let outer = content(content(&reply, 0x7e), 0x30);
                let methods = seq(&[seq(&[
                    field(1, int(19)),
                    field(2, tlv(4, &seq(&[seq(&[field(0, int(20))])]))),
                ])]);
                return Ok(tlv(
                    0x7e,
                    &tlv(0x30, &[outer, &field(12, tlv(4, &methods))].concat()),
                ));
            }
            assert_eq!(ordinal, 2);
            let mut methods = content(member(outer, 3), 0x30);
            let mut timestamp = false;
            while !methods.is_empty() {
                let (tag, method, rest) = take(methods);
                assert_eq!(tag, 0x30);
                if member(method, 1) == int(2) {
                    let encrypted = content(content(member(method, 2), 4), 0x30);
                    assert_eq!(member(encrypted, 0), int(20));
                    timestamp = true;
                }
                methods = rest;
            }
            assert!(timestamp, "second AS request must carry PA-ENC-TIMESTAMP");
            self.timestamp_requests.fetch_add(1, Ordering::SeqCst);
        }
        if classification::has_preauth_timestamp(request) {
            self.dispatch.preauth_sent();
        }
        let nonce = content(member(body, 7), 2)
            .iter()
            .fold(0u32, |n, b| n * 256 + u32::from(*b));
        if self.hold_at == ordinal {
            self.gate.wait().await;
        }
        let case = if ordinal == self.case_at {
            self.case
        } else {
            Case::Normal
        };
        Ok(match case {
            Case::Error(code) => error_reply(&self.client, code, false, None, tgs),
            Case::NoncanonicalError(code, foreign) => {
                let reply = error_reply(&self.client, code, false, foreign, tgs);
                let mut members = content(content(&reply, 0x7e), 0x30);
                let mut fields = Vec::new();
                while !members.is_empty() {
                    let (tag, value, rest) = take(members);
                    fields.extend(tlv(tag, if tag == 0xa5 { &[2, 2, 0, 5] } else { value }));
                    members = rest;
                }
                tlv(0x7e, &tlv(0x30, &fields))
            }
            Case::ForeignError(identity) => {
                error_reply(&self.client, 24, false, Some(identity), tgs)
            }
            Case::EmptyEnctypes => error_reply(&self.client, 25, true, None, tgs),
            _ => reply(&client, tgs, nonce, case, &selected_service),
        })
    }
}
pub(in crate::connection_registry::hdfs_access) fn payload(
    client: &str,
) -> NativeCredentialPayload {
    let mut entry = 1u16.to_be_bytes().to_vec();
    for part in ["PRISENA.TEST", client] {
        entry.extend_from_slice(&u16::try_from(part.len()).unwrap().to_be_bytes());
        entry.extend_from_slice(part.as_bytes());
    }
    entry.extend_from_slice(&1u32.to_be_bytes());
    entry.extend_from_slice(&u32::try_from(NOW).unwrap().to_be_bytes());
    entry.push(1);
    entry.extend_from_slice(&20u16.to_be_bytes());
    entry.extend_from_slice(&32u16.to_be_bytes());
    entry.extend_from_slice(&KEY);
    entry.extend_from_slice(&1u32.to_be_bytes());
    let mut raw = vec![5, 2];
    raw.extend_from_slice(&i32::try_from(entry.len()).unwrap().to_be_bytes());
    raw.extend(entry);
    NativeHdfsCredential::new(&format!("{client}@PRISENA.TEST"), Zeroizing::new(raw))
        .unwrap()
        .into_payload()
        .unwrap()
}
