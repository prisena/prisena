//! One directly driven numeric TCP KDC exchange. No DNS, task, thread or retry.
use super::{AuthorityControl, HdfsAccessFailure, ledger};
use krb5::checked::CheckedTime;
use krb5::host::{ExchangeAllowance, HostFailure, HostIo, HostResult};
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::net::{TcpSocket, TcpStream};
use zeroize::Zeroizing;

pub(super) struct KdcIo<'a> {
    address: SocketAddr,
    control: &'a AuthorityControl,
    account: &'a ledger::OperationAccount,
    busy: AtomicBool,
    next_ordinal: AtomicUsize,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
/// Body payment stays through caller/library preflight/copy, including failure.
pub(super) struct PaidReply {
    bytes: Zeroizing<Vec<u8>>,
    _payment: ledger::Permit,
}
impl AsRef<[u8]> for PaidReply {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl<'a> KdcIo<'a> {
    pub(super) fn new(
        address: SocketAddr,
        control: &'a AuthorityControl,
        account: &'a ledger::OperationAccount,
    ) -> Self {
        Self {
            address,
            control,
            account,
            busy: AtomicBool::new(false),
            next_ordinal: AtomicUsize::new(1),
        }
    }
    fn check(&self) -> HostResult<CheckedTime> {
        self.control.check().map_err(|failure| match failure {
            HdfsAccessFailure::Canceled | HdfsAccessFailure::Revoked => HostFailure::Canceled,
            HdfsAccessFailure::Deadline => HostFailure::Deadline,
            HdfsAccessFailure::Funding => HostFailure::Budget,
            _ => HostFailure::Clock,
        })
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
    ) -> HostResult<()> {
        while !bytes.is_empty() {
            self.wait_ready(stream, true).await?;
            self.check()?;
            match stream.try_write(bytes) {
                Ok(0) => return Err(HostFailure::Transport),
                Ok(count) => {
                    allowance.record_sent(count as u64);
                    bytes = &bytes[count..];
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
    ) -> HostResult<()> {
        let mut offset = 0;
        while offset < bytes.len() {
            self.wait_ready(stream, false).await?;
            self.check()?;
            match stream.try_read(&mut bytes[offset..]) {
                Ok(0) => return Err(HostFailure::Transport),
                Ok(count) => {
                    allowance.record_received(count as u64);
                    offset += count;
                    self.check()?;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(HostFailure::Transport),
            }
        }
        Ok(())
    }
}
impl HostIo for KdcIo<'_> {
    type Reply = PaidReply;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        self.check()
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<PaidReply> {
        self.check()?;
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
        let spending = self
            .account
            .reserve_kdc_exchange(bytes as u64)
            .map_err(|_| HostFailure::Budget)?;
        // Own the real socket and kernel buffer quote before construction. It is
        // declared before stream, so cancellation drops the stream before payment.
        spending.record_logical_request(request.len() as u64);
        let _socket_payment = self
            .account
            .reserve_owned(2 * 1024 * 1024)
            .map_err(|_| HostFailure::Budget)?;
        let _rust_socket_payment = self
            .account
            .reserve_kerberos_owned(16 * 1024)
            .map_err(|_| HostFailure::Budget)?;
        let socket = if self.address.is_ipv4() {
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
            return Err(HostFailure::Budget);
        }
        let deadline = self
            .control
            .deadline
            .min(Instant::now() + Duration::from_secs(5));
        let connecting = socket.connect(self.address);
        tokio::pin!(connecting);
        let stream = tokio::select! {
            biased;
            _ = self.control.changed() => { self.check()?; return Err(HostFailure::Canceled); },
            _ = tokio::time::sleep_until(deadline.into()) => return Err(HostFailure::Deadline),
            result = &mut connecting => result.map_err(|_| HostFailure::Transport)?,
        };
        if stream.peer_addr().map_err(|_| HostFailure::Transport)? != self.address {
            return Err(HostFailure::Policy);
        }
        stream
            .set_nodelay(true)
            .map_err(|_| HostFailure::Transport)?;
        let request_length = u32::try_from(request.len())
            .map_err(|_| HostFailure::Budget)?
            .to_be_bytes();
        self.write_all(&stream, &request_length, &spending).await?;
        self.write_all(&stream, request, &spending).await?;
        let mut prefix = [0; 4];
        self.read_exact(&stream, &mut prefix, &spending).await?;
        let length =
            usize::try_from(u32::from_be_bytes(prefix)).map_err(|_| HostFailure::Budget)?;
        if length == 0 || length > allowance.max_reply_bytes {
            return Err(HostFailure::Budget);
        }
        let payment = self
            .account
            .reserve_kerberos_owned(length)
            .map_err(|_| HostFailure::Budget)?;
        let mut body = Zeroizing::new(Vec::new());
        body.try_reserve_exact(length)
            .map_err(|_| HostFailure::Budget)?;
        body.resize(length, 0);
        self.read_exact(&stream, &mut body, &spending).await?;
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
