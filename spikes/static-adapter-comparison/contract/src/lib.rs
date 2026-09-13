//! Private, same-build interface for an excluded dependency experiment.
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

pub type Result<T> = std::result::Result<T, String>;
pub type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub format: String,
    pub operation: String,
    pub session_id: Option<String>,
    pub arguments: Value,
}

pub trait Session: Send + Sync {
    fn dispatch<'a>(&'a self, operation: &'a str, arguments: Value) -> Reply<'a, Value>;
}
pub trait Factory: Send + Sync {
    fn format(&self) -> &'static str;
    /// The source is supplied by the native harness at construction, never by
    /// an IPC argument. The adapter returns only after its leaf seals capture.
    fn open(&self, source: PathBuf) -> Reply<'_, Arc<dyn Session>>;
}
