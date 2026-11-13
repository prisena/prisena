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
use tower::{Service, ServiceExt};
static WATCH: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicBool = AtomicBool::new(false);
struct Observed;
// SAFETY: exact System allocation/deallocation; observer runs after actualfree.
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
        let b = &b[..b.len().min(3)];
        let result = Pin::new(&mut self.inner).poll_write(cx, b);
        if let Poll::Ready(Ok(n)) = &result {
            self.sent.lock().unwrap().extend_from_slice(&b[..*n]);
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
// SAFETY: transient fixture only; actual Boxfree precedes the retirement spy.
unsafe impl h2::native_bootstrap::BootstrapOwner for Owner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(v: Box<Owner>) -> Owner {
            *v
        }
        let Owner { retired, sent } = unbox(self);
        assert!(FREED.load(Ordering::Acquire));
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
async fn tonic_existing_dispatch_wakes_h2_without_emitting_an_http_request() {
    let (client, server) = tokio::io::duplex(32 * 1024);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let server_task = tokio::spawn(async move {
        let mut conn = h2::server::handshake(server).await.unwrap();
        while let Some(req) = conn.accept().await {
            let (req, mut response) = req.unwrap();
            assert_eq!(req.uri().path(), "/ordinary");
            seen.fetch_add(1, Ordering::AcqRel);
            response
                .send_response(http::Response::new(()), true)
                .unwrap();
        }
    });
    let slot = Arc::new(Mutex::new(Some(client)));
    let counted = sent.clone();
    let mut channel = tonic::transport::Endpoint::from_static("http://existing-native.invalid")
        .connect_with_connector(tower::service_fn(move |_| {
            let stream = slot
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotConnected));
            let counted = counted.clone();
            async move {
                stream.map(|inner| {
                    hyper_util::rt::TokioIo::new(Wire {
                        inner,
                        sent: counted,
                    })
                })
            }
        }))
        .await
        .unwrap();
    let retired = Arc::new(AtomicBool::new(false));
    let owner = Box::new(Owner {
        retired: retired.clone(),
        sent: sent.clone(),
    });
    WATCH.store((&*owner) as *const Owner as usize, Ordering::Release);
    FREED.store(false, Ordering::Release);
    // SAFETY: source-neutral test fixture; this is never production payment.
    let wake = unsafe { tonic::transport::channel::NativeBootstrapWake::from_prepaid_owner(owner) };
    channel.request_native_bootstrap(wake).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !retired.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        requests.load(Ordering::Acquire),
        0,
        "fixed wake must emit no HTTP RPC or stream"
    );
    let response = channel
        .clone()
        .oneshot(
            http::Request::builder()
                .uri("/ordinary")
                .body(tonic::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), http::StatusCode::OK);
    assert_eq!(requests.load(Ordering::Acquire), 1);
    assert_eq!(
        sent.lock()
            .unwrap()
            .windows(8)
            .filter(|w| *w == b"PRMPWAKE")
            .count(),
        1
    );
    WATCH.store(0, Ordering::Release);
    drop(response);
    drop(channel);
    server_task.abort();
    let _ = server_task.await;
}

struct CurrentOwner {
    retired: Arc<AtomicBool>,
}
// SAFETY: source/component fixture only, no actual application payer, profile
// or native qualification. Concrete owner Box physically frees before its flag.
unsafe impl tonic::transport::channel::NativeCurrentStreamOwner for CurrentOwner {
    fn connection_epoch(&self) -> u64 {
        7
    }
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<CurrentOwner>) -> CurrentOwner {
            *value
        }
        unbox(self).retired.store(true, Ordering::Release);
    }
}
#[tokio::test]
async fn actual_tonic_fifo_reserved_service_is_affine_and_header_witness_ignores_server_response_delay()
 {
    let (client, server) = tokio::io::duplex(32 * 1024);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let release = Arc::new(tokio::sync::Notify::new());
    let gate = release.clone();
    let replied = Arc::new(AtomicBool::new(false));
    let did_reply = replied.clone();
    let peer = tokio::spawn(async move {
        let mut connection = h2::server::handshake(server).await.unwrap();
        let mut pending = Vec::new();
        loop {
            tokio::select! {
                request=connection.accept()=>match request{Some(Ok((_request,response)))=>{seen.fetch_add(1,Ordering::AcqRel);pending.push(response);},_=>break},
                _=gate.notified()=>{for mut response in pending.drain(..){response.send_response(http::Response::new(()),true).unwrap();}did_reply.store(true,Ordering::Release);}
            }
        }
    });
    let socket = Arc::new(Mutex::new(Some(client)));
    let counted = sent.clone();
    let mut channel = tonic::transport::Endpoint::from_static("http://existing-native.invalid")
        .connect_with_connector(tower::service_fn(move |_| {
            let socket = socket
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotConnected));
            let sent = counted.clone();
            async move { socket.map(|inner| hyper_util::rt::TokioIo::new(Wire { inner, sent })) }
        }))
        .await
        .unwrap();
    let retired = Arc::new(AtomicBool::new(false));
    // SAFETY: isolated component fixture; never Source or actual funding proof.
    let request = unsafe {
        tonic::transport::channel::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(
            CurrentOwner {
                retired: retired.clone(),
            },
        ))
    };
    let mut reservation = channel
        .reserve_native_current_stream(request)
        .await
        .unwrap();
    assert_eq!(requests.load(Ordering::Acquire), 0);
    assert_eq!(reservation.connection_epoch(), 7);
    let witness = reservation.take_headers_dispatched().unwrap();
    let mut reserved = channel.for_native_current(reservation);
    let response = reserved.ready().await.unwrap().call(
        http::Request::builder()
            .uri("/reserved")
            .body(tonic::body::Body::empty())
            .unwrap(),
    );
    tokio::time::timeout(std::time::Duration::from_secs(3), witness.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(
        !replied.load(Ordering::Acquire),
        "actual HEADERS completion must not await server computation/response"
    );
    assert!(
        reserved.ready().await.is_err(),
        "one affine service cannot silently fall back to ordinary RPC"
    );
    release.notify_one();
    let _ = response.await;
    drop(reserved);
    drop(channel);
    peer.abort();
    let _ = peer.await;
}


#[tokio::test]
async fn actual_origin_capture_uses_same_tonic_fifo_without_http_or_response_serialization() {
    async fn pair()->(tonic::transport::Channel,tokio::task::JoinHandle<()>,Arc<AtomicUsize>,Arc<tokio::sync::Notify>) {
        let (client,server)=tokio::io::duplex(32768);
        let seen=Arc::new(AtomicUsize::new(0));let count=seen.clone();
        let release=Arc::new(tokio::sync::Notify::new());let gate=release.clone();
        let peer=tokio::spawn(async move {
            let mut connection=h2::server::handshake(server).await.unwrap();
            let mut pending=Vec::new();
            loop {tokio::select!{
                request=connection.accept()=>match request {
                    Some(Ok((request,response)))=>{assert_eq!(request.uri().path(),"/ordinary");count.fetch_add(1,Ordering::AcqRel);pending.push(response);},
                    _=>break,
                },
                _=gate.notified()=>{for mut response in pending.drain(..){response.send_response(http::Response::new(()),true).unwrap();}},
            }}
        });
        let stream=Arc::new(Mutex::new(Some(client)));
        let channel=tonic::transport::Endpoint::from_static("http://same-label.invalid")
            .connect_with_connector(tower::service_fn(move |_| {
                let stream=stream.lock().unwrap().take().ok_or_else(||std::io::Error::from(std::io::ErrorKind::NotConnected));
                async move {stream.map(hyper_util::rt::TokioIo::new)}
            })).await.unwrap();
        (channel,peer,seen,release)
    }
    let (mut a,peer_a,seen_a,release_a)=pair().await;
    let (mut b,peer_b,seen_b,_release_b)=pair().await;
    let origin_a=a.capture_native_connection_origin().await.unwrap();
    let clone_origin_a=a.clone().capture_native_connection_origin().await.unwrap();
    let origin_b=b.capture_native_connection_origin().await.unwrap();
    assert!(origin_a.is_same_connection(&clone_origin_a));
    assert!(!origin_a.is_same_connection(&origin_b),"same URI/labels cannot substitute actual connection origin");
    assert_eq!(seen_a.load(Ordering::Acquire),0,"capture emits no HTTP RPC");
    assert_eq!(seen_b.load(Ordering::Acquire),0);
    let response=a.ready().await.unwrap().call(http::Request::builder().uri("/ordinary").body(tonic::body::Body::empty()).unwrap());
    let captured=tokio::time::timeout(std::time::Duration::from_secs(3),a.capture_native_connection_origin()).await.unwrap().unwrap();
    assert!(origin_a.is_same_connection(&captured),"real FIFO metadata capture follows same actual Channel");
    let mut response=Box::pin(response);
    assert!(std::future::poll_fn(|cx|std::task::Poll::Ready(std::future::Future::poll(response.as_mut(),cx).is_pending())).await,
        "metadata FIFO capture must not wait for outstanding server response");
    tokio::time::timeout(std::time::Duration::from_secs(3),async{
        while seen_a.load(Ordering::Acquire)==0 {tokio::task::yield_now().await;}
    }).await.unwrap();
    release_a.notify_one();assert_eq!(response.await.unwrap().status(),http::StatusCode::OK);
    drop(origin_a);drop(clone_origin_a);drop(origin_b);drop(captured);drop(a);drop(b);
    peer_a.abort();peer_b.abort();let _=peer_a.await;let _=peer_b.await;
}
