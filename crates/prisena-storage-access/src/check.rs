use std::sync::Arc;

use crate::{
    Backend, LIST_DIRECTORY_ENVELOPE, NegotiatedProtection, Reply, RequestScope, StorageAccess,
    StorageError, StorageFailure, StorageSessionHandle, StorageSessionKey, execute_call,
};

/// One successful explicit Check on an instance that does not serve regular work
/// until its owner admits the result against the current Connection Revision.
pub struct SessionCheck {
    candidate: Candidate,
    reply: Reply<NegotiatedProtection>,
}

impl SessionCheck {
    pub fn reply(&self) -> &Reply<NegotiatedProtection> {
        &self.reply
    }

    /// The owner calls this only after verifying the current Connection key.
    pub fn promote(mut self) -> Result<StorageSessionHandle, StorageError> {
        let handle = self.candidate.handle.ok_or(StorageFailure::Revoked)?;
        self.candidate
            .storage
            .sessions
            .promote_check(handle, self.reply.value.authentication)?;
        self.candidate.handle = None;
        Ok(handle)
    }
}

struct Candidate {
    storage: Arc<StorageAccess>,
    handle: Option<StorageSessionHandle>,
}

impl Drop for Candidate {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.storage
                .sessions
                .close(handle, StorageFailure::Canceled);
        }
    }
}

impl StorageAccess {
    /// Check a fresh instance beside the current one, using the same key's
    /// sign-in bounds. Failure or cancellation drops the provisional instance.
    pub async fn check_candidate<B: Backend>(
        self: &Arc<Self>,
        key: StorageSessionKey,
        backend: B,
    ) -> Result<SessionCheck, StorageError> {
        let session = self
            .sessions
            .create_check(&self.handle, key, backend, self.idle_timeout)?;
        let candidate = Candidate {
            storage: Arc::clone(self),
            handle: Some(session),
        };
        let id = self.sessions.begin(
            &self.handle,
            session,
            LIST_DIRECTORY_ENVELOPE,
            None,
            self.idle_timeout,
            true,
        )?;
        let operation = self.sessions.operation(RequestScope {
            session,
            operation: id,
        })?;
        let reply = self
            .dispatch(operation, None, move |operation, io| async move {
                execute_call(&io, async {
                    let sign_in = io.sign_in().await?;
                    operation.session.backend.check(io.clone(), &sign_in).await
                })
                .await
            })
            .await?;
        self.finish_operation(id);
        Ok(SessionCheck { candidate, reply })
    }
}
