//! One original-account working-to-retained transition, used by the normal
//! metadata factory source. Source/C/native qualification remains separate.
//! The immutable Session contains no Open runtime, Job or old deadline.
use std::fmt;
use std::mem::size_of;

use iceberg::spec::checked_records::retained_storage;
use iceberg::spec::{Manifest, ManifestFile, ManifestList, TableMetadata};
use prisena_capture::{
    CaptureFailure, CaptureReservation, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_format_worker_runtime::{AdapterFailure, AdapterJob, JobExecutionContext};
use prisena_iceberg::IcebergInspection;
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableMemberId};
use prisena_plugin_sdk::session_store::{
    CoveredSession, CoveredSessionError, CoveredSessionPublication, SessionStore,
};

use super::{CapturedSelection, CapturedSnapshot};
use crate::ocf_import::ImportWorkingOwners;

pub struct RetainedManifestOccurrence {
    member: TableMemberId,
    parent_index: usize,
    manifest: Manifest,
}
impl RetainedManifestOccurrence {
    pub fn member(&self) -> TableMemberId {
        self.member
    }
    pub fn parent_index(&self) -> usize {
        self.parent_index
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
}
/// The SDK's CoveredSession owner, rather than an old Open scope, covers all
/// source bodies, descriptors and nested official aliases after publication.
/// A caller cloning a bare official Arc must also retain that covered owner.
struct SnapshotFacts {
    source: FrozenTableInput,
    metadata_member: TableMemberId,
    inspection: IcebergInspection,
    table_metadata: TableMetadata,
    selection: CapturedSelection,
    list: Option<ManifestList>,
    occurrences: Vec<RetainedManifestOccurrence>,
    rows: Option<Vec<crate::row_runtime::BoundMember>>,
    rows_unavailable: Option<crate::ordinary_rows::Unavailable>,
    revision: [u8; 32],
}
pub struct RetainedSnapshot {
    facts: Box<SnapshotFacts>,
}
impl RetainedSnapshot {
    pub fn source(&self) -> &FrozenTableInput {
        &self.facts.source
    }
    pub fn captured_metadata(&self) -> Result<&[u8], AdapterFailure> {
        self.facts
            .source
            .metadata_bytes(self.facts.metadata_member)
            .map(AsRef::as_ref)
    }
    pub fn inspection(&self) -> &IcebergInspection {
        &self.facts.inspection
    }
    pub fn table_metadata(&self) -> &TableMetadata {
        &self.facts.table_metadata
    }
    pub fn selection(&self) -> CapturedSelection {
        self.facts.selection
    }
    pub fn manifest_list(&self) -> Option<&ManifestList> {
        self.facts.list.as_ref()
    }
    pub fn occurrences(&self) -> &[RetainedManifestOccurrence] {
        &self.facts.occurrences
    }
    pub fn row_members(&self) -> Option<&[crate::row_runtime::BoundMember]> {
        self.facts.rows.as_deref()
    }
    pub(crate) fn rows_unavailable(&self) -> Option<crate::ordinary_rows::Unavailable> {
        self.facts.rows_unavailable
    }
    pub fn revision(&self) -> [u8; 32] {
        self.facts.revision
    }
    pub fn parent(&self, occurrence: &RetainedManifestOccurrence) -> Option<&ManifestFile> {
        if !self
            .facts
            .occurrences
            .iter()
            .any(|own| std::ptr::eq(own, occurrence))
        {
            return None;
        }
        self.facts
            .list
            .as_ref()?
            .entries()
            .get(occurrence.parent_index)
    }
    /// Independent capacity audit of the immutable actual direct-serde and
    /// checked-record products. Builder/removal/shrink histories are never
    /// introduced by capture; schema caches were warmed under original work.
    pub fn retained_audit(&self) -> Result<RetainedAudit, retained_storage::Refusal> {
        audit(
            &self.facts.source,
            &self.facts.inspection,
            &self.facts.table_metadata,
            self.facts.list.as_ref(),
            self.facts.occurrences.capacity(),
            self.facts.rows.as_ref().map_or(0, Vec::capacity),
            self.facts.occurrences.iter().map(|v| &v.manifest),
        )
    }
}
fn plus(a: u64, b: u64) -> Result<u64, retained_storage::Refusal> {
    a.checked_add(b)
        .ok_or(retained_storage::Refusal::Arithmetic)
}
fn deep(total: usize, inline: usize) -> Result<u64, retained_storage::Refusal> {
    total
        .checked_sub(inline)
        .and_then(|n| u64::try_from(n).ok())
        .ok_or(retained_storage::Refusal::Arithmetic)
}
fn audit<'a>(
    source: &FrozenTableInput,
    inspection: &IcebergInspection,
    metadata: &TableMetadata,
    list: Option<&ManifestList>,
    capacity: usize,
    row_capacity: usize,
    manifests: impl Iterator<Item = &'a Manifest>,
) -> Result<RetainedAudit, retained_storage::Refusal> {
    let mut out = source.retained_audit();
    let shell = size_of::<RetainedSnapshot>()
        .checked_add(size_of::<SnapshotFacts>())
        .and_then(|n| n.checked_sub(size_of::<FrozenTableInput>()))
        .ok_or(retained_storage::Refusal::Arithmetic)?;
    out.retained_bytes = plus(out.retained_bytes, shell as u64)?;
    let semantic = inspection
        .semantic_retained_allowance()
        .and_then(|n| n.checked_sub(size_of::<IcebergInspection>() as u64))
        .ok_or(retained_storage::Refusal::Arithmetic)?;
    out.retained_bytes = plus(out.retained_bytes, semantic)?;
    out.retained_bytes = plus(
        out.retained_bytes,
        deep(
            retained_storage::table_metadata(metadata)?,
            size_of::<TableMetadata>(),
        )?,
    )?;
    if let Some(list) = list {
        out.retained_bytes = plus(
            out.retained_bytes,
            deep(
                retained_storage::manifest_list(list)?,
                size_of::<ManifestList>(),
            )?,
        )?;
    }
    let slots = capacity
        .checked_mul(size_of::<RetainedManifestOccurrence>())
        .ok_or(retained_storage::Refusal::Arithmetic)?;
    out.retained_bytes = plus(out.retained_bytes, slots as u64)?;
    let row_slots = row_capacity
        .checked_mul(size_of::<crate::row_runtime::BoundMember>())
        .ok_or(retained_storage::Refusal::Arithmetic)?;
    out.retained_bytes = plus(out.retained_bytes, row_slots as u64)?;
    for manifest in manifests {
        out.retained_bytes = plus(
            out.retained_bytes,
            deep(retained_storage::manifest(manifest)?, size_of::<Manifest>())?,
        )?;
    }
    Ok(out)
}
/// Private proof, constructible only after the same Open account has prepaid
/// the complete destination retention. No public arbitrary token constructor.
pub(in super::super) struct RetainedTransfer {
    payment: CaptureReservation,
}
struct WorkingOwners {
    _list: Option<ImportWorkingOwners<CaptureReservation>>,
    _occurrences: Vec<ImportWorkingOwners<CaptureReservation>>,
    _slots: Option<CaptureReservation>,
    _rows: Option<CaptureReservation>,
    _json: Option<CaptureReservation>,
    _root: Option<CaptureReservation>,
    // The destination remains working-covered if its retained commit refuses.
    _transition: CaptureReservation,
    _registry: CaptureReservation,
}
#[derive(Debug)]
enum Cause {
    Audit(retained_storage::Refusal),
    Runtime(CaptureFailure),
    Source(AdapterFailure),
    Admission(CoveredSessionError),
    Refused(&'static str),
}
// Allocated before the first transition/audit. The payment lives OUTSIDE this
// Box, so all contents and the Box allocation die before its original refund.
struct BeforeSeal {
    cause: Cause,
    captured: Option<CapturedSnapshot<CaptureReservation>>,
    session: Option<RetainedSnapshot>,
    publication: Option<CoveredSessionPublication<RetainedSnapshot>>,
    working: Option<WorkingOwners>,
    retained: Option<RetainedTransfer>,
    _runtime: CaptureRuntime,
}
enum FailureKind {
    Inline {
        cause: Cause,
        _runtime: CaptureRuntime,
    },
    Owned {
        payload: Box<BeforeSeal>,
        _wrapper: CaptureReservation,
    },
}
/// Every pre-seal partial payload and error stays below its original opaque
/// working owner. Early and post-seal errors contain only inline accounting
/// facts or independent framework errors, after the entire uncallable payload
/// has already dropped. No post-seal Box or error text is constructed here.
pub struct SnapshotPublicationFailure {
    inner: FailureKind,
}
impl SnapshotPublicationFailure {
    pub(crate) fn classification(&self) -> crate::metadata_adapter::FailureClass<'_> {
        use crate::metadata_adapter::FailureClass;
        match self.cause() {
            Cause::Runtime(error) | Cause::Admission(CoveredSessionError::Capture(error)) => {
                FailureClass::Capture(error)
            }
            Cause::Source(error) | Cause::Admission(CoveredSessionError::Admission(error)) => {
                FailureClass::Adapter(error)
            }
            Cause::Audit(_) => FailureClass::Budget,
            Cause::Refused(_) => FailureClass::Unsupported,
        }
    }
    /// Actual typed carrier Layout for submitted-Job q−1 refusal tests only.
    #[cfg(feature = "test-support")]
    pub fn carrier_working_bytes() -> u64 {
        size_of::<BeforeSeal>() as u64
    }
    fn cause(&self) -> &Cause {
        match &self.inner {
            FailureKind::Inline { cause, .. } => cause,
            FailureKind::Owned { payload, .. } => &payload.cause,
        }
    }
    #[cfg(feature = "test-support")]
    pub fn source_failure(&self) -> Option<&AdapterFailure> {
        match self.cause() {
            Cause::Source(error) => Some(error),
            _ => None,
        }
    }
    #[cfg(feature = "test-support")]
    pub fn runtime_failure(&self) -> Option<&CaptureFailure> {
        match self.cause() {
            Cause::Runtime(error) => Some(error),
            _ => None,
        }
    }
    #[cfg(feature = "test-support")]
    pub fn original_runtime(&self) -> &CaptureRuntime {
        match &self.inner {
            FailureKind::Inline { _runtime, .. } => _runtime,
            FailureKind::Owned { payload, .. } => &payload._runtime,
        }
    }
    fn inline(cause: Cause, runtime: CaptureRuntime) -> Self {
        Self {
            inner: FailureKind::Inline {
                cause,
                _runtime: runtime,
            },
        }
    }
}
impl fmt::Debug for SnapshotPublicationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IcebergSnapshotPublicationFailure")
            .field("cause", self.cause())
            .finish_non_exhaustive()
    }
}
impl fmt::Display for SnapshotPublicationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.cause() {
            Cause::Audit(reason) => write!(
                f,
                "Iceberg immutable retained storage audit refused: {reason:?}"
            ),
            Cause::Runtime(e) => e.fmt(f),
            Cause::Source(e) => write!(f, "{}: {}", e.code, e.subject),
            Cause::Admission(CoveredSessionError::Capture(e)) => e.fmt(f),
            Cause::Admission(CoveredSessionError::Admission(e)) => {
                write!(f, "{}: {}", e.code, e.subject)
            }
            Cause::Refused(e) => f.write_str(e),
        }
    }
}
impl std::error::Error for SnapshotPublicationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self.cause() {
            Cause::Runtime(e) => Some(e),
            _ => None,
        }
    }
}
/// Explicit caller-paid test observation points; no observer enters facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublicationPoint {
    BeforeFailureCarrier,
    AfterRetainedPrepay,
    AfterCoveredPrepare,
    AfterWorkDrain,
    AfterSeal,
}
pub type PublicationObserver =
    dyn Fn(PublicationPoint, &CaptureRuntime) -> Result<(), AdapterFailure> + Send + Sync;
fn observe(
    observer: Option<&PublicationObserver>,
    point: PublicationPoint,
    runtime: &CaptureRuntime,
) -> Result<(), Cause> {
    observer.map_or(Ok(()), |f| f(point, runtime).map_err(Cause::Source))
}
impl CapturedSnapshot<CaptureReservation> {
    /// Transfers one actual capture through the SDK's original admission. The
    /// normal metadata factory uses this unchanged state machine. This is
    /// neither row authority nor complete
    /// constructor/process/cohort qualification. The final Session's Box is
    /// genuinely retained, independently measured, and contains only facts.
    pub fn publish(
        self,
        store: &SessionStore<CoveredSession<RetainedSnapshot>>,
        session_id: &str,
        job: &AdapterJob,
        context: &JobExecutionContext,
    ) -> Result<(), SnapshotPublicationFailure> {
        self.publish_inner(store, session_id, job, context, None)
    }
    /// Caller-owned submitted-Job observation. AfterSeal may only observe or
    /// cancel; it must not allocate an error or source-derived object. Ordinary
    /// factories do not install this observer and facts retain no callback.
    #[cfg(feature = "test-support")]
    pub fn publish_observed(
        self,
        store: &SessionStore<CoveredSession<RetainedSnapshot>>,
        session_id: &str,
        job: &AdapterJob,
        context: &JobExecutionContext,
        observer: &PublicationObserver,
    ) -> Result<(), SnapshotPublicationFailure> {
        self.publish_inner(store, session_id, job, context, Some(observer))
    }
    fn publish_inner(
        self,
        store: &SessionStore<CoveredSession<RetainedSnapshot>>,
        session_id: &str,
        job: &AdapterJob,
        context: &JobExecutionContext,
        observer: Option<&PublicationObserver>,
    ) -> Result<(), SnapshotPublicationFailure> {
        let runtime = self._runtime.clone();
        if let Err(cause) = observe(observer, PublicationPoint::BeforeFailureCarrier, &runtime) {
            drop(self);
            return Err(SnapshotPublicationFailure::inline(cause, runtime));
        }
        let wrapper = match runtime
            .reserve(ResourceDelta::default().working_bytes(size_of::<BeforeSeal>() as u64))
        {
            Ok(v) => v,
            Err(cause) => {
                // No failure Box exists. All captured values die before their
                // original permits; the returned cause borrows none of them.
                drop(self);
                return Err(SnapshotPublicationFailure::inline(
                    Cause::Runtime(cause),
                    runtime,
                ));
            }
        };
        let mut state = Box::new(BeforeSeal {
            cause: Cause::Refused("Unfinished publication"),
            captured: Some(self),
            session: None,
            publication: None,
            working: None,
            retained: None,
            _runtime: runtime.clone(),
        });
        let run = prepare(
            &mut state, store, session_id, job, context, &runtime, observer,
        );
        let publication = match run {
            Ok(v) => v,
            Err(cause) => {
                state.cause = cause;
                return Err(SnapshotPublicationFailure {
                    inner: FailureKind::Owned {
                        payload: state,
                        _wrapper: wrapper,
                    },
                });
            }
        };
        // The publication now owns every real retained fact. Destroy temporary
        // owners and their allocation BEFORE refunding the wrapper and sealing.
        drop(state);
        drop(wrapper);
        let finish = (|| {
            let measured = publication
                .retained_audit(
                    publication
                        .session()
                        .retained_audit()
                        .map_err(Cause::Audit)?,
                )
                .map_err(Cause::Source)?;
            runtime.seal(measured).map_err(Cause::Runtime)?;
            observe(observer, PublicationPoint::AfterSeal, &runtime)?;
            runtime.check_live().map_err(Cause::Runtime)?;
            context.admit_read_completion().map_err(Cause::Source)
        })();
        if let Err(cause) = finish {
            // Not callable and no aliases escaped: destroy the complete SDK
            // publication/admission owner before returning an independent error.
            drop(publication);
            return Err(SnapshotPublicationFailure::inline(cause, runtime));
        }
        store.publish_covered(publication).map_err(|cause| {
            // SDK consumes/drops the uncallable publication on refusal. These
            // AdapterFailure strings are independent framework values only.
            SnapshotPublicationFailure::inline(Cause::Source(cause), runtime)
        })
    }
}
fn prepare(
    state: &mut BeforeSeal,
    store: &SessionStore<CoveredSession<RetainedSnapshot>>,
    session_id: &str,
    job: &AdapterJob,
    context: &JobExecutionContext,
    runtime: &CaptureRuntime,
    observer: Option<&PublicationObserver>,
) -> Result<CoveredSessionPublication<RetainedSnapshot>, Cause> {
    let window = job
        .owner
        .window_id
        .as_deref()
        .ok_or(Cause::Refused("Original Window owner is required"))?;
    let captured = state
        .captured
        .as_ref()
        .ok_or(Cause::Refused("Original captured owner absent"))?;
    let source_audit = captured.source.retained_audit();
    let expected = audit(
        &captured.source,
        &captured.inspection,
        &captured.table_metadata,
        captured.list.as_ref().map(|v| v.get()),
        captured.occurrences.len(),
        captured.rows.as_ref().map_or(0, |v| v.capacity()),
        captured.occurrences.iter().map(|v| v.manifest.get()),
    )
    .map_err(Cause::Audit)?;
    let extra = expected
        .retained_bytes
        .checked_sub(source_audit.retained_bytes)
        .ok_or(Cause::Refused("Retained contribution underflow"))?;
    let paid = runtime.progress();
    if paid.retained_bytes != source_audit.retained_bytes
        || paid.witnessed_subjects != source_audit.witnessed_subjects
        || paid.provider_paths != source_audit.provider_paths
        || paid.opaque_handles != source_audit.opaque_handles
    {
        return Err(Cause::Refused("Original SDK committed resources differ"));
    }
    let n = captured.occurrences.len();
    let registry_bytes = n
        .checked_mul(size_of::<ImportWorkingOwners<CaptureReservation>>())
        .ok_or(Cause::Refused("Working owner registry overflow"))?;
    let registry = runtime
        .reserve(ResourceDelta::default().working_bytes(registry_bytes as u64))
        .map_err(Cause::Runtime)?;
    let transition = runtime
        .reserve(ResourceDelta::default().working_bytes(extra))
        .map_err(Cause::Runtime)?;
    let retained = RetainedTransfer {
        payment: runtime
            .reserve(ResourceDelta::default().retained_bytes(extra))
            .map_err(Cause::Runtime)?,
    };
    observe(observer, PublicationPoint::AfterRetainedPrepay, runtime)?;
    runtime.check_live().map_err(Cause::Runtime)?;
    let mut owners = Vec::new();
    let mut occurrences = Vec::new();
    if owners.try_reserve_exact(n).is_err()
        || occurrences.try_reserve_exact(n).is_err()
        || owners.capacity() != n
        || occurrences.capacity() != n
    {
        return Err(Cause::Refused("Exact retained transition capacity refused"));
    }
    let CapturedSnapshot {
        source,
        metadata_member,
        inspection,
        table_metadata,
        selection,
        list,
        occurrences: original,
        rows,
        rows_unavailable,
        revision,
        _slots,
        _json,
        _root,
        _runtime,
    } = state
        .captured
        .take()
        .ok_or(Cause::Refused("Original captured owner absent"))?;
    let (list, list_owner) = match list {
        Some(v) => {
            let (v, owner) = v.into_retained(&retained);
            (Some(v), Some(owner))
        }
        None => (None, None),
    };
    for v in original {
        let (manifest, owner) = v.manifest.into_retained(&retained);
        occurrences.push(RetainedManifestOccurrence {
            member: v.member,
            parent_index: v.parent_index,
            manifest,
        });
        owners.push(owner);
    }
    let (rows, rows_payment) = match rows {
        Some(v) => {
            let (entries, payment) = v.into_retained(&retained);
            (Some(entries), Some(payment))
        }
        None => (None, None),
    };
    state.session = Some(RetainedSnapshot {
        facts: Box::new(SnapshotFacts {
            source,
            metadata_member,
            inspection,
            table_metadata,
            selection,
            list,
            occurrences,
            rows,
            rows_unavailable,
            revision,
        }),
    });
    state.working = Some(WorkingOwners {
        _list: list_owner,
        _occurrences: owners,
        _slots,
        _rows: rows_payment,
        _json,
        _root,
        _transition: transition,
        _registry: registry,
    });
    state.retained = Some(retained);
    let session = state
        .session
        .as_ref()
        .ok_or(Cause::Refused("Retained destination absent"))?;
    if session.retained_audit().map_err(Cause::Audit)? != expected {
        return Err(Cause::Refused("Retained destination capacity changed"));
    }
    runtime.check_live().map_err(Cause::Runtime)?;
    context.authorize_read_attempt().map_err(Cause::Source)?;
    state
        .retained
        .take()
        .ok_or(Cause::Refused("Original retained reservation absent"))?
        .payment
        .commit()
        .map_err(Cause::Runtime)?;
    let session = state
        .session
        .take()
        .ok_or(Cause::Refused("Retained destination absent"))?;
    state.publication = Some(
        store
            .prepare_covered(
                runtime,
                session_id,
                window,
                expected,
                job.read_policy,
                session,
            )
            .map_err(Cause::Admission)?,
    );
    observe(observer, PublicationPoint::AfterCoveredPrepare, runtime)?;
    let publication = state
        .publication
        .as_ref()
        .ok_or(Cause::Refused("Prepared publication absent"))?;
    publication
        .session()
        .facts
        .source
        .verify(runtime, &mut || context.authorize_read_attempt())
        .map_err(Cause::Source)?;
    publication
        .retained_audit(
            publication
                .session()
                .retained_audit()
                .map_err(Cause::Audit)?,
        )
        .map_err(Cause::Source)?;
    // Keep every old permit through the actual SDK preparation, independent
    // audit and final source fence. Final retained credit is already committed.
    drop(state.working.take());
    observe(observer, PublicationPoint::AfterWorkDrain, runtime)?;
    state
        .publication
        .take()
        .ok_or(Cause::Refused("Prepared publication absent"))
}
