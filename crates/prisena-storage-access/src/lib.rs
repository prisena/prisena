//! The Host's engine-free interface for bounded remote storage operations.

mod admission;
mod budget;
mod check;
mod contract;
mod session;

pub mod capture;
#[cfg(feature = "ftps")]
pub mod ftps;
#[cfg(feature = "hdfs")]
pub mod hdfs;
#[cfg(any(test, feature = "loopback"))]
pub mod loopback;
#[cfg(feature = "s3")]
pub mod s3;
#[cfg(feature = "sftp")]
pub mod sftp;

#[cfg(test)]
mod tests;

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::runtime::{Builder, Handle, Runtime};

use budget::{RangeScheduler, SignInLimiter};
use session::{Operation, Sessions, VaultAdmission};

pub use admission::CallAdmission;
#[cfg(feature = "sftp")]
pub use budget::CAPTURE_COPY_ENVELOPE;
pub use budget::{
    ByteAllowance, IoContext, JOB_ACTIVE_RANGES, JOB_QUEUED_RANGES, JOB_RANGE_BUFFER_BYTES,
    LIST_DIRECTORY_ENVELOPE, LIVE_READ_ENVELOPE, MAX_RANGE_BYTES, OPEN_ENVELOPE, OperationEnvelope,
    PHYSICAL_READ_ENVELOPE, PROCESS_ACTIVE_RANGES, PROCESS_QUEUED_RANGES,
    PROCESS_RANGE_BUFFER_BYTES, QUERY_ENVELOPE, RangeBytes, RangeReply, SIGN_IN_WINDOW,
    SIGN_INS_PER_CONNECTION, SignInPermit,
};
pub use check::{SessionCheck, SessionCheckFailure};
pub use contract::*;

const IO_THREADS: usize = 2;
const BLOCKING_IO_THREADS: usize = 4;
pub const SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(600);

static HANDLE_IDS: AtomicU64 = AtomicU64::new(0);

/// Create one layer for the Host process. All access through it shares the
/// process limits and its dedicated I/O runtime.
pub struct StorageAccess {
    runtime: Option<Runtime>,
    handle: Handle,
    sessions: Arc<Sessions>,
    ranges: Arc<RangeScheduler>,
    sign_ins: Arc<SignInLimiter>,
    idle_timeout: Duration,
    #[cfg(feature = "hdfs-kerberos")]
    hdfs_keytabs: std::sync::OnceLock<Arc<dyn hdfs::HdfsKeytabSource>>,
    #[cfg(feature = "s3")]
    s3_credentials: std::sync::OnceLock<Arc<dyn s3::S3CredentialSource>>,
}

impl StorageAccess {
    pub fn new() -> std::io::Result<Self> {
        Self::with_idle_timeout(SESSION_IDLE_TIMEOUT)
    }

    fn with_idle_timeout(idle_timeout: Duration) -> std::io::Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(IO_THREADS)
            .max_blocking_threads(BLOCKING_IO_THREADS)
            .thread_name("prisena-storage-io")
            .enable_all()
            .build()?;
        Ok(Self {
            handle: runtime.handle().clone(),
            runtime: Some(runtime),
            sessions: Arc::default(),
            ranges: Arc::default(),
            sign_ins: Arc::default(),
            idle_timeout,
            #[cfg(feature = "hdfs-kerberos")]
            hdfs_keytabs: std::sync::OnceLock::new(),
            #[cfg(feature = "s3")]
            s3_credentials: std::sync::OnceLock::new(),
        })
    }

    /// Reuse an active instance for the caller's authorized Connection key or
    /// create one on demand. The factory constructs only in-memory state.
    pub fn session<B: Backend>(
        &self,
        key: StorageSessionKey,
        make_backend: impl FnOnce() -> B,
    ) -> Result<StorageSessionHandle, StorageError> {
        Ok(self.sessions.get_or_create(
            &self.handle,
            key,
            make_backend,
            self.idle_timeout,
            VaultAdmission::Required,
        )?)
    }

    pub fn session_key(
        &self,
        handle: StorageSessionHandle,
    ) -> Result<StorageSessionKey, StorageError> {
        self.sessions
            .key(handle)
            .ok_or_else(|| StorageFailure::Revoked.into())
    }

    /// Start the frozen envelope's clock. All calls with this operation ID
    /// share its counters and may only address this session instance.
    pub fn begin_operation(
        &self,
        session: StorageSessionHandle,
        envelope: OperationEnvelope,
        caller_deadline: Option<Instant>,
    ) -> Result<OperationId, StorageError> {
        Ok(self.sessions.begin(
            &self.handle,
            session,
            envelope,
            caller_deadline,
            self.idle_timeout,
            false,
        )?)
    }

    /// Retire an operation once its work is complete. A racing call is canceled.
    pub fn finish_operation(&self, operation: OperationId) {
        self.sessions.finish(operation);
    }

    pub fn cancel_operation(&self, operation: OperationId) {
        self.sessions.end(operation, StorageFailure::Canceled);
    }

    /// Vault Lock drains credential-bearing instances, including a provisional Check.
    /// Operations already admitted retain their original scope until retirement.
    pub fn set_vault_locked(&self, locked: bool) {
        self.sessions.set_vault_locked(locked);
    }

    /// An indeterminate native Settings commit revokes remote authority until restart.
    #[cfg(feature = "hdfs-kerberos")]
    pub fn revoke_settings_authority(&self) {
        self.sessions.revoke_settings_authority();
    }

    /// Fence new work and sign-ins on an existing session while admitted
    /// operations drain. Core owns permission to reuse the Connection's key.
    pub fn drain_session(&self, session: StorageSessionHandle) {
        self.sessions.drain(session);
    }

    pub fn drain_session_key(&self, key: &StorageSessionKey) {
        self.sessions.drain_key(key);
    }

    pub fn revoke_session(&self, session: StorageSessionHandle) {
        self.sessions.close(session, StorageFailure::Revoked);
    }

    pub fn invalidate_trust(&self, session: StorageSessionHandle) {
        self.sessions.close(session, StorageFailure::TrustChanged);
    }

    /// Retire every instance of this exact key, including draining instances.
    pub fn revoke_session_key(&self, key: &StorageSessionKey) {
        self.sessions.close_key(key, StorageFailure::Revoked);
    }

    /// Revoke a deleted Connection's sessions, including earlier revisions.
    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub fn revoke_connection(&self, connection: &str) {
        self.sessions.revoke_connection(connection);
    }

    #[cfg(feature = "s3")]
    pub fn revoke_credential_binding(&self, connection: &str, binding: &str) {
        self.sessions.revoke_credential_binding(connection, binding);
    }

    /// Retire the former Binding's authentication decision after replacement.
    #[cfg(feature = "hdfs-kerberos")]
    pub fn forget_replaced_hdfs_binding(&self, old: &StorageSessionKey) {
        self.sessions.forget_hdfs_authentication(old);
    }

    pub fn invalidate_trust_for_key(&self, key: &StorageSessionKey) {
        self.sessions.close_key(key, StorageFailure::TrustChanged);
    }

    /// The protection observed by this exact HDFS operation while it is live.
    #[cfg(feature = "hdfs")]
    pub fn hdfs_operation_protection(
        &self,
        scope: RequestScope,
    ) -> Result<Option<NegotiatedProtection>, StorageError> {
        let operation = self.sessions.operation(scope)?;
        Ok(operation
            .hdfs
            .get()
            .and_then(hdfs::OperationState::protection))
    }

    /// Read the live expiry of the ticket group pinned by the original file
    /// observation, including while a Worker holds no active range call.
    #[cfg(feature = "hdfs-kerberos")]
    pub fn hdfs_operation_read_ticket_deadline(
        &self,
        scope: RequestScope,
    ) -> Result<Option<std::time::Instant>, StorageError> {
        let operation = self.sessions.operation(scope)?;
        match operation.hdfs.get() {
            Some(state) => state.read_ticket_deadline().map_err(StorageError::from),
            None => Ok(None),
        }
    }

    pub async fn list(&self, request: ListRequest) -> Result<ListReply, StorageError> {
        self.list_with_admission(request, None).await
    }

    pub async fn list_with_admission(
        &self,
        request: ListRequest,
        admission: Option<CallAdmission>,
    ) -> Result<ListReply, StorageError> {
        if request.max_entries == 0 || request.max_entries > MAX_DIRECTORY_ENTRIES {
            return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries).into());
        }
        if request
            .continuation
            .as_ref()
            .is_some_and(|cursor| !cursor.matches(&request))
        {
            return Err(StorageFailure::Protocol.into());
        }
        let operation = self.sessions.operation(request.scope)?;
        self.dispatch(operation, admission, move |operation, io| async move {
            let max_entries = request.max_entries as usize;
            let reply =
                execute_call(&io, operation.session.backend.list(request, io.clone())).await?;
            if reply.entries.len() > max_entries {
                return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
            }
            Ok(reply)
        })
        .await
    }

    pub async fn stat(&self, request: StatRequest) -> Result<StatReply, StorageError> {
        self.stat_with_admission(request, None).await
    }

    pub async fn stat_with_admission(
        &self,
        request: StatRequest,
        admission: Option<CallAdmission>,
    ) -> Result<StatReply, StorageError> {
        let operation = self.sessions.operation(request.scope)?;
        self.dispatch(operation, admission, move |operation, io| async move {
            let kind = request.kind;
            let reply =
                execute_call(&io, operation.session.backend.stat(request, io.clone())).await?;
            if kind == StatKind::FileWitness
                && (reply.kind != EntryKind::File || reply.witness.is_none())
            {
                return Err(StorageFailure::Protocol);
            }
            Ok(reply)
        })
        .await
    }

    pub async fn read_range(&self, request: ReadRangeRequest) -> Result<RangeReply, StorageError> {
        let length = request.length;
        if length == 0 || length > MAX_RANGE_BYTES {
            return Err(StorageFailure::Limit(LimitAxis::RangeLength).into());
        }
        if request
            .offset
            .checked_add(u64::from(length))
            .is_none_or(|end| end > request.file.witness.file_len())
        {
            return Err(StorageFailure::Protocol.into());
        }
        let operation = self.sessions.operation(request.scope)?;
        operation.budget.check_range(length)?;
        let reserved_bytes = request.file.witness.range_buffer_bytes(length);
        // Account for waiting reads before enqueuing backend tasks on the runtime.
        let slot = tokio::select! {
            biased;
            _ = operation.stopped.cancelled() => {
                return Err(operation.stop_reason().unwrap_or(StorageFailure::Canceled).into());
            }
            slot = self.ranges.take(&operation.ranges, reserved_bytes) => slot?,
        };
        self.dispatch(operation, None, move |operation, io| async move {
            let reply = execute_call(
                &io,
                operation.session.backend.read_range(request, io.clone()),
            )
            .await?;
            if reply.len() != length as usize {
                return Err(StorageFailure::Protocol);
            }
            Ok(RangeBytes::new(reply, slot))
        })
        .await
    }

    async fn dispatch<T, F, Work>(
        &self,
        operation: Arc<Operation>,
        admission: Option<CallAdmission>,
        run: F,
    ) -> Result<Reply<T>, StorageError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Operation>, IoContext) -> Work + Send + 'static,
        Work: Future<Output = Result<T, StorageFailure>> + Send + 'static,
    {
        let mut call = operation.begin_call()?;
        let canceled = operation.stopped.child_token();
        let _cancel_on_drop = canceled.clone().drop_guard();
        let io = IoContext::new(
            operation.clone(),
            canceled,
            self.sign_ins.clone(),
            admission,
        );
        let task_io = io.clone();
        let reply = self
            .handle
            .spawn(async move {
                task_io.checkpoint()?;
                let result = run(operation, task_io.clone()).await;
                if result.is_ok() {
                    call.succeed();
                }
                let usage = task_io.usage();
                result
                    .map(|value| Reply {
                        value,
                        usage,
                        negotiated_protection: task_io.negotiated_protection(),
                    })
                    .map_err(|reason| StorageError { reason, usage })
            })
            .await
            .map_err(|_| StorageFailure::Internal)??;
        // Completion on the I/O runtime and delivery to the caller can race
        // with a revocation, trust change, cancellation or deadline.
        io.checkpoint().map_err(|reason| StorageError {
            reason,
            usage: reply.usage,
        })?;
        Ok(reply)
    }
}

async fn execute_call<T>(
    io: &IoContext,
    work: impl Future<Output = Result<T, StorageFailure>>,
) -> Result<T, StorageFailure> {
    let result = tokio::select! {
        biased;
        reason = io.stopped() => Err(reason),
        result = work => result,
    };
    io.drain_tasks().await;
    io.checkpoint()?;
    result
}

impl Drop for StorageAccess {
    fn drop(&mut self) {
        self.sessions.shutdown();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn next_id() -> Result<u64, StorageFailure> {
    HANDLE_IDS
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .map(|previous| previous + 1)
        .map_err(|_| StorageFailure::Internal)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
