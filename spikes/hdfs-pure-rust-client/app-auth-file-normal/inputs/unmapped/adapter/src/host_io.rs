//! Owned numeric TCP for the single valid-normal Host acquisition fixture.
//!
//! Every exchange is awaited in one caller-owned current-thread runtime. There
//! are no spawned transport tasks, resolver or retry. This finite probe does
//! not establish production app cancellation, confinement or allocator bounds.

use std::future::Future;
use std::net::{Shutdown, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use krb5::checked::CheckedTime;
use krb5::host::{AllocationKind, ExchangeAllowance, HostFailure, HostFunding, HostIo, HostResult};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use zeroize::Zeroizing;

const MAX_FRAME_BYTES: usize = 64 * 1024;
const MAX_SOCKET_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_RESERVED_BYTES: usize = 16 * 1024 * 1024;

struct Budget {
    live: AtomicUsize,
    peak: AtomicUsize,
}

/// Finite local reservation ledger, shared by the library and Host reply/input
/// owners. It measures selected payments, not whole-process heap/RSS.
#[derive(Clone)]
pub struct Funding(Arc<Budget>);

pub struct Permit {
    budget: Arc<Budget>,
    bytes: usize,
}

impl Funding {
    /// Selected reservation counters only: not heap, RSS or app account-zero.
    pub fn snapshot(&self) -> (usize, usize) {
        (
            self.0.live.load(Ordering::Acquire),
            self.0.peak.load(Ordering::Acquire),
        )
    }

    pub fn new() -> Self {
        Self(Arc::new(Budget {
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }))
    }

    pub fn reserve_bytes(&self, bytes: usize) -> HostResult<Permit> {
        if bytes == 0 || bytes > MAX_RESERVED_BYTES {
            return Err(HostFailure::Budget);
        }
        let old = self
            .0
            .live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                live.checked_add(bytes)
                    .filter(|next| *next <= MAX_RESERVED_BYTES)
            })
            .map_err(|_| HostFailure::Budget)?;
        self.0.peak.fetch_max(old + bytes, Ordering::AcqRel);
        Ok(Permit {
            budget: Arc::clone(&self.0),
            bytes,
        })
    }
}

impl HostFunding for Funding {
    type Permit = Permit;

    fn reserve(&self, _kind: AllocationKind, bytes: usize) -> HostResult<Self::Permit> {
        self.reserve_bytes(bytes)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.budget.live.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// The returned logical reply keeps its original Host reservation alive until
/// the library finishes complete borrowed preflight and any admitted copy.
pub struct FundedReply {
    bytes: Zeroizing<Vec<u8>>,
    _payment: Permit,
}

impl AsRef<[u8]> for FundedReply {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

pub struct NumericHostIo {
    deadline: Instant,
    canceled: watch::Sender<bool>,
    funding: Funding,
    exchanges: AtomicUsize,
    socket_bytes: AtomicU64,
}

impl NumericHostIo {
    pub fn new(deadline: Instant, funding: Funding) -> Self {
        let (canceled, _) = watch::channel(false);
        Self {
            deadline,
            canceled,
            funding,
            exchanges: AtomicUsize::new(0),
            socket_bytes: AtomicU64::new(0),
        }
    }

    /// An owning caller can request cancellation without dropping acquisition
    /// ownership. The fixture invokes this only after its awaited exchange set.
    pub fn cancel(&self) {
        self.canceled.send_replace(true);
    }

    pub fn counts(&self) -> (usize, u64) {
        (
            self.exchanges.load(Ordering::Acquire),
            self.socket_bytes.load(Ordering::Acquire),
        )
    }

    async fn bounded<T>(&self, io: impl Future<Output = std::io::Result<T>>) -> HostResult<T> {
        self.checkpoint()?;
        let mut cancellation = self.canceled.subscribe();
        if *cancellation.borrow() {
            return Err(HostFailure::Canceled);
        }
        let result = tokio::select! {
            biased;
            _ = cancellation.changed() => return Err(HostFailure::Canceled),
            result = tokio::time::timeout_at(tokio::time::Instant::from_std(self.deadline), io) => result,
        };
        result
            .map_err(|_| HostFailure::Deadline)?
            .map_err(|_| HostFailure::Transport)
    }

    fn charge_actual(&self, bytes: usize) -> HostResult<()> {
        let bytes = u64::try_from(bytes).map_err(|_| HostFailure::Budget)?;
        let previous = self.socket_bytes.fetch_add(bytes, Ordering::AcqRel);
        if previous
            .checked_add(bytes)
            .is_none_or(|total| total > MAX_SOCKET_BYTES)
        {
            Err(HostFailure::Budget)
        } else {
            Ok(())
        }
    }

    async fn write_all_counted(&self, stream: &mut TcpStream, bytes: &[u8]) -> HostResult<()> {
        let mut remaining = bytes;
        while !remaining.is_empty() {
            let count = self.bounded(stream.write(remaining)).await?;
            self.charge_actual(count)?;
            self.checkpoint()?;
            if count == 0 {
                return Err(HostFailure::Transport);
            }
            remaining = &remaining[count..];
        }
        Ok(())
    }

    async fn read_exact_counted(&self, stream: &mut TcpStream, bytes: &mut [u8]) -> HostResult<()> {
        let mut position = 0;
        while position < bytes.len() {
            let count = self.bounded(stream.read(&mut bytes[position..])).await?;
            self.charge_actual(count)?;
            self.checkpoint()?;
            if count == 0 {
                return Err(HostFailure::Transport);
            }
            position += count;
        }
        Ok(())
    }
}

impl HostIo for NumericHostIo {
    type Reply = FundedReply;

    fn checkpoint(&self) -> HostResult<CheckedTime> {
        if *self.canceled.borrow() {
            return Err(HostFailure::Canceled);
        }
        if Instant::now() >= self.deadline {
            return Err(HostFailure::Deadline);
        }
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| HostFailure::Clock)?;
        let seconds = i64::try_from(elapsed.as_secs()).map_err(|_| HostFailure::Clock)?;
        CheckedTime::new(seconds, elapsed.subsec_micros()).map_err(|_| HostFailure::Clock)
    }

    async fn exchange(
        &self,
        request: &[u8],
        allowance: ExchangeAllowance,
    ) -> HostResult<Self::Reply> {
        self.checkpoint()?;
        if allowance.deadline != self.deadline
            || request.is_empty()
            || request.len() > MAX_FRAME_BYTES
            || allowance.max_reply_bytes == 0
            || allowance.max_reply_bytes > MAX_FRAME_BYTES
            || allowance.ordinal != self.exchanges.load(Ordering::Acquire) + 1
        {
            return Err(HostFailure::Policy);
        }
        // This counter observes actual HostIo dispatches into the one numeric
        // TCP exchange path, never a speculative library request reservation.
        self.exchanges.fetch_add(1, Ordering::AcqRel);
        let address = SocketAddr::from(([127, 0, 0, 1], 61189));
        let mut stream = self.bounded(TcpStream::connect(address)).await?;
        if stream.peer_addr().map_err(|_| HostFailure::Transport)? != address {
            return Err(HostFailure::Transport);
        }
        stream
            .set_nodelay(true)
            .map_err(|_| HostFailure::Transport)?;
        let length = u32::try_from(request.len())
            .map_err(|_| HostFailure::Budget)?
            .to_be_bytes();
        self.write_all_counted(&mut stream, &length).await?;
        self.write_all_counted(&mut stream, request).await?;
        let mut prefix = [0u8; 4];
        self.read_exact_counted(&mut stream, &mut prefix).await?;
        let size = usize::try_from(u32::from_be_bytes(prefix)).map_err(|_| HostFailure::Budget)?;
        if size == 0 || size > allowance.max_reply_bytes || size > MAX_FRAME_BYTES {
            return Err(HostFailure::Budget);
        }
        // Prefix validation and actual prepayment precede response allocation.
        let payment = self.funding.reserve_bytes(size)?;
        let mut body = Zeroizing::new(Vec::new());
        body.try_reserve_exact(size)
            .map_err(|_| HostFailure::Budget)?;
        if body.capacity() > size {
            return Err(HostFailure::Budget);
        }
        body.resize(size, 0);
        self.read_exact_counted(&mut stream, &mut body).await?;
        let socket = stream.into_std().map_err(|_| HostFailure::Transport)?;
        socket
            .shutdown(Shutdown::Both)
            .map_err(|_| HostFailure::Transport)?;
        drop(socket);
        // There is no spawned IO to join. The owned exchange socket is closed
        // and all its actual read/write futures have returned before exposure.
        self.checkpoint()?;
        Ok(FundedReply {
            bytes: body,
            _payment: payment,
        })
    }
}
