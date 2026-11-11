//! Owned numeric Tokio IO; no detached task, DNS, retry or source provider.
use crate::listing::{self, Directory, DirectoryState, ListingBatch, PaidArc, ServerCursor};
use crate::mechanism::{Mechanism, OutboundToken};
use crate::proto::{self, Budget, Builder, Message, Value};
use crate::{
    CONNECTION_PLATFORM_BYTES, CONNECTION_RUST_OWNER_BYTES, CheckProof, Claim, CloseReport,
    Control, DiscoveryScope, Failure, Funding, LimitReason, Limits, NameNodeBinding, Progress,
    ResourceKind, Result, Spending,
};
use krb5::checked::{CheckedServiceCredential, CheckedTime};
use prisena_hdfs_contract::HdfsAbsolutePath;
use rand::RngCore;
use std::net::Shutdown;
use std::time::{Duration, Instant};
use tokio::net::{TcpSocket, TcpStream};
const PROTOCOL: &str = "org.apache.hadoop.hdfs.protocol.ClientProtocol";
const SASL_CALL: u64 = (-33i32) as u32 as u64;
const CONTROL_BYTES: usize = 1024 * 1024;
const MAX_SASL: usize = 128 * 1024;
// Fixed NN application receive envelope; the handshake uses MAX_SASL. The
// 16 KiB framing margin covers the existing bounded RPC header/error fields.
const APPLICATION_FRAME_MAX: usize = crate::mechanism::NAMENODE_RECEIVE_TOKEN_BYTES + 16 * 1024;
// The raw frame and decoded/rotated/output backing are independently paid from
// the original caller's Kerberos and Job account before ownership (ADR-0250).
const APPLICATION_FRAME_BYTES: usize = 2 * 1024 * 1024;
const APPLICATION_DECODED_BYTES: usize = 3 * 1024 * 1024;
const CONTEXT_BYTES: usize = 2 * 1024 * 1024;
const CONNECTION_BYTES: usize = CONNECTION_PLATFORM_BYTES + CONNECTION_RUST_OWNER_BYTES;

/// Conservative simultaneous reservation bound for one located-file call.
/// This sums the selected claims at each of its twelve reservation sites, even
/// where their lifetimes do not overlap: connection, context, four ordinary-sized crypto
/// workspaces, one application receive frame, one decoded record, two RPC workspaces, one bounded logical
/// response, and its inline returned owner. Repeated record/handshake iterations
/// replace their previous owner before the same site runs again; there is no
/// recursive dispatch or prefetch. Caller futures/configuration/observation
/// storage and runtime residual remain separate, original obligations. HD-12's
/// contract BUILD_ID includes this selected source closure (ADR-0249); this
/// remains a requested-reservation quote, not binary/native attestation.
pub fn located_file_info_reservation_quote<P>() -> Option<crate::LocatedFileReservationQuote> {
    located_file_info_reservation_quote_for_owner(std::alloc::Layout::new::<LocatedFileInfo<P>>())
}

/// Host-side recomputation from the same source-bound Reader's measured
/// returned-owner Layout. This is descriptive arithmetic only: the caller must
/// authenticate the selected role/profile and retain its ORIGINAL predebit.
/// No amount here grants a new balance or substitutes for actual owned storage.
pub fn located_file_info_reservation_quote_for_owner(
    owner: std::alloc::Layout,
) -> Option<crate::LocatedFileReservationQuote> {
    if owner.size() == 0 {
        return None;
    }
    let kerberos_bytes = CONNECTION_RUST_OWNER_BYTES
        .checked_add(CONTEXT_BYTES)?
        .checked_add(CONTROL_BYTES.checked_mul(4)?)?
        .checked_add(APPLICATION_FRAME_BYTES)?
        .checked_add(APPLICATION_DECODED_BYTES)?;
    Some(crate::LocatedFileReservationQuote {
        requested_bytes: CONNECTION_PLATFORM_BYTES
            .checked_add(kerberos_bytes)?
            .checked_add(CONTROL_BYTES.checked_mul(2)?)?
            .checked_add(8 * 1024 * 1024)?
            .checked_add(owner.size())?,
        kerberos_bytes,
        payment_count: 12,
    })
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
        return Err(Failure::Limit(LimitReason::ConnectionResources));
    }
    socket.connect(address).await.map_err(|_| Failure::Connect)
}

struct PaidFrame<P> {
    bytes: Vec<u8>,
    start: usize,
    end: usize,
    _payment: P,
}
impl<P> PaidFrame<P> {
    fn body(&self) -> &[u8] {
        &self.bytes[self.start..self.end]
    }
}
struct Pending<P> {
    bytes: Vec<u8>,
    position: usize,
    _payment: P,
}
/// One correlated, complete getLocatedFileInfo reply. This retains its original
/// logical-response payment after the connection closes; it is not a decoded
/// file witness, source grant or Reader credential. Token-bearing replies must
/// remain private to their native caller and are intentionally not Debug/Clone.
pub struct LocatedFileInfo<P> {
    logical: Vec<u8>,
    call_id: u32,
    client_id: [u8; 16],
    need_block_token: bool,
    _response_payment: P,
    _owner_payment: P,
}
impl<P> LocatedFileInfo<P> {
    pub fn logical(&self) -> &[u8] {
        &self.logical
    }
    pub fn call_id(&self) -> u32 {
        self.call_id
    }
    pub fn client_id(&self) -> &[u8; 16] {
        &self.client_id
    }
    pub fn need_block_token(&self) -> bool {
        self.need_block_token
    }
}
/// Unique stream ownership supplied by an authorized transport caller.
pub trait ConnectedTcp: Send + Sync {
    fn stream(&self) -> &TcpStream;
    fn stream_mut(&mut self) -> &mut TcpStream;
    /// Consume the stream and report the shutdown request.
    fn close(self) -> bool;
}
impl ConnectedTcp for TcpStream {
    fn stream(&self) -> &TcpStream {
        self
    }
    fn stream_mut(&mut self) -> &mut TcpStream {
        self
    }
    fn close(self) -> bool {
        match self.into_std() {
            Ok(stream) => {
                let outcome = stream.shutdown(Shutdown::Both).is_ok();
                drop(stream);
                outcome
            }
            Err(_) => false,
        }
    }
}

/// One original Host operation/NN channel. Drop retires its actual stream and
/// GSS owners. No app account-zero, file witness or process receipt is implied.
pub struct NnClient<'a, C: Control, F: Funding, S: ConnectedTcp = TcpStream> {
    stream: Option<S>,
    mechanism: Mechanism,
    pending: Option<Pending<F::Permit>>,
    binding: NameNodeBinding<'a>,
    scope: Option<DiscoveryScope<'a>>,
    control: &'a C,
    funding: &'a F,
    limits: Limits,
    deadline: Instant,
    expires_at: i64,
    last_time: u64,
    client_id: [u8; 16],
    next_call: i32,
    progress: Progress,
    failed: bool,
    busy: bool,
    directory_started: bool,
    _context_payment: F::Permit,
    _connection_payment: F::Permit,
}
impl<C: Control, F: Funding, S: ConnectedTcp> Drop for NnClient<'_, C, F, S> {
    fn drop(&mut self) {
        self.release();
    }
}
impl<'a, C: Control, F: Funding> NnClient<'a, C, F> {
    /// All identities/endpoints are native preauthorized input. DNS resolution,
    /// Connection/Binding/Generation/Root correlation stay with the control gate.
    pub async fn connect(
        binding: NameNodeBinding<'a>,
        scope: Option<DiscoveryScope<'a>>,
        credential: &CheckedServiceCredential,
        control: &'a C,
        funding: &'a F,
        limits: Limits,
    ) -> Result<Self> {
        Self::connect_via(
            binding,
            scope,
            credential,
            control,
            funding,
            limits,
            |address, _| async move { dial_direct(address).await },
        )
        .await
    }
}
impl<'a, C: Control, F: Funding, S: ConnectedTcp> NnClient<'a, C, F, S> {
    /// Use only the provided connected stream. The same original admission,
    /// deadline, peer, credentials and protocol checks precede its use.
    pub async fn connect_via<Dial, Connected>(
        binding: NameNodeBinding<'a>,
        scope: Option<DiscoveryScope<'a>>,
        credential: &CheckedServiceCredential,
        control: &'a C,
        funding: &'a F,
        limits: Limits,
        dial: Dial,
    ) -> Result<Self>
    where
        Dial: FnOnce(std::net::SocketAddr, Instant) -> Connected,
        Connected: Future<Output = Result<S>>,
    {
        validate_binding(binding, credential)?;
        limits.validate()?;
        if scope.is_some_and(|s| s.id.root_generation == 0 || s.id.authorization_nonce == [0; 16]) {
            return Err(Failure::InvalidScope);
        }
        let now = control.checkpoint()?;
        let mut connect_clock = wall_tick(now)?;
        credential.validate_at(now).map_err(|_| Failure::Expired)?;
        let deadline = limits
            .deadline
            .min(Instant::now() + Duration::from_secs(15));
        if Instant::now() >= deadline {
            return Err(Failure::Deadline);
        }
        let mut claim = Claim::bytes(ResourceKind::Connection, CONNECTION_BYTES);
        claim.channels = 1;
        let connection_payment = funding.reserve_connection(claim, limits.connection)?;
        let connect_deadline = deadline.min(Instant::now() + Duration::from_secs(5));
        let connecting = dial(binding.numeric, connect_deadline);
        tokio::pin!(connecting);
        let stream = loop {
            let now = control.checkpoint()?;
            let tick = wall_tick(now)?;
            if tick < connect_clock {
                return Err(Failure::Clock);
            }
            connect_clock = tick;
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
        let context_payment =
            funding.reserve(Claim::bytes(ResourceKind::Context, CONTEXT_BYTES))?;
        let initial_payment =
            funding.reserve(Claim::bytes(ResourceKind::CryptoControl, CONTROL_BYTES))?;
        let now = control.checkpoint()?;
        if wall_tick(now)? < connect_clock {
            return Err(Failure::Clock);
        }
        let (mechanism, initial) = Mechanism::start_namenode_pre_authorized(credential, now)
            .map_err(|_| Failure::Protection)?;
        let mut client_id = [0; 16];
        rand::rngs::OsRng
            .try_fill_bytes(&mut client_id)
            .map_err(|_| Failure::Entropy)?;
        let mut client = Self {
            stream: Some(stream),
            mechanism,
            pending: None,
            binding,
            scope,
            control,
            funding,
            limits,
            deadline,
            expires_at: credential.endtime(),
            last_time: wall_tick(now)?,
            client_id,
            next_call: 0,
            progress: Progress::default(),
            failed: false,
            busy: true,
            directory_started: false,
            _context_payment: context_payment,
            _connection_payment: connection_payment,
        };
        let outcome = client.handshake(&initial).await;
        drop(initial);
        drop(initial_payment);
        if let Err(error) = outcome {
            client.poison();
            return Err(error);
        }
        client.busy = false;
        client.check()?;
        Ok(client)
    }
    pub fn progress(&self) -> Progress {
        self.progress
    }
    /// Successful mutual context and selected auth-conf; requested flags retain
    /// that label. Check performs no listing, root test, DN or file body read.
    pub fn check_proof(&mut self) -> Result<CheckProof> {
        let result = self.check_proof_inner();
        if result.is_err() {
            self.poison();
        }
        result
    }
    fn check_proof_inner(&mut self) -> Result<CheckProof> {
        if self.busy {
            return Err(Failure::Terminal);
        }
        self.check()?;
        let observation = self
            .mechanism
            .context_observation()
            .ok_or(Failure::Protection)?;
        if self.mechanism.phase() != crate::mechanism::Phase::AuthConf
            || self.mechanism.negotiated_limits().is_none()
        {
            return Err(Failure::Protection);
        }
        Ok(CheckProof {
            requested_flags: observation.requested_flags,
            message_key_enctype: observation.message_key_enctype,
            expected_encryption_key_bytes: observation.expected_encryption_key_bytes,
            acceptor_subkey: observation.has_acceptor_subkey,
            auth_conf_selected: true,
            progress: self.progress,
        })
    }
    /// Releases actual user-space stream/GSS owners; no detached work exists.
    pub fn close(mut self) -> CloseReport {
        let shutdown = self.release();
        CloseReport {
            stream_owner_released: self.stream.is_none(),
            shutdown_requested_successfully: shutdown,
            progress: self.progress,
        }
    }
    fn release(&mut self) -> bool {
        let shutdown = self.stream.take().is_some_and(ConnectedTcp::close);
        self.mechanism.close();
        self.pending = None;
        self.failed = true;
        shutdown
    }
    fn poison(&mut self) {
        self.mechanism.transport_failed();
        self.release();
    }
    fn check(&mut self) -> Result<CheckedTime> {
        if self.failed {
            return Err(Failure::Terminal);
        }
        let now = self.control.checkpoint()?;
        let tick = wall_tick(now)?;
        if tick < self.last_time {
            return Err(Failure::Clock);
        }
        self.last_time = tick;
        if now.seconds() >= self.expires_at {
            return Err(Failure::Expired);
        }
        if Instant::now() >= self.deadline {
            return Err(Failure::Deadline);
        }
        Ok(now)
    }
    fn begin(&mut self) -> Result<()> {
        if self.busy || self.failed {
            self.poison();
            return Err(Failure::Terminal);
        }
        if let Err(error) = self.check() {
            self.poison();
            return Err(error);
        }
        self.busy = true;
        Ok(())
    }
    async fn wait(&mut self, write: bool) -> Result<()> {
        loop {
            self.check()?;
            let stream = self.stream.as_ref().ok_or(Failure::Terminal)?.stream();
            let ready = async {
                if write {
                    stream.writable().await
                } else {
                    stream.readable().await
                }
            };
            tokio::select! {
                biased;
                _=self.control.changed()=>{self.check()?;},
                _=tokio::time::sleep_until(self.deadline.into())=>return Err(Failure::Deadline),
                r=ready=>{r.map_err(|_|Failure::Io)?;self.check()?;return Ok(());},
            }
        }
    }
    fn remaining_stream(&self) -> Result<usize> {
        let spent = self
            .progress
            .sent_stream_bytes
            .checked_add(self.progress.received_stream_bytes)
            .ok_or(Failure::Limit(LimitReason::ConnectionStreamBytes))?;
        let remaining = self
            .limits
            .connection
            .max_stream_bytes
            .checked_sub(spent)
            .ok_or(Failure::Limit(LimitReason::ConnectionStreamBytes))?;
        usize::try_from(remaining)
            .ok()
            .filter(|n| *n > 0)
            .ok_or(Failure::Limit(LimitReason::ConnectionStreamBytes))
    }
    async fn write_raw(&mut self, bytes: &[u8]) -> Result<()> {
        let mut offset = 0;
        while offset < bytes.len() {
            self.wait(true).await?;
            let count = (bytes.len() - offset).min(self.remaining_stream()?);
            match self
                .stream
                .as_ref()
                .ok_or(Failure::Terminal)?
                .stream()
                .try_write(&bytes[offset..offset + count])
            {
                Ok(0) => return Err(Failure::Eof),
                Ok(n) => {
                    self.funding.record(Spending::StreamSent(n as u64));
                    offset += n;
                    self.progress.sent_stream_bytes = self
                        .progress
                        .sent_stream_bytes
                        .checked_add(n as u64)
                        .ok_or(Failure::Limit(LimitReason::ConnectionStreamBytes))?;
                    self.check()?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(Failure::Io),
            }
        }
        Ok(())
    }
    async fn read_raw(&mut self, bytes: &mut [u8]) -> Result<()> {
        let mut offset = 0;
        while offset < bytes.len() {
            self.wait(false).await?;
            let count = (bytes.len() - offset).min(self.remaining_stream()?);
            match self
                .stream
                .as_ref()
                .ok_or(Failure::Terminal)?
                .stream()
                .try_read(&mut bytes[offset..offset + count])
            {
                Ok(0) => return Err(Failure::Eof),
                Ok(n) => {
                    self.funding.record(Spending::StreamReceived(n as u64));
                    offset += n;
                    self.progress.received_stream_bytes = self
                        .progress
                        .received_stream_bytes
                        .checked_add(n as u64)
                        .ok_or(Failure::Limit(LimitReason::ConnectionStreamBytes))?;
                    self.check()?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(Failure::Io),
            }
        }
        Ok(())
    }
    async fn send_sasl(
        &mut self,
        state: u64,
        token: Option<&[u8]>,
        auth: Option<&[u8]>,
    ) -> Result<()> {
        let _payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::CryptoControl, CONTROL_BYTES))?;
        let mut message = Builder::new();
        message.uint(2, state)?;
        if let Some(v) = token {
            message.bytes(3, v)?;
        }
        if let Some(v) = auth {
            message.bytes(4, v)?;
        }
        let mut body = Vec::new();
        proto::append_delimited(&mut body, &request_header(-33, -1, &[])?)?;
        proto::append_delimited(&mut body, &message.finish())?;
        self.write_raw(&(body.len() as u32).to_be_bytes()).await?;
        self.write_raw(&body).await
    }
    async fn receive_sasl(&mut self) -> Result<PaidFrame<F::Permit>> {
        self.receive_sasl_frame(MAX_SASL, CONTROL_BYTES).await
    }
    async fn receive_application_frame(&mut self) -> Result<PaidFrame<F::Permit>> {
        self.receive_sasl_frame(APPLICATION_FRAME_MAX, APPLICATION_FRAME_BYTES)
            .await
    }
    async fn receive_sasl_frame(
        &mut self,
        maximum: usize,
        quote: usize,
    ) -> Result<PaidFrame<F::Permit>> {
        let payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::CryptoControl, quote))?;
        let mut prefix = [0; 4];
        self.read_raw(&mut prefix).await?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length == 0 || length > maximum {
            return Err(Failure::Limit(LimitReason::Frame));
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| Failure::Funding)?;
        bytes.resize(length, 0);
        self.read_raw(&mut bytes).await?;
        let mut position = 0;
        response_header(proto::delimited(&bytes, &mut position)?, SASL_CALL, None)?;
        let message = proto::delimited(&bytes, &mut position)?;
        let start = message.as_ptr() as usize - bytes.as_ptr() as usize;
        let end = start + message.len();
        if position != bytes.len() {
            return Err(Failure::Protocol);
        }
        Ok(PaidFrame {
            bytes,
            start,
            end,
            _payment: payment,
        })
    }
    async fn challenge(&mut self) -> Result<PaidFrame<F::Permit>> {
        let mut frame = self.receive_sasl().await?;
        let fields = Message(frame.body());
        fields.verify(&[1, 2, 3], &[], false, &mut Budget::default())?;
        sasl_version(fields)?;
        if fields.need_uint(2)? != 3 {
            return Err(Failure::Protocol);
        }
        let token = fields.need_bytes(3)?;
        let start = token.as_ptr() as usize - frame.bytes.as_ptr() as usize;
        let end = start + token.len();
        frame.start = start;
        frame.end = end;
        Ok(frame)
    }
    async fn handshake(&mut self, initial: &OutboundToken) -> Result<()> {
        self.write_raw(b"hrpc\x09\x00\xdf").await?;
        self.send_sasl(1, None, None).await?;
        let negotiation = self.receive_sasl().await?;
        let fields = Message(negotiation.body());
        fields.verify(&[1, 2, 3, 4], &[4], false, &mut Budget::default())?;
        sasl_version(fields)?;
        if fields.need_uint(2)? != 1 || fields.bytes(3)?.is_some_and(|v| !v.is_empty()) {
            return Err(Failure::Protocol);
        }
        let service = self.binding.config.namenode().principal();
        let mut parts = service.components();
        let protocol = parts.next().ok_or(Failure::InvalidBinding)?;
        let server = parts.next().ok_or(Failure::InvalidBinding)?;
        let _payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::CryptoControl, CONTROL_BYTES))?;
        let selected = select_sasl_authentication(fields, protocol, server)?;
        self.send_sasl(2, Some(initial.as_bytes()), Some(&selected))
            .await?;
        drop(negotiation);
        let reply = self.challenge().await?;
        let now = self.check()?.seconds();
        let completion = self
            .mechanism
            .receive_ap_rep(reply.body(), now)
            .map_err(|_| Failure::Protection)?;
        self.send_sasl(4, Some(completion.as_bytes()), None).await?;
        drop(reply);
        let offer = self.challenge().await?;
        let now = self.check()?.seconds();
        let selection = self
            .mechanism
            .receive_layer_offer(offer.body(), now)
            .map_err(|_| Failure::Protection)?;
        self.send_sasl(4, Some(selection.as_bytes()), None).await?;
        drop(offer);
        let success = self.receive_sasl().await?;
        let message = Message(success.body());
        message.verify(&[1, 2, 3], &[], false, &mut Budget::default())?;
        sasl_version(message)?;
        if message.need_uint(2)? != 0 || message.bytes(3)?.is_some_and(|v| !v.is_empty()) {
            return Err(Failure::Protocol);
        }
        let now = self.check()?.seconds();
        self.mechanism
            .confirm_server_success(now)
            .map_err(|_| Failure::Protection)?;
        drop(success);
        let mut user = Builder::new();
        user.text(1, self.binding.config.client_principal().as_str())?;
        let mut context = Builder::new();
        context.bytes(2, &user.finish())?;
        context.text(3, PROTOCOL)?;
        let mut body = Vec::new();
        proto::append_delimited(&mut body, &request_header(-3, -1, &self.client_id)?)?;
        proto::append_delimited(&mut body, &context.finish())?;
        self.send_plain_frame(&body).await
    }
    async fn send_plain_frame(&mut self, body: &[u8]) -> Result<()> {
        let _payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::CryptoControl, CONTROL_BYTES))?;
        if body.is_empty() || body.len() > proto::MAX_REQUEST {
            return Err(Failure::Limit(LimitReason::Frame));
        }
        let maximum = self
            .mechanism
            .negotiated_limits()
            .ok_or(Failure::Protection)?
            .effective_send_plaintext_max;
        if maximum == 0 {
            return Err(Failure::Protection);
        }
        let mut framed = Vec::new();
        framed
            .try_reserve_exact(body.len() + 4)
            .map_err(|_| Failure::Funding)?;
        framed.extend_from_slice(&(body.len() as u32).to_be_bytes());
        framed.extend_from_slice(body);
        for chunk in framed.chunks(maximum) {
            let now = self.check()?.seconds();
            let token = self
                .mechanism
                .seal_application(chunk, now)
                .map_err(|_| Failure::Protection)?;
            self.send_sasl(5, Some(token.as_bytes()), None).await?;
        }
        Ok(())
    }
    fn open_application_record(&mut self, token: &[u8], now: i64) -> Result<Pending<F::Permit>> {
        let payment = self.funding.reserve(Claim::bytes(
            ResourceKind::DecodedRecord,
            APPLICATION_DECODED_BYTES,
        ))?;
        let plain =
            self.mechanism
                .open_application(token, now)
                .map_err(|failure| match failure {
                    crate::mechanism::Failure::ApplicationBounds => {
                        Failure::Limit(LimitReason::Frame)
                    }
                    _ => Failure::Protection,
                })?;
        if plain.as_bytes().is_empty() {
            return Err(Failure::Protocol);
        }
        Ok(Pending {
            bytes: plain.into_bytes(),
            position: 0,
            _payment: payment,
        })
    }
    async fn read_plain(&mut self, output: &mut [u8], logical: bool) -> Result<()> {
        let mut used = 0;
        while used < output.len() {
            if self
                .pending
                .as_ref()
                .is_none_or(|p| p.position == p.bytes.len())
            {
                self.pending = None;
                let frame = self.receive_application_frame().await?;
                let fields = Message(frame.body());
                fields.verify(&[1, 2, 3], &[], false, &mut Budget::default())?;
                sasl_version(fields)?;
                if fields.need_uint(2)? != 5 {
                    return Err(Failure::Protection);
                }
                if self.progress.received_private_records >= 8192 {
                    return Err(Failure::Limit(LimitReason::PrivateRecords));
                }
                let now = self.check()?.seconds();
                let pending = self.open_application_record(fields.need_bytes(3)?, now)?;
                self.progress.received_private_records = self
                    .progress
                    .received_private_records
                    .checked_add(1)
                    .filter(|v| *v <= 8192)
                    .ok_or(Failure::Limit(LimitReason::PrivateRecords))?;
                self.pending = Some(pending);
            }
            let pending = self.pending.as_mut().ok_or(Failure::Protocol)?;
            let count = (output.len() - used).min(pending.bytes.len() - pending.position);
            output[used..used + count]
                .copy_from_slice(&pending.bytes[pending.position..pending.position + count]);
            pending.position += count;
            used += count;
            if logical {
                self.funding
                    .record(Spending::LogicalResponseDelivered(count as u64));
                self.progress.logical_response_bytes = self
                    .progress
                    .logical_response_bytes
                    .checked_add(count as u64)
                    .ok_or(Failure::Limit(LimitReason::ConnectionLogicalBytes))?;
            }
            self.check()?;
        }
        Ok(())
    }
    async fn call(&mut self, method: &str, request: &[u8]) -> Result<PaidFrame<F::Permit>> {
        if self.progress.admitted_calls >= self.limits.connection.max_calls {
            return Err(Failure::Limit(LimitReason::ConnectionCalls));
        }
        let call = self.next_call;
        self.next_call = self
            .next_call
            .checked_add(1)
            .ok_or(Failure::Limit(LimitReason::ConnectionCalls))?;
        self.funding.record(Spending::RpcAdmitted);
        self.progress.admitted_calls += 1;
        let _control = self
            .funding
            .reserve(Claim::bytes(ResourceKind::Control, CONTROL_BYTES))?;
        let mut header = Builder::new();
        header.text(1, method)?;
        header.text(2, PROTOCOL)?;
        header.uint(3, 1)?;
        let mut body = Vec::new();
        proto::append_delimited(&mut body, &request_header(call, 0, &self.client_id)?)?;
        proto::append_delimited(&mut body, &header.finish())?;
        proto::append_delimited(&mut body, request)?;
        self.send_plain_frame(&body).await?;
        let mut prefix = [0; 4];
        self.read_plain(&mut prefix, false).await?;
        let length = u32::from_be_bytes(prefix) as usize;
        if length == 0 || length > proto::MAX_LOGICAL {
            return Err(Failure::Limit(LimitReason::Frame));
        }
        let admitted = self
            .progress
            .admitted_logical_response_bytes
            .checked_add(length as u64)
            .filter(|n| *n <= self.limits.connection.max_admitted_logical_bytes)
            .ok_or(Failure::Limit(LimitReason::ConnectionLogicalBytes))?;
        self.funding
            .record(Spending::LogicalResponseAdmitted(length as u64));
        self.progress.admitted_logical_response_bytes = admitted;
        let payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::LogicalResponse, length))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| Failure::Funding)?;
        bytes.resize(length, 0);
        self.read_plain(&mut bytes, true).await?;
        let mut position = 0;
        response_header(
            proto::delimited(&bytes, &mut position)?,
            call as u32 as u64,
            Some(&self.client_id),
        )?;
        let result = proto::delimited(&bytes, &mut position)?;
        let start = result.as_ptr() as usize - bytes.as_ptr() as usize;
        let end = start + result.len();
        if position != bytes.len()
            || self
                .pending
                .as_ref()
                .is_some_and(|p| p.position != p.bytes.len())
        {
            return Err(Failure::Protocol);
        }
        self.pending = None;
        Ok(PaidFrame {
            bytes,
            start,
            end,
            _payment: payment,
        })
    }
    /// Read exactly one located status under the native mounted-root scope.
    /// Host preparation passes false; a Reader's fences pass true. This method
    /// admits the 8 MiB logical envelope before reassembly and checks RPC
    /// correlation, but the caller must still run bounded complete-file shape
    /// admission (including the separate 16 MiB decoded-storage ceiling).
    pub async fn get_located_file_info(
        &mut self,
        path: &HdfsAbsolutePath,
        need_block_token: bool,
    ) -> Result<LocatedFileInfo<F::Permit>> {
        self.begin()?;
        let result = self
            .get_located_file_info_inner(path, need_block_token)
            .await;
        match result {
            Ok(value) => {
                self.busy = false;
                Ok(value)
            }
            Err(error) => {
                self.poison();
                Err(error)
            }
        }
    }
    async fn get_located_file_info_inner(
        &mut self,
        path: &HdfsAbsolutePath,
        need_block_token: bool,
    ) -> Result<LocatedFileInfo<F::Permit>> {
        let scope = self.scope.ok_or(Failure::WrongOperation)?;
        if !scope.mounted_root.absolute_path().contains(path) {
            return Err(Failure::InvalidScope);
        }
        let owner_payment = self.funding.reserve(Claim::bytes(
            ResourceKind::Control,
            std::mem::size_of::<LocatedFileInfo<F::Permit>>(),
        ))?;
        let _request_payment = self
            .funding
            .reserve(Claim::bytes(ResourceKind::Control, CONTROL_BYTES))?;
        let request = proto::located_file_info_request(path.as_str(), need_block_token)?;
        let call_id = u32::try_from(self.next_call)
            .map_err(|_| Failure::Limit(LimitReason::ConnectionCalls))?;
        let response = self.call("getLocatedFileInfo", &request).await?;
        self.check()?;
        Ok(LocatedFileInfo {
            logical: response.bytes,
            call_id,
            client_id: self.client_id,
            need_block_token,
            _response_payment: response._payment,
            _owner_payment: owner_payment,
        })
    }
    /// Fresh directory-kind observation only; this creates no file revision witness.
    pub async fn open_directory(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> Result<Directory<F::Permit>> {
        self.begin()?;
        let result = self.open_directory_inner(path).await;
        match result {
            Ok(v) => {
                self.busy = false;
                Ok(v)
            }
            Err(e) => {
                self.poison();
                Err(e)
            }
        }
    }
    async fn open_directory_inner(
        &mut self,
        path: &HdfsAbsolutePath,
    ) -> Result<Directory<F::Permit>> {
        let scope = self.scope.ok_or(Failure::WrongOperation)?;
        if self.directory_started {
            return Err(Failure::WrongOperation);
        }
        self.directory_started = true;
        if !scope.mounted_root.absolute_path().contains(path) {
            return Err(Failure::InvalidScope);
        }
        let _control = self
            .funding
            .reserve(Claim::bytes(ResourceKind::Control, CONTROL_BYTES))?;
        let mut request = Builder::new();
        request.text(1, path.as_str())?;
        let response = self.call("getFileInfo", &request.finish()).await?;
        let observation = listing::directory_status(response.body())?;
        self.check()?;
        listing::retain_directory(
            observation,
            scope,
            path,
            self.client_id,
            self.limits,
            self.funding,
        )
    }
    pub async fn list_first(
        &mut self,
        directory: Directory<F::Permit>,
    ) -> Result<ListingBatch<F::Permit>> {
        self.begin()?;
        if directory.state.origin_client != self.client_id {
            self.poison();
            return Err(Failure::InvalidScope);
        }
        let result = self.list_inner(directory.state, &[], 0, 0, 0).await;
        match result {
            Ok(v) => {
                self.busy = false;
                Ok(v)
            }
            Err(e) => {
                self.poison();
                Err(e)
            }
        }
    }
    pub async fn continue_listing(
        &mut self,
        cursor: ServerCursor<F::Permit>,
    ) -> Result<ListingBatch<F::Permit>> {
        self.begin()?;
        // A fresh connection never extends the original traversal's deadline.
        // Its actual stream/call ledger is still shared by the native controller.
        self.deadline = self.deadline.min(cursor.original_deadline);
        self.limits.deadline = self.limits.deadline.min(cursor.original_deadline);
        let result = self
            .list_inner(
                cursor.directory,
                &cursor.marker[..cursor.marker_len],
                cursor.inspected,
                cursor.visible,
                cursor.batches,
            )
            .await;
        drop(cursor._cursor_payment);
        match result {
            Ok(v) => {
                self.busy = false;
                Ok(v)
            }
            Err(e) => {
                self.poison();
                Err(e)
            }
        }
    }
    async fn list_inner(
        &mut self,
        directory: PaidArc<DirectoryState<F::Permit>>,
        marker: &[u8],
        inspected: u32,
        visible: u32,
        batches: u32,
    ) -> Result<ListingBatch<F::Permit>> {
        self.check()?;
        if batches >= 64 {
            return Err(Failure::Limit(LimitReason::Batches));
        }
        let scope = self.scope.ok_or(Failure::WrongOperation)?;
        if scope.id != directory.scope
            || scope.mounted_root != &directory.root
            || self.limits.traversal_entries != directory.entry_ceilings
        {
            return Err(Failure::InvalidScope);
        }
        if inspected >= directory.entry_ceilings.max_inspected_entries {
            return Err(Failure::Limit(LimitReason::InspectedEntries));
        }
        if visible >= directory.entry_ceilings.max_directory_entries {
            return Err(Failure::Limit(LimitReason::VisibleEntries));
        }
        let _control = self
            .funding
            .reserve(Claim::bytes(ResourceKind::Control, CONTROL_BYTES))?;
        let mut request = Builder::new();
        request.text(1, directory.path.as_str())?;
        request.bytes(2, marker)?;
        request.uint(3, 0)?;
        let response = self.call("getListing", &request.finish()).await?;
        let mut batch_inspected = 0u32;
        let proof = listing::listing_preflight(response.body(), &directory.path, marker, || {
            self.check()?;
            if self.progress.inspected_entries >= directory.entry_ceilings.max_inspected_entries
                || inspected
                    .checked_add(batch_inspected)
                    .is_none_or(|n| n >= directory.entry_ceilings.max_inspected_entries)
            {
                return Err(Failure::Limit(LimitReason::InspectedEntries));
            }
            self.funding.record(Spending::InspectedEntry);
            self.progress.inspected_entries += 1;
            batch_inspected += 1;
            Ok(())
        })?;
        let counts = listing::TraversalCounts {
            inspected,
            visible,
            batches,
        }
        .advance(proof.count, directory.entry_ceilings)?;
        let payment = self.funding.reserve(proof.claim::<F::Permit>()?)?;
        let _projection = self
            .funding
            .reserve(Claim::bytes(ResourceKind::Control, 64 * 1024))?;
        let result =
            listing::materialize(response.body(), directory, proof, counts, payment, || {
                self.check().map(|_| ())
            })?;
        self.check()?;
        Ok(result)
    }
}
fn select_sasl_authentication(
    fields: Message<'_>,
    protocol: &str,
    server: &str,
) -> Result<Vec<u8>> {
    let mut selected = None;
    let mut count = 0;
    for field in fields.iter() {
        let field = field?;
        if field.tag != 4 {
            continue;
        }
        count += 1;
        if count > 8 {
            return Err(Failure::Limit(LimitReason::Protobuf));
        }
        let Value::Bytes(raw) = field.value else {
            return Err(Failure::Protocol);
        };
        let auth = Message(raw);
        let mut auth_budget = Budget::default();
        auth.verify(&[1, 2, 3, 4, 5], &[], false, &mut auth_budget)?;
        let _ = proto::text(auth.need_bytes(1)?, 64, &mut auth_budget)?;
        let _ = proto::text(auth.need_bytes(2)?, 64, &mut auth_budget)?;
        if let Some(value) = auth.bytes(3)? {
            let _ = proto::text(value, 255, &mut auth_budget)?;
        }
        if let Some(value) = auth.bytes(4)? {
            let _ = proto::text(value, 255, &mut auth_budget)?;
        }
        if let Some(value) = auth.bytes(5)? {
            auth_budget.leaf(value, 64 * 1024)?;
        }
        if auth.need_bytes(1)? == b"KERBEROS" && auth.need_bytes(2)? == b"GSSAPI" {
            if selected.is_some()
                || auth.bytes(3)? != Some(protocol.as_bytes())
                || auth.bytes(4)? != Some(server.as_bytes())
                || auth.bytes(5)?.is_some_and(|v| !v.is_empty())
            {
                return Err(Failure::Protection);
            }
            let mut choice = Builder::new();
            choice.text(1, "KERBEROS")?;
            choice.text(2, "GSSAPI")?;
            choice.text(3, protocol)?;
            choice.text(4, server)?;
            selected = Some(choice.finish());
        }
    }
    selected.ok_or(Failure::Protection)
}

fn wall_tick(now: CheckedTime) -> Result<u64> {
    u64::try_from(now.seconds())
        .ok()
        .and_then(|v| v.checked_mul(1_000_000))
        .and_then(|v| v.checked_add(u64::from(now.microseconds())))
        .ok_or(Failure::Clock)
}
fn validate_binding(
    binding: NameNodeBinding<'_>,
    credential: &CheckedServiceCredential,
) -> Result<()> {
    let endpoint = binding.config.namenode().endpoint();
    if binding.numeric.port() != endpoint.port()
        || endpoint
            .ip_addr()
            .is_some_and(|ip| ip != binding.numeric.ip())
    {
        return Err(Failure::InvalidBinding);
    }
    if let std::net::SocketAddr::V6(v) = binding.numeric
        && (v.scope_id() != 0 || v.flowinfo() != 0)
    {
        return Err(Failure::InvalidBinding);
    }
    let service = binding.config.namenode().principal();
    let client = binding.config.client_principal();
    if credential.service().realm != service.realm()
        || !credential
            .service()
            .components
            .iter()
            .map(String::as_str)
            .eq(service.components())
        || credential.client().realm != client.realm()
        || !credential
            .client()
            .components
            .iter()
            .map(String::as_str)
            .eq(client.components())
    {
        return Err(Failure::WrongCredential);
    }
    Ok(())
}
fn request_header(call: i32, retry: i32, client: &[u8]) -> Result<Vec<u8>> {
    let mut h = Builder::new();
    h.uint(1, 2)?;
    h.uint(2, 0)?;
    h.sint32(3, call)?;
    h.bytes(4, client)?;
    h.sint32(5, retry)?;
    Ok(h.finish())
}
fn response_header(raw: &[u8], call: u64, client: Option<&[u8]>) -> Result<()> {
    let h = Message(raw);
    let mut budget = Budget::default();
    h.verify(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[], false, &mut budget)?;
    if h.need_uint(1)? != call {
        return Err(Failure::Protocol);
    }
    let status = h.need_uint(2)?;
    if status > 2 {
        return Err(Failure::Protocol);
    }
    if h.bytes(10)?.is_some() {
        return Err(Failure::Protocol);
    }
    if h.uint(3)?.is_some_and(|v| v > u64::from(u32::MAX))
        || h.uint(9)?.is_some_and(|v| v > i64::MAX as u64)
    {
        return Err(Failure::Protocol);
    }
    if let Some(id) = h.bytes(7)?
        && (id.len() > 16 || client.is_some_and(|expected| id != expected))
    {
        return Err(Failure::Protocol);
    }
    if let Some(retry) = h.uint(8)? {
        let expected = if call == SASL_CALL { 1 } else { 0 };
        if retry != expected {
            return Err(Failure::Protocol);
        }
    }
    if h.uint(6)?.is_some_and(|value| value > u64::from(u32::MAX)) {
        return Err(Failure::Protocol);
    }
    let class = h.bytes(4)?;
    let message = h.bytes(5)?;
    if let Some(v) = class {
        let _ = proto::text(v, 4096, &mut budget)?;
    }
    if let Some(v) = message {
        let _ = proto::text(v, 4096, &mut budget)?;
    }
    if status != 0 {
        let class = class.unwrap_or_default();
        return Err(if class.ends_with(b"AccessControlException") {
            Failure::AccessDenied
        } else if class.ends_with(b"FileNotFoundException") {
            Failure::NotFound
        } else if class.ends_with(b"UnresolvedPathException")
            || class.ends_with(b"UnresolvedLinkException")
        {
            Failure::UnresolvedPath
        } else {
            Failure::Remote
        });
    }
    if class.is_some() || message.is_some() || h.uint(6)?.is_some() {
        return Err(Failure::Protocol);
    }
    Ok(())
}

fn sasl_version(message: Message<'_>) -> Result<()> {
    if message
        .uint(1)?
        .is_some_and(|value| value > u64::from(u32::MAX))
    {
        return Err(Failure::Protocol);
    }
    Ok(())
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;

#[cfg(test)]
mod failure_tests {
    use super::*;
    use crate::{ConnectionAllowance, TraversalEntryCeilings};

    /// B-HD8/B26: fixed exception classes preserve absence, permission and
    /// unresolved-path findings. Peer messages never become failure content.
    #[test]
    fn remote_directory_failures_use_fixed_reasons_without_peer_text() {
        for (class, expected) in [
            ("java.io.FileNotFoundException", Failure::NotFound),
            (
                "org.apache.hadoop.security.AccessControlException",
                Failure::AccessDenied,
            ),
            (
                "org.apache.hadoop.hdfs.protocol.UnresolvedPathException",
                Failure::UnresolvedPath,
            ),
            (
                "org.apache.hadoop.fs.UnresolvedLinkException",
                Failure::UnresolvedPath,
            ),
            ("synthetic.OtherException", Failure::Remote),
        ] {
            let mut header = Builder::new();
            header.uint(1, 7).unwrap();
            header.uint(2, 1).unwrap();
            header.text(4, class).unwrap();
            header.text(5, "synthetic peer-only detail").unwrap();
            let error = response_header(&header.finish(), 7, None).unwrap_err();
            assert_eq!(error, expected);
            assert!(!error.to_string().contains(class));
            assert!(!format!("{error:?}").contains("synthetic peer-only detail"));
        }
    }

    #[test]
    fn constructor_allowances_report_the_exact_existing_ceiling() {
        let limits = Limits {
            deadline: Instant::now(),
            connection: ConnectionAllowance {
                max_calls: 64,
                max_stream_bytes: 64 * 1024 * 1024,
                max_admitted_logical_bytes: 64 * 1024 * 1024,
            },
            traversal_entries: TraversalEntryCeilings {
                max_inspected_entries: 10_000,
                max_directory_entries: 5_000,
            },
        };
        assert_eq!(limits.validate(), Ok(()));
        for (calls, stream, logical, inspected, visible, reason) in [
            (65, 1, 1, 1, 1, LimitReason::ConnectionCalls),
            (1, 0, 1, 1, 1, LimitReason::ConnectionStreamBytes),
            (
                1,
                64 * 1024 * 1024 + 1,
                1,
                1,
                1,
                LimitReason::ConnectionStreamBytes,
            ),
            (1, 1, 0, 1, 1, LimitReason::ConnectionLogicalBytes),
            (
                1,
                1,
                64 * 1024 * 1024 + 1,
                1,
                1,
                LimitReason::ConnectionLogicalBytes,
            ),
            (1, 1, 1, 10_001, 1, LimitReason::InspectedEntries),
            (1, 1, 1, 1, 5_001, LimitReason::VisibleEntries),
        ] {
            let limits = Limits {
                connection: ConnectionAllowance {
                    max_calls: calls,
                    max_stream_bytes: stream,
                    max_admitted_logical_bytes: logical,
                },
                traversal_entries: TraversalEntryCeilings {
                    max_inspected_entries: inspected,
                    max_directory_entries: visible,
                },
                ..limits
            };
            assert_eq!(limits.validate(), Err(Failure::Limit(reason)));
        }
    }
}
