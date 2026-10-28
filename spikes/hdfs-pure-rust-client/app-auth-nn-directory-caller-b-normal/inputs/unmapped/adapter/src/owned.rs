//! Concrete normal-only original account, clock, keytab and numeric KDC owners.
//! Runtime/FD/platform quotes are selected payments, not physical/RSS proofs.
use crate::{Failure, Result, account};
use krb5::checked::CheckedTime;
use krb5::host::{ExchangeAllowance, HostFailure, HostIo, HostResult};
use prisena_hdfs_file_observation::{AllocationClaim, ResourceKind, Storage};
use prisena_hdfs_mapped_storage::MappedStorage;
use prisena_hdfs_nn::{Control, Failure as NnFailure};
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Read};
use std::net::SocketAddr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::{TcpSocket, TcpStream};
use tokio::sync::Notify;

const MIB: usize = 1024 * 1024;
const MAX_FRAME: usize = 64 * 1024;
const MAX_KEYTAB: usize = 45 * 1024;
const MAX_EXCHANGES: usize = 8;
// Keep the original selected socket quote split by what it owns. The platform
// portion is not a Rust Kerberos owner or a complete physical/kernel bound.
const SOCKET_PLATFORM_QUOTE: usize = 2 * MIB;
const SOCKET_RUST_OWNER_QUOTE: usize = 16 * 1024;

type Bytes = MappedStorage<u8, account::Permit>;

fn allocate_bytes(operation: &account::OperationAccount, count: usize) -> Result<Bytes> {
    if count == 0 || count > MAX_FRAME {
        return Err(Failure::Account);
    }
    prisena_hdfs_mapped_storage::allocate(
        AllocationClaim {
            kind: ResourceKind::PrivateAccess,
            elements: count,
            element_bytes: 1,
            element_alignment: 1,
            layout_bytes: count,
            max_charged_bytes: MAX_FRAME,
            sensitive: true,
        },
        0u8,
        |rounded| {
            operation
                .reserve_kerberos_owned(rounded)
                .map_err(|_| prisena_hdfs_mapped_storage::Failure::Funding)
        },
    )
    .map_err(|_| Failure::Account)
}

/// Real regular-file input in page-rounded prepaid scrubbed mapping. No vault,
/// password, cache, environment or keytab payload enters public output.
pub struct PaidKeytab {
    bytes: Bytes,
    _payment: account::Permit,
}
impl PaidKeytab {
    pub fn bytes(&self) -> &[u8] {
        self.bytes.values()
    }
    pub fn len(&self) -> usize {
        self.bytes.values().len()
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.values().is_empty()
    }
}
fn keytab_stat(path: &Path) -> Result<Metadata> {
    let value = fs::symlink_metadata(path).map_err(|_| Failure::Authentication)?;
    if !value.is_file()
        || value.file_type().is_symlink()
        || value.uid() != 0
        || value.mode() & 0o7777 != 0o600
        || !(2..=MAX_KEYTAB as u64).contains(&value.len())
    {
        return Err(Failure::Authentication);
    }
    Ok(value)
}
fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.mode() == b.mode()
        && a.uid() == b.uid()
        && a.gid() == b.gid()
        && a.nlink() == b.nlink()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}
pub fn read_keytab(operation: &account::OperationAccount, path: &Path) -> Result<PaidKeytab> {
    if path != Path::new("/state/fixture/coexist.keytab") {
        return Err(Failure::Authentication);
    }
    operation.checkpoint().map_err(|_| Failure::Account)?;
    // Before opening the FD or constructing its metadata/mapping handle. This
    // fixed component owner quote is not a complete kernel/allocator bound.
    let owner = operation
        .reserve_kerberos_owned(16 * 1024)
        .map_err(|_| Failure::Account)?;
    let before = keytab_stat(path)?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Failure::Authentication)?;
    let opened = file.metadata().map_err(|_| Failure::Authentication)?;
    if !same_file(&before, &opened) {
        return Err(Failure::Authentication);
    }
    let count = usize::try_from(opened.len()).map_err(|_| Failure::Authentication)?;
    let mut bytes = allocate_bytes(operation, count)?;
    file.read_exact(bytes.values_mut())
        .map_err(|_| Failure::Authentication)?;
    let mut trailing = [0u8; 1];
    if file
        .read(&mut trailing)
        .map_err(|_| Failure::Authentication)?
        != 0
        || !same_file(
            &before,
            &file.metadata().map_err(|_| Failure::Authentication)?,
        )
        || !same_file(&before, &keytab_stat(path)?)
    {
        return Err(Failure::Authentication);
    }
    drop(file);
    operation.checkpoint().map_err(|_| Failure::Account)?;
    Ok(PaidKeytab {
        bytes,
        _payment: owner,
    })
}

pub struct OriginalControl {
    operation: account::OperationAccount,
    deadline: Instant,
    canceled: AtomicBool,
    changed: Notify,
    last_wall: AtomicU64,
    _payment: account::Permit,
}
impl OriginalControl {
    pub fn new(operation: &account::OperationAccount) -> Result<Self> {
        let payment = operation
            .reserve_kerberos_owned(std::mem::size_of::<Self>() + 16 * 1024)
            .map_err(|_| Failure::Account)?;
        Ok(Self {
            operation: operation.clone(),
            deadline: operation.deadline(),
            canceled: AtomicBool::new(false),
            changed: Notify::new(),
            last_wall: AtomicU64::new(0),
            _payment: payment,
        })
    }
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    fn time(&self) -> prisena_hdfs_nn::Result<CheckedTime> {
        if self.canceled.load(Ordering::Acquire) {
            return Err(NnFailure::Canceled);
        }
        if Instant::now() >= self.deadline {
            return Err(NnFailure::Deadline);
        }
        self.operation
            .checkpoint()
            .map_err(|_| NnFailure::Funding)?;
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| NnFailure::Clock)?;
        let tick = u64::try_from(elapsed.as_micros()).map_err(|_| NnFailure::Clock)?;
        self.last_wall
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (tick >= old).then_some(tick)
            })
            .map_err(|_| NnFailure::Clock)?;
        let seconds = i64::try_from(elapsed.as_secs()).map_err(|_| NnFailure::Clock)?;
        CheckedTime::new(seconds, elapsed.subsec_micros()).map_err(|_| NnFailure::Clock)
    }
    pub async fn changed_original(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.time().is_err() {
                return;
            }
            tokio::select! {
                biased;
                _ = &mut changed => {},
                _ = tokio::time::sleep_until(self.deadline.into()) => return,
            }
        }
    }
}
impl Control for OriginalControl {
    fn checkpoint(&self) -> prisena_hdfs_nn::Result<CheckedTime> {
        self.time()
    }
    async fn changed(&self) {
        self.changed_original().await
    }
}
fn host_error(error: NnFailure) -> HostFailure {
    match error {
        NnFailure::Canceled | NnFailure::Revoked => HostFailure::Canceled,
        NnFailure::Deadline | NnFailure::Expired => HostFailure::Deadline,
        NnFailure::Clock => HostFailure::Clock,
        _ => HostFailure::Budget,
    }
}

pub struct PaidReply {
    bytes: Bytes,
    _payment: account::Permit,
}
impl AsRef<[u8]> for PaidReply {
    fn as_ref(&self) -> &[u8] {
        self.bytes.values()
    }
}
pub struct NumericKdc<'a> {
    operation: &'a account::OperationAccount,
    control: &'a OriginalControl,
    address: SocketAddr,
    busy: AtomicBool,
    next: AtomicUsize,
    _payment: account::Permit,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl<'a> NumericKdc<'a> {
    pub fn new(
        control: &'a OriginalControl,
        config: &prisena_hdfs_contract::HdfsConnectionConfigV1,
    ) -> Result<Self> {
        let operation = &control.operation;
        let kdcs = config.kdc_endpoints();
        let expected = SocketAddr::from(([127, 0, 0, 1], 61189));
        if kdcs.len() != 1
            || kdcs[0]
                .ip_addr()
                .map(|ip| SocketAddr::new(ip, kdcs[0].port()))
                != Some(expected)
        {
            return Err(Failure::Scope);
        }
        let payment = operation
            .reserve_kerberos_owned(std::mem::size_of::<Self>() + 16 * 1024)
            .map_err(|_| Failure::Account)?;
        Ok(Self {
            operation,
            control,
            address: SocketAddr::from(([127, 0, 0, 1], 61189)),
            busy: AtomicBool::new(false),
            next: AtomicUsize::new(1),
            _payment: payment,
        })
    }
    async fn wait(&self, stream: &TcpStream, write: bool) -> HostResult<()> {
        self.checkpoint()?;
        tokio::select! {
            biased;
            _ = self.control.changed_original() => { self.checkpoint()?; Err(HostFailure::Canceled) },
            _ = tokio::time::sleep_until(self.operation.deadline().into()) => Err(HostFailure::Deadline),
            result = async { if write { stream.writable().await } else { stream.readable().await } } => result.map_err(|_| HostFailure::Transport),
        }
    }
    async fn write_all(
        &self,
        stream: &TcpStream,
        mut data: &[u8],
        spending: &account::KdcAllowance,
    ) -> HostResult<()> {
        while !data.is_empty() {
            self.wait(stream, true).await?;
            self.checkpoint()?;
            let remaining = usize::try_from(
                spending
                    .remaining_stream()
                    .map_err(|_| HostFailure::Budget)?,
            )
            .map_err(|_| HostFailure::Budget)?;
            let count = data.len().min(remaining);
            if count == 0 {
                return Err(HostFailure::Budget);
            }
            match stream.try_write(&data[..count]) {
                Ok(0) => return Err(HostFailure::Transport),
                Ok(written) => {
                    spending.record_sent(written as u64);
                    data = &data[written..];
                    self.checkpoint()?;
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
        data: &mut [u8],
        spending: &account::KdcAllowance,
    ) -> HostResult<()> {
        let mut offset = 0;
        while offset < data.len() {
            self.wait(stream, false).await?;
            self.checkpoint()?;
            let remaining = usize::try_from(
                spending
                    .remaining_stream()
                    .map_err(|_| HostFailure::Budget)?,
            )
            .map_err(|_| HostFailure::Budget)?;
            let count = (data.len() - offset).min(remaining);
            if count == 0 {
                return Err(HostFailure::Budget);
            }
            match stream.try_read(&mut data[offset..offset + count]) {
                Ok(0) => return Err(HostFailure::Transport),
                Ok(read) => {
                    spending.record_received(read as u64);
                    offset += read;
                    self.checkpoint()?;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(HostFailure::Transport),
            }
        }
        Ok(())
    }
}
impl HostIo for NumericKdc<'_> {
    type Reply = PaidReply;
    fn checkpoint(&self) -> HostResult<CheckedTime> {
        self.control.time().map_err(host_error)
    }
    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<PaidReply> {
        self.checkpoint()?;
        if allowance.deadline != self.operation.deadline()
            || request.is_empty()
            || request.len() > MAX_FRAME
            || allowance.max_reply_bytes == 0
            || allowance.max_reply_bytes > MAX_FRAME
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
        let ordinal = self.next.fetch_add(1, Ordering::AcqRel);
        if ordinal != allowance.ordinal || ordinal > MAX_EXCHANGES {
            return Err(HostFailure::Policy);
        }
        let maximum = request
            .len()
            .checked_add(allowance.max_reply_bytes)
            .and_then(|n| n.checked_add(8))
            .ok_or(HostFailure::Budget)?;
        let spending = self
            .operation
            .reserve_kdc_exchange(maximum as u64)
            .map_err(|_| HostFailure::Budget)?;
        spending.record_logical_request(request.len() as u64);
        let _socket_platform_payment = self
            .operation
            .reserve_owned(SOCKET_PLATFORM_QUOTE)
            .map_err(|_| HostFailure::Budget)?;
        let _socket_rust_owner_payment = self
            .operation
            .reserve_kerberos_owned(SOCKET_RUST_OWNER_QUOTE)
            .map_err(|_| HostFailure::Budget)?;
        let socket = TcpSocket::new_v4().map_err(|_| HostFailure::Transport)?;
        socket
            .set_recv_buffer_size(64 * 1024)
            .map_err(|_| HostFailure::Transport)?;
        socket
            .set_send_buffer_size(64 * 1024)
            .map_err(|_| HostFailure::Transport)?;
        if socket
            .recv_buffer_size()
            .map_err(|_| HostFailure::Transport)?
            > MIB as u32
            || socket
                .send_buffer_size()
                .map_err(|_| HostFailure::Transport)?
                > MIB as u32
        {
            return Err(HostFailure::Budget);
        }
        let deadline = self
            .operation
            .deadline()
            .min(Instant::now() + Duration::from_secs(5));
        let connecting = socket.connect(self.address);
        tokio::pin!(connecting);
        let stream = tokio::select! {
            biased;
            _ = self.control.changed_original() => { self.checkpoint()?; return Err(HostFailure::Canceled); },
            _ = tokio::time::sleep_until(deadline.into()) => return Err(HostFailure::Deadline),
            result = &mut connecting => result.map_err(|_| HostFailure::Transport)?,
        };
        if stream.peer_addr().map_err(|_| HostFailure::Transport)? != self.address {
            return Err(HostFailure::Policy);
        }
        stream
            .set_nodelay(true)
            .map_err(|_| HostFailure::Transport)?;
        self.write_all(&stream, &(request.len() as u32).to_be_bytes(), &spending)
            .await?;
        self.write_all(&stream, request, &spending).await?;
        let mut prefix = [0u8; 4];
        self.read_exact(&stream, &mut prefix, &spending).await?;
        let count = usize::try_from(u32::from_be_bytes(prefix)).map_err(|_| HostFailure::Budget)?;
        if count == 0 || count > allowance.max_reply_bytes {
            return Err(HostFailure::Budget);
        }
        let owner = self
            .operation
            .reserve_kerberos_owned(std::mem::size_of::<PaidReply>() + 1024)
            .map_err(|_| HostFailure::Budget)?;
        let mut bytes = allocate_bytes(self.operation, count).map_err(|_| HostFailure::Budget)?;
        self.read_exact(&stream, bytes.values_mut(), &spending)
            .await?;
        spending.record_logical_reply(count as u64);
        drop(stream);
        self.checkpoint()?;
        Ok(PaidReply {
            bytes,
            _payment: owner,
        })
    }
}
