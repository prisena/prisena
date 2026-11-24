//! Observe one saved FTPS directory through a disposable Storage Operation.

mod admission;
mod operation;

use std::convert::Infallible;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use prisena_storage_access::ftps::ftps_directory_envelope;
use prisena_storage_access::{
    FtpsFailure, LIST_DIRECTORY_ENVELOPE, RemoteLocator, RequestScope, StorageAccess,
    StorageFailure,
};

use crate::ftps_settings::{MAX_FTPS_PATH_BYTES, MAX_FTPS_PATH_DEPTH};
use crate::workspace_browser::{
    contract::*,
    policy::{failure, limited},
    scheduler::{Account, Scheduler},
    wire::*,
};
use crate::workspace_root::FtpsWorkspaceMount;

use super::storage::{StorageStop, browser_failure};
use operation::FtpsOperation;

const COMPLETION: CompletionRule = CompletionRule::QualifiedSource {
    clamp_to_generation: false,
    profile: completion_profiles::FTPS_MLSD,
};
const SIGNAL: CompletionSignal = CompletionSignal::AuthenticatedTlsCloseAndControlCompletion;

pub(crate) fn acquisition(mount: &FtpsWorkspaceMount) -> BrowserLeaseAcquisition {
    if mount.connection.pin.is_some() {
        BrowserLeaseAcquisition::FreshPerOperation
    } else {
        BrowserLeaseAcquisition::NoCredential
    }
}

pub(crate) struct FtpsRootSpec {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub binding: BindingRevision,
    pub mount: FtpsWorkspaceMount,
}

impl FtpsRootSpec {
    fn check_directory(&self, directory: &DirectoryBinding) -> Result<(), BrowserFailure> {
        if directory.owner != self.owner
            || directory.root != self.root
            || directory.mount_epoch != self.mount_epoch
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        Ok(())
    }

    fn check_entry(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<(), BrowserFailure> {
        self.check_directory(parent)?;
        if entry
            .key
            .name
            .bytes()
            .iter()
            .any(|byte| matches!(byte, b'\r' | b'\n'))
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        Ok(())
    }

    fn locators(&self) -> LocatorLimits {
        let mount = self.mount.root.absolute_path();
        LocatorLimits {
            raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
            locator_bytes: MAX_FTPS_PATH_BYTES
                .saturating_sub(mount.len() + usize::from(mount != "/")),
            metadata_bytes: 0,
            depth: MAX_FTPS_PATH_DEPTH - Path::new(&mount[1..]).components().count(),
        }
    }
}

pub(crate) struct FtpsDriver {
    storage: Arc<StorageAccess>,
    root: Mutex<FtpsRootSpec>,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
}

impl FtpsDriver {
    pub(crate) fn new(
        storage: Arc<StorageAccess>,
        root: FtpsRootSpec,
        scheduler: Scheduler,
        clock: Arc<dyn BrowserClock>,
    ) -> Self {
        Self {
            storage,
            root: Mutex::new(root),
            scheduler,
            clock,
        }
    }

    fn root(&self) -> MutexGuard<'_, FtpsRootSpec> {
        self.root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn rebind(&self, root: FtpsRootSpec) {
        *self.root() = root;
    }

    fn grant(&self, request: &PreparationRequest) -> Result<FtpsGrant, BrowserFailure> {
        let root = self.root();
        if request.binding.as_ref() != Some(&root.binding)
            || request.acquisition != acquisition(&root.mount)
            || request.completion_rule != COMPLETION
        {
            return Err(failure(BrowserErrorCode::Revoked));
        }
        root.check_directory(&request.directory)?;
        if request.scope != NativeScope::Directory {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let locator = root
            .mount
            .directory(Path::new(OsStr::from_bytes(&request.directory.locator)))
            .map_err(ftps_failure)?;
        let envelope = ftps_directory_envelope(
            request.limits.source_bytes,
            u32::try_from(request.limits.entries).unwrap_or(u32::MAX),
        );
        let session = root
            .mount
            .session(&self.storage)
            .map_err(|error| ftps_failure(error.reason))?;
        let operation = self
            .storage
            .begin_operation(
                session,
                envelope,
                Some(Instant::now() + request.limits.wall),
            )
            .map_err(|error| ftps_failure(error.reason))?;
        Ok(FtpsGrant {
            storage: Arc::clone(&self.storage),
            scope: RequestScope { session, operation },
            locator,
            reserve_attempt: request.scheduling_class != BrowserInterest::ForegroundDirect,
        })
    }
}

impl NamespaceDriver for FtpsDriver {
    type Grant = FtpsGrant;
    type Stop = StorageStop;
    type Continuation = Infallible;
    type Operation = FtpsOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        let root = self.root();
        root.check_entry(parent, entry)?;
        path_child_locator(parent, entry, root.locators())
    }

    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if entry.kind != BrowserEntryKind::File {
            return self.child_locator(parent, entry);
        }
        let root = self.root();
        root.check_entry(parent, entry)?;
        let name = entry.key.name.bytes();
        if entry.key.facet != BrowserFacet::Name
            || matches!(name, b"." | b"..")
            || name.contains(&0)
            || name.contains(&b'/')
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            &parent.locator,
            if parent.locator.is_empty() || parent.locator.ends_with(b"/") {
                b""
            } else {
                b"/"
            },
            name,
            root.locators(),
        )
    }

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let root = self.root();
        root.check_directory(directory)?;
        fn capability<T>(value: T) -> Capability<T> {
            Capability {
                value: Some(value),
                qualification: qualification(None),
            }
        }
        let mut probe = capability(ProbeSupport::None);
        probe.qualification.client = BrowserQualificationState::Unsupported;
        Ok(SourceTraits {
            epoch: CapabilityEpoch(1),
            endpoint: EndpointKind::Ftps,
            binding: Some(root.binding.clone()),
            enumeration: capability(EnumerationMode::NonResumableStream),
            comparator: capability(BrowserComparator::NoGlobalOrder),
            continuation: capability(CrossOperationContinuation::RestartOnly),
            positioning: capability(Positioning::ForwardOnly),
            consistency: capability(PageConsistency::TraversalObservation),
            completion: capability(SIGNAL),
            probe,
            identity: capability(CrossOperationIdentity::None),
            lookup: capability(NameLookup::Unknown),
            hints: capability(ChangeHints::None),
            containment: capability(NamespaceContainment::PathPrecheckOnly),
            metadata: capability(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: false,
            }),
            completion_rule: COMPLETION,
        })
    }

    fn new_stop_handle(&self, operation: OperationId) -> Self::Stop {
        StorageStop::new(operation)
    }

    async fn prepare(
        &self,
        mut request: PreparationRequest,
        stop: Self::Stop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        let result = async {
            if stop.operation != request.id || stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            request.limits.wall = request.limits.wall.min(LIST_DIRECTORY_ENVELOPE.wall_time());
            let reservation = self.scheduler.reserve(
                Account::observation(&request.directory, request.binding.as_ref()),
                LiveResources {
                    bytes: (std::mem::size_of::<FtpsGrant>() + MAX_FTPS_PATH_BYTES) as u64,
                    ..LiveResources::default()
                },
            )?;
            let started_at = self.clock.now();
            if started_at >= request.reservation_deadline {
                return Err(limited(BrowserLimitReason::Deadline));
            }
            let grant = self.grant(&request)?;
            let borrow = self.storage.prepare_ftps_operation(grant.scope);
            tokio::pin!(borrow);
            tokio::select! {
                biased;
                () = stop.canceled.cancelled() => {
                    self.storage.cancel_operation(grant.scope.operation);
                    borrow.await
                }
                result = &mut borrow => result,
            }
            .map_err(|error| ftps_failure(error.reason))?;
            if stop.canceled.is_cancelled() {
                return Err(failure(BrowserErrorCode::Cancelled));
            }
            Ok((grant, reservation, started_at))
        }
        .await;
        match result {
            Ok((grant, reservation, started_at)) => Ok(Prepared {
                started_at,
                generation: (request.acquisition == BrowserLeaseAcquisition::FreshPerOperation)
                    .then_some(Generation {
                        id: GenerationId(request.id.0),
                        expires: None,
                    }),
                request,
                grant,
                reservations: Box::new(reservation),
                preparation_cost: WorkCost::default(),
                reject_grant: release_idle_prepared,
            }),
            Err(failure) => Err(Box::new(PreparationFailure {
                operation: request.id,
                binding: request.binding,
                failure,
                cost: WorkCost::default(),
                retained: None,
                directory_observation: None,
            })),
        }
    }

    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        if !matches!(work, NamespaceWork::Enumerate(EnumerationStart::Beginning))
            || prepared.slice.scope != NativeScope::Directory
        {
            return Err(prepared.reject(failure(BrowserErrorCode::UnsupportedPath)));
        }
        if stop.operation != prepared.slice.id || stop.canceled.is_cancelled() {
            return Err(prepared.reject(failure(BrowserErrorCode::Cancelled)));
        }
        if self.clock.now() >= prepared.slice.deadline {
            return Err(prepared.reject(failure(BrowserErrorCode::OperationExpired)));
        }
        Ok(FtpsOperation::new(
            prepared,
            stop,
            authority,
            self.scheduler.clone(),
        ))
    }
}

pub(crate) struct FtpsGrant {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
    locator: RemoteLocator,
    reserve_attempt: bool,
}

impl Drop for FtpsGrant {
    fn drop(&mut self) {
        self.storage.cancel_operation(self.scope.operation);
    }
}

fn qualification(reason: Option<BrowserQualificationReason>) -> BrowserQualification {
    use BrowserQualificationState::{Supported, Unknown, Unsupported};
    BrowserQualification {
        client: Supported,
        server: if reason.is_some() {
            Unsupported
        } else {
            Unknown
        },
        configuration: Supported,
        application: Supported,
        reason,
    }
}

fn ftps_failure(error: StorageFailure) -> BrowserFailure {
    use BrowserErrorCode as Code;
    use BrowserQualificationReason as Qualification;
    match error {
        StorageFailure::Ftps(FtpsFailure::MachineListingUnavailable) => {
            let mut refused = failure(Code::UnsupportedPath);
            refused.qualification_reason = Some(Qualification::MachineListingUnavailable);
            refused
        }
        StorageFailure::Ftps(
            FtpsFailure::TlsRefused
            | FtpsFailure::DataProtectionRefused
            | FtpsFailure::DataCertificateMismatch,
        ) => {
            let mut refused = failure(Code::UnsupportedPath);
            refused.qualification_reason = Some(Qualification::TlsListingNotQualified);
            refused
        }
        StorageFailure::Ftps(
            FtpsFailure::CertificateAwaitingReview
            | FtpsFailure::CertificateKeyNotProven
            | FtpsFailure::CertificateUnusable,
        ) => failure(Code::TrustChanged),
        StorageFailure::Ftps(FtpsFailure::CertificateObservationCapacity) => {
            limited(BrowserLimitReason::ResourceCapacity)
        }
        StorageFailure::Ftps(FtpsFailure::VaultLocked) => failure(Code::CredentialUnavailable),
        StorageFailure::Ftps(FtpsFailure::ListingInterrupted) => failure(Code::EndpointUnavailable),
        StorageFailure::Limit(prisena_storage_access::LimitAxis::ProcessQueue) => {
            limited(BrowserLimitReason::ResourceCapacity)
        }
        StorageFailure::UnsupportedConfiguration => failure(Code::UnsupportedPath),
        error => browser_failure(error),
    }
}
