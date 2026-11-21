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

#[test]
#[ignore = "requires a disposable MIT KDC with one client and service per AES type"]
fn isolated_mit_kdc_issues_tickets_for_each_aes_profile() {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::PathBuf;
    use std::time::{Instant, SystemTime};

    struct FixtureKdc {
        address: SocketAddr,
        deadline: Instant,
    }

    impl KdcIo for FixtureKdc {
        fn checkpoint(&self) -> Result<CheckedTime, Failure> {
            if Instant::now() >= self.deadline {
                return Err(Failure::Deadline);
            }
            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_err(|_| Failure::Clock)?;
            CheckedTime::new(now.as_secs() as i64, now.subsec_micros()).map_err(|_| Failure::Clock)
        }

        async fn exchange(&self, request: &[u8], limit: usize) -> Result<Vec<u8>, Failure> {
            self.checkpoint()?;
            let timeout = Duration::from_secs(1);
            let mut stream = TcpStream::connect_timeout(&self.address, timeout)
                .map_err(|_| Failure::Transport)?;
            stream
                .set_read_timeout(Some(timeout))
                .map_err(|_| Failure::Transport)?;
            stream
                .set_write_timeout(Some(timeout))
                .map_err(|_| Failure::Transport)?;
            let length = u32::try_from(request.len()).map_err(|_| Failure::Limit)?;
            stream
                .write_all(&length.to_be_bytes())
                .map_err(|_| Failure::Transport)?;
            stream.write_all(request).map_err(|_| Failure::Transport)?;
            let mut prefix = [0; 4];
            stream
                .read_exact(&mut prefix)
                .map_err(|_| Failure::Transport)?;
            let length = u32::from_be_bytes(prefix) as usize;
            if !(1..=limit).contains(&length) {
                return Err(Failure::Limit);
            }
            let mut reply = vec![0; length];
            stream
                .read_exact(&mut reply)
                .map_err(|_| Failure::Transport)?;
            self.checkpoint()?;
            Ok(reply)
        }
    }

    const REALM: &str = "PRISENA.TEST";
    let address: SocketAddr = std::env::var("PRISENA_TEST_KDC_ADDRESS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(address.ip().is_loopback());
    let directory = PathBuf::from(std::env::var_os("PRISENA_TEST_KDC_KEYTABS").unwrap());
    let io = FixtureKdc {
        address,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    let clients = [17, 18, 19, 20].map(|enctype| (enctype, format!("client{enctype}")));
    for (enctype, name) in clients
        .into_iter()
        .chain([(18, "client-no-preauth".into())])
    {
        let raw = std::fs::read(directory.join(format!("{name}.keytab"))).unwrap();
        let expected_client =
            prisena_hdfs_contract::Principal::from_parts(&[&name], REALM).unwrap();
        let selected = super::confirm_keytab(&expected_client, &raw).unwrap();
        assert_eq!(selected.enctype, enctype);
        let inventory = super::keytab::parse_keytab_v2(&raw).unwrap();
        let selected_key = inventory.entry(selected.selected_ordinal).unwrap();
        let keys = [KeytabKey {
            enctype,
            bytes: selected_key.key_bytes(),
        }];
        let client = Principal::new(1, [name.as_str()], REALM);
        let service = Principal::new(
            2,
            [format!("nn{enctype}"), "node.prisena.test".into()],
            REALM,
        );
        let tickets = run(stock::acquire(
            &io,
            &client,
            &service,
            selected.current_kvno,
            &keys,
            Duration::from_secs(600),
        ))
        .unwrap_or_else(|reason| panic!("enctype {enctype} acquisition failed: {reason}"));
        assert_eq!(tickets.tgt_session_enctype(), 18);
        assert_eq!(tickets.service_enctype(), enctype);
        assert_eq!(tickets.service_session_enctype(), enctype);
        assert!(tickets.expires_at() > io.checkpoint().unwrap().seconds());

        let wrong_bytes = [0; 32];
        let wrong_keys = [KeytabKey {
            enctype,
            bytes: &wrong_bytes[..selected.key_bytes],
        }];
        let rejected = run(stock::acquire(
            &io,
            &client,
            &service,
            selected.current_kvno,
            &wrong_keys,
            Duration::from_secs(600),
        ));
        assert_eq!(rejected.err(), Some(Failure::ClientRejected));

        let missing = Principal::new(2, ["missing", "node.prisena.test"], REALM);
        let rejected = run(stock::acquire(
            &io,
            &client,
            &missing,
            selected.current_kvno,
            &keys,
            Duration::from_secs(600),
        ));
        assert_eq!(rejected.err(), Some(Failure::ServiceUnknown));
    }
}
