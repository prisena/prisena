//! WP4's native-only Local adapter. WP7 installs it; WP8 enables calibration.

mod budget;
mod operation;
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
pub(crate) type LocalClock = Arc<dyn Fn() -> Tick + Send + Sync>;

pub(crate) struct LocalDriver {
    root: Arc<PaidRoot>,
    owner: NativeOwner,
    root_id: BrowserRootId,
    mount: MountAuthorityEpoch,
    limits: LocalLimits,
    budget: Arc<LocalBudget>,
    epochs: EpochIssuer,
    clock: LocalClock,
    directories: Mutex<Vec<Weak<BoundDirectory>>>,
    watch_active: Arc<AtomicBool>,
}

struct PaidRoot {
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
    started: Tick,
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
        clock: LocalClock,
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
            RootHandle::open_owned(&path, payment.clone()).map(|handle| {
                Arc::new(PaidRoot {
                    handle,
                    _payment: payment,
                })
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
        })
    }

    /// Native sharing seam for WP7; the RootHandle itself retains payment.
    pub fn root_handle(&self) -> Arc<RootHandle> {
        Arc::clone(&self.root.handle)
    }

    /// A native, retained-interest binding. Releasing it and all operations
    /// releases the descriptor; the registry stores only bounded weak refs.
    pub async fn bind_directory(&self, relative: &[u8]) -> Result<LocalDirectory, BrowserFailure> {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(relative));
        if relative.len() > self.limits.locator.locator_bytes
            || path.components().count() > self.limits.locator.depth
        {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        if path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(fail(BrowserErrorCode::UnsupportedPath));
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
        .map_err(io_failure)?;
        // The process registry allocator may have its own lock. Never call it
        // while holding this Driver's registry; unused epochs are not reused.
        let epoch = (self.epochs)()?;
        let mut directories = self.directories.lock().unwrap_or_else(|p| p.into_inner());
        directories.retain(|d| d.strong_count() != 0);
        for old in directories.iter().filter_map(Weak::upgrade) {
            if old.binding.locator == relative {
                if !old.invalid.load(Ordering::Acquire) && old.handle.same_binding(&handle) {
                    return Ok(LocalDirectory(old));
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
            return Err(budget::capacity());
        }
        let binding = DirectoryBinding {
            owner: self.owner.clone(),
            root: self.root_id.clone(),
            mount_epoch: self.mount,
            directory_epoch: epoch,
            locator: relative.to_vec(),
        };
        let bound = Arc::new(BoundDirectory {
            traits: traits_for(&handle, CapabilityEpoch(epoch.get())),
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

    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        Ok(self.lookup(directory)?.traits.clone())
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
        let result = (|| {
            stop.check()?;
            let directory = self.lookup(&request.directory)?;
            if request.owner != request.directory.owner
                || request.binding.is_some()
                || request.id != stop.operation
                || request.acquisition != BrowserLeaseAcquisition::NoCredential
                || request.capability_epoch != directory.traits.epoch
                || request.completion_rule != CompletionRule::LocalOperationDeadline
                || !matches!(
                    request.scope,
                    NativeScope::Directory | NativeScope::NameBindings { .. }
                )
            {
                return Err(fail(BrowserErrorCode::UnsupportedPath));
            }
            if (self.clock)() >= request.reservation_deadline {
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
        let started = (self.clock)();
        Ok(Prepared {
            started_at: started,
            generation: None,
            grant: LocalGrant {
                directory,
                stop,
                operation: request.id,
                activity,
                frozen: request.clone(),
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

fn traits_for(handle: &DirectoryHandle, epoch: CapabilityEpoch) -> SourceTraits {
    traits_for_volume(handle.volume(), epoch)
}

fn traits_for_volume(volume: VolumeFacts, epoch: CapabilityEpoch) -> SourceTraits {
    fn cap<T>(value: T) -> Capability<T> {
        Capability {
            value: Some(value),
            qualification: BrowserQualification {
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
        code,
        limiting_axis: None,
    }
}
fn limit(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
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
        operation,
        binding: None,
        failure,
        cost: WorkCost::default(),
        retained: None,
    })
}
