//! The exact selected Mount and the Storage Operation that produces its copy.

use std::os::unix::ffi::OsStrExt;
use std::sync::Arc;

use prisena_format_plugin_contract::captured_copy::{
    CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
    CapturedCopyProvenance, CapturedCopyTimePrecision, MAX_CAPTURED_COPY_SERVER_PATH_DISPLAY_BYTES,
    required_checks, valid_endpoint_display,
};
use prisena_storage_access::capture::{CapturedFile, CopyRefusal};
use prisena_storage_access::sftp::SftpCopyRequest;
use prisena_storage_access::{
    CAPTURE_COPY_ENVELOPE, LimitAxis, RemoteLocator, RequestScope, StorageAccess, StorageFailure,
};
use tokio_util::sync::CancellationToken;

use crate::workspace_browser::{
    contract::LiveResources,
    policy::captured_copy as policy,
    scheduler::{Account, Scheduler},
};
use crate::workspace_root::{SelectedWorkspaceRegistry, SftpRootFence, SftpWorkspaceMount};
use crate::{SelectedHostError, SelectedHostErrorCode};

use super::{CaptureService, CopyProgress};

/// Recheck the durable Mount, exact Binding and trust. Native callers
/// return the original Settings guard through the local delivery fence.
pub type CopyBindingCheck =
    Arc<dyn Fn(&SftpWorkspaceMount) -> Result<Box<dyn Send>, CopyBindingStatus> + Send + Sync>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CopyBindingStatus {
    Changed,
    Revoked,
    TrustChanged,
}

pub(crate) struct CopyIntent {
    mount: Arc<SftpWorkspaceMount>,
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

impl CopyIntent {
    pub(crate) fn new(
        mount: Arc<SftpWorkspaceMount>,
        locator: RemoteLocator,
        check: CopyBindingCheck,
        scheduler: Scheduler,
        account: Account,
        entry: Arc<dyn Send + Sync>,
    ) -> Result<Self, SelectedHostError> {
        if mount.connection.pin.is_none() {
            return Err(copy_failure("trustChanged"));
        }
        let endpoint = format!("sftp://{}", mount.connection.endpoint_name());
        let path = locator
            .as_path()
            .ok_or_else(|| copy_failure("unsupportedPath"))?;
        let raw = path.as_os_str().as_bytes();
        let display = String::from_utf8_lossy(raw);
        if raw.is_empty()
            || !valid_endpoint_display(CapturedCopyProtocol::Sftp, &endpoint)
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

    pub(crate) fn root_fence<'a>(
        &self,
        workspace: &'a SelectedWorkspaceRegistry,
    ) -> Result<SftpRootFence<'a>, SelectedHostError> {
        workspace
            .hold_sftp_root(self.root_id(), &self.mount)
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
                .destination(
                    &original.mount.connection.key,
                    Arc::new(reservation),
                    progress,
                )
                .map_err(|reason| copy_storage_failure(StorageFailure::Copy(reason)))?;
            let session = original
                .mount
                .session(&layer)
                .map_err(|error| copy_storage_failure(error.reason))?;
            let operation = layer
                .begin_operation(session, CAPTURE_COPY_ENVELOPE, None)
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

        let copy = storage.copy_sftp(SftpCopyRequest {
            scope: operation.scope,
            locator: self.locator.clone(),
            destination,
        });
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
        let copy = result.value;
        let protocol = CapturedCopyProtocol::Sftp;
        let provenance = CapturedCopyProvenance {
            protocol,
            endpoint_display: self.endpoint.clone(),
            path_display: self.path.clone(),
            size: copy.file.size,
            content_sha256: copy.file.sha256,
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: i64::from(copy.stamp.modified_seconds),
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: copy.started_unix_ms,
            capture_completed_unix_millis: copy.completed_unix_ms,
            checks: required_checks(protocol).to_vec(),
            length_basis: CapturedCopyLengthBasis::Exact,
        };
        provenance
            .validate()
            .map_err(|_| copy_failure("protocol"))?;
        Ok(SealedCapture {
            file: copy.file,
            provenance,
        })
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
        Failure::TrustChanged => "trustChanged",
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
        Failure::Copy(CopyRefusal::Quota) => "captureQuota",
        Failure::Copy(CopyRefusal::DiskSpace) => "captureDiskSpace",
        Failure::Copy(CopyRefusal::StorageUnavailable) => "captureStorageUnavailable",
        _ => "protocol",
    })
}
