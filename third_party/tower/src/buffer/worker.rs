use super::error::{Closed, ServiceError};
#[cfg(not(feature = "native-current-funding"))]
use super::message::Message;
#[cfg(not(feature = "native-current-funding"))]
use super::message::Message as Queued;
#[cfg(feature = "native-current-funding")]
use super::native::NativeQueued as Queued;
use std::sync::{Arc, Mutex};
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, ready},
};
use tokio::sync::mpsc;
use tower_service::Service;

// Select the existing receiver type OUTSIDE pin_project_lite's field grammar.
// The projection adds no field, allocation, queue, pool or generic T/F authority.
pub(super) trait QueueReceiver {
    type Receiver;
}
impl<Request, Fut> QueueReceiver for Queued<Request, Fut> {
    #[cfg(not(feature = "native-current-funding"))]
    type Receiver = mpsc::Receiver<Message<Request, Fut>>;
    #[cfg(feature = "native-current-funding")]
    type Receiver = mpsc::Receiver<mpsc::NativeMessagePtr>;
}
pub(super) type ReceiverFor<Request, Fut> = <Queued<Request, Fut> as QueueReceiver>::Receiver;
#[cfg(feature = "native-current-funding")]
type NativeReadiness<T, Request> = Option<
    fn(
        &mut T,
        &Request,
        &mut Context<'_>,
        &bytes::native_funding::ScopeRef,
    ) -> Poll<Result<(), super::NativeOwnedError>>,
>;
#[cfg(not(feature = "native-current-funding"))]
type NativeReadiness<T, Request> = std::marker::PhantomData<fn(&mut T, &Request)>;
enum ReadinessError<E> {
    Ordinary(E),
    #[cfg(feature = "native-current-funding")]
    Native(super::NativeOwnedError),
    #[cfg(feature = "native-current-funding")]
    NativeUnconfigured,
}

pin_project_lite::pin_project! {
    /// Task that handles processing the buffer. This type should not be used
    /// directly, instead `Buffer` requires an `Executor` that can accept this task.
    ///
    /// The struct is `pub` in the private module and the type is *not* re-exported
    /// as part of the public API. This is the "sealed" pattern to include "private"
    /// types in public traits that are not meant for consumers of the library to
    /// implement (only call).
    #[derive(Debug)]
    pub struct Worker<T, Request>
    where
        T: Service<Request>,
    {
        current_message: Option<Queued<Request, T::Future>>,
        pub(super) rx: ReceiverFor<Request, T::Future>,
        service: T,
        finish: bool,
        failed: Option<ServiceError>,
        handle: Handle,
        native_readiness: NativeReadiness<T, Request>,
    }
}

/// Get the error out
#[derive(Debug)]
pub(crate) struct Handle {
    pub(super) inner: Arc<Mutex<HandleState>>,
}

#[cfg(not(feature = "native-current-funding"))]
type HandleState = Option<ServiceError>;
#[cfg(feature = "native-current-funding")]
#[derive(Debug, Default)]
pub(super) struct HandleState {
    pub(super) error: Option<ServiceError>,
    pub(super) base: Option<bytes::native_funding::ConnectionControlScopeRef>,
    pub(super) payment: std::mem::ManuallyDrop<Option<bytes::native_funding::Charge>>,
    pub(super) attempted: bool,
}
fn error_slot(state: &HandleState) -> &Option<ServiceError> {
    #[cfg(feature = "native-current-funding")]
    {
        &state.error
    }
    #[cfg(not(feature = "native-current-funding"))]
    {
        state
    }
}
fn error_slot_mut(state: &mut HandleState) -> &mut Option<ServiceError> {
    #[cfg(feature = "native-current-funding")]
    {
        &mut state.error
    }
    #[cfg(not(feature = "native-current-funding"))]
    {
        state
    }
}

impl<T, Request> Worker<T, Request>
where
    T: Service<Request>,
    T::Error: Into<crate::BoxError>,
{
    pub(crate) fn new(
        service: T,
        #[cfg(not(feature = "native-current-funding"))] rx: mpsc::Receiver<
            Message<Request, T::Future>,
        >,
        #[cfg(feature = "native-current-funding")] rx: mpsc::Receiver<mpsc::NativeMessagePtr>,
    ) -> (Handle, Worker<T, Request>) {
        let state = Mutex::new(HandleState::default());
        #[cfg(feature = "native-current-funding")]
        drop(state.lock().unwrap()); // ordinary factory eagerly owns the real platform backend
        let handle = Handle {
            inner: Arc::new(state),
        };

        let worker = Worker {
            current_message: None,
            finish: false,
            failed: None,
            rx,
            service,
            handle: handle.clone(),
            native_readiness: Default::default(),
        };

        (handle, worker)
    }

    /// Return the next queued Message that hasn't been canceled.
    ///
    /// If a `Message` is returned, the `bool` is true if this is the first time we received this
    /// message, and false otherwise (i.e., we tried to forward it to the backing service before).
    fn poll_next_msg(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Option<(Queued<Request, T::Future>, bool)>> {
        if self.finish {
            // We've already received None and are shutting down
            return Poll::Ready(None);
        }

        tracing::trace!("worker polling for next message");
        if let Some(msg) = self.current_message.take() {
            // If the oneshot sender is closed, then the receiver is dropped,
            // and nobody cares about the response. If this is the case, we
            // should continue to the next request.
            if !msg.tx.is_closed() {
                tracing::trace!("resuming buffered request");
                return Poll::Ready(Some((msg, false)));
            }

            tracing::trace!("dropping cancelled buffered request");
        }

        // Get the next request
        while let Some(msg) = ready!(Pin::new(&mut self.rx).poll_recv(cx)) {
            #[cfg(feature = "native-current-funding")]
            let msg = super::native::decode_same_private_queue::<T, Request>(msg, &self.service);
            if !msg.tx.is_closed() {
                tracing::trace!("processing new request");
                return Poll::Ready(Some((msg, true)));
            }
            // Otherwise, request is canceled, so pop the next one.
            tracing::trace!("dropping cancelled request");
        }

        Poll::Ready(None)
    }

    fn poll_ready_for(
        &mut self,
        message: &Queued<Request, T::Future>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), ReadinessError<T::Error>>> {
        #[cfg(feature = "native-current-funding")]
        if let Some(scope) = message.current_scope() {
            return match self.native_readiness {
                Some(readiness) => readiness(&mut self.service, &message.request, cx, scope)
                    .map_err(ReadinessError::Native),
                None => Poll::Ready(Err(ReadinessError::NativeUnconfigured)),
            };
        }
        #[cfg(not(feature = "native-current-funding"))]
        let _ = message;
        self.service
            .poll_ready(cx)
            .map_err(ReadinessError::Ordinary)
    }
    /// Install only during the fixed source's actual ordinary construction,
    /// before queue use/base adoption. One inline noncapturing function pointer
    /// is part of this real Worker's complete source Layout, never a new task.
    /// The callback validates the actual queued request/origin and spends only
    /// its attached genuine original before constructing any deep native error.
    #[cfg(feature = "native-current-funding")]
    pub fn install_native_readiness(
        &mut self,
        readiness: fn(
            &mut T,
            &Request,
            &mut Context<'_>,
            &bytes::native_funding::ScopeRef,
        ) -> Poll<Result<(), super::NativeOwnedError>>,
    ) -> Result<(), bytes::native_funding::Error> {
        if self.native_readiness.is_some()
            || self.current_message.is_some()
            || self.failed.is_some()
            || self.finish
            || !self.rx.is_empty()
            || self.handle.connection_base()?.is_some()
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        self.native_readiness = Some(readiness);
        Ok(())
    }
    fn failed(&mut self, error: crate::BoxError) {
        self.failed_service(ServiceError::new(error));
    }
    fn failed_service(&mut self, error: ServiceError) {
        // The underlying service failed when we called `poll_ready` on it with the given `error`. We
        // need to communicate this to all the `Buffer` handles. To do so, we wrap up the error in
        // an `Arc`, send that `Arc<E>` to all pending requests, and store it so that subsequent
        // requests will also fail with the same error.

        // Note that we need to handle the case where some handle is concurrently trying to send us
        // a request. We need to make sure that *either* the send of the request fails *or* it
        // receives an error on the `oneshot` it constructed. Specifically, we want to avoid the
        // case where we send errors to all outstanding requests, and *then* the caller sends its
        // request. We do this by *first* exposing the error, *then* closing the channel used to
        // send more requests (so the client will see the error when the send fails), and *then*
        // sending the error to all outstanding requests.
        let mut inner = self.handle.inner.lock().unwrap();

        if error_slot(&inner).is_some() {
            // Future::poll was called after we've already errored out!
            return;
        }

        *error_slot_mut(&mut inner) = Some(error.clone());
        drop(inner);

        self.rx.close();

        // By closing the mpsc::Receiver, we know that poll_next_msg will soon return Ready(None),
        // which will trigger the `self.finish == true` phase. We just need to make sure that any
        // requests that we receive before we've exhausted the receiver receive the error:
        self.failed = Some(error);
    }
}

impl<T, Request> Future for Worker<T, Request>
where
    T: Service<Request>,
    T::Error: Into<crate::BoxError>,
{
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.finish {
            return Poll::Ready(());
        }

        loop {
            match ready!(self.poll_next_msg(cx)) {
                Some((msg, first)) => {
                    let span = msg.span.clone();
                    let _guard = span.enter();
                    if let Some(ref failed) = self.failed {
                        #[cfg(feature = "native-current-funding")]
                        if failed.is_native() && message_native_scope_mismatch(&msg, failed) {
                            // Ordinary or foreign-current requests get their
                            // own closed reply, never a clone/Box of another
                            // original's funded native cause. No success/fallback.
                            continue;
                        }
                        tracing::trace!("notifying caller about worker failure");
                        let _ = msg.into_message().tx.send(Err(failed.clone()));
                        continue;
                    }

                    // Wait for the service to be ready
                    tracing::trace!(
                        resumed = !first,
                        message = "worker received request; waiting for service readiness"
                    );
                    match self.poll_ready_for(&msg, cx) {
                        Poll::Ready(Ok(())) => {
                            tracing::debug!(service.ready = true, message = "processing request");
                            let msg = msg.into_message();
                            let response = self.service.call(msg.request);

                            // Send the response future back to the sender.
                            //
                            // An error means the request had been canceled in-between
                            // our calls, the response future will just be dropped.
                            tracing::trace!("returning response future");
                            let _ = msg.tx.send(Ok(response));
                        }
                        Poll::Pending => {
                            tracing::trace!(service.ready = false, message = "delay");
                            // Put out current message back in its slot.
                            drop(_guard);
                            self.current_message = Some(msg);
                            return Poll::Pending;
                        }
                        Poll::Ready(Err(ReadinessError::Ordinary(e))) => {
                            let error = e.into();
                            tracing::debug!({ %error }, "service failed");
                            drop(_guard);
                            self.failed(error);
                            let _ = msg.into_message().tx.send(Err(self
                                .failed
                                .as_ref()
                                .expect("Worker::failed did not set self.failed?")
                                .clone()));
                        }
                        #[cfg(feature = "native-current-funding")]
                        Poll::Ready(Err(ReadinessError::Native(error))) => {
                            let scope = msg
                                .current_scope()
                                .expect("native readiness has attached original");
                            let error = match ServiceError::try_new_current(error, scope) {
                                Ok(error) => error,
                                Err((_refused, error)) => {
                                    drop(error);
                                    continue; // same reply closes; ordinary Worker remains usable
                                }
                            };
                            drop(_guard);
                            self.failed_service(error);
                            let _ = msg.into_message().tx.send(Err(self
                                .failed
                                .as_ref()
                                .expect("installed native failure")
                                .clone()));
                        }
                        #[cfg(feature = "native-current-funding")]
                        Poll::Ready(Err(ReadinessError::NativeUnconfigured)) => {
                            // Refuse this native request before generic poll_ready
                            // can construct an unqualified BoxError/reconnect.
                            // Dropping only its actual sender yields typed Closed.
                            continue;
                        }
                    }
                }
                None => {
                    // No more more requests _ever_.
                    self.finish = true;
                    return Poll::Ready(());
                }
            }
        }
    }
}

#[cfg(feature = "native-current-funding")]
fn message_native_scope_mismatch<Request, F>(
    message: &Queued<Request, F>,
    failed: &ServiceError,
) -> bool {
    message
        .current_scope()
        .is_none_or(|scope| !failed.native_matches_scope(scope))
}

impl Handle {
    #[cfg(feature = "native-current-funding")]
    pub(super) fn native_error_on_closed(
        &self,
        current: &bytes::native_funding::ScopeRef,
    ) -> super::NativeOwnedError {
        use bytes::native_funding::Error;
        let state = match self.inner.lock() {
            Ok(state) => state,
            Err(_) => return super::NativeOwnedError::refused(Error::UnknownOwnership),
        };
        match error_slot(&state) {
            Some(error) if error.is_native() && error.native_matches_scope(current) => {
                match error.clone().try_into_native() {
                    Ok(error) => error,
                    Err(ordinary) => {
                        drop(ordinary);
                        super::NativeOwnedError::refused(Error::ScopeMismatch)
                    }
                }
            }
            Some(_) => super::NativeOwnedError::refused(Error::ScopeMismatch),
            None => super::NativeOwnedError::closed(),
        }
    }
    pub(crate) fn get_error_on_closed(&self) -> crate::BoxError {
        let state = self.inner.lock().unwrap();
        error_slot(&state)
            .as_ref()
            .map(|svc_err| {
                #[cfg(feature = "native-current-funding")]
                if svc_err.is_native() {
                    return Closed::new().into();
                }
                svc_err.clone().into()
            })
            .unwrap_or_else(|| Closed::new().into())
    }
}

impl Clone for Handle {
    fn clone(&self) -> Handle {
        Handle {
            inner: self.inner.clone(),
        }
    }
}

#[cfg(feature = "native-current-funding")]
impl Handle {
    pub(super) fn connection_base(
        &self,
    ) -> Result<
        Option<bytes::native_funding::ConnectionControlScopeRef>,
        bytes::native_funding::Error,
    > {
        self.inner
            .lock()
            .map(|state| state.base.clone())
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)
    }
    pub(super) fn requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        use bytes::native_funding::{Error, RequestedLayout, Role};
        use std::alloc::Layout;
        if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
            return Err(Error::ScopeMismatch);
        }
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Mutex<HandleState>>())
            .map_err(|_| Error::Capacity)?
            .0
            .pad_to_align();
        // Selected Rust 1.98.1 Darwin Box<pal::Mutex> requests exactly64/8
        // through System. The old71/1 quote included an alignment upper bound;
        // it was not the actual constructor. Do not create synthetic bytes or
        // lose the actual alignment in this named source family description.
        let backend = Layout::from_size_align(64, 8).map_err(|_| Error::Capacity)?;
        Ok([
            RequestedLayout {
                role: Role::Shared,
                layout: arc,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: backend,
            },
        ])
    }
}

#[cfg(feature = "native-current-funding")]
impl<T, Request> Worker<T, Request>
where
    T: Service<Request>,
{
    /// Read only the SAME already-installed Handle Arc's typed base scope.
    /// No new carrier, sender, queue, issuer or generic T/F qualification is
    /// created. A named source factory must price and bind its actual driver.
    pub fn native_connection_base_scope(
        &self,
    ) -> Result<
        Option<bytes::native_funding::ConnectionControlScopeRef>,
        bytes::native_funding::Error,
    > {
        self.handle.connection_base()
    }
}

#[cfg(all(test, feature = "native-current-funding"))]
impl<T, Request> Worker<T, Request>
where
    T: Service<Request>,
{
    // Only the actual allocator test needs this existing Arc data address.
    // It conveys no ownership, scope, origin, financial or retirement fact.
    pub(super) fn native_handle_address_for_test(&self) -> usize {
        Arc::as_ptr(&self.handle.inner) as usize
    }
}

#[cfg(all(
    test,
    feature = "native-current-funding",
    target_os = "macos",
    target_pointer_width = "64"
))]
#[test]
fn selected_handle_mutex_getter_preserves_actual_source_size_and_alignment() {
    let actual = Handle::requested_layouts().unwrap();
    assert_eq!(
        actual[1].layout,
        std::alloc::Layout::from_size_align(64, 8).unwrap()
    );
}
