//! Finite actual held-member metadata capture, using the one Complete/official
//! importer. Optional row closure observes held descriptors, without reading
//! data/delete bodies. No FileIO/cache/raw-reader fallback exists.
//!
//! The concrete caller must qualify `Control::reserve_official` against the
//! same original account before using this with untrusted input. No fixture
//! allowance or row declaration is supplied by this module. The normal factory
//! source uses its selected-JSON seed entry; accepting C/bootstrap/native gates
//! remain unverified.
use std::cell::RefCell;
use std::fmt;
use std::mem::size_of;
use std::sync::Arc;

use iceberg::spec::{FormatVersion, Manifest, ManifestFile, ManifestList, TableMetadata};
use prisena_capture::{CaptureReservation, CaptureRuntime};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, JobExecutionContext,
};
use prisena_iceberg::snapshot_recipe::{
    SnapshotChoice, SnapshotRecipe, SnapshotRecipeError, select_snapshot_recipe,
};
use prisena_iceberg::{CurrentSnapshotDeclaration, IcebergError, IcebergInspection};
use prisena_ocf::complete::{CompleteCheck, CompleteCodec, CompleteControl};
use prisena_plugin_sdk::local_table::{
    FrozenTableInput, TableInputCapture, TableInputLimits, TableMemberId,
};
use sha2::{Digest, Sha256};

use super::local_reference::{ReferenceError, local_member_path};
use super::ocf_import::{self, Control, Owned};
use super::source_control::{OriginalCaptureControl, SourceControlFailure};

#[cfg(test)]
mod classification_tests;
mod publication;
pub(super) use publication::RetainedTransfer;
#[cfg(feature = "test-support")]
pub use publication::{PublicationObserver, PublicationPoint};
pub use publication::{RetainedManifestOccurrence, RetainedSnapshot, SnapshotPublicationFailure};

/// This is only an owner of the SAME already committed SDK account. Its clone
/// does not reserve, commit or refund a metadata-body credit. Only this module
/// can create it, immediately after actual capture_metadata/metadata_bytes.
#[derive(Clone)]
struct SdkCommittedMetadataOwner {
    _account: CaptureRuntime,
    _member: TableMemberId,
}
fn sdk_metadata_body(
    capture: &TableInputCapture,
    member: TableMemberId,
    original: &CaptureRuntime,
) -> Result<(Arc<[u8]>, SdkCommittedMetadataOwner), AdapterFailure> {
    let bytes = Arc::clone(capture.metadata_bytes(member)?);
    Ok((
        bytes,
        SdkCommittedMetadataOwner {
            _account: original.clone(),
            _member: member,
        },
    ))
}

/// Matches the shared finite member/descriptor inventory; narrowed below the
/// maximum OCF record count. Byte/retained/working ceilings remain independent.
pub const MAX_MANIFEST_OCCURRENCES: usize = ocf_import::MAX_MANIFEST_LIST_ROWS;
const MAX_OCF_MEMBER_BYTES: u64 = 1024 * 1024;

pub struct CaptureRequest<'a> {
    pub job: &'a AdapterJob,
    pub context: JobExecutionContext,
    pub input_limits: TableInputLimits,
    pub snapshot: SnapshotChoice,
    pub codec: CompleteCodec,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapturedSelection {
    NotDeclared,
    DeclaredNone(CurrentSnapshotDeclaration),
    Snapshot(i64),
}

/// A physical file may have several parent occurrences. Each normalization
/// below uses its actual list entry, never a deduplicated/synthetic parent.
pub struct ManifestOccurrence<P> {
    member: TableMemberId,
    parent_index: usize,
    manifest: Owned<Manifest, P>,
}
impl<P> ManifestOccurrence<P> {
    pub fn member(&self) -> TableMemberId {
        self.member
    }
    pub fn parent_index(&self) -> usize {
        self.parent_index
    }
    pub fn manifest(&self) -> &Manifest {
        self.manifest.get()
    }
}

/// Retain the entire owner when cloning any nested official Arc/Datum/schema.
/// Working→retained publication needs a prior paid ownership transition; this
/// object does not silently turn outstanding working permits into a Session bill.
pub struct CapturedSnapshot<P> {
    source: FrozenTableInput,
    metadata_member: TableMemberId,
    inspection: IcebergInspection,
    table_metadata: TableMetadata,
    selection: CapturedSelection,
    list: Option<Owned<ManifestList, P>>,
    occurrences: Vec<ManifestOccurrence<P>>,
    rows: Option<crate::row_runtime::members::CapturedMembers>,
    rows_unavailable: Option<crate::ordinary_rows::Unavailable>,
    revision: [u8; 32],
    // Object/vector contents drop before their same original permits/owner.
    _slots: Option<P>,
    _json: Option<P>,
    _root: Option<P>,
    _runtime: CaptureRuntime,
}
impl<P> CapturedSnapshot<P> {
    // Closed pre-publication Document seam. Neither observation supplies a
    // source grant, constructor credit or a new account. The actual capture's
    // original runtime identity remains required before Document reservation.
    /// Same original working-covered descriptor closure, borrowed before seal.
    pub(crate) fn row_members(&self) -> Option<&[crate::row_runtime::BoundMember]> {
        self.rows
            .as_ref()
            .map(crate::row_runtime::members::CapturedMembers::as_slice)
    }
    pub(crate) fn same_runtime(&self, runtime: &CaptureRuntime) -> bool {
        std::ptr::eq(self._runtime.limits(), runtime.limits())
    }
    pub fn source(&self) -> &FrozenTableInput {
        &self.source
    }
    pub fn inspection(&self) -> &IcebergInspection {
        &self.inspection
    }
    pub fn table_metadata(&self) -> &TableMetadata {
        &self.table_metadata
    }
    pub fn selection(&self) -> CapturedSelection {
        self.selection
    }
    pub fn manifest_list(&self) -> Option<&ManifestList> {
        self.list.as_ref().map(Owned::get)
    }
    pub fn occurrences(&self) -> &[ManifestOccurrence<P>] {
        &self.occurrences
    }
    pub fn parent(&self, occurrence: &ManifestOccurrence<P>) -> Option<&ManifestFile> {
        if !self
            .occurrences
            .iter()
            .any(|own| std::ptr::eq(own, occurrence))
        {
            return None;
        }
        self.manifest_list()?.entries().get(occurrence.parent_index)
    }
    pub(crate) fn rows_unavailable(&self) -> Option<crate::ordinary_rows::Unavailable> {
        self.rows_unavailable
    }
    pub fn revision(&self) -> [u8; 32] {
        self.revision
    }
}

/// One actual selected JSON capture and its original semantic payment. The
/// actual Job borrow and runtime brand prevent a seed from being rebound to a
/// different submitted Open. This type never enters a retained Session.
pub(crate) struct SelectedMetadata<'a> {
    pub(crate) capture: TableInputCapture,
    pub(crate) member: TableMemberId,
    pub(crate) inspection: IcebergInspection,
    pub(crate) json: Option<CaptureReservation>,
    job: &'a AdapterJob,
    runtime: CaptureRuntime,
}
impl<'a> SelectedMetadata<'a> {
    pub(crate) fn into_legacy(
        self,
    ) -> (
        TableInputCapture,
        TableMemberId,
        IcebergInspection,
        Option<CaptureReservation>,
    ) {
        (self.capture, self.member, self.inspection, self.json)
    }
    pub(crate) fn capture(
        request: &CaptureRequest<'a>,
        control: &mut OriginalCaptureControl,
    ) -> Result<Self, AdapterFailure> {
        use crate::metadata_adapter::{current, leaf};
        let authority = request
            .job
            .source
            .as_ref()
            .filter(|source| {
                !source.is_remote()
                    && source.local_form() == Some(AdapterLocalSourceForm::TableRootWithMetadata)
            })
            .ok_or_else(|| AdapterFailure::new("unsupportedSource", "iceberg-metadata"))?;
        let relative = authority
            .explicit_metadata_relative_path()
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .ok_or_else(|| AdapterFailure::new("unsupportedSource", "iceberg-metadata"))?;
        control
            .checkpoint()
            .map_err(|error| current(&error).outcome())?;
        let runtime = control.runtime().clone();
        let mut capture =
            TableInputCapture::new(authority.clone(), runtime.clone(), request.input_limits)?;
        let member = capture.capture_metadata(
            relative,
            prisena_iceberg::MAX_METADATA_BYTES as u64,
            &mut || request.context.authorize_read_attempt(),
        )?;
        let mut json = None;
        let inspection = {
            let cell = RefCell::new(&mut *control);
            prisena_iceberg::inspect_with_funding(
                capture.metadata_bytes(member)?,
                || cell.borrow_mut().checkpoint(),
                |_, bytes| {
                    drop(json.take());
                    json = Some(cell.borrow_mut().reserve_working(bytes)?);
                    Ok(())
                },
            )
            .map_err(|error| leaf(&error).outcome())?
        };
        Ok(Self {
            capture,
            member,
            inspection,
            json,
            job: request.job,
            runtime,
        })
    }
}

enum Cause<E, P> {
    Current(E),
    Source(AdapterFailure),
    Json(IcebergError<E>),
    OfficialMetadata(serde_json::Error),
    Cache(super::schema_cache::CacheFailure<E>),
    Recipe(SnapshotRecipeError<E>),
    Reference(ReferenceError<E>),
    Import(ocf_import::Failure<E, P, SdkCommittedMetadataOwner>),
    Rows(crate::row_runtime::members::Error),
    Refused(&'static str),
}
struct Partial<P> {
    inspection: Option<IcebergInspection>,
    table_metadata: Option<TableMetadata>,
    list: Option<Owned<ManifestList, P>>,
    occurrences: Vec<ManifestOccurrence<P>>,
    rows: Option<crate::row_runtime::members::CapturedMembers>,
    rows_unavailable: Option<crate::ordinary_rows::Unavailable>,
    slots: Option<P>,
    json: Option<P>,
    root: Option<P>,
}
impl<P> Default for Partial<P> {
    fn default() -> Self {
        Self {
            inspection: None,
            table_metadata: None,
            list: None,
            occurrences: Vec::new(),
            rows: None,
            rows_unavailable: Some(crate::ordinary_rows::Unavailable::NotCaptured),
            slots: None,
            json: None,
            root: None,
        }
    }
}
struct FailurePayload<E, P> {
    cause: Cause<E, P>,
    _partial: Partial<P>,
    _original_runtime: CaptureRuntime,
}
/// A pre-capture refusal constructs no Box. Every later failure Box is prepaid
/// before source/JSON/official work and retains typed causes plus partial owners.
pub struct SnapshotCaptureFailure<E, P> {
    inner: FailureKind<E, P>,
}
enum FailureKind<E, P> {
    Before {
        cause: E,
        _original_runtime: CaptureRuntime,
    },
    Captured {
        payload: Box<FailurePayload<E, P>>,
        _wrapper: P,
    },
}
impl<E: fmt::Debug, P> fmt::Debug for SnapshotCaptureFailure<E, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IcebergSnapshotCaptureFailure")
            .finish_non_exhaustive()
    }
}
impl<E: fmt::Display, P> fmt::Display for SnapshotCaptureFailure<E, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cause = match &self.inner {
            FailureKind::Before { cause, .. } => return cause.fmt(f),
            FailureKind::Captured { payload, .. } => &payload.cause,
        };
        match cause {
            Cause::Current(e) => e.fmt(f),
            Cause::Source(e) => write!(f, "{}: {}", e.code, e.subject),
            Cause::Json(e) => e.fmt(f),
            Cause::OfficialMetadata(e) => e.fmt(f),
            Cause::Cache(e) => e.fmt(f),
            Cause::Recipe(e) => e.fmt(f),
            Cause::Reference(e) => e.fmt(f),
            Cause::Import(e) => e.fmt(f),
            Cause::Rows(e) => e.fmt(f),
            Cause::Refused(reason) => f.write_str(reason),
        }
    }
}
impl<E: std::error::Error + 'static, P: 'static> std::error::Error
    for SnapshotCaptureFailure<E, P>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let cause = match &self.inner {
            FailureKind::Before { cause, .. } => return Some(cause),
            FailureKind::Captured { payload, .. } => &payload.cause,
        };
        match cause {
            Cause::Current(e) => Some(e),
            Cause::Json(e) => Some(e),
            Cause::OfficialMetadata(e) => Some(e),
            Cause::Cache(e) => Some(e),
            Cause::Recipe(e) => Some(e),
            Cause::Reference(e) => Some(e),
            Cause::Import(e) => Some(e),
            Cause::Rows(e) => Some(e),
            _ => None,
        }
    }
}
impl SnapshotCaptureFailure<SourceControlFailure, CaptureReservation> {
    pub(crate) fn classification(&self) -> crate::metadata_adapter::FailureClass<'_> {
        use crate::metadata_adapter::{FailureClass, chain, current};
        let cause = match &self.inner {
            FailureKind::Before { cause, .. } => return current(cause),
            FailureKind::Captured { payload, .. } => &payload.cause,
        };
        match cause {
            Cause::Current(error) => current(error),
            Cause::Source(error) => FailureClass::Adapter(error),
            Cause::Refused(_) | Cause::Reference(ReferenceError::Invalid(_)) => {
                FailureClass::Unsupported
            }
            Cause::Reference(ReferenceError::Allocation) => FailureClass::Budget,
            Cause::Reference(error) => chain(error),
            Cause::Json(error) => crate::metadata_adapter::leaf(error),
            Cause::OfficialMetadata(_) => FailureClass::Invalid,
            Cause::Cache(error) => chain(error),
            Cause::Recipe(error) => chain(error),
            Cause::Import(error) => chain(error),
            Cause::Rows(error) => match error {
                crate::row_runtime::members::Error::Current(error) => current(error),
                crate::row_runtime::members::Error::Source(error) => FailureClass::Adapter(error),
                crate::row_runtime::members::Error::Reference(ReferenceError::Invalid(_))
                | crate::row_runtime::members::Error::Refused(_) => FailureClass::Unsupported,
                crate::row_runtime::members::Error::Reference(ReferenceError::Allocation) => {
                    FailureClass::Budget
                }
                crate::row_runtime::members::Error::Reference(error) => chain(error),
            },
        }
    }
}
fn captured_failure<E, P>(
    cause: Cause<E, P>,
    partial: Partial<P>,
    original_runtime: CaptureRuntime,
    wrapper: P,
) -> SnapshotCaptureFailure<E, P> {
    SnapshotCaptureFailure {
        inner: FailureKind::Captured {
            payload: Box::new(FailurePayload {
                cause,
                _partial: partial,
                _original_runtime: original_runtime,
            }),
            _wrapper: wrapper,
        },
    }
}
fn hash_member(
    capture: &TableInputCapture,
    id: TableMemberId,
    role: u8,
    index: usize,
    hash: &mut Sha256,
) -> Result<(), AdapterFailure> {
    let raw = capture.metadata_bytes(id)?;
    let witness = capture.member_witness(id)?;
    hash.update([role]);
    hash.update((index as u64).to_le_bytes());
    hash.update((raw.len() as u64).to_le_bytes());
    hash.update(raw.as_ref());
    for value in [
        witness.device,
        witness.inode,
        witness.length,
        witness.modified_seconds as u64,
        witness.modified_nanoseconds as u64,
        witness.changed_seconds as u64,
        witness.changed_nanoseconds as u64,
    ] {
        hash.update(value.to_le_bytes());
    }
    Ok(())
}

pub type SnapshotCaptureResult = Result<
    CapturedSnapshot<CaptureReservation>,
    SnapshotCaptureFailure<SourceControlFailure, CaptureReservation>,
>;

/// Runs in the caller's existing blocking Open task. It derives root and the
/// exact selected JSON member from the actual Job authority, reparses no source
/// outside its own one admitted JSON capture, then binds only referenced OCFs.
/// The concrete Control supplies the SAME original account for source and
/// official work. Source-derived constructor bounds and final covered Session
/// publication still require their independent qualification gates.
pub fn capture_table_snapshot(
    request: CaptureRequest<'_>,
    control: &mut OriginalCaptureControl,
    alive: CompleteCheck<SourceControlFailure>,
) -> SnapshotCaptureResult {
    capture_snapshot(request, control, alive, RowCapture::Metadata, None)
}
/// Additionally freeze live data/delete descriptors through the SAME root,
/// original Open account and final source fence. Bodies are not read here.
/// Explicit strict descriptor entrance. Normal Open uses its same once-captured
/// seed with the separate borrowed ordinary eligibility decision below.
pub fn capture_row_snapshot(
    request: CaptureRequest<'_>,
    control: &mut OriginalCaptureControl,
    alive: CompleteCheck<SourceControlFailure>,
) -> SnapshotCaptureResult {
    capture_snapshot(request, control, alive, RowCapture::Strict, None)
}
/// Consume the exact once-captured selected JSON. A Complete failure never
/// returns this seed for a JSON fallback or starts a second source capture.
pub(crate) fn capture_selected_snapshot<'a>(
    request: CaptureRequest<'a>,
    control: &mut OriginalCaptureControl,
    alive: CompleteCheck<SourceControlFailure>,
    selected: SelectedMetadata<'a>,
) -> SnapshotCaptureResult {
    capture_snapshot(
        request,
        control,
        alive,
        RowCapture::Ordinary,
        Some(selected),
    )
}
#[derive(Clone, Copy)]
enum RowCapture {
    Metadata,
    Strict,
    Ordinary,
}
fn capture_snapshot<'a>(
    request: CaptureRequest<'a>,
    control: &mut OriginalCaptureControl,
    alive: CompleteCheck<SourceControlFailure>,
    row_capture: RowCapture,
    selected: Option<SelectedMetadata<'a>>,
) -> SnapshotCaptureResult {
    let original_runtime = control.runtime().clone();
    let wrapper = match control.reserve_working(size_of::<
        FailurePayload<SourceControlFailure, CaptureReservation>,
    >() as u64)
    {
        Ok(permit) => permit,
        Err(cause) => {
            return Err(SnapshotCaptureFailure {
                inner: FailureKind::Before {
                    cause,
                    _original_runtime: original_runtime,
                },
            });
        }
    };
    let mut partial = Partial::default();
    let run = (|| {
        control.checkpoint().map_err(Cause::Current)?;
        alive().map_err(Cause::Current)?;
        let authority = request
            .job
            .source
            .as_ref()
            .filter(|authority| {
                !authority.is_remote()
                    && authority.local_form() == Some(AdapterLocalSourceForm::TableRootWithMetadata)
            })
            .ok_or(Cause::Refused(
                "An actual local root with explicit metadata is required",
            ))?;
        let root = authority
            .local_table_root_path()
            .ok_or(Cause::Refused("Selected root is unavailable"))?;
        let relative = authority
            .explicit_metadata_relative_path()
            .ok_or(Cause::Refused("Explicit metadata member is unavailable"))?;
        let (mut capture, metadata, bytes) = match selected {
            Some(selected) => {
                if !std::ptr::eq(selected.job, request.job)
                    || !std::ptr::eq(selected.runtime.limits(), original_runtime.limits())
                    || selected
                        .json
                        .as_ref()
                        .is_some_and(|payment| !payment.belongs_to(&original_runtime))
                {
                    return Err(Cause::Refused("Selected metadata belongs to another Open"));
                }
                let SelectedMetadata {
                    capture,
                    member: metadata,
                    inspection,
                    json,
                    ..
                } = selected;
                partial.inspection = Some(inspection);
                partial.json = json;
                let bytes = Arc::clone(capture.metadata_bytes(metadata).map_err(Cause::Source)?);
                (capture, metadata, bytes)
            }
            None => {
                let mut capture = TableInputCapture::new(
                    authority.clone(),
                    original_runtime.clone(),
                    request.input_limits,
                )
                .map_err(Cause::Source)?;
                let metadata = capture
                    .capture_metadata(
                        relative,
                        prisena_iceberg::MAX_METADATA_BYTES as u64,
                        &mut || request.context.authorize_read_attempt(),
                    )
                    .map_err(Cause::Source)?;
                let bytes = Arc::clone(capture.metadata_bytes(metadata).map_err(Cause::Source)?);
                {
                    let cell = RefCell::new(&mut *control);
                    partial.inspection = Some(
                        prisena_iceberg::inspect_with_funding(
                            &bytes,
                            || cell.borrow_mut().checkpoint(),
                            |_, n| {
                                drop(partial.json.take());
                                partial.json = Some(cell.borrow_mut().reserve_working(n)?);
                                Ok(())
                            },
                        )
                        .map_err(Cause::Json)?,
                    );
                }
                (capture, metadata, bytes)
            }
        };
        let inspection = partial
            .inspection
            .as_ref()
            .ok_or(Cause::Refused("Admitted metadata was not retained"))?;
        partial.root = Some(
            control
                .reserve_official(ocf_import::OfficialInput::TableMetadata {
                    source: &bytes,
                    inspection,
                })
                .map_err(Cause::Current)?,
        );
        control.checkpoint().map_err(Cause::Current)?;
        control.constructor(ocf_import::Constructor::TableMetadata);
        control.checkpoint().map_err(Cause::Current)?;
        partial.table_metadata =
            Some(serde_json::from_slice::<TableMetadata>(&bytes).map_err(Cause::OfficialMetadata)?);
        let table = partial
            .table_metadata
            .as_ref()
            .ok_or(Cause::Refused("Official metadata was not retained"))?;
        super::schema_cache::table(table, control, &alive).map_err(Cause::Cache)?;
        let recipe = select_snapshot_recipe(inspection, request.snapshot, || control.checkpoint())
            .map_err(Cause::Recipe)?;
        let mut hash = Sha256::new();
        hash.update(b"prisena-iceberg-captured-snapshot-v1\0");
        hash.update(relative.as_os_str().as_encoded_bytes());
        hash_member(&capture, metadata, 0, 0, &mut hash).map_err(Cause::Source)?;
        let (selection, location) = match recipe {
            SnapshotRecipe::NotDeclared => (CapturedSelection::NotDeclared, None),
            SnapshotRecipe::DeclaredNone(own) => (CapturedSelection::DeclaredNone(own), None),
            SnapshotRecipe::ManifestList {
                snapshot_id,
                location,
                ..
            } => (CapturedSelection::Snapshot(snapshot_id), Some(location)),
            SnapshotRecipe::LegacyManifestArray { .. } => {
                return Err(Cause::Refused(
                    "Official core does not admit the legacy V1 manifests-array representation",
                ));
            }
        };
        if let CapturedSelection::Snapshot(id) = selection {
            hash.update(id.to_le_bytes());
        }
        if let CapturedSelection::Snapshot(id) = selection {
            let selected = table.snapshot_by_id(id).ok_or(Cause::Refused(
                "Selected snapshot is absent from official metadata",
            ))?;
            if Some(selected.manifest_list()) != location {
                return Err(Cause::Refused(
                    "Selected snapshot reference differs from original official metadata",
                ));
            }
        }
        if let Some(location) = location {
            if inspection.format_version() == 1 {
                // Permanent fixed canonical ownership is separate from this
                // Open. Enter the existing constructor-only gate before any
                // referenced I/O or possible Apache writer equality.
                control.checkpoint().map_err(Cause::Current)?;
                super::official_quote::bootstrap::ensure_v1_schema()
                    .map_err(|error| Cause::Current(SourceControlFailure::Bootstrap(error)))?;
            }
            let path = {
                let cell = RefCell::new(&mut *control);
                local_member_path(
                    root,
                    location,
                    || cell.borrow_mut().checkpoint(),
                    |n| cell.borrow_mut().reserve_working(n as u64),
                )
                .map_err(Cause::Reference)?
            };
            let member = capture
                .capture_metadata(path.path(), MAX_OCF_MEMBER_BYTES, &mut || {
                    request.context.authorize_read_attempt()
                })
                .map_err(Cause::Source)?;
            hash_member(&capture, member, 1, 0, &mut hash).map_err(Cause::Source)?;
            let (bytes, body_owner) =
                sdk_metadata_body(&capture, member, &original_runtime).map_err(Cause::Source)?;
            let version = if inspection.format_version() == 1 {
                FormatVersion::V1
            } else {
                FormatVersion::V2
            };
            partial.list = Some(
                ocf_import::manifest_list(
                    bytes,
                    body_owner,
                    request.codec,
                    control,
                    Arc::clone(&alive),
                    version,
                )
                .map_err(Cause::Import)?,
            );
            let list = partial
                .list
                .as_ref()
                .ok_or(Cause::Refused("Manifest list was not retained"))?
                .get();
            let count = list.entries().len();
            if count > MAX_MANIFEST_OCCURRENCES {
                return Err(Cause::Refused("Manifest occurrence count limit"));
            }
            let slots = count
                .checked_mul(size_of::<ManifestOccurrence<CaptureReservation>>())
                .ok_or(Cause::Refused("Manifest occurrence storage overflow"))?;
            partial.slots = Some(
                control
                    .reserve_working(slots as u64)
                    .map_err(Cause::Current)?,
            );
            partial
                .occurrences
                .try_reserve_exact(count)
                .map_err(|_| Cause::Refused("Cannot allocate admitted manifest occurrences"))?;
            if partial.occurrences.capacity() != count {
                return Err(Cause::Refused("Manifest occurrence capacity differs"));
            }
            for (parent_index, parent) in list.entries().iter().enumerate() {
                control.checkpoint().map_err(Cause::Current)?;
                alive().map_err(Cause::Current)?;
                let path = {
                    let cell = RefCell::new(&mut *control);
                    local_member_path(
                        root,
                        &parent.manifest_path,
                        || cell.borrow_mut().checkpoint(),
                        |n| cell.borrow_mut().reserve_working(n as u64),
                    )
                    .map_err(Cause::Reference)?
                };
                let member = capture
                    .capture_metadata(path.path(), MAX_OCF_MEMBER_BYTES, &mut || {
                        request.context.authorize_read_attempt()
                    })
                    .map_err(Cause::Source)?;
                let length = capture
                    .member_witness(member)
                    .map_err(Cause::Source)?
                    .length;
                if u64::try_from(parent.manifest_length).ok() != Some(length) {
                    return Err(Cause::Refused(
                        "Manifest size differs from its actual list occurrence",
                    ));
                }
                hash_member(&capture, member, 2, parent_index, &mut hash).map_err(Cause::Source)?;
                let (bytes, body_owner) = sdk_metadata_body(&capture, member, &original_runtime)
                    .map_err(Cause::Source)?;
                let manifest = ocf_import::manifest(
                    bytes,
                    body_owner,
                    request.codec,
                    control,
                    Arc::clone(&alive),
                    parent,
                )
                .map_err(Cause::Import)?;
                if manifest.get().metadata().partition_spec.spec_id() != parent.partition_spec_id
                    || manifest.get().metadata().content != parent.content
                {
                    return Err(Cause::Refused(
                        "Manifest Header differs from its actual parent occurrence",
                    ));
                }
                partial.occurrences.push(ManifestOccurrence {
                    member,
                    parent_index,
                    manifest,
                });
            }
        }
        let bind_rows = match row_capture {
            RowCapture::Metadata => false,
            RowCapture::Strict => true,
            RowCapture::Ordinary => match crate::ordinary_rows::capture_eligible(
                root,
                partial
                    .table_metadata
                    .as_ref()
                    .ok_or(Cause::Refused("Missing captured official metadata"))?,
                selection,
                &partial.occurrences,
                original_runtime.progress().witnessed_subjects,
                request.input_limits,
            ) {
                Ok(()) => true,
                Err(reason) => {
                    partial.rows_unavailable = Some(reason);
                    false
                }
            },
        };
        if bind_rows {
            if matches!(selection, CapturedSelection::NotDeclared) {
                return Err(Cause::Refused(
                    "Unknown current snapshot cannot bind row sources",
                ));
            }
            partial.rows_unavailable = None;
            partial.rows = Some(
                crate::row_runtime::members::capture(
                    root,
                    &partial.occurrences,
                    &mut capture,
                    control,
                    &request.context,
                )
                .map_err(Cause::Rows)?,
            );
        }
        control.checkpoint().map_err(Cause::Current)?;
        alive().map_err(Cause::Current)?;
        let source = capture
            .finish(&mut || request.context.authorize_read_attempt())
            .map_err(Cause::Source)?;
        // These exact SDK counters were committed by actual metadata/member
        // capture, not manufactured by keeping a runtime clone alive. One Open
        // input owns these original retained resources until covered transfer.
        let audit = source.retained_audit();
        let paid = original_runtime.progress();
        if paid.retained_bytes != audit.retained_bytes
            || paid.witnessed_subjects != audit.witnessed_subjects
            || paid.provider_paths != audit.provider_paths
            || paid.opaque_handles != audit.opaque_handles
        {
            return Err(Cause::Refused(
                "SDK input audit differs from original committed resources",
            ));
        }
        Ok((
            source,
            metadata,
            selection,
            <[u8; 32]>::from(hash.finalize()),
        ))
    })();
    match run {
        Ok((source, metadata_member, selection, revision)) => {
            let Some(inspection) = partial.inspection.take() else {
                return Err(captured_failure(
                    Cause::Refused("Admitted metadata was not retained"),
                    partial,
                    original_runtime,
                    wrapper,
                ));
            };
            let Some(table_metadata) = partial.table_metadata.take() else {
                return Err(captured_failure(
                    Cause::Refused("Official metadata was not retained"),
                    partial,
                    original_runtime,
                    wrapper,
                ));
            };
            drop(wrapper);
            Ok(CapturedSnapshot {
                source,
                metadata_member,
                inspection,
                table_metadata,
                selection,
                list: partial.list,
                occurrences: partial.occurrences,
                rows: partial.rows,
                rows_unavailable: partial.rows_unavailable,
                revision,
                _slots: partial.slots,
                _json: partial.json,
                _root: partial.root,
                _runtime: original_runtime,
            })
        }
        Err(cause) => Err(captured_failure(cause, partial, original_runtime, wrapper)),
    }
}
