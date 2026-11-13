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
static DIRECT_CELL_SIZE: AtomicUsize = AtomicUsize::new(0);
static DIRECT_CELL_ALIGN: AtomicUsize = AtomicUsize::new(0);
static DIRECT_CELL_POINTER: AtomicUsize = AtomicUsize::new(0);
static DIRECT_CELL_FREED: AtomicBool = AtomicBool::new(false);
struct Observed;
// SAFETY: every allocation/deallocation delegates unchanged to System. The
// observer is test-only and records only after the real System deallocator.
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(l) };
        if !pointer.is_null() && DIRECT_CELL_SIZE.load(Ordering::Acquire) == l.size()
            && DIRECT_CELL_ALIGN.load(Ordering::Acquire) == l.align() {
            let _ = DIRECT_CELL_POINTER.compare_exchange(0, pointer as usize, Ordering::AcqRel, Ordering::Acquire);
        }
        pointer
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if DIRECT_CELL_POINTER.load(Ordering::Acquire) == p as usize { DIRECT_CELL_FREED.store(true, Ordering::Release); }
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
    fn server_connection_origin(&self, _lane: h2::native_read::NativeServerLane,
        _origin: h2::native_connection_origin::NativeConnectionOrigin)
        -> Result<(), h2::native_read::NativeCurrentReadError> { Ok(()) }
    fn before_frame_on_server(&self, _lane: h2::native_read::NativeServerLane, header: &[u8;9])
        -> Result<Option<bytes::native_funding::ScopeRef>, h2::native_read::NativeCurrentReadError> {
        self.before_frame(header)
    }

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
    let hook=unsafe { h2::native_read::NativeCurrentReadHook::from_existing_control_registry(registry) };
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

struct ServerOrigins {
    actual: std::sync::Mutex<[Option<h2::native_connection_origin::NativeConnectionOrigin>; 2]>,
    frames: AtomicUsize,
}
// SAFETY: ordinary setup fixture only. This captures actual source identity but
// returns no current scope, source profile, budget, generation or native token.
unsafe impl h2::native_read::NativeCurrentReadResolver for ServerOrigins {
    fn server_connection_origin(&self, lane: h2::native_read::NativeServerLane,
        origin: h2::native_connection_origin::NativeConnectionOrigin)
        -> Result<(), h2::native_read::NativeCurrentReadError> {
        let index = match lane { h2::native_read::NativeServerLane::Control => 0,
            h2::native_read::NativeServerLane::Bulk => 1 };
        let mut actual = self.actual.lock().unwrap();
        if actual[index].is_some() { return Err(h2::native_read::NativeCurrentReadError); }
        actual[index] = Some(origin);
        Ok(())
    }
    fn before_frame(&self, _: &[u8;9]) -> Result<Option<bytes::native_funding::ScopeRef>, h2::native_read::NativeCurrentReadError> {
        Err(h2::native_read::NativeCurrentReadError)
    }
    fn before_frame_on_server(&self, lane: h2::native_read::NativeServerLane, _: &[u8;9])
        -> Result<Option<bytes::native_funding::ScopeRef>, h2::native_read::NativeCurrentReadError> {
        let index = match lane { h2::native_read::NativeServerLane::Control => 0,
            h2::native_read::NativeServerLane::Bulk => 1 };
        assert!(self.actual.lock().unwrap()[index].is_some(), "capture must precede actual first frame");
        self.frames.fetch_add(1, Ordering::AcqRel);
        Ok(None)
    }
}
#[tokio::test]
async fn actual_server_origins_follow_builder_io_not_concurrent_arrival_order() {
    use tokio::io::AsyncWriteExt;
    let registry = Arc::new(ServerOrigins { actual: std::sync::Mutex::new([None, None]), frames: AtomicUsize::new(0) });
    let (mut control_peer, control_io) = tokio::io::duplex(4096);
    let (mut bulk_peer, bulk_io) = tokio::io::duplex(4096);
    control_peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    bulk_peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    let mut control = h2::server::Builder::new();
    let mut bulk = h2::server::Builder::new();
    // SAFETY: these two actual builder IO values have their explicit ordinary
    // fixture lane custody; same existing Arc, no carrier allocation or money.
    control.native_current_read_hook(unsafe {
        h2::native_read::NativeCurrentReadHook::from_existing_control_registry(registry.clone())
    });
    // SAFETY: actual distinct Bulk builder IO; no first/last arrival inference.
    bulk.native_current_read_hook(unsafe {
        h2::native_read::NativeCurrentReadHook::from_existing_bulk_registry(registry.clone())
    });
    let (bulk_conn, control_conn) = tokio::join!(bulk.handshake::<_,bytes::Bytes>(bulk_io), control.handshake::<_,bytes::Bytes>(control_io));
    let bulk_conn = bulk_conn.unwrap(); let control_conn = control_conn.unwrap();
    {
        let actual = registry.actual.lock().unwrap();
        assert!(actual[0].as_ref().unwrap().is_same_connection(&control_conn.native_connection_origin()));
        assert!(actual[1].as_ref().unwrap().is_same_connection(&bulk_conn.native_connection_origin()));
        assert!(!actual[0].as_ref().unwrap().is_same_connection(actual[1].as_ref().unwrap()));
    }
    assert_eq!(registry.frames.load(Ordering::Acquire), 0, "actual first frame cannot precede capture");
    // A second real Control connection cannot replace an already sealed slot,
    // even with the same explicit lane and no stream/epoch numeric difference.
    let (mut duplicate_peer, duplicate_io) = tokio::io::duplex(4096);
    duplicate_peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    assert!(control.handshake::<_,bytes::Bytes>(duplicate_io).await.is_err());
    assert!(registry.actual.lock().unwrap()[0].as_ref().unwrap().is_same_connection(&control_conn.native_connection_origin()));
}
#[tokio::test]
async fn actual_server_generic_unbound_hook_refuses_before_first_frame_read() {
    use tokio::io::AsyncWriteExt;
    let registry = Arc::new(ServerOrigins { actual: std::sync::Mutex::new([None, None]), frames: AtomicUsize::new(0) });
    let delivered = Arc::new(AtomicUsize::new(0));
    let (mut peer, io) = tokio::io::duplex(4096);
    peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    peer.write_all(&[0,0,0,4,0,0,0,0,0]).await.unwrap();
    let mut builder = h2::server::Builder::new();
    // SAFETY: negative ordinary component fixture. The generic existing Arc
    // wrapper intentionally proves NO actual server lane; handshake must refuse.
    builder.native_current_read_hook(unsafe {
        h2::native_read::NativeCurrentReadHook::from_existing_registry(registry.clone())
    });
    let result = builder.handshake::<_,bytes::Bytes>(BeforePayloadRead { inner: io, delivered: delivered.clone() }).await;
    assert!(result.is_err());
    assert_eq!(delivered.load(Ordering::Acquire), 24, "only literal preface may be read before lane/source bind");
    assert_eq!(registry.frames.load(Ordering::Acquire), 0);
    assert!(registry.actual.lock().unwrap().iter().all(Option::is_none));
}


#[derive(Default)]
struct DirectWakeScope { live: AtomicUsize }
struct DirectWakeFee(Arc<DirectWakeScope>, usize);
// SAFETY: finite isolated source-current fixture only; actual System Cell
// deallocation is required before this original debit can return.
unsafe impl bytes::native_funding::AllocationOwner for DirectWakeFee {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(value: Box<DirectWakeFee>) -> DirectWakeFee { *value }
        let paid = unbox(self);
        assert!(DIRECT_CELL_FREED.load(Ordering::Acquire), "actual Cell Box free before same original17IPC/current credit");
        paid.0.live.fetch_sub(paid.1, Ordering::AcqRel);
    }
}
// SAFETY: source-component-only exact Cell request plus its real scope links;
// no application account/base/profile/native funding qualification is exposed.
// The SAME Host scope pays Wake17, ACK partial Stage8 AND the final actual
// NativePing Payload8 constructed before finish_native_ping_ack. All three
// are distinct pinned operations; omitting Payload makes the old free oracle
// correctly fail while the original Wake is still retained, not freed.
unsafe impl bytes::native_funding::AllocationScope for DirectWakeScope {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(self:Arc<Self>,source:bytes::native_funding::SourceAllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
            if !matches!(source.operation(),bytes::native_funding::SourceOperation::H2PingWake|bytes::native_funding::SourceOperation::H2PingAckStage|bytes::native_funding::SourceOperation::H2PingPayload){return Err(bytes::native_funding::Error::InvalidRequest);}
            self.reserve_request(source.request())
        }

    fn reserve(&self, _: &[bytes::native_funding::RequestedLayout]) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> { Err(bytes::native_funding::Error::ScopeMismatch) }
    fn reserve_request(self: Arc<Self>, request: bytes::native_funding::AllocationRequest<'_>) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        let ipc=h2::native_connection_origin::NativeConnectionOrigin::native_ping_ipc_bytes(request.actual).ok_or(bytes::native_funding::Error::InvalidRequest)?;
        if request.total_ipc_bytes()?!=ipc{return Err(bytes::native_funding::Error::InvalidRequest);}
        let amount = request.actual[0].layout.size(); self.live.fetch_add(amount, Ordering::AcqRel);
        // SAFETY: actual same fixture debit committed before complete Cell Box.
        Ok(unsafe { bytes::native_funding::Charge::from_prepaid_owner(Box::new(DirectWakeFee(self, amount))) })
    }
}
struct DirectWakeOwner { ended: Arc<AtomicBool>, observed: bool }
// SAFETY: finite source fixture; actual transient Box is consumed before any
// modeled completion. This does not qualify a native original/account/profile.
unsafe impl h2::native_bootstrap::BootstrapOwner for DirectWakeOwner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(value: Box<DirectWakeOwner>) -> DirectWakeOwner { *value }
        let owner = unbox(self);
        if owner.observed { assert!(FREED.load(Ordering::Acquire), "actual transient owner Box free first"); }
        owner.ended.store(true, Ordering::Release);
    }
}
fn direct_wake(scope: Option<&bytes::native_funding::ScopeRef>, ended: &Arc<AtomicBool>, observed: bool) -> h2::native_bootstrap::BootstrapWake {
    let owner = Box::new(DirectWakeOwner { ended: ended.clone(), observed });
    if observed { WATCH.store(&*owner as *const DirectWakeOwner as usize, Ordering::Release); FREED.store(false, Ordering::Release); }
    // SAFETY: fixture supplied this same real original transient owner only;
    // selected bytes are just source input, never currency or native authority.
    let wake = match unsafe { h2::native_bootstrap::BootstrapWake::from_prepaid_selector_owner(owner, [1,2,3,4,5,6,7,8]) } {
        Ok(wake) => wake, Err(_) => panic!("nonzero component selector"),
    };
    match scope { Some(scope) => wake.attach_physical_scope(scope.clone()), None => wake }
}
#[tokio::test]
async fn actual_opaque_origin_direct_wake_same_single_writer_refuses_foreign_unbound_duplicate_and_frees_full_owner() {
    let (client, peer) = tokio::io::duplex(16384);
    let allow_ack=Arc::new(AtomicBool::new(false));let server_gate=allow_ack.clone();
    let server = tokio::spawn(async move { let mut server = h2::server::handshake::<_>(peer).await.unwrap(); while !server_gate.load(Ordering::Acquire){tokio::task::yield_now().await;} while let Some(request) = server.accept().await { let _ = request; } });
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (sender, connection) = h2::client::handshake::<_>(Wire { inner: client, sent: sent.clone() }).await.unwrap();
    let origin = sender.native_connection_origin();
    let (other_client, other_peer) = tokio::io::duplex(16384);
    let other_server = tokio::spawn(async move { let mut server = h2::server::handshake::<_>(other_peer).await.unwrap(); while let Some(request) = server.accept().await { let _ = request; } });
    let (other_sender, other_connection) = h2::client::handshake::<_>(other_client).await.unwrap();
    let foreign = other_sender.native_connection_origin();
    let state = Arc::new(DirectWakeScope::default());
    // SAFETY: isolated actual-source layout/IO fixture, not application credit.
    let scope = unsafe { bytes::native_funding::ScopeRef::from_prepaid_scope(state.clone()) };
    let zero = Arc::new(AtomicBool::new(false));
    // SAFETY: component original only; rejected zero must return SAME owner.
    let zero_owner = unsafe { h2::native_bootstrap::BootstrapWake::from_prepaid_selector_owner(Box::new(DirectWakeOwner { ended: zero.clone(), observed: false }), [0;8]) }.unwrap_err();
    assert!(!zero.load(Ordering::Acquire)); zero_owner.destroy(); assert!(zero.load(Ordering::Acquire));
    let mismatched = Arc::new(AtomicBool::new(false));
    // SAFETY: distinct finite component scope, never a new application current.
    let other_scope = unsafe { bytes::native_funding::ScopeRef::from_prepaid_scope(Arc::new(DirectWakeScope::default())) };
    let refused = origin.request_bootstrap_wake(&origin, direct_wake(Some(&scope), &mismatched, false).attach_physical_scope(other_scope)).unwrap_err();
    drop(refused); assert!(mismatched.load(Ordering::Acquire));
    let unbound = Arc::new(AtomicBool::new(false));
    let refused = origin.request_bootstrap_wake(&origin, direct_wake(None, &unbound, false)).unwrap_err();
    assert!(!unbound.load(Ordering::Acquire)); drop(refused); assert!(unbound.load(Ordering::Acquire));
    let wrong = Arc::new(AtomicBool::new(false));
    let refused = origin.request_bootstrap_wake(&foreign, direct_wake(Some(&scope), &wrong, false)).unwrap_err();
    assert!(!wrong.load(Ordering::Acquire)); drop(refused); assert!(wrong.load(Ordering::Acquire));
    let layout = h2::native_bootstrap::requested_cell_layouts()[0].layout;
    DIRECT_CELL_SIZE.store(layout.size(), Ordering::Release); DIRECT_CELL_ALIGN.store(layout.align(), Ordering::Release);
    DIRECT_CELL_POINTER.store(0, Ordering::Release); DIRECT_CELL_FREED.store(false, Ordering::Release);
    let ended = Arc::new(AtomicBool::new(false));
    origin.request_bootstrap_wake(&origin, direct_wake(Some(&scope), &ended, true)).unwrap();
    assert!(state.live.load(Ordering::Acquire)>0); assert!(!ended.load(Ordering::Acquire));
    let duplicate = Arc::new(AtomicBool::new(false));
    let refused = origin.request_bootstrap_wake(&origin, direct_wake(Some(&scope), &duplicate, false)).unwrap_err();
    drop(refused); assert!(duplicate.load(Ordering::Acquire));
    let task = tokio::spawn(connection);
    let other_task = tokio::spawn(other_connection);
    tokio::time::timeout(std::time::Duration::from_secs(3),async{while !sent.lock().unwrap().windows(8).any(|bytes|bytes==[1,2,3,4,5,6,7,8]){tokio::task::yield_now().await;}}).await.unwrap();
    assert!(!ended.load(Ordering::Acquire),"actual write completion is NOT ACK completion");
    assert!(origin.bootstrap_wake_is_pending(&origin).unwrap(),"same single slot retains actual original until ACK");
    assert!(!DIRECT_CELL_FREED.load(Ordering::Acquire));
    allow_ack.store(true,Ordering::Release);
    tokio::time::timeout(std::time::Duration::from_secs(3), async { while !ended.load(Ordering::Acquire)||state.live.load(Ordering::Acquire)!=0 { tokio::task::yield_now().await; } }).await.unwrap();
    assert!(!origin.bootstrap_wake_is_pending(&origin).unwrap());
    assert!(DIRECT_CELL_FREED.load(Ordering::Acquire)); assert_eq!(state.live.load(Ordering::Acquire),0);
    assert_eq!(sent.lock().unwrap().windows(8).filter(|bytes| *bytes == [1,2,3,4,5,6,7,8]).count(),1,"SAME existing writer emits selected payload once");
    DIRECT_CELL_SIZE.store(0, Ordering::Release); WATCH.store(0, Ordering::Release);
    drop(origin); drop(foreign); drop(sender); drop(other_sender);
    task.abort(); other_task.abort(); server.abort(); other_server.abort();
    let _=task.await; let _=other_task.await; let _=server.await; let _=other_server.await;
}


// The following are exact source/IO fixtures only. Their finite banks and
// explicit synthetic descriptor sponsor are never application currency,
// complete Source, full-profile or native acceptance evidence.
#[derive(Default)]
struct PingWireBank{live:AtomicUsize,calls:AtomicUsize}
struct PingWireFee(Arc<PingWireBank>,usize);
unsafe impl bytes::native_funding::AllocationOwner for PingWireFee{
    fn destroy(self:Box<Self>){
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(owner:Box<PingWireFee>)->PingWireFee{*owner}
        let fee=unbox(self);fee.0.live.fetch_sub(fee.1,Ordering::AcqRel);
    }
}
// This source fixture is used at BOTH Host and Worker ends: actual Host
// Wake17, Worker SAME payload/ACK8, and Host ACK Stage8/final Payload8.
unsafe impl bytes::native_funding::AllocationScope for PingWireBank{
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(self:Arc<Self>,source:bytes::native_funding::SourceAllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
            if !matches!(source.operation(),bytes::native_funding::SourceOperation::H2PingPayload|bytes::native_funding::SourceOperation::H2PingAckStage|bytes::native_funding::SourceOperation::H2PingWake){return Err(bytes::native_funding::Error::InvalidRequest);}
            self.reserve_request(source.request())
        }

    fn reserve(&self,_:&[bytes::native_funding::RequestedLayout])->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{Err(bytes::native_funding::Error::ScopeMismatch)}
    fn reserve_request(self:Arc<Self>,request:bytes::native_funding::AllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
        let ipc=h2::native_connection_origin::NativeConnectionOrigin::native_ping_ipc_bytes(request.actual).ok_or(bytes::native_funding::Error::InvalidRequest)?;
        if request.total_ipc_bytes()?!=ipc{return Err(bytes::native_funding::Error::InvalidRequest);}
        self.calls.fetch_add(1,Ordering::AcqRel);let size=request.actual[0].layout.size();self.live.fetch_add(size,Ordering::AcqRel);
        // SAFETY: finite exact source obligation committed before its constructor.
        Ok(unsafe{bytes::native_funding::Charge::from_prepaid_owner(Box::new(PingWireFee(self,size)))})
    }
}
struct FragmentRead<T>{inner:T,pending:bool,reads:Arc<AtomicUsize>}
impl<T:AsyncRead+Unpin> AsyncRead for FragmentRead<T>{
    fn poll_read(mut self:Pin<&mut Self>,cx:&mut Context<'_>,out:&mut ReadBuf<'_>)->Poll<std::io::Result<()>>{
        if self.pending{self.pending=false;cx.waker().wake_by_ref();return Poll::Pending;}
        self.pending=true;let limit=out.remaining().min(3);
        let mut part=ReadBuf::new(out.initialize_unfilled_to(limit));
        let result=Pin::new(&mut self.inner).poll_read(cx,&mut part);let n=part.filled().len();out.advance(n);
        if n>0{self.reads.fetch_add(1,Ordering::AcqRel);}result
    }
}
impl<T:AsyncWrite+Unpin> AsyncWrite for FragmentRead<T>{
    fn poll_write(mut self:Pin<&mut Self>,cx:&mut Context<'_>,buf:&[u8])->Poll<std::io::Result<usize>>{Pin::new(&mut self.inner).poll_write(cx,&buf[..buf.len().min(3)])}
    fn poll_flush(mut self:Pin<&mut Self>,cx:&mut Context<'_>)->Poll<std::io::Result<()>>{Pin::new(&mut self.inner).poll_flush(cx)}
    fn poll_shutdown(mut self:Pin<&mut Self>,cx:&mut Context<'_>)->Poll<std::io::Result<()>>{Pin::new(&mut self.inner).poll_shutdown(cx)}
}
struct PingWireResolver{
    origin:Mutex<Option<h2::native_connection_origin::NativeConnectionOrigin>>,
    scope:bytes::native_funding::ScopeRef,
    mode:u8,
    adoptions:AtomicUsize,
    pings:AtomicUsize,
}
// SAFETY: isolated source fixture joins the actual captured h2 origin to the
// ordinary-born source stage, exact full Layout and one explicit synthetic
// prior descriptor. It grants no actual Worker account/credit/source profile.
unsafe impl h2::native_read::NativeCurrentReadResolver for PingWireResolver{
    fn server_connection_origin(&self,lane:h2::native_read::NativeServerLane,origin:h2::native_connection_origin::NativeConnectionOrigin)->Result<(),h2::native_read::NativeCurrentReadError>{
        if lane!=h2::native_read::NativeServerLane::Control{return Err(h2::native_read::NativeCurrentReadError);}
        let mut actual=self.origin.lock().unwrap();if actual.is_some(){return Err(h2::native_read::NativeCurrentReadError);}*actual=Some(origin);Ok(())
    }
    fn before_frame(&self,_:&[u8;9])->Result<Option<bytes::native_funding::ScopeRef>,h2::native_read::NativeCurrentReadError>{Ok(None)}
    fn before_frame_on_server(&self,_:h2::native_read::NativeServerLane,_:&[u8;9])->Result<Option<bytes::native_funding::ScopeRef>,h2::native_read::NativeCurrentReadError>{Ok(None)}
    fn adopt_ping_staging_on_server(&self,_:h2::native_read::NativeServerLane,proof:&h2::native_read::NativePingOrdinaryStageProof)->Result<Option<h2::native_read::NativePingStagePriorCustody>,h2::native_read::NativeCurrentReadError>{
        if !proof.is_same_connection(self.origin.lock().unwrap().as_ref().ok_or(h2::native_read::NativeCurrentReadError)?)||proof.requested_layout()!=h2::native_read::NativePingEpochStage::requested_layout(){return Err(h2::native_read::NativeCurrentReadError);}
        if self.adoptions.fetch_add(1,Ordering::AcqRel)!=0{return Err(h2::native_read::NativeCurrentReadError);}
        // SAFETY: explicit isolated source-only prior sponsor above; this test
        // does not claim an application Host original or native qualification.
        unsafe{h2::native_read::NativePingStagePriorCustody::from_source_checked_original(proof,[7;32],1)}.map(Some)
    }
    fn before_ping_on_server(&self,_:h2::native_read::NativeServerLane,selector:&[u8;8],ack:bool)->Result<h2::native_read::NativePingReadScope,h2::native_read::NativeCurrentReadError>{
        self.pings.fetch_add(1,Ordering::AcqRel);
        if ack||selector!=&[1,2,3,4,5,6,7,8]||self.mode==2{return Err(h2::native_read::NativeCurrentReadError);}
        if self.mode==1{return Ok(h2::native_read::NativePingReadScope::Discard{selector:*selector});}
        Ok(h2::native_read::NativePingReadScope::Bound{selector:*selector,scope:self.scope.clone()})
    }
}
async fn actual_fragmented_native_ping_case(mode:u8){
    let host=Arc::new(PingWireBank::default());let worker=Arc::new(PingWireBank::default());
    // SAFETY: finite fixture exact source banks, not actual application grants.
    let host_scope=unsafe{bytes::native_funding::ScopeRef::from_prepaid_scope(host.clone())};
    let worker_scope=unsafe{bytes::native_funding::ScopeRef::from_prepaid_scope(worker.clone())};
    let registry=Arc::new(PingWireResolver{origin:Mutex::new(None),scope:worker_scope,mode,adoptions:AtomicUsize::new(0),pings:AtomicUsize::new(0)});
    let client_reads=Arc::new(AtomicUsize::new(0));let server_reads=Arc::new(AtomicUsize::new(0));let server_sent=Arc::new(Mutex::new(Vec::new()));
    let (client,peer)=tokio::io::duplex(128);let mut builder=h2::server::Builder::new();
    // SAFETY: same existing fixture registry, actual literal Control builder.
    builder.native_current_read_hook(unsafe{h2::native_read::NativeCurrentReadHook::from_existing_control_registry(registry.clone())});
    let server_io=FragmentRead{inner:Wire{inner:peer,sent:server_sent.clone()},pending:false,reads:server_reads.clone()};
    let server=tokio::spawn(async move{let mut connection=builder.handshake::<_,bytes::Bytes>(server_io).await.unwrap();while let Some(request)=connection.accept().await{if request.is_err(){break;}}});
    let client_io=FragmentRead{inner:client,pending:false,reads:client_reads.clone()};
    let (sender,connection)=h2::client::handshake::<_>(client_io).await.unwrap();let origin=sender.native_connection_origin();
    let ended=Arc::new(AtomicBool::new(false));origin.request_bootstrap_wake(&origin,direct_wake(Some(&host_scope),&ended,false)).unwrap();
    let task=tokio::spawn(connection);
    tokio::time::timeout(std::time::Duration::from_secs(3),async{while registry.pings.load(Ordering::Acquire)==0{tokio::task::yield_now().await;}}).await.unwrap();
    assert_eq!(registry.adoptions.load(Ordering::Acquire),1,"one actual ordinary-born epoch stage adopted once across partial reads");
    if mode==0{
        tokio::time::timeout(std::time::Duration::from_secs(3),async{while !ended.load(Ordering::Acquire)||host.live.load(Ordering::Acquire)!=0||worker.live.load(Ordering::Acquire)!=0{tokio::task::yield_now().await;}}).await.unwrap();
        assert_eq!(worker.calls.load(Ordering::Acquire),1,"ACK is SAME NativePing Box and fee, no second payload constructor");
        assert_eq!(host.calls.load(Ordering::Acquire),3,"Wake17, actual temporary ACKStage8, actual received Ping8 all paid independently");
        assert!(!origin.bootstrap_wake_is_pending(&origin).unwrap());
        assert!(client_reads.load(Ordering::Acquire)>=3);assert!(server_reads.load(Ordering::Acquire)>=3);
        assert_eq!(server_sent.lock().unwrap().windows(17).filter(|bytes|*bytes==[0,0,8,6,1,0,0,0,0,1,2,3,4,5,6,7,8]).count(),1);
    }else{
        assert_eq!(worker.calls.load(Ordering::Acquire),0,"known ended/unknown never constructs a current PingBox or ACK");
        assert!(!server_sent.lock().unwrap().windows(8).any(|bytes|bytes==[1,2,3,4,5,6,7,8]),"discard/error sends no opaque ACK");
        if mode==1{assert!(origin.bootstrap_wake_is_pending(&origin).unwrap());assert!(!ended.load(Ordering::Acquire));}
    }
    drop(origin);drop(sender);task.abort();server.abort();let _=task.await;let _=server.await;
}
#[tokio::test]
async fn actual_fragmented_native_ping_same_stage_and_same_box_ack_whole_wire(){actual_fragmented_native_ping_case(0).await;}
#[tokio::test]
async fn actual_fragmented_native_ping_known_ended_discards_without_ack_or_current_constructor(){actual_fragmented_native_ping_case(1).await;}
#[tokio::test]
async fn actual_fragmented_native_ping_unknown_refuses_without_ack_or_current_constructor(){actual_fragmented_native_ping_case(2).await;}

#[tokio::test]
async fn actual_pending_continuation_rejects_ping_at_raw_header_before_opaque8_read(){
    use tokio::io::AsyncWriteExt;
    let (mut peer,io)=tokio::io::duplex(4096);let delivered=Arc::new(AtomicUsize::new(0));
    peer.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n").await.unwrap();
    // A header block without END_HEADERS retains the actual Partial owner.
    peer.write_all(&[0,0,0,1,0,0,0,0,1]).await.unwrap();
    peer.write_all(&[0,0,8,6,0,0,0,0,0,1,2,3,4,5,6,7,8]).await.unwrap();
    let mut server=h2::server::handshake(BeforePayloadRead{inner:io,delivered:delivered.clone()}).await.unwrap();
    let error=tokio::time::timeout(std::time::Duration::from_secs(3),server.accept()).await.unwrap().unwrap().unwrap_err();
    assert_eq!(error.reason(),Some(h2::Reason::PROTOCOL_ERROR));
    assert_eq!(delivered.load(Ordering::Acquire),42,"preface24 + partialHEADERS9 + PINGheader9; no opaque8 read/native constructor/ACK");
}


// Actual client-frame source IO fixtures. These finite Scope banks test only
// source before-copy identity/payment and never native application currency,
// full Source, profile, format/read authority or actual Worker qualification.
struct ClientBeforeScope{
    delivered:Arc<AtomicUsize>,deny_bytes:AtomicBool,denied_at:AtomicUsize,byte_calls:AtomicUsize,
}
struct ClientBeforePaid;
unsafe impl bytes::native_funding::AllocationOwner for ClientBeforePaid{fn destroy(self:Box<Self>){drop(self);}}
unsafe impl bytes::native_funding::AllocationScope for ClientBeforeScope{
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(self:Arc<Self>,source:bytes::native_funding::SourceAllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
            if !matches!(source.operation(),bytes::native_funding::SourceOperation::H2RecvEvent|bytes::native_funding::SourceOperation::H2SendFrame|bytes::native_funding::SourceOperation::H2EncoderData|bytes::native_funding::SourceOperation::H2EncoderContinuation){return Err(bytes::native_funding::Error::InvalidRequest);}
            self.reserve_request(source.request())
        }

    fn reserve(&self,_:&[bytes::native_funding::RequestedLayout])->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{Err(bytes::native_funding::Error::ScopeMismatch)}
    fn reserve_request(self:Arc<Self>,request:bytes::native_funding::AllocationRequest<'_>)->Result<bytes::native_funding::Charge,bytes::native_funding::Error>{
        request.total_ipc_bytes()?;
        if bytes::native_funding::matches_bytes_layouts(request.actual){
            self.byte_calls.fetch_add(1,Ordering::AcqRel);
            if self.deny_bytes.load(Ordering::Acquire){self.denied_at.store(self.delivered.load(Ordering::Acquire),Ordering::Release);return Err(bytes::native_funding::Error::Refused);}
        }
        // Component source graph only. No native payment/profile is claimed
        // from this finite unqualified bank; real Core is a separate gate.
        Ok(unsafe{bytes::native_funding::Charge::from_prepaid_owner(Box::new(ClientBeforePaid))})
    }
}
struct ClientDelivered<T>{inner:T,delivered:Arc<AtomicUsize>}
impl<T:AsyncRead+Unpin> AsyncRead for ClientDelivered<T>{fn poll_read(mut self:Pin<&mut Self>,cx:&mut Context<'_>,buffer:&mut ReadBuf<'_>)->Poll<std::io::Result<()>>{let before=buffer.filled().len();let result=Pin::new(&mut self.inner).poll_read(cx,buffer);self.delivered.fetch_add(buffer.filled().len()-before,Ordering::AcqRel);result}}
impl<T:AsyncWrite+Unpin> AsyncWrite for ClientDelivered<T>{
    fn poll_write(mut self:Pin<&mut Self>,cx:&mut Context<'_>,bytes:&[u8])->Poll<std::io::Result<usize>>{Pin::new(&mut self.inner).poll_write(cx,bytes)}
    fn poll_flush(mut self:Pin<&mut Self>,cx:&mut Context<'_>)->Poll<std::io::Result<()>>{Pin::new(&mut self.inner).poll_flush(cx)}
    fn poll_shutdown(mut self:Pin<&mut Self>,cx:&mut Context<'_>)->Poll<std::io::Result<()>>{Pin::new(&mut self.inner).poll_shutdown(cx)}
}
async fn fixture_client_frame(peer:&mut tokio::io::DuplexStream)->(u8,u32){
    use tokio::io::AsyncReadExt;
    let mut header=[0u8;9];peer.read_exact(&mut header).await.unwrap();let length=((header[0] as usize)<<16)|((header[1] as usize)<<8)|header[2] as usize;
    let mut bytes=vec![0u8;length];peer.read_exact(&mut bytes).await.unwrap();(header[3],u32::from_be_bytes(header[5..9].try_into().unwrap())&0x7fff_ffff)
}
async fn actual_client_before_copy_case(mode:u8){
    use tokio::io::{AsyncReadExt,AsyncWriteExt};
    let(client,mut peer)=tokio::io::duplex(16*1024);let delivered=Arc::new(AtomicUsize::new(0));
    let original=Arc::new(ClientBeforeScope{delivered:delivered.clone(),deny_bytes:AtomicBool::new(false),denied_at:AtomicUsize::new(0),byte_calls:AtomicUsize::new(0)});
    let scope=unsafe{bytes::native_funding::ScopeRef::from_prepaid_scope(original.clone())};
    let headers_seen=Arc::new(tokio::sync::Notify::new());let signal=headers_seen.clone();let release=Arc::new(tokio::sync::Notify::new());let gate=release.clone();
    let peer_task=tokio::spawn(async move{
        let mut preface=[0u8;24];peer.read_exact(&mut preface).await.unwrap();assert_eq!(&preface,b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
        // Ordinary startup SETTINGS only; no source Slot/current has been made.
        peer.write_all(&[0,0,0,4,0,0,0,0,0]).await.unwrap();let mut ids=[0u32;2];let mut count=0usize;
        while count<2{let(kind,id)=fixture_client_frame(&mut peer).await;if kind==1{ids[count]=id;count+=1;}}
        signal.notify_one();gate.notified().await;
        let id=match mode{1=>ids[1]+2,2=>ids[0],_=>ids[1]};let id=id.to_be_bytes();
        if mode==3{let mut wire=[0u8;12];wire[..5].copy_from_slice(&[0,0,3,0,0]);wire[5..9].copy_from_slice(&id);wire[9..].copy_from_slice(b"abc");peer.write_all(&wire).await.unwrap();}
        else{let mut wire=[0u8;10];wire[..5].copy_from_slice(&[0,0,1,1,5]);wire[5..9].copy_from_slice(&id);wire[9]=0x88;peer.write_all(&wire).await.unwrap();}
        std::future::pending::<()>().await;
    });
    let(mut sender,connection)=h2::client::handshake(ClientDelivered{inner:client,delivered:delivered.clone()}).await.unwrap();let task=tokio::spawn(connection);
    let(ordinary,ordinary_send)=sender.send_request(http::Request::builder().uri("http://source.fixture/ordinary").body(()).unwrap(),true).unwrap();
    let request=unsafe{h2::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(CurrentOwner{epoch:7,freed:Arc::new(AtomicBool::new(false))}))}.attach_physical_scope(scope.clone());
    // Finite source fixture only: actual fixed nongeneric structural controls
    // are separately sponsored; this unsafe wrapper is NO application base.
    let frame_base=unsafe{bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(scope.clone())};
    let request=request.attach_connection_control_base(frame_base);
    let mut reservation=sender.reserve_native_current_stream(request).unwrap();let witness=reservation.take_headers_dispatched().unwrap();
    let mut request=http::Request::builder().uri("http://source.fixture/native").body(()).unwrap();
    *request.headers_mut()=http::HeaderMap::try_with_native_capacity(0,0,&scope).unwrap();
    let(native,native_send)=sender.send_request_reserved(request,true,reservation).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3),witness.wait()).await.unwrap().unwrap();headers_seen.notified().await;
    tokio::time::timeout(std::time::Duration::from_secs(3),async{while delivered.load(Ordering::Acquire)<9{tokio::task::yield_now().await;}}).await.unwrap();
    let before=delivered.load(Ordering::Acquire);let calls=original.byte_calls.load(Ordering::Acquire);
    let mut native=Some(native);
    if mode==3{drop(native.take());drop(native_send);}else{drop(native_send);}
    original.deny_bytes.store(mode!=3,Ordering::Release);release.notify_one();
    if mode==2{
        let response=tokio::time::timeout(std::time::Duration::from_secs(3),ordinary).await.unwrap().unwrap();assert_eq!(response.status(),http::StatusCode::OK);assert_eq!(original.denied_at.load(Ordering::Acquire),0,"known actual ordinary StreamCell must never use a native/current payer");assert_eq!(original.byte_calls.load(Ordering::Acquire),calls);
    }else if mode==3{
        tokio::time::timeout(std::time::Duration::from_secs(3),async{while delivered.load(Ordering::Acquire)<before+12{tokio::task::yield_now().await;}}).await.unwrap();
        assert!(original.byte_calls.load(Ordering::Acquire)>calls,"known cancelled-but-retained native StreamCell drains using SAME original prepaid future scope");
    }else{
        assert!(tokio::time::timeout(std::time::Duration::from_secs(3),native.take().unwrap()).await.unwrap().is_err());
        assert_eq!(delivered.load(Ordering::Acquire),before+9,"literal frame header only; payload was already available but MUST remain unread");
        if mode==0{assert_eq!(original.denied_at.load(Ordering::Acquire),before+9,"actual matching source original refusal happens before any payload read/BytesMut/frame constructor");}
        else{assert_eq!(original.denied_at.load(Ordering::Acquire),0,"unknown id never borrows even the sole actual current scope");assert_eq!(original.byte_calls.load(Ordering::Acquire),calls);}
    }
    drop(native);drop(ordinary_send);drop(sender);task.abort();peer_task.abort();let _=task.await;let _=peer_task.await;
}
#[tokio::test]async fn actual_client_matching_native_original_refuses_at_raw9_before_payload_copy(){actual_client_before_copy_case(0).await;}
#[tokio::test]async fn actual_client_unknown_stream_after_native_refuses_raw9_without_first_current_fallback(){actual_client_before_copy_case(1).await;}
#[tokio::test]async fn actual_client_known_ordinary_stream_remains_ordinary_after_native_boundary(){actual_client_before_copy_case(2).await;}
#[tokio::test]async fn actual_client_cancelled_retained_stream_uses_same_original_for_prepaid_drain(){actual_client_before_copy_case(3).await;}

#[tokio::test]
async fn actual_ordinary_hello_bidirectional_data_runs_under_streams_inner_without_relocking_writer(){
    let(client,peer)=tokio::io::duplex(16384);
    let server=tokio::spawn(async move{
        let mut connection=h2::server::handshake::<_>(peer).await.unwrap();let mut handler=None;
        while let Some(request)=connection.accept().await{
            let(request,mut responder)=request.unwrap();assert!(handler.is_none(),"one actual ordinary Hello fixture request");
            handler=Some(tokio::spawn(async move{
                let mut body=request.into_body();let value=body.data().await.unwrap().unwrap();assert_eq!(&value[..],b"ordinary-hello");body.flow_control().release_capacity(value.len()).unwrap();assert!(body.data().await.is_none());
                let mut response=responder.send_response(http::Response::new(()),false).unwrap();response.send_data(bytes::Bytes::from_static(b"ordinary-reply"),true).unwrap();
            }));
        }
        if let Some(handler)=handler{handler.await.unwrap();}
    });
    let(mut sender,connection)=h2::client::handshake::<_>(client).await.unwrap();let driver=tokio::spawn(connection);
    let(response,mut stream)=sender.send_request(http::Request::builder().uri("http://ordinary.fixture/hello").body(()).unwrap(),false).unwrap();stream.send_data(bytes::Bytes::from_static(b"ordinary-hello"),true).unwrap();
    let response=tokio::time::timeout(std::time::Duration::from_secs(3),response).await.unwrap().unwrap();assert_eq!(response.status(),http::StatusCode::OK);let mut body=response.into_body();let value=tokio::time::timeout(std::time::Duration::from_secs(3),body.data()).await.unwrap().unwrap().unwrap();assert_eq!(&value[..],b"ordinary-reply");body.flow_control().release_capacity(value.len()).unwrap();assert!(body.data().await.is_none());drop(body);drop(stream);drop(sender);driver.abort();let _=driver.await;server.abort();let _=server.await;
}
#[tokio::test]
async fn native_bulk_response_adopts_same_connection_send_buffer_before_headers() {
    use bytes::native_funding::{ConnectionControlScopeRef, IpcCharge, IpcSubshare, ScopeRef};
    use h2::native_connection_origin::NativeConnectionOrigin;
    use h2::native_read::{
        NativeCurrentReadError, NativeCurrentReadHook, NativeCurrentReadResolver, NativeServerLane,
    };
    use std::sync::atomic::AtomicU32;
    use std::time::Duration;

    struct BoundBulk {
        origin: Mutex<Option<NativeConnectionOrigin>>,
        stream: AtomicU32,
        current: ScopeRef,
    }

    // SAFETY: one isolated component connection with a fixed test bank. No
    // application profile, original currency or Worker authority is claimed.
    unsafe impl NativeCurrentReadResolver for BoundBulk {
        fn server_connection_origin(
            &self,
            lane: NativeServerLane,
            origin: NativeConnectionOrigin,
        ) -> Result<(), NativeCurrentReadError> {
            if lane != NativeServerLane::Bulk
                || self.origin.lock().unwrap().replace(origin).is_some()
            {
                return Err(NativeCurrentReadError);
            }
            Ok(())
        }

        fn before_frame(
            &self,
            header: &[u8; 9],
        ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
            let stream = u32::from_be_bytes(header[5..].try_into().unwrap()) & 0x7fff_ffff;
            self.expected_write_scope_on_server(NativeServerLane::Bulk, stream)
        }

        fn before_frame_on_server(
            &self,
            lane: NativeServerLane,
            header: &[u8; 9],
        ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
            if lane != NativeServerLane::Bulk {
                return Err(NativeCurrentReadError);
            }
            self.before_frame(header)
        }

        fn expected_write_scope_on_server(
            &self,
            lane: NativeServerLane,
            stream: u32,
        ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
            if lane != NativeServerLane::Bulk {
                return Err(NativeCurrentReadError);
            }
            Ok(
                (stream != 0 && stream == self.stream.load(Ordering::Acquire))
                    .then(|| self.current.clone()),
            )
        }
    }

    let scope = || {
        // SAFETY: existing finite source test bank on this isolated pair.
        unsafe {
            ScopeRef::from_prepaid_scope(Arc::new(ClientBeforeScope {
                delivered: Arc::new(AtomicUsize::new(0)),
                deny_bytes: AtomicBool::new(false),
                denied_at: AtomicUsize::new(0),
                byte_calls: AtomicUsize::new(0),
            }))
        }
    };
    let (client, peer) = tokio::io::duplex(16 * 1024);
    let bulk = Arc::new(BoundBulk {
        origin: Mutex::new(None),
        stream: AtomicU32::new(0),
        current: scope(),
    });
    // SAFETY: isolated structural fixture banks for these exact two origins.
    let server_base = unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope()) };
    let client_base = unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope()) };
    let server_bulk = bulk.clone();
    let server = tokio::spawn(async move {
        let mut builder = h2::server::Builder::new();
        builder.native_current_read_hook(unsafe {
            NativeCurrentReadHook::from_existing_bulk_registry(server_bulk.clone())
        });
        let mut connection = builder.handshake::<_, bytes::Bytes>(peer).await.unwrap();
        let (ordinary, mut reply) = connection.accept().await.unwrap().unwrap();
        assert_eq!(ordinary.uri().path(), "/warm");
        reply.send_response(http::Response::new(()), true).unwrap();
        let origin = server_bulk.origin.lock().unwrap().take().unwrap();
        // The actual Worker adopts Store and receive backing on the bound
        // connection. The response must reach that same base for send backing.
        origin
            .try_install_known_stream_and_frame_base_4_8(&server_base)
            .unwrap();

        let (native, mut reply) = connection.accept().await.unwrap().unwrap();
        assert_eq!(native.uri().path(), "/retained");
        let mut response = http::Response::new(());
        let mut headers =
            http::HeaderMap::try_with_native_capacity(1, 0, &server_bulk.current).unwrap();
        headers
            .try_insert_native(
                http::header::CONTENT_TYPE,
                http::HeaderValue::from_static("application/grpc"),
                &server_bulk.current,
            )
            .unwrap();
        *response.headers_mut() = headers;
        let mut output = reply
            .send_response(response, false)
            .expect("the real native Bulk response can queue its paid headers");
        let payload = b"retained";
        let mut bytes = bytes::BytesMut::try_with_native_capacity_request(
            payload.len(),
            &server_bulk.current,
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: payload.len(),
            }]),
        )
        .unwrap();
        bytes.extend_from_slice(payload);
        output.send_data(bytes.freeze(), false).unwrap();
        let name = b"grpc-status";
        let name = http::HeaderName::try_from_native_lowercase_bytes_request(
            name,
            &server_bulk.current,
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: name.len(),
            }]),
        )
        .unwrap();
        let mut trailers =
            http::HeaderMap::try_with_native_capacity(1, 0, &server_bulk.current).unwrap();
        trailers
            .try_insert_native(name, http::HeaderValue::from_static("0"), &server_bulk.current)
            .unwrap();
        output.send_trailers(trailers).unwrap();
        let _ = connection.accept().await;
    });

    let (mut sender, connection) = h2::client::handshake(client).await.unwrap();
    let client = tokio::spawn(connection);
    let ordinary = http::Request::builder()
        .uri("http://source.fixture/warm")
        .body(())
        .unwrap();
    let (response, _) = sender.send_request(ordinary, true).unwrap();
    assert_eq!(response.await.unwrap().status(), http::StatusCode::OK);

    let current = scope();
    let reservation = unsafe {
        h2::native_current::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(CurrentOwner {
            epoch: 7,
            freed: Arc::new(AtomicBool::new(false)),
        }))
    }
    .attach_physical_scope(current.clone())
    .attach_connection_control_base(client_base);
    let reservation = sender.reserve_native_current_stream(reservation).unwrap();
    bulk.stream
        .store(reservation.stream_id(), Ordering::Release);
    let mut request = http::Request::builder()
        .uri("http://source.fixture/retained")
        .body(())
        .unwrap();
    *request.headers_mut() = http::HeaderMap::try_with_native_capacity(0, 0, &current).unwrap();
    let (response, _) = sender
        .send_request_reserved(request, true, reservation)
        .unwrap();
    let response = tokio::time::timeout(Duration::from_secs(3), response)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status(), http::StatusCode::OK);
    assert_eq!(
        response.headers()[http::header::CONTENT_TYPE],
        "application/grpc"
    );
    response.headers().validate_native_scope(&current).unwrap();
    let mut body = response.into_body();
    tokio::time::timeout(Duration::from_secs(3), async {
        let data = body.data().await.unwrap().unwrap();
        assert_eq!(&data[..], b"retained");
        assert!(data.has_only_native_scope(&current));
        body.flow_control().release_capacity(data.len()).unwrap();
        assert!(body.data().await.is_none());
        let trailers = body.trailers().await.unwrap().unwrap();
        assert_eq!(trailers["grpc-status"], "0");
        trailers.validate_native_scope(&current).unwrap();
    })
    .await
    .unwrap();
    drop(body);
    drop(sender);
    client.abort();
    server.abort();
    let _ = client.await;
    let _ = server.await;
}
