//! A mounted HDFS namespace observes one directory per Storage Access operation.

mod listing;
mod operation;

use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsConnectionConfigV2};
use prisena_storage_access::{
    LIST_DIRECTORY_ENVELOPE, LimitAxis, RemoteLocator, RequestScope, StorageAccess, StorageFailure,
    StorageSessionKey, hdfs::HdfsBackend,
};
use tokio_util::sync::CancellationToken;

use crate::workspace_browser::{
    contract::*,
    policy::{failure, limited},
    scheduler::{Account, Scheduler},
    wire::*,
};
use operation::HdfsOperation;

const LOCATOR_LIMITS: LocatorLimits = LocatorLimits {
    raw_name_bytes: 255,
    locator_bytes: 4096,
    metadata_bytes: 4096,
    depth: 128,
};

pub(crate) struct HdfsRootSpec {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub binding: BindingRevision,
    pub path: HdfsAbsolutePath,
}

pub(crate) struct HdfsDriver {
    storage: Arc<StorageAccess>,
    configuration: Arc<HdfsConnectionConfigV2>,
    root: HdfsRootSpec,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
    root_identity: Arc<OnceLock<NativeObjectIdentity>>,
}

impl HdfsDriver {
    pub(crate) fn new(
        storage: Arc<StorageAccess>,
        configuration: Arc<HdfsConnectionConfigV2>,
        root: HdfsRootSpec,
        scheduler: Scheduler,
        clock: Arc<dyn BrowserClock>,
    ) -> Self {
        Self {
            storage,
            configuration,
            root,
            scheduler,
            clock,
            root_identity: Arc::default(),
        }
    }

    fn directory_path(
        &self,
        directory: &DirectoryBinding,
    ) -> Result<HdfsAbsolutePath, BrowserFailure> {
        if directory.owner != self.root.owner
            || directory.root != self.root.root
            || directory.mount_epoch != self.root.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let encoded = std::str::from_utf8(&directory.locator)
            .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        let path = HdfsAbsolutePath::new(encoded)
            .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        if !self.root.path.contains(&path) {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(path)
    }

    fn prepare_scope(
        &self,
        request: &PreparationRequest,
        started_at: Tick,
        deadline: Instant,
    ) -> Result<HdfsGrant, BrowserFailure> {
        if request.binding.as_ref() != Some(&self.root.binding)
            || request.scope != NativeScope::Directory
            || request.acquisition != BrowserLeaseAcquisition::NoCredential
            || request.completion_rule != CompletionRule::HdfsGenerationClamped
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        self.directory_path(&request.directory)?;
        let backend = HdfsBackend::new(&self.configuration).map_err(browser_failure)?;
        let session = self
            .storage
            .session(storage_key(&self.root.binding), || backend)
            .map_err(|error| browser_failure(error.reason))?;
        let operation = self
            .storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, Some(deadline))
            .map_err(|error| browser_failure(error.reason))?;
        Ok(HdfsGrant {
            storage: Arc::clone(&self.storage),
            scope: RequestScope { session, operation },
            started_at,
        })
    }
}

impl NamespaceDriver for HdfsDriver {
    type Grant = HdfsGrant;
    type Stop = HdfsStop;
    type Continuation = Infallible;
    type Operation = HdfsOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.directory_path(parent)?;
        path_child_locator(parent, entry, LOCATOR_LIMITS)
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.directory_path(directory)?;
        fn capability<T>(value: T) -> Capability<T> {
            Capability {
                value: Some(value),
                qualification: BrowserQualification {
                    reason: None,
                    client: BrowserQualificationState::Supported,
                    server: BrowserQualificationState::Unknown,
                    configuration: BrowserQualificationState::NotQualified,
                    application: BrowserQualificationState::NotQualified,
                },
            }
        }
        let traits = SourceTraits {
            epoch: CapabilityEpoch(1),
            endpoint: EndpointKind::Hdfs,
            binding: Some(self.root.binding.clone()),
            enumeration: capability(EnumerationMode::NameStartAfter),
            comparator: capability(BrowserComparator::JavaSignedBytes),
            continuation: capability(CrossOperationContinuation::RestartOnly),
            positioning: capability(Positioning::ForwardOnly),
            consistency: capability(PageConsistency::Unknown),
            completion: capability(CompletionSignal::RemainingEntriesZero),
            probe: Capability {
                value: Some(ProbeSupport::RangeRelisting),
                qualification: BrowserQualification {
                    reason: None,
                    client: BrowserQualificationState::NotQualified,
                    server: BrowserQualificationState::Unknown,
                    configuration: BrowserQualificationState::NotQualified,
                    application: BrowserQualificationState::NotQualified,
                },
            },
            identity: capability(CrossOperationIdentity::HdfsFileId),
            lookup: capability(NameLookup::ByteExact),
            hints: capability(ChangeHints::None),
            containment: capability(NamespaceContainment::PathPrecheckOnly),
            metadata: capability(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: true,
            }),
            completion_rule: CompletionRule::HdfsGenerationClamped,
        };
        validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal)?;
        Ok(traits)
    }

    fn new_stop_handle(&self, operation: OperationId) -> HdfsStop {
        HdfsStop {
            operation,
            reason: Arc::default(),
            canceled: CancellationToken::new(),
        }
    }

    async fn prepare(
        &self,
        mut request: PreparationRequest,
        stop: HdfsStop,
    ) -> PreparationResult<Prepared<HdfsGrant>> {
        let reject = |reason| {
            Box::new(PreparationFailure {
                operation: request.id,
                binding: request.binding.clone(),
                failure: reason,
                cost: WorkCost::default(),
                retained: None,
                directory_observation: None,
            })
        };
        if stop.operation != request.id || stop.canceled.is_cancelled() {
            return Err(reject(failure(BrowserErrorCode::Cancelled)));
        }
        let started = Instant::now();
        let started_at = self.clock.now();
        if started_at >= request.reservation_deadline {
            return Err(reject(limited(BrowserLimitReason::Deadline)));
        }
        request.limits.wall = request.limits.wall.min(LIST_DIRECTORY_ENVELOPE.wall_time());
        let account = Account::observation(&request.directory, request.binding.as_ref());
        let reservation = self
            .scheduler
            .reserve(
                account,
                LiveResources {
                    bytes: (std::mem::size_of::<HdfsGrant>() + 4096) as u64,
                    ..LiveResources::default()
                },
            )
            .map_err(&reject)?;
        let grant = self
            .prepare_scope(&request, started_at, started + request.limits.wall)
            .map_err(reject)?;
        Ok(Prepared {
            request,
            started_at,
            generation: None,
            grant,
            reservations: Box::new(reservation),
            preparation_cost: WorkCost::default(),
            reject_grant: release_idle_prepared,
        })
    }

    fn begin(
        &self,
        prepared: PreparedOperation<HdfsGrant>,
        work: NamespaceWork<Infallible>,
        stop: HdfsStop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<HdfsOperation> {
        if let Err(reason) = validate_hdfs_begin(&prepared.slice.scope, &work) {
            return Err(prepared.reject(reason));
        }
        if stop.operation != prepared.slice.id || stop.canceled.is_cancelled() {
            return Err(prepared.reject(failure(BrowserErrorCode::Cancelled)));
        }
        if self.clock.now() >= prepared.slice.deadline {
            return Err(prepared.reject(failure(BrowserErrorCode::OperationExpired)));
        }
        let path = match self.directory_path(&prepared.slice.directory) {
            Ok(path) => path,
            Err(reason) => return Err(prepared.reject(reason)),
        };
        let is_root = path == self.root.path;
        let locator = match remote_locator(&path) {
            Ok(locator) => locator,
            Err(reason) => return Err(prepared.reject(reason)),
        };
        Ok(HdfsOperation::new(
            prepared,
            locator,
            is_root.then(|| Arc::clone(&self.root_identity)),
            stop,
            authority,
            self.scheduler.clone(),
        ))
    }
}

pub(crate) struct HdfsGrant {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
    started_at: Tick,
}

impl Drop for HdfsGrant {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

#[derive(Clone)]
pub(crate) struct HdfsStop {
    operation: OperationId,
    reason: Arc<Mutex<Option<StopReason>>>,
    canceled: CancellationToken,
}

impl StopHandle for HdfsStop {
    fn request_stop(&self, reason: StopReason) {
        let mut current = self
            .reason
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if current.is_none() || reason == StopReason::Revoked {
            *current = Some(reason);
        }
        self.canceled.cancel();
    }

    fn reason(&self) -> Option<StopReason> {
        *self
            .reason
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub(crate) fn storage_key(binding: &BindingRevision) -> StorageSessionKey {
    StorageSessionKey {
        connection_id: binding.connection.clone(),
        connection_revision: binding.revision.clone(),
        credential_binding: binding.binding.clone(),
        trust_epoch: binding.trust_epoch,
    }
}

pub(crate) fn remote_locator(path: &HdfsAbsolutePath) -> Result<RemoteLocator, BrowserFailure> {
    let relative = path
        .as_str()
        .strip_prefix('/')
        .ok_or_else(|| failure(BrowserErrorCode::UnsupportedPath))?;
    RemoteLocator::relative(PathBuf::from(relative)).map_err(browser_failure)
}

pub(crate) fn browser_failure(error: StorageFailure) -> BrowserFailure {
    use BrowserErrorCode as Code;
    match error {
        StorageFailure::Canceled => failure(Code::Cancelled),
        StorageFailure::Deadline => failure(Code::OperationExpired),
        StorageFailure::EndpointUnavailable => failure(Code::EndpointUnavailable),
        StorageFailure::SourceChanged => failure(Code::ContinuationInvalid),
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
        StorageFailure::Internal => failure(Code::UnknownCause),
        StorageFailure::CredentialUnavailable => failure(Code::CredentialUnavailable),
        StorageFailure::Revoked => failure(Code::Revoked),
        StorageFailure::TrustChanged
        | StorageFailure::ProtectionInsufficient(_)
        | StorageFailure::UnsupportedConfiguration => failure(Code::TrustChanged),
        StorageFailure::NotFound => failure(Code::NotFound),
        StorageFailure::CredentialExpired => failure(Code::Expired),
        StorageFailure::UnsupportedSource(_) => failure(Code::UnsupportedPath),
        StorageFailure::UnsupportedDataProtection => failure(Code::EndpointUnavailable),
        StorageFailure::Throttled => failure(Code::Throttled),
    }
}
