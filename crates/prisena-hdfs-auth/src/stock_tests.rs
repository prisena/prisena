use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use krb5::Principal;
use krb5::stock::{self, CheckedTime, Failure, KdcIo, KeytabKey, MAX_MESSAGE_BYTES};

enum Reply {
    TransportFailure,
    TooLarge,
    Error { code: u8, realm: &'static str },
}

struct ScriptedKdc {
    reply: Reply,
    exchanges: AtomicUsize,
}

impl ScriptedKdc {
    fn new(reply: Reply) -> Self {
        Self {
            reply,
            exchanges: AtomicUsize::new(0),
        }
    }
}

impl KdcIo for ScriptedKdc {
    fn checkpoint(&self) -> Result<CheckedTime, Failure> {
        Ok(CheckedTime::new(1_790_000_000, 0).unwrap())
    }

    async fn exchange(&self, request: &[u8], max_reply_bytes: usize) -> Result<Vec<u8>, Failure> {
        assert_eq!(self.exchanges.fetch_add(1, Ordering::Relaxed), 0);
        assert_eq!(request[0], 0x6a);
        assert_eq!(max_reply_bytes, MAX_MESSAGE_BYTES);
        match self.reply {
            Reply::TransportFailure => Err(Failure::Transport),
            Reply::TooLarge => Ok(vec![0; max_reply_bytes + 1]),
            Reply::Error { code, realm } => Ok(krb_error(code, realm)),
        }
    }
}

fn tlv(tag: u8, bytes: &[u8]) -> Vec<u8> {
    assert!(bytes.len() < 128);
    let mut result = vec![tag, bytes.len() as u8];
    result.extend_from_slice(bytes);
    result
}

fn field(index: u8, tag: u8, bytes: &[u8]) -> Vec<u8> {
    tlv(0xa0 + index, &tlv(tag, bytes))
}

fn krb_error(code: u8, realm: &str) -> Vec<u8> {
    let components = [tlv(0x1b, b"krbtgt"), tlv(0x1b, realm.as_bytes())].concat();
    let server = [field(0, 2, &[2]), field(1, 0x30, &components)].concat();
    let error = [
        field(0, 2, &[5]),
        field(1, 2, &[30]),
        field(4, 0x18, b"20261121120000Z"),
        field(5, 2, &[0]),
        field(6, 2, &[code]),
        field(9, 0x1b, realm.as_bytes()),
        field(10, 0x30, &server),
        field(11, 0x1b, b"fixture diagnostic"),
        field(12, 4, b"opaque"),
    ]
    .concat();
    tlv(0x7e, &tlv(0x30, &error))
}

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("scripted KDC should complete synchronously"),
    }
}

#[test]
fn each_aes_key_can_dispatch_and_fixed_transport_failures_survive() {
    let client = Principal::new(1, ["client"], "EXAMPLE.TEST");
    let service = Principal::new(2, ["nn", "host"], "EXAMPLE.TEST");
    for (enctype, width) in [(17, 16), (18, 32), (19, 16), (20, 32)] {
        let io = ScriptedKdc::new(Reply::TransportFailure);
        let keys = [KeytabKey {
            enctype,
            bytes: &[0xaa; 32][..width],
        }];
        let result = run(stock::acquire(
            &io,
            &client,
            &service,
            7,
            &keys,
            Duration::from_secs(600),
        ));
        assert_eq!(result.err(), Some(Failure::Transport));
        assert_eq!(io.exchanges.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn invalid_stock_service_groups_do_not_reach_the_kdc() {
    let client = Principal::new(1, ["client"], "EXAMPLE.TEST");
    let service = Principal::new(2, ["hdfs", "node"], "EXAMPLE.TEST");
    let oversized: Vec<_> = (0..9)
        .map(|index| {
            Principal::new(
                2,
                ["hdfs".to_owned(), format!("node{index}")],
                "EXAMPLE.TEST",
            )
        })
        .collect();
    let keys = [KeytabKey {
        enctype: 20,
        bytes: &[0x42; 32],
    }];
    for services in [
        Vec::new(),
        vec![service.clone(), service],
        oversized,
        vec![Principal::new(2, ["hdfs", "foreign"], "FOREIGN.TEST")],
    ] {
        let io = ScriptedKdc::new(Reply::TransportFailure);
        let result = run(stock::acquire_services(
            &io,
            &client,
            &services,
            1,
            &keys,
            Duration::from_secs(60),
        ));
        assert_eq!(result.err(), Some(Failure::Policy));
        assert_eq!(io.exchanges.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn classifies_exact_kdc_errors_and_refuses_foreign_or_oversized_replies() {
    let client = Principal::new(1, ["client"], "EXAMPLE.TEST");
    let service = Principal::new(2, ["nn", "host"], "EXAMPLE.TEST");
    let keys = [KeytabKey {
        enctype: 18,
        bytes: &[0xaa; 32],
    }];
    for (reply, expected) in [
        (
            Reply::Error {
                code: 24,
                realm: "EXAMPLE.TEST",
            },
            Failure::ClientRejected,
        ),
        (
            Reply::Error {
                code: 14,
                realm: "EXAMPLE.TEST",
            },
            Failure::Encryption,
        ),
        (
            Reply::Error {
                code: 37,
                realm: "EXAMPLE.TEST",
            },
            Failure::Clock,
        ),
        (
            Reply::Error {
                code: 24,
                realm: "FOREIGN.TEST",
            },
            Failure::Protocol,
        ),
        (
            Reply::Error {
                code: 25,
                realm: "EXAMPLE.TEST",
            },
            Failure::Protocol,
        ),
        (Reply::TooLarge, Failure::Limit),
    ] {
        let io = ScriptedKdc::new(reply);
        let result = run(stock::acquire(
            &io,
            &client,
            &service,
            7,
            &keys,
            Duration::from_secs(600),
        ));
        assert_eq!(result.err(), Some(expected));
        assert_eq!(io.exchanges.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn rejects_invalid_acquisition_before_dispatching_key_material() {
    let client = Principal::new(1, ["client"], "EXAMPLE.TEST");
    let service = Principal::new(2, ["nn", "host"], "EXAMPLE.TEST");
    let foreign_service = Principal::new(2, ["nn", "host"], "FOREIGN.TEST");
    let io = ScriptedKdc::new(Reply::TransportFailure);
    let key = || KeytabKey {
        enctype: 19,
        bytes: &[0xaa; 16],
    };
    for (chosen_service, keys) in [
        (&foreign_service, vec![key()]),
        (&service, vec![key(), key()]),
        (
            &service,
            vec![KeytabKey {
                enctype: 19,
                bytes: &[0xaa; 32],
            }],
        ),
    ] {
        let result = run(stock::acquire(
            &io,
            &client,
            chosen_service,
            7,
            &keys,
            Duration::from_secs(600),
        ));
        assert_eq!(result.err(), Some(Failure::Policy));
    }
    assert_eq!(io.exchanges.load(Ordering::Relaxed), 0);
}

#[tokio::test]
#[ignore = "requires a disposable MIT KDC with one client and service per AES type"]
async fn isolated_mit_kdc_issues_tickets_for_each_aes_profile() {
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::time::{Instant, SystemTime};

    use prisena_hdfs_contract::{
        DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, HdfsConnectionConfigV2,
        MinimumProtectionV2, NameNodeInputV2,
    };
    use prisena_hdfs_nn::{Cancellation, Operation, OperationLimits};
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;
    use tokio::task::JoinSet;

    use crate::{AcquisitionFailure, BoundKeytab, KdcPeer, acquire, confirm_keytab, keytab};

    const REALM: &str = "PRISENA.TEST";
    const BINDING: &str = "fixture.binding";
    const LIFETIME: Duration = Duration::from_secs(600);

    fn config(
        endpoints: &[EndpointInput<'_>],
        client: &str,
        service: &str,
    ) -> HdfsConnectionConfigV2 {
        HdfsConnectionConfigV2::new(
            HdfsAuthenticationInputV2::Kerberos {
                realm: REALM,
                client_principal: &format!("{client}@{REALM}"),
                kdc_endpoints: endpoints,
            },
            &[NameNodeInputV2 {
                endpoint: EndpointInput {
                    host: "node.prisena.test",
                    port: 8020,
                },
                service_principal: Some(&format!("{service}/node.prisena.test@{REALM}")),
            }],
            MinimumProtectionV2::FollowCluster,
            DataNodeAddressModeV2::Ip,
            None,
            &[],
        )
        .unwrap()
    }

    fn operation() -> Operation {
        Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(10),
                logical_requests: 9,
                physical_attempts: 64,
                source_bytes: 0,
                wire_bytes: 256 * 1024,
            },
            Cancellation::default(),
        )
    }

    let address: SocketAddr = std::env::var("PRISENA_TEST_KDC_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(address.ip(), std::net::Ipv4Addr::LOCALHOST);
    let directory = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    // Four endpoints close each new connection to force a complete ordered pass.
    let mut unavailable = JoinSet::new();
    let mut ports = Vec::new();
    for _ in 0..4 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        ports.push(listener.local_addr().unwrap().port());
        unavailable.spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let length = stream.read_u32().await.unwrap() as usize;
                assert!(length <= MAX_MESSAGE_BYTES);
                stream.read_exact(&mut vec![0; length]).await.unwrap();
            }
        });
    }
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoints: Vec<_> = ports
        .into_iter()
        .chain([address.port(), unused.local_addr().unwrap().port()])
        .map(|port| EndpointInput {
            host: "127.0.0.1",
            port,
        })
        .collect();
    let clients = [17, 18, 19, 20].map(|enctype| {
        (
            format!("client{enctype}"),
            format!("nn{enctype}"),
            enctype,
            enctype,
            enctype,
            3,
        )
    });
    for (name, service_name, client_enctype, ticket_enctype, session_enctype, rounds) in
        clients.into_iter().chain([
            ("client-no-preauth".into(), "nn18".into(), 18, 18, 18, 2),
            ("client-no-preauth".into(), "nn-mixed".into(), 18, 20, 17, 2),
        ])
    {
        let raw = std::fs::read(directory.join(format!("{name}.keytab"))).unwrap();
        let expected_client =
            prisena_hdfs_contract::Principal::from_parts(&[&name], REALM).unwrap();
        let selected = confirm_keytab(&expected_client, &raw).unwrap();
        assert_eq!(selected.enctype, client_enctype);
        let service = config(&endpoints, &name, &service_name);
        let mut sign_in = operation();
        let acquired = acquire(
            &service,
            BINDING,
            BoundKeytab {
                binding_id: BINDING,
                bytes: &raw,
            },
            &mut sign_in,
            LIFETIME,
        )
        .await
        .unwrap_or_else(|reason| panic!("enctype {client_enctype} acquisition failed: {reason}"));
        assert_eq!(acquired.binding_id(), BINDING);
        assert_eq!(
            acquired.answering_kdc(),
            KdcPeer {
                endpoint_ordinal: 5,
                address
            }
        );
        assert_eq!(acquired.tickets().tgt_session_enctype(), 18);
        assert_eq!(acquired.tickets().service_enctype(), ticket_enctype);
        assert_eq!(
            acquired.tickets().service_session_enctype(),
            session_enctype
        );
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let now = CheckedTime::new(now.as_secs() as i64, now.subsec_micros()).unwrap();
        assert!(acquired.tickets().expires_at() > now.seconds());
        assert_eq!(sign_in.usage().logical_requests, rounds);
        assert_eq!(sign_in.usage().physical_attempts, 4 + rounds);
        assert_eq!(sign_in.usage().source_bytes, 0);
        let client = Principal::new(1, [name.as_str()], REALM);
        let service_principal =
            Principal::new(2, [service_name.clone(), "node.prisena.test".into()], REALM);
        let acceptor =
            krb5::Keytab::load(directory.join(format!("{service_name}.keytab"))).unwrap();
        assert_stock_gss(
            acquired.tickets(),
            &client,
            &service_principal,
            &acceptor,
            now,
            session_enctype,
        );
        assert_sasl_layers(
            acquired.tickets(),
            &client,
            &service_principal,
            &acceptor,
            now,
        );

        let inventory = keytab::parse_keytab_v2(&raw).unwrap();
        let selected_key = inventory.entry(selected.selected_ordinal).unwrap();
        let key_offset = selected_key.key_bytes().as_ptr().addr() - raw.as_ptr().addr();
        let mut wrong_keytab = raw.clone();
        wrong_keytab[key_offset] ^= 1;
        let mut invalid = operation();
        let rejected = acquire(
            &service,
            BINDING,
            BoundKeytab {
                binding_id: BINDING,
                bytes: &wrong_keytab,
            },
            &mut invalid,
            LIFETIME,
        )
        .await;
        assert_eq!(
            rejected.err(),
            Some(AcquisitionFailure::Kdc(Failure::ClientRejected))
        );
        assert_eq!(invalid.usage().physical_attempts, 4 + rounds - 1);

        let missing = config(&endpoints, &name, "missing");
        let mut unknown_service = operation();
        let rejected = acquire(
            &missing,
            BINDING,
            BoundKeytab {
                binding_id: BINDING,
                bytes: &raw,
            },
            &mut unknown_service,
            LIFETIME,
        )
        .await;
        assert_eq!(
            rejected.err(),
            Some(AcquisitionFailure::Kdc(Failure::ServiceUnknown))
        );
        assert_eq!(unknown_service.usage().physical_attempts, 4 + rounds);
    }
    unavailable.shutdown().await;
}

fn assert_stock_gss(
    tickets: &stock::Tickets,
    client: &Principal,
    service: &Principal,
    keytab: &krb5::Keytab,
    now: CheckedTime,
    enctype: i32,
) {
    let (exchange, request) = tickets.start_name_node_gss(client, service, now).unwrap();
    let (acceptor, reply) = krb5::KerberosContext::accept_token(keytab, &request).unwrap();
    assert_eq!(acceptor.client_principal, client.to_string());
    assert_eq!(acceptor.service_principal, service.to_string());
    let initiator = exchange.accept(&reply, now).unwrap();
    let initiator_tokens = initiator.tokens_at(now).unwrap();
    let acceptor_tokens = acceptor.per_message_tokens().unwrap();
    let profile = initiator_tokens.crypto().enctype();
    assert_eq!(profile.as_i32(), enctype);
    let integrity = initiator_tokens
        .emit_wrap_unsealed(initiator.send_sequence(), b"test", 0)
        .unwrap();
    assert_eq!(
        acceptor_tokens
            .verify_wrap_unsealed(&integrity)
            .unwrap()
            .message,
        b"test"
    );
    let privacy = acceptor_tokens
        .emit_wrap(initiator.receive_sequence(), b"test")
        .unwrap();
    assert_eq!(initiator_tokens.unwrap(&privacy).unwrap().message, b"test");
    assert_eq!(integrity.len(), 16 + 4 + profile.checksum_len());
    assert_eq!(privacy.len(), 32 + 4 + profile.overhead());

    let expired = CheckedTime::new(tickets.expires_at(), 0).unwrap();
    assert_eq!(
        tickets.start_name_node_gss(client, service, expired).err(),
        Some(Failure::Clock)
    );
    assert_eq!(initiator.tokens_at(expired).err(), Some(Failure::Clock));
    let foreign = Principal::new(2, ["nn", "unrelated.prisena.test"], &service.realm);
    assert_eq!(
        tickets.start_name_node_gss(client, &foreign, now).err(),
        Some(Failure::Protocol)
    );

    let (fresh, _) = tickets.start_name_node_gss(client, service, now).unwrap();
    assert_eq!(fresh.accept(&reply, now).err(), Some(Failure::Protocol));

    let (late, request) = tickets.start_name_node_gss(client, service, now).unwrap();
    let (_, reply) = krb5::KerberosContext::accept_token(keytab, &request).unwrap();
    assert_eq!(late.accept(&reply, expired).err(), Some(Failure::Clock));

    let (terminal, request) = tickets.start_name_node_gss(client, service, now).unwrap();
    let (_, reply) = krb5::KerberosContext::accept_token(keytab, &request).unwrap();
    let mut trailing = reply;
    trailing.push(0);
    assert_eq!(
        terminal.accept(&trailing, now).err(),
        Some(Failure::Protocol)
    );
}

fn assert_sasl_layers(
    tickets: &stock::Tickets,
    client: &Principal,
    service: &Principal,
    keytab: &krb5::Keytab,
    now: CheckedTime,
) {
    use prisena_hdfs_contract::MinimumProtectionV2;
    use prisena_hdfs_nn::sasl::{NameNodeProtection, SaslFailure, select_layer};

    let establish = || {
        let (exchange, request) = tickets.start_name_node_gss(client, service, now).unwrap();
        let (acceptor, reply) = krb5::KerberosContext::accept_token(keytab, &request).unwrap();
        (exchange.accept(&reply, now).unwrap(), acceptor)
    };
    for (offer, protection, minimum) in [
        (
            [1, 1, 0, 0],
            NameNodeProtection::Authentication,
            MinimumProtectionV2::FollowCluster,
        ),
        (
            [3, 0, 1, 0],
            NameNodeProtection::Integrity,
            MinimumProtectionV2::IntegrityRequired,
        ),
        (
            [7, 0, 1, 0],
            NameNodeProtection::Privacy,
            MinimumProtectionV2::PrivacyRequired,
        ),
    ] {
        let (context, acceptor) = establish();
        let send = context.send_sequence();
        let receive = context.receive_sequence();
        let peer = acceptor.per_message_tokens().unwrap();
        let offer = peer.emit_wrap_unsealed(receive, &offer, 0).unwrap();
        let (pending, selection) = select_layer(context, &offer, minimum, now).unwrap();
        let selected = peer.verify_wrap_unsealed(&selection).unwrap();
        assert_eq!(selected.seq, send);
        assert_eq!(selected.message[0], protection as u8);
        let mut layer = pending.confirm(&[0x10, 0], now).unwrap();
        assert_eq!(layer.protection().unwrap(), protection);
        if protection == NameNodeProtection::Authentication {
            assert_eq!(selected.message, [1, 0, 0, 0]);
            assert_eq!(layer.limits().unwrap(), None);
            layer.checkpoint(now).unwrap();
            let expired = CheckedTime::new(tickets.expires_at(), 0).unwrap();
            assert_eq!(
                layer.checkpoint(expired),
                Err(SaslFailure::CredentialExpired)
            );
            assert_eq!(layer.checkpoint(now), Err(SaslFailure::Closed));
            continue;
        }
        let limits = layer.limits().unwrap().unwrap();
        let overhead = match protection {
            NameNodeProtection::Integrity => 16 + peer.crypto().enctype().checksum_len(),
            NameNodeProtection::Privacy => 32 + peer.crypto().enctype().overhead(),
            NameNodeProtection::Authentication => unreachable!(),
        };
        assert_eq!(limits.send_plaintext, 256 - overhead);
        assert_eq!(limits.receive_token, 1024 * 1024 + overhead);
        assert_eq!(
            &selected.message[1..],
            &(limits.receive_token as u32).to_be_bytes()[1..]
        );
        let sent = vec![b's'; limits.send_plaintext];
        let request = layer.wrap(&sent, now).unwrap();
        assert_eq!(request.len(), 256);
        let received = vec![b'r'; 1024 * 1024];
        let (verified, reply) = if protection == NameNodeProtection::Integrity {
            (
                peer.verify_wrap_unsealed(&request).unwrap(),
                peer.emit_wrap_unsealed(receive + 1, &received, 0).unwrap(),
            )
        } else {
            (
                peer.unwrap(&request).unwrap(),
                peer.emit_wrap(receive + 1, &received).unwrap(),
            )
        };
        assert_eq!(verified.seq, send + 1);
        assert_eq!(verified.message, sent);
        assert_eq!(reply.len(), limits.receive_token);
        assert_eq!(
            layer.unwrap(&reply, now).unwrap().as_slice(),
            received.as_slice()
        );
        if protection == NameNodeProtection::Integrity {
            let mut oversized = reply;
            oversized.push(0);
            assert_eq!(layer.unwrap(&oversized, now), Err(SaslFailure::RecordLimit));
        } else {
            assert_eq!(layer.unwrap(&reply, now), Err(SaslFailure::Protocol));
        }
        assert_eq!(layer.checkpoint(now), Err(SaslFailure::Closed));
    }

    let (context, acceptor) = establish();
    let peer = acceptor.per_message_tokens().unwrap();
    let offer = peer
        .emit_wrap_unsealed(context.receive_sequence(), &[1, 1, 0, 0], 0)
        .unwrap();
    assert_eq!(
        select_layer(context, &offer, MinimumProtectionV2::PrivacyRequired, now).err(),
        Some(SaslFailure::ProtectionInsufficient(
            NameNodeProtection::Authentication
        ))
    );
    let (context, acceptor) = establish();
    let peer = acceptor.per_message_tokens().unwrap();
    let offer = peer
        .emit_wrap_unsealed(context.receive_sequence(), &[7, 0, 1, 0], 0)
        .unwrap();
    let (pending, _) =
        select_layer(context, &offer, MinimumProtectionV2::FollowCluster, now).unwrap();
    assert_eq!(
        pending.confirm(&[0x10, 3], now).err(),
        Some(SaslFailure::Protocol)
    );
}
