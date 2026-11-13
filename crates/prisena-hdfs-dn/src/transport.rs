//! Numeric Tokio IO with original-account spending committed at each syscall.
use crate::packet::Packets;
use crate::proto::{self, Builder, Fields};
use crate::*;
use krb5::checked::CheckedServiceCredential;
use prisena_hdfs_nn::ConnectedTcp;
use prisena_hdfs_nn::sasl::{Mechanism, OutboundToken, Phase, SEALED_OVERHEAD_BYTES};
use std::io;
use std::time::Duration;
use tokio::net::{TcpSocket, TcpStream};

// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Retain NN's socket/context/crypto quotes and 15s/5s attempt/connect clamps.
const CONTEXT_BYTES: usize = 2 * 1024 * 1024;
const CRYPTO_BYTES: usize = 1024 * 1024;
const CONTROL_BYTES: usize = 256 * 1024;
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
// Same complete decoded-record quote and Kerberos purpose as NN.
const DECODED_RECORD_BYTES: usize = 64 * 1024;
const CONNECTION_BYTES: usize =
    prisena_hdfs_nn::CONNECTION_PLATFORM_BYTES + prisena_hdfs_nn::CONNECTION_RUST_OWNER_BYTES;

fn monotonic_now() -> Instant {
    tokio::time::Instant::now().into_std()
}
struct Admission<P> {
    limits: Limits,
    last_time: u64,
    admitted_data: u64,
    connection_payment: P,
}
fn admit<C: Control, F: Funding>(
    binding: DataNodeBinding<'_>,
    segment: Segment<'_>,
    credential: &CheckedServiceCredential,
    control: &C,
    funding: &F,
    limits: Limits,
) -> Result<Admission<F::Permit>> {
    validate(binding, segment, credential, limits)?;
    let now = control.checkpoint()?;
    credential.validate_at(now).map_err(|_| Failure::Expired)?;
    let deadline = limits
        .deadline
        .min(monotonic_now() + Duration::from_secs(15));
    if monotonic_now() >= deadline {
        return Err(Failure::Deadline);
    }
    let connection_payment = funding.reserve_connection(
        Claim {
            kind: ResourceKind::Connection,
            bytes: CONNECTION_BYTES,
        },
        limits.allowance,
    )?;
    funding.record(Spending::SegmentAdmitted);
    let admitted_data = data_ceiling(segment)?;
    funding.record(Spending::DataAdmitted(admitted_data));
    Ok(Admission {
        limits: Limits { deadline, ..limits },
        last_time: wall_tick(now),
        admitted_data,
        connection_payment,
    })
}

pub(crate) trait Io: Send {
    fn ready(&self, write: bool) -> impl Future<Output = io::Result<()>> + Send;
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize>;
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize>;
    fn shutdown_write(&mut self) -> impl Future<Output = io::Result<()>> + Send;
}
impl<T: ConnectedTcp> Io for T {
    async fn ready(&self, write: bool) -> io::Result<()> {
        if write {
            self.stream().writable().await
        } else {
            self.stream().readable().await
        }
    }
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.stream().try_read(bytes)
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream().try_write(bytes)
    }
    async fn shutdown_write(&mut self) -> io::Result<()> {
        std::future::poll_fn(|cx| {
            tokio::io::AsyncWrite::poll_shutdown(std::pin::Pin::new(self.stream_mut()), cx)
        })
        .await
    }
}
struct PaidBytes<P> {
    bytes: Vec<u8>,
    _payment: P,
}
impl<P> PaidBytes<P> {
    fn zeroed<F: Funding<Permit = P>>(funding: &F, kind: ResourceKind, len: usize) -> Result<Self> {
        let payment = funding.reserve(Claim {
            kind,
            bytes: len
                .checked_add(core::mem::size_of::<Self>())
                .and_then(|n| {
                    n.checked_add(if kind == ResourceKind::Output {
                        core::mem::size_of::<ReadProof>()
                    } else {
                        0
                    })
                })
                .ok_or(Failure::Funding)?,
        })?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| Failure::Funding)?;
        bytes.resize(len, 0);
        Ok(Self {
            bytes,
            _payment: payment,
        })
    }
}
struct Pending<P> {
    plaintext: Vec<u8>,
    position: usize,
    _payment: P,
}

async fn dial_direct(address: std::net::SocketAddr) -> Result<TcpStream> {
    let socket = if address.is_ipv4() {
        TcpSocket::new_v4()
    } else {
        TcpSocket::new_v6()
    }
    .map_err(|_| Failure::Connect)?;
    socket
        .set_recv_buffer_size(64 * 1024)
        .map_err(|_| Failure::Io)?;
    socket
        .set_send_buffer_size(64 * 1024)
        .map_err(|_| Failure::Io)?;
    if socket.recv_buffer_size().map_err(|_| Failure::Io)? > 1024 * 1024
        || socket.send_buffer_size().map_err(|_| Failure::Io)? > 1024 * 1024
    {
        return Err(Failure::Funding);
    }
    socket.connect(address).await.map_err(|_| Failure::Connect)
}

/// Read one block segment through its explicitly mapped GSS port. The caller
/// must already authorize this exact source, token, endpoint and credential.
/// One invocation owns one socket and one READ_BLOCK; it never reconnects,
/// resumes a suffix, switches mechanism or refreshes a token, including after
/// ERROR_ACCESS_TOKEN. Drop of this future retires all local owners synchronously.
pub async fn read_segment<C: Control, F: Funding>(
    binding: DataNodeBinding<'_>,
    segment: Segment<'_>,
    credential: &CheckedServiceCredential,
    control: &C,
    funding: &F,
    limits: Limits,
) -> Result<SegmentData<F::Permit>> {
    read_segment_via(
        binding,
        segment,
        credential,
        control,
        funding,
        limits,
        |address, _| async move { dial_direct(address).await },
    )
    .await
}

/// Admit the original segment once, then use only the supplied connected
/// stream. A refusal cannot create a replacement stream or select a fallback.
pub async fn read_segment_via<C: Control, F: Funding, Dial, Connected, S: ConnectedTcp>(
    binding: DataNodeBinding<'_>,
    segment: Segment<'_>,
    credential: &CheckedServiceCredential,
    control: &C,
    funding: &F,
    limits: Limits,
    dial: Dial,
) -> Result<SegmentData<F::Permit>>
where
    Dial: FnOnce(std::net::SocketAddr, Instant) -> Connected,
    Connected: Future<Output = Result<S>>,
{
    let Admission {
        limits,
        mut last_time,
        admitted_data,
        connection_payment,
    } = admit(binding, segment, credential, control, funding, limits)?;
    let connect_deadline = limits
        .deadline
        .min(monotonic_now() + Duration::from_secs(5));
    let connecting = dial(binding.numeric, connect_deadline);
    tokio::pin!(connecting);
    let stream = loop {
        checkpoint(
            control,
            &mut last_time,
            credential.endtime(),
            connect_deadline,
        )?;
        tokio::select! {
            biased;
            _=control.changed()=>{control.checkpoint()?;},
            _=tokio::time::sleep_until(connect_deadline.into())=>return Err(Failure::Deadline),
            result=&mut connecting=>break result?,
        }
    };
    if stream.stream().peer_addr().map_err(|_| Failure::Io)? != binding.numeric {
        return Err(Failure::InvalidBinding);
    }
    stream.stream().set_nodelay(true).map_err(|_| Failure::Io)?;
    let mut connection = Connection::new(
        stream,
        credential,
        control,
        funding,
        limits,
        connection_payment,
        last_time,
        admitted_data,
    )?;
    connection.run(segment).await
}

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn read_test_peer<C: Control, F: Funding, I: Io>(
    binding: DataNodeBinding<'_>,
    segment: Segment<'_>,
    credential: &CheckedServiceCredential,
    control: &C,
    funding: &F,
    limits: Limits,
    make_io: impl FnOnce() -> I,
) -> Result<SegmentData<F::Permit>> {
    let Admission {
        limits,
        last_time,
        admitted_data,
        connection_payment,
    } = admit(binding, segment, credential, control, funding, limits)?;
    let mut connection = Connection::new(
        make_io(),
        credential,
        control,
        funding,
        limits,
        connection_payment,
        last_time,
        admitted_data,
    )?;
    connection.run(segment).await
}

struct Connection<'a, I: Io, C: Control, F: Funding> {
    io: Option<I>,
    mechanism: Mechanism,
    initial: Option<PaidToken<F::Permit>>,
    pending: Option<Pending<F::Permit>>,
    control: &'a C,
    funding: &'a F,
    limits: Limits,
    expires_at: i64,
    last_time: u64,
    progress: Progress,
    busy: bool,
    _context_payment: F::Permit,
    _connection_payment: F::Permit,
}
struct PaidToken<P> {
    token: OutboundToken,
    _payment: P,
}
impl<'a, I: Io, C: Control, F: Funding> Connection<'a, I, C, F> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        io: I,
        credential: &CheckedServiceCredential,
        control: &'a C,
        funding: &'a F,
        limits: Limits,
        connection_payment: F::Permit,
        mut last_time: u64,
        admitted_data: u64,
    ) -> Result<Self> {
        let context_payment = funding.reserve(Claim {
            kind: ResourceKind::Context,
            bytes: CONTEXT_BYTES,
        })?;
        let initial_payment = funding.reserve(Claim {
            kind: ResourceKind::CryptoControl,
            bytes: CRYPTO_BYTES,
        })?;
        let now = checkpoint(
            control,
            &mut last_time,
            credential.endtime(),
            limits.deadline,
        )?;
        let (mechanism, initial) =
            Mechanism::start_pre_authorized(credential, now).map_err(|_| Failure::Protection)?;
        Ok(Self {
            io: Some(io),
            mechanism,
            initial: Some(PaidToken {
                token: initial,
                _payment: initial_payment,
            }),
            pending: None,
            control,
            funding,
            limits,
            expires_at: credential.endtime(),
            last_time,
            progress: Progress {
                admitted_segments: 1,
                admitted_data_bytes: admitted_data,
                ..Progress::default()
            },
            busy: false,
            _context_payment: context_payment,
            _connection_payment: connection_payment,
        })
    }
    fn close(&mut self) {
        self.mechanism.close();
        self.initial = None;
        self.pending = None;
        self.io = None;
    }
    fn check(&mut self) -> Result<CheckedTime> {
        if self.io.is_none() {
            return Err(Failure::Terminal);
        }
        checkpoint(
            self.control,
            &mut self.last_time,
            self.expires_at,
            self.limits.deadline,
        )
    }
    async fn run(&mut self, segment: Segment<'_>) -> Result<SegmentData<F::Permit>> {
        if self.busy || self.io.is_none() {
            self.close();
            return Err(Failure::Terminal);
        }
        self.busy = true;
        let result = self.read_inner(segment).await;
        // All paths are single use, including successful ACK/EOF and a dropped
        // run future (busy stays true). The public future owns this connection.
        if result.is_err() {
            self.mechanism.transport_failed();
        }
        self.close();
        result
    }
    async fn wait(&mut self, write: bool) -> Result<()> {
        loop {
            self.check()?;
            let io = self.io.as_ref().ok_or(Failure::Terminal)?;
            tokio::select! {
                biased;
                _=self.control.changed()=>{self.control.checkpoint()?;},
                _=tokio::time::sleep_until(self.limits.deadline.into())=>return Err(Failure::Deadline),
                result=io.ready(write)=>{result.map_err(|_|Failure::Io)?; self.check()?; return Ok(());},
            }
        }
    }
    fn remaining_stream(&self) -> Result<usize> {
        let spent = self
            .progress
            .sent_stream_bytes
            .checked_add(self.progress.received_stream_bytes)
            .ok_or(Failure::StreamLimit)?;
        self.limits
            .allowance
            .max_stream_bytes
            .checked_sub(spent)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or(Failure::StreamLimit)
    }
    async fn write_raw(&mut self, bytes: &[u8]) -> Result<()> {
        let mut pos = 0;
        while pos < bytes.len() {
            self.wait(true).await?;
            let count = (bytes.len() - pos).min(self.remaining_stream()?);
            match self
                .io
                .as_mut()
                .ok_or(Failure::Terminal)?
                .write(&bytes[pos..pos + count])
            {
                Ok(0) => return Err(Failure::Eof),
                Ok(n) => {
                    self.funding.record(Spending::StreamSent(n as u64));
                    self.progress.sent_stream_bytes += n as u64;
                    pos += n;
                    self.check()?;
                }
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(Failure::Io),
            }
        }
        Ok(())
    }
    async fn read_some(&mut self, bytes: &mut [u8]) -> Result<usize> {
        loop {
            self.wait(false).await?;
            let count = bytes.len().min(self.remaining_stream()?);
            match self
                .io
                .as_mut()
                .ok_or(Failure::Terminal)?
                .read(&mut bytes[..count])
            {
                Ok(n) => {
                    self.funding.record(Spending::StreamReceived(n as u64));
                    self.progress.received_stream_bytes += n as u64;
                    self.check()?;
                    return Ok(n);
                }
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(Failure::Io),
            }
        }
    }
    async fn read_raw(&mut self, bytes: &mut [u8]) -> Result<()> {
        let mut pos = 0;
        while pos < bytes.len() {
            let n = self.read_some(&mut bytes[pos..]).await?;
            if n == 0 {
                return Err(Failure::Eof);
            }
            pos += n;
        }
        Ok(())
    }
    async fn message(&mut self, protected: bool) -> Result<PaidBytes<F::Permit>> {
        let mut len = 0usize;
        for index in 0..3 {
            let mut byte = [0];
            if protected {
                self.read_plain(&mut byte).await?;
            } else {
                self.read_raw(&mut byte).await?;
            }
            len |= usize::from(byte[0] & 127) << (index * 7);
            if byte[0] & 128 == 0 {
                if (index > 0 && byte[0] == 0) || len == 0 || len > proto::MAX_MESSAGE_BYTES {
                    return Err(Failure::Protocol);
                }
                let mut bytes = PaidBytes::zeroed(
                    self.funding,
                    if protected {
                        ResourceKind::Control
                    } else {
                        ResourceKind::CryptoControl
                    },
                    len,
                )?;
                if protected {
                    self.read_plain(&mut bytes.bytes).await?;
                } else {
                    self.read_raw(&mut bytes.bytes).await?;
                }
                return Ok(bytes);
            }
        }
        Err(Failure::Protocol)
    }
    async fn send_handshake(&mut self, payload: &[u8]) -> Result<()> {
        let _payment = self.funding.reserve(Claim {
            kind: ResourceKind::CryptoControl,
            bytes: CRYPTO_BYTES,
        })?;
        let mut message = Builder::new();
        message.uint(1, 0)?;
        message.bytes(2, payload)?;
        self.write_raw(&proto::delimited(&message.finish())?).await
    }
    async fn receive_handshake(&mut self) -> Result<PaidBytes<F::Permit>> {
        let bytes = self.message(false).await?;
        let fields = Fields::parse(&bytes.bytes, &[1, 2])?;
        if fields.need_uint(1)? != 0 {
            return Err(Failure::Protection);
        }
        fields.need_bytes(2)?;
        Ok(bytes)
    }
    async fn handshake(&mut self) -> Result<()> {
        let initial = self.initial.take().ok_or(Failure::Terminal)?;
        self.write_raw(&0xdead_beefu32.to_be_bytes()).await?;
        self.send_handshake(initial.token.as_bytes()).await?;
        drop(initial);
        let _crypto = self.funding.reserve(Claim {
            kind: ResourceKind::CryptoControl,
            bytes: CRYPTO_BYTES,
        })?;
        let reply = self.receive_handshake().await?;
        let payload = Fields::parse(&reply.bytes, &[1, 2])?.need_bytes(2)?;
        let now = self.check()?.seconds();
        let empty = self
            .mechanism
            .receive_ap_rep(payload, now)
            .map_err(|_| Failure::Protection)?;
        self.send_handshake(empty.as_bytes()).await?;
        drop(reply);
        let offer = self.receive_handshake().await?;
        let payload = Fields::parse(&offer.bytes, &[1, 2])?.need_bytes(2)?;
        let now = self.check()?.seconds();
        let selection = self
            .mechanism
            .receive_layer_offer(payload, now)
            .map_err(|_| Failure::Protection)?;
        self.send_handshake(selection.as_bytes()).await?;
        drop(offer);
        let success = self.receive_handshake().await?;
        if !Fields::parse(&success.bytes, &[1, 2])?
            .need_bytes(2)?
            .is_empty()
        {
            return Err(Failure::Protocol);
        }
        let now = self.check()?.seconds();
        self.mechanism
            .confirm_server_success(now)
            .map_err(|_| Failure::Protection)
    }
    async fn send_plain(&mut self, bytes: &[u8]) -> Result<()> {
        let _payment = self.funding.reserve(Claim {
            kind: ResourceKind::CryptoControl,
            bytes: CRYPTO_BYTES,
        })?;
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Failure::Protection)?
            .effective_send_plaintext_max;
        if maximum == 0 {
            return Err(Failure::Protection);
        }
        for chunk in bytes.chunks(maximum) {
            let now = self.check()?.seconds();
            let token = self
                .mechanism
                .seal_application(chunk, now)
                .map_err(|_| Failure::Protection)?;
            self.write_raw(&(token.as_bytes().len() as u32).to_be_bytes())
                .await?;
            self.write_raw(token.as_bytes()).await?;
        }
        Ok(())
    }
    async fn refill(&mut self) -> Result<()> {
        if self.progress.received_private_records >= MAX_PRIVATE_RECORDS {
            return Err(Failure::PrivateRecordLimit);
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.position != p.plaintext.len())
        {
            return Err(Failure::Protocol);
        }
        self.pending = None;
        let mut prefix = [0; 4];
        self.read_raw(&mut prefix).await?;
        let length = u32::from_be_bytes(prefix) as usize;
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Failure::Protection)?
            .local_advertised_receive_token_max;
        if !(SEALED_OVERHEAD_BYTES..=maximum).contains(&length) {
            return Err(Failure::Protection);
        }
        let mut token = PaidBytes::zeroed(self.funding, ResourceKind::CryptoControl, length)?;
        self.read_raw(&mut token.bytes).await?;
        let payment = self.funding.reserve(Claim {
            kind: ResourceKind::DecodedRecord,
            bytes: DECODED_RECORD_BYTES,
        })?;
        let now = self.check()?.seconds();
        let plaintext = self
            .mechanism
            .open_application(&token.bytes, now)
            .map_err(|_| Failure::Protection)?;
        if plaintext.as_bytes().is_empty() {
            return Err(Failure::Protocol);
        }
        self.pending = Some(Pending {
            plaintext: plaintext.into_bytes(),
            position: 0,
            _payment: payment,
        });
        self.progress.received_private_records += 1;
        Ok(())
    }
    async fn read_plain(&mut self, output: &mut [u8]) -> Result<()> {
        self.read_plain_counted(output, false).await
    }
    async fn read_plain_counted(&mut self, output: &mut [u8], packet_data: bool) -> Result<()> {
        let mut pos = 0;
        while pos < output.len() {
            self.check()?;
            if self
                .pending
                .as_ref()
                .is_none_or(|p| p.position == p.plaintext.len())
            {
                self.refill().await?;
            }
            let pending = self.pending.as_mut().ok_or(Failure::Protocol)?;
            let count = (output.len() - pos).min(pending.plaintext.len() - pending.position);
            output[pos..pos + count]
                .copy_from_slice(&pending.plaintext[pending.position..pending.position + count]);
            pending.position += count;
            pos += count;
            if packet_data {
                self.funding
                    .record(Spending::PacketDataReceived(count as u64));
                self.progress.received_packet_data_bytes += count as u64;
            }
        }
        Ok(())
    }
    async fn finish(&mut self) -> Result<()> {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.position != p.plaintext.len())
        {
            return Err(Failure::TrailingData);
        }
        self.pending = None;
        loop {
            self.check()?;
            let io = self.io.as_mut().ok_or(Failure::Terminal)?;
            tokio::select! {
                biased;
                _=self.control.changed()=>{self.check()?;},
                _=tokio::time::sleep_until(self.limits.deadline.into())=>return Err(Failure::Deadline),
                result=io.shutdown_write()=>{result.map_err(|_| Failure::Io)?; break;},
            }
        }
        if self.read_some(&mut [0; 1]).await? != 0 {
            return Err(Failure::TrailingData);
        }
        self.progress.observed_eofs += 1;
        Ok(())
    }
    async fn read_inner(&mut self, segment: Segment<'_>) -> Result<SegmentData<F::Permit>> {
        self.handshake().await?;
        let _request_payment = self.funding.reserve(Claim {
            kind: ResourceKind::Control,
            bytes: CONTROL_BYTES,
        })?;
        self.send_plain(&read_request(segment)?).await?;
        let response = self.message(true).await?;
        let mut packets = Packets::response(&response.bytes, segment)?;
        drop(response);
        if packets.expected_end - packets.next_offset > self.progress.admitted_data_bytes {
            return Err(Failure::DataLimit);
        }
        let mut output =
            PaidBytes::zeroed(self.funding, ResourceKind::Output, segment.length as usize)?;
        let mut copied = 0;
        loop {
            let mut prefix = [0; 6];
            self.read_plain(&mut prefix).await?;
            let payload_len =
                u32::from_be_bytes(prefix[..4].try_into().map_err(|_| Failure::Protocol)?) as usize;
            let header_len = u16::from_be_bytes([prefix[4], prefix[5]]) as usize;
            if header_len == 0 || header_len > MAX_PACKET_HEADER_BYTES {
                return Err(Failure::PacketHeaderLimit);
            }
            if payload_len < 4 || payload_len - 4 > MAX_PACKET_BODY_BYTES {
                return Err(Failure::PacketBodyLimit);
            }
            let mut header = [0; MAX_PACKET_HEADER_BYTES];
            self.read_plain(&mut header[..header_len]).await?;
            let packet =
                packets.header(&header[..header_len], payload_len, segment.block.length)?;
            // Only one body is ever materialized; no speculative prefetch/queue.
            let mut body = PaidBytes::zeroed(self.funding, ResourceKind::Packet, payload_len - 4)?;
            let (checksums, data) = body.bytes.split_at_mut(packet.checksum_len);
            self.read_plain(checksums).await?;
            self.read_plain_counted(data, true).await?;
            let (checksums, data) = body.bytes.split_at(packet.checksum_len);
            for (checksum, chunk) in checksums
                .as_chunks::<4>()
                .0
                .iter()
                .zip(data.chunks(packets.stride))
            {
                self.check()?;
                let expected = u32::from_be_bytes(*checksum);
                if packets.checksum.compute(chunk) != expected {
                    return Err(Failure::Checksum);
                }
                self.funding.record(Spending::ChecksumValidated);
                self.progress.validated_checksums += 1;
            }
            self.funding
                .record(Spending::PacketDataValidated(packet.data_len as u64));
            self.progress.validated_packet_data_bytes += packet.data_len as u64;
            self.progress.packets += 1;
            let from = packet.offset.max(segment.offset);
            let to = packet.end.min(segment.offset + segment.length);
            if from < to {
                let start = (from - packet.offset) as usize;
                let len = (to - from) as usize;
                let target = output
                    .bytes
                    .get_mut(copied..copied + len)
                    .ok_or(Failure::Protocol)?;
                target.copy_from_slice(&data[start..start + len]);
                copied += len;
            }
            packets.advance(&packet)?;
            if packet.last {
                break;
            }
        }
        if copied != output.bytes.len() {
            return Err(Failure::Protocol);
        }
        let mut status = Builder::new();
        status.uint(1, 6)?; // CHECKSUM_OK
        self.send_plain(&proto::delimited(&status.finish())?)
            .await?;
        self.progress.completed_acknowledgements += 1;
        self.finish().await?;
        self.check()?;
        let observation = self
            .mechanism
            .context_observation()
            .ok_or(Failure::Protection)?;
        self.funding.record(Spending::Delivered(segment.length));
        self.progress.delivered_bytes = segment.length;
        Ok(SegmentData {
            bytes: output.bytes,
            proof: ReadProof {
                progress: self.progress,
                message_key_enctype: observation.message_key_enctype,
                expected_key_bytes: observation.expected_encryption_key_bytes,
                acceptor_subkey: observation.has_acceptor_subkey,
                requested_flags: observation.requested_flags,
                auth_conf: self.mechanism.phase() == Phase::AuthConf,
                acknowledged: self.progress.completed_acknowledgements == 1,
                eof: self.progress.observed_eofs == 1,
            },
            _payment: output._payment,
        })
    }
}
impl<I: Io, C: Control, F: Funding> Drop for Connection<'_, I, C, F> {
    fn drop(&mut self) {
        self.close();
    }
}
fn wall_tick(time: CheckedTime) -> u64 {
    time.seconds() as u64 * 1_000_000 + u64::from(time.microseconds())
}
fn checkpoint<C: Control>(
    control: &C,
    last: &mut u64,
    expires: i64,
    deadline: Instant,
) -> Result<CheckedTime> {
    let now = control.checkpoint()?;
    let tick = wall_tick(now);
    if tick < *last {
        return Err(Failure::Clock);
    }
    *last = tick;
    if now.seconds() >= expires {
        return Err(Failure::Expired);
    }
    if monotonic_now() >= deadline {
        return Err(Failure::Deadline);
    }
    Ok(now)
}
fn data_ceiling(segment: Segment<'_>) -> Result<u64> {
    segment
        .length
        .checked_add(2 * (MAX_CHECKSUM_STRIDE as u64 - 1))
        .map(|n| n.min(segment.block.length))
        .ok_or(Failure::InvalidRequest)
}
fn validate(
    binding: DataNodeBinding<'_>,
    segment: Segment<'_>,
    credential: &CheckedServiceCredential,
    limits: Limits,
) -> Result<()> {
    let mapping = binding
        .config
        .datanode_mappings()
        .get(binding.mapping_ordinal)
        .ok_or(Failure::InvalidBinding)?;
    let endpoint = mapping.service().endpoint();
    if binding.numeric.port() != endpoint.port()
        || endpoint
            .ip_addr()
            .is_some_and(|ip| ip != binding.numeric.ip())
        || binding.numeric.ip().is_unspecified()
        || binding.numeric.ip().is_multicast()
    {
        return Err(Failure::InvalidBinding);
    }
    if let SocketAddr::V6(v) = binding.numeric
        && (v.scope_id() != 0 || v.flowinfo() != 0)
    {
        return Err(Failure::InvalidBinding);
    }
    for (actual, expected) in [
        (credential.service(), mapping.service().principal()),
        (credential.client(), binding.config.client_principal()),
    ] {
        if actual.realm != expected.realm()
            || !actual
                .components
                .iter()
                .map(String::as_str)
                .eq(expected.components())
        {
            return Err(Failure::WrongCredential);
        }
    }
    if segment.block.pool.is_empty()
        || segment.block.pool.len() > 4096
        || segment.block.pool.chars().any(char::is_control)
        || segment.block.id == 0
        || segment.block.generation == 0
        || segment.block.length == 0
        || segment.block.length > i64::MAX as u64
        || segment.length == 0
        || segment.length > MAX_RANGE_BYTES as u64
        || segment
            .offset
            .checked_add(segment.length)
            .is_none_or(|end| end > segment.block.length)
        || segment.token.identifier.is_empty()
        || segment.token.identifier.len() > 4096
        || segment.token.password.len() != 32
        || segment.token.kind != "HDFS_BLOCK_TOKEN"
        || segment.token.service.len() > 1024
        || segment.token.service.chars().any(char::is_control)
    {
        return Err(Failure::InvalidRequest);
    }
    // Maximum stream share is the existing Query operation ceiling (3GiB).
    if limits.allowance.max_stream_bytes == 0
        || limits.allowance.max_stream_bytes > 3 * 1024 * 1024 * 1024
    {
        return Err(Failure::StreamLimit);
    }
    if limits.allowance.max_data_bytes > MAX_SEGMENT_DATA_BYTES
        || limits.allowance.max_data_bytes < data_ceiling(segment)?
    {
        return Err(Failure::DataLimit);
    }
    Ok(())
}
fn read_request(segment: Segment<'_>) -> Result<Vec<u8>> {
    let mut extended = Builder::new();
    extended.bytes(1, segment.block.pool.as_bytes())?;
    extended.uint(2, segment.block.id)?;
    extended.uint(3, segment.block.generation)?;
    extended.uint(4, segment.block.length)?;
    let mut token = Builder::new();
    token.bytes(1, segment.token.identifier)?;
    token.bytes(2, segment.token.password)?;
    token.bytes(3, segment.token.kind.as_bytes())?;
    token.bytes(4, segment.token.service.as_bytes())?;
    let mut base = Builder::new();
    base.bytes(1, &extended.finish())?;
    base.bytes(2, &token.finish())?;
    let mut client = Builder::new();
    client.bytes(1, &base.finish())?;
    client.bytes(2, b"prisena-hdfs-reader")?;
    let mut operation = Builder::new();
    operation.bytes(1, &client.finish())?;
    operation.uint(2, segment.offset)?;
    operation.uint(3, segment.length)?;
    operation.uint(4, 1)?;
    let message = proto::delimited(&operation.finish())?;
    let mut request = Vec::new();
    request
        .try_reserve_exact(3 + message.len())
        .map_err(|_| Failure::Funding)?;
    request.extend_from_slice(&[0, 28, 81]);
    request.extend_from_slice(&message);
    Ok(request)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
