//! Closed native retirement evidence for retained source loans.
//!
//! Source release is constructed only by the independent original native
//! subscription, after actual Submit-ACK binding and complete source matching.
//! The sole Format Worker process-waiter proof still has no constructor; EOF,
//! PID/epoch text, generic JobAck and session-id cleanup cannot produce it.
//! No decoder, Default or Clone is provided for either opaque fact.

pub struct AuthenticatedSourceReleased {
    source_reference: crate::operation::retirement::NativeId,
    worker_epoch: crate::operation::retirement::NativeId,
    source_readiness: [u8; 32],
    release_nonce: [u8; 32],
}
impl AuthenticatedSourceReleased {
    pub(crate) fn from_native_subscription(
        source_reference: crate::operation::retirement::NativeId,
        worker_epoch: crate::operation::retirement::NativeId,
        source_readiness: [u8; 32],
        release_nonce: [u8; 32],
    ) -> Self {
        Self {
            source_reference,
            worker_epoch,
            source_readiness,
            release_nonce,
        }
    }
    pub fn source_reference(&self) -> &str {
        self.source_reference.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.worker_epoch.get()
    }
    pub fn source_readiness(&self) -> &[u8; 32] {
        &self.source_readiness
    }
    pub fn release_nonce(&self) -> &[u8; 32] {
        &self.release_nonce
    }
}

pub struct ActualFormatWorkerEpochReaped {
    worker_epoch: crate::operation::retirement::NativeId,
}
impl ActualFormatWorkerEpochReaped {
    pub(crate) fn from_native_subscription(
        worker_epoch: crate::operation::retirement::NativeId,
    ) -> Self {
        Self { worker_epoch }
    }
    pub fn worker_epoch(&self) -> &str {
        self.worker_epoch.get()
    }
}
