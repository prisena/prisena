//! The exact selected Mount and the Storage Operation that produces its copy.

use std::os::unix::ffi::OsStrExt;
use std::sync::Arc;

use prisena_format_plugin_contract::captured_copy::{
    CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
    CapturedCopyProvenance, CapturedCopyTimePrecision, MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES,
    required_checks, valid_endpoint_display,
};
#[cfg(feature = "sftp")]
use prisena_storage_access::CAPTURE_COPY_ENVELOPE;
use prisena_storage_access::capture::{CapturedFile, CopyRefusal};
#[cfg(feature = "ftps")]
use prisena_storage_access::ftps::{FTPS_CAPTURE_ENVELOPE, FtpsCopyRequest};
#[cfg(feature = "sftp")]
use prisena_storage_access::sftp::SftpCopyRequest;
use prisena_storage_access::{
    FtpsFailure, LimitAxis, OperationEnvelope, RemoteLocator, RequestScope, StorageAccess,
    StorageError, StorageFailure, StorageSessionHandle, StorageSessionKey,
};
use tokio_util::sync::CancellationToken;

use crate::workspace_browser::{
    contract::LiveResources,
    policy::captured_copy as policy,
    scheduler::{Account, Scheduler},
};
#[cfg(feature = "ftps")]
use crate::workspace_root::FtpsWorkspaceMount;
#[cfg(feature = "sftp")]
use crate::workspace_root::SftpWorkspaceMount;
use crate::workspace_root::{CopyRootFence, SelectedWorkspaceRegistry};
use crate::{SelectedHostError, SelectedHostErrorCode};

use super::{CaptureService, CopyProgress};

/// Recheck the durable Mount, exact Binding and trust. Native callers
/// return the original Settings guard through the local delivery fence.
pub type CopyBindingCheck =
    Arc<dyn Fn(&CopyMount) -> Result<Box<dyn Send>, CopyBindingStatus> + Send + Sync>;

pub enum CopyMount {
    #[cfg(feature = "sftp")]
    Sftp(Arc<SftpWorkspaceMount>),
    #[cfg(feature = "ftps")]
    Ftps(Arc<FtpsWorkspaceMount>),
}

impl CopyMount {
    pub fn key(&self) -> &StorageSessionKey {
        match self {
            #[cfg(feature = "sftp")]
            Self::Sftp(mount) => &mount.connection.key,
            #[cfg(feature = "ftps")]
            Self::Ftps(mount) => &mount.connection.key,
        }
    }

    pub(crate) fn locator(
        &self,
        relative: &std::path::Path,
    ) -> Result<RemoteLocator, StorageFailure> {
        match self {
            #[cfg(feature = "sftp")]
            Self::Sftp(mount) => mount.directory(relative),
            #[cfg(feature = "ftps")]
            Self::Ftps(mount) => mount.directory(relative),
        }
    }

    fn protocol(&self) -> CapturedCopyProtocol {
        match self {
            #[cfg(feature = "sftp")]
            Self::Sftp(_) => CapturedCopyProtocol::Sftp,
            #[cfg(feature = "ftps")]
            Self::Ftps(_) => CapturedCopyProtocol::Ftps,
        }
    }

    fn pinned_endpoint(&self) -> Option<String> {
        match self {
            #[cfg(feature = "sftp")]
            Self::Sftp(mount) => mount
                .connection
                .pin
                .as_ref()
                .map(|_| format!("sftp://{}", mount.connection.endpoint_name())),
            #[cfg(feature = "ftps")]
            Self::Ftps(mount) => mount
                .connection
                .pin
                .map(|_| format!("ftps://{}", mount.connection.endpoint_name())),
        }
    }

    fn session(
        &self,
        storage: &StorageAccess,
    ) -> Result<(StorageSessionHandle, OperationEnvelope), StorageError> {
        match self {
            #[cfg(feature = "sftp")]
            Self::Sftp(mount) => mount
                .session(storage)
                .map(|session| (session, CAPTURE_COPY_ENVELOPE)),
            #[cfg(feature = "ftps")]
            Self::Ftps(mount) => mount
                .session(storage)
                .map(|session| (session, FTPS_CAPTURE_ENVELOPE)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CopyBindingStatus {
    Changed,
    Revoked,
    TrustChanged,
}

pub(crate) struct CopyIntent {
    mount: CopyMount,
    locator: RemoteLocator,
    endpoint: String,
    path: String,
    check: CopyBindingCheck,
    scheduler: Scheduler,
    account: Account,
    _entry: Arc<dyn Send + Sync>,
}

pub(crate) struct SealedCapture {
    pub file: CapturedFile,
    pub provenance: CapturedCopyProvenance,
}

struct Transfer {
    file: CapturedFile,
    modified: CapturedCopyModifiedTime,
    started_unix_ms: u64,
    completed_unix_ms: u64,
    length_basis: CapturedCopyLengthBasis,
    unique_compared: bool,
}

impl CopyIntent {
    pub(crate) fn new(
        mount: CopyMount,
        locator: RemoteLocator,
        check: CopyBindingCheck,
        scheduler: Scheduler,
        account: Account,
        entry: Arc<dyn Send + Sync>,
    ) -> Result<Self, SelectedHostError> {
        let endpoint = mount
            .pinned_endpoint()
            .ok_or_else(|| copy_failure("trustChanged"))?;
        let path = locator
            .as_path()
            .ok_or_else(|| copy_failure("unsupportedPath"))?;
        let raw = path.as_os_str().as_bytes();
        let display = String::from_utf8_lossy(raw);
        if raw.is_empty()
            || (mount.protocol() == CapturedCopyProtocol::Ftps
                && raw.iter().any(|byte| matches!(byte, 0 | b'\r' | b'\n')))
            || !valid_endpoint_display(mount.protocol(), &endpoint)
            || display.len() + 1 > MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES
        {
            return Err(copy_failure("unsupportedPath"));
        }
        let path = format!("{endpoint}/{display}");
        let intent = Self {
            mount,
            locator,
            endpoint,
            path,
            check,
            scheduler,
            account,
            _entry: entry,
        };
        intent.current()?;
        Ok(intent)
    }

    pub(crate) fn current(&self) -> Result<Box<dyn Send>, SelectedHostError> {
        (self.check)(&self.mount).map_err(|status| match status {
            CopyBindingStatus::Changed => copy_failure("connectionChanged"),
            CopyBindingStatus::Revoked => copy_failure("revoked"),
            CopyBindingStatus::TrustChanged => copy_failure("trustChanged"),
        })
    }

    pub(crate) fn root_id(&self) -> &str {
        &self.account.root.0
    }

    pub(crate) fn protocol(&self) -> CapturedCopyProtocol {
        self.mount.protocol()
    }

    pub(crate) fn root_fence<'a>(
        &self,
        workspace: &'a SelectedWorkspaceRegistry,
    ) -> Result<CopyRootFence<'a>, SelectedHostError> {
        workspace
            .hold_copy_root(self.root_id(), &self.mount)
            .map_err(|_| copy_failure("connectionChanged"))
    }

    pub(crate) async fn capture(
        self: Arc<Self>,
        storage: Arc<StorageAccess>,
        service: Arc<CaptureService>,
        stop: CancellationToken,
        progress: CopyProgress,
    ) -> Result<SealedCapture, SelectedHostError> {
        let original = Arc::clone(&self);
        let layer = Arc::clone(&storage);
        let preparing = stop.clone();
        let (operation, destination) = tokio::task::spawn_blocking(move || {
            if preparing.is_cancelled() {
                return Err(copy_failure("canceled"));
            }
            original.current()?;
            let reservation = original
                .scheduler
                .reserve(
                    original.account.clone(),
                    LiveResources {
                        bytes: policy::MEMORY_BYTES,
                        file_descriptors: policy::FILE_DESCRIPTORS,
                        sockets: policy::SOCKETS,
                        tasks: policy::TASKS,
                        permits: policy::PERMITS,
                    },
                )
                .map_err(|_| copy_failure("captureBusy"))?;
            let destination = service
                .destination(original.mount.key(), Arc::new(reservation), progress)
                .map_err(|reason| copy_storage_failure(StorageFailure::Copy(reason)))?;
            let (session, envelope) = original
                .mount
                .session(&layer)
                .map_err(|error| copy_storage_failure(error.reason))?;
            let operation = layer
                .begin_operation(session, envelope, None)
                .map_err(|error| copy_storage_failure(error.reason))?;
            Ok((
                CopyOperation {
                    layer,
                    scope: RequestScope { session, operation },
                },
                destination,
            ))
        })
        .await
        .map_err(|_| copy_failure("captureStorageUnavailable"))??;

        let copy = self.transfer(&storage, operation.scope, destination);
        tokio::pin!(copy);
        let result = tokio::select! {
            biased;
            () = stop.cancelled() => {
                storage.cancel_operation(operation.scope.operation);
                copy.await
            }
            result = &mut copy => result,
        }
        .map_err(|error| copy_storage_failure(error.reason))?;
        storage.finish_operation(operation.scope.operation);
        if stop.is_cancelled() {
            return Err(copy_failure("canceled"));
        }
        let protocol = self.protocol();
        let mut checks = required_checks(protocol).to_vec();
        if result.unique_compared {
            checks.push(CapturedCopyCheck::UniqueFactUnchanged);
        }
        let provenance = CapturedCopyProvenance {
            protocol,
            endpoint_display: self.endpoint.clone(),
            path_display: self.path.clone(),
            size: result.file.size,
            content_sha256: result.file.sha256,
            server_modified: result.modified,
            capture_started_unix_millis: result.started_unix_ms,
            capture_completed_unix_millis: result.completed_unix_ms,
            checks,
            length_basis: result.length_basis,
        };
        provenance
            .validate()
            .map_err(|_| copy_failure("protocol"))?;
        Ok(SealedCapture {
            file: result.file,
            provenance,
        })
    }

    async fn transfer(
        &self,
        storage: &StorageAccess,
        scope: RequestScope,
        destination: Arc<dyn prisena_storage_access::capture::CopyDestination>,
    ) -> Result<Transfer, StorageError> {
        let locator = self.locator.clone();
        match self.mount {
            #[cfg(feature = "sftp")]
            CopyMount::Sftp(_) => {
                let copy = storage
                    .copy_sftp(SftpCopyRequest {
                        scope,
                        locator,
                        destination,
                    })
                    .await?
                    .value;
                Ok(Transfer {
                    file: copy.file,
                    modified: CapturedCopyModifiedTime {
                        unix_seconds: i64::from(copy.stamp.modified_seconds),
                        nanoseconds: 0,
                        precision: CapturedCopyTimePrecision::Seconds,
                    },
                    started_unix_ms: copy.started_unix_ms,
                    completed_unix_ms: copy.completed_unix_ms,
                    length_basis: CapturedCopyLengthBasis::Exact,
                    unique_compared: false,
                })
            }
            #[cfg(feature = "ftps")]
            CopyMount::Ftps(_) => {
                let copy = storage
                    .copy_ftps(FtpsCopyRequest {
                        scope,
                        locator,
                        destination,
                    })
                    .await?
                    .value;
                Ok(Transfer {
                    file: copy.file,
                    modified: CapturedCopyModifiedTime {
                        unix_seconds: copy.modified.unix_seconds,
                        nanoseconds: copy.modified.nanoseconds,
                        precision: match copy.modified.fractional_digits {
                            0 => CapturedCopyTimePrecision::Seconds,
                            1..=3 => CapturedCopyTimePrecision::Milliseconds,
                            _ => CapturedCopyTimePrecision::Nanoseconds,
                        },
                    },
                    started_unix_ms: copy.started_unix_ms,
                    completed_unix_ms: copy.completed_unix_ms,
                    length_basis: if copy.exact_length {
                        CapturedCopyLengthBasis::Exact
                    } else {
                        CapturedCopyLengthBasis::StreamEnd
                    },
                    unique_compared: copy.unique_compared,
                })
            }
        }
    }
}

struct CopyOperation {
    layer: Arc<StorageAccess>,
    scope: RequestScope,
}

impl Drop for CopyOperation {
    fn drop(&mut self) {
        self.layer.cancel_operation(self.scope.operation);
    }
}

pub fn copy_failure(code: &'static str) -> SelectedHostError {
    SelectedHostError {
        code: SelectedHostErrorCode::InvalidAuthority,
        subject: "capturedCopy".into(),
        operation_failure: Some(Box::new(
            prisena_format_plugin_contract::OperationFailureV1 {
                code: code.into(),
                subject: "capturedCopy".into(),
                diagnostic: None,
                detail_omitted: false,
                origin: None,
                developer_detail: None,
                developer_detail_omitted: false,
            },
        )),
    }
}

pub(crate) fn copy_storage_failure(reason: StorageFailure) -> SelectedHostError {
    use StorageFailure as Failure;
    copy_failure(match reason {
        Failure::Canceled => "canceled",
        Failure::Deadline => "captureDeadline",
        Failure::EndpointUnavailable => "endpointUnavailable",
        Failure::CredentialUnavailable | Failure::CredentialExpired => "credentialUnavailable",
        Failure::Unauthorized { .. } => "unauthorized",
        Failure::PermissionDenied => "sourceAccessDenied",
        Failure::TrustChanged | Failure::Ftps(FtpsFailure::CertificateAwaitingReview) => {
            "trustChanged"
        }
        Failure::Ftps(FtpsFailure::VaultLocked) => "credentialUnavailable",
        Failure::NotFile => "captureNotRegularFile",
        Failure::NotFound | Failure::PathIndeterminate => "sourceUnavailable",
        Failure::SourceChanged => "sourceChangedDuringCapture",
        Failure::Revoked => "revoked",
        Failure::UnsupportedPath => "unsupportedPath",
        Failure::Throttled | Failure::Limit(LimitAxis::SignInAttempts) => "connectionAttemptLimit",
        Failure::Limit(LimitAxis::JobQueue | LimitAxis::ProcessQueue)
        | Failure::Copy(CopyRefusal::Busy) => "captureBusy",
        Failure::Copy(CopyRefusal::SizeLimit) => "captureTooLarge",
        Failure::Copy(CopyRefusal::MissingSize) => "captureSizeUnavailable",
        Failure::Copy(CopyRefusal::MissingModified) => "captureWitnessUnavailable",
        Failure::Copy(CopyRefusal::EarlyEnd) => "captureIncomplete",
        Failure::Copy(CopyRefusal::TlsNotQualified) => "captureTlsNotQualified",
        Failure::Copy(CopyRefusal::Quota) => "captureQuota",
        Failure::Copy(CopyRefusal::DiskSpace) => "captureDiskSpace",
        Failure::Copy(CopyRefusal::StorageUnavailable) => "captureStorageUnavailable",
        _ => "protocol",
    })
}
