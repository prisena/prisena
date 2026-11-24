//! Count the actual ciphertext and control bytes of both sockets.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::{ByteAllowance, IoContext, LimitAxis, StorageFailure, lock};

const BUFFER_BYTES: usize = 32 * 1024;
const CLEANUP_BYTES: u64 = 1024 * 1024;

pub(super) struct WireMeter {
    bytes: Mutex<WireBytes>,
    failure: Mutex<Option<StorageFailure>>,
}

struct WireBytes {
    operation: ByteAllowance,
    remaining: u64,
    cleanup_reserve: u64,
    cleanup_remaining: u64,
    cleanup_deadline: Option<Instant>,
    local_cleanup: bool,
}

impl WireBytes {
    fn remaining(&self) -> u64 {
        self.operation.remaining().min(self.remaining)
    }

    fn consumed(&mut self, bytes: u64) -> Result<(), StorageFailure> {
        self.operation.consumed(bytes)?;
        self.remaining -= bytes;
        if self.cleanup_deadline.is_some() {
            self.cleanup_remaining -= bytes;
        }
        Ok(())
    }

    fn checkpoint(&self) -> Result<(), StorageFailure> {
        match self.cleanup_deadline {
            Some(deadline) if Instant::now() >= deadline => Err(StorageFailure::Deadline),
            Some(_) => self.operation.transfer_cleanup_checkpoint(),
            None => self.operation.checkpoint(),
        }
    }
}

impl WireMeter {
    pub(super) fn new(
        io: &IoContext,
        handshake_ceiling: Option<u64>,
    ) -> Result<Arc<Self>, StorageFailure> {
        let operation = io.wire_io_at_most(u64::MAX)?;
        let cleanup_reserve =
            handshake_ceiling.map_or(0, |_| CLEANUP_BYTES.min(operation.remaining() / 8));
        let remaining =
            (operation.remaining() - cleanup_reserve).min(handshake_ceiling.unwrap_or(u64::MAX));
        Ok(Arc::new(Self {
            bytes: Mutex::new(WireBytes {
                operation,
                remaining,
                cleanup_reserve,
                cleanup_remaining: CLEANUP_BYTES,
                cleanup_deadline: None,
                local_cleanup: false,
            }),
            failure: Mutex::default(),
        }))
    }

    pub(super) fn begin_cleanup(&self) {
        let mut bytes = lock(&self.bytes);
        if !bytes.local_cleanup {
            bytes.remaining = bytes.remaining().min(CLEANUP_BYTES);
            bytes.local_cleanup = true;
        }
    }

    pub(super) fn remaining(&self) -> u64 {
        lock(&self.bytes).remaining()
    }

    pub(super) fn begin_transfer(&self) -> u64 {
        let mut bytes = lock(&self.bytes);
        bytes.remaining = bytes.operation.remaining() - bytes.cleanup_reserve;
        bytes.remaining
    }

    /// Called only with an original control socket, after its data socket
    /// has been dropped and a Browser cleanup ticket has been admitted.
    pub(super) fn begin_ticketed_cleanup(&self, ceiling: u64, deadline: Instant) {
        let mut bytes = lock(&self.bytes);
        bytes.remaining = bytes
            .operation
            .remaining()
            .min(ceiling)
            .min(bytes.cleanup_remaining);
        bytes.cleanup_deadline = Some(deadline);
        *lock(&self.failure) = None;
    }

    pub(super) fn failure(&self) -> Option<StorageFailure> {
        lock(&self.failure).clone()
    }

    fn refuse(&self, reason: StorageFailure) -> io::Error {
        lock(&self.failure).get_or_insert(reason);
        io::Error::other("FTPS wire limit or scope refusal")
    }
}

pub(super) struct MeteredTcp {
    socket: TcpStream,
    meter: Arc<WireMeter>,
    buffer: Box<[u8]>,
    receive_remaining: Option<u64>,
}

impl MeteredTcp {
    pub(super) fn new(socket: TcpStream, meter: Arc<WireMeter>) -> Self {
        Self {
            socket,
            meter,
            buffer: vec![0; BUFFER_BYTES].into_boxed_slice(),
            receive_remaining: None,
        }
    }

    pub(super) fn bound_receive(&mut self, bytes: u64) {
        self.receive_remaining = Some(bytes);
    }
}

impl AsyncRead for MeteredTcp {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        output: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if output.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let stream = self.get_mut();
        let meter = &stream.meter;
        let mut bytes = lock(&meter.bytes);
        bytes.checkpoint().map_err(|reason| meter.refuse(reason))?;
        if stream.receive_remaining == Some(0) {
            return Poll::Ready(Err(meter.refuse(StorageFailure::Protocol)));
        }
        let maximum = (output.remaining().min(stream.buffer.len()) as u64)
            .min(bytes.remaining())
            .min(stream.receive_remaining.unwrap_or(u64::MAX)) as usize;
        if maximum == 0 {
            return Poll::Ready(Err(
                meter.refuse(StorageFailure::Limit(LimitAxis::WireBytes))
            ));
        }
        let mut input = ReadBuf::new(&mut stream.buffer[..maximum]);
        ready!(Pin::new(&mut stream.socket).poll_read(cx, &mut input))?;
        let received = input.filled().len() as u64;
        bytes
            .consumed(received)
            .map_err(|reason| meter.refuse(reason))?;
        if let Some(remaining) = &mut stream.receive_remaining {
            *remaining -= received;
        }
        output.put_slice(input.filled());
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for MeteredTcp {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        input: &[u8],
    ) -> Poll<io::Result<usize>> {
        if input.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let stream = self.get_mut();
        let meter = &stream.meter;
        let mut bytes = lock(&meter.bytes);
        bytes.checkpoint().map_err(|reason| meter.refuse(reason))?;
        let maximum = (input.len() as u64).min(bytes.remaining()) as usize;
        if maximum == 0 {
            return Poll::Ready(Err(
                meter.refuse(StorageFailure::Limit(LimitAxis::WireBytes))
            ));
        }
        let written = ready!(Pin::new(&mut stream.socket).poll_write(cx, &input[..maximum]))?;
        bytes
            .consumed(written as u64)
            .map_err(|reason| meter.refuse(reason))?;
        Poll::Ready(Ok(written))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let stream = self.get_mut();
        lock(&stream.meter.bytes)
            .checkpoint()
            .map_err(|reason| stream.meter.refuse(reason))?;
        Pin::new(&mut stream.socket).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().socket).poll_shutdown(cx)
    }
}
