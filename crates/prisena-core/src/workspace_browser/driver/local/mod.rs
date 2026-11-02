//! Native-only Local adapter and opt-in application's bounded auto calibration.

mod budget;
mod operation;
mod sync;
pub(crate) use sync::LocalSync;
#[cfg(test)]
mod tests;
mod watch;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Weak};

use prisena_format_plugin_host::root_handle::{
    DirectoryHandle, DirectoryIdentity, RootHandle, VolumeFacts, VolumeKind,
};

use crate::workspace_browser::{contract::*, wire::*};
pub(crate) use budget::LocalBudget;
use budget::Payment;
pub(crate) use operation::{LocalContinuation, LocalOperation};

// Historical workspace_root.rs scan/visible caps (MAX_DIRECTORY_SCAN_ENTRIES,
// MAX_VISIBLE_ENTRIES_PER_DIRECTORY); these are not D8 defaults.
pub(crate) const BASELINE_SCAN_ENTRIES: usize = baseline::LOCAL_SCANNED_PER_DIRECTORY;
pub(crate) const BASELINE_VISIBLE_ENTRIES: usize = baseline::LOCAL_VISIBLE_PER_DIRECTORY;

#[derive(Clone, Copy)]
pub(crate) struct LocalLimits {
    pub directories: usize,
    pub scan_entries: usize,
    pub probe_entries: usize,
    pub probes: ProbeLimits,
    pub locator: LocatorLimits,
    pub watch_latency: std::time::Duration,
}

impl LocalLimits {
    /// CR-1 value adopted 2026-10-31 (revisable by measurement): #923 measured the watcher with
    /// 50 ms configured latency. Existing Local reach stays 10k scanned/5k visible.
    pub fn proposed_v1(policy: &crate::workspace_browser::policy::Policy) -> Self {
        Self {
            directories: policy
                .projection
                .directories
                .count
                .min(baseline::ROOT_CACHED_DIRECTORIES),
            scan_entries: baseline::LOCAL_SCANNED_PER_DIRECTORY,
            probe_entries: baseline::LOCAL_SCANNED_PER_DIRECTORY,
            probes: policy.probes,
            locator: LocatorLimits {
                raw_name_bytes: policy
                    .locators
                    .raw_name_bytes
                    .min(prisena_format_plugin_host::root_handle::MAX_LOCAL_NAME_BYTES),
                ..policy.locators
            },
            watch_latency: std::time::Duration::from_millis(50),
        }
    }
    fn binding_bytes(self) -> Result<usize, BrowserFailure> {
        self.locator
            .locator_bytes
            .checked_mul(3)
            .and_then(|n| {
                self.locator
                    .depth
                    .checked_mul(64)
                    .and_then(|depth| n.checked_add(depth))
            })
            .and_then(|n| n.checked_add(2048))
            .ok_or_else(budget::capacity)
    }
    fn operation_bytes(self) -> Result<usize, BrowserFailure> {
        self.probes
            .per_operation
            .bytes
            .checked_mul(3)
            .and_then(|n| {
                self.locator
                    .locator_bytes
                    .checked_mul(4)
                    .and_then(|paths| n.checked_add(paths))
            })
            .and_then(|n| {
                self.probes
                    .per_operation
                    .count
                    .checked_mul(2048)
                    .and_then(|probes| n.checked_add(probes))
            })
            .and_then(|n| n.checked_add(8192))
            .ok_or_else(budget::capacity)
    }
}

/// WP2 supplies its process-global allocator and monotonic clock domain.
pub(crate) type EpochIssuer =
    Arc<dyn Fn() -> Result<DirectoryBindingEpoch, BrowserFailure> + Send + Sync>;

pub(crate) struct LocalDriver {
    root: Arc<PaidRoot>,
    owner: NativeOwner,
    root_id: BrowserRootId,
    mount: MountAuthorityEpoch,
    limits: LocalLimits,
    budget: Arc<LocalBudget>,
    epochs: EpochIssuer,
    clock: Arc<dyn BrowserClock>,
    directories: Mutex<Vec<Weak<BoundDirectory>>>,
    watch_active: Arc<AtomicBool>,
    sync: Option<Arc<LocalSync>>,
}

struct PaidRoot {
    volume: VolumeFacts,
    handle: Arc<RootHandle>,
    _payment: Arc<Payment>,
}

pub(crate) struct LocalDirectory(Arc<BoundDirectory>);

impl LocalDirectory {
    pub fn binding(&self) -> &DirectoryBinding {
        &self.0.binding
    }
}

struct BoundDirectory {
    handle: DirectoryHandle,
    binding: DirectoryBinding,
    traits: SourceTraits,
    invalid: AtomicBool,
    _root: Arc<PaidRoot>,
    _payment: Arc<Payment>,
}

impl BoundDirectory {
    fn validate(&self) -> Result<(), BrowserFailure> {
        if self.invalid.load(Ordering::Acquire) {
            return Err(fail(BrowserErrorCode::ContinuationInvalid));
        }
        self.handle.validate().map_err(|error| {
            // Permission/I/O failure proves no identity change. Revalidation is
            // still required; none of these failures implies a leaf absence.
            let failure = io_failure(error);
            if matches!(
                failure.code,
                BrowserErrorCode::ContinuationInvalid
                    | BrowserErrorCode::NotFound
                    | BrowserErrorCode::UnsupportedPath
            ) {
                self.invalid.store(true, Ordering::Release);
            }
            failure
        })
    }
}

#[derive(Clone)]
pub(crate) struct LocalStop {
    operation: OperationId,
    reason: Arc<AtomicU8>,
}

impl StopHandle for LocalStop {
    fn request_stop(&self, reason: StopReason) {
        let code = match reason {
            StopReason::Capacity => 1,
            StopReason::Deadline => 2,
            StopReason::Cancelled => 3,
            StopReason::OwnerReleased => 4,
            StopReason::Revoked => 5,
            StopReason::Rebinding => 6,
        };
        // A terminal stop can strengthen a pause; a later pause never revives it.
        let _ = self
            .reason
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (old == 0 || (old <= 2 && code > 2)).then_some(code)
            });
    }
}

impl LocalStop {
    fn check(&self) -> Result<(), BrowserFailure> {
        if self.reason().is_some() {
            Err(fail(BrowserErrorCode::Cancelled))
        } else {
            Ok(())
        }
    }
    fn reason(&self) -> Option<StopReason> {
        match self.reason.load(Ordering::Acquire) {
            1 => Some(StopReason::Capacity),
            2 => Some(StopReason::Deadline),
            3 => Some(StopReason::Cancelled),
            4 => Some(StopReason::OwnerReleased),
            5 => Some(StopReason::Revoked),
            6 => Some(StopReason::Rebinding),
            _ => None,
        }
    }
    fn allows_transfer(&self) -> bool {
        matches!(
            self.reason(),
            None | Some(StopReason::Capacity | StopReason::Deadline)
        )
    }
}

pub(crate) struct LocalGrant {
    directory: Arc<BoundDirectory>,
    stop: LocalStop,
    operation: OperationId,
    activity: Arc<Payment>,
    frozen: PreparationRequest,
    capability: Option<CapabilityFinding>,
    started: Tick,
}

struct LocalBindingFailure {
    failure: BrowserFailure,
    observation: Option<Box<DirectoryObservation>>,
}
impl From<BrowserFailure> for LocalBindingFailure {
    fn from(failure: BrowserFailure) -> Self {
        Self {
            failure,
            observation: None,
        }
    }
}
impl LocalBindingFailure {
    fn io(error: std::io::Error) -> Self {
        let observation = match error.kind() {
            std::io::ErrorKind::NotADirectory => Some(DirectoryObservation::ReplacedByNonDirectory),
            std::io::ErrorKind::NotFound => Some(DirectoryObservation::AbsentInAuthorizedView),
            _ => None,
        };
        Self {
            failure: io_failure(error),
            observation: observation.map(Box::new),
        }
    }
}

impl LocalDriver {
    #[allow(clippy::too_many_arguments)]
    pub async fn open(
        path: &Path,
        owner: NativeOwner,
        root_id: BrowserRootId,
        mount: MountAuthorityEpoch,
        limits: LocalLimits,
        budget: Arc<LocalBudget>,
        epochs: EpochIssuer,
        clock: Arc<dyn BrowserClock>,
    ) -> Result<Self, BrowserFailure> {
        if limits.scan_entries < BASELINE_SCAN_ENTRIES
            || limits.directories == 0
            || limits.locator.depth == 0
            || root_id.0.is_empty()
            || root_id.0.len() > MAX_BROWSER_REFERENCE_BYTES
            || limits.probes.per_operation.count == 0
            || path.as_os_str().len() > limits.locator.locator_bytes
        {
            return Err(fail(BrowserErrorCode::Limit));
        }
        limits.binding_bytes()?;
        limits.operation_bytes()?;
        let payment = budget.reserve(LiveResources {
            file_descriptors: 1,
            bytes: limits
                .locator
                .locator_bytes
                .checked_add(512)
                .ok_or_else(budget::capacity)? as u64,
            ..LiveResources::default()
        })?;
        let transient = budget.reserve(LiveResources {
            file_descriptors: 3,
            tasks: 1,
            ..LiveResources::default()
        })?;
        let _until_join = Arc::clone(&transient);
        let path = path.to_owned();
        let root = tokio::task::spawn_blocking(move || {
            let _transient = transient;
            RootHandle::open_owned(&path, payment.clone()).and_then(|handle| {
                let volume = handle.open_directory(Path::new(""))?.volume();
                Ok(Arc::new(PaidRoot {
                    volume,
                    handle,
                    _payment: payment,
                }))
            })
        })
        .await
        .map_err(|_| fail(BrowserErrorCode::UnknownCause))?
        .map_err(io_failure)?;
        Ok(Self {
            root,
            owner,
            root_id,
            mount,
            limits,
            budget,
            epochs,
            clock,
            directories: Mutex::new(Vec::new()),
            watch_active: Arc::new(AtomicBool::new(false)),
            sync: None,
        })
    }

    /// Adopt the native selection's original descriptor. Source I/O is deferred
    /// to prepare/bind_directory under the core operation reservation.
    #[allow(clippy::too_many_arguments)]
    pub fn from_handle(
        handle: Arc<RootHandle>,
        volume: VolumeFacts,
        owner: NativeOwner,
        root_id: BrowserRootId,
        mount: MountAuthorityEpoch,
        limits: LocalLimits,
        budget: Arc<LocalBudget>,
        epochs: EpochIssuer,
        clock: Arc<dyn BrowserClock>,
    ) -> Result<Self, BrowserFailure> {
        if limits.scan_entries < BASELINE_SCAN_ENTRIES
            || limits.directories == 0
            || limits.locator.depth == 0
            || root_id.0.is_empty()
            || root_id.0.len() > MAX_BROWSER_REFERENCE_BYTES
            || limits.probes.per_operation.count == 0
            || handle.path().as_os_str().len() > limits.locator.locator_bytes
        {
            return Err(fail(BrowserErrorCode::Limit));
        }
        limits.binding_bytes()?;
        limits.operation_bytes()?;
        let payment = budget.reserve(LiveResources {
            file_descriptors: 1,
            bytes: limits.locator.locator_bytes.saturating_add(512) as u64,
            ..Default::default()
        })?;
        Ok(Self {
            root: Arc::new(PaidRoot {
                handle,
                volume,
                _payment: payment,
            }),
            owner,
            root_id,
            mount,
            limits,
            budget,
            epochs,
            clock,
            directories: Mutex::new(Vec::new()),
            watch_active: Arc::new(AtomicBool::new(false)),
            sync: None,
        })
    }

    /// Native sharing seam for WP7; the RootHandle itself retains payment.
    pub fn root_handle(&self) -> Arc<RootHandle> {
        Arc::clone(&self.root.handle)
    }

    /// Memory-only installation. Receipt confirmation still precedes watcher
    /// startup, which the first paid prepare admits and then runs beside the
    /// initial enumeration rather than before it.
    pub fn enable_sync(
        &mut self,
        scheduler: crate::workspace_browser::scheduler::Scheduler,
        wake: Arc<tokio::sync::Notify>,
    ) -> Arc<LocalSync> {
        self.budget.set_release_wake(&wake);
        let sync = Arc::new(LocalSync::new(scheduler, wake));
        self.sync = Some(sync.clone());
        sync
    }
    pub fn sync(&self) -> Option<&Arc<LocalSync>> {
        self.sync.as_ref()
    }

    /// A native, retained-interest binding. Releasing it and all operations
    /// releases the descriptor; the registry stores only bounded weak refs.
    pub async fn bind_directory(&self, relative: &[u8]) -> Result<LocalDirectory, BrowserFailure> {
        self.bind_directory_for(relative, None)
            .await
            .map_err(|error| error.failure)
    }
    async fn bind_directory_for(
        &self,
        relative: &[u8],
        requested: Option<&DirectoryBinding>,
    ) -> Result<LocalDirectory, LocalBindingFailure> {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(relative));
        if relative.len() > self.limits.locator.locator_bytes
            || path.components().count() > self.limits.locator.depth
        {
            return Err(limit(BrowserLimitReason::Bytes).into());
        }
        if path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(fail(BrowserErrorCode::UnsupportedPath).into());
        }
        // Keep pending binds inside the same finite FD/byte budget. Publication
        // under the short registry lock resolves concurrent duplicate binds.
        let payment = self.budget.reserve(LiveResources {
            file_descriptors: 1,
            bytes: self.limits.binding_bytes()? as u64,
            ..LiveResources::default()
        })?;
        let transient = self.budget.reserve(LiveResources {
            file_descriptors: 3,
            tasks: 1,
            ..LiveResources::default()
        })?;
        let _until_join = Arc::clone(&transient);
        let root = Arc::clone(&self.root);
        let path = path.to_owned();
        let handle = tokio::task::spawn_blocking(move || {
            let _transient = transient;
            root.handle.open_directory(&path)
        })
        .await
        .map_err(|_| fail(BrowserErrorCode::UnknownCause))?
        .map_err(LocalBindingFailure::io)?;
        // The process registry allocator may have its own lock. Never call it
        // while holding this Driver's registry; unused epochs are not reused.
        let epoch = match requested {
            Some(binding) => binding.directory_epoch,
            None => (self.epochs)()?,
        };
        let mut directories = self.directories.lock().unwrap_or_else(|p| p.into_inner());
        directories.retain(|d| d.strong_count() != 0);
        for old in directories.iter().filter_map(Weak::upgrade) {
            if old.binding.locator == relative {
                if !old.invalid.load(Ordering::Acquire) && old.handle.same_binding(&handle) {
                    if requested.is_none_or(|binding| *binding == old.binding) {
                        return Ok(LocalDirectory(old));
                    }
                    continue;
                }
                old.invalid.store(true, Ordering::Release);
                // Invalidate currently retained descendants; never scan the source.
                for child in directories.iter().filter_map(Weak::upgrade) {
                    if Path::new(std::ffi::OsStr::from_bytes(&child.binding.locator))
                        .starts_with(path_from_bytes(relative))
                    {
                        child.invalid.store(true, Ordering::Release);
                    }
                }
            }
        }
        if directories.len() >= self.limits.directories {
            return Err(budget::capacity().into());
        }
        let binding = DirectoryBinding {
            expected_identity: requested.and_then(|b| b.expected_identity.clone()),
            owner: self.owner.clone(),
            root: self.root_id.clone(),
            mount_epoch: self.mount,
            directory_epoch: epoch,
            locator: relative.to_vec(),
        };
        let bound = Arc::new(BoundDirectory {
            // Declaration facts have no Driver-minted capability epoch; the core stamps them.
            traits: traits_for(&handle, CapabilityEpoch(0)),
            handle,
            binding,
            invalid: AtomicBool::new(false),
            _root: Arc::clone(&self.root),
            _payment: payment,
        });
        directories.push(Arc::downgrade(&bound));
        Ok(LocalDirectory(bound))
    }

    fn lookup(&self, binding: &DirectoryBinding) -> Result<Arc<BoundDirectory>, BrowserFailure> {
        self.directories
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .find(|d| d.binding == *binding && !d.invalid.load(Ordering::Acquire))
            .ok_or_else(|| fail(BrowserErrorCode::ContinuationInvalid))
    }
}

fn path_from_bytes(bytes: &[u8]) -> &Path {
    use std::os::unix::ffi::OsStrExt;
    Path::new(std::ffi::OsStr::from_bytes(bytes))
}

impl NamespaceDriver for LocalDriver {
    type Grant = LocalGrant;
    type Stop = LocalStop;
    type Continuation = LocalContinuation;
    type Operation = LocalOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(parent, entry, self.limits.locator)
    }

    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        let name = entry.key.name.bytes();
        if entry.key.facet != BrowserFacet::Name
            || matches!(name, b"." | b"..")
            || name.contains(&0)
            || name.contains(&b'/')
        {
            return Err(fail(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            &parent.locator,
            if parent.locator.is_empty() { b"" } else { b"/" },
            name,
            self.limits.locator,
        )
    }
    fn local_directory_witness(
        &self,
        directory: &DirectoryBinding,
    ) -> Option<prisena_format_plugin_host::root_handle::DirectoryWitness> {
        self.lookup(directory)
            .ok()
            .map(|bound| bound.handle.witness())
    }
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        if directory.owner != self.owner
            || directory.root != self.root_id
            || directory.mount_epoch != self.mount
            || directory.locator.len() > self.limits.locator.locator_bytes
        {
            return Err(fail(BrowserErrorCode::UnsupportedPath));
        }
        if self
            .directories
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .any(|bound| bound.binding == *directory && bound.invalid.load(Ordering::Acquire))
        {
            return Err(fail(BrowserErrorCode::ContinuationInvalid));
        }
        Ok(self
            .lookup(directory)
            .map(|bound| bound.traits.clone())
            .unwrap_or_else(|_| {
                if directory.locator.is_empty() {
                    traits_for_volume(self.root.volume, CapabilityEpoch(0))
                } else {
                    unknown_volume_traits()
                }
            }))
    }
    fn new_stop_handle(&self, operation: OperationId) -> LocalStop {
        LocalStop {
            operation,
            reason: Arc::new(AtomicU8::new(0)),
        }
    }
    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: LocalStop,
    ) -> PreparationResult<Prepared<LocalGrant>> {
        let previous = self
            .source_traits(&request.directory)
            .map_err(|failure| preparation_failure(request.id, failure))?;
        let directory = match self.lookup(&request.directory) {
            Ok(directory) => directory,
            Err(_) => {
                self.bind_directory_for(&request.directory.locator, Some(&request.directory))
                    .await
                    .map_err(|error| {
                        let mut failure = preparation_failure(request.id, error.failure);
                        failure.directory_observation =
                            error.observation.map(|observation| *observation);
                        failure
                    })?
                    .0
            }
        };
        let result = (|| {
            stop.check()?;
            if request.owner != request.directory.owner
                || request.binding.is_some()
                || request.id != stop.operation
                || request.acquisition != BrowserLeaseAcquisition::NoCredential
                || request.completion_rule != CompletionRule::LocalOperationDeadline
                || !matches!(
                    request.scope,
                    NativeScope::Directory | NativeScope::NameBindings { .. }
                )
            {
                return Err(fail(BrowserErrorCode::UnsupportedPath));
            }
            if self.clock.now() >= request.reservation_deadline {
                return Err(fail(BrowserErrorCode::OperationExpired));
            }
            if let NativeScope::NameBindings { keys } = &request.scope {
                let bytes = keys.iter().try_fold(
                    keys.capacity()
                        .checked_mul(std::mem::size_of::<RawKey>())
                        .ok_or_else(budget::capacity)?,
                    |bytes, key| {
                        if !valid_name(key.name.bytes(), self.limits.locator.raw_name_bytes)
                            || key.facet != BrowserFacet::Name
                            || key.comparator != BrowserComparator::NoGlobalOrder
                        {
                            return Err(fail(BrowserErrorCode::UnsupportedPath));
                        }
                        bytes
                            .checked_add(key.name.bytes().len())
                            .ok_or_else(budget::capacity)
                    },
                )?;
                if keys.is_empty()
                    || keys.len() > self.limits.probes.per_operation.count
                    || bytes > self.limits.probes.per_operation.bytes
                {
                    return Err(limit(BrowserLimitReason::Bytes));
                }
            }
            let payment = self.budget.reserve(LiveResources {
                bytes: self.limits.operation_bytes()? as u64,
                ..LiveResources::default()
            })?;
            let activity = self.budget.reserve(LiveResources {
                file_descriptors: 3,
                tasks: 1,
                ..LiveResources::default()
            })?;
            Ok((directory, payment, activity))
        })();
        let (directory, reservations, activity) =
            result.map_err(|failure| preparation_failure(request.id, failure))?;
        if let Some(sync) = &self.sync {
            sync.start(self, &request).await;
            stop.check()
                .map_err(|failure| preparation_failure(request.id, failure))?;
        }
        let capability = (previous != directory.traits).then(|| CapabilityFinding {
            enumeration: directory.traits.enumeration.qualification.clone(),
            completion: directory.traits.completion.qualification.clone(),
        });
        let started = self.clock.now();
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            started_at: started,
            generation: None,
            grant: LocalGrant {
                directory,
                stop,
                operation: request.id,
                activity,
                frozen: request.clone(),
                capability,
                started,
            },
            request,
            reservations: Box::new(reservations),
            preparation_cost: WorkCost::default(),
        })
    }
    fn begin(
        &self,
        prepared: PreparedOperation<LocalGrant>,
        work: NamespaceWork<LocalContinuation>,
        stop: LocalStop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<LocalOperation> {
        if !Arc::ptr_eq(&prepared.grant.directory._root, &self.root) {
            return Err(prepared.reject(fail(BrowserErrorCode::ContinuationInvalid)));
        }
        LocalOperation::begin(
            prepared,
            work,
            stop,
            authority,
            Arc::clone(&self.budget),
            self.limits,
            Arc::clone(&self.clock),
        )
    }
}

fn unknown_volume_traits() -> SourceTraits {
    let mut traits = traits_for_volume(
        VolumeFacts {
            device: 0,
            local: false,
            case_sensitive: None,
            kind: VolumeKind::Other([0; 16]),
        },
        CapabilityEpoch(0),
    );
    traits.completion.qualification.server = BrowserQualificationState::Unknown;
    traits.hints.qualification.server = BrowserQualificationState::Unknown;
    // An unprepared child has no observed volume locality yet.
    traits.enumeration.qualification.reason = None;
    traits
}

fn traits_for(handle: &DirectoryHandle, epoch: CapabilityEpoch) -> SourceTraits {
    traits_for_volume(handle.volume(), epoch)
}

fn traits_for_volume(volume: VolumeFacts, epoch: CapabilityEpoch) -> SourceTraits {
    fn cap<T>(value: T) -> Capability<T> {
        Capability {
            value: Some(value),
            qualification: BrowserQualification {
                reason: None,
                client: BrowserQualificationState::Supported,
                server: BrowserQualificationState::Supported,
                configuration: BrowserQualificationState::Supported,
                application: BrowserQualificationState::NotQualified,
            },
        }
    }
    let known_volume =
        volume.local && matches!(volume.kind, VolumeKind::Apfs | VolumeKind::HfsPlus);
    let lookup = match volume.case_sensitive {
        Some(true) => NameLookup::VolumeCaseSensitive,
        Some(false) => NameLookup::VolumeCaseInsensitivePreservingSpelling,
        None => NameLookup::Unknown,
    };
    let mut traits = SourceTraits {
        epoch,
        endpoint: EndpointKind::LocalVolume,
        binding: None,
        enumeration: cap(EnumerationMode::NonResumableStream),
        comparator: cap(BrowserComparator::NoGlobalOrder),
        continuation: cap(CrossOperationContinuation::ObservationOwnedStream),
        positioning: cap(Positioning::ForwardOnly),
        consistency: cap(PageConsistency::TraversalObservation),
        completion: cap(CompletionSignal::DirectoryStreamEnd),
        probe: cap(ProbeSupport::Name(ProbeKind::ExactName)),
        identity: cap(if known_volume {
            CrossOperationIdentity::DevInoBirthtime
        } else {
            CrossOperationIdentity::None
        }),
        lookup: cap(lookup),
        hints: cap(if volume.local {
            ChangeHints::FseventsInvalidation
        } else {
            ChangeHints::None
        }),
        containment: cap(if known_volume {
            NamespaceContainment::DescriptorRelativeNoFollow
        } else {
            NamespaceContainment::Unknown
        }),
        metadata: cap(NaturalMetadata {
            size: true,
            modified: true,
            etag: false,
            native_identity: known_volume,
        }),
        completion_rule: CompletionRule::LocalOperationDeadline,
    };
    if !known_volume {
        traits.enumeration.qualification.server = BrowserQualificationState::Unknown;
        traits.probe.qualification.server = BrowserQualificationState::Unknown;
        traits.identity.qualification.server = BrowserQualificationState::Unknown;
        traits.containment.qualification.server = BrowserQualificationState::Unknown;
        traits.metadata.qualification.server = BrowserQualificationState::Unknown;
        if volume.local {
            traits.hints.qualification.server = BrowserQualificationState::Unknown;
        }
    }
    if !volume.local {
        traits.enumeration.qualification.reason =
            Some(BrowserQualificationReason::LocalNetworkVolumePolling);
    }
    if volume.case_sensitive.is_none() {
        traits.lookup.qualification.server = BrowserQualificationState::Unknown;
    }
    traits
}

fn identity(value: DirectoryIdentity) -> NativeObjectIdentity {
    NativeObjectIdentity::Local {
        device: value.device,
        inode: value.inode,
        birth_seconds: value.birth_seconds,
        birth_nanos: value.birth_nanos,
    }
}
fn valid_name(bytes: &[u8], max: usize) -> bool {
    !bytes.is_empty()
        && bytes.len() <= max
        && !matches!(bytes, b"." | b"..")
        && !bytes.contains(&b'/')
        && !bytes.contains(&0)
}
fn fail(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}
fn limit(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}
fn io_failure(error: std::io::Error) -> BrowserFailure {
    use std::io::ErrorKind;
    // Darwin no-follow may report ENOTDIR or ELOOP depending on OS version.
    if matches!(error.raw_os_error(), Some(code) if code == rustix::io::Errno::LOOP.raw_os_error() || code == rustix::io::Errno::NOTDIR.raw_os_error())
    {
        return fail(BrowserErrorCode::ContinuationInvalid);
    }
    fail(match error.kind() {
        ErrorKind::NotFound => BrowserErrorCode::NotFound,
        ErrorKind::PermissionDenied => BrowserErrorCode::PermissionDenied,
        ErrorKind::InvalidData | ErrorKind::NotADirectory => BrowserErrorCode::ContinuationInvalid,
        _ => BrowserErrorCode::UnknownCause,
    })
}
fn preparation_failure(operation: OperationId, failure: BrowserFailure) -> Box<PreparationFailure> {
    Box::new(PreparationFailure {
        directory_observation: None,
        operation,
        binding: None,
        failure,
        cost: WorkCost::default(),
        retained: None,
    })
}
