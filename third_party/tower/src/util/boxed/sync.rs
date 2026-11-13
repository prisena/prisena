use crate::ServiceExt;
use tower_layer::{layer_fn, LayerFn};
use tower_service::Service;

use sync_wrapper::SyncWrapper;

use std::fmt;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

/// A boxed `Service + Send` trait object.
///
/// [`BoxService`] turns a service into a trait object, allowing the response
/// future type to be dynamic. This type requires both the service and the
/// response future to be [`Send`].
///
/// If you need a boxed [`Service`] that implements [`Clone`] consider using
/// [`BoxCloneService`](crate::util::BoxCloneService).
///
/// Dynamically dispatched [`Service`] objects allow for erasing the underlying
/// [`Service`] type and using the `Service` instances as opaque handles. This can
/// be useful when the service instance cannot be explicitly named for whatever
/// reason.
///
/// # Examples
///
/// ```
/// use std::future::ready;
/// # use tower_service::Service;
/// # use tower::util::{BoxService, service_fn};
/// // Respond to requests using a closure, but closures cannot be named...
/// # pub fn main() {
/// let svc = service_fn(|mut request: String| {
///     request.push_str(" response");
///     ready(Ok(request))
/// });
///
/// let service: BoxService<String, String, ()> = BoxService::new(svc);
/// # drop(service);
/// }
/// ```
///
/// [`Service`]: crate::Service
/// [`Rc`]: std::rc::Rc
pub struct BoxService<T, U, E> {
    inner:
        SyncWrapper<Box<dyn Service<T, Response = U, Error = E, Future = BoxFuture<U, E>> + Send>>,
}

/// A boxed `Future + Send` trait object.
///
/// This type alias represents a boxed future that is [`Send`] and can be moved
/// across threads.
type BoxFuture<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

// Native-only actual named factory: concrete fn-pointer mapper avoids RPIT
// capturing T/U/E lifetimes. Ordinary constructor remains the upstream ZST
// closure. No public T/U/E bounds change and no generic quantity selects base.
#[cfg(feature = "native-current-funding")]
fn box_response_future<U, E, F>(future: F) -> BoxFuture<U, E>
where
    F: Future<Output = Result<U, E>> + Send + 'static,
{
    Box::pin(future)
}
#[cfg(feature = "native-current-funding")]
fn map_boxed_service<T, U, E, S>(
    inner: S,
) -> crate::util::MapFuture<S, fn(S::Future) -> BoxFuture<U, E>>
where
    S: Service<T, Response = U, Error = E> + Send + 'static,
    S::Future: Send + 'static,
{
    inner.map_future(box_response_future::<U, E, S::Future> as fn(S::Future) -> BoxFuture<U, E>)
}

impl<T, U, E> BoxService<T, U, E> {
    #[allow(missing_docs)]
    pub fn new<S>(inner: S) -> Self
    where
        S: Service<T, Response = U, Error = E> + Send + 'static,
        S::Future: Send + 'static,
    {
        // Original ordinary constructor and its generic API remain unchanged
        // in EVERY feature mode. Native quantity never changes these bounds.
        let inner: Box<dyn Service<T, Response = U, Error = E, Future = BoxFuture<U, E>> + Send> =
            Box::new(inner.map_future(|future| Box::pin(future) as BoxFuture<U, E>));
        let inner = SyncWrapper::new(inner);
        BoxService { inner }
    }

    /// Construct the explicitly selected static native source factory. This
    /// method creates no funding, base eligibility, source or native authority.
    /// The actual selected caller separately validates original ownership.
    #[cfg(feature = "native-current-funding")]
    pub fn new_source_named<S>(inner: S) -> Self
    where
        T: 'static,
        U: 'static,
        E: 'static,
        S: Service<T, Response = U, Error = E> + Send + 'static,
        S::Future: Send + 'static,
    {
        let inner: Box<dyn Service<T, Response = U, Error = E, Future = BoxFuture<U, E>> + Send> =
            Box::new(map_boxed_service(inner));
        Self {
            inner: SyncWrapper::new(inner),
        }
    }

    /// Exact actual private mapped service Box layout. Generic S describes
    /// quantity only: it selects no base, scope, account or source eligibility.
    /// The selected concrete Tonic/Host factory must separately prove its full
    /// captures/layers and genuine original payment before any native adoption.
    #[cfg(feature = "native-current-funding")]
    pub fn inner_requested_layout<S>() -> std::alloc::Layout
    where
        T: 'static,
        U: 'static,
        E: 'static,
        S: Service<T, Response = U, Error = E> + Send + 'static,
        S::Future: Send + 'static,
    {
        fn exact<S, M>(_source: fn(S) -> M) -> std::alloc::Layout {
            std::alloc::Layout::new::<M>()
        }
        exact(map_boxed_service::<T, U, E, S>)
    }
    /// Observe this SAME existing erased source Box's actual vtable layout.
    /// No constructor, allocation, payment or origin/source proof is created.
    #[cfg(feature = "native-current-funding")]
    pub fn actual_inner_requested_layout(&mut self) -> std::alloc::Layout {
        std::alloc::Layout::for_value(&**self.inner.get_mut())
    }

    /// Returns a [`Layer`] for wrapping a [`Service`] in a [`BoxService`]
    /// middleware.
    ///
    /// [`Layer`]: crate::Layer
    pub fn layer<S>() -> LayerFn<fn(S) -> Self>
    where
        S: Service<T, Response = U, Error = E> + Send + 'static,
        S::Future: Send + 'static,
    {
        layer_fn(Self::new)
    }
}

impl<T, U, E> Service<T> for BoxService<T, U, E> {
    type Response = U;
    type Error = E;
    type Future = BoxFuture<U, E>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), E>> {
        self.inner.get_mut().poll_ready(cx)
    }

    fn call(&mut self, request: T) -> BoxFuture<U, E> {
        self.inner.get_mut().call(request)
    }
}

impl<T, U, E> fmt::Debug for BoxService<T, U, E> {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        fmt.debug_struct("BoxService").finish()
    }
}

#[test]
fn is_sync() {
    fn assert_sync<T: Sync>() {}

    assert_sync::<BoxService<(), (), ()>>();
}

#[cfg(all(test, feature = "native-current-funding"))]
#[test]
fn source_mapped_service_layout_matches_actual_erased_box_not_guessed_inner_service() {
    #[derive(Clone)]
    struct Fixed([u8; 37]);
    impl Service<()> for Fixed {
        type Response = usize;
        type Error = ();
        type Future = std::future::Ready<Result<usize, ()>>;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
            Poll::Ready(Ok(()))
        }
        fn call(&mut self, _: ()) -> Self::Future {
            std::future::ready(Ok(self.0.len()))
        }
    }
    let expected = BoxService::<(), usize, ()>::inner_requested_layout::<Fixed>();
    let mut actual = BoxService::<(), usize, ()>::new_source_named(Fixed([0; 37]));
    assert_eq!(actual.actual_inner_requested_layout(), expected);
}

#[test]
fn ordinary_constructor_keeps_original_generic_lifetime_contract_in_every_feature_mode() {
    fn original_signature<T, U, E, S>(service: S) -> BoxService<T, U, E>
    where
        S: Service<T, Response = U, Error = E> + Send + 'static,
        S::Future: Send + 'static,
    {
        BoxService::new(service)
    }
    let service = crate::service_fn(|_: ()| std::future::ready(Ok::<_, ()>(())));
    let _ = original_signature(service);
}
