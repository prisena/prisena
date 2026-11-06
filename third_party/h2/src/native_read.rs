//! Same actual connection/stream original lookup BEFORE payload/HPACK allocation.
//! No callback, scope link or raw header creates current/Source/Ready authority.
use bytes::native_funding::ScopeRef;
use std::{fmt, sync::Arc};

/// Fixed refusal before native frame payload or HPACK constructors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeCurrentReadError;

/// Actual existing same-connection registry, installed before reader polling.
///
/// # Safety
/// Implementation must bind the genuine original current by this actual
/// connection and literal nine-byte frame header, never first-pending/body echo.
/// Returned scope is already genuine, prepaid and closed-source-qualified. The
/// existing actual registry/control backing needs its own original adoption and
/// physical outer-owner/reap policy. Unknown/replayed/unbound streams refuse.
pub unsafe trait NativeCurrentReadResolver: Send + Sync + 'static {
    /// No payload copy, HPACK or header object has occurred for this frame.
    fn before_frame(&self, header: &[u8; 9]) -> Result<Option<ScopeRef>, NativeCurrentReadError>;
    /// Independently expected server response payer from the SAME actual
    /// already-bound stream. Header metadata cannot select its own payer.
    fn expected_write_scope(&self, _actual_stream_id: u32) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
    /// Literal full protobuf message, still before decoder-owned construction.
    /// A resolver without the actual raw-body binding must remain unavailable.
    fn before_raw_message(&self, _actual_stream_id: u32, _raw: &[u8]) -> Result<(), NativeCurrentReadError> {
        Err(NativeCurrentReadError)
    }
}
/// Opaque clone of an EXISTING actual registry Arc; construction allocates no
/// carrier Arc. Its real outer lifetime remains independently accounted.
#[derive(Clone)]
pub struct NativeCurrentReadHook(Arc<dyn NativeCurrentReadResolver>);
impl NativeCurrentReadHook {
    /// # Safety
    /// The same actual registry/control Arc is original-paid/adopted before
    /// native use. No new account or raw/Weak ownership may escape this wrapper.
    pub unsafe fn from_existing_registry(registry: Arc<dyn NativeCurrentReadResolver>) -> Self {
        Self(registry)
    }
    pub(crate) fn expected_write_scope(&self, stream_id: u32) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        self.0.expected_write_scope(stream_id)
    }
    pub(crate) fn before_frame(&self, header: &[u8; 9]) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        self.0.before_frame(header)
    }
}
impl fmt::Debug for NativeCurrentReadHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentReadHook").finish_non_exhaustive()
    }
}

/// Actual same-connection/stream binding retained into the raw message decoder.
/// Fields are private; only this source constructs it from a selected frame.
#[derive(Clone, Debug)]
pub struct NativeCurrentReadBinding {
    hook: NativeCurrentReadHook,
    scope: ScopeRef,
    stream_id: u32,
}
impl NativeCurrentReadBinding {
    pub(crate) fn from_frame(hook: NativeCurrentReadHook, scope: ScopeRef, stream_id: u32) -> Self {
        Self { hook, scope, stream_id }
    }
    /// The SAME original source scope, with no new issuer/carrier allocation.
    pub fn physical_scope(&self) -> ScopeRef { self.scope.clone() }
    /// Validate original raw bytes exactly once before Prost-owned fields.
    pub fn before_raw_message(&self, raw: &[u8]) -> Result<(), NativeCurrentReadError> {
        self.hook.0.before_raw_message(self.stream_id, raw)
    }
}
