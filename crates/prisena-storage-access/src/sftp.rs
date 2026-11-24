//! SFTP operations over one disposable SSH connection per Storage Operation.

mod admission;
mod channel;
mod copy;
mod credential;
mod socket;
mod transport;
mod trust;
mod wire;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::sync::Arc;

use crate::{
    Backend, BackendFuture, CallAdmission, DirectoryBatch, EntryKind, EntryObservation, EntryStat,
    IoContext, LimitAxis, ListReply, ListRequest, ReadRangeRequest, RemoteEntryAttributes,
    RemoteLocator, Reply, RequestScope, StatKind, StatRequest, StorageAccess, StorageError,
    StorageFailure, StorageSessionHandle, StorageSessionKey,
};

use channel::{Frame, SftpChannel, wire_failure};
use wire::Attrs;

pub use admission::{SftpBrowseAdmission, SftpBrowseStep, SftpBrowseTicket};
pub use copy::{SftpCopy, SftpCopyRequest, SftpFileStamp};
pub use credential::{
    MAX_PRIVATE_KEY_TEXT, MAX_SECRET_TEXT, SftpKeyHeader, SftpKeyImportError, SftpSecret,
    inspect_sftp_key, sftp_key_needs_passphrase,
};
pub use trust::{HostKeyDecision, HostKeyPin, ObservedHostKey};

// Keep requests for INIT, OPENDIR and CLOSE inside the 64-call directory
// envelope. The channel never carries a second outstanding request.
const MAX_DIRECTORY_BATCHES: u8 = 60;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SftpEndpoint {
    host: String,
    port: u16,
    username: String,
}

impl SftpEndpoint {
    pub fn new(host: String, port: u16, username: String) -> Result<Self, StorageFailure> {
        if !(1..=253).contains(&host.len())
            || !host.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':')
            })
            || port == 0
            || !(1..=128).contains(&username.len())
            || username.starts_with('-')
            || !username.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'@' | b'\\')
            })
        {
            return Err(StorageFailure::UnsupportedConfiguration);
        }
        Ok(Self {
            host,
            port,
            username,
        })
    }
}

/// The native owner resolves the original Revision, Credential Binding and
/// trust epoch for each operation. Neither the Session nor the Driver keeps
/// the borrowed secret or an authenticated connection between operations.
pub trait SftpBindingSource: Send + Sync + 'static {
    fn acquire(&self, key: &StorageSessionKey) -> Result<SftpSecret, StorageFailure>;

    /// Recheck the exact Binding after waiting for the sign-in slot.
    fn authorize_connect(&self, key: &StorageSessionKey) -> Result<(), StorageFailure>;

    fn observe_host_key(
        &self,
        key: &StorageSessionKey,
        observed: ObservedHostKey,
        decision: HostKeyDecision,
    ) -> Result<(), StorageFailure>;
}

impl StorageAccess {
    pub fn sftp_session(
        &self,
        key: StorageSessionKey,
        endpoint: SftpEndpoint,
        pin: Option<HostKeyPin>,
        source: Arc<dyn SftpBindingSource>,
    ) -> Result<StorageSessionHandle, StorageError> {
        Ok(self.sessions.get_or_create(
            &self.handle,
            key,
            || SftpBackend {
                endpoint,
                pin,
                source,
            },
            self.idle_timeout,
            crate::session::VaultAdmission::Sftp,
        )?)
    }

    /// Borrow one credential for this operation before the Browser admits
    /// its Directory Slice. The credential belongs to the Storage Operation.
    pub async fn prepare_sftp_operation(&self, scope: RequestScope) -> Result<(), StorageError> {
        let operation = self.sessions.operation(scope)?;
        self.dispatch(operation, None, |operation, io| async move {
            crate::execute_call(
                &io,
                operation.session.backend.prepare_credentials(io.clone()),
            )
            .await
        })
        .await
        .map(|_| ())
    }

    pub async fn list_sftp_observed(
        &self,
        request: ListRequest,
        dispatch: CallAdmission,
        admission: Arc<dyn SftpBrowseAdmission>,
    ) -> Result<ListReply, StorageError> {
        if request.max_entries == 0 || request.max_entries > crate::MAX_DIRECTORY_ENTRIES {
            return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries).into());
        }
        if request.continuation.is_some() {
            return Err(StorageFailure::Protocol.into());
        }
        let operation = self.sessions.operation(request.scope)?;
        self.dispatch(
            operation,
            Some(dispatch),
            move |operation, mut io| async move {
                io.sftp_admission = Some(admission);
                let maximum = request.max_entries as usize;
                let batch =
                    crate::execute_call(&io, operation.session.backend.list(request, io.clone()))
                        .await?;
                if batch.entries.len() > maximum {
                    return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
                }
                Ok(batch)
            },
        )
        .await
    }

    pub async fn copy_sftp(
        &self,
        request: SftpCopyRequest,
    ) -> Result<Reply<SftpCopy>, StorageError> {
        let operation = self.sessions.operation(request.scope)?;
        self.dispatch(operation, None, move |operation, mut io| async move {
            // Keep the capture slot alive across reads and any blocking
            // writer or resolver still exiting after cancellation.
            let _destination = Arc::clone(&request.destination);
            io.sftp_copy = true;
            let result = operation
                .session
                .backend
                .copy_sftp(request, io.clone())
                .await;
            io.drain_tasks().await;
            io.checkpoint()?;
            result
        })
        .await
    }
}

#[derive(Default)]
pub(crate) enum OperationCredentials {
    #[default]
    Unprepared,
    Prepared(SftpSecret),
    Consumed,
}

struct SftpBackend {
    endpoint: SftpEndpoint,
    pin: Option<HostKeyPin>,
    source: Arc<dyn SftpBindingSource>,
}

impl Backend for SftpBackend {
    fn copy_sftp(&self, request: SftpCopyRequest, io: IoContext) -> BackendFuture<'_, SftpCopy> {
        Box::pin(async move { self.copy(request, &io).await })
    }

    fn prepare_credentials(&self, io: IoContext) -> BackendFuture<'_, ()> {
        Box::pin(async move {
            let mut state = io.sftp_credentials().lock().await;
            match &*state {
                OperationCredentials::Unprepared => {
                    *state = OperationCredentials::Prepared(self.acquire(&io).await?);
                    Ok(())
                }
                OperationCredentials::Prepared(_) => Ok(()),
                OperationCredentials::Consumed => Err(StorageFailure::PermissionDenied),
            }
        })
    }

    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async move {
            if request.continuation.is_some() {
                return Err(StorageFailure::Protocol);
            }
            let path = absolute(&request.directory)?;
            let inspected_limit = io.inspected_entry_ceiling();
            if inspected_limit == 0 {
                return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
            }
            let mut channel = self.open(&io).await?;
            let handle = open_directory(&mut channel, &path, &io).await?;
            let mut batch = DirectoryBatch {
                entries: Vec::with_capacity(request.max_entries as usize),
                continuation: None,
                partial_limit: Some(LimitAxis::LogicalRequests),
                inspected_entries: 0,
                #[cfg(feature = "ftps")]
                ftps: None,
                unrepresentable_entries: 0,
            };
            for _ in 0..MAX_DIRECTORY_BATCHES {
                let reply = channel.call(wire::FXP_READDIR, &handle, &io).await?;
                if reply.kind == wire::FXP_STATUS {
                    let code = status(&reply, channel.limits())?;
                    if code != wire::FX_EOF {
                        return Err(status_failure(code));
                    }
                    batch.partial_limit = None;
                    break;
                }
                if reply.kind != wire::FXP_NAME {
                    return Err(StorageFailure::Protocol);
                }
                let before = (
                    batch.entries.len(),
                    batch.inspected_entries,
                    batch.unrepresentable_entries,
                );
                append_names(
                    &mut batch,
                    &reply.payload,
                    path.len(),
                    request.max_entries,
                    inspected_limit,
                    channel.limits(),
                )?;
                if let Some(admission) = &io.sftp_admission {
                    admission.directory_page(
                        batch.entries.len() - before.0,
                        batch.inspected_entries - before.1,
                        batch.unrepresentable_entries - before.2,
                    );
                }
                if batch.entries.len() == request.max_entries as usize
                    || batch.inspected_entries == inspected_limit
                {
                    batch.partial_limit = Some(LimitAxis::DirectoryEntries);
                    break;
                }
            }
            close_directory(channel, &handle, &io).await?;
            Ok(batch)
        })
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async move {
            if request.kind == StatKind::FileWitness {
                return Err(StorageFailure::UnsupportedConfiguration);
            }
            let path = absolute(&request.locator)?;
            let mut channel = self.open(&io).await?;
            if path == b"/" {
                return check_root(channel, &io).await;
            }
            let reply = channel.call(wire::FXP_LSTAT, &path, &io).await?;
            let attrs = match reply.kind {
                wire::FXP_ATTRS => wire::read_attrs_reply(&reply.payload, channel.limits())
                    .map_err(wire_failure)?,
                wire::FXP_STATUS => return Err(status_failure(status(&reply, channel.limits())?)),
                _ => return Err(StorageFailure::Protocol),
            };
            channel.finish(&io).await?;
            Ok(EntryStat {
                kind: entry_kind(attrs),
                witness: None,
                hdfs: None,
                attributes: Some(attributes(attrs)),
            })
        })
    }

    fn read_range(
        &self,
        _request: ReadRangeRequest,
        _io: IoContext,
    ) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async { Err(StorageFailure::UnsupportedConfiguration) })
    }
}

impl SftpBackend {
    async fn acquire(&self, io: &IoContext) -> Result<SftpSecret, StorageFailure> {
        let source = Arc::clone(&self.source);
        io.run_blocking(move |work| {
            work.authorize_credential(|| Ok(()))?;
            let material = source.acquire(work.session_key())?;
            material.validate()?;
            work.checkpoint()?;
            work.authorize_credential(|| Ok(()))?;
            Ok(material)
        })
        .await
    }

    async fn open(&self, io: &IoContext) -> Result<SftpChannel, StorageFailure> {
        let state = std::mem::replace(
            &mut *io.sftp_credentials().lock().await,
            OperationCredentials::Consumed,
        );
        let material = match state {
            OperationCredentials::Unprepared => self.acquire(io).await?,
            OperationCredentials::Prepared(material) => material,
            OperationCredentials::Consumed => return Err(StorageFailure::PermissionDenied),
        };
        let link =
            transport::open(&self.endpoint, self.pin.clone(), material, &self.source, io).await?;
        SftpChannel::start(link, io).await
    }
}

fn absolute(locator: &RemoteLocator) -> Result<Vec<u8>, StorageFailure> {
    let bytes = locator
        .as_path()
        .ok_or(StorageFailure::PermissionDenied)?
        .as_os_str()
        .as_bytes();
    let mut path = Vec::with_capacity(1 + bytes.len());
    path.push(b'/');
    path.extend_from_slice(bytes);
    if path.len() > wire::ProtocolLimits::PROTOTYPE.max_path as usize {
        return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
    }
    Ok(path)
}

async fn open_directory(
    channel: &mut SftpChannel,
    path: &[u8],
    io: &IoContext,
) -> Result<Vec<u8>, StorageFailure> {
    let reply = channel.call(wire::FXP_OPENDIR, path, io).await?;
    match reply.kind {
        wire::FXP_HANDLE => wire::read_handle(&reply.payload, channel.limits())
            .map(<[u8]>::to_vec)
            .map_err(wire_failure),
        wire::FXP_STATUS => Err(status_failure(status(&reply, channel.limits())?)),
        _ => Err(StorageFailure::Protocol),
    }
}

async fn close_directory(
    mut channel: SftpChannel,
    handle: &[u8],
    io: &IoContext,
) -> Result<(), StorageFailure> {
    let close = channel.call(wire::FXP_CLOSE, handle, io).await?;
    let code = status(&close, channel.limits())?;
    if code != wire::FX_OK {
        return Err(status_failure(code));
    }
    channel.finish(io).await
}

async fn check_root(mut channel: SftpChannel, io: &IoContext) -> Result<EntryStat, StorageFailure> {
    let handle = open_directory(&mut channel, b"/", io).await?;
    let reply = channel.call(wire::FXP_READDIR, &handle, io).await?;
    match reply.kind {
        wire::FXP_NAME => {
            let limits = channel.limits();
            let count =
                wire::visit_names(&reply.payload, limits, limits.max_names_per_reply, |_| {})
                    .map_err(wire_failure)?;
            if count == 0 {
                return Err(StorageFailure::Protocol);
            }
        }
        wire::FXP_STATUS => {
            let code = status(&reply, channel.limits())?;
            if code != wire::FX_EOF {
                return Err(status_failure(code));
            }
        }
        _ => return Err(StorageFailure::Protocol),
    }
    close_directory(channel, &handle, io).await?;
    Ok(EntryStat {
        kind: EntryKind::Directory,
        witness: None,
        hdfs: None,
        attributes: None,
    })
}

fn append_names(
    batch: &mut DirectoryBatch,
    bytes: &[u8],
    directory_length: usize,
    max_entries: u32,
    inspected_limit: u32,
    limits: &wire::ProtocolLimits,
) -> Result<(), StorageFailure> {
    let available = inspected_limit - batch.inspected_entries;
    let count = wire::visit_names(bytes, limits, available, |entry| {
        batch.inspected_entries += 1;
        let name = entry.filename;
        if matches!(name, b"." | b"..") {
            return;
        }
        if name.is_empty()
            || name.contains(&b'/')
            || name.contains(&0)
            || directory_length + name.len() + usize::from(directory_length > 1)
                > limits.max_path as usize
        {
            batch.unrepresentable_entries += 1;
            return;
        }
        if batch.entries.len() < max_entries as usize {
            batch.entries.push(EntryObservation {
                name: OsString::from_vec(name.to_vec()),
                kind: entry_kind(entry.attrs),
                hdfs: None,
                attributes: Some(attributes(entry.attrs)),
                #[cfg(feature = "s3")]
                s3: None,
            });
        }
    })
    .map_err(wire_failure)?;
    if count == 0 {
        return Err(StorageFailure::Protocol);
    }
    Ok(())
}

fn entry_kind(attrs: Attrs) -> EntryKind {
    match attrs.permissions.map(|mode| mode & wire::S_IFMT) {
        Some(wire::S_IFDIR) => EntryKind::Directory,
        Some(wire::S_IFREG) => EntryKind::File,
        Some(wire::S_IFLNK) => EntryKind::Symlink,
        _ => EntryKind::Other,
    }
}

fn attributes(attrs: Attrs) -> RemoteEntryAttributes {
    RemoteEntryAttributes {
        length: attrs.size,
        modified_seconds: attrs.mtime.map(u64::from),
    }
}

fn status(reply: &Frame, limits: &wire::ProtocolLimits) -> Result<u32, StorageFailure> {
    if reply.kind != wire::FXP_STATUS {
        return Err(StorageFailure::Protocol);
    }
    wire::read_status(&reply.payload, limits)
        .map(|value| value.code)
        .map_err(wire_failure)
}

fn status_failure(status: u32) -> StorageFailure {
    match status {
        wire::FX_NO_SUCH_FILE | wire::FX_FAILURE => StorageFailure::PathIndeterminate,
        wire::FX_PERMISSION_DENIED => StorageFailure::PermissionDenied,
        wire::FX_NO_CONNECTION | wire::FX_CONNECTION_LOST => StorageFailure::EndpointUnavailable,
        wire::FX_OP_UNSUPPORTED => StorageFailure::UnsupportedPath,
        _ => StorageFailure::Protocol,
    }
}
