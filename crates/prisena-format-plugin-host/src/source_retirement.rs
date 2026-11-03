//! Closed native retirement evidence for retained source loans.
//!
//! There is deliberately no constructor, decoder, Default or Clone here yet.
//! HD13b must connect the authenticated original Host Job/source channel and
//! the actual sole Format Worker process waiter respectively. A Source frame,
//! epoch/nonce echo, generic JobAck or session-id release thread cannot create
//! either proof. Until those real constructors exist the corresponding remote
//! source retirement entrance remains closed.

pub struct AuthenticatedSourceReleased {
    source_reference: String,
    worker_epoch: String,
    source_readiness: [u8; 32],
    release_nonce: [u8; 32],
}
impl AuthenticatedSourceReleased {
    pub fn source_reference(&self) -> &str {
        &self.source_reference
    }
    pub fn worker_epoch(&self) -> &str {
        &self.worker_epoch
    }
    pub fn source_readiness(&self) -> &[u8; 32] {
        &self.source_readiness
    }
    pub fn release_nonce(&self) -> &[u8; 32] {
        &self.release_nonce
    }
}

pub struct ActualFormatWorkerEpochReaped {
    worker_epoch: String,
}
impl ActualFormatWorkerEpochReaped {
    pub fn worker_epoch(&self) -> &str {
        &self.worker_epoch
    }
}
