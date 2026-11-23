//! Read-only, TLS-only FTP operations on one disposable control connection.

mod certificate;
mod control;
mod limits;
mod mlsd;
mod passive;
mod reply;
mod socket;
mod tls;

#[cfg(test)]
mod test_pki;
#[cfg(test)]
mod tests;

use std::net::SocketAddrV4;
use std::os::unix::ffi::OsStrExt;
use std::sync::Arc;

use rustls::pki_types::ServerName;
use zeroize::Zeroizing;

use crate::{
    Backend, BackendFuture, DirectoryBatch, EntryKind, EntryStat, FtpsFailure, IoContext,
    LimitAxis, ListRequest, ReadRangeRequest, RemoteLocator, Reply, RequestScope, StatKind,
    StatRequest, StorageAccess, StorageError, StorageFailure, StorageSessionHandle,
    StorageSessionKey,
};

use crate::session::VaultAdmission;

pub use certificate::{CertificateFacts, ObservedCertificate, is_safe_certificate_text};
pub use tls::CertificateDecision;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryFacts {
    /// The server disclosed a truncated traversal in a completion reply.
    pub reported_truncation: bool,
    /// The PASV reply's endpoint. The client dials the control peer's address.
    pub advertised_pasv_endpoint: Option<SocketAddrV4>,
}

pub const PATH_CHECK_VISIBLE_ENTRIES: u32 = 500;

pub enum CheckedPath {
    Directory(DirectoryBatch),
    Other(EntryKind),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FtpsMode {
    Explicit,
    Implicit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FtpsEndpoint {
    host: String,
    name: ServerName<'static>,
    port: u16,
    username: String,
    mode: FtpsMode,
}

impl FtpsEndpoint {
    pub fn new(
        host: String,
        port: u16,
        username: String,
        mode: FtpsMode,
    ) -> Result<Self, StorageFailure> {
        if !(1..=253).contains(&host.len())
            || !host.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':')
            })
            || port == 0
            || !(1..=128).contains(&username.len())
            || username.starts_with('-')
            || username.eq_ignore_ascii_case("ftp")
            || username.eq_ignore_ascii_case("anonymous")
            || !username.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'@' | b'\\')
            })
        {
            return Err(StorageFailure::UnsupportedConfiguration);
        }
        let name = ServerName::try_from(host.clone())
            .map_err(|_| StorageFailure::UnsupportedConfiguration)?;
        Ok(Self {
            host,
            name,
            port,
            username,
            mode,
        })
    }
}

pub const MAX_FTPS_PASSWORD_BYTES: usize = 4096;

pub struct FtpsPassword {
    value: Zeroizing<String>,
    pin: [u8; 32],
}

impl FtpsPassword {
    pub fn new(value: Zeroizing<String>, pin: [u8; 32]) -> Result<Self, StorageFailure> {
        if !(1..=MAX_FTPS_PASSWORD_BYTES).contains(&value.len())
            || value.bytes().any(|byte| matches!(byte, 0 | b'\r' | b'\n'))
        {
            return Err(StorageFailure::CredentialUnavailable);
        }
        Ok(Self { value, pin })
    }
}

pub trait FtpsBindingSource: Send + Sync + 'static {
    /// Recheck the exact original Binding, pin and disposition after the
    /// operation takes its sign-in slot. An unpinned operation reads no secret.
    fn authorize_connect(
        &self,
        key: &StorageSessionKey,
        expected_pin: Option<[u8; 32]>,
    ) -> Result<(), StorageFailure>;

    fn acquire(&self, key: &StorageSessionKey) -> Result<FtpsPassword, StorageFailure>;

    fn observe_certificate(
        &self,
        key: &StorageSessionKey,
        certificate: ObservedCertificate,
        decision: CertificateDecision,
    ) -> Result<(), StorageFailure>;
}

impl StorageAccess {
    pub fn ftps_session(
        &self,
        key: StorageSessionKey,
        endpoint: FtpsEndpoint,
        pin: Option<[u8; 32]>,
        source: Arc<dyn FtpsBindingSource>,
    ) -> Result<StorageSessionHandle, StorageError> {
        if pin.is_some() != (key.trust_epoch != 0) {
            return Err(StorageFailure::UnsupportedConfiguration.into());
        }
        Ok(self.sessions.get_or_create(
            &self.handle,
            key,
            || FtpsBackend {
                endpoint,
                pin,
                source,
            },
            self.idle_timeout,
            if pin.is_some() {
                VaultAdmission::FtpsPassword
            } else {
                VaultAdmission::FtpsFirstContact
            },
        )?)
    }

    pub async fn prepare_ftps_operation(&self, scope: RequestScope) -> Result<(), StorageError> {
        let operation = self.sessions.operation(scope)?;
        self.dispatch(operation, None, |operation, io| async move {
            crate::execute_call(
                &io,
                operation
                    .session
                    .backend
                    .prepare_ftps_credentials(io.clone()),
            )
            .await
        })
        .await
        .map(|_| ())
    }

    pub async fn check_ftps_path(
        &self,
        scope: RequestScope,
        path: RemoteLocator,
    ) -> Result<Reply<CheckedPath>, StorageError> {
        let operation = self.sessions.operation(scope)?;
        self.dispatch(operation, None, move |operation, io| async move {
            crate::execute_call(
                &io,
                operation.session.backend.check_ftps_path(path, io.clone()),
            )
            .await
        })
        .await
    }
}

#[derive(Default)]
pub(crate) enum OperationCredentials {
    #[default]
    Unprepared,
    Prepared(Option<FtpsPassword>),
    Consumed,
}

struct FtpsBackend {
    endpoint: FtpsEndpoint,
    pin: Option<[u8; 32]>,
    source: Arc<dyn FtpsBindingSource>,
}

impl FtpsBackend {
    async fn acquire(&self, io: &IoContext) -> Result<Option<FtpsPassword>, StorageFailure> {
        let source = Arc::clone(&self.source);
        let pin = self.pin;
        io.run_blocking(move |work| {
            work.authorize_credential(|| Ok(()))?;
            source.authorize_connect(work.session_key(), pin)?;
            let Some(pin) = pin else {
                return Ok(None);
            };
            let password = source.acquire(work.session_key())?;
            if password.pin != pin {
                return Err(StorageFailure::Revoked);
            }
            work.authorize_credential(|| Ok(()))?;
            Ok(Some(password))
        })
        .await
    }

    async fn open(&self, io: &IoContext) -> Result<control::ControlSession, StorageFailure> {
        let credentials = std::mem::replace(
            &mut *io.ftps_credentials().lock().await,
            OperationCredentials::Consumed,
        );
        let password = match credentials {
            OperationCredentials::Unprepared => self.acquire(io).await?,
            OperationCredentials::Prepared(password) => password,
            OperationCredentials::Consumed => return Err(StorageFailure::PermissionDenied),
        };
        control::ControlSession::connect(&self.endpoint, self.pin, password, &self.source, io).await
    }
}

impl Backend for FtpsBackend {
    fn prepare_ftps_credentials(&self, io: IoContext) -> BackendFuture<'_, ()> {
        Box::pin(async move {
            let mut state = io.ftps_credentials().lock().await;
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

    fn check_ftps_path(
        &self,
        path: RemoteLocator,
        io: IoContext,
    ) -> BackendFuture<'_, CheckedPath> {
        Box::pin(async move {
            let path = absolute(&path)?;
            let mut connection = self.open(&io).await?;
            match connection.stat(&path, &io).await {
                Ok(entry) if entry.kind == EntryKind::Directory => {}
                Ok(entry) => {
                    connection.finish(&io).await?;
                    return Ok(CheckedPath::Other(entry.kind));
                }
                // A server can advertise MLST but implement MLSD alone.
                Err(StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable)) => {}
                Err(error) => return Err(error),
            }
            let listing = connection
                .list(&path, PATH_CHECK_VISIBLE_ENTRIES + 1, &io)
                .await?;
            connection.finish(&io).await?;
            Ok(CheckedPath::Directory(listing))
        })
    }

    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async move {
            if request.continuation.is_some() {
                return Err(StorageFailure::Protocol);
            }
            let path = absolute(&request.directory)?;
            let mut connection = self.open(&io).await?;
            let listing = connection.list(&path, request.max_entries, &io).await?;
            connection.finish(&io).await?;
            Ok(listing)
        })
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async move {
            if request.kind != StatKind::Entry {
                return Err(StorageFailure::UnsupportedConfiguration);
            }
            let path = absolute(&request.locator)?;
            let mut connection = self.open(&io).await?;
            let entry = connection.stat(&path, &io).await?;
            connection.finish(&io).await?;
            Ok(entry)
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

fn absolute(locator: &RemoteLocator) -> Result<Vec<u8>, StorageFailure> {
    let relative = locator
        .as_path()
        .ok_or(StorageFailure::PermissionDenied)?
        .as_os_str()
        .as_bytes();
    if relative.len() >= 4096 {
        return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
    }
    if relative
        .iter()
        .any(|byte| matches!(byte, 0 | b'\r' | b'\n'))
    {
        return Err(StorageFailure::UnsupportedPath);
    }
    let mut absolute = Vec::with_capacity(relative.len() + 1);
    absolute.push(b'/');
    absolute.extend_from_slice(relative);
    Ok(absolute)
}
