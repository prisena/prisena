//! Fixed qualified server task sources. Quantities and trait bounds never
//! supply an epoch original or qualify an arbitrary service/Future.
use super::*;
use bytes::native_funding::{
    AllocationRequest, IpcCharge, RequestedLayout, Role, ScopeRef, SourceAllocationRequest,
    SourceOperation,
};
use hyper::server::conn::http2::NativeHttp2ServerTask;
use std::alloc::Layout;

/// Exact actual named connection-future constructor and Task families. Private
/// fields prevent a peer/amount from claiming that this source produced it.
#[derive(Clone, Copy, Debug)]
pub struct NativeConnectionTaskRequest {
    lane: NativeServerLane,
    constructor: RequestedLayout,
    tasks: [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
}
impl NativeConnectionTaskRequest {
    /// Actual inherited lane captured by the independently bound source hook.
    pub fn lane(&self) -> NativeServerLane {
        self.lane
    }
    /// Complete by-value future work before its concrete constructor.
    pub fn constructor(&self) -> RequestedLayout {
        self.constructor
    }
    /// Actual current-thread and multi-thread Cell/invoice/threshold-Box types.
    pub fn tasks(&self) -> [tokio::native_current_funding::NativeUnitTaskLayouts; 2] {
        self.tasks
    }
}
/// Existing epoch/process original source, never a retained-current account.
///
/// # Safety
/// Implementer validates this exact selected source/build/lane/complete tuple
/// against its independently compiled table, and already owns genuine original
/// epoch/process payment before this callback. It returns that SAME canonical
/// source scope, not an amount-created current/Role/fixture bank. All fees stay
/// through actual TaskCell/late Waker/source free; callback return is not join.
pub unsafe trait NativeConnectionTaskFunding: Send + Sync + 'static {
    /// Prepare source ownership BEFORE actual connection future/Task creation.
    fn prepare_connection_task(
        &self,
        request: &NativeConnectionTaskRequest,
    ) -> Result<ScopeRef, NativeCurrentReadError>;
}
/// Static failure before any qualified source task constructor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeQualifiedServerError {
    /// The inherited lane/configuration is outside this fixed source.
    Configuration,
    /// No genuine complete original process/epoch source paid this constructor.
    Funding,
    /// The existing incoming transport failed.
    Incoming,
}
/// Fixed executor for the sealed real Hyper H2 tasks. Ordinary streams retain
/// ordinary spawning. Native scopes only reach the existing prepaid unit-Task
/// API; a bare Executor/Future bound can never select a payer.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeServerExecutor;
impl<F> hyper::rt::Executor<F> for NativeServerExecutor
where
    F: Future<Output = ()> + Send + 'static + NativeHttp2ServerTask,
{
    fn execute(&self, mut future: F) {
        let scope = future.native_task_scope();
        let work = future.take_native_constructor_work();
        if let Some(scope) = scope {
            if work.is_none() {
                drop(future);
                return;
            }
            // SAFETY: Hyper's sealed actual stream took its Scope from its real
            // native Incoming binding. The fixed router/source table and all
            // existing runtime/scheduler backing are separately qualified.
            match unsafe { tokio::native_current_funding::spawn_unit_native(future, &scope) } {
                Ok(task) => {
                    drop(work);
                    drop(task);
                }
                Err((_, future)) => {
                    drop(future);
                    drop(work);
                }
            }
        } else {
            drop(work);
            drop(tokio::spawn(future));
        }
    }
}
async fn make_connection_task<IO, S, B>(
    hyper_io: IO,
    hyper_svc: S,
    builder: hyper::server::conn::http2::Builder<NativeServerExecutor>,
    mut watcher: Option<tokio::sync::watch::Receiver<()>>,
    max_age: Option<Duration>,
    max_grace: Option<Duration>,
) where
    IO: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
    S: HyperService<Request<Incoming>, Response = Response<B>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<crate::BoxError> + Send,
    B: http_body::Body + Send + 'static,
    B::Data: bytes::Buf + Send,
    B::Error: Into<crate::BoxError> + Send + Sync,
{
    {
        let mut signal = pin!(Fuse {
            inner: watcher.as_mut().map(|value| value.changed())
        });
        let mut connection = pin!(builder.serve_connection(hyper_io, hyper_svc));
        let mut timeout = pin!(connection_timeout_future(max_age, max_grace));
        loop {
            tokio::select! {
                _=&mut connection=>break,
                action=&mut timeout=>match action{TimeoutAction::GracefulShutdown=>connection.as_mut().graceful_shutdown(),TimeoutAction::ForcefulShutdown=>break},
                _=&mut signal=>connection.as_mut().graceful_shutdown(),
            }
        }
    }
    drop(watcher);
}
type ConnectionTaskFactory<IO, S, F> = fn(
    IO,
    S,
    hyper::server::conn::http2::Builder<NativeServerExecutor>,
    Option<tokio::sync::watch::Receiver<()>>,
    Option<Duration>,
    Option<Duration>,
) -> F;

fn request_for<IO, S, B>(lane: NativeServerLane) -> Option<NativeConnectionTaskRequest>
where
    IO: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
    S: HyperService<Request<Incoming>, Response = Response<B>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<crate::BoxError> + Send,
    B: http_body::Body + Send + 'static,
    B::Data: bytes::Buf + Send,
    B::Error: Into<crate::BoxError> + Send + Sync,
{
    // This factory only determines the opaque concrete Future type; it never
    // constructs captures, a task, source, original or permission.
    fn capture<IO, S, F>(
        _: ConnectionTaskFactory<IO, S, F>,
        lane: NativeServerLane,
    ) -> Option<NativeConnectionTaskRequest>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Some(NativeConnectionTaskRequest {
            lane,
            constructor: RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<F>(),
            },
            tasks: [
                tokio::native_current_funding::unit_task_requested_layouts::<F>(),
                tokio::native_current_funding::selected_unit_task_multi_thread_requested_layouts::<
                    F,
                >()?,
            ],
        })
    }
    capture(make_connection_task::<IO, S, B>, lane)
}
/// Actual complete fixed service/inherited-IO connection-task shapes. This
/// readonly function creates no Future/capture/task or original source.
pub fn native_server_connection_task_request<S, IO, B>(
    lane: NativeServerLane,
) -> Option<NativeConnectionTaskRequest>
where
    S: Service<Request<Incoming>, Response = Response<B>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<crate::BoxError> + Send,
    IO: AsyncRead + AsyncWrite + Connected<ConnectInfo = ()> + Unpin + Send + 'static,
    B: http_body::Body + Send + 'static,
    B::Data: bytes::Buf + Send,
    B::Error: Into<crate::BoxError> + Send + Sync,
{
    request_for::<TokioIo<IO>, TowerToHyperService<S>, B>(lane)
}
/// Exact actual qualified Hyper stream future for the one selected service.
/// Together with Tokio's concrete Task getters this prices its original scope.
pub fn native_server_stream_constructor_layout<S, B>() -> Layout
where
    S: Service<Request<Incoming>, Response = Response<B>> + Clone,
    B: http_body::Body,
{
    hyper::server::conn::http2::native_h2_server_stream_future_layout::<
        <TowerToHyperService<S> as HyperService<Request<Incoming>>>::Future,
        B,
        NativeServerExecutor,
    >()
}
/// Actual fixed qualified stream Task Cell/invoice/threshold-Box families.
/// The service type selects quantities only; it supplies no source/currency.
pub fn native_server_stream_task_layouts<S, B>(
) -> Option<[tokio::native_current_funding::NativeUnitTaskLayouts; 2]>
where
    S: Service<Request<Incoming>, Response = Response<B>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<crate::BoxError> + Send,
    B: http_body::Body + Send + 'static,
    B::Data: bytes::Buf + Send,
    B::Error: Into<crate::BoxError> + Send + Sync,
{
    type Stream<S, B> = hyper::server::conn::http2::NativeH2StreamTask<
        <TowerToHyperService<S> as HyperService<Request<Incoming>>>::Future,
        B,
        NativeServerExecutor,
    >;
    Some([
        tokio::native_current_funding::unit_task_requested_layouts::<Stream<S, B>>(),
        tokio::native_current_funding::selected_unit_task_multi_thread_requested_layouts::<
            Stream<S, B>,
        >()?,
    ])
}

impl Server<Identity> {
    /// Qualified counterpart of the existing inherited native serve loop. It
    /// replaces the SAME connection/stream Task roles; no additional queue,
    /// task, socket, lane or account is created. Missing source refuses first.
    ///
    /// # Safety
    /// Caller proves the fixed source routers, inherited IO/lane, immutable
    /// build/profile, complete process/runtime backing and genuine source payer.
    /// Traits and readonly quantities do not establish that full qualification.
    pub async unsafe fn serve_qualified_native_with_incoming_shutdown<S, I, F, IO, IE, B>(
        self,
        svc: S,
        incoming: I,
        signal: F,
        funding: Arc<dyn NativeConnectionTaskFunding>,
        lane: NativeServerLane,
    ) -> Result<(), NativeQualifiedServerError>
    where
        S: Service<Request<Incoming>, Response = Response<B>> + Clone + Send + 'static,
        S::Future: Send + 'static,
        S::Error: Into<crate::BoxError> + Send,
        I: Stream<Item = Result<IO, IE>>,
        IO: AsyncRead + AsyncWrite + Connected<ConnectInfo = ()> + Unpin + Send + 'static,
        F: Future<Output = ()>,
        B: http_body::Body + Send + 'static,
        B::Data: bytes::Buf + Send,
        B::Error: Into<crate::BoxError> + Send + Sync,
    {
        if self.trace_interceptor.is_some()
            || self.load_shed
            || self.timeout.is_some()
            || self.max_frame_size.is_some_and(|size| {
                size as usize
                    != NativeConnectionOrigin::native_read_source_capacities(64 * 1024)
                        .map(|bounds| bounds[2])
                        .unwrap_or(0)
            })
            || self.concurrency_limit.is_some_and(|limit| {
                self.max_concurrent_streams.map(|value| value as usize) != Some(limit)
            })
        {
            return Err(NativeQualifiedServerError::Configuration);
        }
        #[cfg(feature = "_tls-any")]
        if self.tls.is_some() {
            return Err(NativeQualifiedServerError::Configuration);
        }
        let hook = self
            .native_current_read
            .ok_or(NativeQualifiedServerError::Configuration)?;
        if hook.actual_server_lane() != Some(lane) {
            return Err(NativeQualifiedServerError::Configuration);
        }
        // Refuse the absent scheduler source before constructing the native
        // builder/watch or reading any inherited incoming connection.
        let request = native_server_connection_task_request::<S, IO, B>(lane)
            .ok_or(NativeQualifiedServerError::Configuration)?;
        let mut builder = hyper::server::conn::http2::Builder::new(NativeServerExecutor);
        builder
            .native_current_read_hook(hook)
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
        // This qualified source profile reuses the existing 64 KiB control
        // envelope bound. Ordinary and financial server defaults stay separate.
        const SOURCE_HEADER_LIST_BYTES: u32 = 64 * 1024;
        builder.max_header_list_size(
            self.http2_max_header_list_size
                .unwrap_or(SOURCE_HEADER_LIST_BYTES)
                .min(SOURCE_HEADER_LIST_BYTES),
        );
        let (signal_tx, signal_rx) = tokio::sync::watch::channel(());
        let signal_tx = Arc::new(signal_tx);
        let mut signal = pin!(signal);
        let mut incoming = pin!(incoming);
        loop {
            tokio::select! {
                _=&mut signal=>break,
                io=incoming.next()=>{
                    let io=match io{None=>break,Some(Err(_))=>return Err(NativeQualifiedServerError::Incoming),Some(Ok(io))=>io};
                    let scope=funding.prepare_connection_task(&request).map_err(|_|NativeQualifiedServerError::Funding)?;
                    let actual=[request.constructor()];
                    let work=scope.reserve_source_request(unsafe{SourceAllocationRequest::from_source(SourceOperation::TonicServerConnection,AllocationRequest{actual:&actual,ipc:IpcCharge::Control})}).map_err(|_|NativeQualifiedServerError::Funding)?;
                    let mut connection_builder=builder.clone();
                    // SAFETY: same actual source-certified epoch/process original
                    // supplies fixed Control/ordinary service task backing.
                    // Incoming per-call scope remains the stronger first choice.
                    unsafe{connection_builder.native_epoch_stream_scope(scope.clone());}
                    let future=make_connection_task(TokioIo::new(io),TowerToHyperService::new(svc.clone()),connection_builder,Some(signal_rx.clone()),self.max_connection_age,self.max_connection_age_grace);
                    match unsafe{tokio::native_current_funding::spawn_unit_native(future,&scope)}{
                        Ok(task)=>{drop(work);drop(task);}
                        Err((_,future))=>{drop(future);drop(work);return Err(NativeQualifiedServerError::Funding);}
                    }
                }
            }
        }
        let _ = signal_tx.send(());
        drop(signal_rx);
        signal_tx.closed().await;
        Ok(())
    }
}
