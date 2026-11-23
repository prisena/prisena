//! Count the actual ciphertext and control bytes of both sockets.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

use crate::{ByteAllowance, IoContext, LimitAxis, StorageFailure, lock};

const BUFFER_BYTES: usize = 32 * 1024;
const CLEANUP_BYTES: u64 = 1024 * 1024;

pub(super) struct WireMeter {
    bytes: Mutex<WireBytes>,
    failure: Mutex<Option<StorageFailure>>,
}

struct WireBytes {
    operation: ByteAllowance,
    cleanup_remaining: Option<u64>,
}

impl WireBytes {
    fn remaining(&self) -> u64 {
        self.operation
            .remaining()
            .min(self.cleanup_remaining.unwrap_or(u64::MAX))
    }

    fn consumed(&mut self, bytes: u64) -> Result<(), StorageFailure> {
        self.operation.consumed(bytes)?;
        if let Some(remaining) = &mut self.cleanup_remaining {
            *remaining -= bytes;
        }
        Ok(())
    }
}

impl WireMeter {
    pub(super) fn new(io: &IoContext) -> Result<Arc<Self>, StorageFailure> {
        Ok(Arc::new(Self {
            bytes: Mutex::new(WireBytes {
                operation: io.wire_io_at_most(u64::MAX)?,
                cleanup_remaining: None,
            }),
            failure: Mutex::default(),
        }))
    }

    pub(super) fn begin_cleanup(&self) {
        lock(&self.bytes)
            .cleanup_remaining
            .get_or_insert(CLEANUP_BYTES);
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
}

impl MeteredTcp {
    pub(super) fn new(socket: TcpStream, meter: Arc<WireMeter>) -> Self {
        Self {
            socket,
            meter,
            buffer: vec![0; BUFFER_BYTES].into_boxed_slice(),
        }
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
        bytes
            .operation
            .checkpoint()
            .map_err(|reason| meter.refuse(reason))?;
        let maximum =
            (output.remaining().min(stream.buffer.len()) as u64).min(bytes.remaining()) as usize;
        if maximum == 0 {
            return Poll::Ready(Err(
                meter.refuse(StorageFailure::Limit(LimitAxis::WireBytes))
            ));
        }
        let mut input = ReadBuf::new(&mut stream.buffer[..maximum]);
        ready!(Pin::new(&mut stream.socket).poll_read(cx, &mut input))?;
        bytes
            .consumed(input.filled().len() as u64)
            .map_err(|reason| meter.refuse(reason))?;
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
        bytes
            .operation
            .checkpoint()
            .map_err(|reason| meter.refuse(reason))?;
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
            .operation
            .checkpoint()
            .map_err(|reason| stream.meter.refuse(reason))?;
        Pin::new(&mut stream.socket).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().socket).poll_shutdown(cx)
    }
}
