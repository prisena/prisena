//! Bounded projections of already captured Iceberg evidence. No source reads,
//! provider, factory, row operation or frontend contribution is installed here.
//! A projection and its encoded payload retain the SAME prior working payment.
use std::alloc::Layout;
use std::fmt;
use std::io::{self, Write};
use std::mem::size_of;

use iceberg::spec::{
    DataContentType, Manifest, ManifestFile, ManifestList, ManifestStatus, TableMetadata,
};
use prisena_iceberg::{CurrentSnapshotDeclaration, IcebergInspection};
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, DocumentError, DocumentOverviewV1,
    DocumentPageResultV1, InspectionDocumentV1, KeyValueRow, LinkTarget, MAX_TEXT_BYTES,
    OpenDocumentResultV1, OperationRef, OutlineNode, Page, PageDescriptor, TableColumn, Value,
    ValueKind,
};
use prisena_ocf::complete::CompleteControl;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

mod entry_values;
mod legacy;
pub use entry_values::{EntryCollection, EntryValueKind};
pub(crate) use legacy::legacy_page;

use crate::row_runtime::MemberRole;
use crate::snapshot_capture::{CapturedSelection, CapturedSnapshot, RetainedSnapshot};
use crate::source_control::{OriginalCaptureControl, SourceControlFailure};

pub const WINDOW: usize = 8;
/// A narrower projection bound; longer originals remain in captured evidence.
pub const CELL_BYTES: usize = 512;
pub const MAX_ENCODED_BYTES: usize = 2 * 1024 * 1024;
const OMITTED: &str =
    "Source value omitted from this 512-byte cell; original captured evidence is retained";
const CAVEAT: &str = "Manifest counts and entry records are source declarations, not executed rows. Descriptor closure alone does not prove decoded rows or applied deletes; logical Preview and Query validate the same held source. Already-held Parquet footer declarations are separate. Table-member Page/Bytes/physical Preview and ORC/Avro child details are unavailable.";
const TITLE: &str = "Captured Iceberg snapshot";
const ROOT_SECTIONS: [Section; 7] = [
    Section::Overview,
    Section::Snapshots,
    Section::SnapshotLog,
    Section::MetadataLog,
    Section::Refs,
    Section::ManifestList,
    Section::Members,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Section {
    Overview,
    Snapshots,
    SnapshotLog,
    MetadataLog,
    Refs,
    ManifestList,
    ManifestEntries {
        occurrence: u32,
    },
    DeleteEntries {
        occurrence: u32,
    },
    EntryDetails {
        occurrence: u32,
        entry: u32,
    },
    Members,
    EntryCollection {
        occurrence: u32,
        entry: u32,
        collection: EntryCollection,
    },
    EntryValue {
        occurrence: u32,
        entry: u32,
        kind: EntryValueKind,
        #[serde(rename = "fieldId")]
        field_id: i32,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub complete_section: Section,
    pub offset: u32,
}
impl Request {
    /// Every Complete page, including Snapshot/history pages, uses this one
    /// private retained-projection Function rather than a legacy section route.
    pub(crate) const fn function_id(&self) -> &'static str {
        "iceberg.metadata"
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Arithmetic,
    InvalidWindow,
    UnknownOccurrence,
    InconsistentCapture,
    Overview,
    EncodedLimit,
}
#[derive(Debug)]
pub enum ProjectionFailure<E> {
    Refused(Refusal),
    Current(E),
}
impl<E: fmt::Display> fmt::Display for ProjectionFailure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(v) => write!(f, "Iceberg retained projection refused: {v:?}"),
            Self::Current(v) => v.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ProjectionFailure<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Current(e) => Some(e),
            Self::Refused(_) => None,
        }
    }
}
/// Separate model/validator and final encoding bodies, both paid in advance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkingQuote {
    pub model_and_validation: usize,
    pub encoding: usize,
    pub encoded_limit: usize,
    pub total: usize,
}
/// Field order destroys the model before refunding its original payment.
pub struct Projection<T, P> {
    value: T,
    quote: WorkingQuote,
    payment: P,
}
impl<T, P> Projection<T, P> {
    pub fn get(&self) -> &T {
        &self.value
    }
    pub fn quote(&self) -> WorkingQuote {
        self.quote
    }
}
/// No extraction of a naked payload: keep this original owner through the
/// response handoff/last payload use. Any subsequent copy needs its own charge.
pub struct Encoded<P> {
    bytes: Vec<u8>,
    _payment: P,
}
impl<P> Encoded<P> {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
/// Allocation-free quote for the original shared response owner. The two
/// counters/header/padding match this toolchain's ArcInner<T> allocation, using
/// the same checked Layout construction as the native capture controls.
fn response_owner_layout<P, H>() -> Result<Layout, Refusal> {
    Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(Layout::new::<ResponseOwner<P, H>>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| Refusal::Arithmetic)
}
/// Bytes drop before the original encoding and shared-control payments refund.
struct ResponseOwner<P, H> {
    encoded: Encoded<P>,
    _handoff: H,
}
impl<P, H> AsRef<[u8]> for ResponseOwner<P, H> {
    fn as_ref(&self) -> &[u8] {
        self.encoded.bytes()
    }
}
/// A refused handoff still owns the original encoded bytes and their payment.
pub struct HandoffFailure<P, E> {
    cause: ProjectionFailure<E>,
    encoded: Encoded<P>,
}
impl<P, E> HandoffFailure<P, E> {
    pub fn cause(&self) -> &ProjectionFailure<E> {
        &self.cause
    }
    pub fn bytes(&self) -> &[u8] {
        self.encoded.bytes()
    }
    /// Recover the same original owning encoding for a legitimate retry.
    /// This exposes neither a naked Vec nor a separately extractable permit.
    pub fn into_encoded(self) -> Encoded<P> {
        self.encoded
    }
}
impl<P, E: fmt::Debug> fmt::Debug for HandoffFailure<P, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IcebergDocumentHandoffFailure")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}
impl<P> Encoded<P> {
    /// Pure quote for the one new shared owner allocation. This is additional
    /// to the original model/encoding quote and must use a live current control.
    pub fn response_owner_bytes<H>() -> Result<usize, Refusal> {
        response_owner_layout::<P, H>().map(|layout| layout.size())
    }

    /// Move the exact encoded allocation into AdapterResult's immutable carrier.
    /// Its same original encoding permit survives digesting, result retention
    /// and every transfer alias. Reserve the actual shared-control Layout before
    /// Arc::new; type erasure and runtime handoffs create no further owner heap.
    ///
    /// This does not transfer working credit to a retained account or seal an
    /// Open. The producer must separately arrange its legitimate receiver and
    /// publication funding; a historical sealed Open control cannot fund this.
    pub fn into_payload<C>(
        self,
        control: &mut C,
    ) -> Result<prisena_format_worker_runtime::AdapterPayload, HandoffFailure<P, C::Error>>
    where
        C: CompleteControl,
        P: Send + Sync + 'static,
        C::Permit: Send + Sync + 'static,
    {
        let reserve = (|| {
            let bytes =
                Self::response_owner_bytes::<C::Permit>().map_err(ProjectionFailure::Refused)?;
            let bytes = u64::try_from(bytes)
                .map_err(|_| ProjectionFailure::Refused(Refusal::Arithmetic))?;
            control.checkpoint().map_err(ProjectionFailure::Current)?;
            let payment = control
                .reserve_working(bytes)
                .map_err(ProjectionFailure::Current)?;
            control.checkpoint().map_err(ProjectionFailure::Current)?;
            Ok(payment)
        })();
        match reserve {
            Ok(payment) => Ok(
                prisena_format_worker_runtime::AdapterPayload::from_shared_owner(
                    std::sync::Arc::new(ResponseOwner {
                        encoded: self,
                        _handoff: payment,
                    }),
                ),
            ),
            Err(cause) => Err(HandoffFailure {
                encoded: self,
                cause,
            }),
        }
    }
}

#[derive(Debug)]
pub enum OpenHandoffCause {
    Refused(Refusal),
    ForeignCapture,
    MissingOpenReceiver,
    Current(SourceControlFailure),
    Receiver(prisena_format_worker_runtime::PayloadMemoryError),
}
struct OpenResponseOwner {
    bytes: Vec<u8>,
    _receiver: prisena_format_worker_runtime::OpenResultPermit,
}
impl AsRef<[u8]> for OpenResponseOwner {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
// This one by-value refusal intentionally retains the exact original encoding
// and typed cause without another allocation. Bound that inline stack control;
// this is not payload capacity or additional capture/resource credit.
const _: () = assert!(
    size_of::<HandoffFailure<prisena_capture::CaptureReservation, OpenHandoffCause>>() <= 160
);

impl Encoded<prisena_capture::CaptureReservation> {
    /// Pure receiver subtotal for the EXISTING encoded Vec capacity plus the
    /// exact new shared response owner. Original W already paid construction.
    pub fn open_response_bytes(&self) -> Result<usize, Refusal> {
        let shared = Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(Layout::new::<OpenResponseOwner>())
            .map_err(|_| Refusal::Arithmetic)?
            .0
            .pad_to_align()
            .size();
        self.bytes
            .capacity()
            .checked_add(shared)
            .ok_or(Refusal::Arithmetic)
    }

    /// Prior receiver ownership of previously paid bytes, before Open seal.
    /// On success the actual Open receiver pays the exact old allocation and
    /// new owner BEFORE original working credit refunds. No byte is copied.
    /// Refusal keeps the old Encoded/payment intact. Publication's unchanged
    /// final source fence/retained audit/drain/seal remain separately required.
    #[expect(
        clippy::result_large_err,
        reason = "Refusal must return the same prepaid encoding and original typed cause by value without an allocation"
    )]
    pub fn into_open_payload(
        self,
        control: &mut OriginalCaptureControl,
    ) -> Result<
        prisena_format_worker_runtime::AdapterPayload,
        HandoffFailure<prisena_capture::CaptureReservation, OpenHandoffCause>,
    > {
        let reserve = (|| {
            if !self._payment.belongs_to(control.runtime()) {
                return Err(OpenHandoffCause::ForeignCapture);
            }
            control.checkpoint().map_err(OpenHandoffCause::Current)?;
            let receiver = control
                .open_result_receiver()
                .ok_or(OpenHandoffCause::MissingOpenReceiver)?
                .clone();
            receiver.checkpoint().map_err(OpenHandoffCause::Receiver)?;
            let bytes = self
                .open_response_bytes()
                .map_err(OpenHandoffCause::Refused)?;
            let bytes =
                u64::try_from(bytes).map_err(|_| OpenHandoffCause::Refused(Refusal::Arithmetic))?;
            let payment = receiver
                .reserve(bytes)
                .map_err(OpenHandoffCause::Receiver)?;
            control.checkpoint().map_err(OpenHandoffCause::Current)?;
            receiver.checkpoint().map_err(OpenHandoffCause::Receiver)?;
            Ok(payment)
        })();
        match reserve {
            Ok(receiver) => {
                let Encoded {
                    bytes,
                    _payment: original,
                } = self;
                let payload = prisena_format_worker_runtime::AdapterPayload::from_shared_owner(
                    std::sync::Arc::new(OpenResponseOwner {
                        bytes,
                        _receiver: receiver,
                    }),
                );
                // The prior receiver is now inseparable from the SAME bytes.
                // Only this point refunds their original construction W.
                drop(original);
                Ok(payload)
            }
            Err(cause) => Err(HandoffFailure {
                cause: ProjectionFailure::Current(cause),
                encoded: self,
            }),
        }
    }
}

#[derive(Debug)]
pub enum EncodingCause {
    Allocation,
    Model(DocumentError),
    Json(serde_json::Error),
}
/// A first owning validation/encoding failure also retains the same payment.
pub struct EncodingFailure<P> {
    cause: EncodingCause,
    _payment: P,
}
impl<P> EncodingFailure<P> {
    pub fn cause(&self) -> &EncodingCause {
        &self.cause
    }
}
impl<P> fmt::Debug for EncodingFailure<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IcebergDocumentEncodingFailure")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}
impl<P> fmt::Display for EncodingFailure<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            EncodingCause::Allocation => {
                f.write_str("Cannot allocate prepaid Iceberg Document encoding")
            }
            EncodingCause::Model(e) => e.fmt(f),
            EncodingCause::Json(e) => e.fmt(f),
        }
    }
}
impl<P: 'static> std::error::Error for EncodingFailure<P> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            EncodingCause::Model(e) => Some(e),
            EncodingCause::Json(e) => Some(e),
            EncodingCause::Allocation => None,
        }
    }
}
struct FixedWriter(Vec<u8>);
impl Write for FixedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.0.capacity() - self.0.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn encode<T: Serialize, P>(
    projection: Projection<T, P>,
    validate: fn(&T) -> Result<(), DocumentError>,
) -> Result<Encoded<P>, EncodingFailure<P>> {
    let Projection {
        value,
        quote,
        payment,
    } = projection;
    if let Err(cause) = validate(&value) {
        drop(value);
        return Err(EncodingFailure {
            cause: EncodingCause::Model(cause),
            _payment: payment,
        });
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(quote.encoded_limit).is_err()
        || bytes.capacity() != quote.encoded_limit
    {
        drop(value);
        return Err(EncodingFailure {
            cause: EncodingCause::Allocation,
            _payment: payment,
        });
    }
    let mut writer = FixedWriter(bytes);
    if let Err(cause) = serde_json::to_writer(&mut writer, &value) {
        drop(writer);
        drop(value);
        return Err(EncodingFailure {
            cause: EncodingCause::Json(cause),
            _payment: payment,
        });
    }
    drop(value);
    Ok(Encoded {
        bytes: writer.0,
        _payment: payment,
    })
}
impl<P> Projection<DocumentPageResultV1, P> {
    pub fn encode(self) -> Result<Encoded<P>, EncodingFailure<P>> {
        encode(self, DocumentPageResultV1::validate)
    }
}
impl<P> Projection<OpenDocumentResultV1, P> {
    pub fn encode(self) -> Result<Encoded<P>, EncodingFailure<P>> {
        encode(self, OpenDocumentResultV1::validate)
    }
}

#[derive(Clone, Copy)]
struct Occurrence<'a> {
    parent_index: usize,
    parent: &'a ManifestFile,
    manifest: &'a Manifest,
}
#[derive(Clone, Copy)]
struct Member {
    occurrence: usize,
    entry: usize,
    role: MemberRole,
    length: u64,
}
// Private read-only seam: production implements it ONLY with real public
// RetainedSnapshot getters. Unit fixtures use real official parsed objects;
// they do not construct a source grant or masquerade as a retained Session.
trait Evidence {
    fn inspection(&self) -> &IcebergInspection;
    fn metadata(&self) -> &TableMetadata;
    fn selection(&self) -> CapturedSelection;
    fn list(&self) -> Option<&ManifestList>;
    fn occurrence_count(&self) -> usize;
    fn occurrence(&self, index: usize) -> Option<Occurrence<'_>>;
    fn member_count(&self) -> Option<usize>;
    fn member(&self, index: usize) -> Option<Member>;
    fn member_revision(&self) -> Option<[u8; 32]> {
        None
    }
}
impl Evidence for RetainedSnapshot {
    fn inspection(&self) -> &IcebergInspection {
        self.inspection()
    }
    fn metadata(&self) -> &TableMetadata {
        self.table_metadata()
    }
    fn selection(&self) -> CapturedSelection {
        self.selection()
    }
    fn list(&self) -> Option<&ManifestList> {
        self.manifest_list()
    }
    fn occurrence_count(&self) -> usize {
        self.occurrences().len()
    }
    fn occurrence(&self, index: usize) -> Option<Occurrence<'_>> {
        let v = self.occurrences().get(index)?;
        Some(Occurrence {
            parent_index: v.parent_index(),
            parent: self.parent(v)?,
            manifest: v.manifest(),
        })
    }
    fn member_revision(&self) -> Option<[u8; 32]> {
        Some(self.revision())
    }
    fn member_count(&self) -> Option<usize> {
        self.row_members().map(|v| v.len())
    }
    fn member(&self, index: usize) -> Option<Member> {
        let v = self.row_members()?.get(index)?;
        Some(Member {
            occurrence: v.occurrence,
            entry: v.entry,
            role: v.role,
            length: v.length,
        })
    }
}
// The same working-covered capture supplies actual optional row membership;
// None stays unknown and Some(empty) stays a complete empty closure. No count
// is inferred, and no source or ownership is supplied by these borrowed facts.
impl Evidence for CapturedSnapshot<prisena_capture::CaptureReservation> {
    fn inspection(&self) -> &IcebergInspection {
        self.inspection()
    }
    fn metadata(&self) -> &TableMetadata {
        self.table_metadata()
    }
    fn selection(&self) -> CapturedSelection {
        self.selection()
    }
    fn list(&self) -> Option<&ManifestList> {
        self.manifest_list()
    }
    fn occurrence_count(&self) -> usize {
        self.occurrences().len()
    }
    fn occurrence(&self, index: usize) -> Option<Occurrence<'_>> {
        let v = self.occurrences().get(index)?;
        Some(Occurrence {
            parent_index: v.parent_index(),
            parent: self.parent(v)?,
            manifest: v.manifest(),
        })
    }
    fn member_revision(&self) -> Option<[u8; 32]> {
        Some(self.revision())
    }
    fn member_count(&self) -> Option<usize> {
        self.row_members()
            .map(<[crate::row_runtime::BoundMember]>::len)
    }
    fn member(&self, index: usize) -> Option<Member> {
        let value = self.row_members()?.get(index)?;
        Some(Member {
            occurrence: value.occurrence,
            entry: value.entry,
            role: value.role,
            length: value.length,
        })
    }
}
#[derive(Clone, Copy)]
enum Cell<'a> {
    Text(&'a str),
    Signed(i64),
    Unsigned(u64),
    Missing(&'static str),
    Link(&'static str, Section),
    PhysicalLink {
        occurrence: u32,
        entry: u32,
        role: MemberRole,
        revision: [u8; 32],
    },
}
fn clean(s: &str, max: usize) -> bool {
    s.len() <= max
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
fn scalar(v: Option<&Json>) -> Cell<'_> {
    match v {
        Some(Json::String(v)) => Cell::Text(v),
        Some(Json::Number(v)) if v.is_i64() => Cell::Signed(v.as_i64().unwrap()),
        Some(Json::Number(v)) if v.is_u64() => Cell::Unsigned(v.as_u64().unwrap()),
        Some(Json::Null) => Cell::Text("Explicit null"),
        None => Cell::Missing("Not declared"),
        _ => Cell::Missing("Structured or inexact value retained in captured JSON"),
    }
}
fn signed(v: Option<i64>) -> Cell<'static> {
    v.map_or(Cell::Missing("Not declared or inherited"), Cell::Signed)
}
fn selection(v: CapturedSelection) -> Cell<'static> {
    match v {
        CapturedSelection::NotDeclared => {
            Cell::Missing("Current snapshot not declared; no row result inferred")
        }
        CapturedSelection::DeclaredNone(CurrentSnapshotDeclaration::ExplicitNull) => {
            Cell::Text("Explicit no current snapshot (null)")
        }
        CapturedSelection::DeclaredNone(CurrentSnapshotDeclaration::ExplicitNone) => {
            Cell::Text("Explicit no current snapshot (-1)")
        }
        CapturedSelection::Snapshot(v) => Cell::Signed(v),
        CapturedSelection::DeclaredNone(_) => {
            Cell::Missing("No selected snapshot; no row result inferred")
        }
    }
}
fn content(v: DataContentType) -> &'static str {
    match v {
        DataContentType::Data => "Data declaration",
        DataContentType::PositionDeletes => "Position-delete declaration",
        DataContentType::EqualityDeletes => "Equality-delete declaration",
    }
}
fn status(v: ManifestStatus) -> &'static str {
    match v {
        ManifestStatus::Added => "Added",
        ManifestStatus::Existing => "Existing",
        ManifestStatus::Deleted => "Deleted declaration; not a held live file",
    }
}
fn columns(s: Section) -> &'static [&'static str] {
    match s {
        Section::Overview => &["Fact", "Evidence"],
        Section::EntryDetails { .. } => &["Fact", "Evidence", "Retained detail"],
        Section::Snapshots => &[
            "Snapshot ID",
            "Parent ID",
            "Sequence",
            "Timestamp ms",
            "Declared manifest list",
        ],
        Section::SnapshotLog => &["Declared timestamp ms", "Declared snapshot ID"],
        Section::MetadataLog => &["Declared timestamp ms", "Declared metadata file"],
        Section::Refs => &["Reference", "Declared snapshot ID", "Declared type"],
        Section::ManifestList => &[
            "Occurrence",
            "Declared path",
            "Parent snapshot ID",
            "Normalized parent sequence",
            "Declared bytes",
            "Added files",
            "Existing files",
            "Deleted files",
            "Entries",
            "Delete declarations",
        ],
        Section::ManifestEntries { .. } | Section::DeleteEntries { .. } => &[
            "Entry",
            "Status",
            "Normalized content",
            "Declared path",
            "Normalized snapshot ID",
            "Normalized data sequence",
            "Normalized file sequence",
            "Declared records",
            "Declared bytes",
            "Detail",
        ],
        Section::Members => &[
            "Occurrence",
            "Entry",
            "Held role",
            "Observed extent",
            "Physical footer",
        ],
        Section::EntryCollection { .. } => &["Field ID or position", "Retained declaration"],
        Section::EntryValue { .. } => &[],
    }
}
fn column_kind(section: Section, index: usize) -> ValueKind {
    match (section, index) {
        (Section::EntryDetails { .. }, 2)
        | (Section::Members, 4)
        | (Section::ManifestList, 8 | 9)
        | (Section::ManifestEntries { .. } | Section::DeleteEntries { .. }, 9) => ValueKind::Link,
        (
            Section::EntryCollection {
                collection: EntryCollection::LowerBounds | EntryCollection::UpperBounds,
                ..
            },
            1,
        ) => ValueKind::Link,
        _ => ValueKind::Text,
    }
}
fn title(s: Section) -> &'static str {
    match s {
        Section::Overview => TITLE,
        Section::Snapshots => "Snapshot declarations",
        Section::SnapshotLog => "Snapshot history declarations",
        Section::MetadataLog => "Metadata history declarations",
        Section::Refs => "Snapshot reference declarations",
        Section::ManifestList => "Captured manifest occurrences",
        Section::ManifestEntries { .. } => "Normalized manifest entries",
        Section::DeleteEntries { .. } => "Delete-file declarations",
        Section::EntryDetails { .. } => "Retained manifest entry details",
        Section::Members => "Held data and delete descriptors",
        Section::EntryCollection { collection, .. } => collection.title(),
        Section::EntryValue { .. } => "Complete retained entry value",
    }
}
fn request(section: Section, offset: usize) -> Request {
    Request {
        complete_section: section,
        offset: offset as u32,
    }
}
fn id(s: Section) -> String {
    match s {
        Section::EntryDetails { occurrence, entry } => {
            format!("iceberg-complete-entry-{occurrence}-{entry}")
        }
        Section::EntryCollection {
            occurrence,
            entry,
            collection,
        } => format!(
            "iceberg-complete-entry-{occurrence}-{entry}-{}",
            collection.id()
        ),
        Section::EntryValue {
            occurrence,
            entry,
            kind,
            field_id,
        } => format!(
            "iceberg-complete-value-{occurrence}-{entry}-{}-{field_id}",
            kind.id()
        ),
        Section::ManifestEntries { occurrence } => format!("iceberg-complete-entries-{occurrence}"),
        Section::DeleteEntries { occurrence } => format!("iceberg-complete-deletes-{occurrence}"),
        _ => format!(
            "iceberg-complete-{}",
            match s {
                Section::Overview => "overview",
                Section::Snapshots => "snapshots",
                Section::SnapshotLog => "snapshot-log",
                Section::MetadataLog => "metadata-log",
                Section::Refs => "refs",
                Section::ManifestList => "manifests",
                Section::Members => "members",
                _ => unreachable!(),
            }
        ),
    }
}
fn operation(r: Request) -> OperationRef {
    OperationRef::with_request(r.function_id(), json!(r))
}
fn descriptor(s: Section) -> PageDescriptor {
    PageDescriptor {
        id: id(s),
        title: title(s).into(),
        kind: Some("Iceberg captured evidence".into()),
        icon: Some("dataFile".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title(s), "dataFile")],
        load: operation(request(s, 0)),
    }
}
fn value(c: Cell<'_>) -> Value {
    match c {
        Cell::Text(v) if clean(v, CELL_BYTES) => Value::text(v),
        Cell::Text(_) => Value::absent(OMITTED),
        Cell::Signed(v) => Value::text(v.to_string()),
        Cell::Unsigned(v) => Value::text(v.to_string()),
        Cell::Missing(v) => Value::absent(v),
        Cell::PhysicalLink {
            occurrence,
            entry,
            role,
            revision,
        } => crate::footer_inspection::navigation(occurrence, entry, role, revision),
        Cell::Link(label, section) => Value::icon_link(
            label,
            LinkTarget::DeferredPage {
                page: Box::new(descriptor(section)),
            },
            "dataFile",
        ),
    }
}

/// Visits only borrowed declarations or at most8 selected actual entries.
/// Counting deleted records borrows the one actual occurrence, never the table.
fn visit(
    e: &impl Evidence,
    r: Request,
    mut row: impl FnMut(&[Cell<'_>]),
) -> Result<usize, Refusal> {
    let offset = r.offset as usize;
    let mut count = 0usize;
    let mut emit = |cells: &[Cell<'_>]| {
        if count >= offset && count - offset < WINDOW {
            // A table column has one ValueKind. Keep the same detail rows and
            // windows, with retained links in their own typed column. This
            // borrowed shape is shared by the prior quote and actual view.
            match (r.complete_section, cells) {
                (Section::EntryDetails { .. }, [name, link @ Cell::Link(..)]) => {
                    row(&[*name, Cell::Missing("See retained detail"), *link]);
                }
                (Section::EntryDetails { .. }, [name, value]) => {
                    row(&[*name, *value, Cell::Missing("Not applicable")]);
                }
                _ => row(cells),
            }
        }
        count += 1;
    };
    match r.complete_section {
        Section::EntryCollection {
            occurrence,
            entry,
            collection,
        } => {
            entry_values::visit(e, occurrence, entry, collection, &mut emit)?;
        }
        Section::EntryValue { .. } => return Err(Refusal::InvalidWindow),
        Section::Overview => {
            emit(&[Cell::Text("Selected snapshot"), selection(e.selection())]);
            emit(&[
                Cell::Text("Original current declaration"),
                match e.inspection().current_snapshot_declaration() {
                    CurrentSnapshotDeclaration::NotDeclared => Cell::Missing("Not declared"),
                    CurrentSnapshotDeclaration::ExplicitNull => Cell::Text("Explicit null"),
                    CurrentSnapshotDeclaration::ExplicitNone => Cell::Text("Explicit -1"),
                    CurrentSnapshotDeclaration::Selected(v) => Cell::Signed(v),
                },
            ]);
            emit(&[
                Cell::Text("Official current snapshot ID"),
                signed(e.metadata().current_snapshot_id()),
            ]);
            emit(&[
                Cell::Text("Retained historical snapshot declarations"),
                Cell::Unsigned(e.inspection().array("snapshots").len() as u64),
            ]);
            emit(&[
                Cell::Text("Captured manifest-list evidence"),
                if e.list().is_some() {
                    Cell::Text("Captured and normalized for selected snapshot")
                } else {
                    Cell::Missing("No selected manifest-list capture; not an executed empty result")
                },
            ]);
            emit(&[
                Cell::Text("Captured parent occurrences"),
                Cell::Unsigned(e.occurrence_count() as u64),
            ]);
            emit(&[
                Cell::Text("Descriptor closure"),
                match e.member_count() {
                    None => Cell::Missing("Not captured; row-source coverage unknown"),
                    Some(0) => {
                        Cell::Text("Captured empty descriptor closure; no executed row count")
                    }
                    Some(_) => Cell::Text("Captured live descriptors; bodies not proved decoded"),
                },
            ]);
            emit(&[
                Cell::Text("Physical/delete execution"),
                Cell::Missing("Not established by captured declarations or descriptors"),
            ]);
        }
        Section::Snapshots | Section::SnapshotLog | Section::MetadataLog => {
            let keys: &[&str] = match r.complete_section {
                Section::Snapshots => &[
                    "snapshot-id",
                    "parent-snapshot-id",
                    "sequence-number",
                    "timestamp-ms",
                    "manifest-list",
                ],
                Section::SnapshotLog => &["timestamp-ms", "snapshot-id"],
                _ => &["timestamp-ms", "metadata-file"],
            };
            let array = e.inspection().array(match r.complete_section {
                Section::Snapshots => "snapshots",
                Section::SnapshotLog => "snapshot-log",
                _ => "metadata-log",
            });
            for entry in array {
                let cells = json_cells(keys, entry);
                emit(cells.as_slice());
            }
        }
        Section::Refs => {
            if let Some(refs) = e
                .inspection()
                .metadata()
                .get("refs")
                .and_then(Json::as_object)
            {
                for (name, v) in refs {
                    emit(&[
                        Cell::Text(name),
                        scalar(v.get("snapshot-id")),
                        scalar(v.get("type")),
                    ]);
                }
            }
        }
        Section::ManifestList => {
            for n in 0..e.occurrence_count() {
                let v = e.occurrence(n).ok_or(Refusal::InconsistentCapture)?;
                let occurrence = u32::try_from(n).map_err(|_| Refusal::Arithmetic)?;
                emit(&[
                    Cell::Unsigned(n as u64),
                    Cell::Text(&v.parent.manifest_path),
                    Cell::Signed(v.parent.added_snapshot_id),
                    Cell::Signed(v.parent.sequence_number),
                    Cell::Signed(v.parent.manifest_length),
                    v.parent
                        .added_files_count
                        .map_or(Cell::Missing("Not declared"), |v| Cell::Unsigned(v as u64)),
                    v.parent
                        .existing_files_count
                        .map_or(Cell::Missing("Not declared"), |v| Cell::Unsigned(v as u64)),
                    v.parent
                        .deleted_files_count
                        .map_or(Cell::Missing("Not declared"), |v| Cell::Unsigned(v as u64)),
                    Cell::Link(
                        "This parent’s entries",
                        Section::ManifestEntries { occurrence },
                    ),
                    Cell::Link(
                        "This parent’s delete declarations",
                        Section::DeleteEntries { occurrence },
                    ),
                ]);
            }
        }
        Section::ManifestEntries { occurrence } | Section::DeleteEntries { occurrence } => {
            let v = e
                .occurrence(occurrence as usize)
                .ok_or(Refusal::UnknownOccurrence)?;
            for (n, entry) in v.manifest.entries().iter().enumerate() {
                if matches!(r.complete_section, Section::DeleteEntries { .. })
                    && entry.content_type() == DataContentType::Data
                {
                    continue;
                }
                emit(&[
                    Cell::Unsigned(n as u64),
                    Cell::Text(status(entry.status())),
                    Cell::Text(content(entry.content_type())),
                    Cell::Text(entry.file_path()),
                    signed(entry.snapshot_id()),
                    signed(entry.sequence_number()),
                    signed(entry.file_sequence_number),
                    Cell::Unsigned(entry.record_count()),
                    Cell::Unsigned(entry.file_size_in_bytes()),
                    Cell::Link(
                        "Retained entry detail",
                        Section::EntryDetails {
                            occurrence,
                            entry: u32::try_from(n).map_err(|_| Refusal::Arithmetic)?,
                        },
                    ),
                ]);
            }
        }
        Section::EntryDetails { occurrence, entry } => {
            let o = e
                .occurrence(occurrence as usize)
                .ok_or(Refusal::UnknownOccurrence)?;
            let entry = o
                .manifest
                .entries()
                .get(entry as usize)
                .ok_or(Refusal::InvalidWindow)?;
            let file = entry.data_file();
            emit(&[Cell::Text("Status"), Cell::Text(status(entry.status()))]);
            emit(&[
                Cell::Text("Content declaration"),
                Cell::Text(content(entry.content_type())),
            ]);
            emit(&[Cell::Text("Declared path"), Cell::Text(entry.file_path())]);
            emit(&[
                Cell::Text("Normalized snapshot ID"),
                signed(entry.snapshot_id()),
            ]);
            emit(&[
                Cell::Text("Normalized data sequence"),
                signed(entry.sequence_number()),
            ]);
            emit(&[
                Cell::Text("Normalized file sequence"),
                signed(entry.file_sequence_number),
            ]);
            emit(&[
                Cell::Text("Declared records"),
                Cell::Unsigned(entry.record_count()),
            ]);
            emit(&[
                Cell::Text("Declared bytes"),
                Cell::Unsigned(entry.file_size_in_bytes()),
            ]);
            emit(&[
                Cell::Text("Actual parent snapshot ID"),
                Cell::Signed(o.parent.added_snapshot_id),
            ]);
            emit(&[
                Cell::Text("Normalized parent sequence"),
                Cell::Signed(o.parent.sequence_number),
            ]);
            for (name, n) in [
                ("Column-size declarations", file.column_sizes().len()),
                ("Value-count declarations", file.value_counts().len()),
                ("Null-count declarations", file.null_value_counts().len()),
                ("NaN-count declarations", file.nan_value_counts().len()),
                ("Lower-bound declarations", file.lower_bounds().len()),
                ("Upper-bound declarations", file.upper_bounds().len()),
            ] {
                emit(&[Cell::Text(name), Cell::Unsigned(n as u64)]);
            }
            emit(&[
                Cell::Text("Split-offset declarations"),
                file.split_offsets()
                    .map_or(Cell::Missing("Not declared"), |v| {
                        Cell::Unsigned(v.len() as u64)
                    }),
            ]);
            emit(&[
                Cell::Text("Opaque key metadata bytes"),
                file.key_metadata()
                    .map_or(Cell::Missing("Not declared"), |v| {
                        Cell::Unsigned(v.len() as u64)
                    }),
            ]);
            for collection in EntryCollection::ALL {
                emit(&[
                    Cell::Text(collection.title()),
                    Cell::Link(
                        "Retained collection",
                        Section::EntryCollection {
                            occurrence,
                            entry: r_entry(r.complete_section),
                            collection,
                        },
                    ),
                ]);
            }
            emit(&[
                Cell::Text("Complete declared path"),
                Cell::Link(
                    "Complete retained value",
                    Section::EntryValue {
                        occurrence,
                        entry: r_entry(r.complete_section),
                        kind: EntryValueKind::Path,
                        field_id: 0,
                    },
                ),
            ]);
            emit(&[
                Cell::Text("Complete opaque key metadata"),
                if file.key_metadata().is_some() {
                    Cell::Link(
                        "Complete retained bytes",
                        Section::EntryValue {
                            occurrence,
                            entry: r_entry(r.complete_section),
                            kind: EntryValueKind::KeyMetadata,
                            field_id: 0,
                        },
                    )
                } else {
                    Cell::Missing("Not declared")
                },
            ]);
        }
        Section::Members => {
            if let Some(n) = e.member_count() {
                for i in 0..n {
                    let v = e.member(i).ok_or(Refusal::InconsistentCapture)?;
                    emit(&[
                        Cell::Unsigned(v.occurrence as u64),
                        Cell::Unsigned(v.entry as u64),
                        Cell::Text(match v.role {
                            MemberRole::Data => "Held data descriptor",
                            MemberRole::PositionDelete => "Held position-delete descriptor",
                            MemberRole::EqualityDelete => "Held equality-delete descriptor",
                        }),
                        Cell::Unsigned(v.length),
                        match (
                            u32::try_from(v.occurrence),
                            u32::try_from(v.entry),
                            e.member_revision(),
                        ) {
                            (Ok(occurrence), Ok(entry), Some(revision)) => Cell::PhysicalLink {
                                occurrence,
                                entry,
                                role: v.role,
                                revision,
                            },
                            _ => Cell::Missing("No current held footer identity"),
                        },
                    ]);
                }
            }
        }
    }
    if offset > count || offset == count && count != 0 {
        return Err(Refusal::InvalidWindow);
    }
    Ok(count)
}
// Fixed stack cells, not a scratch Vec or JSON serialization of a declaration.
struct StackCells<'a> {
    values: [Cell<'a>; 5],
    len: usize,
}
impl<'a> StackCells<'a> {
    fn as_slice(&self) -> &[Cell<'a>] {
        &self.values[..self.len]
    }
}
fn json_cells<'a>(keys: &[&str], source: &'a Json) -> StackCells<'a> {
    let mut out = StackCells {
        values: [Cell::Missing("Not declared"); 5],
        len: keys.len(),
    };
    for (n, key) in keys.iter().enumerate() {
        out.values[n] = scalar(source.get(key));
    }
    out
}

fn r_entry(section: Section) -> u32 {
    match section {
        Section::EntryDetails { entry, .. } => entry,
        _ => unreachable!(),
    }
}
fn available(e: &impl Evidence, section: Section) -> bool {
    match section {
        Section::EntryCollection {
            occurrence,
            entry,
            collection,
        } => entry_values::available(e, occurrence, entry, collection),
        Section::EntryValue { .. } => true,
        Section::Snapshots => e.inspection().metadata().contains_key("snapshots"),
        Section::SnapshotLog => e.inspection().metadata().contains_key("snapshot-log"),
        Section::MetadataLog => e.inspection().metadata().contains_key("metadata-log"),
        Section::Refs => e.inspection().metadata().contains_key("refs"),
        Section::ManifestList => e.list().is_some(),
        Section::Members => e.member_count().is_some(),
        _ => true,
    }
}
fn coverage(e: &impl Evidence, section: Section) -> &'static str {
    // Equality's public getter clones. Quote it separately before model/view
    // construction; coverage does not invoke it during the borrowed preflight.
    if matches!(
        section,
        Section::EntryCollection { .. } | Section::EntryValue { .. }
    ) {
        return "Retained normalized declarations only; absent optional collections remain unavailable. No physical data/delete decoding or row application is inferred.";
    }
    if !available(e, section) {
        return "Evidence not captured or not declared; an empty result is not inferred";
    }
    match section {
        Section::Snapshots | Section::SnapshotLog | Section::MetadataLog | Section::Refs => {
            "Complete retained JSON declarations; expired history is not followed or recaptured"
        }
        Section::ManifestList => {
            "Actual selected-list parent occurrences; physical members may occur more than once"
        }
        Section::ManifestEntries { .. } => {
            "Actual normalized entries under this parent; record counts and paths are declarations"
        }
        Section::DeleteEntries { .. } => {
            "Delete-file declarations, including deleted entries; no delete body or row application is inferred"
        }
        Section::Members => {
            "Actual descriptor closure only; not an executed row count or physical qualification"
        }
        Section::EntryDetails { .. } => {
            "Borrowed entry facts and metric-map sizes are source declarations; complete retained collection/value pages are linked below"
        }
        Section::Overview => CAVEAT,
        Section::EntryCollection { .. } | Section::EntryValue { .. } => unreachable!(),
    }
}
fn plus(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_add(b)
        .filter(|v| *v <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn times(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_mul(b)
        .filter(|v| *v <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn align(n: usize, a: usize) -> Result<usize, Refusal> {
    Ok(plus(n, a - 1)? & !(a - 1))
}
fn tree_node() -> Result<usize, Refusal> {
    // Rust1.98.1 BTree node: parent/index/len,11 keys,12 internal edges.
    // String keys overbound the borrowed key sets used by model validation;
    // four repr(Rust) alignment gaps and an internal node also cover leaves.
    let a = Layout::new::<String>().align().max(size_of::<usize>());
    align(
        plus(
            plus(12, times(11, size_of::<String>())?)?,
            plus(times(12, size_of::<usize>())?, times(4, a - 1)?)?,
        )?,
        a,
    )
}
#[derive(Default)]
struct Budget {
    model: usize,
    strings: usize,
    nodes: usize,
    operations: usize,
}
impl Budget {
    fn storage<T>(&mut self, n: usize) -> Result<(), Refusal> {
        self.model = plus(
            self.model,
            Layout::array::<T>(n)
                .map_err(|_| Refusal::Arithmetic)?
                .size(),
        )?;
        self.nodes = plus(self.nodes, n)?;
        Ok(())
    }
    fn text(&mut self, n: usize) -> Result<(), Refusal> {
        // One dynamic formatter's geometric request-sum <=4*max(n,8), plus
        // at most four actual title/id/breadcrumb/validator copies at our call
        // sites. Plain source cells make only one exact String copy.
        self.model = plus(self.model, times(8, n.max(8))?)?;
        // Six JSON escape bytes for every byte in the same eight-copy
        // source envelope; this is separate from typed field/punctuation cost.
        self.strings = plus(self.strings, times(48, n)?)?;
        Ok(())
    }
    fn operation(&mut self) -> Result<(), Refusal> {
        // Retained requests use at most3 maps; entry wrappers have<=4 fields.
        // A held footer link instead has one seven-field primitive map. The
        // same three complete-node/capacity7 terms dominate that single map;
        // four u32 decimal strings and two64B revision copies also fit the
        // named request String family below. No footer read is authorized here.
        // The selected serde_json Map is BTree or preserve_order IndexMap.
        // One internal BTree node overbounds each such map's single leaf.
        // Four IndexMap entries may select capacity7, with8 raw-index buckets;
        // quote that Vec/index capacity rather than the four occupied slots. Use
        // actual typed Value Layout; this is not a mirror of its enum.
        let v = Layout::new::<Json>();
        if v.align() > 16 {
            return Err(Refusal::Arithmetic);
        }
        let a = v.align().max(Layout::new::<String>().align()).max(8);
        let node = align(
            plus(
                plus(12, times(11, plus(v.size(), size_of::<String>())?)?)?,
                plus(times(12, size_of::<usize>())?, times(4, a - 1)?)?,
            )?,
            a,
        )?;
        let index = plus(
            plus(times(7, plus(v.size(), 32)?)?, size_of::<[usize; 8]>())?,
            32,
        )?;
        self.model = plus(self.model, times(3, node.max(index))?)?;
        self.storage::<Json>(10)?;
        // Original ASCII keys/tag payloads, plus5 possible decimal Number
        // strings on serde_json's arbitrary_precision backend.
        self.text(3 * 128 + 5 * 20)?;
        self.operations = plus(self.operations, 1)?;
        Ok(())
    }
    fn descriptor(&mut self) -> Result<(), Refusal> {
        self.storage::<PageDescriptor>(1)?;
        self.storage::<Breadcrumb>(1)?;
        self.text(128)?;
        self.text(256)?;
        self.text(32)?;
        self.text(8)?;
        self.operation()
    }
    fn cell(&mut self, c: Cell<'_>) -> Result<(), Refusal> {
        match c {
            Cell::Text(v) => self.text(if clean(v, CELL_BYTES) {
                v.len()
            } else {
                OMITTED.len()
            }),
            Cell::Signed(_) | Cell::Unsigned(_) => self.text(20),
            Cell::Missing(v) => self.text(v.len()),
            Cell::Link(label, _) => {
                self.text(label.len())?;
                self.descriptor()
            }
            Cell::PhysicalLink { .. } => {
                self.text("Held physical Parquet footer".len())?;
                self.descriptor()
            }
        }
    }
    fn shell(&mut self) -> Result<(), Refusal> {
        self.storage::<Page>(1)?;
        self.storage::<Block>(3)?;
        self.storage::<Breadcrumb>(1)?;
        for n in [128, 256, 32, 8] {
            self.text(n)?;
        }
        Ok(())
    }
    fn finish(mut self) -> Result<WorkingQuote, Refusal> {
        if !cfg!(all(
            target_os = "macos",
            target_arch = "aarch64",
            target_pointer_width = "64"
        )) {
            return Err(Refusal::Arithmetic);
        }
        // At most three independent key sets per accounted model node; all
        // their source node allocations and transient outline String clones
        // remain separate from serialization. A request validator serializes
        // at most4KiB JSON; its Vec request-sum <=4*max(128,n).
        self.model = plus(
            self.model,
            times(plus(self.nodes, 1)?, times(3, tree_node()?)?)?,
        )?;
        self.model = plus(self.model, times(self.operations, 4 * 4096)?)?;
        // Every used wire node has <=16 fields, ASCII keys <=24 bytes, and
        // at most20 unquoted numeric bytes per field. Quote punctuation too.
        // Actual owned strings/escapes have their independent6x term above.
        let encoded = plus(
            self.strings,
            times(plus(self.nodes, 1)?, 16 * (24 + 4 + 20) + 2)?,
        )?
        .max(128);
        if encoded > MAX_ENCODED_BYTES {
            return Err(Refusal::EncodedLimit);
        }
        // First model error owns bounded code/subject Strings. serde_json's
        // ErrorImpl upper: Box<str>/io::Error payloads, tag,line,column,padding.
        let error_box = align(
            plus(
                plus(size_of::<Box<str>>(), size_of::<io::Error>())?,
                plus(3 * size_of::<usize>(), 4 * 15)?,
            )?,
            16,
        )?;
        self.model = plus(
            self.model,
            plus(size_of::<DocumentError>(), 8 * (MAX_TEXT_BYTES + 128))?,
        )?;
        let encoding = plus(encoded, error_box)?;
        Ok(WorkingQuote {
            model_and_validation: self.model,
            encoding,
            encoded_limit: encoded,
            total: plus(self.model, encoding)?,
        })
    }
}
fn budget_page(e: &impl Evidence, r: Request) -> Result<Budget, Refusal> {
    if matches!(r.complete_section, Section::EntryValue { .. }) {
        return entry_values::value_budget(e, r);
    }
    let mut b = Budget::default();
    b.shell()?;
    b.storage::<DocumentPageResultV1>(1)?;
    b.text(40)?;
    b.storage::<KeyValueRow>(3)?;
    b.text("Evidence".len())?;
    b.text(coverage(e, r.complete_section).len())?;
    b.text(CAVEAT.len())?;
    b.text("Coverage".len())?;
    b.text("Limits".len())?;
    if matches!(r.complete_section, Section::EntryCollection { .. }) {
        b.text(128)?;
        b.text(128)?;
    }
    if let Section::ManifestEntries { occurrence } | Section::DeleteEntries { occurrence } =
        r.complete_section
    {
        let o = e
            .occurrence(occurrence as usize)
            .ok_or(Refusal::UnknownOccurrence)?;
        b.storage::<KeyValueRow>(4)?;
        for n in [32, 20, 32, 20, 32, 20, 32, 20] {
            b.text(n)?;
        }
        let _ = o.parent_index;
    }
    if r.complete_section == Section::Overview && e.member_count().is_some() {
        b.text("Rows".len())?;
        b.text("preview".len())?;
        b.operation()?;
    }
    let columns = columns(r.complete_section);
    let mut failure = None;
    let mut rows = 0usize;
    let equality = matches!(
        r.complete_section,
        Section::EntryCollection {
            collection: EntryCollection::EqualityIds,
            ..
        }
    );
    let total = if equality {
        // Existing no-allocation audit covers the exact captured Vec capacity.
        // The public getter is first invoked only after this payment is made.
        b.model = plus(b.model, entry_values::equality_copy_bound(e, r)?)?;
        rows = WINDOW;
        b.storage::<Value>(2 * WINDOW)?;
        for _ in 0..WINDOW {
            b.cell(Cell::Unsigned(0))?;
            b.cell(Cell::Signed(0))?;
        }
        usize::MAX
    } else {
        visit(e, r, |cells| {
            rows += 1;
            if failure.is_none() {
                let result = b
                    .storage::<Value>(cells.len())
                    .and_then(|_| cells.iter().try_for_each(|&c| b.cell(c)));
                if let Err(e) = result {
                    failure = Some(e);
                }
            }
        })?
    };
    if let Some(e) = failure {
        return Err(e);
    }
    b.storage::<Vec<Value>>(WINDOW)?;
    if equality || available(e, r.complete_section) {
        b.storage::<TableColumn>(columns.len())?;
        for c in columns {
            b.text(21)?;
            b.text(c.len())?;
        }
        if r.offset > 0 {
            b.operation()?;
        }
        if (r.offset as usize) + rows < total {
            b.operation()?;
        }
    }
    Ok(b)
}
fn page_view(e: &impl Evidence, r: Request) -> Result<Page, Refusal> {
    if matches!(r.complete_section, Section::EntryValue { .. }) {
        return entry_values::value_page(e, r);
    }
    // Caller already ran the same immutable borrowed walk and prepaid it.
    let mut rows = Vec::with_capacity(WINDOW);
    let total = visit(e, r, |cells| {
        let mut row = Vec::with_capacity(cells.len());
        for &c in cells {
            row.push(value(c));
        }
        rows.push(row);
    })?;
    let mut blocks = Vec::with_capacity(3);
    let facts = |title: &str, rows| Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout: None,
        tool: None,
        icon: Some("dataFile".into()),
        tone: None,
        provenance: Some(BlockProvenance::SourceArtifact),
    };
    let available = available(e, r.complete_section);
    let mut coverage_rows = Vec::with_capacity(3);
    coverage_rows.push(KeyValueRow::new(
        "Evidence",
        Value::text(coverage(e, r.complete_section)),
    ));
    coverage_rows.push(KeyValueRow::new("Limits", Value::text(CAVEAT)));
    if matches!(r.complete_section, Section::EntryCollection { .. }) && !available {
        coverage_rows.push(KeyValueRow::new(
            "Collection declaration",
            Value::absent("Not declared in this retained file"),
        ));
    }
    blocks.push(facts("Coverage", coverage_rows));
    if let Section::ManifestEntries { occurrence } | Section::DeleteEntries { occurrence } =
        r.complete_section
    {
        let o = e
            .occurrence(occurrence as usize)
            .ok_or(Refusal::UnknownOccurrence)?;
        blocks.push(facts(
            "This actual parent occurrence",
            vec![
                KeyValueRow::new("Parent index", Value::text(o.parent_index.to_string())),
                KeyValueRow::new(
                    "Parent snapshot ID",
                    Value::text(o.parent.added_snapshot_id.to_string()),
                ),
                KeyValueRow::new(
                    "Normalized parent sequence",
                    Value::text(o.parent.sequence_number.to_string()),
                ),
                KeyValueRow::new(
                    "Partition spec ID",
                    Value::text(o.parent.partition_spec_id.to_string()),
                ),
            ],
        ));
    }
    if r.complete_section == Section::Overview && e.member_count().is_some() {
        blocks.push(Block::Rows {
            title: Some("Rows".into()),
            operation: OperationRef::new("iceberg.preview"),
            columns_hint: None,
            tool: Some(BlockTool::Preview),
            icon: Some("preview".into()),
            tone: None,
            provenance: None,
        });
    }
    let next = r.offset as usize + rows.len();
    if available {
        let mut cs = Vec::with_capacity(columns(r.complete_section).len());
        for (index, label) in columns(r.complete_section).iter().enumerate() {
            cs.push(TableColumn {
                id: format!("c{index}"),
                label: (*label).into(),
                kind: column_kind(r.complete_section, index),
                tone: None,
                level: None,
            });
        }
        blocks.push(Block::Table {
            title: Some(title(r.complete_section).into()),
            columns: cs,
            rows,
            offset: Some(r.offset as u64),
            total: Some(total as u64),
            more: (next < total).then(|| operation(request(r.complete_section, next))),
            previous: (r.offset > 0).then(|| {
                operation(request(
                    r.complete_section,
                    (r.offset as usize).saturating_sub(WINDOW),
                ))
            }),
            tool: None,
            icon: Some("dataFile".into()),
            tone: None,
            provenance: Some(BlockProvenance::SourceArtifact),
        });
    }
    Ok(Page {
        id: id(r.complete_section),
        title: title(r.complete_section).into(),
        kind: Some("Iceberg captured evidence".into()),
        icon: Some("dataFile".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title(r.complete_section), "dataFile")],
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    })
}
fn budget_overview(b: &mut Budget, v: &DocumentOverviewV1) -> Result<(), Refusal> {
    use prisena_model::document::{
        MAX_COLUMNS_HINT, MAX_LABEL_BYTES, MAX_QUERY_TABLES, MAX_WARNINGS, valid_query_table_name,
    };
    // This finite legacy table overview does not clone a schema-qualified
    // catalog without its own original nested-storage source invoice.
    if v.query_catalog.is_some() {
        return Err(Refusal::Overview);
    }
    b.storage::<DocumentOverviewV1>(1)?;
    b.text(40)?;
    for s in [
        &v.session_id,
        &v.source_name,
        &v.source_path,
        &v.source_revision,
    ] {
        if s.is_empty() || !clean(s, MAX_TEXT_BYTES) {
            return Err(Refusal::Overview);
        }
        b.text(s.len())?;
    }
    if v.file_size.is_some() {
        return Err(Refusal::Overview);
    } // this target is a table
    if let Some(s) = &v.modified_at {
        if s.is_empty() || !clean(s, MAX_TEXT_BYTES) {
            return Err(Refusal::Overview);
        }
        b.text(s.len())?;
    }
    if v.warnings.len() > MAX_WARNINGS || v.query_tables.len() > MAX_QUERY_TABLES {
        return Err(Refusal::Overview);
    }
    b.storage::<String>(v.warnings.len())?;
    for s in &v.warnings {
        if !clean(s, MAX_TEXT_BYTES) {
            return Err(Refusal::Overview);
        }
        b.text(s.len())?;
    }
    fn names(b: &mut Budget, values: &[String], max: usize, label: usize) -> Result<(), Refusal> {
        if values.len() > max {
            return Err(Refusal::Overview);
        }
        b.storage::<String>(values.len())?;
        for (i, s) in values.iter().enumerate() {
            if s.is_empty() || !clean(s, label) || values[..i].contains(s) {
                return Err(Refusal::Overview);
            }
            b.text(s.len())?;
        }
        Ok(())
    }
    names(b, &v.query_columns, MAX_COLUMNS_HINT, MAX_LABEL_BYTES)?;
    b.storage::<prisena_model::document::DocumentQueryTableV1>(v.query_tables.len())?;
    for (i, t) in v.query_tables.iter().enumerate() {
        if !valid_query_table_name(&t.name)
            || v.query_tables[..i].iter().any(|old| old.name == t.name)
        {
            return Err(Refusal::Overview);
        }
        b.text(t.name.len())?;
        names(b, &t.columns, MAX_COLUMNS_HINT, MAX_LABEL_BYTES)?;
    }
    Ok(())
}
const LEGACY: [(&str, &str, &str, Option<super::document::Section>); 5] = [
    (
        "schemas",
        "Declared schemas",
        "schema",
        Some(super::document::Section::Schemas),
    ),
    (
        "properties",
        "Declared properties",
        "metadata",
        Some(super::document::Section::Properties),
    ),
    (
        "partition-specs",
        "Declared partition specifications",
        "metadata",
        Some(super::document::Section::PartitionSpecs),
    ),
    (
        "sort-orders",
        "Declared sort orders",
        "metadata",
        Some(super::document::Section::SortOrders),
    ),
    ("raw-0", "Original captured JSON", "raw", None),
];
fn legacy_descriptor(
    id: &str,
    title: &str,
    function: &str,
    section: Option<super::document::Section>,
) -> PageDescriptor {
    PageDescriptor {
        id: id.into(),
        title: title.into(),
        kind: Some("Iceberg metadata declaration".into()),
        icon: Some("dataFile".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title, "dataFile")],
        load: OperationRef::with_request(
            format!("iceberg.{function}"),
            match section {
                Some(section) => json!({"section":section,"offset":0}),
                None => json!({"offset":0}),
            },
        ),
    }
}
fn quote_open(e: &impl Evidence, overview: &DocumentOverviewV1) -> Result<WorkingQuote, Refusal> {
    let mut b = budget_page(e, request(Section::Overview, 0))?;
    budget_overview(&mut b, overview)?;
    b.storage::<OpenDocumentResultV1>(1)?;
    b.storage::<InspectionDocumentV1>(1)?;
    b.storage::<Page>(ROOT_SECTIONS.len() + LEGACY.len())?;
    b.storage::<OutlineNode>(ROOT_SECTIONS.len() + LEGACY.len())?;
    b.text(TITLE.len())?;
    b.text(40)?;
    for s in ROOT_SECTIONS {
        b.descriptor()?;
        b.text(title(s).len())?;
        b.text(128)?;
    }
    for _ in LEGACY {
        b.descriptor()?;
        b.text(128)?;
        b.text(256)?;
    }
    b.finish()
}
fn open_view(
    e: &impl Evidence,
    overview: &DocumentOverviewV1,
) -> Result<OpenDocumentResultV1, Refusal> {
    let mut pages = Vec::with_capacity(ROOT_SECTIONS.len() + LEGACY.len());
    let mut outline = Vec::with_capacity(ROOT_SECTIONS.len() + LEGACY.len());
    pages.push(page_view(e, request(Section::Overview, 0))?);
    for s in ROOT_SECTIONS {
        let d = descriptor(s);
        outline.push(OutlineNode {
            id: d.id.clone(),
            label: d.title.clone(),
            page_id: Some(d.id.clone()),
            ..Default::default()
        });
        if s != Section::Overview {
            pages.push(Page {
                id: d.id,
                title: d.title,
                kind: d.kind,
                icon: d.icon,
                breadcrumbs: d.breadcrumbs,
                tags: Vec::new(),
                actions: Vec::new(),
                blocks: Vec::new(),
                load: Some(d.load),
                detail: None,
            });
        }
    }
    for (id, title, function, section) in LEGACY {
        let d = legacy_descriptor(id, title, function, section);
        outline.push(OutlineNode {
            id: d.id.clone(),
            label: d.title.clone(),
            page_id: Some(d.id.clone()),
            ..Default::default()
        });
        pages.push(Page {
            id: d.id,
            title: d.title,
            kind: d.kind,
            icon: d.icon,
            breadcrumbs: d.breadcrumbs,
            tags: Vec::new(),
            actions: Vec::new(),
            blocks: Vec::new(),
            load: Some(d.load),
            detail: None,
        });
    }
    Ok(OpenDocumentResultV1::new(
        overview.clone(),
        InspectionDocumentV1::new(TITLE, outline, pages),
    ))
}
/// Pure borrowed quote; includes generic model validation and encoding through
/// the encoded envelope's last use. Caller must additionally enforce its frozen
/// Job payload limit (never above2MiB) and retain Encoded through response handoff.
pub fn open_working_quote(
    snapshot: &RetainedSnapshot,
    overview: &DocumentOverviewV1,
) -> Result<WorkingQuote, Refusal> {
    quote_open(snapshot, overview)
}
pub fn page_working_quote(
    snapshot: &RetainedSnapshot,
    r: Request,
) -> Result<WorkingQuote, Refusal> {
    budget_page(snapshot, r)?.finish()
}
fn project_open<C: CompleteControl>(
    snapshot: &impl Evidence,
    overview: &DocumentOverviewV1,
    control: &mut C,
) -> Result<Projection<OpenDocumentResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    let quote = quote_open(snapshot, overview).map_err(ProjectionFailure::Refused)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let payment = control
        .reserve_working(quote.total as u64)
        .map_err(ProjectionFailure::Current)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let value = open_view(snapshot, overview).map_err(ProjectionFailure::Refused)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    Ok(Projection {
        value,
        quote,
        payment,
    })
}
fn project_page<C: CompleteControl>(
    snapshot: &impl Evidence,
    r: Request,
    control: &mut C,
) -> Result<Projection<DocumentPageResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    let quote = budget_page(snapshot, r)
        .and_then(Budget::finish)
        .map_err(ProjectionFailure::Refused)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let payment = control
        .reserve_working(quote.total as u64)
        .map_err(ProjectionFailure::Current)?;
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    let value =
        DocumentPageResultV1::new(page_view(snapshot, r).map_err(ProjectionFailure::Refused)?);
    control.checkpoint().map_err(ProjectionFailure::Current)?;
    Ok(Projection {
        value,
        quote,
        payment,
    })
}
/// Borrowed quote for the metadata-only capture before publication. The
/// overview's existing storage is caller-owned; its construction needs its own
/// prior quote. This creates no source grant, permit, retained Session or rows.
pub fn open_captured_working_quote(
    snapshot: &CapturedSnapshot<prisena_capture::CaptureReservation>,
    overview: &DocumentOverviewV1,
) -> Result<WorkingQuote, Refusal> {
    quote_open(snapshot, overview)
}
/// Build under THIS capture's actual original Open account, before its final
/// source fence/retained transfer/seal. Encode/validate while the returned
/// original permit is live; no naked result extraction or publication occurs.
/// The normal adapter/result handoff and process/bootstrap qualification remain
/// separate. Descriptor-bound row facts use the same original capture owner.
pub fn open_captured(
    snapshot: &CapturedSnapshot<prisena_capture::CaptureReservation>,
    overview: &DocumentOverviewV1,
    control: &mut OriginalCaptureControl,
) -> Result<
    Projection<OpenDocumentResultV1, prisena_capture::CaptureReservation>,
    ProjectionFailure<SourceControlFailure>,
> {
    if !snapshot.same_runtime(control.runtime()) {
        return Err(ProjectionFailure::Refused(Refusal::InconsistentCapture));
    }
    project_open(snapshot, overview, control)
}
/// Construct the complete generic Open envelope only after the same prior
/// working reservation succeeds. No factory or source capability is changed.
pub fn open<C: CompleteControl>(
    snapshot: &RetainedSnapshot,
    overview: &DocumentOverviewV1,
    control: &mut C,
) -> Result<Projection<OpenDocumentResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    project_open(snapshot, overview, control)
}
/// Project one retained window with the current projection Job's account.
/// Never pass the sealed historical Open control to this operation.
pub fn page<C: CompleteControl>(
    snapshot: &RetainedSnapshot,
    r: Request,
    control: &mut C,
) -> Result<Projection<DocumentPageResultV1, C::Permit>, ProjectionFailure<C::Error>> {
    project_page(snapshot, r, control)
}
#[cfg(test)]
mod tests;

#[cfg(test)]
mod handoff_tests;
