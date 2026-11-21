use std::sync::Arc;
#[cfg(feature = "hdfs-kerberos")]
use std::sync::Weak;

use crate::{
    Backend, LIST_DIRECTORY_ENVELOPE, NegotiatedProtection, OperationUsage, Reply, RequestScope,
    StorageAccess, StorageError, StorageFailure, StorageSessionHandle, StorageSessionKey,
    execute_call,
};

/// One successful explicit Check on an instance that does not serve regular work
/// until its owner admits the result against the current Connection Revision.
pub struct SessionCheck {
    candidate: Candidate,
    reply: Reply<NegotiatedProtection>,
    attempt: Option<u64>,
}

impl SessionCheck {
    pub fn reply(&self) -> &Reply<NegotiatedProtection> {
        &self.reply
    }

    /// The owner calls this only after verifying the current Connection key.
    pub fn promote(mut self) -> Result<StorageSessionHandle, StorageError> {
        let handle = self.candidate.handle.ok_or(StorageFailure::Revoked)?;
        self.candidate.storage.sessions.promote_check(
            handle,
            self.reply.value.authentication,
            self.attempt,
        )?;
        self.candidate.handle = None;
        Ok(handle)
    }
}

/// A failed Check with its accounted usage and any unconfirmed credential rejection.
#[derive(Debug)]
pub struct SessionCheckFailure {
    pub reason: StorageFailure,
    pub usage: OperationUsage,
    #[cfg(feature = "hdfs-kerberos")]
    rejection: Option<Box<RejectedHdfsCheck>>,
}

#[cfg(feature = "hdfs-kerberos")]
#[derive(Debug)]
struct RejectedHdfsCheck {
    registry: Weak<crate::session::Sessions>,
    key: StorageSessionKey,
    attempt: u64,
}

#[cfg(feature = "hdfs-kerberos")]
impl SessionCheckFailure {
    /// Apply an actual rejected Check once the Host confirms its original
    /// Window and selection. A newer authenticated decision supersedes it.
    pub fn confirm_hdfs_authentication_rejection(&mut self) -> bool {
        if let Some(rejection) = self.rejection.take()
            && let Some(registry) = rejection.registry.upgrade()
        {
            return registry.pause_hdfs_authentication(&rejection.key, rejection.attempt, None);
        }
        false
    }
}

impl From<StorageFailure> for SessionCheckFailure {
    fn from(reason: StorageFailure) -> Self {
        Self {
            reason,
            usage: OperationUsage::default(),
            #[cfg(feature = "hdfs-kerberos")]
            rejection: None,
        }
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
    ) -> Result<SessionCheck, SessionCheckFailure> {
        #[cfg(feature = "hdfs-kerberos")]
        let original = key.clone();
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
        #[cfg(feature = "hdfs-kerberos")]
        let sign_in = Arc::clone(&operation);
        let checked = self
            .dispatch(operation, None, move |operation, io| async move {
                execute_call(&io, async {
                    let sign_in = io.sign_in().await?;
                    operation.session.backend.check(io.clone(), &sign_in).await
                })
                .await
            })
            .await;
        #[cfg(feature = "hdfs-kerberos")]
        let attempt = sign_in.latest_sign_in();
        #[cfg(not(feature = "hdfs-kerberos"))]
        let attempt = None;
        let reply = checked.map_err(|error| SessionCheckFailure {
            #[cfg(feature = "hdfs-kerberos")]
            rejection: attempt
                .filter(|_| {
                    matches!(
                        &error.reason,
                        StorageFailure::Unauthorized {
                            method_mismatch: false
                        }
                    )
                })
                .map(|attempt| {
                    Box::new(RejectedHdfsCheck {
                        registry: Arc::downgrade(&self.sessions),
                        key: original,
                        attempt,
                    })
                }),
            reason: error.reason,
            usage: error.usage,
        })?;
        self.finish_operation(id);
        Ok(SessionCheck {
            candidate,
            reply,
            attempt,
        })
    }
}
