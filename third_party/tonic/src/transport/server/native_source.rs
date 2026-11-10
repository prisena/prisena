//! Fixed source-native transport seam: preserve the actual affine response Buf
//! and raw Incoming request through the existing direct-H2 connection task.
//! No generic service/body trait bound grants source, payment or reader rights.
use super::*;

/// Static allocation-free refusal from the fixed source-native accept seam.
/// There is no Status/ErrorImpl/owned message/cause Box in these variants.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum NativeSourceServerError{
    /// Configuration is outside the actual inherited-source direct-H2 route.
    Configuration,
    /// Existing source incoming IO failed. No replacement lane/task is created.
    Incoming,
}
impl Server<Identity>{
    /// Serve the SAME source-owned service/accept loop/inherited IO using its
    /// actual affine Buf data. Unlike ordinary serve, neither Incoming requests
    /// nor responses are normalized through Body::new/BoxCloneService here.
    /// Ordinary public serve signatures/behavior remain unchanged. The concrete
    /// private router preserves ordinary normalization/timeout/recovery on its
    /// ordinary branch, and maps only the native RunJobs route to owned frames.
    ///
    /// No additional queue, FD, socket, connection task or shutdown channel is
    /// made: this replaces that existing native lane's serve call. Per-stream
    /// h2 maximum bounds the same source concurrency (configured Tower limit
    /// must be equal), so no second semaphore/middleware body erasure is built.
    ///
    /// # Safety
    /// Caller proves the actual fixed Worker router, immutable raw-mode/build,
    /// inherited IO, literal lane, complete original source/canonical scope,
    /// first-original stage and each complete body/service/task constructor's
    /// original payment. S::clone must alias its source-owned state without new
    /// unfunded owned fields; native frames retain their actual original through
    /// Pending and physical last Drop, never coalesce across originals. The
    /// router preserves ordinary semantic middleware itself and validates raw
    /// selectors/preludes BEFORE native decoding/copy/constructors. These trait
    /// bounds/configuration/hook do not establish that financial qualification.
    pub async unsafe fn serve_native_with_incoming_shutdown<S,I,F,IO,IE,B>(
        self,svc:S,incoming:I,signal:F,
    )->Result<(),NativeSourceServerError>
    where
        S:Service<Request<Incoming>,Response=Response<B>>+Clone+Send+'static,
        S::Future:Send+'static,
        S::Error:Into<crate::BoxError>+Send,
        I:Stream<Item=Result<IO,IE>>,
        IO:AsyncRead+AsyncWrite+Connected<ConnectInfo=()>+Unpin+Send+'static,
        F:Future<Output=()>,
        B:http_body::Body+Send+'static,
        B::Data:bytes::Buf+Send,
        B::Error:Into<crate::BoxError>+Send+Sync,
    {
        // Reject unsupported middleware rather than silently erase its data
        // owner or weaken ordinary semantics. The sole concrete raw router has
        // its own source-checked ordinary branch; an arbitrary S is not trusted.
        if self.trace_interceptor.is_some()||self.load_shed||self.timeout.is_some()
            ||self.concurrency_limit.is_some_and(|limit|self.max_concurrent_streams.map(|max|max as usize)!=Some(limit)){
            return Err(NativeSourceServerError::Configuration);
        }
        #[cfg(feature="_tls-any")]
        if self.tls.is_some(){return Err(NativeSourceServerError::Configuration);}
        let hook=self.native_current_read.ok_or(NativeSourceServerError::Configuration)?;
        let mut builder=hyper::server::conn::http2::Builder::new(TokioExecutor::new());
        builder.native_current_read_hook(hook)
            .auto_date_header(false)
            .timer(TokioTimer::new())
            .initial_connection_window_size(self.init_connection_window_size)
            .initial_stream_window_size(self.init_stream_window_size)
            .max_concurrent_streams(self.max_concurrent_streams)
            .keep_alive_interval(self.http2_keepalive_interval)
            .keep_alive_timeout(self.http2_keepalive_timeout)
            .adaptive_window(self.http2_adaptive_window.unwrap_or_default())
            .max_pending_accept_reset_streams(self.http2_max_pending_accept_reset_streams)
            .max_local_error_reset_streams(self.http2_max_local_error_reset_streams)
            .max_frame_size(self.max_frame_size);
        if let Some(max)=self.http2_max_header_list_size{builder.max_header_list_size(max);}
        let (signal_tx,signal_rx)=tokio::sync::watch::channel(());let signal_tx=Arc::new(signal_tx);
        let mut signal=pin!(signal);let mut incoming=pin!(incoming);
        loop{
            tokio::select!{
                _=&mut signal=>break,
                io=incoming.next()=>{
                    let io=match io{None=>break,Some(Err(_))=>return Err(NativeSourceServerError::Incoming),Some(Ok(io))=>io};
                    // No request/response map through Tonic Body here. The same
                    // existing connection task carries B::Data's real owner.
                    let hyper_io=TokioIo::new(io);let hyper_svc=TowerToHyperService::new(svc.clone());
                    serve_native_connection(hyper_io,hyper_svc,builder.clone(),Some(signal_rx.clone()),self.max_connection_age,self.max_connection_age_grace);
                },
            }
        }
        let _=signal_tx.send(());drop(signal_rx);signal_tx.closed().await;Ok(())
    }
}
