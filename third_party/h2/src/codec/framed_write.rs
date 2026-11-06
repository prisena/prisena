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
    last_data_frame: Option<frame::Data<B>>,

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
    Data(frame::Data<B>),
    Continuation(frame::Continuation),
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

// TODO: Make generic
impl<T, B> FramedWrite<T, B> {
    pub(crate) fn set_native_current_read(&mut self, hook: Option<crate::native_read::NativeCurrentReadHook>) {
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
        let native_headers = match (&item, self.native_current.as_ref()) {
            (Frame::Headers(headers), Some(watch)) => watch.accepts(headers.stream_id().into()),
            _ => false,
        };
        if let Frame::Headers(headers) = &item {
            let expected = if let Some(watch) = self.native_current.as_ref()
                .filter(|watch| watch.accepts(headers.stream_id().into())) {
                watch.physical_scope()
            } else if let Some(hook) = self.native_read_hook.as_ref() {
                hook.expected_write_scope(headers.stream_id().into()).map_err(|_| Rejected)?
            } else { None };
            match (expected.as_ref(), headers.physical_scope().as_ref()) {
                (Some(expected), Some(actual)) if expected.is_same_scope(actual) => (),
                (None, None) => (),
                _ => return Err(Rejected),
            }
        }
        if let Frame::PushPromise(frame) = &item {
            // The private native-current RPC profile does not admit push.
            if frame.physical_scope().is_some() { return Err(Rejected); }
        }
        self.encoder.buffer(item)?;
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
            Some(Next::Continuation(frame)) => {
                // Buffer the continuation frame, then try to write again
                let scope = frame.physical_scope();
                match (self.native_expected_scope.as_ref(), scope.as_ref()) {
                    (Some(expected), Some(actual)) if expected.is_same_scope(actual) => (),
                    (None, None) => (),
                    _ => return Err(io::Error::from(io::ErrorKind::PermissionDenied)),
                }
                if let Some(scope) = scope.as_ref() {
                    self.prepare_native_write(scope)
                        .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
                }
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    frame.try_encode_native(&mut buf)
                        .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?
                } else { frame.encode(&mut buf) };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(continuation));
                } else { self.native_expected_scope = None; }
                Ok(ControlFlow::Continue)
            }
            None => {
                self.release_completed_native_write_backing();
                Ok(ControlFlow::Break)
            },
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

    fn prepare_native_write(&mut self, scope: &bytes::native_funding::ScopeRef) -> Result<(), bytes::native_funding::Error> {
        use bytes::native_funding::{IpcCharge, IpcSubshare};
        let additional = self.max_frame_size().checked_add(frame::HEADER_LEN)
            .ok_or(bytes::native_funding::Error::Capacity)?;
        let buffer = self.buf.get_mut();
        let actual = buffer.native_requested_layouts()?;
        let old_ipc = [IpcSubshare { layout_index: 0, bytes: actual[0].layout.size() }];
        // SAFETY: this exact private FramedWrite buffer was created ordinary,
        // before first native use. Once funded, Bytes checks same/independent
        // originals and full actual capacity; unknown alias ownership refuses.
        unsafe { buffer.try_adopt_native_request(scope, IpcCharge::Subshares(&old_ipc))?; }
        let desired = buffer.len().checked_add(additional)
            .ok_or(bytes::native_funding::Error::Capacity)?;
        let new_ipc = [IpcSubshare { layout_index: 0, bytes: desired }];
        buffer.try_reserve_native_request(additional, scope, IpcCharge::Subshares(&new_ipc))
    }

    fn buffer(&mut self, item: Frame<B>) -> Result<(), UserError> {
        // Ensure that we have enough capacity to accept the write.
        assert!(self.has_capacity());
        let span = tracing::trace_span!("FramedWrite::buffer", frame = ?item);
        let _e = span.enter();

        tracing::debug!(frame = ?item, "send");

        match item {
            Frame::Data(mut v) => {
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
                if let Some(scope) = scope.as_ref() { self.prepare_native_write(scope).map_err(|_| Rejected)?; }
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    v.try_encode_native(&mut self.hpack, &mut buf).map_err(|_| Rejected)?
                } else { v.encode(&mut self.hpack, &mut buf) };
                self.native_expected_scope = if continuation.is_some() { scope } else { None };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(continuation));
                }
            }
            Frame::PushPromise(v) => {
                let scope = v.physical_scope();
                if let Some(scope) = scope.as_ref() { self.prepare_native_write(scope).map_err(|_| Rejected)?; }
                let mut buf = limited_write_buf!(self);
                let continuation = if scope.is_some() {
                    v.try_encode_native(&mut self.hpack, &mut buf).map_err(|_| Rejected)?
                } else { v.encode(&mut self.hpack, &mut buf) };
                self.native_expected_scope = if continuation.is_some() { scope } else { None };
                if let Some(continuation) = continuation {
                    self.next = Some(Next::Continuation(continuation));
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
        self.next.is_none()
            && (self.buf.get_ref().capacity() - self.buf.get_ref().len()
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
        self.encoder.last_data_frame.take()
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
