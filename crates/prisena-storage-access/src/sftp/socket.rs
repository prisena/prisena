//! One SSH connection's bounded wire traffic and cancellation fence.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::task_tracker::TaskTrackerToken;

use crate::{ByteAllowance, IoContext, LimitAxis, StorageFailure, lock};

pub(super) const CONTROL_BYTES: u64 = 64 * 1024;
pub(super) const COPY_CLEANUP_BYTES: u64 = 1024 * 1024;
const READ_BUFFER_BYTES: usize = 32 * 1024;
const REKEY_SAFE_WIRE_BYTES: u64 = 768 * 1024 * 1024;

#[derive(Default)]
struct ReceiveWindow {
    delivered: u64,
    end: u64,
}

#[derive(Default)]
enum Cleanup {
    #[default]
    Before,
    Paused,
    Active {
        remaining: u64,
        deadline: Instant,
    },
}

impl Cleanup {
    fn available(
        &self,
        waiting: &mut Option<Waker>,
        cx: &Context<'_>,
    ) -> Poll<Result<u64, StorageFailure>> {
        match self {
            Self::Before => Poll::Ready(Ok(u64::MAX)),
            Self::Paused => {
                *waiting = Some(cx.waker().clone());
                Poll::Pending
            }
            Self::Active {
                remaining,
                deadline,
            } => Poll::Ready(if Instant::now() >= *deadline {
                Err(StorageFailure::Deadline)
            } else if *remaining == 0 {
                Err(StorageFailure::Limit(LimitAxis::WireBytes))
            } else {
                Ok(*remaining)
            }),
        }
    }

    fn consumed(&mut self, bytes: u64) {
        if let Self::Active { remaining, .. } = self {
            *remaining -= bytes;
        }
    }
}

#[derive(Default)]
struct CleanupFlow {
    phase: Cleanup,
    reading: Option<Waker>,
    writing: Option<Waker>,
}

impl CleanupFlow {
    fn io_budget(
        &mut self,
        usage: &ByteAllowance,
        writing: bool,
        cx: &Context<'_>,
    ) -> Poll<Result<u64, StorageFailure>> {
        let copy = usage.is_sftp_copy();
        if copy && !matches!(self.phase, Cleanup::Before) {
            usage.transfer_cleanup_checkpoint()?;
        } else if let Err(error) = usage.checkpoint() {
            if copy && matches!(error, StorageFailure::Canceled | StorageFailure::Deadline) {
                self.phase = Cleanup::Paused;
            } else {
                return Poll::Ready(Err(error));
            }
        }
        let waiting = if writing {
            &mut self.writing
        } else {
            &mut self.reading
        };
        let window = ready!(self.phase.available(waiting, cx))?;
        let remaining = if copy && matches!(self.phase, Cleanup::Before) {
            usage.remaining().saturating_sub(COPY_CLEANUP_BYTES)
        } else {
            usage.remaining()
        };
        Poll::Ready(Ok(window.min(remaining)))
    }
}

pub(super) struct SocketControl {
    cancel: CancellationToken,
    receive: Mutex<ReceiveWindow>,
    cleanup: Mutex<CleanupFlow>,
    failure: Mutex<Option<StorageFailure>>,
}

impl SocketControl {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            cancel: CancellationToken::new(),
            receive: Mutex::new(ReceiveWindow {
                delivered: 0,
                end: CONTROL_BYTES,
            }),
            cleanup: Mutex::default(),
            failure: Mutex::new(None),
        })
    }

    pub(super) fn cancellation(&self) -> CancellationToken {
        self.cancel.clone()
    }

    /// One serial request may cause its bounded response and SSH control
    /// traffic. Unused capacity does not accumulate across requests.
    pub(super) fn expect_reply(&self, payload_limit: u32) {
        let mut receive = lock(&self.receive);
        receive.end = receive.delivered + u64::from(payload_limit) + CONTROL_BYTES;
    }

    pub(super) fn pause_for_cleanup(&self) {
        let mut cleanup = lock(&self.cleanup);
        if matches!(cleanup.phase, Cleanup::Before) {
            cleanup.phase = Cleanup::Paused;
        }
    }

    pub(super) fn cleanup_window(
        &self,
        remaining: u64,
        deadline: Instant,
    ) -> Result<CleanupWindow<'_>, StorageFailure> {
        let waiting = {
            let mut cleanup = lock(&self.cleanup);
            if !matches!(cleanup.phase, Cleanup::Paused) {
                return Err(StorageFailure::Internal);
            }
            cleanup.phase = Cleanup::Active {
                remaining,
                deadline,
            };
            [cleanup.reading.take(), cleanup.writing.take()]
        };
        for waker in waiting.into_iter().flatten() {
            waker.wake();
        }
        Ok(CleanupWindow(self))
    }

    pub(super) fn failure(&self) -> Option<StorageFailure> {
        lock(&self.failure).clone()
    }

    fn fail(&self, reason: StorageFailure) -> io::Error {
        lock(&self.failure).get_or_insert(reason);
        self.cancel.cancel();
        io::Error::other("SFTP socket stopped")
    }
}

pub(super) struct CleanupWindow<'a>(&'a SocketControl);

impl Drop for CleanupWindow<'_> {
    fn drop(&mut self) {
        lock(&self.0.cleanup).phase = Cleanup::Paused;
    }
}

pub(super) struct BoundedSocket {
    tcp: TcpStream,
    control: Arc<SocketControl>,
    canceled: Pin<Box<dyn Future<Output = ()> + Send>>,
    usage: ByteAllowance,
    buffer: Box<[u8]>,
    // The call waits for this token after dropping its cancellation guard.
    // It drops after the socket and its final byte charges.
    _retirement: TaskTrackerToken,
}

impl BoundedSocket {
    pub(super) fn new(
        tcp: TcpStream,
        io: &IoContext,
        control: Arc<SocketControl>,
    ) -> Result<Self, StorageFailure> {
        let usage = io.wire_io_at_most(REKEY_SAFE_WIRE_BYTES)?;
        Ok(Self {
            tcp,
            canceled: Box::pin(control.cancellation().cancelled_owned()),
            control,
            usage,
            buffer: vec![0; READ_BUFFER_BYTES].into_boxed_slice(),
            _retirement: io.track_socket(),
        })
    }

    fn check_live(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if self.control.cancel.is_cancelled() || self.canceled.as_mut().poll(cx).is_ready() {
            return Err(io::Error::other("SFTP socket canceled"));
        }
        Ok(())
    }
}

impl AsyncRead for BoundedSocket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        target: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if target.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        self.check_live(cx)?;
        let socket = &mut *self;
        let mut cleanup = lock(&socket.control.cleanup);
        let flow = &mut *cleanup;
        let budget = ready!(flow.io_budget(&socket.usage, false, cx))
            .map_err(|error| socket.control.fail(error))?;
        let mut receive = lock(&socket.control.receive);
        let wanted = target.remaining().min(socket.buffer.len());
        let count = (wanted as u64)
            .min(receive.end - receive.delivered)
            .min(budget) as usize;
        if count == 0 {
            let axis = if budget == 0 {
                LimitAxis::WireBytes
            } else {
                LimitAxis::ProtocolInput
            };
            return Poll::Ready(Err(socket.control.fail(StorageFailure::Limit(axis))));
        }
        let mut input = ReadBuf::new(&mut socket.buffer[..count]);
        ready!(flow.io_budget(&socket.usage, false, cx))
            .map_err(|error| socket.control.fail(error))?;
        ready!(Pin::new(&mut socket.tcp).poll_read(cx, &mut input))?;
        let count = input.filled().len() as u64;
        socket
            .usage
            .consumed(count)
            .map_err(|error| socket.control.fail(error))?;
        flow.phase.consumed(count);
        receive.delivered += count;
        target.put_slice(input.filled());
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for BoundedSocket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        self.check_live(cx)?;
        let socket = &mut *self;
        let mut cleanup = lock(&socket.control.cleanup);
        let flow = &mut *cleanup;
        let budget = ready!(flow.io_budget(&socket.usage, true, cx))
            .map_err(|error| socket.control.fail(error))?;
        let count = (bytes.len() as u64).min(budget) as usize;
        if count == 0 {
            return Poll::Ready(Err(socket
                .control
                .fail(StorageFailure::Limit(LimitAxis::WireBytes))));
        }
        ready!(flow.io_budget(&socket.usage, true, cx))
            .map_err(|error| socket.control.fail(error))?;
        let written = ready!(Pin::new(&mut socket.tcp).poll_write(cx, &bytes[..count]))?;
        socket
            .usage
            .consumed(written as u64)
            .map_err(|error| socket.control.fail(error))?;
        flow.phase.consumed(written as u64);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check_live(cx)?;
        ready!(lock(&self.control.cleanup).io_budget(&self.usage, true, cx))
            .map_err(|error| self.control.fail(error))?;
        Pin::new(&mut self.tcp).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.tcp).poll_shutdown(cx)
    }
}
