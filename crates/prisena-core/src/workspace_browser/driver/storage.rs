//! Stop and output ownership shared by the Storage Access Browser drivers.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use prisena_storage_access::{CallAdmission, LimitAxis, StorageFailure};
use tokio_util::sync::CancellationToken;

use crate::workspace_browser::{
    contract::{
        BrowserFailure, LiveResources, OperationId, RetainedOwnership, StopHandle, StopReason,
    },
    policy::{failure, limited},
    scheduler::Reservation,
    wire::{BrowserErrorCode, BrowserLimitReason},
};

#[derive(Clone)]
pub(crate) struct StorageStop {
    pub(super) operation: OperationId,
    state: Arc<Mutex<StorageStopState>>,
    pub(super) canceled: CancellationToken,
    #[cfg(feature = "ftps")]
    pub(super) revoked: CancellationToken,
}

#[derive(Default)]
struct StorageStopState {
    reason: Option<StopReason>,
    admission: Option<CallAdmission>,
}

impl StorageStop {
    pub(super) fn new(operation: OperationId) -> Self {
        Self {
            operation,
            state: Arc::default(),
            canceled: CancellationToken::new(),
            #[cfg(feature = "ftps")]
            revoked: CancellationToken::new(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, StorageStopState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn admit_call(&self) -> Result<CallAdmission, BrowserFailure> {
        let mut state = self.state();
        if state.reason.is_some() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        let admission = CallAdmission::default();
        state.admission = Some(admission.clone());
        Ok(admission)
    }
}

impl StopHandle for StorageStop {
    fn request_stop(&self, reason: StopReason) {
        let mut state = self.state();
        if state.reason.is_none() || reason == StopReason::Revoked {
            state.reason = Some(reason);
        }
        if let Some(admission) = &state.admission {
            admission.withdraw_before_dispatch();
        }
        #[cfg(feature = "ftps")]
        if matches!(reason, StopReason::Revoked | StopReason::Rebinding) {
            self.revoked.cancel();
        }
        self.canceled.cancel();
    }

    fn reason(&self) -> Option<StopReason> {
        self.state().reason
    }
}

pub(crate) fn browser_failure(error: StorageFailure) -> BrowserFailure {
    use BrowserErrorCode as Code;
    match error {
        StorageFailure::Canceled => failure(Code::Cancelled),
        StorageFailure::Deadline => failure(Code::OperationExpired),
        StorageFailure::EndpointUnavailable => failure(Code::EndpointUnavailable),
        StorageFailure::SourceChanged | StorageFailure::NotDirectory | StorageFailure::NotFile => {
            failure(Code::ContinuationInvalid)
        }
        StorageFailure::Limit(axis) => limited(match axis {
            LimitAxis::RangeLength | LimitAxis::SourceBytes | LimitAxis::WireBytes => {
                BrowserLimitReason::Bytes
            }
            LimitAxis::LogicalRequests | LimitAxis::PhysicalAttempts => {
                BrowserLimitReason::Requests
            }
            LimitAxis::JobQueue | LimitAxis::ProcessQueue => BrowserLimitReason::Backpressure,
            LimitAxis::SignInAttempts => BrowserLimitReason::Authorization,
            LimitAxis::DirectoryEntries => BrowserLimitReason::Entries,
            LimitAxis::ProtocolInput => BrowserLimitReason::ProtocolInput,
        }),
        StorageFailure::PermissionDenied => failure(Code::PermissionDenied),
        StorageFailure::Unauthorized { .. } => failure(Code::Unauthorized),
        StorageFailure::Protocol => failure(Code::Protocol),
        StorageFailure::Internal | StorageFailure::PathIndeterminate => failure(Code::UnknownCause),
        StorageFailure::CredentialUnavailable => failure(Code::CredentialUnavailable),
        StorageFailure::Revoked => failure(Code::Revoked),
        StorageFailure::TrustChanged
        | StorageFailure::ProtectionInsufficient(_)
        | StorageFailure::UnsupportedConfiguration => failure(Code::TrustChanged),
        StorageFailure::NotFound => failure(Code::NotFound),
        StorageFailure::CredentialExpired => failure(Code::Expired),
        StorageFailure::UnsupportedSource(_) | StorageFailure::UnsupportedPath => {
            failure(Code::UnsupportedPath)
        }
        StorageFailure::UnsupportedDataProtection => failure(Code::EndpointUnavailable),
        StorageFailure::Ftps(_) => failure(Code::Protocol),
        StorageFailure::Copy(_) => failure(Code::UnsupportedPath),
        StorageFailure::Throttled => failure(Code::Throttled),
    }
}

#[derive(Clone, Default)]
pub(super) struct OutputMonitor(Arc<AtomicU64>);

impl RetainedOwnership for OutputMonitor {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0.load(Ordering::Acquire),
            ..LiveResources::default()
        }
    }
}

pub(super) struct PaidBatch {
    reservation: Option<Reservation>,
    monitor: OutputMonitor,
    live: LiveResources,
}

impl PaidBatch {
    pub(super) fn new(
        reservation: Reservation,
        monitor: OutputMonitor,
        live: LiveResources,
    ) -> Self {
        monitor.0.fetch_add(live.bytes, Ordering::AcqRel);
        Self {
            reservation: Some(reservation),
            monitor,
            live,
        }
    }
}

impl RetainedOwnership for PaidBatch {
    fn live_resources(&self) -> LiveResources {
        self.live
    }
}

impl Drop for PaidBatch {
    fn drop(&mut self) {
        drop(self.reservation.take());
        self.monitor.0.fetch_sub(self.live.bytes, Ordering::AcqRel);
    }
}

#[cfg(any(feature = "ftps", feature = "sftp"))]
pub(super) fn project_path_entry(
    entry: prisena_storage_access::EntryObservation,
) -> Option<crate::workspace_browser::contract::NativeEntry> {
    use std::os::unix::ffi::OsStringExt;

    use prisena_storage_access::EntryKind;

    use crate::workspace_browser::contract::{RawKey, RawName};
    use crate::workspace_browser::wire::{
        BrowserComparator, BrowserEntryKind, BrowserFacet, BrowserModifiedTime,
        BrowserTimePrecision, MAX_BROWSER_RAW_NAME_BYTES,
    };

    let name = RawName::new(entry.name.into_vec(), MAX_BROWSER_RAW_NAME_BYTES).ok()?;
    let kind = match entry.kind {
        EntryKind::File => BrowserEntryKind::File,
        EntryKind::Directory => BrowserEntryKind::Directory,
        EntryKind::Symlink => BrowserEntryKind::Symlink,
        EntryKind::Other => BrowserEntryKind::Unknown,
    };
    Some(crate::workspace_browser::contract::NativeEntry {
        key: RawKey {
            name,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind,
        identity: None,
        size: entry.attributes.and_then(|attrs| attrs.length),
        modified: entry
            .attributes
            .and_then(|attrs| attrs.modified_seconds)
            .and_then(|value| i64::try_from(value).ok())
            .map(|unix_seconds| BrowserModifiedTime {
                unix_seconds,
                nanoseconds: 0,
                precision: BrowserTimePrecision::Seconds,
            }),
        etag: None,
    })
}
