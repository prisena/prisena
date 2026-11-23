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
    CallAdmission, LIST_DIRECTORY_ENVELOPE, LimitAxis, RemoteLocator, RequestScope, StorageAccess,
    StorageFailure, StorageSessionKey,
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
    mount: Mutex<HdfsMount>,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
}

struct HdfsMount {
    root: HdfsRootSpec,
    configuration: Arc<HdfsConnectionConfigV2>,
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
            mount: Mutex::new(HdfsMount {
                root,
                configuration,
                root_identity: Arc::default(),
            }),
            scheduler,
            clock,
        }
    }

    pub(crate) fn rebind(&self, configuration: Arc<HdfsConnectionConfigV2>, root: HdfsRootSpec) {
        *self.mount() = HdfsMount {
            root,
            configuration,
            root_identity: Arc::default(),
        };
    }

    fn mount(&self) -> std::sync::MutexGuard<'_, HdfsMount> {
        self.mount
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn prepare_scope(
        &self,
        request: &PreparationRequest,
        started_at: Tick,
        deadline: Instant,
    ) -> Result<HdfsGrant, BrowserFailure> {
        let mount = self.mount();
        if request.binding.as_ref() != Some(&mount.root.binding)
            || request.scope != NativeScope::Directory
            || request.acquisition != BrowserLeaseAcquisition::NoCredential
            || request.completion_rule != CompletionRule::HdfsGenerationClamped
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let path = mount.root.directory_path(&request.directory)?;
        let locator = remote_locator(&path)?;
        let session = self
            .storage
            .hdfs_metadata_session(storage_key(&mount.root.binding), &mount.configuration)
            .map_err(|error| browser_failure(error.reason))?;
        let operation = self
            .storage
            .begin_operation(session, LIST_DIRECTORY_ENVELOPE, Some(deadline))
            .map_err(|error| browser_failure(error.reason))?;
        Ok(HdfsGrant {
            storage: Arc::clone(&self.storage),
            scope: RequestScope { session, operation },
            started_at,
            locator,
            root_identity: (path == mount.root.path).then(|| Arc::clone(&mount.root_identity)),
        })
    }
}

impl HdfsRootSpec {
    fn directory_path(
        &self,
        directory: &DirectoryBinding,
    ) -> Result<HdfsAbsolutePath, BrowserFailure> {
        if directory.owner != self.owner
            || directory.root != self.root
            || directory.mount_epoch != self.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        let encoded = std::str::from_utf8(&directory.locator)
            .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        let path = HdfsAbsolutePath::new(encoded)
            .map_err(|_| failure(BrowserErrorCode::UnsupportedPath))?;
        if !self.path.contains(&path) {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(path)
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
        self.mount().root.directory_path(parent)?;
        path_child_locator(parent, entry, LOCATOR_LIMITS)
    }

    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        let refusal = match entry.kind {
            BrowserEntryKind::File => None,
            BrowserEntryKind::HdfsErasureCoded => Some(BrowserErrorCode::HdfsErasureCoded),
            BrowserEntryKind::HdfsEncryptionZone => Some(BrowserErrorCode::HdfsEncryptionZone),
            _ => return self.child_locator(parent, entry),
        };
        let directory = self.mount().root.directory_path(parent)?;
        if let Some(code) = refusal {
            return Err(failure(code));
        }
        let name = entry.key.name.bytes();
        if entry.key.facet != BrowserFacet::Name
            || name.contains(&b'/')
            || name.contains(&0)
            || matches!(name, b"." | b"..")
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            directory.as_str().as_bytes(),
            if directory.as_str() == "/" { b"" } else { b"/" },
            name,
            LOCATOR_LIMITS,
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mount = self.mount();
        mount.root.directory_path(directory)?;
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
            binding: Some(mount.root.binding.clone()),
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
            state: Arc::default(),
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
        Ok(HdfsOperation::new(
            prepared,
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
    locator: RemoteLocator,
    root_identity: Option<Arc<OnceLock<NativeObjectIdentity>>>,
}

impl Drop for HdfsGrant {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

#[derive(Clone)]
pub(crate) struct HdfsStop {
    operation: OperationId,
    state: Arc<Mutex<HdfsStopState>>,
    canceled: CancellationToken,
}

#[derive(Default)]
struct HdfsStopState {
    reason: Option<StopReason>,
    admission: Option<CallAdmission>,
}

impl HdfsStop {
    fn state(&self) -> std::sync::MutexGuard<'_, HdfsStopState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn admit_call(&self) -> Result<CallAdmission, BrowserFailure> {
        let mut state = self.state();
        if state.reason.is_some() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        let admission = CallAdmission::default();
        state.admission = Some(admission.clone());
        Ok(admission)
    }
}

impl StopHandle for HdfsStop {
    fn request_stop(&self, reason: StopReason) {
        let mut state = self.state();
        if state.reason.is_none() || reason == StopReason::Revoked {
            state.reason = Some(reason);
        }
        if let Some(admission) = &state.admission {
            admission.withdraw_before_dispatch();
        }
        self.canceled.cancel();
    }

    fn reason(&self) -> Option<StopReason> {
        self.state().reason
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
