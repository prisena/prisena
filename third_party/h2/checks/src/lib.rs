#![cfg(test)]
use std::{
    alloc::{GlobalAlloc, Layout, System},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
static WATCH: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicBool = AtomicBool::new(false);
struct Observed;
// SAFETY: every allocation/deallocation delegates unchanged to System. The
// observer is test-only and records only after the real System deallocator.
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if WATCH.load(Ordering::Acquire) == p as usize {
            FREED.store(true, Ordering::Release);
        }
    }
}
#[global_allocator]
static ALLOCATOR: Observed = Observed;
#[derive(Debug)]
struct Wire<T> {
    inner: T,
    sent: Arc<Mutex<Vec<u8>>>,
}
impl<T: AsyncRead + Unpin> AsyncRead for Wire<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, b)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for Wire<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        b: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        // Force real partial writes through the actual connection/FramedWrite.
        let b = &b[..b.len().min(3)];
        let result = Pin::new(&mut self.inner).poll_write(cx, b);
        if let Poll::Ready(Ok(n)) = result {
            self.sent.lock().unwrap().extend_from_slice(&b[..n]);
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
struct Owner {
    retired: Arc<AtomicBool>,
    sent: Arc<Mutex<Vec<u8>>>,
}
// SAFETY: fixture only, no real account/source/profile. Concrete consuming
// unbox frees the actual Box before observing the modeled retirement event.
unsafe impl h2::native_bootstrap::BootstrapOwner for Owner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<Owner>) -> Owner {
            *value
        }
        let Owner { retired, sent } = unbox(self);
        assert!(
            FREED.load(Ordering::Acquire),
            "actual transient owner Box must free before retirement"
        );
        assert_eq!(
            sent.lock()
                .unwrap()
                .windows(8)
                .filter(|w| *w == b"PRMPWAKE")
                .count(),
            1
        );
        retired.store(true, Ordering::Release);
    }
}
#[tokio::test]
async fn real_connection_same_writer_partial_io_and_actual_owner_free() {
    let (client, server) = tokio::io::duplex(16 * 1024);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let server_task = tokio::spawn(async move {
        let mut connection = h2::server::handshake::<_>(server).await.unwrap();
        while let Some(request) = connection.accept().await {
            let _ = request.unwrap();
        }
    });
    let (sender, connection) = h2::client::handshake::<_>(Wire {
        inner: client,
        sent: sent.clone(),
    })
    .await
    .unwrap();
    let retired = Arc::new(AtomicBool::new(false));
    let owner = Box::new(Owner {
        retired: retired.clone(),
        sent: sent.clone(),
    });
    WATCH.store((&*owner) as *const Owner as usize, Ordering::Release);
    FREED.store(false, Ordering::Release);
    // SAFETY: component fixture owner only, no production funding claim.
    let wake = unsafe { h2::native_bootstrap::BootstrapWake::from_prepaid_owner(owner) };
    sender.request_native_bootstrap(wake).unwrap();
    assert!(!retired.load(Ordering::Acquire));
    let client_task = tokio::spawn(connection);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !retired.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let bytes = sent.lock().unwrap().clone();
    assert!(bytes.starts_with(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"));
    assert_eq!(bytes[27], 4, "existing SETTINGS must precede native PING");
    let initial_extent =
        ((bytes[24] as usize) << 16) | ((bytes[25] as usize) << 8) | bytes[26] as usize;
    let ping_at = bytes
        .windows(17)
        .position(|w| {
            w == [
                0, 0, 8, 6, 0, 0, 0, 0, 0, b'P', b'R', b'M', b'P', b'W', b'A', b'K', b'E',
            ]
        })
        .unwrap();
    assert!(
        ping_at >= 24 + 9 + initial_extent,
        "fixed PING cannot interleave or precede old frame"
    );
    assert_eq!(
        bytes
            .windows(17)
            .filter(|w| *w
                == [
                    0, 0, 8, 6, 0, 0, 0, 0, 0, b'P', b'R', b'M', b'P', b'W', b'A', b'K', b'E'
                ])
            .count(),
        1
    );
    WATCH.store(0, Ordering::Release);
    drop(sender);
    client_task.abort();
    server_task.abort();
    let _ = client_task.await;
    let _ = server_task.await;
}

#[derive(Debug)]
struct CurrentWire<T> {
    inner: Wire<T>,
    blocked: Arc<AtomicBool>,
    partial: Arc<AtomicBool>,
    wake: Arc<Mutex<Option<std::task::Waker>>>,
}
fn partial_actual_headers(bytes: &[u8]) -> bool {
    let mut at = 24;
    while at + 9 <= bytes.len() {
        let extent =
            ((bytes[at] as usize) << 16) | ((bytes[at + 1] as usize) << 8) | bytes[at + 2] as usize;
        if at + 9 + extent > bytes.len() {
            return bytes[at + 3] == 1;
        }
        at += 9 + extent;
    }
    false
}
impl<T: AsyncRead + Unpin> AsyncRead for CurrentWire<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for CurrentWire<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.blocked.load(Ordering::Acquire)
            && partial_actual_headers(&self.inner.sent.lock().unwrap())
        {
            self.partial.store(true, Ordering::Release);
            *self.wake.lock().unwrap() = Some(cx.waker().clone());
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct CurrentOwner {
    epoch: u64,
    freed: Arc<AtomicBool>,
}
// SAFETY: isolated source/component fixture only, no production Host payment,
// profile or native qualification. The real Box is consumed before its flag.
unsafe impl h2::native_current::NativeCurrentStreamOwner for CurrentOwner {
    fn connection_epoch(&self) -> u64 {
        self.epoch
    }
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<CurrentOwner>) -> CurrentOwner {
            *value
        }
        unbox(self).freed.store(true, Ordering::Release);
    }
}
#[tokio::test]
async fn actual_current_reservation_does_not_emit_headers_until_consumed_and_real_writer_witness_precedes_response()
 {
    let (client, server) = tokio::io::duplex(16 * 1024);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let response_gate = Arc::new(tokio::sync::Notify::new());
    let gate = response_gate.clone();
    let responded = Arc::new(AtomicBool::new(false));
    let did_respond = responded.clone();
    let server_task = tokio::spawn(async move {
        let mut conn = h2::server::handshake(server).await.unwrap();
        if let Some(request) = conn.accept().await {
            let (_request, mut response) = request.unwrap();
            seen.fetch_add(1, Ordering::AcqRel);
            gate.notified().await;
            did_respond.store(true, Ordering::Release);
            response
                .send_response(http::Response::new(()), true)
                .unwrap();
        }
    });
    let blocked = Arc::new(AtomicBool::new(true));
    let partial = Arc::new(AtomicBool::new(false));
    let wake = Arc::new(Mutex::new(None));
    let (mut sender, connection) = h2::client::handshake(CurrentWire {
        inner: Wire {
            inner: client,
            sent: sent.clone(),
        },
        blocked: blocked.clone(),
        partial: partial.clone(),
        wake: wake.clone(),
    })
    .await
    .unwrap();
    let client_task = tokio::spawn(connection);
    let freed = Arc::new(AtomicBool::new(false));
    // SAFETY: component fixture only; no real profile/currency qualification.
    let request = unsafe {
        h2::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(CurrentOwner {
            epoch: 7,
            freed: freed.clone(),
        }))
    };
    let mut reservation = sender.reserve_native_current_stream(request).unwrap();
    assert_eq!(reservation.connection_epoch(), 7);
    assert_eq!(reservation.stream_id() % 2, 1);
    let witness = reservation.take_headers_dispatched().unwrap();
    assert!(reservation.take_headers_dispatched().is_none());
    tokio::task::yield_now().await;
    assert_eq!(
        requests.load(Ordering::Acquire),
        0,
        "reserve is not an HTTP request"
    );
    let mut witness = Box::pin(witness.wait());
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(
            std::future::Future::poll(witness.as_mut(), cx).is_pending()
        ))
        .await
    );
    let (response, _body) = sender
        .send_request_reserved(
            http::Request::builder()
                .uri("https://native.invalid/current")
                .body(())
                .unwrap(),
            true,
            reservation,
        )
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !partial.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(
            std::future::Future::poll(witness.as_mut(), cx).is_pending()
        ))
        .await,
        "partial actual HEADERS cannot complete witness"
    );
    assert!(!freed.load(Ordering::Acquire));
    blocked.store(false, Ordering::Release);
    if let Some(waker) = wake.lock().unwrap().take() {
        waker.wake();
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), witness)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !responded.load(Ordering::Acquire),
        "no server computation completion was used"
    );
    // Real HEADERS must be present as one complete frame before witness success.
    let bytes = sent.lock().unwrap().clone();
    let mut at = 24;
    let mut headers = 0;
    while at + 9 <= bytes.len() {
        let n =
            ((bytes[at] as usize) << 16) | ((bytes[at + 1] as usize) << 8) | bytes[at + 2] as usize;
        assert!(at + 9 + n <= bytes.len());
        if bytes[at + 3] == 1 {
            headers += 1;
        }
        at += 9 + n;
    }
    assert_eq!(headers, 1);
    response_gate.notify_one();
    let _ = response.await;
    drop(sender);
    client_task.abort();
    server_task.abort();
    let _ = client_task.await;
    let _ = server_task.await;
}

#[tokio::test]
async fn actual_reserved_origin_rejects_other_connection_even_when_epoch_and_stream_number_match() {
    async fn pair() -> (
        h2::client::SendRequest<bytes::Bytes>,
        tokio::task::JoinHandle<Result<(), h2::Error>>,
        tokio::task::JoinHandle<()>,
        Arc<AtomicUsize>,
    ) {
        let (client, server) = tokio::io::duplex(16 * 1024);
        let seen = Arc::new(AtomicUsize::new(0));
        let requests = seen.clone();
        let peer = tokio::spawn(async move {
            let mut connection = h2::server::handshake(server).await.unwrap();
            while let Some(request) = connection.accept().await {
                let _ = request.unwrap();
                requests.fetch_add(1, Ordering::AcqRel);
            }
        });
        let (sender, connection) = h2::client::handshake(client).await.unwrap();
        (sender, tokio::spawn(connection), peer, seen)
    }
    let (sender_a, task_a, peer_a, seen_a) = pair().await;
    let (mut sender_b, task_b, peer_b, seen_b) = pair().await;
    let freed_a = Arc::new(AtomicBool::new(false));
    let freed_b = Arc::new(AtomicBool::new(false));
    // SAFETY: isolated component fixture, never production payment/profile.
    let mut a = sender_a
        .reserve_native_current_stream(unsafe {
            h2::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(
                CurrentOwner {
                    epoch: 7,
                    freed: freed_a.clone(),
                },
            ))
        })
        .unwrap();
    // SAFETY: same source-neutral fixture policy.
    let b = sender_b
        .reserve_native_current_stream(unsafe {
            h2::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(
                CurrentOwner {
                    epoch: 7,
                    freed: freed_b.clone(),
                },
            ))
        })
        .unwrap();
    assert_eq!(a.stream_id(), b.stream_id());
    assert_eq!(a.connection_epoch(), b.connection_epoch());
    {
        let actual_a=sender_a.native_connection_origin();
        let clone_a=actual_a.clone();
        let actual_b=sender_b.native_connection_origin();
        assert!(actual_a.is_same_connection(&clone_a));
        assert!(!actual_a.is_same_connection(&actual_b),
            "actual independent Streams must differ even when real epoch and stream IDs above match");
    }

    let witness = a.take_headers_dispatched().unwrap();
    assert!(
        sender_b
            .send_request_reserved(
                http::Request::builder()
                    .uri("https://native.invalid/foreign")
                    .body(())
                    .unwrap(),
                true,
                a
            )
            .is_err()
    );
    assert!(witness.wait().await.is_err());
    drop(b);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !freed_a.load(Ordering::Acquire) || !freed_b.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(seen_a.load(Ordering::Acquire), 0);
    assert_eq!(seen_b.load(Ordering::Acquire), 0);
    drop(sender_a);
    drop(sender_b);
    task_a.abort();
    task_b.abort();
    peer_a.abort();
    peer_b.abort();
    let _ = task_a.await;
    let _ = task_b.await;
    let _ = peer_a.await;
    let _ = peer_b.await;
}


#[derive(Debug)]
struct BeforePayloadRead<T> { inner: T, delivered: Arc<AtomicUsize> }
impl<T: AsyncRead + Unpin> AsyncRead for BeforePayloadRead<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(result, Poll::Ready(Ok(()))) {
            let total = self.delivered.fetch_add(buf.filled().len() - before, Ordering::AcqRel)
                + buf.filled().len() - before;
            // Actual HTTP2 preface24 + emptySETTINGS9 + literalHEADERS9 only.
            assert!(total <= 42, "payload read occurred before actual raw9B native resolver refusal");
        }
        result
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for BeforePayloadRead<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, b: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx,b)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
struct RejectNativeHeader(Arc<AtomicUsize>);
// SAFETY: isolated source-negative fixture returns no scope/amount/authority.
// It proves raw9B refusal precedes payload IO and all HPACK/field allocation.
unsafe impl h2::native_read::NativeCurrentReadResolver for RejectNativeHeader {
    fn before_frame(&self, header: &[u8;9]) -> Result<Option<bytes::native_funding::ScopeRef>, h2::native_read::NativeCurrentReadError> {
        if header[3] == 1 {
            assert_eq!(&header[5..9], &3u32.to_be_bytes());
            self.0.fetch_add(1,Ordering::AcqRel);
            return Err(h2::native_read::NativeCurrentReadError);
        }
        Ok(None)
    }
}
#[tokio::test]
async fn actual_native_raw9_header_refuses_before_frame_payload_read_and_hpack() {
    use tokio::io::AsyncWriteExt;
    let (mut peer, io) = tokio::io::duplex(4096);
    let delivered=Arc::new(AtomicUsize::new(0));
    let rejected=Arc::new(AtomicUsize::new(0));
    let registry=Arc::new(RejectNativeHeader(rejected.clone()));
    let hook=unsafe { h2::native_read::NativeCurrentReadHook::from_existing_registry(registry) };
    let mut builder=h2::server::Builder::new();
    builder.native_current_read_hook(hook);
    peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    peer.write_all(&[0,0,0,4,0,0,0,0,0]).await.unwrap();
    // Header is present with payload already readable. An ordinary length-
    // delimited first read can copy payload before lookup; it must fail here.
    peer.write_all(&[0,0,5,1,4,0,0,0,3,0xff,0xff,0xff,0xff,0xff]).await.unwrap();
    let server=builder.handshake::<_,bytes::Bytes>(BeforePayloadRead {inner:io,delivered:delivered.clone()}).await;
    if let Ok(mut server)=server {
        assert!(matches!(server.accept().await,Some(Err(_)) | None));
    }
    assert_eq!(rejected.load(Ordering::Acquire),1);
    assert_eq!(delivered.load(Ordering::Acquire),42);
}
