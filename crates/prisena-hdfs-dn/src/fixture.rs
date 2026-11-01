//! B-HD31 ignored protocol-library check on HD-8's owned `read` fixture.
//! This test alone opens sockets, only fixed loopback KDC/NN/GSS tuples. It
//! never launches Docker, prints a credential/path/block identity, or activates
//! the Reader/application. Its synchronous KDC/NN helpers are test scaffolding.
use super::*;
use krb5::host::{AllocationKind, ExchangeAllowance, HostFailure, HostFunding, HostIo, HostResult};
use prisena_hdfs_auth::{AcquisitionIo, AcquisitionLimits};
use prisena_hdfs_file_observation as observation;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream as BlockingStream};
use std::time::{SystemTime, UNIX_EPOCH};

const NN_PROTOCOL: &[u8] = b"org.apache.hadoop.hdfs.protocol.ClientProtocol";
const CLIENT_ID: [u8; 16] = [0x34; 16];
fn now() -> CheckedTime {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("fixture clock");
    CheckedTime::new(time.as_secs() as i64, time.subsec_micros()).expect("fixture time bounds")
}
struct FixtureControl;
impl Control for FixtureControl {
    fn checkpoint(&self) -> Result<CheckedTime> {
        Ok(now())
    }
    async fn changed(&self) {
        std::future::pending::<()>().await;
    }
}
impl observation::Control for FixtureControl {
    fn checkpoint(&self) -> observation::Result<()> {
        Ok(())
    }
}
impl HostFunding for TestFunding {
    type Permit = Permit;
    fn reserve(&self, _: AllocationKind, bytes: usize) -> HostResult<Permit> {
        Funding::reserve(
            self,
            Claim {
                kind: ResourceKind::CryptoControl,
                bytes,
            },
        )
        .map_err(|_| HostFailure::Budget)
    }
}
pub(super) struct ObservationBuffer<T> {
    values: Vec<T>,
    charged: usize,
    _payment: Permit,
}
impl<T: Send> observation::Storage<T> for ObservationBuffer<T> {
    fn values(&self) -> &[T] {
        &self.values
    }
    fn values_mut(&mut self) -> &mut [T] {
        &mut self.values
    }
    fn charged_bytes(&self) -> usize {
        self.charged
    }
}
impl observation::Funding for TestFunding {
    type Permit = Permit;
    type Buffer<T: Copy + Send + 'static> = ObservationBuffer<T>;
    fn reserve_owner(&self, claim: observation::OwnerClaim) -> observation::Result<Permit> {
        Funding::reserve(
            self,
            Claim {
                kind: ResourceKind::Control,
                bytes: claim.inline_bytes,
            },
        )
        .map_err(|_| observation::Failure::Funding)
    }
    fn allocate<T: Copy + Send + 'static>(
        &self,
        claim: observation::AllocationClaim,
        initial: T,
    ) -> observation::Result<ObservationBuffer<T>> {
        let charged = claim
            .layout_bytes
            .checked_add(core::mem::size_of::<ObservationBuffer<T>>())
            .ok_or(observation::Failure::Funding)?;
        if charged > claim.max_charged_bytes {
            return Err(observation::Failure::Funding);
        }
        let payment = Funding::reserve(
            self,
            Claim {
                kind: ResourceKind::Control,
                bytes: charged,
            },
        )
        .map_err(|_| observation::Failure::Funding)?;
        Ok(ObservationBuffer {
            values: vec![initial; claim.elements],
            charged,
            _payment: payment,
        })
    }
    fn record(&self, _: observation::Spending) {}
}
struct KdcIo;
impl HostIo for KdcIo {
    type Reply = Vec<u8>;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        Ok(now())
    }
    async fn exchange(&self, request: &[u8], allowance: ExchangeAllowance) -> HostResult<Vec<u8>> {
        let remaining = allowance
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or(HostFailure::Deadline)?;
        let mut socket = BlockingStream::connect_timeout(
            &"127.0.0.1:18088".parse().unwrap(),
            remaining.min(Duration::from_secs(5)),
        )
        .map_err(|_| HostFailure::Transport)?;
        socket
            .set_read_timeout(Some(remaining))
            .map_err(|_| HostFailure::Transport)?;
        socket
            .set_write_timeout(Some(remaining))
            .map_err(|_| HostFailure::Transport)?;
        socket
            .write_all(&(request.len() as u32).to_be_bytes())
            .map_err(|_| HostFailure::Transport)?;
        socket
            .write_all(request)
            .map_err(|_| HostFailure::Transport)?;
        let mut prefix = [0; 4];
        socket
            .read_exact(&mut prefix)
            .map_err(|_| HostFailure::Transport)?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length == 0 || length > allowance.max_reply_bytes {
            return Err(HostFailure::Protocol);
        }
        let mut reply = vec![0; length];
        socket
            .read_exact(&mut reply)
            .map_err(|_| HostFailure::Transport)?;
        // The KDC may already have closed its side; macOS then reports
        // ENOTCONN, which is not a failed exchange.
        let _ = socket.shutdown(Shutdown::Both);
        Ok(reply)
    }
}

/// Coordinator only: after `up --profile read` and `verify`, acquire alice's
/// fixture service credentials, make one bounded getLocatedFileInfo, and read
/// an exact range across the first two blocks. No fixture is started here.
#[tokio::test(flavor = "current_thread")]
#[ignore = "B-HD31: coordinator must start and verify HD-8 read fixture outside the sandbox"]
async fn b_hd31_read_fixture_cross_block_range() {
    let funding = TestFunding::new();
    {
        let config = config("alice@PRISENA.TEST", "dn/fixture.test@PRISENA.TEST");
        let state = std::env::var_os("PRISENA_HDFS_FIXTURE_STATE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "/private/tmp/prisena-hdfs-acceptance".into());
        let keytab = std::fs::read(state.join("keytabs/alice.keytab"))
            .map_err(|_| "fixture keytab read failed")
            .unwrap();
        let subset = [config.namenode(), config.datanode_mappings()[0].service()];
        let mut prepared = prisena_hdfs_auth::prepare(&config, &keytab, &subset, &funding).unwrap();
        let kdc = AcquisitionIo::new(KdcIo);
        let mut acquisition = prepared
            .begin(
                &kdc,
                &funding,
                AcquisitionLimits {
                    deadline: Instant::now() + Duration::from_secs(60),
                    max_exchanges: 73,
                    max_logical_bytes: 16 * 1024 * 1024,
                    lifetime: Duration::from_secs(600),
                },
            )
            .unwrap();
        let credentials = acquisition.run().await.unwrap();
        let nn = credentials.credential(0).expect("fixture NN credential");
        let dn = credentials.credential(1).expect("fixture DN credential");
        let mut transport = FixtureNn::connect(nn);
        let root = prisena_hdfs_contract::HdfsMountedRootV1::new("/acceptance/alice").unwrap();
        let path = prisena_hdfs_contract::HdfsAbsolutePath::new("/acceptance/alice/oracle.parquet")
            .unwrap();
        let request = observation::ObservationRequest::new(&root, &path, 0, &CLIENT_ID).unwrap();
        let mut body = vec![0; request.encoded_body_bytes()];
        let body = request.encode_body(&mut body).unwrap();
        let (length, logical) = transport.observe(body);
        let observed = observation::observe(
            &request,
            length,
            &logical,
            &config,
            &funding,
            &FixtureControl,
        )
        .unwrap();
        let observation::LocatedObservation::Closed(observed) = observed else {
            panic!("fixture requires a closed file");
        };
        let first = observed.content().block(0).expect("fixture first block");
        let second = observed.content().block(1).expect("fixture second block");
        assert_eq!(first.offset + first.length, second.offset);
        let range_offset = second.offset - 257;
        let range_length = 1025u64;
        assert!(range_offset + range_length <= second.offset + second.length);
        let oracle_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet");
        let oracle = std::fs::read(oracle_path)
            .map_err(|_| "fixture oracle read failed")
            .unwrap();
        assert_eq!(observed.content().length(), oracle.len() as u64);
        let mut combined = Vec::new();
        let mut crc_chunks = 0;
        for ordinal in 0..2 {
            let block = observed.content().block(ordinal).unwrap();
            let access = observed.private_access().block(ordinal).unwrap();
            let replica = access.replica(0).expect("fixture replica");
            let mapping = replica.configured_mapping();
            assert_eq!(mapping.advertised_endpoint().port(), 19866);
            assert_eq!(mapping.service().endpoint().port(), 19868);
            let token = access.token();
            let start = range_offset.max(block.offset);
            let end = (range_offset + range_length).min(block.offset + block.length);
            let segment = Segment {
                block: Block {
                    pool: block.pool_id,
                    id: block.block_id,
                    generation: block.generation_stamp,
                    length: block.length,
                },
                token: BlockToken {
                    identifier: token.identifier(),
                    password: token.password(),
                    kind: token.kind(),
                    service: token.service(),
                },
                offset: start - block.offset,
                length: end - start,
            };
            let output = read_segment(
                DataNodeBinding {
                    config: &config,
                    mapping_ordinal: replica.configured_mapping_ordinal(),
                    numeric: "127.0.0.1:19868".parse().unwrap(),
                },
                segment,
                dn,
                &FixtureControl,
                &funding,
                Limits {
                    deadline: Instant::now() + Duration::from_secs(15),
                    ..limits()
                },
            )
            .await
            .unwrap();
            let proof = output.proof();
            assert_eq!(output.as_bytes(), &oracle[start as usize..end as usize]);
            assert_eq!(proof.message_key_enctype, 20);
            assert_eq!(proof.expected_key_bytes, 32);
            assert!(proof.auth_conf && proof.acknowledged && proof.eof);
            assert!(proof.progress.validated_checksums > 0);
            crc_chunks += proof.progress.validated_checksums;
            combined.extend_from_slice(output.as_bytes());
        }
        assert!(crc_chunks >= 2);
        assert_eq!(
            combined,
            &oracle[range_offset as usize..(range_offset + range_length) as usize]
        );
        assert_eq!(funding.0.connections.load(Ordering::SeqCst), 2);
    }
    funding.baseline();
}

// Test-only NN framing, using the same public RFC4752 mechanism. It performs
// exactly one getLocatedFileInfo; the NN application leaf is not extended here.
struct FixtureNn {
    stream: BlockingStream,
    mechanism: Mechanism,
    pending: Vec<u8>,
    position: usize,
}
impl Drop for FixtureNn {
    fn drop(&mut self) {
        self.mechanism.close();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
impl FixtureNn {
    fn connect(credential: &CheckedServiceCredential) -> Self {
        let stream = BlockingStream::connect_timeout(
            &"127.0.0.1:18020".parse().unwrap(),
            Duration::from_secs(5),
        )
        .expect("fixture NN connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        let (mechanism, initial) = Mechanism::start_pre_authorized(credential, now()).unwrap();
        let mut this = Self {
            stream,
            mechanism,
            pending: Vec::new(),
            position: 0,
        };
        this.stream.write_all(b"hrpc\x09\x00\xdf").unwrap();
        this.send_sasl(1, None, None);
        let negotiation = this.receive_sasl();
        let auth = select_gss(&negotiation);
        this.send_sasl(2, Some(initial.as_bytes()), Some(&auth));
        let reply = this.receive_sasl();
        let fields = Fields::parse(&reply, &[1, 2, 3]).unwrap();
        assert_eq!(fields.need_uint(2).unwrap(), 3);
        let empty = this
            .mechanism
            .receive_ap_rep(fields.need_bytes(3).unwrap(), now().seconds())
            .unwrap();
        this.send_sasl(4, Some(empty.as_bytes()), None);
        let offer = this.receive_sasl();
        let fields = Fields::parse(&offer, &[1, 2, 3]).unwrap();
        assert_eq!(fields.need_uint(2).unwrap(), 3);
        let selection = this
            .mechanism
            .receive_layer_offer(fields.need_bytes(3).unwrap(), now().seconds())
            .unwrap();
        this.send_sasl(4, Some(selection.as_bytes()), None);
        let success = this.receive_sasl();
        let fields = Fields::parse(&success, &[1, 2, 3]).unwrap();
        assert_eq!(fields.need_uint(2).unwrap(), 0);
        assert!(fields.bytes(3).unwrap().is_none_or(|b| b.is_empty()));
        this.mechanism
            .confirm_server_success(now().seconds())
            .unwrap();
        let mut user = Builder::new();
        user.bytes(1, b"alice@PRISENA.TEST").unwrap();
        let mut context = Builder::new();
        context.bytes(2, &user.finish()).unwrap();
        context.bytes(3, NN_PROTOCOL).unwrap();
        let mut body = proto::delimited(&rpc_header(-3, -1, &CLIENT_ID)).unwrap();
        body.extend(proto::delimited(&context.finish()).unwrap());
        this.send_plain(&body);
        this
    }
    fn send_sasl(&mut self, state: u64, token: Option<&[u8]>, auth: Option<&[u8]>) {
        let mut message = Builder::new();
        message.uint(2, state).unwrap();
        if let Some(token) = token {
            message.bytes(3, token).unwrap();
        }
        if let Some(auth) = auth {
            message.bytes(4, auth).unwrap();
        }
        let mut body = proto::delimited(&rpc_header(-33, -1, &[])).unwrap();
        body.extend(proto::delimited(&message.finish()).unwrap());
        self.stream
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        self.stream.write_all(&body).unwrap();
    }
    fn receive_sasl(&mut self) -> Vec<u8> {
        let mut prefix = [0; 4];
        self.stream
            .read_exact(&mut prefix)
            .expect("fixture NN SASL prefix");
        let len = u32::from_be_bytes(prefix) as usize;
        assert!((1..=proto::MAX_MESSAGE_BYTES).contains(&len));
        let mut body = vec![0; len];
        self.stream
            .read_exact(&mut body)
            .expect("fixture NN SASL body");
        let mut pos = 0;
        let header = Fields::parse(
            take_delimited(&body, &mut pos),
            &[1, 2, 3, 4, 5, 6, 7, 8, 9],
        )
        .unwrap();
        assert_eq!(header.need_uint(1).unwrap(), (-33i32) as u32 as u64);
        assert_eq!(header.need_uint(2).unwrap(), 0);
        let message = take_delimited(&body, &mut pos).to_vec();
        assert_eq!(pos, body.len());
        message
    }
    fn send_plain(&mut self, body: &[u8]) {
        let mut framed = (body.len() as u32).to_be_bytes().to_vec();
        framed.extend(body);
        let maximum = self
            .mechanism
            .negotiated_limits()
            .unwrap()
            .effective_send_plaintext_max;
        for chunk in framed.chunks(maximum) {
            let token = self
                .mechanism
                .seal_application(chunk, now().seconds())
                .unwrap();
            self.send_sasl(5, Some(token.as_bytes()), None);
        }
    }
    fn read_plain(&mut self, target: &mut [u8]) {
        let mut used = 0;
        while used < target.len() {
            if self.position == self.pending.len() {
                let record = self.receive_sasl();
                let fields = Fields::parse(&record, &[1, 2, 3]).unwrap();
                assert_eq!(fields.need_uint(2).unwrap(), 5);
                self.pending = self
                    .mechanism
                    .open_application(fields.need_bytes(3).unwrap(), now().seconds())
                    .unwrap()
                    .into_bytes();
                assert!(!self.pending.is_empty());
                self.position = 0;
            }
            let len = (target.len() - used).min(self.pending.len() - self.position);
            target[used..used + len]
                .copy_from_slice(&self.pending[self.position..self.position + len]);
            self.position += len;
            used += len;
        }
    }
    fn observe(&mut self, request: &[u8]) -> (observation::LogicalLength, Vec<u8>) {
        let mut method = Builder::new();
        method.bytes(1, b"getLocatedFileInfo").unwrap();
        method.bytes(2, NN_PROTOCOL).unwrap();
        method.uint(3, 1).unwrap();
        let mut body = proto::delimited(&rpc_header(0, 0, &CLIENT_ID)).unwrap();
        body.extend(proto::delimited(&method.finish()).unwrap());
        body.extend(proto::delimited(request).unwrap());
        self.send_plain(&body);
        let mut prefix = [0; 4];
        self.read_plain(&mut prefix);
        let length = observation::LogicalLength::check(u32::from_be_bytes(prefix)).unwrap();
        let mut logical = vec![0; length.bytes()];
        self.read_plain(&mut logical);
        assert_eq!(self.position, self.pending.len());
        (length, logical)
    }
}
fn rpc_header(call: i32, retry: i32, client: &[u8]) -> Vec<u8> {
    let mut header = Builder::new();
    header.uint(1, 2).unwrap();
    header.uint(2, 0).unwrap();
    header
        .uint(3, u64::from(((call as u32) << 1) ^ ((call >> 31) as u32)))
        .unwrap();
    header.bytes(4, client).unwrap();
    header
        .uint(5, u64::from(((retry as u32) << 1) ^ ((retry >> 31) as u32)))
        .unwrap();
    header.finish()
}
fn take_delimited<'a>(bytes: &'a [u8], pos: &mut usize) -> &'a [u8] {
    let len = proto::take_varint(bytes, pos).unwrap() as usize;
    let result = &bytes[*pos..*pos + len];
    *pos += len;
    result
}

// A secure NN can advertise TOKEN beside KERBEROS. Inspect at most the existing
// NN leaf's eight alternatives, select only the exact GSS/SPN association, and
// never send or try the TOKEN mechanism. This helper exists only for B-HD31.
fn select_gss(bytes: &[u8]) -> Vec<u8> {
    let mut pos = 0;
    let mut seen = [false; 4];
    let mut alternatives = 0;
    let mut selected = None;
    while pos < bytes.len() {
        let key = proto::take_varint(bytes, &mut pos).unwrap();
        let tag = key >> 3;
        if tag == 4 {
            assert_eq!(key & 7, 2);
            alternatives += 1;
            assert!(alternatives <= 8);
            let auth = Fields::parse(take_delimited(bytes, &mut pos), &[1, 2, 3, 4, 5]).unwrap();
            if auth.need_bytes(1).unwrap() == b"KERBEROS"
                && auth.need_bytes(2).unwrap() == b"GSSAPI"
            {
                assert!(selected.is_none());
                assert_eq!(auth.need_bytes(3).unwrap(), b"nn");
                assert_eq!(auth.need_bytes(4).unwrap(), b"fixture.test");
                assert!(auth.bytes(5).unwrap().is_none_or(|v| v.is_empty()));
                let mut choice = Builder::new();
                for (tag, value) in [
                    (1, &b"KERBEROS"[..]),
                    (2, &b"GSSAPI"[..]),
                    (3, &b"nn"[..]),
                    (4, &b"fixture.test"[..]),
                ] {
                    choice.bytes(tag, value).unwrap();
                }
                selected = Some(choice.finish());
            }
        } else {
            assert!((1..=3).contains(&tag));
            assert!(!seen[tag as usize]);
            seen[tag as usize] = true;
            if tag == 3 {
                assert_eq!(key & 7, 2);
                assert!(take_delimited(bytes, &mut pos).is_empty());
            } else {
                assert_eq!(key & 7, 0);
                let value = proto::take_varint(bytes, &mut pos).unwrap();
                if tag == 1 {
                    assert!(value <= u32::MAX as u64);
                } else {
                    assert_eq!(value, 1);
                }
            }
        }
    }
    assert!(seen[2]);
    selected.expect("fixture NN must offer exact GSS service")
}

/// The ignored fixture helper must handle the ordinary secure NN's repeated
/// authentication alternatives and emit only its exact configured GSS choice.
#[test]
fn fixture_selects_gss_from_repeated_authentication_alternatives() {
    let mut token = Builder::new();
    token.bytes(1, b"TOKEN").unwrap();
    token.bytes(2, b"DIGEST-MD5").unwrap();
    let mut gss = Builder::new();
    for (tag, value) in [
        (1, &b"KERBEROS"[..]),
        (2, &b"GSSAPI"[..]),
        (3, &b"nn"[..]),
        (4, &b"fixture.test"[..]),
    ] {
        gss.bytes(tag, value).unwrap();
    }
    let expected = gss.finish();
    let mut outer = Builder::new();
    outer.uint(2, 1).unwrap();
    outer.bytes(4, &token.finish()).unwrap();
    outer.bytes(4, &expected).unwrap();
    assert_eq!(select_gss(&outer.finish()), expected);
}
