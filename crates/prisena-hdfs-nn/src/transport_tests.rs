//! T-N1 transport regressions with fictitious credentials and memory-only peers.
//! No test opens a socket or runs a task. Connection funding always refuses, so
//! even an unexpected connection attempt stops before TcpSocket construction.
//! Permit counters cover these test owners, not native account/FD retirement.

use super::*;
use crate::mechanism::{Phase, tests as fixture};
use crate::{ConnectionAllowance, TraversalEntryCeilings};
use prisena_hdfs_contract::{
    DataNodeMappingInput, EndpointInput, HdfsConnectionConfigV1, ServiceBindingInput,
};
use std::future::{Future, pending};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct TestFunding {
    live: Arc<AtomicUsize>,
    connections: AtomicUsize,
    reject_claim_above: AtomicUsize,
}
struct TestPermit(Arc<AtomicUsize>);
impl Drop for TestPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
impl Funding for TestFunding {
    type Permit = TestPermit;
    fn reserve_connection(&self, _: Claim, _: ConnectionAllowance) -> Result<TestPermit> {
        self.connections.fetch_add(1, Ordering::SeqCst);
        Err(Failure::Funding)
    }
    fn reserve(&self, claim: Claim) -> Result<TestPermit> {
        let maximum = self.reject_claim_above.load(Ordering::SeqCst);
        if maximum != 0 && claim.bytes > maximum {
            return Err(Failure::Funding);
        }
        self.live.fetch_add(1, Ordering::SeqCst);
        Ok(TestPermit(Arc::clone(&self.live)))
    }
    fn record(&self, _: Spending) {}
}

struct TestControl;
impl Control for TestControl {
    fn checkpoint(&self) -> Result<CheckedTime> {
        Ok(CheckedTime::new(fixture::NOW, 0).unwrap())
    }
    fn changed(&self) -> impl Future<Output = ()> + Send {
        pending()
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
            principal: service,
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

fn limits() -> Limits {
    Limits {
        deadline: Instant::now() + Duration::from_secs(3600),
        connection: ConnectionAllowance {
            max_calls: 1,
            max_stream_bytes: 1024,
            max_admitted_logical_bytes: 1024,
        },
        traversal_entries: TraversalEntryCeilings {
            max_inspected_entries: 1,
            max_directory_entries: 1,
        },
    }
}

fn complete<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let Poll::Ready(result) = future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("memory-only transport case unexpectedly waited for IO");
    };
    result
}

fn client<'a>(
    config: &'a HdfsConnectionConfigV1,
    control: &'a TestControl,
    funding: &'a TestFunding,
    mechanism: Mechanism,
) -> NnClient<'a, TestControl, TestFunding> {
    let limits = limits();
    NnClient {
        stream: None,
        mechanism,
        pending: None,
        binding: NameNodeBinding {
            config,
            numeric: "127.0.0.1:18020".parse().unwrap(),
        },
        scope: None,
        control,
        funding,
        limits,
        deadline: limits.deadline,
        expires_at: fixture::END,
        last_time: wall_tick(control.checkpoint().unwrap()).unwrap(),
        client_id: [1; 16],
        next_call: 0,
        progress: Progress::default(),
        failed: false,
        busy: false,
        directory_started: false,
        _context_payment: funding
            .reserve(Claim::bytes(ResourceKind::Context, CONTEXT_BYTES))
            .unwrap(),
        _connection_payment: funding
            .reserve(Claim::bytes(ResourceKind::Connection, CONNECTION_BYTES))
            .unwrap(),
    }
}

/// ADR-0224 exact service/endpoint binding: mismatched client, service, address
/// or port must refuse before connection funding and all socket construction.
#[test]
fn refuses_wrong_credentials_and_numeric_bindings_before_connect() {
    let funding = TestFunding::default();
    let control = TestControl;
    let credential = fixture::credential();
    for (client, service, numeric, expected) in [
        (
            "other@PRISENA.TEST",
            "nn/fixture.test@PRISENA.TEST",
            "127.0.0.1:18020",
            Failure::WrongCredential,
        ),
        (
            "reader@PRISENA.TEST",
            "nn/other.test@PRISENA.TEST",
            "127.0.0.1:18020",
            Failure::WrongCredential,
        ),
        (
            "reader@PRISENA.TEST",
            "nn/fixture.test@PRISENA.TEST",
            "127.0.0.1:18021",
            Failure::InvalidBinding,
        ),
        (
            "reader@PRISENA.TEST",
            "nn/fixture.test@PRISENA.TEST",
            "127.0.0.2:18020",
            Failure::InvalidBinding,
        ),
    ] {
        let config = config(client, service);
        let result = complete(NnClient::connect(
            NameNodeBinding {
                config: &config,
                numeric: numeric.parse().unwrap(),
            },
            None,
            &credential,
            &control,
            &funding,
            limits(),
        ));
        assert_eq!(result.err(), Some(expected));
        assert_eq!(funding.connections.load(Ordering::SeqCst), 0);
        assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    }
    // A correctly bound control reaches the funding tripwire, still no socket.
    let config = config("reader@PRISENA.TEST", "nn/fixture.test@PRISENA.TEST");
    let result = complete(NnClient::connect(
        NameNodeBinding {
            config: &config,
            numeric: "127.0.0.1:18020".parse().unwrap(),
        },
        None,
        &credential,
        &control,
        &funding,
        limits(),
    ));
    assert_eq!(result.err(), Some(Failure::Funding));
    assert_eq!(funding.connections.load(Ordering::SeqCst), 1);
    assert_eq!(funding.live.load(Ordering::SeqCst), 0);
}

fn authentication(protocol: Option<&str>, server: Option<&str>) -> Vec<u8> {
    let mut auth = Builder::new();
    auth.text(1, "KERBEROS").unwrap();
    auth.text(2, "GSSAPI").unwrap();
    if let Some(protocol) = protocol {
        auth.text(3, protocol).unwrap();
    }
    if let Some(server) = server {
        auth.text(4, server).unwrap();
    }
    let mut outer = Builder::new();
    outer.bytes(4, &auth.finish()).unwrap();
    outer.finish()
}

/// ADR-0225 SASL GSSAPI selection: the protocol and serverId must exactly match
/// the configured SPN; absent or different values produce no selection bytes.
#[test]
fn refuses_sasl_protocol_and_server_id_mismatches() {
    let valid = authentication(Some("nn"), Some("fixture.test"));
    let selected = select_sasl_authentication(Message(&valid), "nn", "fixture.test").unwrap();
    assert_eq!(Message(&selected).bytes(3).unwrap(), Some(&b"nn"[..]));
    assert_eq!(
        Message(&selected).bytes(4).unwrap(),
        Some(&b"fixture.test"[..])
    );
    for (protocol, server) in [
        (None, Some("fixture.test")),
        (Some("nn"), None),
        (Some("other"), Some("fixture.test")),
        (Some("nn"), Some("other.test")),
    ] {
        let message = authentication(protocol, server);
        assert_eq!(
            select_sasl_authentication(Message(&message), "nn", "fixture.test"),
            Err(Failure::Protection)
        );
    }
}

/// ADR-0224 local retirement: a broken mechanism cannot publish Check proof;
/// poison clears pending plaintext, close drops the original test permits, and
/// an independent valid context remains usable. No kernel receipt is claimed.
#[test]
fn refuses_check_proof_after_mechanism_failure_and_retires_local_owners() {
    let config = config("reader@PRISENA.TEST", "nn/fixture.test@PRISENA.TEST");
    let control = TestControl;
    let funding = TestFunding::default();
    let mut broken = client(&config, &control, &funding, fixture::start());
    broken.pending = Some(Pending {
        bytes: vec![0x31; 8],
        position: 0,
        _payment: funding
            .reserve(Claim::bytes(ResourceKind::DecodedRecord, 8))
            .unwrap(),
    });
    assert_eq!(
        broken.mechanism.receive_ap_rep(&[0], fixture::NOW).err(),
        Some(crate::mechanism::Failure::ContextReply)
    );
    assert_eq!(broken.check_proof().err(), Some(Failure::Protection));
    assert!(broken.failed);
    assert!(broken.pending.is_none());
    assert_eq!(broken.mechanism.phase(), Phase::Terminal);
    assert_eq!(broken.check_proof().err(), Some(Failure::Terminal));
    assert_eq!(funding.live.load(Ordering::SeqCst), 2);
    let report = broken.close();
    assert!(report.stream_owner_released);
    assert!(!report.shutdown_requested_successfully);
    assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    let mut independent = client(
        &config,
        &control,
        &funding,
        fixture::at_phase(Phase::AuthConf),
    );
    let proof = independent.check_proof().unwrap();
    assert_eq!(proof.message_key_enctype, 20);
    assert!(proof.auth_conf_selected);
    independent.close();
    assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    assert_eq!(funding.connections.load(Ordering::SeqCst), 0);
}

#[test]
fn located_file_info_encodes_the_explicit_token_policy() {
    for requested in [false, true] {
        let bytes = proto::located_file_info_request("/warehouse/one.parquet", requested).unwrap();
        let message = Message(&bytes);
        assert_eq!(message.need_bytes(1).unwrap(), b"/warehouse/one.parquet");
        assert_eq!(message.need_uint(2).unwrap(), u64::from(requested));
        message
            .verify(&[1, 2], &[], false, &mut Budget::default())
            .unwrap();
    }
}

#[test]
fn located_file_info_refuses_missing_or_foreign_scope_before_rpc_admission() {
    let config = config("reader@PRISENA.TEST", "nn/fixture.test@PRISENA.TEST");
    let control = TestControl;
    let funding = TestFunding::default();
    let root = prisena_hdfs_contract::HdfsMountedRootV1::new("/warehouse").unwrap();
    let path = HdfsAbsolutePath::new("/other/one.parquet").unwrap();
    for scoped in [false, true] {
        let mut client = client(
            &config,
            &control,
            &funding,
            fixture::at_phase(Phase::AuthConf),
        );
        if scoped {
            client.scope = Some(DiscoveryScope {
                id: crate::ScopeId {
                    root_generation: 1,
                    authorization_nonce: [1; 16],
                },
                mounted_root: &root,
            });
        }
        let error = complete(client.get_located_file_info(&path, false)).err();
        assert_eq!(
            error,
            Some(if scoped {
                Failure::InvalidScope
            } else {
                Failure::WrongOperation
            })
        );
        assert_eq!(client.progress().admitted_calls, 0);
        assert!(client.failed);
        client.close();
        assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    }
    assert_eq!(funding.connections.load(Ordering::SeqCst), 0);
}

/// A received record outside the existing envelope is a frame limit. It must
/// not claim that the server identity changed; real GSS failures stay protected.
#[test]
fn application_record_bounds_are_frame_limits_without_weakening_protection() {
    let config = config("reader@PRISENA.TEST", "nn/fixture.test@PRISENA.TEST");
    let control = TestControl;
    let funding = TestFunding::default();
    for (length, expected) in [
        (
            crate::mechanism::NAMENODE_RECEIVE_TOKEN_BYTES + 1,
            Failure::Limit(LimitReason::Frame),
        ),
        (70_113, Failure::Protection),
        (
            crate::mechanism::SEALED_OVERHEAD_BYTES - 1,
            Failure::Limit(LimitReason::Frame),
        ),
        (crate::mechanism::SEALED_OVERHEAD_BYTES, Failure::Protection),
    ] {
        let mut receiver = client(
            &config,
            &control,
            &funding,
            fixture::at_namenode_phase(Phase::AuthConf),
        );
        let token = vec![0; length];
        assert_eq!(
            receiver.open_application_record(&token, fixture::NOW).err(),
            Some(expected)
        );
        assert_eq!(receiver.mechanism.phase(), Phase::Terminal);
        receiver.close();
        assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    }
    assert_eq!(funding.connections.load(Ordering::SeqCst), 0);
}

#[test]
fn receive_profile_refuses_unpaid_frame_and_decoded_owners_before_io_or_unwrap() {
    let config = config("reader@PRISENA.TEST", "nn/fixture.test@PRISENA.TEST");
    let control = TestControl;
    let funding = TestFunding::default();
    let mut receiver = client(
        &config,
        &control,
        &funding,
        fixture::at_namenode_phase(Phase::AuthConf),
    );
    funding
        .reject_claim_above
        .store(CONTROL_BYTES, Ordering::SeqCst);
    assert_eq!(
        complete(receiver.receive_application_frame()).err(),
        Some(Failure::Funding)
    );
    assert_eq!(
        receiver
            .open_application_record(&[0; 72], fixture::NOW)
            .err(),
        Some(Failure::Funding)
    );
    assert_eq!(receiver.mechanism.phase(), Phase::AuthConf);
    assert_eq!(receiver.progress.received_private_records, 0);
    receiver.close();
    assert_eq!(funding.live.load(Ordering::SeqCst), 0);
    assert_eq!(funding.connections.load(Ordering::SeqCst), 0);
}

#[test]
fn selected_receive_profile_quotes_cover_fixed_owner_layouts_and_source_backing() {
    const FIXED: usize = 64 * 1024;
    let owner_bytes = std::mem::size_of::<PaidFrame<TestPermit>>()
        + std::mem::size_of::<Pending<TestPermit>>()
        + std::mem::size_of::<krb5::token::Verified>()
        + std::mem::size_of::<crate::mechanism::Plaintext>();
    assert!(owner_bytes < FIXED);
    const {
        assert!(APPLICATION_FRAME_BYTES >= APPLICATION_FRAME_MAX + FIXED);
        assert!(
            APPLICATION_DECODED_BYTES
                >= 2 * crate::mechanism::NAMENODE_RECEIVE_PLAINTEXT_BYTES + 136 + FIXED
        );
    }
    let quote = located_file_info_reservation_quote::<TestPermit>().unwrap();
    assert_eq!(
        quote.kerberos_bytes,
        11 * 1024 * 1024 + CONNECTION_RUST_OWNER_BYTES
    );
    println!(
        "NN_RECEIVE_OWNER_LAYOUT frame={} pending={} client={} fixed_owners={} selected_kerberos_all_sites={}",
        std::mem::size_of::<PaidFrame<TestPermit>>(),
        std::mem::size_of::<Pending<TestPermit>>(),
        std::mem::size_of::<NnClient<TestControl, TestFunding>>(),
        owner_bytes,
        quote.kerberos_bytes
    );
}
