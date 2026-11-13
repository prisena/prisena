use super::native_current_cell::{Current, Prepared};
use crate::codec::UserError;
use crate::codec::UserError::*;
use crate::frame::{self, Frame, FrameSize};
use crate::hpack;

use bytes::{Buf, BufMut, BytesMut};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_util::io::poll_write_buf;

use std::io::{self, Cursor};

// A macro to get around a method needing to borrow &mut self
macro_rules! limited_write_buf {
    ($self:expr) => {{
        let limit = $self.max_frame_size() + frame::HEADER_LEN;
        $self.buf.get_mut().limit(limit)
    }};
}

#[derive(Debug)]
pub struct FramedWrite<T, B> {
    /// Upstream `AsyncWrite`
    inner: T,
    final_flush_done: bool,

    encoder: Encoder<B>,
    native_current: Option<crate::native_current::WriteWatch>,
    native_read_hook: Option<crate::native_read::NativeCurrentReadHook>,
}

#[derive(Debug)]
struct Encoder<B> {
    /// HPACK encoder
    hpack: hpack::Encoder,

    /// Write buffer
    ///
    /// TODO: Should this be a ring buffer?
    buf: Cursor<BytesMut>,

    /// Next frame to encode
    next: Option<Next<B>>,

    /// Last data frame
    last_data_frame: Option<Current<frame::Data<B>>>,

    /// Max frame size, this is specified by the peer
    max_frame_size: FrameSize,

    /// Chain payloads bigger than this.
    chain_threshold: usize,

    /// Min buffer required to attempt to write a frame
    min_buffer_capacity: usize,
    native_expected_scope: Option<bytes::native_funding::ScopeRef>,
}

#[derive(Debug)]
enum Next<B> {
    Data(Current<frame::Data<B>>),
    Continuation(Current<frame::Continuation>),
    NativePing(crate::native_ping::NativePing, usize),
}

/// Initialize the connection with this amount of write buffer.
///
/// The minimum MAX_FRAME_SIZE is 16kb, so always be able to send a HEADERS
/// frame that big.
const DEFAULT_BUFFER_CAPACITY: usize = 16 * 1_024;

/// Chain payloads bigger than this when vectored I/O is enabled. The remote
/// will never advertise a max frame size less than this (well, the spec says
/// the max frame size can't be less than 16kb, so not even close).
const CHAIN_THRESHOLD: usize = 256;

/// Chain payloads bigger than this when vectored I/O is **not** enabled.
/// A larger value in this scenario will reduce the number of small and
/// fragmented data being sent, and hereby improve the throughput.
const CHAIN_THRESHOLD_WITHOUT_VECTORED_IO: usize = 1024;

/// Source-only wire-buffer capacity bounds for the actual native encoder.
/// This descriptor creates no original, allocation, frame or protocol limit.
pub(crate) fn native_write_source_capacities(
    header_list_bytes: usize,
) -> Result<[usize; 5], bytes::native_funding::Error> {
    let hpack = header_list_bytes
        .checked_add(32)
        .ok_or(bytes::native_funding::Error::Capacity)?;
    let headers = hpack
        .checked_add(frame::HEADER_LEN)
        .ok_or(bytes::native_funding::Error::Capacity)?;
    Ok([
        CHAIN_THRESHOLD + frame::HEADER_LEN - 1,
        CHAIN_THRESHOLD_WITHOUT_VECTORED_IO + frame::HEADER_LEN - 1,
        headers,
        headers,
        17,
    ])
}

// TODO: Make generic
impl<T, B> FramedWrite<T, B> {
    pub(crate) fn set_native_current_read(
        &mut self,
        hook: Option<crate::native_read::NativeCurrentReadHook>,
    ) {
        self.native_read_hook = hook;
    }
}

impl<T, B> FramedWrite<T, B>
where
    T: AsyncWrite + Unpin,
    B: Buf,
{
    pub fn new(inner: T) -> FramedWrite<T, B> {
        let chain_threshold = if inner.is_write_vectored() {
            CHAIN_THRESHOLD
        } else {
            CHAIN_THRESHOLD_WITHOUT_VECTORED_IO
        };
        FramedWrite {
            inner,
            final_flush_done: false,
            native_current: None,
            native_read_hook: None,
            encoder: Encoder {
                hpack: hpack::Encoder::default(),
                buf: Cursor::new(BytesMut::with_capacity(DEFAULT_BUFFER_CAPACITY)),
                next: None,
                last_data_frame: None,
                max_frame_size: frame::DEFAULT_MAX_FRAME_SIZE,
                chain_threshold,
                min_buffer_capacity: chain_threshold + frame::HEADER_LEN,
                native_expected_scope: None,
            },
        }
    }

    pub(crate) fn register_native_current(&mut self, mut watch: crate::native_current::WriteWatch) {
        if self.native_current.is_none() {
            watch.arm();
            self.native_current = Some(watch);
        }
    }
    /// Flush normal buffered/partial frames before writing this one exact
    /// prepaid fixed frame. It never enters an unfunded BytesMut/HPACK buffer.
    pub(crate) fn poll_native_bootstrap(
        &mut self,
        cx: &mut Context,
        wake: &mut crate::native_bootstrap::BootstrapWake,
    ) -> Poll<io::Result<()>> {
        ready!(self.flush(cx))?;
        while !wake.remaining().is_empty() {
            let written = ready!(Pin::new(&mut self.inner).poll_write(cx, wake.remaining()))?;
            if written == 0 {
                return Poll::Ready(Err(io::Error::from(io::ErrorKind::WriteZero)));
            }
            wake.advance(written);
        }
        ready!(Pin::new(&mut self.inner).poll_flush(cx))?;
        Poll::Ready(Ok(()))
    }
    /// Returns `Ready` when `send` is able to accept a frame
    ///
    /// Calling this function may result in the current contents of the buffer
    /// to be flushed to `T`.
    pub fn poll_ready(&mut self, cx: &mut Context) -> Poll<io::Result<()>> {
        if !self.encoder.has_capacity() {
            // Try flushing
            ready!(self.flush(cx))?;

            if !self.encoder.has_capacity() {
                return Poll::Pending;
            }
        }

        Poll::Ready(Ok(()))
    }

    /// Buffer a frame.
    ///
    /// `poll_ready` must be called first to ensure that a frame may be
    /// accepted.
    pub fn buffer(&mut self, item: Frame<B>) -> Result<(), UserError> {
        self.buffer_scoped(item, None)
    }
    pub(crate) fn buffer_scoped(
        &mut self,
        item: Frame<B>,
        source_scope: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), UserError> {
        let native_headers = match (&item, self.native_current.as_ref()) {
            (Frame::Headers(headers), Some(watch)) => watch.accepts(headers.stream_id().into()),
            _ => false,
        };
        if let Frame::Headers(headers) = &item {
            let expected = if let Some(watch) = self
                .native_current
                .as_ref()
                .filter(|watch| watch.accepts(headers.stream_id().into()))
            {
                watch.physical_scope()
            } else if let Some(hook) = self.native_read_hook.as_ref() {
                hook.expected_header_write_scope(headers.stream_id().into())
                    .map_err(|_| Rejected)?
            } else {
                None
            };
            match (expected.as_ref(), headers.physical_scope().as_ref()) {
                (Some(expected), Some(actual)) if expected.is_same_scope(actual) => (),
                (None, None) => (),
                _ => return Err(Rejected),
            }
        }
        if let Frame::PushPromise(frame) = &item {
            // The private native-current RPC profile does not admit push.
            if frame.physical_scope().is_some() {
                return Err(Rejected);
            }
        }
        let data_scope = if let Frame::Data(data) = &item {
            let id = data.stream_id().into();
            // The source already holds Streams.Inner here. Borrow its exact
            // StreamOwner-derived Scope; never query/re-lock NativeOrigin.
            if let Some(scope) = source_scope {
                Some(scope.clone())
            } else if let Some(watch) = self
                .native_current
                .as_ref()
                .filter(|watch| watch.accepts(id))
            {
                watch.physical_scope()
            } else if let Some(hook) = self.native_read_hook.as_ref() {
                hook.expected_write_scope(id).map_err(|_| Rejected)?
            } else {
                None
            }
        } else {
            None
        };
        self.encoder.buffer(item, data_scope.as_ref())?;
        if native_headers {
            if let Some(watch) = self.native_current.as_mut() {
                watch.buffered();
            }
        }
        Ok(())
    }

    /// Flush buffered data to the wire
    pub fn flush(&mut self, cx: &mut Context) -> Poll<io::Result<()>> {
        let span = tracing::trace_span!("FramedWrite::flush");
        let _e = span.enter();

        loop {
            while !self.encoder.is_empty() {
                match self.encoder.next {
                    Some(Next::Data(ref mut frame)) => {
                        tracing::trace!(queued_data_frame = true);
                        let mut buf = (&mut self.encoder.buf).chain(frame.payload_mut());
                        ready!(poll_write_buf(Pin::new(&mut self.inner), cx, &mut buf))?
                    }
                    _ => {
                        tracing::trace!(queued_data_frame = false);
                        ready!(poll_write_buf(
                            Pin::new(&mut self.inner),
                            cx,
                            &mut self.encoder.buf
                        ))?
                    }
                };
            }

            if let Some(Next::NativePing(ref ping, ref mut position)) = self.encoder.next {
                // The old ordinary/current buffered frames have drained first.
                // This nine-byte prefix is structural; all eight opaque bytes
                // remain borrowed from the SAME current-paid PingCell. Only
                // the byte position persists across Pending in this controller.
                let header = [0, 0, 8, 6, u8::from(ping.is_ack()), 0, 0, 0, 0];
                while *position < 17 {
                    let remaining = if *position < 9 {
                        &header[*position..]
                    } else {
                        &ping.selector()[*position - 9..]
                    };
                    let written = ready!(Pin::new(&mut self.inner).poll_write(cx, remaining))?;
                    if written == 0 {
                        return Poll::Ready(Err(io::Error::from(io::ErrorKind::WriteZero)));
                    }
                    *position += written;
                }
                // Actual current Box remains alive until the complete frame is
                // accepted/flushed by the same writer. No separate ACK copy.
                ready!(Pin::new(&mut self.inner).poll_flush(cx))?;
                drop(self.encoder.next.take());
            }
            match self.encoder.unset_frame()? {
                ControlFlow::Continue => (),
                ControlFlow::Break => break,
            }
        }

        tracing::trace!("flushing buffer");
        // Flush the upstream
        ready!(Pin::new(&mut self.inner).poll_flush(cx))?;

        if self
            .native_current
            .as_ref()
            .map_or(false, |watch| watch.completed())
        {
            if let Some(watch) = self.native_current.take() {
                watch.written();
            }
        }
        Poll::Ready(Ok(()))
    }

    /// Close the codec
    pub fn shutdown(&mut self, cx: &mut Context) -> Poll<io::Result<()>> {
        if !self.final_flush_done {
            ready!(self.flush(cx))?;
            self.final_flush_done = true;
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[must_use]
enum ControlFlow {
    Continue,
    Break,
}

impl<B> Encoder<B>
where
    B: Buf,
{
    fn unset_frame(&mut self) -> io::Result<ControlFlow> {
        // Clear internal buffer
        self.buf.set_position(0);
        self.buf.get_mut().clear();

        // The data frame has been written, so unset it
        match self.next.take() {
            Some(Next::Data(frame)) => {
                self.last_data_frame = Some(frame);
                debug_assert!(self.is_empty());
                self.release_completed_native_write_backing();
                Ok(ControlFlow::Break)
            }
            Some(Next::NativePing(_, _)) => Err(io::Error::from(io::ErrorKind::InvalidData)),
            Some(Next::Continuation(frame)) => {
                // Buffer the continuation frame, then try to write again
                let scope = frame.physical_scope();
                match (self.native_expected_scope.as_ref(), scope.as_ref()) {
                    (Some(expected), Some(actual)) if expected.is_same_scope(actual) => (),
                    (None, None) => (),
                    _ => return Err(io::Error::from(io::ErrorKind::PermissionDenied)),
                }
                if let Some(scope) = scope.as_ref() {
                    let additional = frame
                        .native_write_payload_remaining()
                        .min(self.max_frame_size())
                        .checked_add(frame::HEADER_LEN)
                        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
                    self.prepare_native_write(scope, additional)
                        .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
                }
                let successor = Prepared::<frame::Continuation>::new(
                    scope.as_ref(),
                    bytes::native_funding::SourceOperation::H2EncoderContinuation,
                )
                .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
                let frame = frame.into_inner();
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    frame
                        .try_encode_native(&mut buf)
                        .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?
                } else {
                    frame.encode(&mut buf)
                };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(successor.construct(continuation)));
                } else {
                    self.native_expected_scope = None;
                }
                Ok(ControlFlow::Continue)
            }
            None => {
                self.release_completed_native_write_backing();
                Ok(ControlFlow::Break)
            }
        }
    }

    fn release_completed_native_write_backing(&mut self) {
        if self.buf.get_ref().is_native_funded() {
            // Every buffered byte was actually written before unset_frame.
            // Replace by allocation-free empty ordinary state. The actual old
            // backing/shell is physically freed before its own fee; this is not
            // whole stream/current retirement. A later ordinary write creates
            // its own ordinary backing, and later native writes prepay anew.
            let old = std::mem::replace(&mut self.buf, Cursor::new(BytesMut::new()));
            drop(old);
        }
    }

    fn prepare_native_write(
        &mut self,
        scope: &bytes::native_funding::ScopeRef,
        additional: usize,
    ) -> Result<(), bytes::native_funding::Error> {
        use bytes::native_funding::{IpcCharge, IpcSubshare};
        // An actually empty ordinary buffer owns no native value. Retire its
        // real old backing before the first native constructor; do not adopt
        // a peer-sized historical capacity just to emit a tiny native frame.
        if !self.buf.get_ref().is_native_funded() && self.buf.remaining() == 0 {
            let old = std::mem::replace(&mut self.buf, Cursor::new(BytesMut::new()));
            drop(old);
            let share = [IpcSubshare {
                layout_index: 0,
                bytes: additional,
            }];
            let native = BytesMut::try_with_native_capacity_request(
                additional,
                scope,
                IpcCharge::Subshares(&share),
            )?;
            self.buf = Cursor::new(native);
            return Ok(());
        }
        let buffer = self.buf.get_mut();
        // The writer was born ordinary at actual gRPC setup. The old funded-
        // only getter rejects BEFORE cold adoption, so quote the exact SAME
        // backing's prospective full layouts without pretending it is funded.
        // Actual uniqueness/original-scope checks stay in unsafe adoption below.
        let actual = buffer.native_adoption_requested_layouts()?;
        let old_ipc = [IpcSubshare {
            layout_index: 0,
            bytes: actual[0].layout.size(),
        }];
        // SAFETY: this exact private FramedWrite buffer was created ordinary,
        // before first native use. Once funded, Bytes checks same/independent
        // originals and full actual capacity; unknown alias ownership refuses.
        unsafe {
            buffer.try_adopt_native_request(scope, IpcCharge::Subshares(&old_ipc))?;
        }
        let desired = buffer
            .len()
            .checked_add(additional)
            .ok_or(bytes::native_funding::Error::Capacity)?;
        let new_ipc = [IpcSubshare {
            layout_index: 0,
            bytes: desired,
        }];
        buffer.try_reserve_native_request(additional, scope, IpcCharge::Subshares(&new_ipc))
    }

    fn buffer(
        &mut self,
        item: Frame<B>,
        data_scope: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), UserError> {
        // Ensure that we have enough capacity to accept the write.
        assert!(self.has_capacity());
        let span = tracing::trace_span!("FramedWrite::buffer", frame = ?item);
        let _e = span.enter();

        tracing::debug!(frame = ?item, "send");

        match item {
            Frame::Data(v) => {
                // A completed native frame physically freed its actual paid
                // backing. The next genuinely ordinary DATA re-enters the
                // existing ordinary writer policy BEFORE any header/payload
                // write. Otherwise its tiny automatic first growth can leave
                // capacity below min_buffer_capacity forever, with no wake.
                // Explicit native Some never reaches this ordinary allocator.
                if data_scope.is_none() && self.buf.get_ref().capacity() == 0 {
                    self.buf.get_mut().reserve(DEFAULT_BUFFER_CAPACITY);
                }
                let len = v.payload().remaining();
                if len > self.max_frame_size() {
                    return Err(PayloadTooBig);
                }
                let copied = if len >= self.chain_threshold {
                    self.chain_threshold
                        .saturating_sub(
                            self.buf
                                .remaining()
                                .checked_add(frame::HEADER_LEN)
                                .ok_or(Rejected)?,
                        )
                        .min(len)
                } else {
                    len
                };
                let additional = frame::HEADER_LEN.checked_add(copied).ok_or(Rejected)?;
                let prepared = Prepared::<frame::Data<B>>::new(
                    data_scope,
                    bytes::native_funding::SourceOperation::H2EncoderData,
                )
                .map_err(|_| Rejected)?;
                // Complete old/new byte backing and IPC prior to header or
                // payload copying. Current mapped DATA has its own real Box.
                if let Some(scope) = data_scope {
                    self.prepare_native_write(scope, additional)
                        .map_err(|_| Rejected)?;
                }
                let mut v = prepared.construct(v);
                // Ensure that the payload is not greater than the max frame.
                let len = v.payload().remaining();

                if len > self.max_frame_size() {
                    return Err(PayloadTooBig);
                }

                if len >= self.chain_threshold {
                    let head = v.head();

                    // Encode the frame head to the buffer
                    head.encode(len, self.buf.get_mut());

                    if self.buf.get_ref().remaining() < self.chain_threshold {
                        let extra_bytes = self.chain_threshold - self.buf.remaining();
                        self.buf.get_mut().put(v.payload_mut().take(extra_bytes));
                    }

                    // Save the data frame
                    self.next = Some(Next::Data(v));
                } else {
                    v.encode_chunk(self.buf.get_mut());

                    // The chunk has been fully encoded, so there is no need to
                    // keep it around
                    assert_eq!(v.payload().remaining(), 0, "chunk not fully encoded");

                    // Save off the last frame...
                    self.last_data_frame = Some(v);
                }
            }
            Frame::Headers(v) => {
                let scope = v.physical_scope();
                if let Some(scope) = scope.as_ref() {
                    let additional = v
                        .native_write_payload_capacity()
                        .map_err(|_| Rejected)?
                        .min(self.max_frame_size())
                        .checked_add(frame::HEADER_LEN)
                        .ok_or(Rejected)?;
                    self.prepare_native_write(scope, additional)
                        .map_err(|_| Rejected)?;
                }
                let successor = Prepared::<frame::Continuation>::new(
                    scope.as_ref(),
                    bytes::native_funding::SourceOperation::H2EncoderContinuation,
                )
                .map_err(|_| Rejected)?;
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    v.try_encode_native(&mut self.hpack, &mut buf)
                        .map_err(|_| Rejected)?
                } else {
                    v.encode(&mut self.hpack, &mut buf)
                };
                self.native_expected_scope = if continuation.is_some() { scope } else { None };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(successor.construct(continuation)));
                }
            }
            Frame::PushPromise(v) => {
                let scope = v.physical_scope();
                if let Some(scope) = scope.as_ref() {
                    let additional = v
                        .native_write_payload_capacity()
                        .map_err(|_| Rejected)?
                        .min(self.max_frame_size())
                        .checked_add(frame::HEADER_LEN)
                        .ok_or(Rejected)?;
                    self.prepare_native_write(scope, additional)
                        .map_err(|_| Rejected)?;
                }
                let successor = Prepared::<frame::Continuation>::new(
                    scope.as_ref(),
                    bytes::native_funding::SourceOperation::H2EncoderContinuation,
                )
                .map_err(|_| Rejected)?;
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    v.try_encode_native(&mut self.hpack, &mut buf)
                        .map_err(|_| Rejected)?
                } else {
                    v.encode(&mut self.hpack, &mut buf)
                };
                self.native_expected_scope = if continuation.is_some() { scope } else { None };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(successor.construct(continuation)));
                }
            }
            Frame::Settings(v) => {
                v.encode(self.buf.get_mut());
                tracing::trace!(rem = self.buf.remaining(), "encoded settings");
            }
            Frame::GoAway(v) => {
                v.encode(self.buf.get_mut());
                tracing::trace!(rem = self.buf.remaining(), "encoded go_away");
            }
            Frame::NativePing(v) => {
                self.next = Some(Next::NativePing(v, 0));
            }
            Frame::Ping(v) => {
                v.encode(self.buf.get_mut());
                tracing::trace!(rem = self.buf.remaining(), "encoded ping");
            }
            Frame::WindowUpdate(v) => {
                v.encode(self.buf.get_mut());
                tracing::trace!(rem = self.buf.remaining(), "encoded window_update");
            }

            Frame::Priority(_) => {
                /*
                v.encode(self.buf.get_mut());
                tracing::trace!("encoded priority; rem={:?}", self.buf.remaining());
                */
                unimplemented!();
            }
            Frame::Reset(v) => {
                v.encode(self.buf.get_mut());
                tracing::trace!(rem = self.buf.remaining(), "encoded reset");
            }
        }

        Ok(())
    }

    fn has_capacity(&self) -> bool {
        // An empty writer is ready for the next frame's own allocation.
        // A control frame after native backing retires can leave a small
        // ordinary buffer even after its bytes have been flushed.
        self.next.is_none()
            && (self.buf.get_ref().is_empty()
                || self.buf.get_ref().capacity() - self.buf.get_ref().len()
                    >= self.min_buffer_capacity)
    }

    fn is_empty(&self) -> bool {
        match self.next {
            Some(Next::Data(ref frame)) => !frame.payload().has_remaining(),
            _ => !self.buf.has_remaining(),
        }
    }
}

impl<B> Encoder<B> {
    fn max_frame_size(&self) -> usize {
        self.max_frame_size as usize
    }
}

impl<T, B> FramedWrite<T, B> {
    /// Returns the max frame size that can be sent
    pub fn max_frame_size(&self) -> usize {
        self.encoder.max_frame_size()
    }

    /// Set the peer's max frame size.
    pub fn set_max_frame_size(&mut self, val: usize) {
        assert!(val <= frame::MAX_MAX_FRAME_SIZE as usize);
        self.encoder.max_frame_size = val as FrameSize;
    }

    /// Set the peer's header table size.
    pub fn set_header_table_size(&mut self, val: usize) {
        self.encoder.hpack.update_max_size(val);
    }

    /// Retrieve the last data frame that has been sent
    pub fn take_last_data_frame(&mut self) -> Option<frame::Data<B>> {
        self.encoder.last_data_frame.take().map(Current::into_inner)
    }

    pub fn get_mut(&mut self) -> &mut T {
        &mut self.inner
    }
}

impl<T: AsyncRead + Unpin, B> AsyncRead for FramedWrite<T, B> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

// We never project the Pin to `B`.
impl<T: Unpin, B> Unpin for FramedWrite<T, B> {}

#[cfg(feature = "unstable")]
mod unstable {
    use super::*;

    impl<T, B> FramedWrite<T, B> {
        pub fn get_ref(&self) -> &T {
            &self.inner
        }
    }
}

#[cfg(test)]
mod native_bootstrap_tests {
    use super::*;
    use crate::native_bootstrap::{BootstrapOwner, BootstrapWake};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };
    // The published h2 source floor is Rust 1.63. std::future::poll_fn and
    // Waker::noop were stabilized later; do not silently raise that floor.
    struct PollFn<F>(F);
    impl<F, T> std::future::Future for PollFn<F>
    where
        F: FnMut(&mut Context<'_>) -> Poll<T> + Unpin,
    {
        type Output = T;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
            (self.0)(cx)
        }
    }
    fn poll_fn<F, T>(poll: F) -> PollFn<F>
    where
        F: FnMut(&mut Context<'_>) -> Poll<T> + Unpin,
    {
        PollFn(poll)
    }
    fn noop_waker() -> std::task::Waker {
        struct Noop;
        impl std::task::Wake for Noop {
            fn wake(self: Arc<Self>) {}
        }
        std::task::Waker::from(Arc::new(Noop))
    }
    #[derive(Debug)]
    struct Recording {
        bytes: Arc<Mutex<Vec<u8>>>,
        partial: usize,
        pending: bool,
    }
    impl AsyncWrite for Recording {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<io::Result<usize>> {
            if self.pending {
                self.pending = false;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            self.pending = true;
            let written = self.partial.min(bytes.len());
            self.bytes
                .lock()
                .unwrap()
                .extend_from_slice(&bytes[..written]);
            Poll::Ready(Ok(written))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }
    struct Owner {
        retired: Arc<AtomicBool>,
        bytes: Arc<Mutex<Vec<u8>>>,
    }
    // SAFETY: this fixture models only transient lifetime/framing. It is not
    // application funding or a Source/profile qualifier. Consuming unbox frees
    // its actual owner Box before the observed retirement side effect.
    unsafe impl BootstrapOwner for Owner {
        fn destroy(self: Box<Self>) {
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Owner>) -> Owner {
                *value
            }
            let Owner { retired, bytes } = unbox(self);
            assert!(bytes.lock().unwrap().ends_with(b"PRMPWAKE"));
            retired.store(true, Ordering::Release);
        }
    }
    #[tokio::test]
    async fn fixed_wake_flushes_existing_partial_frames_then_writes_once_without_codec_buffering() {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let retired = Arc::new(AtomicBool::new(false));
        let mut writer = FramedWrite::<_, bytes::Bytes>::new(Recording {
            bytes: bytes.clone(),
            partial: 3,
            pending: false,
        });
        writer.buffer(frame::Settings::default().into()).unwrap();
        // SAFETY: source-neutral fixture owner only, never a production payer.
        let mut wake = unsafe {
            BootstrapWake::from_prepaid_owner(Box::new(Owner {
                retired: retired.clone(),
                bytes: bytes.clone(),
            }))
        };
        poll_fn(|cx| writer.poll_native_bootstrap(cx, &mut wake))
            .await
            .unwrap();
        assert!(
            !retired.load(Ordering::Acquire),
            "successful write is not physical owner retirement"
        );
        let expected: [u8; 26] = [
            0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0, 0, 0, b'P', b'R', b'M', b'P', b'W',
            b'A', b'K', b'E',
        ];
        assert_eq!(&*bytes.lock().unwrap(), &expected);
        // A completed fixed wake never retransmits when polled again.
        poll_fn(|cx| writer.poll_native_bootstrap(cx, &mut wake))
            .await
            .unwrap();
        assert_eq!(&*bytes.lock().unwrap(), &expected);
        assert!(writer.encoder.buf.get_ref().is_empty());
        drop(wake);
        assert!(retired.load(Ordering::Acquire));
    }
    /// Normal frame flushing can itself yield before the native writer begins.
    /// Keeping the same `wake` through every poll is required, including after
    /// the last fixed byte while the actual downstream flush is still pending.
    #[test]
    fn pending_at_each_write_and_final_flush_preserves_exact_owner_and_wire_order() {
        struct DelayedFlush {
            inner: Recording,
            block_flush: bool,
        }
        impl AsyncWrite for DelayedFlush {
            fn poll_write(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                bytes: &[u8],
            ) -> Poll<io::Result<usize>> {
                Pin::new(&mut self.inner).poll_write(cx, bytes)
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                if self.block_flush && self.inner.bytes.lock().unwrap().len() == 26 {
                    Poll::Pending
                } else {
                    Poll::Ready(Ok(()))
                }
            }
            fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
        }
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let retired = Arc::new(AtomicBool::new(false));
        let mut writer = FramedWrite::<_, bytes::Bytes>::new(DelayedFlush {
            inner: Recording {
                bytes: bytes.clone(),
                partial: 2,
                pending: true,
            },
            block_flush: true,
        });
        writer.buffer(frame::Settings::default().into()).unwrap();
        // SAFETY: test fixture models transient ownership only.
        let mut wake = unsafe {
            BootstrapWake::from_prepaid_owner(Box::new(Owner {
                retired: retired.clone(),
                bytes: bytes.clone(),
            }))
        };
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        // First actual downstream write is Pending, with no byte accepted.
        assert!(writer
            .poll_native_bootstrap(&mut cx, &mut wake)
            .is_pending());
        assert!(bytes.lock().unwrap().is_empty());
        assert!(!retired.load(Ordering::Acquire));
        for _ in 0..40 {
            let result = writer.poll_native_bootstrap(&mut cx, &mut wake);
            assert!(result.is_pending(), "final flush is deliberately blocked");
            assert!(!retired.load(Ordering::Acquire));
            let accepted = bytes.lock().unwrap().len();
            if accepted == 26 {
                break;
            }
        }
        let expected = [
            0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0, 0, 0, b'P', b'R', b'M', b'P', b'W',
            b'A', b'K', b'E',
        ];
        assert_eq!(&*bytes.lock().unwrap(), &expected);
        assert!(!retired.load(Ordering::Acquire));
        // Completing downstream flush cannot retransmit any native bytes.
        writer.inner.block_flush = false;
        assert!(matches!(
            writer.poll_native_bootstrap(&mut cx, &mut wake),
            Poll::Ready(Ok(()))
        ));
        assert_eq!(&*bytes.lock().unwrap(), &expected);
        drop(wake);
        assert!(retired.load(Ordering::Acquire));
    }

    #[test]
    fn zero_write_refuses_without_advancing_or_retiring_transient_owner() {
        struct Zero;
        impl AsyncWrite for Zero {
            fn poll_write(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
                _: &[u8],
            ) -> Poll<io::Result<usize>> {
                Poll::Ready(Ok(0))
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
            fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
        }
        struct ZeroOwner(Arc<AtomicBool>);
        // SAFETY: fixture only. No production payment or backing qualification.
        unsafe impl BootstrapOwner for ZeroOwner {
            fn destroy(self: Box<Self>) {
                #[allow(clippy::boxed_local)]
                fn unbox(value: Box<ZeroOwner>) -> ZeroOwner {
                    *value
                }
                unbox(self).0.store(true, Ordering::Release);
            }
        }
        let retired = Arc::new(AtomicBool::new(false));
        let mut writer = FramedWrite::<_, bytes::Bytes>::new(Zero);
        // SAFETY: fixture only.
        let mut wake =
            unsafe { BootstrapWake::from_prepaid_owner(Box::new(ZeroOwner(retired.clone()))) };
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        let result = writer.poll_native_bootstrap(&mut cx, &mut wake);
        assert!(
            matches!(result, Poll::Ready(Err(ref error)) if error.kind() == io::ErrorKind::WriteZero)
        );
        assert_eq!(wake.remaining().len(), 17);
        assert!(!retired.load(Ordering::Acquire));
        drop(wake);
        assert!(retired.load(Ordering::Acquire));
    }
}

#[cfg(test)]
mod native_encoder_cell_tests {
    use super::*;
    use crate::proto::current_cell_probe as probe;
    use bytes::{
        native_funding::{
            AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge,
            IpcSubshare, RequestedLayout, ScopeRef,
        },
        Bytes,
    };
    use std::{
        alloc::Layout,
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        },
    };
    #[derive(Default)]
    struct Original {
        live: AtomicUsize,
        cell_live: AtomicUsize,
        cell_calls: AtomicUsize,
        refuse_cell: AtomicBool,
    }
    struct Paid {
        original: Arc<Original>,
        amount: usize,
        group: Option<usize>,
    }
    // SAFETY: actualsource component only. Exact ctor pointer/Layout/gen proof
    // and this true fee-owner Box free precede its original modeled credit.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Paid>) -> Paid {
                *value
            }
            let paid = unbox(self);
            if let Some(group) = paid.group {
                probe::released_optional(group);
                paid.original
                    .cell_live
                    .fetch_sub(paid.amount, Ordering::SeqCst);
            }
            paid.original.live.fetch_sub(paid.amount, Ordering::SeqCst);
        }
    }
    // SAFETY: This isolated fixture validates the pinned operation and exact family/IPC before debiting; consuming fee owners preserve bound actual Cell System-free checks.
    unsafe impl AllocationScope for Original {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(
            self: Arc<Self>,
            source: bytes::native_funding::SourceAllocationRequest<'_>,
        ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
            if !matches!(
                source.operation(),
                bytes::native_funding::SourceOperation::H2EncoderData
                    | bytes::native_funding::SourceOperation::H2EncoderContinuation
                    | bytes::native_funding::SourceOperation::H2PingPayload
            ) {
                return Err(bytes::native_funding::Error::InvalidRequest);
            }
            self.reserve_request(source.request())
        }

        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            request.total_ipc_bytes()?;
            let same = |layout: RequestedLayout| {
                request.actual.len() == 1
                    && request.actual[0].role == layout.role
                    && request.actual[0].layout == layout.layout
            };
            let cell = same(super::super::native_current_cell::requested::<
                frame::Data<Bytes>,
            >()) || same(super::super::native_current_cell::requested::<
                frame::Continuation,
            >());
            if cell {
                self.cell_calls.fetch_add(1, Ordering::SeqCst);
                if self.refuse_cell.load(Ordering::SeqCst) {
                    return Err(Error::Refused);
                }
                if request.total_ipc_bytes()? != 0 {
                    return Err(Error::InvalidRequest);
                }
            } else if crate::native_ping::matches(request.actual) {
                if request.total_ipc_bytes()? != 8 {
                    return Err(Error::InvalidRequest);
                }
            } else if !bytes::native_funding::matches_bytes_layouts(request.actual)
                && !http::native_funding::matches_header_map_layouts(request.actual)
            {
                return Err(Error::InvalidRequest);
            }
            let amount = request
                .actual
                .iter()
                .map(|part| part.layout.size())
                .sum::<usize>()
                + Layout::new::<Paid>().size();
            self.live.fetch_add(amount, Ordering::SeqCst);
            let group = if cell {
                self.cell_live.fetch_add(amount, Ordering::SeqCst);
                Some(probe::register())
            } else {
                None
            };
            Ok(
                // SAFETY: The fixture has already debited all checked layouts and the actual fee-owner Box. Its consuming owner verifies any bound Cell free before exact original credit.
                unsafe {
                Charge::from_prepaid_owner(Box::new(Paid {
                    original: self,
                    amount,
                    group,
                }))
            })
        }
    }
    #[derive(Debug)]
    struct Partial {
        sent: usize,
        stop: usize,
        allow: bool,
        prefix: [u8; 9],
    }
    impl Partial {
        fn new() -> Self {
            Self {
                sent: 0,
                stop: 13,
                allow: false,
                prefix: [0; 9],
            }
        }
    }
    impl AsyncWrite for Partial {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            value: &[u8],
        ) -> Poll<io::Result<usize>> {
            if !self.allow && self.sent >= self.stop {
                return Poll::Pending;
            }
            let amount = value.len().min(3);
            for byte in &value[..amount] {
                let offset = self.sent;
                if offset < 9 {
                    self.prefix[offset] = *byte;
                }
                self.sent += 1;
            }
            Poll::Ready(Ok(amount))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }
    fn scope(original: &Arc<Original>) -> ScopeRef {
        // SAFETY: The finite exact-operation/layout/IPC fixture preserves this same prepaid original through its Arc; this is no application source or replacement account.
        unsafe { ScopeRef::from_prepaid_scope(original.clone()) }
    }
    fn data(scope: &ScopeRef) -> frame::Data<Bytes> {
        let mut bytes = BytesMut::try_with_native_capacity_request(
            2048,
            scope,
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: 2048,
            }]),
        )
        .unwrap();
        bytes.extend_from_slice(&[0x5au8; 2048]);
        frame::Data::new(1.into(), bytes.freeze())
    }
    fn headers(scope: &ScopeRef) -> frame::Headers {
        let mut map = http::HeaderMap::try_with_native_capacity(1, 0, scope).unwrap();
        let value = http::HeaderValue::try_from_native_bytes_request(
            &[b'x'; 32768],
            scope,
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: 32768,
            }]),
        )
        .unwrap();
        map.try_insert_native(http::header::CONTENT_TYPE, value, scope)
            .unwrap();
        frame::Headers::trailers(1.into(), map)
            .try_attach_native_scope(scope)
            .unwrap()
    }
    #[test]
    fn actual_encoder_partial_data_next_to_last_retains_same_box_until_real_take() {
        probe::begin();
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let mut writer = FramedWrite::new(Partial::new());
        writer
            .encoder
            .buffer(Frame::Data(data(&scope)), Some(&scope))
            .unwrap();
        let pointer = match writer.encoder.next.as_ref().unwrap() {
            Next::Data(value) => value.allocation_pointer().unwrap(),
            _ => panic!("actual chained DATA"),
        };
        assert_eq!(probe::constructed(), 1);
        let live = original.cell_live.load(Ordering::SeqCst);
        assert!(live > 0);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(writer.flush(&mut cx).is_pending());
        assert_eq!(original.cell_live.load(Ordering::SeqCst), live);
        assert_eq!(
            match writer.encoder.next.as_ref().unwrap() {
                Next::Data(value) => value.allocation_pointer().unwrap(),
                _ => 0,
            },
            pointer
        );
        writer.inner.allow = true;
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
        assert_eq!(writer.inner.sent, 2057);
        assert_eq!(&writer.inner.prefix[..4], &[0, 8, 0, 0]);
        assert_eq!(
            writer
                .encoder
                .last_data_frame
                .as_ref()
                .unwrap()
                .allocation_pointer(),
            Some(pointer)
        );
        assert_eq!(
            original.cell_live.load(Ordering::SeqCst),
            live,
            "write Ready is NOT last DATA owner physical free"
        );
        let frame = writer.take_last_data_frame().unwrap();
        assert_eq!(original.cell_live.load(Ordering::SeqCst), 0);
        assert!(
            original.live.load(Ordering::SeqCst) > 0,
            "returned original Bytes child remains paid after outer Box release"
        );
        drop(frame);
        drop(writer);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn actual_encoder_partial_continuation_paid_before_ctor_and_cancel_outer_free() {
        probe::begin();
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let mut writer = FramedWrite::<_, Bytes>::new(Partial::new());
        writer
            .encoder
            .buffer(Frame::Headers(headers(&scope)), None)
            .unwrap();
        assert!(matches!(writer.encoder.next, Some(Next::Continuation(_))));
        assert_eq!(probe::constructed(), 1);
        assert!(original.cell_live.load(Ordering::SeqCst) > 0);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(writer.flush(&mut cx).is_pending());
        assert!(original.cell_live.load(Ordering::SeqCst) > 0);
        drop(writer);
        assert_eq!(original.cell_live.load(Ordering::SeqCst), 0);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn actual_encoder_quota_refuses_before_data_and_continuation_cell_constructors() {
        probe::begin();
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let data = data(&scope);
        let mut writer = FramedWrite::new(Partial::new());
        original.refuse_cell.store(true, Ordering::SeqCst);
        assert!(matches!(
            writer.encoder.buffer(Frame::Data(data), Some(&scope)),
            Err(Rejected)
        ));
        assert_eq!(probe::constructed(), 0);
        assert!(writer.encoder.next.is_none() && writer.encoder.last_data_frame.is_none());
        assert!(!writer.encoder.buf.get_ref().is_native_funded());
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        let headers = headers(&scope);
        assert!(matches!(
            writer.encoder.buffer(Frame::Headers(headers), None),
            Err(Rejected)
        ));
        assert_eq!(probe::constructed(), 0);
        assert!(writer.encoder.next.is_none());
        assert!(
            original.live.load(Ordering::SeqCst) > 0,
            "already adopted writer byte backing remains really owned after later unused-Ctor refusal"
        );
        drop(writer);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert_eq!(original.cell_live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn actual_native_ping_partial_write_retains_same_paid_cell_without_encoder_byte_copy() {
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let ping = crate::native_ping::NativePing::try_new(&[1; 8], false, &scope).unwrap();
        let live = original.live.load(Ordering::SeqCst);
        let mut writer = FramedWrite::<_, Bytes>::new(Partial::new());
        writer
            .encoder
            .buffer(Frame::NativePing(ping), None)
            .unwrap();
        assert!(!writer.encoder.buf.get_ref().is_native_funded());
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(writer.flush(&mut cx).is_pending());
        assert_eq!(original.live.load(Ordering::SeqCst), live);
        assert!(!writer.encoder.buf.get_ref().is_native_funded());
        writer.inner.allow = true;
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
        assert_eq!(writer.inner.sent, 17);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert!(writer.encoder.next.is_none());
        drop(writer);
    }
    #[test]
    fn actual_peer_max_frame_does_not_price_a_tiny_data_as_sixteen_megabytes() {
        probe::begin();
        for length in [0usize, 1, 255, 1023, 1024, 2048] {
            let original = Arc::new(Original::default());
            let scope = scope(&original);
            let mut payload = BytesMut::try_with_native_capacity_request(
                length,
                &scope,
                IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: length,
                }]),
            )
            .unwrap();
            payload.extend_from_slice(&vec![0x5a; length]);
            let mut writer = FramedWrite::new(Partial::new());
            writer.set_max_frame_size(frame::MAX_MAX_FRAME_SIZE as usize);
            writer
                .encoder
                .buffer(
                    Frame::Data(frame::Data::new(1.into(), payload.freeze())),
                    Some(&scope),
                )
                .unwrap();
            let copied = if length >= CHAIN_THRESHOLD_WITHOUT_VECTORED_IO {
                CHAIN_THRESHOLD_WITHOUT_VECTORED_IO - frame::HEADER_LEN
            } else {
                length
            };
            assert_eq!(
                writer.encoder.buf.get_ref().capacity(),
                frame::HEADER_LEN + copied
            );
            assert_eq!(writer.max_frame_size(), frame::MAX_MAX_FRAME_SIZE as usize);
            writer.inner.allow = true;
            let mut cx = Context::from_waker(std::task::Waker::noop());
            assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
            assert_eq!(writer.inner.sent, length + frame::HEADER_LEN);
            drop(writer.take_last_data_frame());
            drop(writer);
            assert_eq!(original.live.load(Ordering::SeqCst), 0);
        }
        probe::stop();
    }
    #[test]
    fn actual_headers_and_continuation_use_source_wire_extent_and_foreign_scope_refuses() {
        probe::begin();
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let mut writer = FramedWrite::<_, Bytes>::new(Partial::new());
        let native_headers = headers(&scope);
        let source_payload = native_headers.native_write_payload_capacity().unwrap();
        writer.set_max_frame_size(frame::MAX_MAX_FRAME_SIZE as usize);
        writer
            .encoder
            .buffer(Frame::Headers(native_headers), None)
            .unwrap();
        assert_eq!(
            writer.encoder.buf.get_ref().capacity(),
            source_payload + frame::HEADER_LEN
        );
        assert!(writer.encoder.next.is_none());
        drop(writer);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        let mut writer = FramedWrite::<_, Bytes>::new(Partial::new());
        writer
            .encoder
            .buffer(Frame::Headers(headers(&scope)), None)
            .unwrap();
        assert!(matches!(writer.encoder.next, Some(Next::Continuation(_))));
        let foreign = Arc::new(Original::default());
        writer.encoder.native_expected_scope =
            Some(super::native_encoder_cell_tests::scope(&foreign));
        writer.inner.allow = true;
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Err(_))));
        assert_eq!(foreign.live.load(Ordering::SeqCst), 0);
        drop(writer);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert_eq!(
            native_write_source_capacities(65536).unwrap(),
            [264, 1032, 65577, 65577, 17]
        );
        assert!(native_write_source_capacities(usize::MAX).is_err());
        probe::stop();
    }
    #[test]
    fn actual_native_empty_writer_reuse_is_ready_then_next_copy_uses_its_original() {
        probe::begin();
        let original = Arc::new(Original::default());
        let scope = scope(&original);
        let mut writer = FramedWrite::new(Partial::new());
        writer.inner.allow = true;
        writer
            .encoder
            .buffer(Frame::Data(data(&scope)), Some(&scope))
            .unwrap();
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
        assert_eq!(writer.encoder.buf.get_ref().capacity(), 0);
        let cells = probe::constructed();
        let live = original.live.load(Ordering::SeqCst);
        assert!(matches!(writer.poll_ready(&mut cx), Poll::Ready(Ok(()))));
        assert_eq!(
            probe::constructed(),
            cells,
            "readiness must allocate no replacement Cell"
        );
        assert_eq!(original.live.load(Ordering::SeqCst), live);
        drop(writer.take_last_data_frame().unwrap());
        assert_eq!(original.live.load(Ordering::SeqCst), 0);

        // The receiver must send both connection and stream updates before
        // a response larger than its initial window can finish.
        let before_updates = writer.inner.sent;
        writer
            .buffer(Frame::WindowUpdate(frame::WindowUpdate::new(
                0.into(),
                32_768,
            )))
            .unwrap();
        assert!(matches!(writer.poll_ready(&mut cx), Poll::Ready(Ok(()))));
        writer
            .buffer(Frame::WindowUpdate(frame::WindowUpdate::new(
                1.into(),
                32_768,
            )))
            .unwrap();
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
        assert_eq!(
            writer.inner.sent - before_updates,
            2 * (frame::HEADER_LEN + 4)
        );
        assert_eq!(original.live.load(Ordering::SeqCst), 0);

        writer
            .encoder
            .buffer(Frame::Data(data(&scope)), Some(&scope))
            .unwrap();
        assert_eq!(probe::constructed(), cells + 1);
        assert!(matches!(writer.flush(&mut cx), Poll::Ready(Ok(()))));
        drop(writer.take_last_data_frame().unwrap());
        drop(writer);
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
}
