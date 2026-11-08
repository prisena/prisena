use crate::transport::channel::BoxFuture;
use hyper_util::rt::TokioExecutor;
use std::{future::Future, sync::Arc};

pub(crate) use hyper::rt::Executor;

#[derive(Clone)]
pub(crate) struct SharedExec {
    inner: Arc<dyn Executor<BoxFuture<'static, ()>> + Send + Sync + 'static>,
    // Set ONLY by this source-owned default constructor, never generic E type/layout.
    native_default_tokio: bool,
}

impl SharedExec {
    pub(crate) fn new<E>(exec: E) -> Self
    where
        E: Executor<BoxFuture<'static, ()>> + Send + Sync + 'static,
    {
        Self {
            inner: Arc::new(exec),
            native_default_tokio: false,
        }
    }

    pub(crate) fn is_native_default_tokio(&self) -> bool { self.native_default_tokio }

    pub(crate) fn tokio() -> Self {
        Self { inner: Arc::new(TokioExecutor::new()), native_default_tokio: true }
    }
}

impl<F> Executor<F> for SharedExec
where
    F: Future<Output = ()> + Send + 'static,
{
    fn execute(&self, fut: F) {
        self.inner.execute(Box::pin(fut))
    }
}
