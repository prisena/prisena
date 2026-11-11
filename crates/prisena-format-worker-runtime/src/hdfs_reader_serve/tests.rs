//! Fictitious protocol peers use in-memory IO or test-owned loopback sockets.
use super::*;
use prisena_format_plugin_contract::hdfs_reader_source::{LegacyNnShare, LegacyNnShares};

use dn::test_support::{self as peer, Case, Peer};
use prisena_format_plugin_contract::{
    hdfs_reader::{
        BootstrapSpec, Budget, Correlation, Endpoint, EndpointRole, Operation,
        service_binding_fingerprint,
    },
    hdfs_reader_source::{
        Block, DnShare, Mapping, RpcShare, SourceSpec, TransportShares, content_fingerprint,
    },
    hdfs_reader_supply::{CapsuleSpec, Credential},
};
use prisena_hdfs_auth::reader_supply;
use std::sync::atomic::AtomicUsize;

pub(super) fn grant_and_bootstrap() -> (Bootstrap, Grant, Vec<u8>) {
    grant_and_bootstrap_with_ipc(16 * 1024 * 1024)
}
fn grant_and_bootstrap_with_ipc(ipc_live_bytes: u64) -> (Bootstrap, Grant, Vec<u8>) {
    let until = monotonic_ns().unwrap() + 60_000_000_000;
    let blocks = [Block {
        pool: peer::POOL,
        id: peer::BLOCK_ID,
        generation: 7,
        offset: 0,
        length: 1537,
    }];
    let correlation = Correlation {
        launch_nonce: [1; 32],
        reader_epoch: [2; 32],
        format_worker_epoch: [3; 32],
        format_worker_readiness: [4; 32],
        job: [5; 32],
        connection: [6; 32],
        binding: [7; 32],
        source: [8; 32],
        source_readiness: [9; 32],
        witness_fingerprint: content_fingerprint(42, 1537, 7, &blocks).unwrap(),
        credential_generation: [11; 32],
        funding_partition: [12; 32],
        connection_revision: 1,
    };
    let budget = Budget {
        operation: Operation::Open,
        live_bytes: 128 * 1024 * 1024,
        kerberos_bytes: 16 * 1024 * 1024,
        decoded_dn_bytes: 4 * 1024 * 1024,
        socket_stream_bytes: 120 * 1024 * 1024,
        final_control_stream_bytes: 12 * 1024 * 1024,
        ipc_live_bytes,
        logical_calls_and_segments: 12,
        physical_attempts: 36,
        namenode_channels: 1,
        datanode_attempts: 2,
        queued_operations: 8,
        owned_tasks: 16,
        final_control_calls: 1,
        final_control_attempts: 3,
    };
    let endpoints = [
        Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: ([127, 0, 0, 1], 18020).into(),
            service_binding: service_binding_fingerprint(
                EndpointRole::NameNode,
                ([127, 0, 0, 1], 18020).into(),
                "dn/fixture.test@PRISENA.TEST",
            )
            .unwrap(),
        },
        Endpoint {
            role: EndpointRole::DataNode,
            ordinal: 7,
            address: ([127, 0, 0, 1], 19868).into(),
            service_binding: service_binding_fingerprint(
                EndpointRole::DataNode,
                ([127, 0, 0, 1], 19868).into(),
                "dn/fixture.test@PRISENA.TEST",
            )
            .unwrap(),
        },
    ];
    let spec = BootstrapSpec {
        correlation,
        operation_deadline_ns: until,
        generation_deadline_ns: until,
        budget,
        endpoints: &endpoints,
    };
    let mut bytes = [0; 4096];
    let bootstrap =
        Bootstrap::decode(spec.encode(&mut bytes).unwrap(), monotonic_ns().unwrap()).unwrap();
    let source = SourceSpec {
        realm: "PRISENA.TEST",
        client: "reader@PRISENA.TEST",
        namenode_service: "dn/fixture.test@PRISENA.TEST",
        namenode_name_type: 2,
        root: "/data",
        path: "/data/file.parquet",
        mappings: &[Mapping {
            advertised_host: "127.0.0.1",
            advertised_port: 19866,
            service: "dn/fixture.test@PRISENA.TEST",
            service_name_type: 2,
        }],
        file_id: 42,
        length: 1537,
        modified: 7,
        blocks: &blocks,
    };
    let mut source_bytes = vec![0; 4096];
    let length = source.encode(&mut source_bytes, &bootstrap).unwrap().len();
    source_bytes.truncate(length);
    let mut grant = Grant {
        correlation,
        bootstrap_digest: bootstrap.digest(),
        supply_nonce: [13; 32],
        local_deadline_ns: until,
        minimum_issuer_endtime: peer::END,
        predebited: budget,
        transport: TransportShares {
            namenode: RpcShare {
                calls: 10,
                attempts: 30,
                stream_bytes: 96 * 1024 * 1024,
            },
            datanode: DnShare {
                segments: 1,
                attempts: 3,
                decoded_bytes: 4 * 1024 * 1024,
                stream_bytes: 12 * 1024 * 1024,
            },
            final_control: RpcShare {
                calls: 1,
                attempts: 3,
                stream_bytes: 12 * 1024 * 1024,
            },
        },
        source_bytes: length as u32,
        capsule_bytes: 2000,
        range_requests: 8,
        ipc_stream_bytes: 32 * 1024 * 1024,
        legacy_namenode: LegacyNnShares {
            payload: LegacyNnShare {
                connections: 30,
                calls: 30,
                stream_bytes: 24 * 1024 * 1024,
                logical_bytes: 256 * 1024 * 1024,
            },
            final_control: LegacyNnShare {
                connections: 3,
                calls: 3,
                stream_bytes: 4 * 1024 * 1024,
                logical_bytes: 24 * 1024 * 1024,
            },
        },
        layout_profile_digest: [1; 32],
    };
    let mut profile = [0; prisena_format_plugin_contract::hdfs_reader_source::LAYOUT_PROFILE_BYTES];
    funding::selected_layout_profile()
        .unwrap()
        .encode(&mut profile, &bootstrap, grant.supply_nonce)
        .unwrap();
    grant.layout_profile_digest =
        prisena_format_plugin_contract::hdfs_reader_source::ReaderLayoutProfile::digest(&profile);
    (bootstrap, grant, source_bytes)
}
fn config() -> HdfsReaderConfig {
    config_with_dn_port(19868)
}
fn config_with_dn_port(port: u16) -> HdfsReaderConfig {
    HdfsReaderConfig::new(
        "PRISENA.TEST",
        "reader@PRISENA.TEST",
        ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 18020,
            },
            principal: "dn/fixture.test@PRISENA.TEST",
        },
        &[DataNodeMappingInput {
            advertised: EndpointInput {
                host: "127.0.0.1",
                port: 19866,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port,
            },
            principal: "dn/fixture.test@PRISENA.TEST",
        }],
    )
    .unwrap()
}
fn var(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
    out
}
fn scalar(field: u32, value: u64) -> Vec<u8> {
    [var(u64::from(field) * 8), var(value)].concat()
}
fn blob(field: u32, value: &[u8]) -> Vec<u8> {
    [
        var(u64::from(field) * 8 + 2),
        var(value.len() as u64),
        value.to_vec(),
    ]
    .concat()
}
fn response(file_id: u64) -> Vec<u8> {
    let extended = [
        blob(1, peer::POOL.as_bytes()),
        scalar(2, peer::BLOCK_ID),
        scalar(3, 7),
        scalar(4, 1537),
    ]
    .concat();
    let id = [
        blob(1, b"127.0.0.1"),
        blob(2, b"fixture.test"),
        blob(3, b"synthetic-dn"),
        scalar(4, 19866),
        scalar(5, 19000),
        scalar(6, 19001),
    ]
    .concat();
    let token = [
        blob(1, peer::TOKEN_IDENTIFIER),
        blob(2, &peer::TOKEN_PASSWORD),
        blob(3, b"HDFS_BLOCK_TOKEN"),
        blob(4, b""),
    ]
    .concat();
    let block = [
        blob(1, &extended),
        scalar(2, 0),
        blob(3, &blob(1, &id)),
        scalar(4, 0),
        blob(5, &token),
        blob(6, &[0]),
    ]
    .concat();
    let locations = [
        scalar(1, 1537),
        blob(2, &block),
        scalar(3, 0),
        blob(4, &block),
        scalar(5, 1),
    ]
    .concat();
    let status = [
        scalar(1, 2),
        blob(2, b""),
        scalar(3, 1537),
        blob(4, &scalar(1, 0o600)),
        blob(5, b"reader"),
        blob(6, b"users"),
        scalar(7, 7),
        scalar(8, 0),
        scalar(10, 1),
        scalar(11, 1537),
        blob(12, &locations),
        scalar(13, file_id),
        scalar(18, 0),
    ]
    .concat();
    observation::test_support::frame(&blob(1, &status))
}
struct PeerControl<'a>(&'a Control<'a>);
impl dn::Control for PeerControl<'_> {
    fn checkpoint(&self) -> dn::Result<CheckedTime> {
        self.0.check().map_err(|_| dn::Failure::Canceled)?;
        Ok(CheckedTime::new(peer::NOW, peer::MICROSECONDS).unwrap())
    }
    async fn changed(&self) {
        self.0.changed().await;
    }
}
struct Mock<'a> {
    partition: &'a Partition,
    control: &'a Control<'a>,
    config: HdfsReaderConfig,
    credential: krb5::checked::CheckedServiceCredential,
    observations: AtomicUsize,
    fail_at: usize,
    cancel_at: usize,
    case: Case,
    observer: peer::Observer,
}
impl<'a> Mock<'a> {
    fn new(partition: &'a Partition, control: &'a Control<'a>) -> Self {
        Self {
            partition,
            control,
            config: config(),
            credential: peer::credential(),
            observations: AtomicUsize::new(0),
            fail_at: 0,
            cancel_at: 0,
            case: Case::Normal,
            observer: peer::Observer::default(),
        }
    }
}
impl Backend for Mock<'_> {
    async fn observe(&self, final_control: bool, _until: u64) -> Result<Closed<'_>> {
        let ordinal = self.observations.fetch_add(1, Ordering::SeqCst) + 1;
        let funding = self.partition.nn(final_control, true)?;
        if ordinal == self.cancel_at {
            self.partition.cancel();
        }
        self.control.check()?;
        let raw = response(if ordinal == self.fail_at { 43 } else { 42 });
        let root = HdfsMountedRootV1::new("/data").unwrap();
        let path = HdfsAbsolutePath::new("/data/file.parquet").unwrap();
        let request = observation::ObservationRequest::new(&root, &path, 7, &[1; 16]).unwrap();
        let result = observation::observe(
            &request,
            observation::LogicalLength::check(raw.len() as u32).unwrap(),
            &raw,
            &self.config,
            self.partition,
            self.control,
        )
        .map_err(map_observation)?;
        drop(funding);
        match result {
            observation::LocatedObservation::Closed(closed) => Ok(closed),
            _ => Err(Failure::SourceChanged),
        }
    }
    async fn segment(
        &self,
        mapping: usize,
        segment: dn::Segment<'_>,
        funding: &DnFunding,
        until: Instant,
    ) -> dn::Result<dn::SegmentData<Payment>> {
        Peer {
            case: self.case,
            observer: self.observer.clone(),
            ..Peer::default()
        }
        .read(
            dn::DataNodeBinding {
                config: &self.config,
                mapping_ordinal: mapping,
                numeric: ([127, 0, 0, 1], 19868).into(),
            },
            segment,
            &self.credential,
            &PeerControl(self.control),
            funding,
            dn::Limits {
                deadline: until,
                allowance: funding.allowance,
            },
        )
        .await
    }
}
fn control(partition: &Partition) -> Control<'_> {
    Control {
        partition,
        host_fd: -1,
        last_wall: AtomicU64::new(0),
        #[cfg(feature = "hdfs-reader-test-barriers")]
        barrier: test_barrier::ReaderBarrierSlot::new(None),
    }
}
fn request(bootstrap: &Bootstrap, grant: Grant) -> Header {
    Sequence::new(
        grant.frozen_source(1537, bootstrap),
        monotonic_ns().unwrap(),
    )
    .unwrap()
    .next_read(257, 1025, monotonic_ns().unwrap())
    .unwrap()
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn selected_dn_grant(address: std::net::SocketAddr) -> (Bootstrap, Grant) {
    use prisena_format_plugin_contract::{
        hdfs_reader::MAX_BOOTSTRAP_FRAME_BYTES,
        hdfs_reader_source::{LAYOUT_PROFILE_BYTES, ReaderLayoutProfile},
        native_source_layouts::compiled_native_reader_source_requirements,
    };
    let selected = compiled_native_reader_source_requirements("parquet").unwrap();
    let (original, mut grant, _) = grant_and_bootstrap();
    let mut endpoints = original.endpoints();
    let namenode = *endpoints.next().unwrap();
    let datanode = Endpoint {
        address,
        service_binding: service_binding_fingerprint(
            EndpointRole::DataNode,
            address,
            "dn/fixture.test@PRISENA.TEST",
        )
        .unwrap(),
        ..*endpoints.next().unwrap()
    };
    let spec = BootstrapSpec {
        correlation: *original.correlation(),
        operation_deadline_ns: original.operation_deadline_ns(),
        generation_deadline_ns: original.generation_deadline_ns(),
        budget: selected.reading,
        endpoints: &[namenode, datanode],
    };
    let now = monotonic_ns().unwrap();
    let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
    let bootstrap = Bootstrap::decode(spec.encode(&mut bytes).unwrap(), now).unwrap();
    grant.bootstrap_digest = bootstrap.digest();
    grant.predebited = selected.reading;
    grant.transport = selected.transport;
    grant.legacy_namenode = selected.legacy_namenode;
    let mut profile = [0; LAYOUT_PROFILE_BYTES];
    selected
        .layout_profile
        .encode(&mut profile, &bootstrap, grant.supply_nonce)
        .unwrap();
    grant.layout_profile_digest = ReaderLayoutProfile::digest(&profile);
    grant.validate(&bootstrap, now, peer::NOW).unwrap();
    (bootstrap, grant)
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[tokio::test]
async fn hd12_selected_dn_sends_magic_on_owned_connected_socket() {
    use tokio::net::{TcpListener, TcpStream};

    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let (bootstrap, grant) = selected_dn_grant(address);
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = control(&partition);
    let peer_control = PeerControl(&control);
    let config = config_with_dn_port(address.port());
    let credential = peer::credential();
    let funding = partition.dn(true, 1537).unwrap();
    let client = dn::read_segment_via(
        dn::DataNodeBinding {
            config: &config,
            mapping_ordinal: 0,
            numeric: address,
        },
        peer::segment(1537, 257, 1025),
        &credential,
        &peer_control,
        &funding,
        dn::Limits {
            deadline: Instant::now() + Duration::from_secs(5),
            allowance: funding.allowance,
        },
        |peer, _| async move {
            TcpStream::connect(peer)
                .await
                .map_err(|_| dn::Failure::Connect)
        },
    );
    let server = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut magic = [0; 4];
        let mut received = 0;
        while received < magic.len() {
            let n = stream.read(&mut magic[received..]).await.unwrap();
            if n == 0 {
                return (magic, received);
            }
            received += n;
        }
        // Accept the beginning of the control frame, then provide a known
        // EOF before AP-REP. Never collect or report any protocol payload.
        let mut first = [0; 1];
        stream.read_exact(&mut first).await.unwrap();
        stream.shutdown().await.unwrap();
        tokio::io::copy(&mut stream, &mut tokio::io::sink())
            .await
            .unwrap();
        (magic, received)
    };
    let (result, (magic, received)) = tokio::time::timeout(Duration::from_secs(6), async {
        tokio::join!(client, server)
    })
    .await
    .unwrap();
    let failure = result.err();
    assert_eq!(
        (failure, received),
        (Some(dn::Failure::Eof), 4),
        "actual connected peer should receive magic before our intentional reply EOF"
    );
    assert_eq!(magic, 0xdead_beefu32.to_be_bytes());
    drop(funding);
    assert!(partition.native_retired());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[tokio::test]
async fn hd12_selected_dn_finishes_handshake_and_read_before_final() {
    let address = ([127, 0, 0, 1], 19868).into();
    let (bootstrap, grant) = selected_dn_grant(address);
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = control(&partition);
    let mock = Mock::new(&partition, &control);
    let funding = partition.dn(true, 1537).unwrap();
    let output = mock
        .segment(
            0,
            peer::segment(1537, 257, 1025),
            &funding,
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(output.as_bytes(), peer::oracle(257, 1025));
    let proof = output.proof();
    assert!(proof.auth_conf && proof.acknowledged && proof.eof);
    assert!(proof.progress.validated_checksums > 0);
    drop((output, funding));
    assert_eq!(mock.observer.counts().live_streams, 0);
    assert_eq!(partition.snapshot().1.dn_attempts, 1);
    assert!(partition.native_retired());
    partition.close_payload();
    partition.begin_final().unwrap();
    drop(partition.nn(true, true).unwrap());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn hd12_selected_dn_late_payment_keeps_final_and_other_transport_closed() {
    use dn::Funding;

    for canceled in [false, true] {
        let (bootstrap, grant) = selected_dn_grant(([127, 0, 0, 1], 19868).into());
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let nn = partition.nn(false, true).unwrap();
        assert!(partition.dn(true, 1537).is_err());
        drop(nn);

        let dn = partition.dn(true, 1537).unwrap();
        let context_claim = dn::Claim {
            kind: dn::ResourceKind::Context,
            bytes: 2 * 1024 * 1024,
        };
        let child = dn.reserve(context_claim).unwrap();
        let before = partition.snapshot();
        let floor = funding::selected_layout_profile()
            .unwrap()
            .final_reservation;
        for kind in [
            dn::ResourceKind::Control,
            dn::ResourceKind::Packet,
            dn::ResourceKind::Output,
        ] {
            assert!(
                dn.reserve(dn::Claim {
                    kind,
                    bytes: (grant.predebited.live_bytes - floor.bytes) as usize,
                })
                .is_err()
            );
        }
        assert!(
            dn.reserve(dn::Claim {
                bytes: grant.predebited.kerberos_bytes as usize,
                ..context_claim
            })
            .is_err()
        );
        assert_eq!(partition.snapshot(), before);
        drop(dn);
        assert!(partition.nn(false, true).is_err());
        if canceled {
            partition.cancel();
        }
        partition.close_payload();
        assert!(partition.dn(true, 1537).is_err());
        assert!(partition.begin_final().is_err());
        assert!(!partition.native_retired());
        drop(child);
        assert!(partition.native_retired());
        assert_eq!(partition.snapshot().0, partition.idle_baseline());
        assert_eq!(partition.snapshot().1, before.1);
        assert_eq!(partition.begin_final().is_ok(), !canceled);
        assert!(partition.dn(true, 1537).is_err());
    }
}

#[tokio::test]
async fn hd12_real_dn_crc_and_post_range_fence_keep_original_payment() {
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let baseline = partition.snapshot().0;
    let control = self::control(&partition);
    let backend = Mock::new(&partition, &control);
    let initial = backend
        .observe(false, grant.local_deadline_ns)
        .await
        .unwrap();
    let result = read_range(
        &backend,
        &initial,
        &source,
        &partition,
        &control,
        request(&bootstrap, grant),
    )
    .await
    .unwrap();
    assert_eq!(result.values(), peer::oracle(257, 1025));
    assert_eq!(backend.observer.counts().acknowledgements, 1);
    assert_eq!(backend.observer.counts().live_streams, 0);
    assert_eq!(backend.observations.load(Ordering::SeqCst), 2);
    assert!(partition.snapshot().0.bytes > baseline.bytes);
    drop(result);
    drop(initial);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
    let spent = partition.snapshot().1;
    assert_eq!(spent.dn_attempts, 1);
    assert_eq!(spent.dn_quarantine_bytes, 1025);
    assert!(spent.packet_validated >= 1025);
}
#[tokio::test]
async fn hd12_refuses_post_fence_drift_without_delivering_quarantine() {
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let mut backend = Mock::new(&partition, &control);
    backend.fail_at = 2;
    let initial = backend
        .observe(false, grant.local_deadline_ns)
        .await
        .unwrap();
    assert!(matches!(
        read_range(
            &backend,
            &initial,
            &source,
            &partition,
            &control,
            request(&bootstrap, grant)
        )
        .await,
        Err(Failure::SourceChanged)
    ));
    assert_eq!(backend.observer.counts().live_streams, 0);
    drop(initial);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}
#[tokio::test]
async fn hd12_refuses_checksum_and_access_token_without_replacement() {
    for case in [Case::ChecksumChanged, Case::AccessToken] {
        let (bootstrap, grant, bytes) = grant_and_bootstrap();
        let source = Source::decode(&bytes, &bootstrap).unwrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let control = self::control(&partition);
        let mut backend = Mock::new(&partition, &control);
        backend.case = case;
        let initial = backend
            .observe(false, grant.local_deadline_ns)
            .await
            .unwrap();
        assert!(
            read_range(
                &backend,
                &initial,
                &source,
                &partition,
                &control,
                request(&bootstrap, grant)
            )
            .await
            .is_err()
        );
        assert_eq!(backend.observer.counts().attempts, 1);
        assert_eq!(backend.observer.counts().live_streams, 0);
        assert_eq!(backend.observations.load(Ordering::SeqCst), 1);
        drop(initial);
        assert_eq!(partition.snapshot().0, partition.idle_baseline());
    }
}
#[tokio::test]
async fn hd12_initial_mismatch_reads_no_dn_and_final_failure_never_succeeds() {
    for fail_at in [1, 2] {
        let (bootstrap, grant, bytes) = grant_and_bootstrap();
        let source = Source::decode(&bytes, &bootstrap).unwrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let control = self::control(&partition);
        let mut backend = Mock::new(&partition, &control);
        backend.fail_at = fail_at;
        let (mut sender, mut lane) = tokio::io::duplex(4096);
        let mut sequence = Sequence::new(
            grant.frozen_source(source.length, &bootstrap),
            monotonic_ns().unwrap(),
        )
        .unwrap();
        let finish = sequence.next_finish(monotonic_ns().unwrap()).unwrap();
        let mut encoded = [0; HEADER_BYTES];
        finish.encode(&mut encoded).unwrap();
        sender.write_all(&encoded).await.unwrap();
        let result = serve(
            &backend, &source, grant, &bootstrap, &partition, &control, &mut lane,
        )
        .await;
        if fail_at == 1 {
            assert!(matches!(result, Err(Failure::SourceChanged)));
        } else {
            assert_eq!(result.unwrap().failure, Some(Failure::SourceChanged));
        }
        assert_eq!(backend.observer.counts().attempts, 0);
        assert_eq!(partition.snapshot().0, partition.idle_baseline());
    }
}
#[tokio::test]
async fn hd12_cancellation_at_initial_post_range_and_final_retires_actual_owners() {
    for cancel_at in [1, 2] {
        let (bootstrap, grant, bytes) = grant_and_bootstrap();
        let source = Source::decode(&bytes, &bootstrap).unwrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let control = self::control(&partition);
        let mut backend = Mock::new(&partition, &control);
        backend.cancel_at = cancel_at;
        let (mut sender, mut lane) = tokio::io::duplex(4096);
        let mut sequence = Sequence::new(
            grant.frozen_source(source.length, &bootstrap),
            monotonic_ns().unwrap(),
        )
        .unwrap();
        let finish = sequence.next_finish(monotonic_ns().unwrap()).unwrap();
        let mut encoded = [0; HEADER_BYTES];
        finish.encode(&mut encoded).unwrap();
        sender.write_all(&encoded).await.unwrap();
        let result = serve(
            &backend, &source, grant, &bootstrap, &partition, &control, &mut lane,
        )
        .await;
        if cancel_at == 1 {
            assert!(matches!(result, Err(Failure::Canceled)));
        } else {
            assert_eq!(result.unwrap().failure, Some(Failure::Canceled));
        }
        assert_eq!(partition.snapshot().0, partition.idle_baseline());
    }
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let mut backend = Mock::new(&partition, &control);
    backend.cancel_at = 2;
    let initial = backend
        .observe(false, grant.local_deadline_ns)
        .await
        .unwrap();
    assert!(matches!(
        read_range(
            &backend,
            &initial,
            &source,
            &partition,
            &control,
            request(&bootstrap, grant)
        )
        .await,
        Err(Failure::Canceled)
    ));
    drop(initial);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
    assert_eq!(backend.observer.counts().live_streams, 0);
}
#[test]
fn hd12_partition_caps_keep_final_control_independent_and_spending_burned() {
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let remaining = 16 * 1024 * 1024
        - partition.snapshot().0.kerberos
        - funding::selected_layout_profile()
            .unwrap()
            .final_reservation
            .kerberos_bytes as usize;
    let hold = partition.crypto(remaining).unwrap();
    assert!(partition.crypto(1).is_err());
    drop(hold);
    let a = partition
        .reserve(Live {
            bytes: 1,
            dn: 1,
            ..Live::default()
        })
        .unwrap();
    let b = partition
        .reserve(Live {
            bytes: 1,
            dn: 1,
            ..Live::default()
        })
        .unwrap();
    assert!(
        partition
            .reserve(Live {
                bytes: 1,
                dn: 1,
                ..Live::default()
            })
            .is_err()
    );
    drop((a, b));
    partition.close_payload();
    assert!(partition.nn(false, true).is_err());
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    drop(final_control);
    assert!(partition.nn(true, true).is_err());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _hold = partition.bytes(4096).unwrap();
        panic!("injected producer panic");
    }));
    assert!(panic.is_err());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}
#[test]
fn hd12_real_reader_funding_imports_once_and_refuses_changed_original_identity() {
    let (bootstrap, mut grant, source_bytes) = grant_and_bootstrap();
    let credential = peer::credential();
    let parts = credential.service_parts();
    let member = Credential {
        client_name_type: 1,
        service_name_type: 2,
        client: "reader@PRISENA.TEST",
        service: "dn/fixture.test@PRISENA.TEST",
        ticket: parts.ticket,
        ticket_enctype: 20,
        session_key_enctype: 20,
        session_key: parts.session_key,
        flags: parts.flags,
        authtime: parts.authtime,
        starttime: parts.starttime,
        endtime: parts.endtime,
        renew_till: None,
    };
    let expected = Expected {
        bootstrap: &bootstrap,
        supply_nonce: grant.supply_nonce,
        local_deadline_ns: grant.local_deadline_ns,
        minimum_issuer_endtime: peer::END,
    };
    let members = [member, member];
    let capsule = CapsuleSpec {
        expected,
        credentials: &members,
    };
    let length = capsule
        .encoded_len(monotonic_ns().unwrap(), peer::NOW)
        .unwrap();
    grant.capsule_bytes = length as u32;
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let mut frame = SecretFrame::allocate(&partition, expected, length).unwrap();
    capsule
        .encode(frame.receive_storage(), monotonic_ns().unwrap(), peer::NOW)
        .unwrap();
    let source = Source::decode(&source_bytes, &bootstrap).unwrap();
    let OriginalPrincipals { client, services } = original_principals(&config(), &source);
    assert_eq!(services[0].as_ref().unwrap().name_type, 2);
    assert_eq!(services[1].as_ref().unwrap().name_type, 2);
    let identities = [0, 1].map(|index| Identity {
        canonical: member.service,
        principal: services[index].as_ref().unwrap(),
    });
    let mut slot = SupplySlot::new(OriginalSupply {
        expected,
        client: Identity {
            canonical: member.client,
            principal: &client,
        },
        services: &identities,
    })
    .unwrap();
    let imported = slot
        .import(
            &frame,
            &partition,
            monotonic_ns().unwrap(),
            CheckedTime::new(peer::NOW, peer::MICROSECONDS).unwrap(),
        )
        .unwrap();
    assert_eq!(imported.len(), 2);
    assert!(
        slot.import(
            &frame,
            &partition,
            monotonic_ns().unwrap(),
            CheckedTime::new(peer::NOW, peer::MICROSECONDS).unwrap()
        )
        .is_err()
    );
    let mut changed = grant.correlation;
    changed.job[0] ^= 1;
    assert!(
        reader_supply::ReaderFunding::checkpoint(&partition, &changed, &grant.supply_nonce)
            .is_err()
    );
    drop(imported);
    drop(frame);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[tokio::test]
async fn hd12_cancel_waiting_packet_and_idle_lane_retires_without_detached_work() {
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let mut backend = Mock::new(&partition, &control);
    backend.case = Case::StopBeforeReply;
    let initial = backend
        .observe(false, grant.local_deadline_ns)
        .await
        .unwrap();
    let (result, ()) = tokio::join!(
        read_range(
            &backend,
            &initial,
            &source,
            &partition,
            &control,
            request(&bootstrap, grant)
        ),
        async {
            for _ in 0..1000 {
                if backend.observer.counts().read_requests != 0 {
                    partition.cancel();
                    return;
                }
                tokio::task::yield_now().await;
            }
            panic!("memory peer did not reach packet wait");
        }
    );
    assert!(matches!(result, Err(Failure::Canceled)));
    assert_eq!(backend.observer.counts().live_streams, 0);
    drop(initial);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());

    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let backend = Mock::new(&partition, &control);
    let (_sender, mut lane) = tokio::io::duplex(4096);
    let (result, ()) = tokio::join!(
        serve(
            &backend, &source, grant, &bootstrap, &partition, &control, &mut lane
        ),
        async {
            tokio::task::yield_now().await;
            partition.cancel();
        }
    );
    assert!(matches!(result, Err(Failure::Canceled)));
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[tokio::test]
async fn hd12_eof_attempts_burn_three_distinct_shares_without_partial_delivery() {
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let mut backend = Mock::new(&partition, &control);
    backend.case = Case::MissingLastPacket;
    let initial = backend
        .observe(false, grant.local_deadline_ns)
        .await
        .unwrap();
    assert!(matches!(
        read_range(
            &backend,
            &initial,
            &source,
            &partition,
            &control,
            request(&bootstrap, grant)
        )
        .await,
        Err(Failure::Unavailable)
    ));
    assert_eq!(backend.observer.counts().attempts, 3);
    assert_eq!(backend.observer.counts().live_streams, 0);
    assert_eq!(partition.snapshot().1.dn_attempts, 3);
    assert!(partition.dn(false, 1).is_err());
    drop(initial);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_host_eof_stops_original_authority() {
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let (host, reader) = UnixStream::pair().unwrap();
    let control = Control {
        partition: &partition,
        host_fd: reader.as_raw_fd(),
        last_wall: AtomicU64::new(0),
        #[cfg(feature = "hdfs-reader-test-barriers")]
        barrier: test_barrier::ReaderBarrierSlot::new(None),
    };
    control.check().unwrap();
    drop(host);
    assert!(matches!(control.check(), Err(Failure::Canceled)));
    assert!(partition.bytes(1).is_err());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_private_partial_frame_observes_host_cancel_and_eof_before_deadline() {
    use std::io::Write;
    for cancel_byte in [false, true] {
        let (mut host, host_control) = UnixStream::pair().unwrap();
        let (mut private_sender, mut private) = UnixStream::pair().unwrap();
        private.set_nonblocking(true).unwrap();
        private_sender.write_all(&[1, 2]).unwrap();
        let progress = AtomicUsize::new(0);
        let started = Instant::now();
        std::thread::scope(|scope| {
            let read = scope.spawn(|| {
                let mut frame = [0; 4];
                let result = read_private(
                    &mut private,
                    &host_control,
                    &mut frame,
                    monotonic_ns().unwrap() + 60_000_000_000,
                    || {
                        progress.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    },
                );
                (result, frame)
            });
            while progress.load(Ordering::SeqCst) < 2 {
                assert!(started.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            if cancel_byte {
                host.write_all(&[1]).unwrap();
            }
            drop(host);
            let (result, frame) = read.join().unwrap();
            assert!(matches!(result, Err(Failure::Canceled)));
            assert_eq!(frame[..2], [1, 2]);
        });
        // The private sender remains open across cancellation: EOF on that lane
        // cannot accidentally make this a passing test of the old blind reader.
        drop(private_sender);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}

#[tokio::test]
async fn hd12_serial_range_lane_delivers_only_fenced_bytes_then_final_completion() {
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let control = self::control(&partition);
    let backend = Mock::new(&partition, &control);
    // Small capacity forces both actual partial body writes and backpressure.
    let (mut client, mut lane) = tokio::io::duplex(97);
    let (terminal, ()) = tokio::join!(
        serve(
            &backend, &source, grant, &bootstrap, &partition, &control, &mut lane
        ),
        async {
            let mut sequence = Sequence::new(
                grant.frozen_source(source.length, &bootstrap),
                monotonic_ns().unwrap(),
            )
            .unwrap();
            let request = sequence
                .next_read(257, 1025, monotonic_ns().unwrap())
                .unwrap();
            let mut encoded = [0; HEADER_BYTES];
            request.encode(&mut encoded).unwrap();
            client.write_all(&encoded).await.unwrap();
            client.read_exact(&mut encoded).await.unwrap();
            let reply = Header::decode(&encoded).unwrap();
            reply
                .verify_reply(&request, monotonic_ns().unwrap())
                .unwrap();
            assert_eq!(reply.kind, Kind::Data);
            let mut output = [0; 1025];
            client.read_exact(&mut output).await.unwrap();
            assert_eq!(output.as_slice(), peer::oracle(257, 1025));
            sequence.complete(&request).unwrap();
            sequence
                .next_finish(monotonic_ns().unwrap())
                .unwrap()
                .encode(&mut encoded)
                .unwrap();
            client.write_all(&encoded).await.unwrap();
        }
    );
    let terminal = terminal.unwrap();
    assert!(terminal.failure.is_none());
    assert!(!terminal.canceled);
    assert_eq!(terminal.request.kind, Kind::Finish);
    assert_eq!(backend.observations.load(Ordering::SeqCst), 3);
    assert_eq!(backend.observer.counts().live_streams, 0);
    let (live, spent) = partition.snapshot();
    assert_eq!(live, partition.idle_baseline());
    assert_eq!(spent.ipc_received, (2 * HEADER_BYTES) as u64);
    assert_eq!(spent.ipc_sent, (HEADER_BYTES + 1025) as u64);
    assert_eq!(spent.ipc_admitted, spent.ipc_received + spent.ipc_sent);
}

#[test]
fn hd12_legacy_logical_remainder_is_original_burned_and_final_is_separate() {
    use nn::Funding;
    let (bootstrap, mut grant, _) = grant_and_bootstrap();
    grant.legacy_namenode.payload.logical_bytes = 5;
    grant.legacy_namenode.final_control.logical_bytes = 4;
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let payload = partition.nn(false, true).unwrap();
    assert_eq!(payload.allowance.max_admitted_logical_bytes, 5);
    let claim = |bytes| nn::Claim {
        kind: nn::ResourceKind::LogicalResponse,
        bytes,
        channels: 0,
        directories: 0,
        entries: 0,
        cursors: 0,
    };
    let before = partition.snapshot();
    assert!(payload.reserve(claim(6)).is_err());
    assert_eq!(partition.snapshot(), before);
    let response = payload.reserve(claim(5)).unwrap();
    assert_eq!(partition.snapshot().1.legacy_nn_logical_admitted, 5);
    drop(response);
    drop(payload);
    assert!(partition.nn(false, true).is_err());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
    partition.close_payload();
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    assert_eq!(final_control.allowance.max_admitted_logical_bytes, 4);
    assert!(final_control.reserve(claim(5)).is_err());
    let response = final_control.reserve(claim(4)).unwrap();
    drop(response);
    drop(final_control);
    assert_eq!(partition.snapshot().1.legacy_nn_logical_admitted, 9);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_profile_is_measured_recomputed_and_bound_before_partition() {
    use prisena_format_plugin_contract::hdfs_reader_source::{
        LAYOUT_PROFILE_BYTES, ReaderLayoutProfile,
    };
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let selected = funding::selected_layout_profile().unwrap();
    let mut frame = [0; LAYOUT_PROFILE_BYTES];
    selected
        .encode(&mut frame, &bootstrap, grant.supply_nonce)
        .unwrap();
    let decoded = ReaderLayoutProfile::decode(
        &frame,
        &bootstrap,
        grant.supply_nonce,
        monotonic_ns().unwrap(),
    )
    .unwrap();
    let nn = nn::located_file_info_reservation_quote_for_owner(
        decoded.layouts.located_reply.layout().unwrap(),
    )
    .unwrap();
    decoded
        .verify_recomputed(
            decoded
                .layouts
                .final_reservation(
                    nn.requested_bytes,
                    nn.kerberos_bytes,
                    nn.payment_count,
                    observation::MAX_DECODED_BYTES,
                )
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        ReaderLayoutProfile::digest(&frame),
        grant.layout_profile_digest
    );
    for offset in [16, 64, 424, 456] {
        let mut changed = frame;
        changed[offset] ^= 1;
        assert!(
            ReaderLayoutProfile::decode(
                &changed,
                &bootstrap,
                grant.supply_nonce,
                monotonic_ns().unwrap()
            )
            .is_err()
        );
    }
    let mut inconsistent = selected;
    inconsistent.layouts.payment.bytes += 8;
    assert!(
        inconsistent
            .verify_recomputed(
                inconsistent
                    .layouts
                    .final_reservation(
                        nn.requested_bytes,
                        nn.kerberos_bytes,
                        nn.payment_count,
                        observation::MAX_DECODED_BYTES
                    )
                    .unwrap()
            )
            .is_err()
    );
    let mut changed = grant;
    changed.layout_profile_digest[0] ^= 1;
    assert!(matches!(
        Partition::from_private_grant(changed, &bootstrap),
        Err(Failure::Protocol)
    ));
}

#[test]
fn hd12_host_report_keeps_burned_domains_distinct_and_is_not_a_receipt() {
    use nn::Funding;
    use prisena_format_plugin_contract::hdfs_reader_source::{
        READER_REPORT_BYTES, ReaderCounters, ReaderOutcome, ReaderReport,
    };
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let payload = partition.nn(false, true).unwrap();
    let reply = payload
        .reserve(nn::Claim {
            kind: nn::ResourceKind::LogicalResponse,
            bytes: 5,
            channels: 0,
            directories: 0,
            entries: 0,
            cursors: 0,
        })
        .unwrap();
    payload.record(nn::Spending::RpcAdmitted);
    payload.record(nn::Spending::LogicalResponseAdmitted(5));
    payload.record(nn::Spending::LogicalResponseDelivered(5));
    drop(reply);
    drop(payload);
    partition.close_payload();
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    drop(final_control);
    partition.admit_ipc(READER_REPORT_BYTES, false).unwrap();
    let (_, spent) = partition.snapshot();
    let report = ReaderReport {
        outcome: ReaderOutcome::Failed,
        failure: Some(reader_range::Failure::SourceChanged),
        counters: ReaderCounters {
            legacy_nn_connections_assigned: spent.legacy_nn_connections_assigned,
            legacy_nn_calls_assigned: spent.legacy_nn_calls_assigned,
            legacy_nn_stream_assigned: spent.legacy_nn_stream_assigned,
            legacy_nn_logical_assigned: spent.legacy_nn_logical_assigned,
            legacy_nn_logical_admitted: spent.legacy_nn_logical_admitted,
            nn_calls_admitted: spent.nn_calls,
            nn_logical_delivered: spent.logical_delivered,
            matching_nn_calls_assigned: spent.matching_nn_calls_assigned,
            matching_nn_attempts_assigned: spent.matching_nn_attempts_assigned,
            matching_nn_stream_assigned: spent.matching_nn_stream_assigned,
            ipc_admitted: spent.ipc_admitted,
            ..ReaderCounters::default()
        },
    };
    assert!(
        report.counters.legacy_nn_logical_assigned > report.counters.legacy_nn_logical_admitted
    );
    let mut frame = [0; READER_REPORT_BYTES];
    report.encode(&mut frame, grant).unwrap();
    assert_eq!(
        ReaderReport::decode(&frame, grant, monotonic_ns().unwrap()),
        Ok(report)
    );
    let mut stale = grant;
    stale.correlation.format_worker_readiness[0] ^= 1;
    assert!(ReaderReport::decode(&frame, stale, monotonic_ns().unwrap()).is_err());
    let mut enlarged = report;
    enlarged.counters.legacy_nn_logical_assigned = 513 * 1024 * 1024;
    assert!(enlarged.encode(&mut frame, grant).is_err());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_legacy_nn_exhaustion_does_not_borrow_dn_or_final_and_unused_stays_burned() {
    let (bootstrap, mut grant, _) = grant_and_bootstrap();
    grant.legacy_namenode.payload.connections = 1;
    grant.legacy_namenode.payload.calls = 1;
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let funding = partition.nn(false, true).unwrap();
    drop(funding);
    assert!(partition.nn(false, true).is_err());
    assert_eq!(partition.snapshot().1.legacy_nn_connections_assigned, 1);
    assert_eq!(partition.snapshot().1.legacy_nn_logical_admitted, 0);
    assert_eq!(
        partition.snapshot().1.legacy_nn_logical_assigned,
        8 * 1024 * 1024
    );
    let dn = partition.dn(true, 1537).unwrap();
    drop(dn);
    partition.close_payload();
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    drop(final_control);
    assert_eq!(partition.snapshot().1.legacy_nn_connections_assigned, 2);
    assert_eq!(partition.snapshot().1.matching_dn_attempts_assigned, 1);
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[cfg(target_os = "macos")]
#[test]
fn hd12_private_source_refuses_small_ipc_before_body_read() {
    use std::io::{Read, Write};
    let (bootstrap, grant, source) = grant_and_bootstrap_with_ipc(1);
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let (host, reader_host) = UnixStream::pair().unwrap();
    let (mut sender, private) = UnixStream::pair().unwrap();
    let mut unread = private.try_clone().unwrap();
    unread.set_nonblocking(true).unwrap();
    let (_range_peer, range) = UnixStream::pair().unwrap();
    range.set_nonblocking(true).unwrap();
    sender.write_all(&source).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (timely, result) = std::thread::scope(|scope| {
        scope.spawn(|| {
            tx.send(run_imported(
                &bootstrap,
                &reader_host,
                private,
                range,
                grant,
                &partition,
                #[cfg(feature = "hdfs-reader-test-barriers")]
                None,
                #[cfg(feature = "hdfs-reader-test-barriers")]
                None,
            ))
            .unwrap();
        });
        let result = rx.recv_timeout(Duration::from_millis(500));
        let timely = result.is_ok();
        drop(host); // also retires the old blind receiver before a red assertion
        let result = result.unwrap_or_else(|_| rx.recv_timeout(Duration::from_secs(2)).unwrap());
        (timely, result)
    });
    assert!(timely, "IPC refusal must precede private-body receiving");
    assert!(matches!(result, Err(Failure::Limit)));
    let mut first = [0];
    unread.read_exact(&mut first).unwrap();
    assert_eq!(first[0], source[0], "the source body must remain unread");
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_private_capsule_refuses_ipc_before_backing_allocation() {
    let (bootstrap, grant, _) = grant_and_bootstrap_with_ipc(1);
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let before = partition.snapshot();
    let expected = Expected {
        bootstrap: &bootstrap,
        supply_nonce: grant.supply_nonce,
        local_deadline_ns: grant.local_deadline_ns,
        minimum_issuer_endtime: peer::END,
    };
    let result = SecretFrame::allocate(&partition, expected, 4096);
    assert!(
        matches!(result, Err(reader_supply::Failure::Funding)),
        "complete IPC frame backing must be prepaid before allocation"
    );
    assert_eq!(partition.snapshot(), before);
}

#[test]
fn hd12_private_frame_ipc_follows_actual_owner_and_overlapping_source_range() {
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let baseline = partition.snapshot().0;
    let source = buffer(&partition, grant.source_bytes as usize, true).unwrap();
    let source_bytes = source.charged_bytes();
    assert_eq!(partition.snapshot().0.ipc, source_bytes);
    let source_live = partition.snapshot().0;
    let expected = Expected {
        bootstrap: &bootstrap,
        supply_nonce: grant.supply_nonce,
        local_deadline_ns: grant.local_deadline_ns,
        minimum_issuer_endtime: peer::END,
    };
    let mut retained = Some(SecretFrame::allocate(&partition, expected, 4096).unwrap());
    assert_eq!(partition.snapshot().0.ipc, source_bytes + 4096);
    assert_eq!(retained.as_ref().unwrap().as_bytes().len(), 4096);
    let handed_off = retained.take().unwrap();
    assert_eq!(partition.snapshot().0.ipc, source_bytes + 4096);
    drop(handed_off);
    assert_eq!(partition.snapshot().0, source_live);
    let range = buffer(&partition, 1025, true).unwrap();
    assert_eq!(
        partition.snapshot().0.ipc,
        source_bytes + range.charged_bytes()
    );
    let remaining = grant.predebited.ipc_live_bytes as usize - partition.snapshot().0.ipc;
    let pressure = partition.ipc(remaining).unwrap();
    let full = partition.snapshot().0;
    assert!(matches!(
        SecretFrame::allocate(&partition, expected, 4096),
        Err(reader_supply::Failure::Funding)
    ));
    assert_eq!(partition.snapshot().0, full);
    drop(pressure);
    drop(source);
    assert_eq!(partition.snapshot().0.ipc, range.charged_bytes());
    drop(range);
    assert_eq!(partition.snapshot().0, baseline);
}

/// The real selected NN claim sequence must coexist with ordinary persistent
/// source/service owners inside the SAME original predebit. The earlier Mock
/// observe seam only allocated the NN controller and missed these phase claims.
#[test]
fn hd12_selected_nn_payload_and_final_share_original_capacity_serially() {
    use nn::Funding;
    const MIB: usize = 1024 * 1024;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let profile = funding::selected_layout_profile().unwrap();
    let quote = nn::located_file_info_reservation_quote::<funding::Payment>().unwrap();
    assert_eq!(
        quote.kerberos_bytes,
        11 * MIB + nn::CONNECTION_RUST_OWNER_BYTES
    );
    assert!(profile.final_reservation.kerberos_bytes >= quote.kerberos_bytes as u64);
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    // Representative original persistent source/configuration and imported
    // service payments; neither is permitted to borrow future final capacity.
    let source = partition.bytes(MIB).unwrap();
    let services = partition.crypto(256 * 1024).unwrap();
    for final_control in [false, true] {
        let nn = partition.nn(final_control, true).unwrap();
        let mut connection = nn_phase_claim(
            nn::ResourceKind::Connection,
            nn::CONNECTION_PLATFORM_BYTES + nn::CONNECTION_RUST_OWNER_BYTES,
        );
        connection.channels = 1;
        let connection = nn.reserve_connection(connection, nn.allowance).unwrap();
        let context = nn
            .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * MIB))
            .unwrap();
        let raw = nn
            .reserve(nn_phase_claim(nn::ResourceKind::CryptoControl, 2 * MIB))
            .unwrap();
        println!(
            "READER_NN_PHASE final={final_control} final_quote={} live_before_decoded={} original_kerberos={}",
            profile.final_reservation.kerberos_bytes,
            partition.snapshot().0.kerberos,
            grant.predebited.kerberos_bytes
        );
        let decoded = nn
            .reserve(nn_phase_claim(nn::ResourceKind::DecodedRecord, 3 * MIB))
            .expect("source-qualified NN transient peak must fit original phase capacity");
        assert!(partition.snapshot().0.kerberos as u64 <= grant.predebited.kerberos_bytes);
        nn.record(nn::Spending::RpcAdmitted);
        drop((decoded, raw, context, connection, nn));
        if !final_control {
            partition.close_payload();
            partition.begin_final().unwrap();
        }
    }
    let spent = partition.snapshot().1;
    assert_eq!(spent.nn_calls, 2);
    assert_eq!(spent.legacy_nn_connections_assigned, 2);
    assert_eq!(spent.matching_nn_attempts_assigned, 2);
    drop((source, services));
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

fn nn_phase_claim(kind: nn::ResourceKind, bytes: usize) -> nn::Claim {
    nn::Claim {
        kind,
        bytes,
        channels: 0,
        directories: 0,
        entries: 0,
        cursors: 0,
    }
}

#[test]
fn hd12_final_transition_waits_for_detached_nn_temporary_payment() {
    use nn::Funding;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let payload = partition.nn(false, true).unwrap();
    let context = payload
        .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * 1024 * 1024))
        .unwrap();
    drop(payload); // controller/socket absence is not retirement of its child
    partition.close_payload();
    assert!(
        partition.begin_final().is_err(),
        "a child NN payment still owns original debt"
    );
    drop(context);
    partition.begin_final().unwrap();
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_nn_phase_capacity_cannot_fund_persistent_or_escaped_output() {
    use nn::Funding;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let floor = funding::selected_layout_profile()
        .unwrap()
        .final_reservation;
    let persistent_bytes = grant.predebited.live_bytes as usize
        - floor.bytes as usize
        - partition.snapshot().0.bytes
        - std::mem::size_of::<funding::Payment>();
    let persistent = partition.bytes(persistent_bytes).unwrap();
    let payload = partition.nn(false, true).unwrap();
    let context = payload
        .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * 1024 * 1024))
        .unwrap();
    let before = partition.snapshot();
    assert!(partition.bytes(1).is_err());
    assert!(partition.crypto(1).is_err());
    assert!(partition.ipc(1).is_err());
    for kind in [nn::ResourceKind::Control, nn::ResourceKind::LogicalResponse] {
        assert!(payload.reserve(nn_phase_claim(kind, 1)).is_err());
    }
    assert_eq!(
        partition.snapshot(),
        before,
        "persistent refusal commits nothing"
    );
    assert!(
        payload
            .reserve(nn_phase_claim(
                nn::ResourceKind::DecodedRecord,
                grant.predebited.kerberos_bytes as usize
            ))
            .is_err()
    );
    assert_eq!(
        partition.snapshot(),
        before,
        "temporary work still obeys actual total capacity"
    );
    drop((context, payload, persistent));
    partition.close_payload();
    partition.begin_final().unwrap();
    assert!(partition.native_retired());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[test]
fn hd12_closed_payload_rejects_every_nn_claim_and_live_controller_blocks_final() {
    use nn::Funding;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let payload = partition.nn(false, true).unwrap();
    partition.close_payload();
    let before = partition.snapshot();
    for kind in [
        nn::ResourceKind::Context,
        nn::ResourceKind::CryptoControl,
        nn::ResourceKind::DecodedRecord,
        nn::ResourceKind::Control,
        nn::ResourceKind::LogicalResponse,
    ] {
        assert!(payload.reserve(nn_phase_claim(kind, 1)).is_err());
    }
    assert_eq!(partition.snapshot(), before);
    assert!(partition.begin_final().is_err());
    assert!(!partition.native_retired());
    drop(payload);
    partition.begin_final().unwrap();
    assert!(partition.native_retired());
}

#[test]
fn hd12_final_decoded_owner_keeps_completion_unretired_until_buffer_drop() {
    use nn::Funding;
    use std::cell::Cell;
    struct AfterBuffer<'a>(&'a Partition, &'a Cell<bool>);
    impl Drop for AfterBuffer<'_> {
        fn drop(&mut self) {
            assert!(!self.0.native_retired(), "payment must outlive its buffer");
            self.1.set(true);
        }
    }
    struct Owned<'a> {
        _bytes: Vec<u8>,
        _after_buffer: AfterBuffer<'a>,
        _payment: funding::Payment,
    }
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    partition.close_payload();
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    let payment = final_control
        .reserve(nn_phase_claim(
            nn::ResourceKind::DecodedRecord,
            3 * 1024 * 1024,
        ))
        .unwrap();
    let observed = Cell::new(false);
    let owned = Owned {
        _bytes: vec![0x39; 1024],
        _after_buffer: AfterBuffer(&partition, &observed),
        _payment: payment,
    };
    final_control.record(nn::Spending::RpcAdmitted);
    drop(final_control);
    assert_eq!(partition.snapshot().0.nn, 0);
    assert!(
        !partition.native_retired(),
        "same predicate used before ReaderDone and Done"
    );
    let spent = partition.snapshot().1;
    drop(owned);
    assert!(observed.get());
    assert!(partition.native_retired());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
    assert_eq!(
        partition.snapshot().1,
        spent,
        "retirement never refunds burned assignments"
    );
}

#[test]
fn hd12_cancel_and_accounting_fault_keep_nn_debt_until_actual_drop() {
    use nn::Funding;
    for fault in [false, true] {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let payload = partition.nn(false, true).unwrap();
        let child = payload
            .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * 1024 * 1024))
            .unwrap();
        if fault {
            payload.record(nn::Spending::StreamSent(u64::MAX));
            payload.record(nn::Spending::StreamSent(1));
        } else {
            partition.cancel();
        }
        partition.close_payload();
        assert!(partition.begin_final().is_err());
        assert!(partition.nn(true, true).is_err());
        assert!(!partition.native_retired());
        let spent = partition.snapshot().1;
        drop((child, payload));
        assert_eq!(partition.snapshot().0, partition.idle_baseline());
        assert_eq!(partition.snapshot().1, spent);
        assert_eq!(
            partition.native_retired(),
            !fault,
            "fault remains sticky after physical retirement"
        );
    }
}

#[test]
fn hd12_protected_floor_funds_complete_final_quote_with_maximum_persistent_services() {
    use nn::Funding;
    const MIB: usize = 1024 * 1024;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let floor = funding::selected_layout_profile()
        .unwrap()
        .final_reservation;
    let maximum_services = grant.predebited.kerberos_bytes as usize
        - floor.kerberos_bytes as usize
        - partition.snapshot().0.kerberos;
    let services = partition.crypto(maximum_services).unwrap();
    assert!(partition.crypto(1).is_err());
    let payload = partition.nn(false, true).unwrap();
    let context = payload
        .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * MIB))
        .unwrap();
    assert!(
        partition.crypto(1).is_err(),
        "temporary borrowing never enlarges persistent capacity"
    );
    drop((context, payload));
    partition.close_payload();
    partition.begin_final().unwrap();
    let final_control = partition.nn(true, true).unwrap();
    let mut connection = nn_phase_claim(
        nn::ResourceKind::Connection,
        nn::CONNECTION_PLATFORM_BYTES + nn::CONNECTION_RUST_OWNER_BYTES,
    );
    connection.channels = 1;
    let mut permits = vec![
        final_control
            .reserve_connection(connection, final_control.allowance)
            .unwrap(),
    ];
    permits.push(
        final_control
            .reserve(nn_phase_claim(nn::ResourceKind::Context, 2 * MIB))
            .unwrap(),
    );
    // Exercise the complete source-qualified conservative sum, even though
    // these four handshake/send workspaces do not all overlap in production.
    for _ in 0..4 {
        permits.push(
            final_control
                .reserve(nn_phase_claim(nn::ResourceKind::CryptoControl, MIB))
                .unwrap(),
        );
    }
    permits.push(
        final_control
            .reserve(nn_phase_claim(nn::ResourceKind::CryptoControl, 2 * MIB))
            .unwrap(),
    );
    permits.push(
        final_control
            .reserve(nn_phase_claim(nn::ResourceKind::DecodedRecord, 3 * MIB))
            .unwrap(),
    );
    assert_eq!(
        partition.snapshot().0.kerberos as u64,
        grant.predebited.kerberos_bytes
    );
    assert!(partition.crypto(1).is_err());
    drop((permits, final_control, services));
    assert!(partition.native_retired());
    assert_eq!(partition.snapshot().0, partition.idle_baseline());
}

#[cfg(feature = "hdfs-reader-test-barriers")]
fn barrier_pending(
    bootstrap: &Bootstrap,
    grant: Grant,
    phase: prisena_format_plugin_contract::reader_test_barrier::Phase,
) -> prisena_format_plugin_contract::hdfs_reader_startup_shape::ReaderPendingBarrier {
    use prisena_format_plugin_contract::{
        hdfs_reader_startup_shape::ReaderPendingBarrier, reader_test_barrier as wire,
    };
    let now = monotonic_ns().unwrap();
    ReaderPendingBarrier {
        arm: wire::Frame::arm(
            phase,
            bootstrap.digest(),
            grant.supply_nonce,
            [31; 32],
            grant.local_deadline_ns,
            now,
        )
        .unwrap(),
        received_at_ns: now,
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn hd16_foreign_arm_never_activates_or_spends_wire_quota() {
    use prisena_format_plugin_contract::reader_test_barrier as wire;
    let (bootstrap, grant, _) = grant_and_bootstrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let mut pending = barrier_pending(&bootstrap, grant, wire::Phase::AfterInitial);
    pending.arm.supply_nonce[0] ^= 1;
    let before = partition.snapshot();
    assert!(matches!(
        test_barrier::activate(Some(pending), &bootstrap, grant, &partition),
        Err(Failure::Protocol)
    ));
    assert_eq!(partition.snapshot().0, before.0);
    assert_eq!(partition.snapshot().1.ipc_admitted, before.1.ipc_admitted);
}
#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn hd16_real_control_eof_and_early_release_fail_closed() {
    use prisena_format_plugin_contract::reader_test_barrier as wire;
    use std::io::{Read, Write};
    for early in [false, true] {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let pending = barrier_pending(&bootstrap, grant, wire::Phase::AfterData);
        let arm = pending.arm;
        let _payment = partition
            .reserve(Live {
                bytes: size_of::<Control<'_>>() + test_barrier::temporary_bytes(true),
                ipc: wire::FRAME_BYTES,
                ..Live::default()
            })
            .unwrap();
        let (reader, mut peer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let control = Control {
            partition: &partition,
            host_fd: reader.as_raw_fd(),
            last_wall: AtomicU64::new(0),
            barrier: test_barrier::ReaderBarrierSlot::new(
                test_barrier::activate(Some(pending), &bootstrap, grant, &partition).unwrap(),
            ),
        };
        if early {
            let release = wire::Frame {
                kind: wire::Kind::Release,
                range_sequence: 7,
                ..arm
            };
            let mut raw = [0; wire::FRAME_BYTES];
            release.encode(&mut raw).unwrap();
            peer.write_all(&raw).unwrap();
            assert_eq!(
                control.test_barrier(wire::Phase::AfterData, 7),
                Err(Failure::Canceled)
            );
        } else {
            let waiter = std::thread::spawn(move || {
                let mut raw = [0; wire::FRAME_BYTES];
                peer.read_exact(&mut raw).unwrap();
                assert_eq!(wire::Frame::decode(&raw).unwrap().kind, wire::Kind::Reached);
                drop(peer);
            });
            assert_eq!(
                control.test_barrier(wire::Phase::AfterData, 7),
                Err(Failure::Canceled)
            );
            waiter.join().unwrap();
        }
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn hd16_after_data_follows_real_crc_before_fresh_observation_or_output() {
    use prisena_format_plugin_contract::reader_test_barrier as wire;
    use std::io::{Read, Write};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (bootstrap, grant, bytes) = grant_and_bootstrap();
    let source = Source::decode(&bytes, &bootstrap).unwrap();
    let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
    let pending = barrier_pending(&bootstrap, grant, wire::Phase::AfterData);
    let _payment = partition
        .reserve(Live {
            bytes: size_of::<Control<'_>>() + test_barrier::temporary_bytes(true),
            ipc: wire::FRAME_BYTES,
            ..Live::default()
        })
        .unwrap();
    let (reader, mut peer) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let control = Control {
        partition: &partition,
        host_fd: reader.as_raw_fd(),
        last_wall: AtomicU64::new(0),
        barrier: test_barrier::ReaderBarrierSlot::new(
            test_barrier::activate(Some(pending), &bootstrap, grant, &partition).unwrap(),
        ),
    };
    let backend = Mock::new(&partition, &control);
    let initial = runtime
        .block_on(backend.observe(false, grant.local_deadline_ns))
        .unwrap();
    let requested = request(&bootstrap, grant);
    std::thread::scope(|scope| {
        let observations = &backend.observations;
        let observer = backend.observer.clone();
        let peer = scope.spawn(move || {
            let mut raw = [0; wire::FRAME_BYTES];
            peer.read_exact(&mut raw).unwrap();
            let reached = wire::Frame::decode(&raw).unwrap();
            assert_eq!(reached.phase, wire::Phase::AfterData);
            assert_eq!(reached.range_sequence, requested.request);
            assert_eq!(
                observations.load(Ordering::SeqCst),
                1,
                "post-range observation must not run while held"
            );
            assert_eq!(
                observer.counts().acknowledgements,
                1,
                "real DN/CRC success precedes hold"
            );
            assert_eq!(observer.counts().live_streams, 0);
            wire::Frame {
                kind: wire::Kind::Release,
                ..reached
            }
            .encode(&mut raw)
            .unwrap();
            peer.write_all(&raw).unwrap();
            peer
        });
        let output = runtime
            .block_on(read_range(
                &backend, &initial, &source, &partition, &control, requested,
            ))
            .unwrap();
        assert_eq!(output.values(), peer::oracle(257, 1025));
        assert_eq!(backend.observations.load(Ordering::SeqCst), 2);
        let mut host = peer.join().unwrap();
        control
            .test_barrier(wire::Phase::AfterData, requested.request + 1)
            .unwrap();
        host.set_nonblocking(true).unwrap();
        let mut byte = [0];
        assert_eq!(
            host.read(&mut byte).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    });
}

#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn hd16_initial_and_finish_points_precede_requests_and_final_observation() {
    use prisena_format_plugin_contract::reader_test_barrier as wire;
    use std::io::{Read, Write};
    for phase in [wire::Phase::AfterInitial, wire::Phase::BeforeFinal] {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (bootstrap, grant, bytes) = grant_and_bootstrap();
        let source = Source::decode(&bytes, &bootstrap).unwrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let pending = barrier_pending(&bootstrap, grant, phase);
        let _payment = partition
            .reserve(Live {
                bytes: size_of::<Control<'_>>() + test_barrier::temporary_bytes(true),
                ipc: wire::FRAME_BYTES,
                ..Live::default()
            })
            .unwrap();
        let (reader, mut peer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let control = Control {
            partition: &partition,
            host_fd: reader.as_raw_fd(),
            last_wall: AtomicU64::new(0),
            barrier: test_barrier::ReaderBarrierSlot::new(
                test_barrier::activate(Some(pending), &bootstrap, grant, &partition).unwrap(),
            ),
        };
        let backend = Mock::new(&partition, &control);
        let (mut sender, mut lane) = tokio::io::duplex(4096);
        let mut sequence = Sequence::new(
            grant.frozen_source(source.length, &bootstrap),
            monotonic_ns().unwrap(),
        )
        .unwrap();
        let finish = sequence.next_finish(monotonic_ns().unwrap()).unwrap();
        let mut raw = [0; HEADER_BYTES];
        finish.encode(&mut raw).unwrap();
        runtime.block_on(sender.write_all(&raw)).unwrap();
        std::thread::scope(|scope| {
            let observations = &backend.observations;
            let observer = backend.observer.clone();
            let partition = &partition;
            let peer = scope.spawn(move || {
                let mut raw = [0; wire::FRAME_BYTES];
                peer.read_exact(&mut raw).unwrap();
                let reached = wire::Frame::decode(&raw).unwrap();
                assert_eq!(reached.phase, phase);
                assert_eq!(
                    reached.range_sequence,
                    if phase == wire::Phase::AfterInitial {
                        0
                    } else {
                        finish.request
                    }
                );
                assert_eq!(
                    observations.load(Ordering::SeqCst),
                    1,
                    "no final/post observation before release"
                );
                assert_eq!(
                    observer.counts().attempts,
                    0,
                    "no DN request at initial/final hold"
                );
                assert_eq!(
                    partition.test_barrier_phases(),
                    (phase == wire::Phase::BeforeFinal, false),
                    "Finish closes payload but may not begin final while held"
                );
                wire::Frame {
                    kind: wire::Kind::Release,
                    ..reached
                }
                .encode(&mut raw)
                .unwrap();
                peer.write_all(&raw).unwrap();
                peer
            });
            let terminal = runtime
                .block_on(serve(
                    &backend, &source, grant, &bootstrap, partition, &control, &mut lane,
                ))
                .unwrap();
            assert!(terminal.failure.is_none());
            assert!(!terminal.canceled);
            assert_eq!(backend.observations.load(Ordering::SeqCst), 2);
            let _host = peer.join().unwrap();
        });
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
#[test]
fn hd16_wrong_full_echo_cancel_and_frozen_expiry_publish_no_range() {
    use prisena_format_plugin_contract::reader_test_barrier as wire;
    use std::io::{Read, Write};
    for mode in 0..3 {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (bootstrap, mut grant, bytes) = grant_and_bootstrap();
        if mode == 2 {
            grant.local_deadline_ns = monotonic_ns().unwrap() + 500_000_000;
        }
        let source = Source::decode(&bytes, &bootstrap).unwrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let pending = barrier_pending(&bootstrap, grant, wire::Phase::AfterData);
        let frozen = pending.arm.hold_deadline_ns;
        let _payment = partition
            .reserve(Live {
                bytes: size_of::<Control<'_>>() + test_barrier::temporary_bytes(true),
                ipc: wire::FRAME_BYTES,
                ..Live::default()
            })
            .unwrap();
        let (reader, mut peer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let control = Control {
            partition: &partition,
            host_fd: reader.as_raw_fd(),
            last_wall: AtomicU64::new(0),
            barrier: test_barrier::ReaderBarrierSlot::new(
                test_barrier::activate(Some(pending), &bootstrap, grant, &partition).unwrap(),
            ),
        };
        let backend = Mock::new(&partition, &control);
        let initial = runtime
            .block_on(backend.observe(false, grant.local_deadline_ns))
            .unwrap();
        let requested = request(&bootstrap, grant);
        std::thread::scope(|scope| {
            let account = &partition;
            let peer = scope.spawn(move || {
                let mut raw = [0; wire::FRAME_BYTES];
                peer.read_exact(&mut raw).unwrap();
                let reached = wire::Frame::decode(&raw).unwrap();
                assert_eq!(reached.hold_deadline_ns, frozen);
                if mode == 0 {
                    wire::Frame {
                        kind: wire::Kind::Release,
                        range_sequence: reached.range_sequence + 1,
                        ..reached
                    }
                    .encode(&mut raw)
                    .unwrap();
                    peer.write_all(&raw).unwrap();
                } else if mode == 1 {
                    account.cancel();
                }
                peer // actual control owner stays live in thread result through wait
            });
            let result = runtime.block_on(read_range(
                &backend, &initial, &source, &partition, &control, requested,
            ));
            assert_eq!(
                result.err(),
                Some(match mode {
                    0 => Failure::Protocol,
                    1 => Failure::Canceled,
                    _ => Failure::Expired,
                })
            );
            assert_eq!(
                backend.observations.load(Ordering::SeqCst),
                1,
                "no post-observe/output on rejected release/cancel/expiry"
            );
            assert!(
                monotonic_ns().unwrap() < frozen + 1_000_000_000,
                "hold cannot refresh its deadline"
            );
            let _host = peer.join().unwrap();
        });
    }
}
