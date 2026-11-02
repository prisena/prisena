//! Sequential, directly owned numeric TCP KDC attempts. No DNS or task spawn.
//! D-H7 allows switching only on connect failure/timeout or EOF before any byte.
use super::dispatch::{DispatchState, TrackedIo};
use super::{AuthorityControl, HdfsAccessFailure, ledger};
use krb5::checked::CheckedTime;
use krb5::host::{ExchangeAllowance, HostFailure, HostIo, HostResult};
use prisena_hdfs_contract::HdfsConnectionConfigV1;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::net::{TcpSocket, TcpStream};
use zeroize::Zeroizing;

// Admit two complete existing request/reply envelopes (AS + NN TGS), with
// two four-byte lengths per exchange, before starting any credential work.
// A one-byte request lower bound cannot cover the real encoded requests.
// This quote changes no stream ceiling; retries still consume the same share.
pub(crate) const MIN_DISCOVERY_STREAM: u64 = 2 * (2 * 64 * 1024 + 8);
pub(super) struct KdcIo<'a, T = TcpTransport> {
    addresses: [Option<SocketAddr>; 8], // inherited configured KDC bound
    control: &'a AuthorityControl,
    account: &'a ledger::OperationAccount,
    busy: AtomicBool,
    next_ordinal: AtomicUsize,
    selected: AtomicUsize,
    answered: AtomicBool,
    transport: T,
    dispatch: DispatchState,
    stream_ceiling: u64,
    attempt_ceiling: u32,
    discovery_limit: std::sync::atomic::AtomicU8,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
/// Body payment stays through complete caller/library preflight, including refusal.
pub(super) struct PaidReply {
    bytes: Zeroizing<Vec<u8>>,
    _payment: ledger::Permit,
}
impl AsRef<[u8]> for PaidReply {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
#[derive(Clone, Copy)]
pub(super) enum AttemptFailure {
    Connect,
    ConnectTimeout,
    EmptyEof,
    Terminal(HostFailure),
}
impl From<HostFailure> for AttemptFailure {
    fn from(failure: HostFailure) -> Self {
        Self::Terminal(failure)
    }
}
pub(super) trait Transport: Sync {
    type Reply: AsRef<[u8]> + Send;
    fn exchange<'a>(
        &'a self,
        attempt: Attempt<'a>,
        address: SocketAddr,
        request: &'a [u8],
        allowance: ExchangeAllowance,
        spending: &'a ledger::KdcAllowance,
    ) -> impl std::future::Future<Output = std::result::Result<Self::Reply, AttemptFailure>> + Send + 'a;
}
pub(super) struct TcpTransport;
impl<'a> KdcIo<'a> {
    pub(super) fn new(
        config: &HdfsConnectionConfigV1,
        control: &'a AuthorityControl,
        account: &'a ledger::OperationAccount,
    ) -> super::Result<Self> {
        let mut addresses = [None; 8];
        for (slot, endpoint) in addresses.iter_mut().zip(config.kdc_endpoints()) {
            *slot = Some(SocketAddr::new(
                endpoint
                    .ip_addr()
                    .ok_or(HdfsAccessFailure::DnsNotImplemented)?,
                endpoint.port(),
            ));
        }
        Ok(Self::with_transport(
            addresses,
            control,
            account,
            TcpTransport,
        ))
    }
}
impl<'a, T> KdcIo<'a, T> {
    fn with_transport(
        addresses: [Option<SocketAddr>; 8],
        control: &'a AuthorityControl,
        account: &'a ledger::OperationAccount,
        transport: T,
    ) -> Self {
        Self {
            addresses,
            control,
            account,
            busy: AtomicBool::new(false),
            next_ordinal: AtomicUsize::new(1),
            selected: AtomicUsize::new(0),
            answered: AtomicBool::new(false),
            transport,
            dispatch: DispatchState::default(),
            stream_ceiling: ledger::KDC_STREAM_CEILING,
            attempt_ceiling: ledger::KDC_EXCHANGE_CEILING,
            discovery_limit: std::sync::atomic::AtomicU8::new(0),
        }
    }
    pub(super) fn discovery_limit(&self) -> Option<super::HdfsDiscoveryLimit> {
        match self.discovery_limit.load(Ordering::Acquire) {
            1 => Some(super::HdfsDiscoveryLimit::Requests),
            2 => Some(super::HdfsDiscoveryLimit::Bytes),
            _ => None,
        }
    }
    pub(super) fn answered_endpoint_ordinal(&self) -> Option<usize> {
        self.answered
            .load(Ordering::Acquire)
            .then(|| self.selected.load(Ordering::Acquire) + 1)
    }
    pub(super) fn limit_discovery(&mut self, stream_bytes: u64, attempts: u32) {
        self.stream_ceiling = self.stream_ceiling.min(stream_bytes);
        self.attempt_ceiling = self.attempt_ceiling.min(attempts);
    }
}
impl<T: Transport> TrackedIo for KdcIo<'_, T> {
    fn dispatch(&self) -> &DispatchState {
        &self.dispatch
    }
}
impl<T: Transport> HostIo for KdcIo<'_, T> {
    type Reply = T::Reply;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        check(self.control)
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<Self::Reply> {
        self.checkpoint()?;
        if allowance.deadline != self.control.deadline
            || request.is_empty()
            || request.len() > 64 * 1024
            || allowance.max_reply_bytes == 0
            || allowance.max_reply_bytes > 64 * 1024
        {
            return Err(HostFailure::Policy);
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(HostFailure::Policy);
        }
        let _busy = Busy(&self.busy);
        let ordinal = self.next_ordinal.fetch_add(1, Ordering::AcqRel);
        if ordinal != allowance.ordinal || ordinal > 73 {
            return Err(HostFailure::Policy);
        }
        let bytes = request
            .len()
            .checked_add(allowance.max_reply_bytes)
            .and_then(|n| n.checked_add(8))
            .ok_or(HostFailure::Budget)?;
        loop {
            self.checkpoint()?;
            let selected = self.selected.load(Ordering::Acquire);
            let address = self
                .addresses
                .get(selected)
                .copied()
                .flatten()
                .ok_or(HostFailure::Transport)?;
            // Each physical failover burns an original exchange and stream share;
            // the provider's logical ordinal/deadline is never reset or extended.
            let assigned = self.account.snapshot().assigned;
            if assigned.kdc_exchanges >= self.attempt_ceiling {
                self.discovery_limit.store(1, Ordering::Release);
                return Err(HostFailure::Budget);
            }
            if assigned
                .kdc_stream_bytes
                .checked_add(bytes as u64)
                .is_none_or(|n| n > self.stream_ceiling)
            {
                self.discovery_limit.store(2, Ordering::Release);
                return Err(HostFailure::Budget);
            }
            let spending = self
                .account
                .reserve_kdc_exchange(bytes as u64)
                .map_err(|_| HostFailure::Budget)?;
            spending.record_logical_request(request.len() as u64);
            let attempt = Attempt {
                control: self.control,
                account: self.account,
                answered: &self.answered,
                dispatch: &self.dispatch,
            };
            match self
                .transport
                .exchange(attempt, address, request, allowance, &spending)
                .await
            {
                Ok(reply) => return Ok(reply),
                Err(failure) => {
                    self.checkpoint()?;
                    let error = match failure {
                        AttemptFailure::Connect | AttemptFailure::EmptyEof => {
                            HostFailure::Transport
                        }
                        AttemptFailure::ConnectTimeout => HostFailure::Transport,
                        AttemptFailure::Terminal(failure) => return Err(failure),
                    };
                    if self.answered.load(Ordering::Acquire)
                        || self
                            .addresses
                            .get(selected + 1)
                            .copied()
                            .flatten()
                            .is_none()
                    {
                        return Err(error);
                    }
                    self.selected.store(selected + 1, Ordering::Release);
                }
            }
        }
    }
}
fn check(control: &AuthorityControl) -> HostResult<CheckedTime> {
    control.check().map_err(|failure| match failure {
        HdfsAccessFailure::Canceled | HdfsAccessFailure::Revoked => HostFailure::Canceled,
        HdfsAccessFailure::Deadline => HostFailure::Deadline,
        HdfsAccessFailure::Funding => HostFailure::Budget,
        _ => HostFailure::Clock,
    })
}
pub(super) struct Attempt<'a> {
    control: &'a AuthorityControl,
    account: &'a ledger::OperationAccount,
    answered: &'a AtomicBool,
    dispatch: &'a DispatchState,
}
impl Attempt<'_> {
    fn sent_body_progress(&self, preauth: bool, complete: bool) {
        if preauth && complete {
            self.dispatch.preauth_sent();
        }
    }
    fn check(&self) -> HostResult<CheckedTime> {
        check(self.control)
    }
    async fn wait_ready(&self, stream: &TcpStream, write: bool) -> HostResult<()> {
        self.check()?;
        tokio::select! {
            biased;
            _ = self.control.changed() => { self.check()?; Err(HostFailure::Canceled) },
            _ = tokio::time::sleep_until(self.control.deadline.into()) => Err(HostFailure::Deadline),
            result = async { if write { stream.writable().await } else { stream.readable().await } } => result.map_err(|_| HostFailure::Transport),
        }
    }
    async fn write_all(
        &self,
        stream: &TcpStream,
        mut bytes: &[u8],
        allowance: &ledger::KdcAllowance,
        preauth: bool,
    ) -> HostResult<()> {
        while !bytes.is_empty() {
            self.wait_ready(stream, true).await?;
            self.check()?;
            match stream.try_write(bytes) {
                Ok(0) => return Err(HostFailure::Transport),
                Ok(count) => {
                    allowance.record_sent(count as u64);
                    bytes = &bytes[count..];
                    // Latch before the next cancellation check: a cancel racing
                    // with the final write cannot erase the actual send fact.
                    self.sent_body_progress(preauth, bytes.is_empty());
                    self.check()?;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(HostFailure::Transport),
            }
        }
        Ok(())
    }
    async fn read_exact(
        &self,
        stream: &TcpStream,
        bytes: &mut [u8],
        allowance: &ledger::KdcAllowance,
    ) -> std::result::Result<(), AttemptFailure> {
        let mut offset = 0;
        while offset < bytes.len() {
            self.wait_ready(stream, false).await?;
            self.check()?;
            match stream.try_read(&mut bytes[offset..]) {
                Ok(0) if !self.answered.load(Ordering::Acquire) => {
                    return Err(AttemptFailure::EmptyEof);
                }
                Ok(0) => return Err(AttemptFailure::Terminal(HostFailure::Transport)),
                Ok(count) => {
                    self.answered.store(true, Ordering::Release);
                    allowance.record_received(count as u64);
                    offset += count;
                    self.check()?;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(AttemptFailure::Terminal(HostFailure::Transport)),
            }
        }
        Ok(())
    }
}
fn reply_length(prefix: [u8; 4], maximum: usize) -> HostResult<usize> {
    let length = usize::try_from(u32::from_be_bytes(prefix)).map_err(|_| HostFailure::Budget)?;
    if length == 0 || length > maximum {
        return Err(HostFailure::Budget);
    }
    Ok(length)
}
impl Transport for TcpTransport {
    type Reply = PaidReply;
    async fn exchange(
        &self,
        attempt: Attempt<'_>,
        address: SocketAddr,
        request: &[u8],
        allowance: ExchangeAllowance,
        spending: &ledger::KdcAllowance,
    ) -> std::result::Result<PaidReply, AttemptFailure> {
        attempt
            .exchange_tcp(address, request, allowance, spending)
            .await
    }
}
impl Attempt<'_> {
    async fn exchange_tcp(
        &self,
        address: SocketAddr,
        request: &[u8],
        allowance: ExchangeAllowance,
        spending: &ledger::KdcAllowance,
    ) -> std::result::Result<PaidReply, AttemptFailure> {
        // Own the real socket and kernel buffer quote before construction. It is
        // declared before stream, so cancellation drops the stream before payment.
        let _socket_payment = self
            .account
            .reserve_owned(2 * 1024 * 1024)
            .map_err(|_| HostFailure::Budget)?;
        let _rust_socket_payment = self
            .account
            .reserve_kerberos_owned(16 * 1024)
            .map_err(|_| HostFailure::Budget)?;
        let socket = if address.is_ipv4() {
            TcpSocket::new_v4()
        } else {
            TcpSocket::new_v6()
        }
        .map_err(|_| HostFailure::Transport)?;
        socket
            .set_recv_buffer_size(64 * 1024)
            .map_err(|_| HostFailure::Transport)?;
        socket
            .set_send_buffer_size(64 * 1024)
            .map_err(|_| HostFailure::Transport)?;
        if socket
            .recv_buffer_size()
            .map_err(|_| HostFailure::Transport)?
            > 1024 * 1024
            || socket
                .send_buffer_size()
                .map_err(|_| HostFailure::Transport)?
                > 1024 * 1024
        {
            return Err(HostFailure::Budget.into());
        }
        let deadline = self
            .control
            .deadline
            .min(Instant::now() + Duration::from_secs(5));
        let connecting = socket.connect(address);
        tokio::pin!(connecting);
        let stream = tokio::select! {
            biased;
            _ = self.control.changed() => { self.check()?; return Err(HostFailure::Canceled.into()); },
            _ = tokio::time::sleep_until(deadline.into()) => {
                self.check()?;
                return Err(AttemptFailure::ConnectTimeout);
            },
            result = &mut connecting => result.map_err(|_| AttemptFailure::Connect)?,
        };
        if stream.peer_addr().map_err(|_| HostFailure::Transport)? != address {
            return Err(HostFailure::Policy.into());
        }
        stream
            .set_nodelay(true)
            .map_err(|_| HostFailure::Transport)?;
        let request_length = u32::try_from(request.len())
            .map_err(|_| HostFailure::Budget)?
            .to_be_bytes();
        self.write_all(&stream, &request_length, spending, false)
            .await?;
        self.write_all(
            &stream,
            request,
            spending,
            super::classification::has_preauth_timestamp(request),
        )
        .await?;
        let mut prefix = [0; 4];
        self.read_exact(&stream, &mut prefix, spending).await?;
        let length = reply_length(prefix, allowance.max_reply_bytes)?;
        let payment = self
            .account
            .reserve_kerberos_owned(length)
            .map_err(|_| HostFailure::Budget)?;
        let mut body = Zeroizing::new(Vec::new());
        body.try_reserve_exact(length)
            .map_err(|_| HostFailure::Budget)?;
        body.resize(length, 0);
        self.read_exact(&stream, &mut body, spending).await?;
        spending.record_logical_reply(length as u64);
        // This is a directly owned Tokio stream, no producer/background join is
        // hidden. Drop retires its userspace FD before publishing any response.
        drop(stream);
        self.check()?;
        Ok(PaidReply {
            bytes: body,
            _payment: payment,
        })
    }
}
#[cfg(test)]
mod tests;
