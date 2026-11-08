//! Future types for the [`Buffer`] middleware.
//!
//! [`Buffer`]: crate::buffer::Buffer

use super::{error::Closed, message};
use pin_project_lite::pin_project;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, ready},
};

pin_project! {
    /// Future that completes when the buffered service eventually services the submitted request.
    #[derive(Debug)]
    pub struct ResponseFuture<T> {
        #[pin]
        state: ResponseState<T>,
    }
}

pin_project! {
    #[project = ResponseStateProj]
    #[derive(Debug)]
    enum ResponseState<T> {
        Failed {
            error: Option<crate::BoxError>,
        },
        Rx {
            #[pin]
            rx: message::Rx<T>,
        },
        Poll {
            #[pin]
            fut: T,
        },
    }
}

impl<T> ResponseFuture<T> {
    pub(crate) fn new(rx: message::Rx<T>) -> Self {
        ResponseFuture {
            state: ResponseState::Rx { rx },
        }
    }

    pub(crate) fn failed(err: crate::BoxError) -> Self {
        ResponseFuture {
            state: ResponseState::Failed { error: Some(err) },
        }
    }
}

impl<F, T, E> Future for ResponseFuture<F>
where
    F: Future<Output = Result<T, E>>,
    E: Into<crate::BoxError>,
{
    type Output = Result<T, crate::BoxError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut this = self.project();

        loop {
            match this.state.as_mut().project() {
                ResponseStateProj::Failed { error } => {
                    return Poll::Ready(Err(error.take().expect("polled after error")));
                }
                ResponseStateProj::Rx { rx } => match ready!(rx.poll(cx)) {
                    Ok(Ok(fut)) => this.state.set(ResponseState::Poll { fut }),
                    Ok(Err(e)) => {
                        #[cfg(feature = "native-current-funding")]
                        if e.is_native() {
                            // The generic ordinary path cannot allocate a new
                            // Box<ServiceError> carrying a funded native alias.
                            drop(e);
                            return Poll::Ready(Err(Closed::new().into()));
                        }
                        return Poll::Ready(Err(e.into()));
                    }
                    Err(_) => return Poll::Ready(Err(Closed::new().into())),
                },
                ResponseStateProj::Poll { fut } => return fut.poll(cx).map_err(Into::into),
            }
        }
    }
}

#[cfg(feature = "native-current-funding")]
pin_project! {
    /// Fixed native response path. Errors are carried by value through the
    /// SAME queue/reply Cell; no implicit ServiceError.into() Box is created.
    #[derive(Debug)]
    pub struct NativeResponseFuture<T> {
        #[pin]
        state: NativeResponseState<T>,
    }
}
#[cfg(feature = "native-current-funding")]
pin_project! {
    #[project = NativeResponseStateProj]
    #[derive(Debug)]
    enum NativeResponseState<T> {
        Rx { #[pin] rx: message::Rx<T> },
        Poll { #[pin] fut: T },
    }
}
#[cfg(feature = "native-current-funding")]
impl<T> NativeResponseFuture<T> {
    pub(crate) fn new(rx: message::Rx<T>) -> Self {
        Self {
            state: NativeResponseState::Rx { rx },
        }
    }
}
#[cfg(feature = "native-current-funding")]
impl<F, T> Future for NativeResponseFuture<F>
where
    F: Future<Output = Result<T, super::NativeOwnedError>>,
{
    type Output = Result<T, super::NativeOwnedError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut this = self.project();
        loop {
            match this.state.as_mut().project() {
                NativeResponseStateProj::Rx { rx } => match ready!(rx.poll(cx)) {
                    Ok(Ok(fut)) => this.state.set(NativeResponseState::Poll { fut }),
                    Ok(Err(error)) => {
                        let error = match error.try_into_native() {
                            Ok(error) => error,
                            Err(ordinary) => {
                                // An old ordinary sticky alias cannot be
                                // relabelled or converted into a native Box.
                                drop(ordinary);
                                super::NativeOwnedError::refused(
                                    bytes::native_funding::Error::ScopeMismatch,
                                )
                            }
                        };
                        return Poll::Ready(Err(error));
                    }
                    Err(_) => return Poll::Ready(Err(super::NativeOwnedError::closed())),
                },
                NativeResponseStateProj::Poll { fut } => return fut.poll(cx),
            }
        }
    }
}

#[cfg(feature = "native-current-funding")]
pin_project! {
    /// Source-owned same-reply stage. It transfers actual F without polling F,
    /// imposing an Error conversion, allocating, or opening another queue.
    #[derive(Debug)]
    pub struct NativeReplyFuture<F> { #[pin] rx: message::Rx<F> }
}
#[cfg(feature = "native-current-funding")]
impl<F> NativeReplyFuture<F> {
    pub(crate) fn new(rx: message::Rx<F>) -> Self {
        Self { rx }
    }
}
#[cfg(feature = "native-current-funding")]
impl<F> Future for NativeReplyFuture<F> {
    type Output = Result<F, super::NativeOwnedError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match ready!(self.project().rx.poll(cx)) {
            Ok(Ok(future)) => Poll::Ready(Ok(future)),
            Ok(Err(error)) => Poll::Ready(Err(match error.try_into_native() {
                Ok(error) => error,
                Err(ordinary) => {
                    drop(ordinary);
                    super::NativeOwnedError::refused(bytes::native_funding::Error::ScopeMismatch)
                }
            })),
            Err(_) => Poll::Ready(Err(super::NativeOwnedError::closed())),
        }
    }
}
