//! Actual existing inherited-IO connector as a named source type. This is not a
//! new connection, FD, account, issuer or structural eligibility token.
use super::{ConnectorCounts, CountedIo};
use hyper_util::rt::TokioIo;
use std::{
    future::{self, Ready},
    io,
    sync::atomic::Ordering,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::net::UnixStream;
use tonic::codegen::http::Uri;
use tower::Service;

pub(super) struct NativeInheritedConnector {
    stream: Arc<Mutex<Option<UnixStream>>>,
    counts: Arc<ConnectorCounts>,
}
impl NativeInheritedConnector {
    pub(super) fn new(
        stream: Arc<Mutex<Option<UnixStream>>>,
        counts: Arc<ConnectorCounts>,
    ) -> Self {
        Self { stream, counts }
    }
}
impl Service<Uri> for NativeInheritedConnector {
    type Response = TokioIo<CountedIo<UnixStream>>;
    type Error = io::Error;
    type Future = Ready<Result<Self::Response, Self::Error>>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, _: Uri) -> Self::Future {
        // Exactly the old service_fn closure's timing: one slot take, then
        // increment the SAME counts only on success, before returning its
        // already-ready future. No replacement/reopen path is introduced.
        let result = self
            .stream
            .lock()
            .map_err(|_| io::Error::other("connector lock poisoned"))
            .and_then(|mut slot| {
                slot.take().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotConnected,
                        "inherited stream consumed; replacement disabled",
                    )
                })
            });
        if result.is_ok() {
            self.counts.supplied.fetch_add(1, Ordering::Relaxed);
        }
        let wire_counts = self.counts.clone();
        future::ready(result.map(|stream| {
            TokioIo::new(CountedIo {
                stream,
                counts: wire_counts,
            })
        }))
    }
}
