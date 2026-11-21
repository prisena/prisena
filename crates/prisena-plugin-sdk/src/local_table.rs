//! Fixed, descriptor-backed table inputs. Format semantics select the recipe.
//! All synchronous work belongs in the caller's existing blocking capture task.

use std::fs::Metadata;
use std::io::Read;
use std::mem::size_of;
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use bytes::Bytes;
use prisena_capture::{
    CaptureFailure, CaptureReservation, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterSourceAuthority, LOCAL_TABLE_LISTING_SCRATCH_BYTES,
    LocalSourceDirectory, LocalSourceDirectoryListing, LocalSourceTreeLimits, LocalSourceWitness,
};

use crate::local_source::{LocalSource, local_source_io_detail};
use crate::plugin_support::source_access_failure;

#[path = "table_member_reads.rs"]
pub mod query_reads;

pub const TABLE_READ_QUANTUM: usize = 64 * 1024;
const LISTING_TEMPORARY_DESCRIPTORS: usize = 4;
const MEMBER_OPEN_DESCRIPTORS: usize = 2;
static NEXT_INPUT: AtomicU64 = AtomicU64::new(1);
type Check<'a> = &'a mut dyn FnMut() -> Result<(), AdapterFailure>;

#[derive(Clone, Copy)]
enum ReadFailure {
    Range,
    Allocation,
    Read,
    Changed,
}
#[derive(Clone, Copy)]
enum ReadPhase {
    Attempt,
    Completion,
}
/// The held-FD algorithm stays here; only its accounting and current gates vary.
trait ReadPolicy {
    type Error;
    type Permit: Send + 'static;
    type Ticket;
    fn failure(&mut self, failure: ReadFailure) -> Self::Error;
    fn source_failure(&mut self, failure: AdapterFailure) -> Self::Error;
    fn io_failure(&mut self, _: std::io::Error) -> Self::Error {
        self.failure(ReadFailure::Read)
    }
    fn check(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        phase: ReadPhase,
    ) -> Result<(), Self::Error>;
    fn reserve(&mut self, length: usize) -> Result<Self::Permit, Self::Error>;
    fn capacity(&mut self, _: usize, _: usize) -> Result<(), Self::Error> {
        Ok(())
    }
    fn charge(&mut self, requested: u64) -> Result<Self::Ticket, Self::Error>;
    fn settle(&mut self, ticket: Self::Ticket, delivered: u64) -> Result<(), Self::Error>;
    fn complete(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        result: std::io::Result<usize>,
    ) -> Result<usize, Self::Error> {
        // Preserve the original CaptureRuntime wrapper's post-gate/error order.
        self.check(input, index, ReadPhase::Completion)?;
        result.map_err(|error| self.io_failure(error))
    }
    fn read(
        &mut self,
        reader: &mut crate::local_source::LocalSourceReader,
        output: &mut [u8],
    ) -> std::io::Result<usize> {
        reader.read(output)
    }
}

struct CaptureReadPolicy<'a, 'check> {
    runtime: &'a CaptureRuntime,
    check: Check<'check>,
}
impl ReadPolicy for CaptureReadPolicy<'_, '_> {
    type Error = AdapterFailure;
    type Permit = CaptureReservation;
    type Ticket = u64;
    fn failure(&mut self, kind: ReadFailure) -> AdapterFailure {
        failure(match kind {
            ReadFailure::Range => "invalidReadRange",
            ReadFailure::Allocation => "tableInputAllocation",
            ReadFailure::Read => "sourceReadFailed",
            ReadFailure::Changed => "sourceChanged",
        })
    }
    fn source_failure(&mut self, failure: AdapterFailure) -> AdapterFailure {
        failure
    }
    fn check(
        &mut self,
        input: &FrozenTableInput,
        index: usize,
        _: ReadPhase,
    ) -> Result<(), AdapterFailure> {
        self.runtime.check_live().map_err(capture_failure)?;
        input.verify_member(index, self.check)
    }
    fn reserve(&mut self, length: usize) -> Result<CaptureReservation, AdapterFailure> {
        self.runtime
            .reserve(ResourceDelta::default().working_bytes(
                (length + size_of::<ReadBuffer<CaptureReservation>>() + 2 * size_of::<usize>())
                    as u64,
            ))
            .map_err(capture_failure)
    }
    fn charge(&mut self, requested: u64) -> Result<u64, AdapterFailure> {
        self.runtime
            .charge_metadata_source_read(requested)
            .map_err(capture_failure)?;
        Ok(requested)
    }
    fn settle(&mut self, requested: u64, delivered: u64) -> Result<(), AdapterFailure> {
        self.runtime
            .finish_metadata_source_read(requested, delivered)
            .map_err(capture_failure)
    }
}

/// One verification algorithm, with separate legacy and current-Query payment
/// and request gates. Implementations never create a second source authority.
trait VerifyPolicy {
    type Error;
    type Permit;
    fn source_failure(&mut self, failure: AdapterFailure) -> Self::Error;
    fn busy(&mut self) -> Self::Error;
    fn check(&mut self, input: &FrozenTableInput) -> Result<(), Self::Error>;
    fn reserve_listing(&mut self, bytes: usize) -> Result<Self::Permit, Self::Error>;
    fn list(
        &mut self,
        input: &FrozenTableInput,
        directory: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
    ) -> Result<LocalSourceDirectoryListing, Self::Error>;
    fn listing_capacity(
        &mut self,
        _: &LocalSourceDirectoryListing,
        _: LocalSourceTreeLimits,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn member(&mut self, input: &FrozenTableInput, index: usize) -> Result<(), Self::Error>;
}
struct CaptureVerifyPolicy<'a, 'check> {
    runtime: &'a CaptureRuntime,
    check: Check<'check>,
}
impl VerifyPolicy for CaptureVerifyPolicy<'_, '_> {
    type Error = AdapterFailure;
    type Permit = CaptureReservation;
    fn source_failure(&mut self, failure: AdapterFailure) -> AdapterFailure {
        failure
    }
    fn busy(&mut self) -> AdapterFailure {
        failure("tableInputDescriptorLimit")
    }
    fn check(&mut self, input: &FrozenTableInput) -> Result<(), AdapterFailure> {
        self.runtime.check_live().map_err(capture_failure)?;
        gate(input.access.as_ref(), self.check)
    }
    fn reserve_listing(&mut self, bytes: usize) -> Result<CaptureReservation, AdapterFailure> {
        self.runtime
            .reserve(
                ResourceDelta::default()
                    .working_bytes(bytes as u64)
                    .opaque_handles(LISTING_TEMPORARY_DESCRIPTORS as u64),
            )
            .map_err(capture_failure)
    }
    fn list(
        &mut self,
        input: &FrozenTableInput,
        directory: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        input
            .access
            .list(directory, limits, &mut || self.check(input))
    }
    fn member(&mut self, input: &FrozenTableInput, index: usize) -> Result<(), AdapterFailure> {
        input.verify_member(index, &mut || self.check(input))
    }
}

struct VerificationSlot<'a>(&'a AtomicBool);
impl Drop for VerificationSlot<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Format policy may narrow these ceilings; common source/working/retained
/// limits are additionally enforced by the supplied CaptureRuntime.
#[derive(Clone, Copy, Debug)]
pub struct TableInputLimits {
    pub max_metadata_file_bytes: u64,
    pub max_metadata_bytes: u64,
    pub max_listings: usize,
    pub max_raw_entries: usize,
    pub max_members: usize,
    pub max_path_bytes: usize,
    pub max_descriptors: usize,
    pub max_read_bytes: usize,
    pub directory: LocalSourceTreeLimits,
}
impl Default for TableInputLimits {
    fn default() -> Self {
        Self {
            max_metadata_file_bytes: 1024 * 1024,
            max_metadata_bytes: 8 * 1024 * 1024,
            max_listings: 64,
            max_raw_entries: 65_536,
            max_members: 512,
            max_path_bytes: 4 * 1024 * 1024,
            max_descriptors: 517,
            max_read_bytes: 1024 * 1024,
            directory: LocalSourceTreeLimits::default(),
        }
    }
}
impl TableInputLimits {
    fn validate(self) -> Result<(), AdapterFailure> {
        let cap = Self::default();
        if self.max_metadata_file_bytes == 0
            || self.max_metadata_file_bytes > cap.max_metadata_file_bytes
            || self.max_metadata_bytes == 0
            || self.max_metadata_bytes > cap.max_metadata_bytes
            || self.max_listings == 0
            || self.max_listings > cap.max_listings
            || self.max_raw_entries == 0
            || self.max_raw_entries > cap.max_raw_entries
            || self.max_members == 0
            || self.max_members > cap.max_members
            || self.max_path_bytes == 0
            || self.max_path_bytes > cap.max_path_bytes
            || self.max_descriptors == 0
            || self.max_descriptors > cap.max_descriptors
            || self.max_read_bytes == 0
            || self.max_read_bytes > cap.max_read_bytes
        {
            Err(failure("tableInputInvalidPolicy"))
        } else {
            Ok(())
        }
    }
}

/// Discovery must still match at Open's final fence. Only Required namespaces
/// are re-listed after publication; a later commit need not invalidate Version V.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationVerification {
    Discovery,
    Required,
}

/// Bound to one native capture, not an index a different table may reuse.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct TableMemberId {
    input: u64,
    index: usize,
}

struct Member {
    relative: PathBuf,
    source: LocalSource,
    witness: LocalSourceWitness,
    metadata: Option<Arc<[u8]>>,
    verification: ObservationVerification,
}
struct Namespace {
    relative: Option<PathBuf>,
    listing: LocalSourceDirectoryListing,
    verification: ObservationVerification,
    limits: LocalSourceTreeLimits,
}

/// One Open only. It owns no Session admission or publication point.
pub struct TableInputCapture {
    input: FrozenTableInput,
    runtime: CaptureRuntime,
    failure: Option<AdapterFailure>,
}
/// Immutable input recipe, exact metadata bytes, and held member descriptors.
/// No Job context, old deadline, parser, path-reopening store or second runtime.
pub struct FrozenTableInput {
    access: Arc<dyn SourceAccess>,
    identity: u64,
    limits: TableInputLimits,
    namespaces: Vec<Namespace>,
    members: Vec<Member>,
    metadata_bytes: u64,
    path_bytes: usize,
    raw_entries: usize,
    // Inline, paid by the original Open size_of/audit. All verifiers share the
    // same temporary-FD headroom; independent Queries cannot multiply it.
    verifying: AtomicBool,
}

trait SourceAccess: Send + Sync {
    fn check(&self) -> Result<(), AdapterFailure>;
    fn native_table_root_label(&self) -> Option<&Path> {
        None
    }
    fn bind_current(&self, _: &AdapterSourceAuthority) -> Result<(), AdapterFailure> {
        Err(failure("sourceOutsideScope"))
    }
    fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure>;
    fn list(
        &self,
        path: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
        check: Check<'_>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure>;
    fn retained_bytes(&self) -> u64;
}
struct NativeAccess(AdapterSourceAuthority);
impl SourceAccess for NativeAccess {
    fn native_table_root_label(&self) -> Option<&Path> {
        self.0.local_table_root_path()
    }
    fn bind_current(&self, current: &AdapterSourceAuthority) -> Result<(), AdapterFailure> {
        self.0
            .require_same_local_table_target(current)
            .map_err(source_access_failure)
    }
    fn check(&self) -> Result<(), AdapterFailure> {
        self.0.authorize_live().map_err(source_access_failure)
    }
    fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure> {
        LocalSource::observe(&self.0.open_local_table_member_checked(path, check)?)
    }
    fn list(
        &self,
        path: LocalSourceDirectory<'_>,
        limits: LocalSourceTreeLimits,
        check: Check<'_>,
    ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
        self.0.list_local_table_directory(path, limits, check)
    }
    fn retained_bytes(&self) -> u64 {
        // SourceGrant/extension storage is owned by the runtime's source
        // registry. Charge this additional wrapper; its logical root FD hold
        // is separately counted in opaque_handles, not as kernel/RSS bytes.
        (size_of::<Self>() + 2 * size_of::<usize>()) as u64
    }
}

/// Observe checkpoints inside the unchanged native listing loop, using an
/// actual runtime Job's delivered source. Test-only; no Job/source constructor
/// or alternate open path. Observer storage is caller-owned and must keep its
/// separate original payment; it may capture no Query/read-capable owner.
#[cfg(feature = "test-support")]
pub fn capture_with_native_listing_observer(
    job: &prisena_format_worker_runtime::AdapterJob,
    context: &prisena_format_worker_runtime::JobExecutionContext,
    runtime: CaptureRuntime,
    limits: TableInputLimits,
    observer: Arc<dyn Fn() + Send + Sync>,
) -> Result<TableInputCapture, AdapterFailure> {
    capture_with_native_observer::<false>(job, context, runtime, limits, observer)
}

/// Observe the unchanged native source gates, open and listing checkpoints of a real Job.
/// This test-only sibling preserves the listing-only helper above. It grants
/// no source/Job authority and retains only caller-paid source-free observation.
#[cfg(feature = "test-support")]
pub fn capture_with_native_access_observer(
    job: &prisena_format_worker_runtime::AdapterJob,
    context: &prisena_format_worker_runtime::JobExecutionContext,
    runtime: CaptureRuntime,
    limits: TableInputLimits,
    observer: Arc<dyn Fn() + Send + Sync>,
) -> Result<TableInputCapture, AdapterFailure> {
    capture_with_native_observer::<true>(job, context, runtime, limits, observer)
}

#[cfg(feature = "test-support")]
fn capture_with_native_observer<const OBSERVE_ACCESS: bool>(
    job: &prisena_format_worker_runtime::AdapterJob,
    context: &prisena_format_worker_runtime::JobExecutionContext,
    runtime: CaptureRuntime,
    limits: TableInputLimits,
    observer: Arc<dyn Fn() + Send + Sync>,
) -> Result<TableInputCapture, AdapterFailure> {
    struct ObservedAccess<const OBSERVE_ACCESS: bool> {
        native: Arc<dyn SourceAccess>,
        observer: Arc<dyn Fn() + Send + Sync>,
    }
    impl<const OBSERVE_ACCESS: bool> SourceAccess for ObservedAccess<OBSERVE_ACCESS> {
        fn native_table_root_label(&self) -> Option<&Path> {
            self.native.native_table_root_label()
        }
        fn bind_current(&self, current: &AdapterSourceAuthority) -> Result<(), AdapterFailure> {
            self.native.bind_current(current)
        }
        fn check(&self) -> Result<(), AdapterFailure> {
            self.native.check()?;
            if OBSERVE_ACCESS {
                (self.observer)();
                self.native.check()?;
            }
            Ok(())
        }
        fn open(&self, path: &Path, check: Check<'_>) -> Result<LocalSource, AdapterFailure> {
            if OBSERVE_ACCESS {
                self.native.open(path, &mut || {
                    check()?;
                    (self.observer)();
                    check()
                })
            } else {
                self.native.open(path, check)
            }
        }
        fn list(
            &self,
            directory: LocalSourceDirectory<'_>,
            limits: LocalSourceTreeLimits,
            check: Check<'_>,
        ) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
            self.native.list(directory, limits, &mut || {
                check()?;
                (self.observer)();
                check()
            })
        }
        fn retained_bytes(&self) -> u64 {
            self.native.retained_bytes() + (size_of::<Self>() + 2 * size_of::<usize>()) as u64
        }
    }
    context.authorize_read_attempt()?;
    let source = job
        .source
        .as_ref()
        .ok_or_else(|| failure("sourceUnavailable"))?;
    // Preserve every ordinary TableInputCapture source/form/native check.
    let mut capture = TableInputCapture::new(source.clone(), runtime.clone(), limits)?;
    let payment = runtime
        .reserve(ResourceDelta::default().retained_bytes(
            (size_of::<ObservedAccess<OBSERVE_ACCESS>>() + 2 * size_of::<usize>()) as u64,
        ))
        .map_err(capture_failure)?;
    capture.input.access = Arc::new(ObservedAccess::<OBSERVE_ACCESS> {
        native: capture.input.access.clone(),
        observer,
    });
    payment.commit().map_err(capture_failure)?;
    context.admit_read_completion()?;
    Ok(capture)
}

fn failure(code: &str) -> AdapterFailure {
    AdapterFailure::new(code, "table-input")
}
fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => failure("openDeadlineExceeded"),
        _ => failure("tableInputCaptureLimit"),
    }
}
fn witness(metadata: &Metadata) -> LocalSourceWitness {
    LocalSourceWitness {
        device: metadata.dev(),
        inode: metadata.ino(),
        length: metadata.len(),
        modified_seconds: metadata.mtime(),
        modified_nanoseconds: metadata.mtime_nsec(),
        changed_seconds: metadata.ctime(),
        changed_nanoseconds: metadata.ctime_nsec(),
    }
}
fn member_witness(source: &LocalSource) -> Result<LocalSourceWitness, AdapterFailure> {
    source
        .descriptor()
        .metadata()
        .map(|metadata| witness(&metadata))
        .map_err(|error| {
            AdapterFailure::new("sourceUnavailable", "table-input")
                .with_static_developer_detail(local_source_io_detail(&error))
        })
}
fn gate(access: &dyn SourceAccess, check: Check<'_>) -> Result<(), AdapterFailure> {
    access.check()?;
    check()?;
    access.check()
}
fn listing_owned_bytes(listing: &LocalSourceDirectoryListing) -> usize {
    listing.entries.capacity()
        * size_of::<prisena_format_worker_runtime::LocalSourceDirectoryEntry>()
        + listing
            .entries
            .iter()
            .map(|entry| entry.name.capacity())
            .sum::<usize>()
}
fn checked_path(path: &Path) -> Result<(), AdapterFailure> {
    let text = path.to_str().ok_or_else(|| failure("sourceOutsideScope"))?;
    if text.is_empty()
        || text.len() > 4096
        || text.split('/').count() > 32
        || text
            .split('/')
            .any(|part| matches!(part, "" | "." | "..") || part.len() > 255)
        || text.as_bytes().contains(&0)
    {
        return Err(failure("sourceOutsideScope"));
    }
    Ok(())
}

impl TableInputCapture {
    pub fn new(
        source: AdapterSourceAuthority,
        runtime: CaptureRuntime,
        limits: TableInputLimits,
    ) -> Result<Self, AdapterFailure> {
        if !matches!(
            source.local_form(),
            Some(
                prisena_format_worker_runtime::AdapterLocalSourceForm::TableRoot
                    | prisena_format_worker_runtime::AdapterLocalSourceForm::TableRootWithMetadata
            )
        ) {
            return Err(failure("sourceOutsideScope"));
        }
        Self::from_access(Arc::new(NativeAccess(source)), runtime, limits)
    }
    fn from_access(
        access: Arc<dyn SourceAccess>,
        runtime: CaptureRuntime,
        limits: TableInputLimits,
    ) -> Result<Self, AdapterFailure> {
        limits.validate()?;
        access.check()?;
        let storage = (size_of::<FrozenTableInput>()
            + limits.max_members * size_of::<Member>()
            + limits.max_listings * size_of::<Namespace>()) as u64
            + access.retained_bytes();
        let reservation = runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(storage)
                    .opaque_handles(1),
            )
            .map_err(capture_failure)?;
        let mut input = FrozenTableInput {
            access,
            identity: NEXT_INPUT.fetch_add(1, Ordering::Relaxed),
            limits,
            namespaces: Vec::new(),
            members: Vec::new(),
            metadata_bytes: 0,
            path_bytes: 0,
            raw_entries: 0,
            verifying: AtomicBool::new(false),
        };
        input
            .members
            .try_reserve_exact(limits.max_members)
            .map_err(|_| failure("tableInputAllocation"))?;
        input
            .namespaces
            .try_reserve_exact(limits.max_listings)
            .map_err(|_| failure("tableInputAllocation"))?;
        if input.retained_audit().retained_bytes > storage {
            return Err(failure("tableInputAllocation"));
        }
        reservation.commit().map_err(capture_failure)?;
        Ok(Self {
            input,
            runtime,
            failure: None,
        })
    }
    fn attempt<T>(
        &mut self,
        action: impl FnOnce(&mut Self) -> Result<T, AdapterFailure>,
    ) -> Result<T, AdapterFailure> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = action(self);
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }
    fn check(&self, check: Check<'_>) -> Result<(), AdapterFailure> {
        self.runtime.check_live().map_err(capture_failure)?;
        gate(self.input.access.as_ref(), check)
    }
    pub fn checkpoint(&mut self, check: Check<'_>) -> Result<(), AdapterFailure> {
        self.attempt(|this| this.check(check))
    }
    /// Complete immediate namespace, including absence evidence. No prefix can
    /// be published if listing or any later capture step fails.
    pub fn list(
        &mut self,
        directory: LocalSourceDirectory<'_>,
        verification: ObservationVerification,
        check: Check<'_>,
    ) -> Result<&LocalSourceDirectoryListing, AdapterFailure> {
        let index = self.attempt(|this| {
            this.check(check)?;
            if this.input.namespaces.len() == this.input.limits.max_listings {
                return Err(failure("tableInputListingLimit"));
            }
            let relative = match directory {
                LocalSourceDirectory::Root => None,
                LocalSourceDirectory::Descendant(path) => {
                    checked_path(path)?;
                    Some(path)
                }
            };
            if this
                .input
                .namespaces
                .iter()
                .any(|namespace| namespace.relative.as_deref() == relative)
            {
                return Err(failure("tableInputDuplicateListing"));
            }
            let mut limits = this.input.limits.directory;
            limits.raw_entries = limits
                .raw_entries
                .min(this.input.limits.max_raw_entries - this.input.raw_entries);
            limits.retained_bytes = limits
                .retained_bytes
                .min(this.input.limits.max_path_bytes - this.input.path_bytes);
            if limits.raw_entries == 0 || limits.retained_bytes == 0 {
                return Err(failure("tableInputEntryLimit"));
            }
            this.input.descriptors(LISTING_TEMPORARY_DESCRIPTORS)?;
            let working = this
                .runtime
                .reserve(
                    ResourceDelta::default()
                        .working_bytes(
                            (limits.retained_bytes + LOCAL_TABLE_LISTING_SCRATCH_BYTES) as u64,
                        )
                        .opaque_handles(LISTING_TEMPORARY_DESCRIPTORS as u64),
                )
                .map_err(capture_failure)?;
            let listing = this
                .input
                .access
                .list(directory, limits, &mut || this.check(check))?;
            let listing_bytes = listing_owned_bytes(&listing);
            if listing_bytes > limits.retained_bytes {
                return Err(failure("tableInputListingLimit"));
            }
            let names = listing
                .entries
                .iter()
                .map(|entry| entry.name.capacity())
                .sum::<usize>();
            let path_bytes = names + relative.map_or(0, |path| path.as_os_str().len());
            this.input.paths(path_bytes)?;
            let bytes =
                listing_bytes as u64 + relative.map_or(0, |path| path.as_os_str().len()) as u64;
            let reservation = this
                .runtime
                .reserve(
                    ResourceDelta::default()
                        .retained_bytes(bytes)
                        .witnessed_subjects(1 + listing.entries.len() as u64)
                        .provider_paths(1 + listing.entries.len() as u64),
                )
                .map_err(capture_failure)?;
            let relative = relative.map(Path::to_owned);
            this.check(check)?;
            this.input.raw_entries += listing.raw_entries;
            this.input.path_bytes += path_bytes;
            let index = this.input.namespaces.len();
            this.input.namespaces.push(Namespace {
                relative,
                listing,
                verification,
                limits,
            });
            reservation.commit().map_err(capture_failure)?;
            drop(working);
            Ok(index)
        })?;
        Ok(&self.input.namespaces[index].listing)
    }
    pub fn observe_member(
        &mut self,
        relative: &Path,
        check: Check<'_>,
    ) -> Result<TableMemberId, AdapterFailure> {
        self.attempt(|this| this.observe(relative, ObservationVerification::Required, check))
    }
    fn observe(
        &mut self,
        relative: &Path,
        verification: ObservationVerification,
        check: Check<'_>,
    ) -> Result<TableMemberId, AdapterFailure> {
        self.check(check)?;
        checked_path(relative)?;
        if let Some(index) = self
            .input
            .members
            .iter()
            .position(|member| member.relative == relative)
        {
            self.input.verify_member(index, check)?;
            if verification == ObservationVerification::Required {
                self.input.members[index].verification = ObservationVerification::Required;
            }
            return Ok(TableMemberId {
                input: self.input.identity,
                index,
            });
        }
        if self.input.members.len() == self.input.limits.max_members {
            return Err(failure("tableInputMemberLimit"));
        }
        self.input.descriptors(MEMBER_OPEN_DESCRIPTORS)?;
        // Reserve the eventual held member before opening; the other slot
        // covers the old descendant parent coexisting with its new child.
        let descriptor = self
            .runtime
            .reserve(ResourceDelta::default().opaque_handles(1))
            .map_err(capture_failure)?;
        let working = self
            .runtime
            .reserve(
                ResourceDelta::default()
                    .working_bytes(
                        (4 * MAX_SOURCE_PATH_BYTES + size_of::<LocalSource>() + 64) as u64,
                    )
                    .opaque_handles(1),
            )
            .map_err(capture_failure)?;
        let source = self
            .input
            .access
            .open(relative, &mut || self.check(check))?;
        let observed = member_witness(&source)?;
        self.check(check)?;
        let paths = relative.as_os_str().len() + source.path().as_os_str().len();
        self.input.paths(paths)?;
        let retained = relative.as_os_str().len() as u64 + source.retained_bytes()
            - size_of::<LocalSource>() as u64;
        let reservation = self
            .runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(retained)
                    .witnessed_subjects(1)
                    .provider_paths(1),
            )
            .map_err(capture_failure)?;
        let index = self.input.members.len();
        self.input.members.push(Member {
            relative: relative.to_owned(),
            source,
            witness: observed,
            metadata: None,
            verification,
        });
        self.input.path_bytes += paths;
        reservation.commit().map_err(capture_failure)?;
        descriptor.commit().map_err(capture_failure)?;
        drop(working);
        Ok(TableMemberId {
            input: self.input.identity,
            index,
        })
    }
    /// The caller may narrow the file ceiling further. Exact immutable bytes
    /// are returned later by ID; repeat capture never reads replacement bytes.
    pub fn capture_metadata(
        &mut self,
        relative: &Path,
        max_bytes: u64,
        check: Check<'_>,
    ) -> Result<TableMemberId, AdapterFailure> {
        self.capture_with_role(
            relative,
            max_bytes,
            ObservationVerification::Required,
            check,
        )
    }
    /// Hints used only to select the Open recipe. Their original bytes stay
    /// retained, while a later hint update cannot silently move that recipe.
    pub fn capture_discovery_metadata(
        &mut self,
        relative: &Path,
        max_bytes: u64,
        check: Check<'_>,
    ) -> Result<TableMemberId, AdapterFailure> {
        self.capture_with_role(
            relative,
            max_bytes,
            ObservationVerification::Discovery,
            check,
        )
    }
    fn capture_with_role(
        &mut self,
        relative: &Path,
        max_bytes: u64,
        verification: ObservationVerification,
        check: Check<'_>,
    ) -> Result<TableMemberId, AdapterFailure> {
        self.attempt(|this| {
            let id = this.observe(relative, verification, check)?;
            let length = this.input.members[id.index].witness.length;
            if length > max_bytes.min(this.input.limits.max_metadata_file_bytes) {
                return Err(failure("tableInputMetadataLimit"));
            }
            if this.input.members[id.index].metadata.is_some() {
                return Ok(id);
            }
            if length > this.input.limits.max_metadata_bytes - this.input.metadata_bytes {
                return Err(failure("tableInputMetadataLimit"));
            }
            let length = usize::try_from(length).map_err(|_| failure("tableInputMetadataLimit"))?;
            let reservation = this
                .runtime
                .reserve(
                    ResourceDelta::default()
                        .retained_bytes((length + 2 * size_of::<usize>()) as u64),
                )
                .map_err(capture_failure)?;
            let bytes = this
                .input
                .read(id, 0..length as u64, length, &this.runtime, check)?;
            this.check(check)?;
            let immutable: Arc<[u8]> = Arc::from(bytes.as_ref());
            drop(bytes);
            this.input.members[id.index].metadata = Some(immutable);
            this.input.metadata_bytes += length as u64;
            reservation.commit().map_err(capture_failure)?;
            Ok(id)
        })
    }
    pub fn metadata_bytes(&self, id: TableMemberId) -> Result<&Arc<[u8]>, AdapterFailure> {
        self.input.metadata_bytes(id)
    }
    /// The descriptor's original observation, with no I/O or authority check.
    /// It is not a fresh source verification; capture and finish own those fences.
    pub fn member_witness(&self, id: TableMemberId) -> Result<LocalSourceWitness, AdapterFailure> {
        self.input.member_witness(id)
    }
    pub fn finish(mut self, check: Check<'_>) -> Result<FrozenTableInput, AdapterFailure> {
        self.attempt(|this| {
            this.check(check)?;
            this.input
                .verify_inner(true, &this.runtime, &mut || this.check(check))
        })?;
        Ok(self.input)
    }
}

impl FrozenTableInput {
    /// Borrow the original native table-root label for provenance or pure URL
    /// geometry. No path is reopened, grant cloned or read authority created.
    /// Synthetic access has no native label. Current delegation, Job/account
    /// binding and Required source verification remain separate obligations.
    pub fn native_table_root_label(&self) -> Option<&Path> {
        self.access.native_table_root_label()
    }

    /// Validate the fresh Query delegation against the original held native
    /// table target, including real root-FD identity and selected metadata.
    /// This opens/reads no member and creates no descriptor. Synthetic access
    /// cannot acquire a native delegation by using this API. Actual current
    /// Job/account/task and Required revision gates remain caller obligations.
    pub fn bind_current_source(
        &self,
        current: &AdapterSourceAuthority,
    ) -> Result<(), AdapterFailure> {
        self.access.bind_current(current)
    }

    fn index(&self, id: TableMemberId) -> Result<usize, AdapterFailure> {
        if id.input != self.identity || id.index >= self.members.len() {
            Err(failure("unknownTableMember"))
        } else {
            Ok(id.index)
        }
    }
    fn descriptors(&self, temporary: usize) -> Result<(), AdapterFailure> {
        if 1 + self.members.len() + temporary > self.limits.max_descriptors {
            Err(failure("tableInputDescriptorLimit"))
        } else {
            Ok(())
        }
    }
    fn paths(&self, extra: usize) -> Result<(), AdapterFailure> {
        if extra > self.limits.max_path_bytes - self.path_bytes {
            Err(failure("tableInputPathLimit"))
        } else {
            Ok(())
        }
    }
    pub fn member_path(&self, id: TableMemberId) -> Result<&Path, AdapterFailure> {
        Ok(&self.members[self.index(id)?].relative)
    }
    pub fn member_size(&self, id: TableMemberId) -> Result<u64, AdapterFailure> {
        Ok(self.members[self.index(id)?].witness.length)
    }
    /// Retained observation only, including after source changes or release.
    /// IDs from another input never identify a member of this capture.
    pub fn member_witness(&self, id: TableMemberId) -> Result<LocalSourceWitness, AdapterFailure> {
        Ok(self.members[self.index(id)?].witness)
    }
    /// Retained artifact access is zero I/O, including after source change.
    pub fn metadata_bytes(&self, id: TableMemberId) -> Result<&Arc<[u8]>, AdapterFailure> {
        self.members[self.index(id)?]
            .metadata
            .as_ref()
            .ok_or_else(|| failure("tableMetadataNotCaptured"))
    }
    fn verify_member(&self, index: usize, check: Check<'_>) -> Result<(), AdapterFailure> {
        gate(self.access.as_ref(), check)?;
        let member = &self.members[index];
        member.source.ensure_unchanged()?;
        if member_witness(&member.source)? != member.witness {
            return Err(failure("sourceChanged"));
        }
        gate(self.access.as_ref(), check)
    }
    /// Supply this operation's accounting/deadline scope, never the sealed Open.
    pub fn verify(&self, runtime: &CaptureRuntime, check: Check<'_>) -> Result<(), AdapterFailure> {
        self.verify_inner(false, runtime, check)
    }
    fn verify_inner(
        &self,
        discovery: bool,
        runtime: &CaptureRuntime,
        check: Check<'_>,
    ) -> Result<(), AdapterFailure> {
        self.verify_scoped(discovery, &mut CaptureVerifyPolicy { runtime, check })
    }
    fn verify_scoped<P: VerifyPolicy>(
        &self,
        discovery: bool,
        policy: &mut P,
    ) -> Result<(), P::Error> {
        policy.check(self)?;
        self.verifying
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| policy.busy())?;
        let _slot = VerificationSlot(&self.verifying);
        let mut raw_entries = 0;
        for namespace in &self.namespaces {
            if !discovery && namespace.verification == ObservationVerification::Discovery {
                continue;
            }
            self.descriptors(LISTING_TEMPORARY_DESCRIPTORS)
                .map_err(|error| policy.source_failure(error))?;
            let _working = policy.reserve_listing(
                namespace.limits.retained_bytes + LOCAL_TABLE_LISTING_SCRATCH_BYTES,
            )?;
            let mut limits = namespace.limits;
            limits.raw_entries = limits
                .raw_entries
                .min(self.limits.max_raw_entries - raw_entries);
            if limits.raw_entries == 0 {
                return Err(policy.source_failure(failure("tableInputEntryLimit")));
            }
            let directory = namespace
                .relative
                .as_deref()
                .map_or(LocalSourceDirectory::Root, LocalSourceDirectory::Descendant);
            let current = policy.list(self, directory, limits)?;
            policy.listing_capacity(&current, limits)?;
            raw_entries += current.raw_entries;
            if current.witness != namespace.listing.witness
                || current.entries != namespace.listing.entries
            {
                return Err(policy.source_failure(failure("sourceChanged")));
            }
        }
        for index in 0..self.members.len() {
            if !discovery && self.members[index].verification == ObservationVerification::Discovery
            {
                continue;
            }
            policy.member(self, index)?;
        }
        policy.check(self)
    }
    /// One held member only: fresh operations verify the Required namespace
    /// closure before reading and again after all producers/Bytes have drained,
    /// before keeping their output. They need not re-list on every quantum.
    /// Job-scoped source/working accounting must outlive all returned Bytes.
    /// Its owner reservation is retained even by Bytes clones until final Drop.
    pub fn read_member(
        &self,
        id: TableMemberId,
        range: Range<u64>,
        runtime: &CaptureRuntime,
        check: Check<'_>,
    ) -> Result<Bytes, AdapterFailure> {
        self.read(id, range, self.limits.max_read_bytes, runtime, check)
    }
    fn read(
        &self,
        id: TableMemberId,
        range: Range<u64>,
        limit: usize,
        runtime: &CaptureRuntime,
        check: Check<'_>,
    ) -> Result<Bytes, AdapterFailure> {
        self.read_scoped(id, range, limit, &mut CaptureReadPolicy { runtime, check })
    }
    fn read_scoped<P: ReadPolicy>(
        &self,
        id: TableMemberId,
        range: Range<u64>,
        limit: usize,
        policy: &mut P,
    ) -> Result<Bytes, P::Error> {
        let index = self.index(id).map_err(|e| policy.source_failure(e))?;
        let length = range
            .end
            .checked_sub(range.start)
            .filter(|_| range.end <= self.members[index].witness.length)
            .and_then(|length| usize::try_from(length).ok())
            .filter(|length| *length <= limit)
            .ok_or_else(|| policy.failure(ReadFailure::Range))?;
        policy.check(self, index, ReadPhase::Attempt)?;
        let reservation = policy.reserve(length)?;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(length)
            .map_err(|_| policy.failure(ReadFailure::Allocation))?;
        policy.capacity(length, buffer.capacity())?;
        buffer.resize(length, 0);
        let mut reader = self.members[index].source.reader();
        std::io::Seek::seek(&mut reader, std::io::SeekFrom::Start(range.start))
            .map_err(|e| policy.io_failure(e))?;
        let mut at = 0;
        while at < length {
            policy.check(self, index, ReadPhase::Attempt)?;
            let requested = (length - at).min(TABLE_READ_QUANTUM);
            let ticket = policy.charge(requested as u64)?;
            let result = policy.read(&mut reader, &mut buffer[at..at + requested]);
            policy.settle(ticket, result.as_ref().copied().unwrap_or(0) as u64)?;
            let delivered = policy.complete(self, index, result)?;
            if delivered == 0 {
                return Err(policy.failure(ReadFailure::Changed));
            }
            at += delivered;
        }
        policy.check(self, index, ReadPhase::Completion)?;
        Ok(Bytes::from_owner(ReadBuffer {
            buffer,
            _reservation: reservation,
        }))
    }
    /// Independently remeasure this contribution; the adapter combines its
    /// semantic arena before the one CaptureRuntime seal/Session publication.
    pub fn retained_audit(&self) -> RetainedAudit {
        let mut audit = RetainedAudit {
            retained_bytes: (size_of::<Self>()
                + self.members.capacity() * size_of::<Member>()
                + self.namespaces.capacity() * size_of::<Namespace>())
                as u64
                + self.access.retained_bytes(),
            witnessed_subjects: self.members.len() as u64,
            provider_paths: self.members.len() as u64,
            opaque_handles: 1 + self.members.len() as u64,
        };
        for member in &self.members {
            audit.retained_bytes += member.relative.capacity() as u64
                + member.source.retained_bytes()
                - size_of::<LocalSource>() as u64
                + member
                    .metadata
                    .as_ref()
                    .map_or(0, |bytes| (bytes.len() + 2 * size_of::<usize>()) as u64);
        }
        for namespace in &self.namespaces {
            audit.retained_bytes += listing_owned_bytes(&namespace.listing) as u64
                + namespace
                    .relative
                    .as_ref()
                    .map_or(0, |path| path.capacity() as u64);
            audit.witnessed_subjects += 1 + namespace.listing.entries.len() as u64;
            audit.provider_paths += 1 + namespace.listing.entries.len() as u64;
        }
        audit
    }
}
struct ReadBuffer<P> {
    buffer: Vec<u8>,
    _reservation: P,
}
impl<P> AsRef<[u8]> for ReadBuffer<P> {
    fn as_ref(&self) -> &[u8] {
        &self.buffer
    }
}

#[cfg(test)]
#[path = "local_table_tests.rs"]
mod tests;
