//! Private, same-build interface for an excluded dependency experiment.
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SessionUsability {
    Reusable,
    Discard,
}

/// Narrow same-build failure metadata for the registry. Only the safe message
/// crosses Tauri; this is not a wire error schema or public plugin SDK.
#[derive(Debug)]
pub struct AdapterFailure {
    safe_message: String,
    session_usability: SessionUsability,
}

impl AdapterFailure {
    pub fn reusable(message: impl Into<String>) -> Self {
        Self {
            safe_message: message.into(),
            session_usability: SessionUsability::Reusable,
        }
    }

    pub fn discard_session(message: impl Into<String>) -> Self {
        Self {
            safe_message: message.into(),
            session_usability: SessionUsability::Discard,
        }
    }

    pub fn discards_session(&self) -> bool {
        self.session_usability == SessionUsability::Discard
    }

    pub fn into_safe_message(self) -> String {
        self.safe_message
    }
}

impl std::fmt::Display for AdapterFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.safe_message)
    }
}

impl std::error::Error for AdapterFailure {}

impl From<String> for AdapterFailure {
    fn from(message: String) -> Self {
        Self::reusable(message)
    }
}

impl From<&str> for AdapterFailure {
    fn from(message: &str) -> Self {
        Self::reusable(message)
    }
}

pub type Result<T> = std::result::Result<T, AdapterFailure>;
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
