//! Parquet evidence.
//!
//! Footer overview, schema, Row Groups, Column Chunks, physical Pages, and the
//! bounded inline preview. Knows nothing about Sessions or Workspaces — the
//! kernel composes this with its siblings.

mod capture;
mod column_storage;
mod contained;
#[cfg(test)]
mod dictionary_index_tests;
mod inspection;
#[cfg(test)]
mod metadata_probes;
pub mod metadata_tables;
#[cfg(test)]
mod mutation_tests;
mod open_budget;
mod open_timing;
mod page_header;
pub mod quick_look;

pub use capture::ParquetCaptureControl;
pub use column_storage::{LeafColumnStorage, LeafLevels, fold_leaf_columns, leaf_column_storage};
pub use open_budget::ParquetOpenBudget;
pub use open_timing::{ParquetOpenTimingObserver, ParquetOpenTimingStage};
pub use page_header::{
    PageHeaderField, PageHeaderFieldName, PageHeaderFieldValue, PageHeaderFields,
};

pub use inspection::{
    PREVIEW_CELL_CHARACTERS, PREVIEW_RESPONSE_BYTES, PageDecodedEntries, PageDecodedEntry,
    PageDecodedPayload, PageDetailHeader, PageDictionaryIndices, PagePayloadLayout,
    PagePayloadSection, PagePayloadSectionKind, PageStorageEvidence, ParquetDataPreview,
    ParquetPage, ParquetPageByteView, ParquetPageDetail, ParquetPageKind, ParquetPagePage,
    ParquetPageWindow, ParquetPreviewScope, PreviewColumn, PreviewSemantics, RowRangeSource,
    get_parquet_pages, inspect_parquet_page_detail, inspect_parquet_page_detail_from_random_access,
    parquet_arrow_schema, parquet_page_stored_extent, preview_parquet_data,
    preview_parquet_data_from_random_access, random_access_async_file_reader,
    read_parquet_page_window_from_random_access,
};

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::fs::File;
use std::future::Future;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use bytes::{Bytes, BytesMut};
use chrono::{DateTime, SecondsFormat, Utc};
use datafusion::parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions};
use datafusion::parquet::arrow::async_reader::MetadataFetch;
use datafusion::parquet::basic::{
    ConvertedType, DecimalType, GeometryType, IntType, LogicalType, Repetition, TimeUnit,
    Type as PhysicalType, VariantType,
};
use datafusion::parquet::errors::{ParquetError, Result as ParquetResult};
use datafusion::parquet::file::metadata::{
    PageIndexPolicy, ParquetMetaData, ParquetMetaDataReader,
};
use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
use datafusion::parquet::schema::types::Type as ParquetType;
use serde::Serialize;

use capture::{CaptureFile, CaptureReads, RequiredRetention, UncontrolledCapture, serialized_len};
use open_timing::{MetadataRandomAccess, MetadataReader, MetadataTiming};

use prisena_model::{
    CommandResult, DataTypeFamily, FileStamp, FileWitness, coverage, file_witness, make_scoped_id,
    nonnegative, page_bounds, source_revision, truncate_chars,
};

const REMOTE_METADATA_RANGE_BYTES: u64 = 8 * 1024 * 1024;

/// One format-native asynchronous random-read source. The trait deliberately
/// knows no URL, bucket, signer, credential, object store, Connection, or
/// Session; the composing kernel must enforce those concerns before bytes
/// cross this seam.
pub trait ParquetRandomAccess: Send + Sync {
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Maximum size of one coalesced read of consecutive byte ranges.
    fn adjacent_range_limit(&self) -> u64 {
        0
    }

    /// Reads this source serves at once. Random-access Open scans up to this
    /// many Column Chunks' Page headers concurrently (at most eight); the
    /// default keeps one read in flight.
    fn concurrent_reads(&self) -> usize {
        1
    }

    fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_>;
}

pub type ParquetRangeFuture<'a> = Pin<Box<dyn Future<Output = CommandResult<Bytes>> + Send + 'a>>;

/// Display-only provenance supplied by the owner that already bound the
/// random-read source to an immutable Revision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteParquetOverviewProvenance {
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub modified_at: String,
}

struct ChunkedMetadataFetch<'a, Reader: ?Sized> {
    reader: &'a Reader,
}

impl<Reader> MetadataFetch for ChunkedMetadataFetch<'_, Reader>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    fn fetch(
        &mut self,
        range: std::ops::Range<u64>,
    ) -> futures::future::BoxFuture<'_, ParquetResult<Bytes>> {
        Box::pin(async move {
            read_random_access_range(self.reader, range)
                .await
                .map_err(ParquetError::General)
        })
    }
}

/// One physical Parquet file a Session has authorized reads of.
///
/// A Parquet Session's subject is the file it opened. Footer representation
/// stays private so callers cannot reproduce Parquet evidence traversal outside
/// this module.
#[derive(Clone)]
pub struct ParquetSubject {
    /// The path the file was opened at, or a remote object's display path:
    /// evidence text, never opened again.
    path: PathBuf,
    stamp: FileStamp,
    /// What the opened file's `fstat` stated when the Open began; a local
    /// subject's every later read checks it still does.
    object_witness: Option<FileWitness>,
    /// A local subject's opened file, which every later read of it uses at
    /// explicit positions; a remote subject reads through its owner's source.
    file: Option<Arc<File>>,
    metadata: Arc<ParquetMetaData>,
    structure: Arc<ParquetStructureArena>,
    /// The footer this Open measured, its tail included. Retained because the
    /// Quick Look's file layout places the footer by it, and re-reading it
    /// would be source I/O.
    footer_bytes: u64,
    retained_bytes: u64,
    metadata_source_read_bytes: u64,
    offset_index_retained_bytes: u64,
    live_reads_invalid: Arc<AtomicBool>,
}

impl ParquetSubject {
    /// The canonical path this subject was opened at, for display only.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Monotonically close future live reads after another owner confirms that
    /// this subject's source changed. Retained structure is unaffected.
    pub fn invalidate_live_reads(&self) {
        self.live_reads_invalid.store(true, Ordering::Release);
    }

    /// Reject a new live operation after another owner established a
    /// definitive source failure. Remote adapters use this without probing a
    /// synthetic local path.
    pub fn ensure_live_reads_available(&self) -> CommandResult<()> {
        if self.live_reads_invalid.load(Ordering::Acquire) {
            Err(live_read_invalid_message())
        } else {
            Ok(())
        }
    }

    /// Accounted bytes retained by this subject's footer and normalized
    /// structure arena. The Session registry uses this for process admission.
    pub fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    /// Metadata bytes observed from the source while producing this arena.
    pub fn metadata_source_read_bytes(&self) -> u64 {
        self.metadata_source_read_bytes
    }

    pub fn offset_index_retained_bytes(&self) -> u64 {
        self.offset_index_retained_bytes
    }

    pub fn structure_counts(&self) -> ParquetStructureCounts {
        ParquetStructureCounts {
            row_groups: self.structure.row_groups.len(),
            column_chunks: self.structure.column_chunks.iter().map(Vec::len).sum(),
            pages: self
                .structure
                .page_inventories
                .iter()
                .flat_map(|columns| columns.iter())
                .map(|inventory| inventory.page_count())
                .sum(),
        }
    }

    /// Read `range` of a local subject's opened file at its position, between
    /// two checks that the file is still the one this subject opened. Every
    /// Job of a Session shares the descriptor, so no read moves its offset.
    pub fn read_local_range(&self, range: std::ops::Range<u64>) -> CommandResult<Bytes> {
        let file = self
            .file
            .as_ref()
            .ok_or_else(|| "A remote Parquet subject has no local file".to_owned())?;
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|length| usize::try_from(length).ok())
            .ok_or_else(|| "The requested Parquet range is invalid".to_owned())?;
        ensure_unchanged(self)?;
        let mut bytes = vec![0; length];
        std::os::unix::fs::FileExt::read_exact_at(file.as_ref(), &mut bytes, range.start)
            .map_err(|error| format!("Could not read the opened Parquet file: {error}"))?;
        ensure_unchanged(self)?;
        Ok(Bytes::from(bytes))
    }

    /// A local subject's opened file, read only at explicit positions.
    pub(crate) fn positional_file(&self) -> CommandResult<PositionalFile> {
        self.file
            .as_ref()
            .map(|file| PositionalFile(Arc::clone(file)))
            .ok_or_else(|| "A remote Parquet subject has no local file".to_owned())
    }
}

/// A Session's shared descriptor as parquet-rs reads it: every read at an
/// explicit position, so concurrent readers never move each other's offset.
#[derive(Clone)]
pub(crate) struct PositionalFile(Arc<File>);

impl PositionalFile {
    /// A sequential reader with its own offset, starting at the beginning.
    pub(crate) fn reader(&self) -> PositionalRead {
        PositionalRead {
            file: Arc::clone(&self.0),
            offset: 0,
        }
    }

    pub(crate) fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> std::io::Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(self.0.as_ref(), buffer, offset)
    }
}

/// One sequential reader of a [`PositionalFile`], with its own offset.
pub(crate) struct PositionalRead {
    file: Arc<File>,
    offset: u64,
}

impl Read for PositionalRead {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = std::os::unix::fs::FileExt::read_at(self.file.as_ref(), buffer, self.offset)?;
        self.offset += read as u64;
        Ok(read)
    }
}

impl Seek for PositionalRead {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let next = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.offset.checked_add_signed(delta),
            SeekFrom::End(delta) => self.file.metadata()?.len().checked_add_signed(delta),
        }
        .ok_or_else(|| std::io::Error::other("seek outside the file"))?;
        self.offset = next;
        Ok(next)
    }
}

impl datafusion::parquet::file::reader::Length for PositionalFile {
    fn len(&self) -> u64 {
        self.0
            .metadata()
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    }
}

impl datafusion::parquet::file::reader::ChunkReader for PositionalFile {
    type T = PositionalRead;

    fn get_read(&self, start: u64) -> ParquetResult<Self::T> {
        Ok(PositionalRead {
            file: Arc::clone(&self.0),
            offset: start,
        })
    }

    fn get_bytes(&self, start: u64, length: usize) -> ParquetResult<Bytes> {
        let mut bytes = vec![0; length];
        std::os::unix::fs::FileExt::read_exact_at(self.0.as_ref(), &mut bytes, start)
            .map_err(|error| ParquetError::External(Box::new(error)))?;
        Ok(Bytes::from(bytes))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParquetStructureCounts {
    pub row_groups: usize,
    pub column_chunks: usize,
    pub pages: usize,
}

#[derive(Default, Serialize)]
struct ParquetStructureArena {
    row_groups: Vec<RowGroup>,
    column_chunks: Vec<Vec<ColumnChunk>>,
    page_inventories: Vec<Vec<inspection::ParquetPageInventory>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub parquet_version: String,
    pub created_by: String,
    pub row_count: u64,
    pub row_group_count: usize,
    pub leaf_column_count: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub footer_bytes: u64,
    pub modified_at: String,
    pub codec_summary: Vec<String>,
    pub has_column_index: bool,
    pub has_offset_index: bool,
    pub has_bloom_filter: bool,
    pub schema: Vec<SchemaField>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    pub id: String,
    pub name: String,
    pub logical_type: String,
    /// The family of `logical_type`, derived by the label's own precedence so
    /// the two can never disagree.
    pub logical_type_family: DataTypeFamily,
    pub physical_type: String,
    /// The family of `physical_type`; a group is `Nested`.
    pub physical_type_family: DataTypeFamily,
    pub repetition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_id: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SchemaField>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowGroupPage {
    pub status: &'static str,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<RowGroup>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowGroup {
    pub ordinal: usize,
    pub rows: u64,
    pub columns: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub offset: u64,
    pub total_byte_size: u64,
    pub index_coverage: f64,
    pub bloom_coverage: f64,
    /// The Row Group's declared `sorting_columns`, most significant key
    /// first; `None` when the writer declared no sort order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sorting: Option<Vec<SortingKey>>,
}

/// One key of a Row Group's declared sort order, as the footer's
/// `SortingColumn` states it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortingKey {
    /// The sorted leaf's column path, or `column#<index>` when the index
    /// names no column of the Row Group.
    pub column: String,
    pub descending: bool,
    pub nulls_first: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnChunkPage {
    pub status: &'static str,
    pub row_group: usize,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<ColumnChunk>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnChunk {
    pub row_group: usize,
    pub ordinal: usize,
    pub path: String,
    pub physical_type: String,
    /// The family of `physical_type`.
    pub physical_type_family: DataTypeFamily,
    pub logical_type: String,
    /// The family of `logical_type`, derived by the label's own precedence so
    /// the two can never disagree.
    pub logical_type_family: DataTypeFamily,
    pub codec: String,
    pub encodings: Vec<String>,
    pub values: u64,
    pub null_count: Option<u64>,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub data_offset: i64,
    pub min: String,
    pub max: String,
    pub column_index: &'static str,
    pub offset_index: &'static str,
    pub bloom_filter: &'static str,
}

/// Open one standalone Parquet target and construct its complete overview.
pub fn inspect_parquet_file(
    path: &Path,
    session_number: u64,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    let policy = ParquetOpenBudget::default();
    inspect_parquet_file_with_policy(path, session_number, &policy)
}

/// One local Parquet file its owner already opened: the descriptor every
/// read of the subject uses, and the path it was opened at, which names the
/// file in the evidence and is never opened again (ADR-0165).
pub struct OpenedParquetFile {
    pub file: Arc<File>,
    pub path: PathBuf,
}

impl OpenedParquetFile {
    /// Open `path` here, for a caller outside a Worker that holds no
    /// descriptor, such as a test or a measurement tool.
    pub fn open(path: &Path) -> CommandResult<Self> {
        let path = path
            .canonicalize()
            .map_err(|error| format!("Could not resolve selected path: {error}"))?;
        let file = File::open(&path)
            .map_err(|error| format!("Could not open selected Parquet file: {error}"))?;
        Ok(Self {
            file: Arc::new(file),
            path,
        })
    }
}

/// Open one standalone target under a caller-supplied frozen policy.
pub fn inspect_parquet_file_with_policy(
    path: &Path,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    inspect_opened_parquet_file(OpenedParquetFile::open(path)?, session_number, policy)
}

/// Capture a file its owner already opened, under a caller-supplied frozen
/// policy and no Job's cancellation or deadline: a Generate readback of the
/// file it just wrote.
pub fn inspect_opened_parquet_file(
    source: OpenedParquetFile,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    inspect_parquet_file_with_control(
        source,
        session_number,
        policy,
        Arc::new(UncontrolledCapture),
    )
}

/// Capture an opened local target under caller-owned cancellation, deadline
/// and shared metadata-read admission. The control is used only during
/// capture and is not retained by the resulting Subject. Existing
/// uncontrolled entry points retain their format-policy bounds.
pub fn inspect_parquet_file_with_control(
    source: OpenedParquetFile,
    session_number: u64,
    policy: &ParquetOpenBudget,
    control: Arc<dyn ParquetCaptureControl>,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    inspect_parquet_file_with_control_and_timing(source, session_number, policy, control, None)
}

/// The controlled Open with an optional data-free timing sink. Observations
/// cover completed metadata and capture scopes; failures leave missing scopes.
pub fn inspect_parquet_file_with_control_and_timing(
    source: OpenedParquetFile,
    session_number: u64,
    policy: &ParquetOpenBudget,
    control: Arc<dyn ParquetCaptureControl>,
    observer: Option<&ParquetOpenTimingObserver>,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    contained::contained("Parquet Open", || {
        capture_local(source, session_number, policy, control, observer)
    })
}

fn capture_local(
    source: OpenedParquetFile,
    session_number: u64,
    policy: &ParquetOpenBudget,
    control: Arc<dyn ParquetCaptureControl>,
    observer: Option<&ParquetOpenTimingObserver>,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    let (subject, footer_bytes, offset_index_warning, capture_started) =
        load_parquet_subject_with_evidence(source, policy, Arc::clone(&control), observer)?;
    control.check_live()?;
    let mut overview = build_overview(
        &subject.path,
        subject.stamp,
        footer_bytes,
        &subject.metadata,
        session_number,
    );
    if let Some(warning) = offset_index_warning {
        overview.warnings.push(warning);
    }
    control.check_live()?;
    open_timing::report_elapsed(observer, ParquetOpenTimingStage::Capture, capture_started);
    Ok((subject, overview))
}

/// Read only the bounded Parquet footer through a caller-owned random-read
/// boundary and project a retained Overview. This intentionally publishes no
/// [`ParquetSubject`]: the complete remote structure arena and Session
/// publication remain a later composition step.
pub async fn inspect_parquet_overview_from_random_access<Reader>(
    reader: &Reader,
    provenance: RemoteParquetOverviewProvenance,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<ParquetOverview>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    contained::contained_async(
        "Parquet footer read",
        overview_from_random_access(reader, provenance, session_number, policy),
    )
    .await
}

async fn overview_from_random_access<Reader>(
    reader: &Reader,
    provenance: RemoteParquetOverviewProvenance,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<ParquetOverview>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    validate_remote_provenance(&provenance)?;
    let file_size = reader.len();
    if file_size < 8 {
        return Err("The remote object is too short to contain a Parquet footer".to_owned());
    }
    let tail = read_random_access_range(reader, file_size - 8..file_size).await?;
    if tail.len() != 8 || &tail[4..] != b"PAR1" {
        return Err("The remote object does not end with a valid Parquet footer".to_owned());
    }
    let metadata_bytes = u32::from_le_bytes(
        tail[..4]
            .try_into()
            .expect("the exact eight-byte footer contains four length bytes"),
    );
    let footer_bytes = u64::from(metadata_bytes)
        .checked_add(8)
        .ok_or_else(|| "Remote Parquet footer length overflowed".to_owned())?;
    if footer_bytes > file_size {
        return Err("The remote Parquet footer is larger than its object".to_owned());
    }
    enforce_limit("Parquet footer bytes", footer_bytes, policy.footer_bytes)?;

    let metadata = ParquetMetaDataReader::new()
        .load_and_finish(ChunkedMetadataFetch { reader }, file_size)
        .await
        .map_err(|error| format!("The remote object is not readable Parquet: {error}"))?;
    validate_remote_overview_bounds(&metadata, policy)?;

    let mut overview = build_overview(
        Path::new(&provenance.source_path),
        FileStamp {
            bytes: file_size,
            modified_nanos: 0,
        },
        footer_bytes,
        &metadata,
        session_number,
    );
    overview.source_name = provenance.source_name;
    overview.source_path = provenance.source_path;
    overview.source_revision = provenance.source_revision;
    overview.modified_at = provenance.modified_at;
    // What this tracer leaves out is a shortfall of the Overview it publishes.
    overview.warnings.insert(
        0,
        "Remote Overview metadata was read only through revision-guarded byte ranges. A complete remote structure arena and live Query capability are not published by this tracer."
            .to_owned(),
    );
    Ok(overview)
}

/// Capture one complete immutable Parquet structure arena through a caller-
/// owned asynchronous random-read boundary.
///
/// This is the remote counterpart to [`inspect_parquet_file_with_policy`]. It
/// retains footer metadata, bounded optional Offset Index content, and every
/// admitted physical Page header before returning. The returned subject owns
/// no reader or credential capability; the composing Session must retain its
/// bound source separately for later live reads.
pub async fn inspect_parquet_file_from_random_access<Reader>(
    reader: &Reader,
    provenance: RemoteParquetOverviewProvenance,
    session_number: u64,
    policy: &ParquetOpenBudget,
) -> CommandResult<(ParquetSubject, ParquetOverview)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    inspect_parquet_file_from_random_access_with_timing(
        reader,
        provenance,
        session_number,
        policy,
        None,
    )
    .await
}

/// Random-access Open with the same optional, completed-scope observations as
/// the controlled local Open. No timer is attached to structure Page reads.
pub async fn inspect_parquet_file_from_random_access_with_timing<Reader>(
    reader: &Reader,
    provenance: RemoteParquetOverviewProvenance,
    session_number: u64,
    policy: &ParquetOpenBudget,
    observer: Option<&ParquetOpenTimingObserver>,
) -> CommandResult<(ParquetSubject, ParquetOverview)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    contained::contained_async(
        "Parquet Open",
        capture_from_random_access(reader, provenance, session_number, policy, observer),
    )
    .await
}

async fn capture_from_random_access<Reader>(
    reader: &Reader,
    provenance: RemoteParquetOverviewProvenance,
    session_number: u64,
    policy: &ParquetOpenBudget,
    observer: Option<&ParquetOpenTimingObserver>,
) -> CommandResult<(ParquetSubject, ParquetOverview)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    validate_remote_provenance(&provenance)?;
    let counted = CountingRandomAccess::new(reader);
    let file_size = counted.len();
    let metadata_timing = observer.map(|_| MetadataTiming::new());
    let (footer_bytes, initial_metadata, mut retention) = if let Some(timing) = &metadata_timing {
        load_remote_open_metadata(&MetadataRandomAccess::new(&counted, timing), policy).await?
    } else {
        load_remote_open_metadata(&counted, policy).await?
    };
    if let Some(timing) = &metadata_timing {
        timing.report(observer);
    }
    open_timing::report(
        observer,
        ParquetOpenTimingStage::CaptureBegin,
        Duration::ZERO,
    );
    let capture_started = observer.map(|_| Instant::now());

    let path = PathBuf::from(&provenance.source_path);
    let stamp = FileStamp {
        bytes: file_size,
        modified_nanos: 0,
    };
    let mut subject = ParquetSubject {
        path,
        stamp,
        object_witness: None,
        file: None,
        metadata: Arc::clone(&retention.metadata),
        structure: Arc::new(ParquetStructureArena::default()),
        footer_bytes,
        retained_bytes: 0,
        metadata_source_read_bytes: 0,
        offset_index_retained_bytes: 0,
        live_reads_invalid: Arc::new(AtomicBool::new(false)),
    };
    let mut structure =
        capture_structure_arena_from_random_access(&subject, &counted, policy).await?;
    let mut required_bytes =
        measure_subject_retained_bytes(footer_bytes, &subject.path, &structure)?;
    enforce_limit(
        "Parquet subject retained bytes",
        required_bytes,
        policy.subject_retained_bytes,
    )?;
    let mut retained_bytes = checked_total(required_bytes, retention.retained_bytes)?;
    if retained_bytes > policy.subject_retained_bytes && retention.retained_bytes > 0 {
        retention = OffsetIndexRetention::not_retained(
            Arc::clone(&initial_metadata),
            retention.declared_bytes,
            0,
            format!(
                "Offset Index contents were not retained because the complete required structure needs {required_bytes} of this Open policy's {}-byte per-subject retention.",
                policy.subject_retained_bytes
            ),
        );
        subject.metadata = Arc::clone(&retention.metadata);
        structure = capture_structure_arena_from_random_access(&subject, &counted, policy).await?;
        required_bytes = measure_subject_retained_bytes(footer_bytes, &subject.path, &structure)?;
        enforce_limit(
            "Parquet subject retained bytes",
            required_bytes,
            policy.subject_retained_bytes,
        )?;
        retained_bytes = required_bytes;
    }
    subject.structure = Arc::new(structure);
    subject.retained_bytes = retained_bytes;
    subject.metadata_source_read_bytes = counted.source_bytes()?;
    subject.offset_index_retained_bytes = retention.retained_bytes;

    let mut overview = build_overview(
        &subject.path,
        subject.stamp,
        footer_bytes,
        &subject.metadata,
        session_number,
    );
    overview.source_name = provenance.source_name;
    overview.source_path = provenance.source_path;
    overview.source_revision = provenance.source_revision;
    overview.modified_at = provenance.modified_at;
    if let Some(warning) = retention.warning {
        overview.warnings.push(warning);
    }
    open_timing::report_elapsed(observer, ParquetOpenTimingStage::Capture, capture_started);
    Ok((subject, overview))
}

async fn load_remote_open_metadata<Reader>(
    reader: &Reader,
    policy: &ParquetOpenBudget,
) -> CommandResult<(u64, Arc<ParquetMetaData>, OffsetIndexRetention)>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let footer_bytes = remote_footer_size(reader, policy).await?;
    let initial_metadata = Arc::new(
        ParquetMetaDataReader::new()
            .with_column_index_policy(PageIndexPolicy::Skip)
            .with_offset_index_policy(PageIndexPolicy::Skip)
            .load_and_finish(ChunkedMetadataFetch { reader }, reader.len())
            .await
            .map_err(|error| format!("The remote object is not readable Parquet: {error}"))?,
    );
    validate_remote_overview_bounds(&initial_metadata, policy)?;
    let retention =
        retain_remote_offset_indexes(reader, Arc::clone(&initial_metadata), policy).await;
    Ok((footer_bytes, initial_metadata, retention))
}

struct CountingRandomAccess<'a, Reader: ?Sized> {
    reader: &'a Reader,
    source_bytes: AtomicU64,
}

impl<'a, Reader: ?Sized> CountingRandomAccess<'a, Reader> {
    fn new(reader: &'a Reader) -> Self {
        Self {
            reader,
            source_bytes: AtomicU64::new(0),
        }
    }

    fn source_bytes(&self) -> CommandResult<u64> {
        let bytes = self.source_bytes.load(Ordering::Acquire);
        (bytes != u64::MAX)
            .then_some(bytes)
            .ok_or_else(|| "Parquet metadata source-read accounting overflowed".to_owned())
    }
}

impl<Reader> ParquetRandomAccess for CountingRandomAccess<'_, Reader>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    fn len(&self) -> u64 {
        self.reader.len()
    }

    fn concurrent_reads(&self) -> usize {
        self.reader.concurrent_reads()
    }

    fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            let bytes = self.reader.read_range(range).await?;
            let length = u64::try_from(bytes.len())
                .map_err(|_| "Parquet source range length is not addressable".to_owned())?;
            self.source_bytes
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                    current.checked_add(length)
                })
                .map_err(|_| "Parquet metadata source-read accounting overflowed".to_owned())?;
            Ok(bytes)
        })
    }
}

async fn remote_footer_size<Reader>(
    reader: &Reader,
    policy: &ParquetOpenBudget,
) -> CommandResult<u64>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let file_size = reader.len();
    if file_size < 8 {
        return Err("The remote object is too short to contain a Parquet footer".to_owned());
    }
    let tail = read_random_access_range(reader, file_size - 8..file_size).await?;
    if tail.len() != 8 || &tail[4..] != b"PAR1" {
        return Err("The remote object does not end with a valid Parquet footer".to_owned());
    }
    let metadata_bytes = u32::from_le_bytes(
        tail[..4]
            .try_into()
            .expect("the exact eight-byte footer contains four length bytes"),
    );
    let footer_bytes = u64::from(metadata_bytes)
        .checked_add(8)
        .ok_or_else(|| "Remote Parquet footer length overflowed".to_owned())?;
    if footer_bytes > file_size {
        return Err("The remote Parquet footer is larger than its object".to_owned());
    }
    enforce_limit("Parquet footer bytes", footer_bytes, policy.footer_bytes)?;
    Ok(footer_bytes)
}

async fn retain_remote_offset_indexes<Reader>(
    reader: &Reader,
    initial_metadata: Arc<ParquetMetaData>,
    policy: &ParquetOpenBudget,
) -> OffsetIndexRetention
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let declared_bytes = match declared_offset_index_bytes(&initial_metadata) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return OffsetIndexRetention::absent(initial_metadata, None),
        Err(warning) => return OffsetIndexRetention::absent(initial_metadata, Some(warning)),
    };
    if declared_bytes > policy.offset_index_bytes_per_subject {
        return OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            0,
            format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes, above this Open policy's {}-byte per-subject limit.",
                policy.offset_index_bytes_per_subject
            ),
        );
    }
    let session_allowance = policy.offset_index_bytes_per_session;
    if declared_bytes > session_allowance {
        return OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            0,
            format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes and this Session's {session_allowance}-byte Offset Index pool has {session_allowance} bytes left."
            ),
        );
    }

    let metadata = ParquetMetaDataReader::new()
        .with_column_index_policy(PageIndexPolicy::Skip)
        .with_offset_index_policy(PageIndexPolicy::Optional)
        .load_and_finish(ChunkedMetadataFetch { reader }, reader.len())
        .await;
    match metadata {
        Ok(metadata) => OffsetIndexRetention {
            metadata: Arc::new(metadata),
            warning: None,
            retained_bytes: declared_bytes,
            source_bytes: 0,
            declared_bytes,
        },
        Err(error) => OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            0,
            format!(
                "Offset Index contents could not be retained; Page row ranges will use header evidence where possible: {error}"
            ),
        ),
    }
}

pub(crate) async fn read_random_access_range<Reader>(
    reader: &Reader,
    range: std::ops::Range<u64>,
) -> CommandResult<Bytes>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    if range.end <= range.start || range.end > reader.len() {
        return Err("Parquet metadata requested an invalid source range".to_owned());
    }
    let length = range.end - range.start;
    let capacity = usize::try_from(length)
        .map_err(|_| "Parquet metadata range is not addressable".to_owned())?;
    if length <= REMOTE_METADATA_RANGE_BYTES {
        let bytes = reader.read_range(range).await?;
        if bytes.len() != capacity {
            return Err("Parquet metadata source returned a short byte range".to_owned());
        }
        return Ok(bytes);
    }
    let mut bytes = BytesMut::with_capacity(capacity);
    let mut start = range.start;
    while start < range.end {
        let end = start
            .saturating_add(REMOTE_METADATA_RANGE_BYTES)
            .min(range.end);
        let chunk = reader.read_range(start..end).await?;
        let expected = usize::try_from(end - start)
            .map_err(|_| "Parquet metadata chunk is not addressable".to_owned())?;
        if chunk.len() != expected {
            return Err("Parquet metadata source returned a short byte range".to_owned());
        }
        bytes.extend_from_slice(&chunk);
        start = end;
    }
    Ok(bytes.freeze())
}

fn validate_remote_overview_bounds(
    metadata: &ParquetMetaData,
    policy: &ParquetOpenBudget,
) -> CommandResult<()> {
    let schema_fields = count_schema_fields(metadata.file_metadata().schema());
    enforce_limit("Parquet schema fields", schema_fields, policy.schema_fields)?;
    let row_groups = u64::try_from(metadata.num_row_groups())
        .map_err(|_| "Parquet Row Group count does not fit the capture counter".to_owned())?;
    enforce_limit("Parquet Row Groups", row_groups, policy.row_groups)?;
    let mut column_chunks = 0_u64;
    for row_group in metadata.row_groups() {
        column_chunks = column_chunks
            .checked_add(u64::try_from(row_group.num_columns()).map_err(|_| {
                "Parquet Column Chunk count does not fit the capture counter".to_owned()
            })?)
            .ok_or_else(|| "Parquet Column Chunk count overflowed".to_owned())?;
        enforce_limit("Parquet Column Chunks", column_chunks, policy.column_chunks)?;
    }
    Ok(())
}

fn validate_remote_provenance(provenance: &RemoteParquetOverviewProvenance) -> CommandResult<()> {
    let literal_name = provenance.source_path.starts_with("hdfs://")
        || provenance.source_path.starts_with("s3://");
    let bounded = [
        (&provenance.source_name, 1_024_usize, !literal_name),
        (&provenance.source_path, 8_192_usize, true),
        (&provenance.source_revision, 1_024_usize, true),
        (&provenance.modified_at, 128_usize, true),
    ];
    if bounded.iter().any(|(value, limit, require_trimmed)| {
        value.is_empty()
            || value.len() > *limit
            || (*require_trimmed && value.trim() != *value)
            || value
                .chars()
                .any(|character| character <= '\u{001f}' || character == '\u{007f}')
    }) || DateTime::parse_from_rfc3339(&provenance.modified_at).is_err()
    {
        return Err("Remote Parquet provenance is invalid or exceeds its bound".to_owned());
    }
    Ok(())
}

/// Reject later reads once the opened file changed: its descriptor's `fstat`
/// no longer matches the Open's witness. Replacing the file at its path does
/// not change the object this subject opened and reads.
pub fn ensure_unchanged(current: &ParquetSubject) -> CommandResult<()> {
    current.ensure_live_reads_available()?;
    let (Some(file), Some(expected)) = (&current.file, current.object_witness) else {
        return Err("A remote Parquet subject has no local file witness".to_owned());
    };
    let metadata = file
        .metadata()
        .map_err(|error| format!("The opened file could not be checked for this read: {error}"))?;
    if file_witness(&metadata)? != expected {
        current.invalidate_live_reads();
        return Err(live_read_invalid_message());
    }
    Ok(())
}

fn live_read_invalid_message() -> String {
    "The selected file changed after it was opened. Retained structure remains available; use Open Latest Revision before inspecting live data or running SQL."
        .to_string()
}

/// Return one bounded Row Group evidence page without exposing footer types.
pub fn get_row_groups(
    current: &ParquetSubject,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<RowGroupPage> {
    let total = current.structure.row_groups.len();
    let (start, end, effective_limit) = page_bounds(total, offset, requested_limit);
    let items = current.structure.row_groups[start..end].to_vec();

    Ok(RowGroupPage {
        status: "available",
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

/// Return one bounded Column Chunk evidence page without exposing footer types.
pub fn get_column_chunks(
    current: &ParquetSubject,
    row_group: usize,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let chunks = current
        .structure
        .column_chunks
        .get(row_group)
        .ok_or_else(|| {
            format!(
                "Row group {row_group} does not exist (file has {} row groups)",
                current.structure.row_groups.len()
            )
        })?;
    let total = chunks.len();
    let (start, end, effective_limit) = page_bounds(total, offset, requested_limit);
    let items = chunks[start..end].to_vec();

    Ok(ColumnChunkPage {
        status: "available",
        row_group,
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

fn load_parquet_subject_with_evidence(
    source: OpenedParquetFile,
    policy: &ParquetOpenBudget,
    control: Arc<dyn ParquetCaptureControl>,
    observer: Option<&ParquetOpenTimingObserver>,
) -> CommandResult<(ParquetSubject, u64, Option<String>, Option<Instant>)> {
    let source_started = observer.map(|_| Instant::now());
    let reads = CaptureReads::new(control);
    reads.check_live()?;
    // Every valid Parquet footer needs at least its length/magic trailer. A
    // zero-headroom attempt can stop before reading at all.
    reads.check_retained_bytes(policy.subject_retained_bytes, 8)?;
    let OpenedParquetFile { file: opened, path } = source;
    let opened_metadata = opened
        .metadata()
        .map_err(|error| format!("Could not inspect opened Parquet subject: {error}"))?;
    if !opened_metadata.is_file() {
        return Err("The opened Parquet subject is not a regular file".to_string());
    }
    let opened_witness = file_witness(&opened_metadata)?;
    let stamp = opened_witness.stamp;
    // Open reads in sequence through its own handle of the descriptor; no
    // other read of the file runs before the Session publishes.
    let capture = opened
        .try_clone()
        .map_err(|error| format!("Could not read opened Parquet subject: {error}"))?;
    let mut file = CaptureFile::new(capture, stamp.bytes, Arc::clone(&reads));
    open_timing::report_elapsed(observer, ParquetOpenTimingStage::Source, source_started);
    let metadata_timing = observer.map(|_| MetadataTiming::new());
    let footer_bytes = if let Some(timing) = &metadata_timing {
        read_footer_size(&mut MetadataReader::new(&mut file, timing), stamp.bytes)?
    } else {
        read_footer_size(&mut file, stamp.bytes)?
    };
    enforce_limit("Parquet footer bytes", footer_bytes, policy.footer_bytes)?;
    reads.check_retained_bytes(policy.subject_retained_bytes, footer_bytes)?;
    reads.check_live()?;
    let mut footer_subject = file
        .try_clone()
        .map_err(|error| format!("Could not clone opened Parquet subject: {error}"))?;
    footer_subject
        .seek(SeekFrom::Start(0))
        .map_err(|error| format!("Could not rewind selected file: {error}"))?;
    let decoded = load_local_open_metadata(
        footer_subject,
        ArrowReaderOptions::default(),
        metadata_timing.as_ref(),
    );
    reads.check_live()?;
    let initial_metadata =
        decoded.map_err(|error| format!("The selected file is not readable Parquet: {error}"))?;
    let mut retention = retain_bounded_offset_indexes(
        &file,
        Arc::clone(&initial_metadata),
        policy,
        metadata_timing.as_ref(),
    )?;
    // Optional index decoding may downgrade a format error, but cancellation,
    // deadline and source-read refusal must always terminate the whole Open.
    reads.check_live()?;
    if let Some(timing) = &metadata_timing {
        timing.report(observer);
    }
    open_timing::report(
        observer,
        ParquetOpenTimingStage::CaptureBegin,
        Duration::ZERO,
    );
    let capture_started = observer.map(|_| Instant::now());

    let mut subject = ParquetSubject {
        path,
        stamp,
        object_witness: Some(opened_witness),
        file: Some(opened),
        metadata: Arc::clone(&retention.metadata),
        structure: Arc::new(ParquetStructureArena::default()),
        footer_bytes,
        retained_bytes: 0,
        metadata_source_read_bytes: 0,
        offset_index_retained_bytes: 0,
        live_reads_invalid: Arc::new(AtomicBool::new(false)),
    };
    let (mut structure, _) = capture_structure_arena(&subject, &file, policy, &reads)?;
    let mut required_bytes =
        measure_subject_retained_bytes(footer_bytes, &subject.path, &structure)?;
    // Required closure is admitted on its own. Only a required arena that does
    // not fit may refuse the Open.
    reads.check_retained_bytes(policy.subject_retained_bytes, required_bytes)?;
    let mut retained_bytes = checked_total(required_bytes, retention.retained_bytes)?;
    if let Some(limit_description) =
        reads.retention_limit_description(policy.subject_retained_bytes, retained_bytes)
        && retention.retained_bytes > 0
    {
        // Optional Offset Index content may never displace required evidence,
        // so release it and recapture rather than refusing this Open.
        retention = OffsetIndexRetention::not_retained(
            Arc::clone(&initial_metadata),
            retention.declared_bytes,
            retention.source_bytes,
            format!(
                "Offset Index contents were not retained because the complete required structure needs {required_bytes} of {limit_description}."
            ),
        );
        subject.metadata = Arc::clone(&retention.metadata);
        let (recaptured, _) = capture_structure_arena(&subject, &file, policy, &reads)?;
        structure = recaptured;
        required_bytes = measure_subject_retained_bytes(footer_bytes, &subject.path, &structure)?;
        reads.check_retained_bytes(policy.subject_retained_bytes, required_bytes)?;
        retained_bytes = required_bytes;
    }
    subject.structure = Arc::new(structure);
    subject.retained_bytes = retained_bytes;
    subject.metadata_source_read_bytes = reads.delivered_bytes();
    subject.offset_index_retained_bytes = retention.retained_bytes;
    reads.check_live()?;
    ensure_open_witness_unchanged(&subject, file.file(), opened_witness)?;

    Ok((subject, footer_bytes, retention.warning, capture_started))
}

fn load_local_open_metadata(
    file: CaptureFile,
    options: ArrowReaderOptions,
    timing: Option<&MetadataTiming>,
) -> ParquetResult<Arc<ParquetMetaData>> {
    // This is exactly the loader called by try_new_with_options. Keep its
    // Arrow-schema checks and footer/index policies rather than substituting
    // decode_metadata, which would change read ranges and loading behavior.
    let loaded = if let Some(timing) = timing {
        ArrowReaderMetadata::load(&MetadataReader::new(file, timing), options)
    } else {
        ArrowReaderMetadata::load(&file, options)
    };
    loaded.map(|metadata| Arc::clone(metadata.metadata()))
}

fn checked_total(left: u64, right: u64) -> CommandResult<u64> {
    left.checked_add(right)
        .ok_or_else(|| "Parquet retained-resource accounting overflowed".to_string())
}

/// One subject's decision about optional Offset Index content.
struct OffsetIndexRetention {
    metadata: Arc<ParquetMetaData>,
    warning: Option<String>,
    /// Retained representation bytes; zero whenever the content was released.
    retained_bytes: u64,
    /// Bytes delivered by local optional reads, retained or not. Remote capture
    /// accounts all delivered ranges separately through CountingRandomAccess.
    source_bytes: u64,
    declared_bytes: u64,
}

impl OffsetIndexRetention {
    fn absent(metadata: Arc<ParquetMetaData>, warning: Option<String>) -> Self {
        Self {
            metadata,
            warning,
            retained_bytes: 0,
            source_bytes: 0,
            declared_bytes: 0,
        }
    }

    fn not_retained(
        metadata: Arc<ParquetMetaData>,
        declared_bytes: u64,
        source_bytes: u64,
        reason: String,
    ) -> Self {
        Self {
            metadata,
            warning: Some(reason),
            retained_bytes: 0,
            source_bytes,
            declared_bytes,
        }
    }
}

/// Decide this subject's optional Offset Index content against its own limit
/// and the Session-wide Offset Index allowance.
///
/// Exhausting either allowance is never an Open failure: the subject keeps a
/// terminal not-retained disposition naming the declared size and the axis
/// that bound it (ADR-0052).
fn retain_bounded_offset_indexes(
    capture_file: &CaptureFile,
    initial_metadata: Arc<ParquetMetaData>,
    policy: &ParquetOpenBudget,
    timing: Option<&MetadataTiming>,
) -> CommandResult<OffsetIndexRetention> {
    let declared_bytes = match declared_offset_index_bytes(&initial_metadata) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(OffsetIndexRetention::absent(initial_metadata, None)),
        Err(warning) => {
            return Ok(OffsetIndexRetention::absent(
                initial_metadata,
                Some(warning),
            ));
        }
    };
    if declared_bytes > policy.offset_index_bytes_per_subject {
        return Ok(OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            0,
            format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes, above this Open policy's {}-byte per-subject limit.",
                policy.offset_index_bytes_per_subject
            ),
        ));
    }
    let session_allowance = policy.offset_index_bytes_per_session;
    if declared_bytes > session_allowance {
        return Ok(OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            0,
            format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes and this Session's {session_allowance}-byte Offset Index pool has {session_allowance} bytes left."
            ),
        ));
    }

    let file = match capture_file.try_clone() {
        Ok(file) => file,
        Err(error) => {
            return Ok(OffsetIndexRetention::not_retained(
                initial_metadata,
                declared_bytes,
                0,
                format!(
                    "Offset Index contents could not be retained because the opened subject could not be cloned: {error}"
                ),
            ));
        }
    };
    let options = ArrowReaderOptions::new()
        .with_column_index_policy(PageIndexPolicy::Skip)
        .with_offset_index_policy(PageIndexPolicy::Optional);
    let before_read_bytes = capture_file.delivered_bytes();
    let decoded = load_local_open_metadata(file, options, timing);
    let source_bytes = capture_file
        .delivered_bytes()
        .checked_sub(before_read_bytes)
        .ok_or_else(|| "Parquet optional source-read accounting regressed".to_owned())?;
    Ok(match decoded {
        Ok(metadata) => OffsetIndexRetention {
            metadata,
            warning: None,
            retained_bytes: declared_bytes,
            source_bytes,
            declared_bytes,
        },
        Err(error) => OffsetIndexRetention::not_retained(
            initial_metadata,
            declared_bytes,
            source_bytes,
            format!(
                "Offset Index contents could not be retained; Page row ranges will use header evidence where possible: {error}"
            ),
        ),
    })
}

fn declared_offset_index_bytes(metadata: &ParquetMetaData) -> Result<Option<u64>, String> {
    let mut found = false;
    let mut total = 0_u64;
    for (row_group, group) in metadata.row_groups().iter().enumerate() {
        for (column, chunk) in group.columns().iter().enumerate() {
            if chunk.offset_index_offset().is_none() {
                continue;
            }
            found = true;
            let length = chunk.offset_index_length().ok_or_else(|| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares an offset without a length."
                )
            })?;
            let length = u64::try_from(length).map_err(|_| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares a negative length."
                )
            })?;
            total = total.checked_add(length).ok_or_else(|| {
                "Offset Index contents were not retained because their declared size overflowed."
                    .to_string()
            })?;
        }
    }
    Ok(found.then_some(total))
}

fn capture_structure_arena(
    subject: &ParquetSubject,
    capture_file: &CaptureFile,
    policy: &ParquetOpenBudget,
    reads: &CaptureReads,
) -> CommandResult<(ParquetStructureArena, u64)> {
    reads.check_live()?;
    let schema_fields = count_schema_fields(subject.metadata.file_metadata().schema());
    enforce_limit("Parquet schema fields", schema_fields, policy.schema_fields)?;

    let row_group_count = u64::try_from(subject.metadata.num_row_groups())
        .map_err(|_| "Parquet Row Group count does not fit the capture counter".to_string())?;
    enforce_limit("Parquet Row Groups", row_group_count, policy.row_groups)?;

    reads.begin_row_group_pass(row_group_count)?;

    let mut required =
        RequiredRetention::new(subject.footer_bytes, policy.subject_retained_bytes, reads)?;
    let mut column_chunk_count = 0_u64;
    let mut row_groups = Vec::new();
    let mut column_chunks = Vec::new();
    for (row_group_ordinal, row_group) in subject.metadata.row_groups().iter().enumerate() {
        reads.check_live()?;
        let summary = row_group_summary(row_group_ordinal, row_group);
        required.retain(&summary)?;
        row_groups.push(summary);
        column_chunk_count = column_chunk_count
            .checked_add(u64::try_from(row_group.num_columns()).map_err(|_| {
                "Parquet Column Chunk count does not fit the capture counter".to_string()
            })?)
            .ok_or_else(|| "Parquet Column Chunk count overflowed".to_string())?;
        enforce_limit(
            "Parquet Column Chunks",
            column_chunk_count,
            policy.column_chunks,
        )?;
        let chunks: CommandResult<Vec<_>> = row_group
            .columns()
            .iter()
            .enumerate()
            .map(|(ordinal, column)| {
                reads.check_live()?;
                let offset_index_loaded = column.offset_index_offset().is_some()
                    && subject
                        .metadata
                        .offset_index()
                        .and_then(|groups| groups.get(row_group_ordinal))
                        .and_then(|columns| columns.get(ordinal))
                        .is_some();
                let summary =
                    column_chunk_summary(row_group_ordinal, ordinal, column, offset_index_loaded);
                required.retain(&summary)?;
                Ok(summary)
            })
            .collect();
        column_chunks.push(chunks?);
    }

    let captured =
        inspection::capture_page_inventories(subject, capture_file, policy, &mut required)?;
    Ok((
        ParquetStructureArena {
            row_groups,
            column_chunks,
            page_inventories: captured.inventories,
        },
        captured.header_bytes,
    ))
}

async fn capture_structure_arena_from_random_access<Reader>(
    subject: &ParquetSubject,
    reader: &Reader,
    policy: &ParquetOpenBudget,
) -> CommandResult<ParquetStructureArena>
where
    Reader: ParquetRandomAccess + ?Sized,
{
    let schema_fields = count_schema_fields(subject.metadata.file_metadata().schema());
    enforce_limit("Parquet schema fields", schema_fields, policy.schema_fields)?;

    let row_group_count = u64::try_from(subject.metadata.num_row_groups())
        .map_err(|_| "Parquet Row Group count does not fit the capture counter".to_string())?;
    enforce_limit("Parquet Row Groups", row_group_count, policy.row_groups)?;

    let mut column_chunk_count = 0_u64;
    let mut row_groups = Vec::with_capacity(subject.metadata.num_row_groups());
    let mut column_chunks = Vec::with_capacity(subject.metadata.num_row_groups());
    for (row_group_ordinal, row_group) in subject.metadata.row_groups().iter().enumerate() {
        row_groups.push(row_group_summary(row_group_ordinal, row_group));
        column_chunk_count = column_chunk_count
            .checked_add(u64::try_from(row_group.num_columns()).map_err(|_| {
                "Parquet Column Chunk count does not fit the capture counter".to_string()
            })?)
            .ok_or_else(|| "Parquet Column Chunk count overflowed".to_string())?;
        enforce_limit(
            "Parquet Column Chunks",
            column_chunk_count,
            policy.column_chunks,
        )?;
        column_chunks.push(
            row_group
                .columns()
                .iter()
                .enumerate()
                .map(|(ordinal, column)| {
                    let offset_index_loaded = column.offset_index_offset().is_some()
                        && subject
                            .metadata
                            .offset_index()
                            .and_then(|groups| groups.get(row_group_ordinal))
                            .and_then(|columns| columns.get(ordinal))
                            .is_some();
                    column_chunk_summary(row_group_ordinal, ordinal, column, offset_index_loaded)
                })
                .collect(),
        );
    }

    let captured =
        inspection::capture_page_inventories_from_random_access(subject, reader, policy).await?;
    Ok(ParquetStructureArena {
        row_groups,
        column_chunks,
        page_inventories: captured.inventories,
    })
}

fn count_schema_fields(field: &ParquetType) -> u64 {
    if !field.is_group() {
        return 0;
    }
    field.get_fields().iter().fold(0_u64, |total, child| {
        total.saturating_add(1 + count_schema_fields(child.as_ref()))
    })
}

fn measure_subject_retained_bytes(
    footer_bytes: u64,
    path: &Path,
    arena: &ParquetStructureArena,
) -> CommandResult<u64> {
    let normalized_bytes = serialized_len(arena)?;
    footer_bytes
        .checked_add(normalized_bytes)
        .and_then(|bytes| {
            bytes.checked_add(u64::try_from(path.as_os_str().len()).unwrap_or(u64::MAX))
        })
        .and_then(|bytes| {
            bytes.checked_add(
                u64::try_from(
                    std::mem::size_of::<Option<FileWitness>>() + std::mem::size_of::<AtomicBool>(),
                )
                .unwrap_or(u64::MAX),
            )
        })
        .ok_or_else(|| "Parquet retained-resource measurement overflowed".to_string())
}

fn enforce_limit(label: &str, attempted: u64, limit: u64) -> CommandResult<()> {
    if attempted > limit {
        Err(format!(
            "Open budget exceeded for {label}: attempted {attempted}, limit {limit}"
        ))
    } else {
        Ok(())
    }
}

/// The capture read one object throughout: the opened file's `fstat` still
/// states the witness the Open began with. Where its path now leads does not
/// matter; the Session reads the object it opened.
fn ensure_open_witness_unchanged(
    subject: &ParquetSubject,
    capture_file: &File,
    expected: FileWitness,
) -> CommandResult<()> {
    let opened = file_witness(&capture_file.metadata().map_err(|error| {
        format!("The opened Parquet subject became inaccessible during capture: {error}")
    })?)?;
    if opened != expected || subject.stamp != expected.stamp {
        return Err(
            "The selected file changed while its complete structure was being captured; Open published no Session"
                .to_string(),
        );
    }
    Ok(())
}

fn witness_modified_duration(stamp: FileStamp) -> Duration {
    const NANOS_PER_SECOND: u128 = 1_000_000_000;
    let seconds = u64::try_from(stamp.modified_nanos / NANOS_PER_SECOND).unwrap_or(u64::MAX);
    let subsec = u32::try_from(stamp.modified_nanos % NANOS_PER_SECOND).unwrap_or_default();
    Duration::new(seconds, subsec)
}

fn build_overview(
    path: &Path,
    stamp: FileStamp,
    footer_bytes: u64,
    metadata: &ParquetMetaData,
    session_number: u64,
) -> ParquetOverview {
    let file_metadata = metadata.file_metadata();
    let mut codecs = BTreeSet::new();
    let mut compressed_bytes = 0_u64;
    let mut uncompressed_bytes = 0_u64;
    let mut has_column_index = false;
    let mut has_offset_index = false;
    let mut has_bloom_filter = false;
    let mut external_columns = 0_usize;

    for row_group in metadata.row_groups() {
        compressed_bytes =
            compressed_bytes.saturating_add(nonnegative(row_group.compressed_size()));
        uncompressed_bytes =
            uncompressed_bytes.saturating_add(nonnegative(row_group.total_byte_size()));
        for column in row_group.columns() {
            codecs.insert(format!("{:?}", column.compression_codec()));
            has_column_index |= column.column_index_offset().is_some();
            has_offset_index |= column.offset_index_offset().is_some();
            has_bloom_filter |= column.bloom_filter_offset().is_some();
            external_columns += usize::from(column.file_path().is_some());
        }
    }

    let mut warnings = Vec::new();
    if !has_bloom_filter {
        warnings.push("No Bloom filter locations are declared in the footer.".to_string());
    }
    if external_columns > 0 {
        warnings.push(format!(
            "{external_columns} column chunks reference external files; Prisena does not follow them."
        ));
    }

    let source_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    // Displayed provenance comes from the witness that qualified this capture,
    // never from a later stat that could observe different bytes (ADR-0050).
    let modified = UNIX_EPOCH + witness_modified_duration(stamp);
    let root = file_metadata.schema();
    let schema = root
        .get_fields()
        .iter()
        .enumerate()
        .map(|(ordinal, field)| {
            parquet_schema_field(field.as_ref(), &format!("{ordinal}"), field.name())
        })
        .collect();

    ParquetOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: path.display().to_string(),
        source_revision: source_revision(path, stamp),
        file_size: stamp.bytes,
        parquet_version: file_metadata.version().to_string(),
        created_by: file_metadata.created_by().unwrap_or("Unknown").to_string(),
        row_count: nonnegative(file_metadata.num_rows()),
        row_group_count: metadata.num_row_groups(),
        leaf_column_count: file_metadata.schema_descr().num_columns(),
        compressed_bytes,
        uncompressed_bytes,
        footer_bytes,
        modified_at: DateTime::<Utc>::from(modified).to_rfc3339_opts(SecondsFormat::Millis, true),
        codec_summary: codecs.into_iter().collect(),
        has_column_index,
        has_offset_index,
        has_bloom_filter,
        schema,
        warnings,
    }
}

fn parquet_schema_field(field: &ParquetType, id: &str, path: &str) -> SchemaField {
    let info = field.get_basic_info();
    let children = if field.is_group() {
        field
            .get_fields()
            .iter()
            .enumerate()
            .map(|(ordinal, child)| {
                let child_id = format!("{id}.{ordinal}");
                let child_path = format!("{path}.{}", child.name());
                parquet_schema_field(child.as_ref(), &child_id, &child_path)
            })
            .collect()
    } else {
        Vec::new()
    };
    let field_id = info.has_id().then(|| info.id());
    // A group has no physical type: its physical family is `Nested`, and so
    // is its logical family unless an annotation places it elsewhere.
    let physical = match field {
        ParquetType::PrimitiveType { physical_type, .. } => Some(*physical_type),
        ParquetType::GroupType { .. } => None,
    };

    SchemaField {
        id: path.to_string(),
        name: field.name().to_string(),
        logical_type: parquet_logical_type(field),
        logical_type_family: parquet_logical_family(
            info.logical_type_ref(),
            info.converted_type(),
            physical,
        ),
        physical_type: parquet_physical_type(field),
        physical_type_family: physical.map_or(DataTypeFamily::Nested, parquet_physical_family),
        repetition: repetition_name(if info.has_repetition() {
            info.repetition()
        } else {
            Repetition::REQUIRED
        }),
        field_id,
        children,
    }
}

/// A logical type in the notation of the Parquet schema printer
/// (`TIMESTAMP(MICROS,true)`, `INTEGER(16,true)`, `DECIMAL(12,2)`), never the
/// Rust debug spelling, which changes between Parquet releases.
pub fn logical_type_label(logical: &LogicalType) -> String {
    let unit = |unit: &TimeUnit| match unit {
        TimeUnit::MILLIS => "MILLIS",
        TimeUnit::MICROS => "MICROS",
        TimeUnit::NANOS => "NANOS",
    };
    match logical {
        LogicalType::Integer(IntType {
            bit_width,
            is_signed,
        }) => format!("INTEGER({bit_width},{is_signed})"),
        LogicalType::Decimal(DecimalType { scale, precision }) => {
            format!("DECIMAL({precision},{scale})")
        }
        LogicalType::Timestamp(timestamp) => format!(
            "TIMESTAMP({},{})",
            unit(&timestamp.unit),
            timestamp.is_adjusted_to_u_t_c
        ),
        LogicalType::Time(time) => {
            format!("TIME({},{})", unit(&time.unit), time.is_adjusted_to_u_t_c)
        }
        LogicalType::Date => "DATE".into(),
        LogicalType::Bson => "BSON".into(),
        LogicalType::Json => "JSON".into(),
        LogicalType::String => "STRING".into(),
        LogicalType::Uuid => "UUID".into(),
        LogicalType::Enum => "ENUM".into(),
        LogicalType::List => "LIST".into(),
        LogicalType::Map => "MAP".into(),
        LogicalType::Float16 => "FLOAT16".into(),
        LogicalType::Variant(VariantType {
            specification_version,
        }) => specification_version
            .map_or_else(|| "VARIANT".into(), |version| format!("VARIANT({version})")),
        LogicalType::Geometry(GeometryType { crs }) => crs
            .as_ref()
            .map_or_else(|| "GEOMETRY".into(), |crs| format!("GEOMETRY({crs})")),
        LogicalType::Geography(geography) => {
            let algorithm = geography.algorithm().unwrap_or_default();
            match &geography.crs {
                Some(crs) => format!("GEOGRAPHY({algorithm}, {crs})"),
                None => format!("GEOGRAPHY({algorithm})"),
            }
        }
        LogicalType::Unknown => "UNKNOWN".into(),
        LogicalType::_Unknown { field_id } => format!("UNKNOWN({field_id})"),
    }
}

fn parquet_logical_type(field: &ParquetType) -> String {
    let info = field.get_basic_info();
    if let Some(logical) = info.logical_type_ref() {
        return logical_type_label(logical);
    }
    if info.converted_type() != ConvertedType::NONE {
        return format!("{:?}", info.converted_type());
    }
    if field.is_group() {
        "Struct".to_string()
    } else {
        format!("{:?}", field.get_physical_type())
    }
}

fn parquet_physical_type(field: &ParquetType) -> String {
    match field {
        ParquetType::PrimitiveType {
            physical_type: PhysicalType::FIXED_LEN_BYTE_ARRAY,
            type_length,
            ..
        } => format!("FIXED_LEN_BYTE_ARRAY({type_length})"),
        ParquetType::PrimitiveType { physical_type, .. } => format!("{physical_type:?}"),
        ParquetType::GroupType { .. } => "GROUP".to_string(),
    }
}

/// The family behind [`parquet_physical_type`]: what the bytes of a leaf
/// column are before any annotation says what they mean.
pub(crate) fn parquet_physical_family(physical: PhysicalType) -> DataTypeFamily {
    match physical {
        PhysicalType::BOOLEAN => DataTypeFamily::Boolean,
        PhysicalType::INT32
        | PhysicalType::INT64
        | PhysicalType::INT96
        | PhysicalType::FLOAT
        | PhysicalType::DOUBLE => DataTypeFamily::Number,
        PhysicalType::BYTE_ARRAY | PhysicalType::FIXED_LEN_BYTE_ARRAY => DataTypeFamily::Binary,
    }
}

/// The family behind [`parquet_logical_type`], following the label's own
/// precedence — logical type, then converted type, then the physical type —
/// so a label and its family can never disagree. `physical` is `None` for a
/// group, which is `Nested` when nothing annotates it.
///
/// `Unknown`, `Variant`, `Geometry` and `Geography` annotate bytes the seven
/// families do not place, so they say `Other` instead of borrowing the
/// physical family and hiding that.
fn parquet_logical_family(
    logical: Option<&LogicalType>,
    converted: ConvertedType,
    physical: Option<PhysicalType>,
) -> DataTypeFamily {
    if let Some(logical) = logical {
        return match logical {
            LogicalType::String | LogicalType::Enum | LogicalType::Json | LogicalType::Uuid => {
                DataTypeFamily::Text
            }
            LogicalType::Map | LogicalType::List => DataTypeFamily::Nested,
            LogicalType::Decimal { .. } | LogicalType::Integer { .. } | LogicalType::Float16 => {
                DataTypeFamily::Number
            }
            LogicalType::Date | LogicalType::Time { .. } | LogicalType::Timestamp { .. } => {
                DataTypeFamily::Temporal
            }
            LogicalType::Bson => DataTypeFamily::Binary,
            _ => DataTypeFamily::Other,
        };
    }
    match converted {
        ConvertedType::UTF8 | ConvertedType::ENUM | ConvertedType::JSON => DataTypeFamily::Text,
        ConvertedType::MAP | ConvertedType::MAP_KEY_VALUE | ConvertedType::LIST => {
            DataTypeFamily::Nested
        }
        ConvertedType::DECIMAL
        | ConvertedType::UINT_8
        | ConvertedType::UINT_16
        | ConvertedType::UINT_32
        | ConvertedType::UINT_64
        | ConvertedType::INT_8
        | ConvertedType::INT_16
        | ConvertedType::INT_32
        | ConvertedType::INT_64 => DataTypeFamily::Number,
        ConvertedType::DATE
        | ConvertedType::TIME_MILLIS
        | ConvertedType::TIME_MICROS
        | ConvertedType::TIMESTAMP_MILLIS
        | ConvertedType::TIMESTAMP_MICROS
        | ConvertedType::INTERVAL => DataTypeFamily::Temporal,
        ConvertedType::BSON => DataTypeFamily::Binary,
        ConvertedType::NONE => physical.map_or(DataTypeFamily::Nested, parquet_physical_family),
    }
}

fn repetition_name(repetition: Repetition) -> String {
    format!("{repetition:?}")
}

fn row_group_summary(
    ordinal: usize,
    row_group: &datafusion::parquet::file::metadata::RowGroupMetaData,
) -> RowGroup {
    let columns = row_group.columns();
    let column_count = columns.len();
    let indexed = columns
        .iter()
        .filter(|column| {
            column.column_index_offset().is_some() && column.offset_index_offset().is_some()
        })
        .count();
    let bloom = columns
        .iter()
        .filter(|column| column.bloom_filter_offset().is_some())
        .count();
    let inferred_offset = columns
        .iter()
        .filter_map(|column| {
            column
                .dictionary_page_offset()
                .unwrap_or_else(|| column.data_page_offset())
                .try_into()
                .ok()
        })
        .min()
        .unwrap_or(0);
    let sorting = row_group.sorting_columns().map(|sorting| {
        sorting
            .iter()
            .map(|column| SortingKey {
                column: usize::try_from(column.column_idx)
                    .ok()
                    .and_then(|index| columns.get(index))
                    .map(|metadata| metadata.column_path().string())
                    .unwrap_or_else(|| format!("column#{}", column.column_idx)),
                descending: column.descending,
                nulls_first: column.nulls_first,
            })
            .collect::<Vec<_>>()
    });

    RowGroup {
        ordinal,
        rows: nonnegative(row_group.num_rows()),
        columns: column_count,
        compressed_bytes: nonnegative(row_group.compressed_size()),
        uncompressed_bytes: nonnegative(row_group.total_byte_size()),
        offset: row_group
            .file_offset()
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(inferred_offset),
        total_byte_size: nonnegative(row_group.total_byte_size()),
        index_coverage: coverage(indexed, column_count),
        bloom_coverage: coverage(bloom, column_count),
        sorting,
    }
}

fn column_chunk_summary(
    row_group: usize,
    ordinal: usize,
    column: &datafusion::parquet::file::metadata::ColumnChunkMetaData,
    offset_index_loaded: bool,
) -> ColumnChunk {
    let statistics = column.statistics();
    let (min, max) = statistics.map(stat_min_max).unwrap_or_default();
    let descriptor = column.column_descr();
    let logical_type = if let Some(logical) = descriptor.logical_type_ref() {
        logical_type_label(logical)
    } else if descriptor.converted_type() != ConvertedType::NONE {
        format!("{:?}", descriptor.converted_type())
    } else {
        format!("{:?}", descriptor.physical_type())
    };
    ColumnChunk {
        row_group,
        ordinal,
        path: column.column_path().string(),
        physical_type: format!("{:?}", column.column_type()),
        physical_type_family: parquet_physical_family(column.column_type()),
        logical_type,
        logical_type_family: parquet_logical_family(
            descriptor.logical_type_ref(),
            descriptor.converted_type(),
            Some(descriptor.physical_type()),
        ),
        codec: format!("{:?}", column.compression_codec()),
        encodings: column
            .encodings()
            .map(|value| format!("{value:?}"))
            .collect(),
        values: nonnegative(column.num_values()),
        null_count: statistics.and_then(Statistics::null_count_opt),
        compressed_bytes: nonnegative(column.compressed_size()),
        uncompressed_bytes: nonnegative(column.uncompressed_size()),
        data_offset: column.data_page_offset(),
        min,
        max,
        column_index: declared_availability(column.column_index_offset().is_some()),
        offset_index: index_availability(
            column.offset_index_offset().is_some(),
            offset_index_loaded,
        ),
        bloom_filter: declared_availability(column.bloom_filter_offset().is_some()),
    }
}

fn index_availability(present: bool, loaded: bool) -> &'static str {
    if loaded {
        "Loaded"
    } else {
        declared_availability(present)
    }
}

fn declared_availability(present: bool) -> &'static str {
    if present { "NotLoaded" } else { "NotPresent" }
}

fn stat_min_max(statistics: &Statistics) -> (String, String) {
    match statistics {
        Statistics::Boolean(values) => formatted_min_max(values),
        Statistics::Int32(values) => formatted_min_max(values),
        Statistics::Int64(values) => formatted_min_max(values),
        Statistics::Int96(values) => formatted_min_max(values),
        Statistics::Float(values) => formatted_min_max(values),
        Statistics::Double(values) => formatted_min_max(values),
        Statistics::ByteArray(values) => formatted_min_max(values),
        Statistics::FixedLenByteArray(values) => formatted_min_max(values),
    }
}

fn formatted_min_max<T: Debug>(values: &ValueStatistics<T>) -> (String, String) {
    let min = values
        .min_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    let max = values
        .max_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    (min, max)
}

fn read_footer_size(file: &mut (impl Read + Seek), file_bytes: u64) -> CommandResult<u64> {
    if file_bytes < 8 {
        return Err("The selected file is too short to contain a Parquet footer".to_string());
    }
    file.seek(SeekFrom::End(-8))
        .map_err(|error| format!("Could not seek to Parquet footer: {error}"))?;
    let mut tail = [0_u8; 8];
    file.read_exact(&mut tail)
        .map_err(|error| format!("Could not read Parquet footer: {error}"))?;
    let metadata_bytes = u32::from_le_bytes(tail[..4].try_into().expect("four-byte slice"));
    Ok(u64::from(metadata_bytes) + 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::array::Int32Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::parquet::arrow::ArrowWriter;
    use datafusion::parquet::basic::{Compression, Encoding};
    use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
    use prisena_model::document::BYTE_WINDOW_BYTES;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_SCRATCH_FILE: AtomicU64 = AtomicU64::new(1);

    #[derive(Default)]
    struct TestCaptureControl {
        requests: std::sync::Mutex<Vec<u64>>,
        completions: std::sync::Mutex<Vec<(u64, u64)>>,
        progress: std::sync::Mutex<Vec<(u64, Option<u64>)>>,
        retained_limit: Option<u64>,
        retained_limit_reads: AtomicU64,
        fail_at_read: Option<usize>,
        fail_after_read: bool,
        cancel_at_header_read: Option<u64>,
        header_reads: AtomicU64,
        canceled: AtomicBool,
    }

    impl ParquetCaptureControl for TestCaptureControl {
        fn check_live(&self) -> CommandResult<()> {
            if self.canceled.load(Ordering::Acquire) {
                Err("test capture canceled".to_owned())
            } else {
                Ok(())
            }
        }

        fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> CommandResult<()> {
            self.check_live()?;
            self.progress
                .lock()
                .unwrap()
                .push((completed_units, total_units));
            Ok(())
        }

        fn before_metadata_read(&self, bytes: u64) -> CommandResult<()> {
            self.check_live()?;
            let mut requests = self.requests.lock().expect("capture requests");
            requests.push(bytes);
            if self.fail_at_read == Some(requests.len()) {
                return Err("test metadata read allowance exhausted".to_owned());
            }
            // Progress starts only after footer/index reads. Every subsequent
            // source read belongs to Page scanning, including the bounded
            // prefix and a long header's unbuffered continuation.
            if !self.progress.lock().unwrap().is_empty() {
                let count = self.header_reads.fetch_add(1, Ordering::AcqRel) + 1;
                if self.cancel_at_header_read == Some(count) {
                    self.canceled.store(true, Ordering::Release);
                }
            }
            Ok(())
        }

        fn after_metadata_read(&self, requested: u64, delivered: u64) -> CommandResult<()> {
            self.completions
                .lock()
                .unwrap()
                .push((requested, delivered));
            if self.fail_after_read {
                Err("test metadata completion refused".to_owned())
            } else {
                Ok(())
            }
        }

        fn retained_byte_limit(&self) -> Option<u64> {
            self.retained_limit_reads.fetch_add(1, Ordering::Relaxed);
            self.retained_limit
        }
    }

    #[test]
    fn local_capture_control_accounts_reads_and_leaves_structure_independent() {
        let control = Arc::new(TestCaptureControl::default());
        let policy = ParquetOpenBudget::default();
        let (subject, _) = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            80,
            &policy,
            control.clone(),
        )
        .expect("controlled local fixture should capture");
        let charged = control.requests.lock().unwrap().iter().sum::<u64>();
        assert_eq!(subject.metadata_source_read_bytes(), charged);
        assert!(control.header_reads.load(Ordering::Acquire) > 0);
        let request_count = control.requests.lock().unwrap().len();
        let group_count = subject.structure_counts().row_groups as u64;
        let progress = control.progress.lock().unwrap().clone();
        assert_eq!(progress.first(), Some(&(0, Some(group_count))));
        assert_eq!(progress.last(), Some(&(group_count, Some(group_count))));
        assert!(progress.iter().any(|(completed, _)| *completed > 0));
        assert_eq!(progress.len(), group_count as usize + 1);
        assert!(progress.windows(2).all(|pair| pair[0].0 < pair[1].0));

        control.canceled.store(true, Ordering::Release);
        assert!(!get_row_groups(&subject, 0, 1).unwrap().items.is_empty());
        assert!(get_parquet_pages(&subject, 0, 0, 0, 1).is_ok());
        assert_eq!(control.requests.lock().unwrap().len(), request_count);
    }

    #[test]
    fn local_capture_control_refuses_a_read_before_file_io() {
        let control = Arc::new(TestCaptureControl {
            fail_at_read: Some(1),
            ..Default::default()
        });
        let file = File::open(parquet_fixture()).unwrap();
        let length = file.metadata().unwrap().len();
        let reads = CaptureReads::new(control.clone());
        let mut reader = CaptureFile::new(file, length, Arc::clone(&reads));
        let error = reader
            .read(&mut [0_u8; 8])
            .expect_err("read must be refused");
        assert!(error.to_string().contains("allowance exhausted"));
        assert_eq!(reads.delivered_bytes(), 0);
        assert_eq!(reader.stream_position().unwrap(), 0);
        assert!(control.completions.lock().unwrap().is_empty());
    }

    #[test]
    fn local_capture_control_completes_short_reads_with_delivered_bytes() {
        let control = Arc::new(TestCaptureControl::default());
        let file = File::open(parquet_fixture()).unwrap();
        let length = file.metadata().unwrap().len();
        let reads = CaptureReads::new(control.clone());
        let mut reader = CaptureFile::new(file, length, Arc::clone(&reads));
        reader.seek(SeekFrom::End(-3)).unwrap();
        assert_eq!(reader.read(&mut [0_u8; 8]).unwrap(), 3);
        assert_eq!(reads.delivered_bytes(), 3);
        assert_eq!(control.requests.lock().unwrap().as_slice(), &[8]);
        assert_eq!(control.completions.lock().unwrap().as_slice(), &[(8, 3)]);
    }

    #[test]
    fn local_capture_control_completes_failed_reads_with_zero_delivered_bytes() {
        let path = unique_scratch_path("failed-capture-read");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let control = Arc::new(TestCaptureControl::default());
        let reads = CaptureReads::new(control.clone());
        let mut reader = CaptureFile::new(file, 0, Arc::clone(&reads));
        let result = reader.read(&mut [0_u8; 8]);
        drop(reader);
        std::fs::remove_file(path).unwrap();
        assert!(result.is_err(), "a write-only descriptor cannot read bytes");
        assert_eq!(reads.delivered_bytes(), 0);
        assert_eq!(control.completions.lock().unwrap().as_slice(), &[(8, 0)]);
    }

    #[test]
    fn local_capture_control_latches_completion_failure_after_counting_delivery() {
        let control = Arc::new(TestCaptureControl {
            fail_after_read: true,
            ..Default::default()
        });
        let file = File::open(parquet_fixture()).unwrap();
        let length = file.metadata().unwrap().len();
        let reads = CaptureReads::new(control.clone());
        let mut reader = CaptureFile::new(file, length, Arc::clone(&reads));
        for _ in 0..2 {
            let error = reader.read(&mut [0_u8; 8]).unwrap_err();
            assert!(error.to_string().contains("completion refused"));
        }
        assert_eq!(reads.delivered_bytes(), 8);
        assert_eq!(reader.stream_position().unwrap(), 8);
        assert_eq!(control.requests.lock().unwrap().len(), 1);
        assert_eq!(control.completions.lock().unwrap().as_slice(), &[(8, 8)]);
    }

    #[test]
    fn local_capture_control_failure_during_optional_indexes_terminates_open() {
        let control = Arc::new(TestCaptureControl {
            // The first three reads are the explicit footer-size check and
            // dependency footer trailer/body. The next read starts the optional
            // Offset Index reader, whose ordinary decode errors may downgrade.
            fail_at_read: Some(4),
            ..Default::default()
        });
        let policy = ParquetOpenBudget::default();
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            81,
            &policy,
            control.clone(),
        )
        .err()
        .expect("shared read refusal must not become an optional warning");
        assert!(
            error.contains("test metadata read allowance exhausted"),
            "{error}"
        );
        assert_eq!(control.requests.lock().unwrap().len(), 4);
    }

    #[test]
    fn local_capture_control_cancels_inside_page_header_scanning() {
        let control = Arc::new(TestCaptureControl {
            cancel_at_header_read: Some(3),
            ..Default::default()
        });
        let policy = ParquetOpenBudget::default();
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            82,
            &policy,
            control.clone(),
        )
        .err()
        .expect("cancellation must stop the in-progress header scan");
        assert!(error.contains("test capture canceled"), "{error}");
        assert_eq!(control.header_reads.load(Ordering::Acquire), 3);
    }

    #[test]
    fn local_capture_checks_required_retention_before_scanning_pages() {
        let mut file = File::open(parquet_fixture()).unwrap();
        let length = file.metadata().unwrap().len();
        let footer_bytes = read_footer_size(&mut file, length).unwrap();
        let policy = ParquetOpenBudget {
            subject_retained_bytes: footer_bytes + 1,
            ..ParquetOpenBudget::default()
        };
        let control = Arc::new(TestCaptureControl::default());
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            83,
            &policy,
            control.clone(),
        )
        .err()
        .expect("the first retained record exceeds the required allowance");
        assert!(error.contains("Parquet subject retained bytes"), "{error}");
        assert_eq!(control.header_reads.load(Ordering::Acquire), 0);
    }

    #[test]
    fn local_capture_process_hint_is_frozen_once_and_zero_stops_before_reads() {
        let control = Arc::new(TestCaptureControl {
            retained_limit: Some(0),
            ..Default::default()
        });
        let policy = ParquetOpenBudget::default();
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            84,
            &policy,
            control.clone(),
        )
        .err()
        .expect("no process headroom must stop local capture");
        assert!(error.contains("process retained bytes"), "{error}");
        assert!(error.contains("attempt start"), "{error}");
        assert!(control.requests.lock().unwrap().is_empty());
        assert_eq!(control.retained_limit_reads.load(Ordering::Acquire), 1);
    }

    #[test]
    fn local_capture_process_hint_refuses_the_footer_before_decoding_it() {
        let mut file = File::open(parquet_fixture()).unwrap();
        let length = file.metadata().unwrap().len();
        let footer_bytes = read_footer_size(&mut file, length).unwrap();
        let control = Arc::new(TestCaptureControl {
            retained_limit: Some(footer_bytes - 1),
            ..Default::default()
        });
        let policy = ParquetOpenBudget::default();
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            85,
            &policy,
            control.clone(),
        )
        .err()
        .expect("known oversized footer must not enter the dependency decoder");
        assert!(error.contains("process retained bytes"), "{error}");
        assert_eq!(control.requests.lock().unwrap().as_slice(), &[8]);
    }

    #[test]
    fn local_capture_process_hint_drops_optional_indexes_and_preserves_monotone_progress() {
        let (scratch, baseline) = large_dictionary_fixture(4_096);
        assert!(baseline.offset_index_retained_bytes() > 0);
        let limit = baseline.retained_bytes() - 1;
        let control = Arc::new(TestCaptureControl {
            retained_limit: Some(limit),
            ..Default::default()
        });
        let policy = ParquetOpenBudget::default();
        let (subject, overview) = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&scratch.0).unwrap(),
            86,
            &policy,
            control.clone(),
        )
        .expect("required structure must survive optional index release");
        assert_eq!(subject.offset_index_retained_bytes(), 0);
        assert!(subject.retained_bytes() <= limit);
        assert_eq!(subject.structure_counts(), baseline.structure_counts());
        assert!(
            overview
                .warnings
                .iter()
                .any(|warning| warning.contains("process retained bytes at attempt start"))
        );
        let groups = subject.structure_counts().row_groups as u64;
        let progress = control.progress.lock().unwrap();
        assert_eq!(progress.first(), Some(&(0, Some(groups))));
        assert!(progress.contains(&(groups, Some(groups * 2))));
        assert_eq!(progress.last(), Some(&(groups * 2, Some(groups * 2))));
        assert!(progress.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        assert_eq!(control.retained_limit_reads.load(Ordering::Acquire), 1);
    }

    #[test]
    fn local_capture_process_hint_also_checks_the_final_complete_measure() {
        let policy = ParquetOpenBudget {
            offset_index_bytes_per_subject: 1,
            offset_index_bytes_per_session: 1,
            ..ParquetOpenBudget::default()
        };
        let (baseline, _) =
            inspect_parquet_file_with_policy(&parquet_fixture(), 87, &policy).unwrap();
        let control = Arc::new(TestCaptureControl {
            retained_limit: Some(baseline.retained_bytes() - 1),
            ..Default::default()
        });
        let error = inspect_parquet_file_with_control(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            88,
            &policy,
            control.clone(),
        )
        .err()
        .expect("container/path/warning bytes must also fit the process hint");
        assert!(error.contains("process retained bytes"), "{error}");
        let groups = baseline.structure_counts().row_groups as u64;
        assert_eq!(
            control.progress.lock().unwrap().last(),
            Some(&(groups, Some(groups)))
        );
    }

    fn unique_scratch_path(stem: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "prisena-parquet-{stem}-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    struct ScratchParquet(PathBuf);

    impl Drop for ScratchParquet {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn large_dictionary_fixture(data_page_size_limit: usize) -> (ScratchParquet, ParquetSubject) {
        const VALUE_COUNT: usize = 160_000;
        let scratch = ScratchParquet(unique_scratch_path("large-dictionary"));
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )]));
        let values = Int32Array::from_iter_values(0..i32::try_from(VALUE_COUNT).unwrap());
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)])
            .expect("large dictionary fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_encoding(Encoding::PLAIN)
            .set_dictionary_enabled(true)
            .set_dictionary_page_size_limit(420_000)
            .set_data_page_size_limit(data_page_size_limit)
            .set_data_page_row_count_limit(VALUE_COUNT)
            .set_write_batch_size(1_024)
            .set_max_row_group_row_count(Some(VALUE_COUNT))
            .build();
        let file = File::create(&scratch.0).expect("large dictionary fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("large dictionary fixture writer should open");
        writer
            .write(&batch)
            .expect("large dictionary fixture batch should write");
        writer
            .close()
            .expect("large dictionary fixture should close");
        let (subject, _) = inspect_parquet_file(&scratch.0, 32)
            .expect("large dictionary fixture should open through the evidence interface");
        (scratch, subject)
    }

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    fn opened(session_number: u64) -> (ParquetSubject, ParquetOverview) {
        inspect_parquet_file(&parquet_fixture(), session_number).expect("fixture should open")
    }

    #[test]
    fn open_timing_preserves_local_reads_progress_and_evidence_when_sink_panics() {
        let run = |observer: Option<&ParquetOpenTimingObserver>| {
            let control = Arc::new(TestCaptureControl::default());
            let (subject, overview) = inspect_parquet_file_with_control_and_timing(
                OpenedParquetFile::open(&parquet_fixture()).unwrap(),
                71,
                &ParquetOpenBudget::default(),
                control.clone(),
                observer,
            )
            .expect("diagnostics do not change a successful Open");
            (subject, overview, control)
        };
        let (plain, plain_overview, plain_control) = run(None);
        let stages = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = stages.clone();
        let observe = move |stage, _| observed.lock().unwrap().push(stage);
        let broken = |_, _| panic!("diagnostic sink failed");
        for observer in [&observe as &ParquetOpenTimingObserver, &broken] {
            let (timed, mut overview, control) = run(Some(observer));
            // Every Open creates a fresh identity; compare its evidence.
            overview.session_id.clone_from(&plain_overview.session_id);
            assert_eq!(
                serde_json::to_value(&overview).unwrap(),
                serde_json::to_value(&plain_overview).unwrap()
            );
            assert_eq!(
                serde_json::to_value(timed.structure.as_ref()).unwrap(),
                serde_json::to_value(plain.structure.as_ref()).unwrap()
            );
            assert_eq!(
                timed.metadata_source_read_bytes(),
                plain.metadata_source_read_bytes()
            );
            assert_eq!(
                *control.requests.lock().unwrap(),
                *plain_control.requests.lock().unwrap()
            );
            assert_eq!(
                *control.completions.lock().unwrap(),
                *plain_control.completions.lock().unwrap()
            );
            assert_eq!(
                *control.progress.lock().unwrap(),
                *plain_control.progress.lock().unwrap()
            );
        }
        assert_eq!(
            *stages.lock().unwrap(),
            [
                ParquetOpenTimingStage::Source,
                ParquetOpenTimingStage::Read,
                ParquetOpenTimingStage::Decode,
                ParquetOpenTimingStage::CaptureBegin,
                ParquetOpenTimingStage::Capture
            ]
        );
    }

    #[test]
    fn open_timing_keeps_only_completed_metadata_scopes_after_capture_cancellation() {
        let stages = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = stages.clone();
        let observe = move |stage, _| observed.lock().unwrap().push(stage);
        let control = Arc::new(TestCaptureControl {
            cancel_at_header_read: Some(1),
            ..TestCaptureControl::default()
        });
        let result = inspect_parquet_file_with_control_and_timing(
            OpenedParquetFile::open(&parquet_fixture()).unwrap(),
            71,
            &ParquetOpenBudget::default(),
            control,
            Some(&observe),
        );
        assert!(result.is_err());
        assert_eq!(
            *stages.lock().unwrap(),
            [
                ParquetOpenTimingStage::Source,
                ParquetOpenTimingStage::Read,
                ParquetOpenTimingStage::Decode,
                ParquetOpenTimingStage::CaptureBegin
            ]
        );
    }

    #[test]
    fn open_timing_preserves_remote_ranges_and_evidence_when_sink_panics() {
        struct MemoryReader {
            bytes: Bytes,
            ranges: std::sync::Mutex<Vec<std::ops::Range<u64>>>,
        }
        impl ParquetRandomAccess for MemoryReader {
            fn len(&self) -> u64 {
                self.bytes.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    self.ranges.lock().unwrap().push(range.clone());
                    let start = usize::try_from(range.start).unwrap();
                    let end = usize::try_from(range.end).unwrap();
                    self.bytes
                        .get(start..end)
                        .map(Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }
        let bytes = Bytes::from(std::fs::read(parquet_fixture()).unwrap());
        let run = |observer: Option<&ParquetOpenTimingObserver>| {
            let reader = MemoryReader {
                bytes: bytes.clone(),
                ranges: Default::default(),
            };
            let (subject, overview) =
                futures::executor::block_on(inspect_parquet_file_from_random_access_with_timing(
                    &reader,
                    RemoteParquetOverviewProvenance {
                        source_name: "fixture.parquet".to_owned(),
                        source_path: "s3://warehouse/fixture.parquet".to_owned(),
                        source_revision: "remote-revision.fixture".to_owned(),
                        modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
                    },
                    71,
                    &ParquetOpenBudget::default(),
                    observer,
                ))
                .expect("diagnostics do not change a successful remote Open");
            (subject, overview, reader.ranges.into_inner().unwrap())
        };
        let (plain, plain_overview, plain_ranges) = run(None);
        let stages = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = stages.clone();
        let observe = move |stage, _| observed.lock().unwrap().push(stage);
        let broken = |_, _| panic!("diagnostic sink failed");
        for observer in [&observe as &ParquetOpenTimingObserver, &broken] {
            let (timed, mut overview, ranges) = run(Some(observer));
            overview.session_id.clone_from(&plain_overview.session_id);
            assert_eq!(ranges, plain_ranges);
            assert_eq!(
                timed.metadata_source_read_bytes(),
                plain.metadata_source_read_bytes()
            );
            assert_eq!(
                serde_json::to_value(&overview).unwrap(),
                serde_json::to_value(&plain_overview).unwrap()
            );
            assert_eq!(
                serde_json::to_value(timed.structure.as_ref()).unwrap(),
                serde_json::to_value(plain.structure.as_ref()).unwrap()
            );
        }
        assert_eq!(
            *stages.lock().unwrap(),
            [
                ParquetOpenTimingStage::Read,
                ParquetOpenTimingStage::Decode,
                ParquetOpenTimingStage::CaptureBegin,
                ParquetOpenTimingStage::Capture
            ]
        );
    }

    /// The physical family follows the bytes: every width of integer and
    /// float is a number, and both byte-array shapes are binary. The table
    /// covers the whole enum so a new physical type reaches this test.
    #[test]
    fn every_physical_type_has_the_family_of_its_bytes() {
        let cases = [
            (PhysicalType::BOOLEAN, DataTypeFamily::Boolean),
            (PhysicalType::INT32, DataTypeFamily::Number),
            (PhysicalType::INT64, DataTypeFamily::Number),
            (PhysicalType::INT96, DataTypeFamily::Number),
            (PhysicalType::FLOAT, DataTypeFamily::Number),
            (PhysicalType::DOUBLE, DataTypeFamily::Number),
            (PhysicalType::BYTE_ARRAY, DataTypeFamily::Binary),
            (PhysicalType::FIXED_LEN_BYTE_ARRAY, DataTypeFamily::Binary),
        ];
        assert_eq!(cases.len(), PhysicalType::VARIANTS.len());
        for (physical, family) in cases {
            assert_eq!(parquet_physical_family(physical), family, "{physical:?}");
        }
    }

    /// A logical type reads as the schema printer writes it, whatever the
    /// Parquet release's debug spelling is.
    #[test]
    fn a_logical_type_label_uses_the_schema_printer_notation() {
        use datafusion::parquet::basic::{GeographyType, TimestampType};

        let timestamp = LogicalType::Timestamp(TimestampType {
            is_adjusted_to_u_t_c: true,
            unit: TimeUnit::MICROS,
        });
        let labels = [
            (timestamp, "TIMESTAMP(MICROS,true)"),
            (
                LogicalType::Time(TimestampType {
                    is_adjusted_to_u_t_c: false,
                    unit: TimeUnit::MILLIS,
                }),
                "TIME(MILLIS,false)",
            ),
            (
                LogicalType::Integer(IntType {
                    bit_width: 16,
                    is_signed: true,
                }),
                "INTEGER(16,true)",
            ),
            (
                LogicalType::Decimal(DecimalType {
                    scale: 2,
                    precision: 12,
                }),
                "DECIMAL(12,2)",
            ),
            (LogicalType::String, "STRING"),
            (LogicalType::Date, "DATE"),
            (
                LogicalType::Variant(VariantType {
                    specification_version: Some(1),
                }),
                "VARIANT(1)",
            ),
            (
                LogicalType::Geometry(GeometryType { crs: None }),
                "GEOMETRY",
            ),
            (
                LogicalType::Geography(GeographyType {
                    crs: Some("OGC:CRS84".into()),
                    algorithm: None,
                }),
                "GEOGRAPHY(SPHERICAL, OGC:CRS84)",
            ),
        ];
        for (logical, label) in labels {
            assert_eq!(logical_type_label(&logical), label);
        }
    }

    /// A logical type names the family the annotation means, whatever bytes
    /// it sits on, and it wins over any converted type beside it.
    #[test]
    fn a_logical_type_names_the_family_over_its_bytes_and_converted_type() {
        use datafusion::parquet::basic::TimeUnit;

        let family = |logical: LogicalType| {
            parquet_logical_family(
                Some(&logical),
                ConvertedType::UTF8,
                Some(PhysicalType::FIXED_LEN_BYTE_ARRAY),
            )
        };
        assert_eq!(family(LogicalType::String), DataTypeFamily::Text);
        assert_eq!(family(LogicalType::Enum), DataTypeFamily::Text);
        assert_eq!(family(LogicalType::Json), DataTypeFamily::Text);
        assert_eq!(family(LogicalType::Uuid), DataTypeFamily::Text);
        assert_eq!(family(LogicalType::Map), DataTypeFamily::Nested);
        assert_eq!(family(LogicalType::List), DataTypeFamily::Nested);
        assert_eq!(family(LogicalType::decimal(2, 18)), DataTypeFamily::Number);
        assert_eq!(
            family(LogicalType::integer(32, false)),
            DataTypeFamily::Number
        );
        assert_eq!(family(LogicalType::Float16), DataTypeFamily::Number);
        assert_eq!(family(LogicalType::Date), DataTypeFamily::Temporal);
        assert_eq!(
            family(LogicalType::time(true, TimeUnit::MILLIS)),
            DataTypeFamily::Temporal
        );
        assert_eq!(
            family(LogicalType::timestamp(false, TimeUnit::MICROS)),
            DataTypeFamily::Temporal
        );
        assert_eq!(family(LogicalType::Bson), DataTypeFamily::Binary);
        assert_eq!(family(LogicalType::Unknown), DataTypeFamily::Other);
        assert_eq!(family(LogicalType::variant(None)), DataTypeFamily::Other);
        assert_eq!(family(LogicalType::geometry(None)), DataTypeFamily::Other);
    }

    /// Without a logical type the converted type speaks, family by family.
    #[test]
    fn a_converted_type_names_the_family_when_no_logical_type_does() {
        let family = |converted| parquet_logical_family(None, converted, Some(PhysicalType::INT32));
        for converted in [
            ConvertedType::UTF8,
            ConvertedType::ENUM,
            ConvertedType::JSON,
        ] {
            assert_eq!(family(converted), DataTypeFamily::Text, "{converted:?}");
        }
        for converted in [
            ConvertedType::MAP,
            ConvertedType::MAP_KEY_VALUE,
            ConvertedType::LIST,
        ] {
            assert_eq!(family(converted), DataTypeFamily::Nested, "{converted:?}");
        }
        for converted in [
            ConvertedType::DECIMAL,
            ConvertedType::UINT_8,
            ConvertedType::UINT_16,
            ConvertedType::UINT_32,
            ConvertedType::UINT_64,
            ConvertedType::INT_8,
            ConvertedType::INT_16,
            ConvertedType::INT_32,
            ConvertedType::INT_64,
        ] {
            assert_eq!(family(converted), DataTypeFamily::Number, "{converted:?}");
        }
        for converted in [
            ConvertedType::DATE,
            ConvertedType::TIME_MILLIS,
            ConvertedType::TIME_MICROS,
            ConvertedType::TIMESTAMP_MILLIS,
            ConvertedType::TIMESTAMP_MICROS,
            ConvertedType::INTERVAL,
        ] {
            assert_eq!(family(converted), DataTypeFamily::Temporal, "{converted:?}");
        }
        assert_eq!(family(ConvertedType::BSON), DataTypeFamily::Binary);
    }

    /// With neither annotation the family is the physical family, which is
    /// exactly what the label falls back to; a bare group is a struct.
    #[test]
    fn an_unannotated_type_takes_the_family_of_its_bytes_or_nested_for_a_group() {
        let bare = |physical| parquet_logical_family(None, ConvertedType::NONE, physical);
        assert_eq!(bare(Some(PhysicalType::DOUBLE)), DataTypeFamily::Number);
        assert_eq!(bare(Some(PhysicalType::BOOLEAN)), DataTypeFamily::Boolean);
        assert_eq!(bare(Some(PhysicalType::BYTE_ARRAY)), DataTypeFamily::Binary);
        assert_eq!(bare(None), DataTypeFamily::Nested);
    }

    /// The schema and the Column Chunks carry each family beside the label it
    /// was derived with: a decimal on fixed bytes says `number` beside a
    /// `binary` physical family, and a bare boolean says `boolean` twice.
    #[test]
    fn the_schema_and_column_chunks_report_a_family_beside_every_label() {
        use datafusion::arrow::array::{
            BinaryArray, BooleanArray, Date32Array, Decimal128Array, ListArray, StringArray,
            TimestampMicrosecondArray,
        };
        use datafusion::arrow::datatypes::{Int64Type, TimeUnit as ArrowTimeUnit};

        let scratch = ScratchParquet(unique_scratch_path("families"));
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new("name", DataType::Utf8, true),
            Field::new(
                "seen_at",
                DataType::Timestamp(ArrowTimeUnit::Microsecond, None),
                true,
            ),
            Field::new("active", DataType::Boolean, true),
            Field::new("blob", DataType::Binary, true),
            Field::new(
                "tags",
                DataType::List(Arc::new(Field::new("item", DataType::Int64, true))),
                true,
            ),
            // Precision above 18 is what puts a decimal on fixed-length bytes.
            Field::new("amount", DataType::Decimal128(28, 4), true),
            Field::new("day", DataType::Date32, true),
        ]));
        let tags = ListArray::from_iter_primitive::<Int64Type, _, _>(vec![
            Some(vec![Some(1), Some(2)]),
            None,
        ]);
        let amount = Decimal128Array::from(vec![Some(1_000_000), None])
            .with_precision_and_scale(28, 4)
            .expect("decimal precision and scale should be valid");
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int32Array::from(vec![1, 2])),
                Arc::new(StringArray::from(vec![Some("a"), None])),
                Arc::new(TimestampMicrosecondArray::from(vec![Some(1), None])),
                Arc::new(BooleanArray::from(vec![Some(true), None])),
                Arc::new(BinaryArray::from(vec![Some(b"x".as_slice()), None])),
                Arc::new(tags),
                Arc::new(amount),
                Arc::new(Date32Array::from(vec![Some(1), None])),
            ],
        )
        .expect("family fixture batch should be valid");
        let file = File::create(&scratch.0).expect("family fixture should be created");
        let mut writer =
            ArrowWriter::try_new(file, schema, None).expect("family fixture writer should open");
        writer
            .write(&batch)
            .expect("family fixture batch should write");
        writer.close().expect("family fixture should close");
        let (subject, overview) =
            inspect_parquet_file(&scratch.0, 41).expect("family fixture should open");

        let field = |name: &str| {
            overview
                .schema
                .iter()
                .find(|field| field.name == name)
                .expect(name)
        };
        let assert_families =
            |field: &SchemaField, logical: DataTypeFamily, physical: DataTypeFamily| {
                assert_eq!(
                    (field.logical_type_family, field.physical_type_family),
                    (logical, physical),
                    "{} is {} on {}",
                    field.name,
                    field.logical_type,
                    field.physical_type
                );
            };
        assert_families(field("id"), DataTypeFamily::Number, DataTypeFamily::Number);
        assert_families(field("name"), DataTypeFamily::Text, DataTypeFamily::Binary);
        assert_families(
            field("seen_at"),
            DataTypeFamily::Temporal,
            DataTypeFamily::Number,
        );
        assert_families(
            field("active"),
            DataTypeFamily::Boolean,
            DataTypeFamily::Boolean,
        );
        assert_families(
            field("blob"),
            DataTypeFamily::Binary,
            DataTypeFamily::Binary,
        );
        assert_families(
            field("amount"),
            DataTypeFamily::Number,
            DataTypeFamily::Binary,
        );
        assert_families(
            field("day"),
            DataTypeFamily::Temporal,
            DataTypeFamily::Number,
        );
        let tags = field("tags");
        assert_families(tags, DataTypeFamily::Nested, DataTypeFamily::Nested);
        let repeated = &tags.children[0];
        assert_families(repeated, DataTypeFamily::Nested, DataTypeFamily::Nested);
        assert_families(
            &repeated.children[0],
            DataTypeFamily::Number,
            DataTypeFamily::Number,
        );

        let chunks = get_column_chunks(&subject, 0, 0, 0).expect("Column Chunks should load");
        let chunk = |path: &str| {
            chunks
                .items
                .iter()
                .find(|chunk| chunk.path == path)
                .expect(path)
        };
        let families =
            |chunk: &ColumnChunk| (chunk.logical_type_family, chunk.physical_type_family);
        assert_eq!(
            families(chunk("amount")),
            (DataTypeFamily::Number, DataTypeFamily::Binary)
        );
        assert_eq!(
            families(chunk("seen_at")),
            (DataTypeFamily::Temporal, DataTypeFamily::Number)
        );
        assert_eq!(
            families(chunk("active")),
            (DataTypeFamily::Boolean, DataTypeFamily::Boolean)
        );
        assert_eq!(
            families(chunk("tags.list.item")),
            (DataTypeFamily::Number, DataTypeFamily::Number)
        );

        let json = serde_json::to_value(field("amount")).expect("schema field should serialize");
        assert_eq!(json["logicalTypeFamily"], "number");
        assert_eq!(json["physicalTypeFamily"], "binary");
        let json = serde_json::to_value(chunk("name")).expect("column chunk should serialize");
        assert_eq!(json["logicalTypeFamily"], "text");
        assert_eq!(json["physicalTypeFamily"], "binary");
    }

    #[test]
    fn an_exhausted_offset_index_pool_never_refuses_the_open() {
        let policy = ParquetOpenBudget::default();
        let (retained, _) = inspect_parquet_file_with_policy(&parquet_fixture(), 40, &policy)
            .expect("the fixture should open under the default policy");
        assert!(
            retained.offset_index_retained_bytes() > 0,
            "the fixture declares Offset Index content the default policy retains"
        );

        // A Session Offset Index pool with nothing left releases only the
        // optional content: the subject must still open completely.
        let mut exhausted_policy = policy.clone();
        exhausted_policy.offset_index_bytes_per_session = 0;
        let (exhausted, overview) =
            inspect_parquet_file_with_policy(&parquet_fixture(), 40, &exhausted_policy)
                .expect("an exhausted optional pool must not refuse the Open");

        assert_eq!(exhausted.offset_index_retained_bytes(), 0);
        let warning = overview
            .warnings
            .iter()
            .find(|warning| warning.contains("Offset Index contents were not retained"))
            .expect("the released optional content should be explained");
        assert!(
            warning.contains("Offset Index pool has 0 bytes left"),
            "{warning}"
        );
        // The complete required closure is captured either way.
        assert_eq!(exhausted.structure_counts(), retained.structure_counts());
    }

    #[test]
    fn a_subject_over_its_own_offset_index_limit_still_opens() {
        let policy = ParquetOpenBudget {
            offset_index_bytes_per_subject: 1,
            offset_index_bytes_per_session: 1,
            ..ParquetOpenBudget::default()
        };
        let (subject, overview) = inspect_parquet_file_with_policy(&parquet_fixture(), 41, &policy)
            .expect("an oversized optional Offset Index must not refuse the Open");

        assert_eq!(subject.offset_index_retained_bytes(), 0);
        assert!(
            overview
                .warnings
                .iter()
                .any(|warning| warning.contains("per-subject limit")),
            "{:?}",
            overview.warnings
        );
        let chunks = get_column_chunks(&subject, 0, 0, 1).expect("required structure still pages");
        assert_eq!(chunks.items[0].offset_index, "NotLoaded");
    }

    #[test]
    fn retained_offset_index_bytes_are_charged_to_the_subject_account() {
        let (subject, overview) = opened(42);
        let indexes = subject.offset_index_retained_bytes();
        assert!(indexes > 0, "the fixture retains Offset Index content");

        // The account is the normalized arena plus the optional content that is
        // genuinely resident beside it, so Session and process admission see it.
        let arena_bytes = measure_subject_retained_bytes(
            overview.footer_bytes,
            &subject.path,
            &subject.structure,
        )
        .expect("the retained arena should measure");
        assert_eq!(subject.retained_bytes(), arena_bytes + indexes);
    }

    #[test]
    fn optional_content_is_released_before_required_structure_is_refused() {
        // One column chunk with many Pages: its Offset Index outweighs the
        // fallback warning that releasing the index adds to the arena.
        let (scratch, subject) = large_dictionary_fixture(4_096);
        let indexes = subject.offset_index_retained_bytes();
        assert!(indexes > 0, "the fixture retains Offset Index content");

        let policy = ParquetOpenBudget {
            subject_retained_bytes: subject.retained_bytes() - 1,
            ..ParquetOpenBudget::default()
        };
        let (degraded, overview) = inspect_parquet_file_with_policy(&scratch.0, 45, &policy)
            .expect("optional content must never refuse an Open");

        assert_eq!(degraded.offset_index_retained_bytes(), 0);
        assert!(degraded.retained_bytes() <= policy.subject_retained_bytes);
        assert!(
            overview
                .warnings
                .iter()
                .any(|warning| warning.contains("complete required structure needs")),
            "{:?}",
            overview.warnings
        );
        assert_eq!(degraded.structure_counts(), subject.structure_counts());

        // A required arena that does not fit on its own still refuses the Open.
        let refusing = ParquetOpenBudget {
            subject_retained_bytes: 1,
            ..ParquetOpenBudget::default()
        };
        let error = inspect_parquet_file_with_policy(&scratch.0, 46, &refusing)
            .err()
            .expect("a required arena over budget must refuse the Open");
        assert!(error.contains("Parquet subject retained bytes"), "{error}");
    }

    #[test]
    fn displayed_modification_time_comes_from_the_qualified_witness() {
        let (subject, overview) = opened(47);
        assert_eq!(
            overview.modified_at,
            DateTime::<Utc>::from(UNIX_EPOCH + witness_modified_duration(subject.stamp))
                .to_rfc3339_opts(SecondsFormat::Millis, true)
        );

        // Provenance is read from the witness that qualified the capture, so a
        // path that reports something else can never relabel the evidence.
        let elsewhere = FileStamp {
            bytes: 4_096,
            modified_nanos: 1_700_000_000_123_456_789,
        };
        let relabelled = build_overview(
            &subject.path,
            elsewhere,
            overview.footer_bytes,
            &subject.metadata,
            48,
        );
        assert_eq!(relabelled.modified_at, "2023-11-14T22:13:20.123Z");
        assert_eq!(relabelled.file_size, 4_096);
    }

    #[test]
    fn inspects_real_parquet_through_the_evidence_interface() {
        let (subject, overview) = opened(1);
        assert_eq!(overview.row_count, 6_000);
        assert_eq!(overview.row_group_count, 12);
        assert_eq!(overview.leaf_column_count, 15);
        assert!(overview.has_column_index);
        assert!(overview.has_offset_index);
        assert!(overview.has_bloom_filter);
        assert!(!overview.schema.is_empty());

        let groups = get_row_groups(&subject, 0, 0).expect("Row Groups should load");
        assert_eq!(groups.total, 12);
        assert_eq!(groups.limit, 100);
        assert_eq!(groups.items.len(), 12);
        assert_eq!(groups.items[0].ordinal, 0);
        assert!(groups.items[0].rows > 0);
        assert!(groups.items[0].columns > 0);
        assert_eq!(
            groups.items[0].sorting.as_deref(),
            Some(
                &[SortingKey {
                    column: "pickup_at".into(),
                    descending: false,
                    nulls_first: false,
                }][..]
            )
        );

        let chunks = get_column_chunks(&subject, 0, 0, 0).expect("Column Chunks should load");
        assert_eq!(chunks.row_group, 0);
        assert_eq!(chunks.total, 15);
        assert_eq!(chunks.limit, 100);
        assert_eq!(chunks.items[0].ordinal, 0);
        assert!(!chunks.items[0].path.is_empty());
        assert_eq!(chunks.items[0].offset_index, "Loaded");

        let json = serde_json::to_value(overview).expect("overview should serialize");
        assert!(json.get("sourcePath").is_some());
        assert!(json.get("rowGroupCount").is_some());
        assert!(json.get("leafColumnCount").is_some());

        assert!(get_column_chunks(&subject, 99, 0, 10).is_err());
    }

    #[test]
    fn cached_structure_survives_change_while_live_reads_reject_it() {
        struct ScratchPath(PathBuf);

        impl Drop for ScratchPath {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let scratch = ScratchPath(unique_scratch_path("changed"));
        std::fs::copy(parquet_fixture(), &scratch.0).expect("fixture copy should succeed");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 2).expect("scratch fixture should open");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&scratch.0)
            .expect("scratch fixture should reopen")
            .write_all(&[0])
            .expect("scratch fixture should change");

        let groups = get_row_groups(&subject, 0, 1)
            .expect("retained Row Group structure must survive source mutation");
        assert_eq!(groups.items.len(), 1);
        let chunks = get_column_chunks(&subject, 0, 0, 1)
            .expect("retained Column Chunk structure must survive source mutation");
        assert_eq!(chunks.items.len(), 1);
        let pages = get_parquet_pages(&subject, 0, 0, 0, 1)
            .expect("retained Page inventory must survive source mutation");
        let pages = serde_json::to_value(pages).expect("Page inventory should serialize");
        assert_eq!(pages["items"].as_array().map(Vec::len), Some(1));

        let error = preview_parquet_data(&subject, ParquetPreviewScope::File, 0, 1)
            .expect_err("live Preview must reject a changed Parquet target");
        assert!(error.contains("changed after it was opened"), "{error}");
        assert!(error.contains("Open Latest Revision"), "{error}");
        assert!(subject.live_reads_invalid.load(Ordering::Acquire));
    }

    /// A subject reads the object it opened: replacing the file at its path
    /// leaves its reads on that object, and only a change of the object
    /// itself fails them (ADR-0165).
    #[test]
    fn a_subject_reads_its_opened_object_whatever_its_path_names() {
        struct ScratchPaths(PathBuf, PathBuf);

        impl Drop for ScratchPaths {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                let _ = std::fs::remove_file(&self.1);
            }
        }

        let path = unique_scratch_path("descriptor-replacement");
        let displaced = path.with_extension("displaced.parquet");
        let scratch = ScratchPaths(path, displaced);
        std::fs::copy(parquet_fixture(), &scratch.0).expect("fixture copy should succeed");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 3).expect("scratch fixture should open");
        let tail = subject.stamp.bytes - 4..subject.stamp.bytes;
        std::fs::rename(&scratch.0, &scratch.1).expect("captured path should move");
        std::fs::write(&scratch.0, b"not the opened object")
            .expect("replacement should occupy the original path");
        assert_eq!(
            subject.read_local_range(tail.clone()).unwrap().as_ref(),
            b"PAR1"
        );
        ensure_unchanged(&subject).expect("the opened object is unchanged");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&scratch.1)
            .and_then(|mut file| std::io::Write::write_all(&mut file, b"grown"))
            .expect("the opened object grows in place");
        let error = subject
            .read_local_range(tail)
            .expect_err("a changed object fails the read");
        assert!(error.contains("changed after it was opened"), "{error}");
        assert!(subject.live_reads_invalid.load(Ordering::Acquire));
    }

    #[test]
    fn exposes_dictionary_and_data_pages_as_the_deepest_parquet_level() {
        let (subject, _) = opened(3);
        let page = get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture pages should scan");
        let json = serde_json::to_value(page).expect("Page payload should serialize");
        let items = json["items"]
            .as_array()
            .expect("Page items should be an array");

        assert!(json["total"].as_u64().unwrap() >= 2);
        assert!(items.iter().any(|item| item["kind"] == "dictionary"));
        assert!(
            items
                .iter()
                .any(|item| item["kind"] == "dataPageV1" || item["kind"] == "dataPageV2")
        );
        assert!(items.iter().any(|item| item["previewAvailable"] == true));
        assert!(items[0].get("headerBytes").is_some());
        assert!(items[0].get("compressedBytes").is_some());
        assert!(items[0].get("uncompressedBytes").is_some());

        let dictionary = items
            .iter()
            .find(|item| item["kind"] == "dictionary")
            .and_then(|item| item["ordinal"].as_u64())
            .unwrap() as usize;
        let unavailable = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page: dictionary,
            },
            0,
            10,
        )
        .expect("Dictionary Page preview should return an explicit unavailable result");
        let unavailable = inspection::preview_json(&unavailable);
        assert_eq!(unavailable["kind"], "unavailable");
        assert_eq!(unavailable["code"], "pageNotData");
    }

    #[test]
    fn page_detail_exposes_a_fixed_bounded_native_snapshot() {
        let (subject, _) = opened(31);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture Page inventory should load"),
        )
        .expect("fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("fixture Page items should be an array");
        let data_page = pages
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .expect("fixture should expose a decodable data Page");
        let data_ordinal = data_page["ordinal"]
            .as_u64()
            .expect("data Page should expose its physical ordinal")
            as usize;

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, data_ordinal)
                .expect("data Page Detail should load"),
        )
        .expect("data Page Detail should serialize");
        assert_eq!(detail["evidenceOrigin"], "native");
        assert_eq!(detail["rowGroup"], 0);
        assert_eq!(detail["column"], 0);
        assert_eq!(detail["page"], data_ordinal);
        assert!(
            detail["columnPath"]
                .as_str()
                .is_some_and(|path| !path.is_empty())
        );
        assert!(
            detail["physicalType"]
                .as_str()
                .is_some_and(|physical| !physical.is_empty())
        );
        assert!(
            DataTypeFamily::ALL
                .iter()
                .any(|family| detail["physicalTypeFamily"] == family.as_str()),
            "{}",
            detail["physicalTypeFamily"]
        );
        assert!(
            detail["header"]["kind"] == "dataPageV1" || detail["header"]["kind"] == "dataPageV2"
        );
        assert_eq!(
            detail["header"]["fileOffset"], data_page["offset"],
            "Page Detail must be bound to the inventory's physical Page"
        );

        // The Page's first bytes as stored are exactly the file's, from its
        // header's first byte.
        let file = std::fs::read(parquet_fixture()).expect("read the checked-in fixture");
        let start = detail["header"]["fileOffset"].as_u64().unwrap() as usize;
        let stored = (detail["header"]["headerBytes"].as_u64().unwrap()
            + detail["header"]["compressedBytes"].as_u64().unwrap()) as usize;
        let first_window = detail["storage"]["onDiskFirstWindow"]
            .as_array()
            .expect("the stored first window should be bytes")
            .iter()
            .map(|byte| byte.as_u64().unwrap() as u8)
            .collect::<Vec<_>>();
        assert_eq!(
            first_window,
            file[start..start + stored.min(BYTE_WINDOW_BYTES as usize)]
        );
        // The decoded payload is the whole codec-decoded payload, its first
        // window beside its length.
        let decoded_payload = &detail["decodedPayload"];
        assert_eq!(decoded_payload["status"], "available");
        assert_eq!(
            decoded_payload["length"],
            detail["header"]["uncompressedBytes"]
        );
        assert_eq!(
            decoded_payload["firstWindow"].as_array().unwrap().len() as u64,
            decoded_payload["length"]
                .as_u64()
                .unwrap()
                .min(BYTE_WINDOW_BYTES)
        );

        let sections = detail["layout"]["sections"]
            .as_array()
            .expect("Page payload layout should expose sections");
        assert!(!sections.is_empty());
        assert!(sections.len() <= 3);
        let mut expected_offset = 0_u64;
        for section in sections {
            assert_eq!(section["decompressedOffset"], expected_offset);
            expected_offset += section["byteLength"]
                .as_u64()
                .expect("section length should be an integer");
            let sampled = section["sampledBytes"]
                .as_u64()
                .expect("section sample should expose its byte count");
            assert!(sampled <= 64);
            assert_eq!(
                section["encodedPrefixHex"]
                    .as_str()
                    .expect("section sample should be a hex string")
                    .len() as u64,
                sampled * 2
            );
        }
        assert_eq!(expected_offset, detail["header"]["uncompressedBytes"]);

        let decoded = &detail["decodedEntries"];
        assert_eq!(decoded["status"], "available");
        let total = decoded["total"]
            .as_u64()
            .expect("decoded entry total should be an integer");
        let items = decoded["items"]
            .as_array()
            .expect("decoded entries should be an array");
        assert_eq!(items.len(), usize::try_from(total.min(100)).unwrap());
        assert_eq!(decoded["truncated"], total > 100);
        let mut expected_physical_value_ordinal = 0_u64;
        for (position, item) in items.iter().enumerate() {
            assert_eq!(item["position"], position);
            if let Some(display) = item["decodedPhysicalValue"].as_str() {
                assert!(display.chars().count() <= 512);
            }
            if item["physicalValuePresent"] == false {
                assert!(item.get("decodedPhysicalValue").is_none());
                assert!(item.get("physicalValueOrdinal").is_none());
            } else {
                assert_eq!(
                    item["physicalValueOrdinal"],
                    expected_physical_value_ordinal
                );
                expected_physical_value_ordinal += 1;
            }
        }

        let dictionary_ordinal = pages
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a dictionary Page")
            as usize;
        let dictionary = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, dictionary_ordinal)
                .expect("dictionary Page Detail should load"),
        )
        .expect("dictionary Page Detail should serialize");
        assert_eq!(
            dictionary["layout"]["sections"][0]["kind"],
            "dictionaryValues"
        );
        assert_eq!(dictionary["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            dictionary["decodedEntries"]["code"],
            "pageKindHasNoLevelEntries"
        );

        let error = inspect_parquet_page_detail(&subject, 0, 0, usize::MAX)
            .expect_err("an invalid physical Page ordinal must be rejected");
        assert!(error.contains("does not exist"), "{error}");
    }

    #[test]
    fn page_detail_keeps_layout_for_a_selected_large_dictionary_page() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let dictionary = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array")
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .expect("fixture should contain a dictionary Page");
        assert!(
            dictionary["numValues"].as_u64().unwrap_or_default() > 100_000,
            "fixture must exercise a dictionary above the decoded-position budget"
        );
        assert!(
            dictionary["compressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
                && dictionary["uncompressedBytes"].as_u64().unwrap_or(u64::MAX)
                    <= 8 * 1_024 * 1_024,
            "fixture dictionary must remain within the selected-payload byte budget"
        );

        let ordinal = usize::try_from(
            dictionary["ordinal"]
                .as_u64()
                .expect("dictionary Page should expose its ordinal"),
        )
        .unwrap();
        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("selected dictionary Page Detail should load"),
        )
        .expect("selected dictionary Page Detail should serialize");

        assert_eq!(
            detail["layout"]["sections"][0]["kind"], "dictionaryValues",
            "a selected Dictionary Page keeps bounded structural layout even when its entry count exceeds the data-Page decode budget"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageKindHasNoLevelEntries"
        );
    }

    #[test]
    fn page_detail_decodes_a_plain_data_page_without_loading_its_large_dictionary() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array");
        assert!(
            pages.iter().any(|page| {
                page["kind"] == "dictionary"
                    && page["numValues"].as_u64().unwrap_or_default() > 100_000
            }),
            "fixture must retain the unrelated large dictionary"
        );
        let plain = pages
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "PLAIN"
            })
            .expect("fixture should spill a later PLAIN data Page");
        let ordinal = usize::try_from(
            plain["ordinal"]
                .as_u64()
                .expect("PLAIN data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("PLAIN data Page Detail should load"),
        )
        .expect("PLAIN data Page Detail should serialize");

        assert_eq!(detail["header"]["valueEncoding"], "PLAIN");
        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("PLAIN data Page should expose layout sections")
                .is_empty(),
            "a PLAIN data Page keeps its layout without decoding an unrelated dictionary"
        );
        assert_eq!(
            detail["decodedEntries"]["status"], "available",
            "a PLAIN data Page does not depend on a preceding dictionary"
        );
    }

    #[test]
    fn page_detail_keeps_layout_when_required_dictionary_exceeds_decode_limit() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array");
        let dictionary = pages
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .expect("fixture should contain a dictionary Page");
        assert!(
            dictionary["numValues"].as_u64().unwrap_or_default() > 100_000,
            "fixture must exercise a required dictionary above the decoded-position budget"
        );
        let data_page = pages
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "RLE_DICTIONARY"
                    && page["numValues"].as_u64().unwrap_or(u64::MAX) <= 100_000
                    && page["compressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
                    && page["uncompressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
            })
            .expect("fixture should contain an in-budget dictionary-encoded data Page");
        let ordinal = usize::try_from(
            data_page["ordinal"]
                .as_u64()
                .expect("data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("dictionary-encoded data Page Detail should load"),
        )
        .expect("dictionary-encoded data Page Detail should serialize");

        assert_eq!(detail["header"]["valueEncoding"], "RLE_DICTIONARY");
        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("data Page should expose layout sections")
                .is_empty(),
            "the selected data Page keeps its codec-decoded layout when only its dictionary dependency exceeds the decode budget"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageDetailDecodeUnavailable"
        );
        assert!(
            detail["decodedEntries"]["message"].as_str().is_some_and(
                |message| message.contains("dictionary required by this Column Chunk exceeds")
            ),
            "the unavailable evidence should name the bounded dictionary dependency"
        );
    }

    #[test]
    fn page_detail_keeps_layout_when_a_dictionary_data_page_exceeds_the_decode_limit() {
        let (_scratch, subject) = large_dictionary_fixture(8 * 1_024 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let page = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array")
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "RLE_DICTIONARY"
                    && page["numValues"].as_u64().unwrap_or_default() > 100_000
            })
            .expect("fixture should contain an oversized dictionary-encoded data Page");
        let ordinal = usize::try_from(
            page["ordinal"]
                .as_u64()
                .expect("data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("oversized dictionary-encoded data Page Detail should load"),
        )
        .expect("oversized dictionary-encoded data Page Detail should serialize");

        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("data Page should expose layout sections")
                .is_empty(),
            "the selected data Page keeps its layout when its position count already prevents dictionary decoding"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageDetailValueCountTooLarge"
        );
    }

    #[test]
    fn previews_a_data_page_with_independent_row_pagination() {
        let (subject, _) = opened(4);
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture pages should scan");
        let json = serde_json::to_value(pages).expect("Page payload should serialize");
        let page = json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a previewable data page") as usize;

        let first = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            0,
            7,
        )
        .expect("first Page window should load");
        let second = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            7,
            7,
        )
        .expect("second Page window should load");
        let first = inspection::preview_json(&first);
        let second = inspection::preview_json(&second);

        assert_eq!(first["kind"], "rows");
        assert_eq!(first["semantics"], "pageRows");
        assert_eq!(first["offset"], 0);
        assert_eq!(first["limit"], 7);
        assert_eq!(first["rows"].as_array().unwrap().len(), 7);
        assert_eq!(
            first["pageOrdinals"],
            serde_json::Value::Array(vec![serde_json::json!(page); 7])
        );
        assert_eq!(
            first["pageRowOffsets"],
            serde_json::json!([0, 1, 2, 3, 4, 5, 6])
        );
        assert_eq!(second["offset"], 7);
        assert_eq!(second["rows"].as_array().unwrap().len(), 7);
        assert_eq!(
            second["pageOrdinals"],
            serde_json::Value::Array(vec![serde_json::json!(page); 7])
        );
        assert_eq!(
            second["pageRowOffsets"],
            serde_json::json!([7, 8, 9, 10, 11, 12, 13])
        );
        assert_ne!(first["rows"], second["rows"]);
        assert_eq!(first["rowRangeSource"], "offsetIndex");
    }

    #[test]
    fn preview_scopes_validate_boundaries_and_clamp_collection_limits() {
        let (subject, _) = opened(5);
        let preview = |scope, offset, limit| {
            inspection::preview_json(
                &preview_parquet_data(&subject, scope, offset, limit).expect("preview should load"),
            )
        };

        let file = preview(ParquetPreviewScope::File, 5_995, 200);
        assert_eq!(file["total"], 6_000);
        assert_eq!(file["offset"], 5_995);
        assert_eq!(file["limit"], 100);
        assert_eq!(file["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            file["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );
        assert_eq!(
            file["pageOrdinals"],
            serde_json::json!([null, null, null, null, null])
        );
        assert_eq!(
            file["pageRowOffsets"],
            serde_json::json!([null, null, null, null, null])
        );

        let row_group_boundary = preview(ParquetPreviewScope::File, 495, 10);
        assert_eq!(
            row_group_boundary["rowGroupOrdinals"],
            serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
        );

        let default_window = preview(ParquetPreviewScope::File, 0, 0);
        assert_eq!(default_window["limit"], 50);
        assert_eq!(default_window["rows"].as_array().unwrap().len(), 50);

        let field = preview(
            ParquetPreviewScope::SchemaField {
                field_path: "trip_id".to_string(),
            },
            0,
            3,
        );
        assert_eq!(field["capturedLeafColumns"], 1);
        assert_eq!(field["totalLeafColumns"], 1);
        assert_eq!(field["rows"].as_array().unwrap().len(), 3);
        assert_eq!(field["pageOrdinals"], serde_json::json!([null, null, null]));
        assert_eq!(
            field["pageRowOffsets"],
            serde_json::json!([null, null, null])
        );

        let row_group = preview(ParquetPreviewScope::RowGroup { row_group: 11 }, 495, 20);
        assert_eq!(row_group["total"], 500);
        assert_eq!(row_group["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            row_group["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );
        assert_eq!(
            row_group["pageOrdinals"],
            serde_json::json!([null, null, null, null, null])
        );
        assert_eq!(
            row_group["pageRowOffsets"],
            serde_json::json!([null, null, null, null, null])
        );

        let column = preview(
            ParquetPreviewScope::ColumnChunk {
                row_group: 0,
                column: 0,
            },
            498,
            10,
        );
        assert_eq!(column["semantics"], "columnValues");
        assert_eq!(column["total"], 500);
        assert_eq!(column["rows"].as_array().unwrap().len(), 2);
        assert_eq!(column["rowGroupOrdinals"], serde_json::json!([0, 0]));
        let column_pages = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 100)
                .expect("Column Chunk Page evidence should load"),
        )
        .unwrap();
        let expected_range = column_pages["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| {
                let first = page["firstRowIndex"].as_u64();
                let count = page["rowCount"].as_u64();
                matches!((first, count), (Some(first), Some(count)) if first <= 498 && 500 <= first + count)
            })
            .expect("fixture Page evidence should cover the retained column values");
        let expected_page = expected_range["ordinal"]
            .as_u64()
            .expect("covering Page should expose an ordinal");
        let expected_first_row = expected_range["firstRowIndex"]
            .as_u64()
            .expect("covering Page should expose its first logical row");
        assert_eq!(
            column["pageOrdinals"],
            serde_json::json!([expected_page, expected_page])
        );
        assert_eq!(
            column["pageRowOffsets"],
            serde_json::json!([498 - expected_first_row, 499 - expected_first_row])
        );

        let metadata_page =
            get_parquet_pages(&subject, 0, 0, 0, usize::MAX).expect("Page metadata should load");
        assert_eq!(serde_json::to_value(metadata_page).unwrap()["limit"], 500);
        let default_metadata_page = get_parquet_pages(&subject, 0, 0, 0, 0)
            .expect("default Page metadata window should load");
        assert_eq!(
            serde_json::to_value(default_metadata_page).unwrap()["limit"],
            100
        );

        assert!(get_parquet_pages(&subject, 99, 0, 0, 10).is_err());
        assert!(get_parquet_pages(&subject, 0, 99, 0, 10).is_err());
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::SchemaField {
                    field_path: "missing.field".to_string(),
                },
                0,
                10,
            )
            .is_err()
        );
        let oversized_field_path = "x".repeat(4_097);
        let oversized_field_error = preview_parquet_data(
            &subject,
            ParquetPreviewScope::SchemaField {
                field_path: oversized_field_path,
            },
            0,
            10,
        )
        .expect_err("oversized schema field paths should be rejected");
        assert!(oversized_field_error.contains("4096-character"));
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::RowGroup { row_group: 99 },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::ColumnChunk {
                    row_group: 0,
                    column: 99,
                },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::Page {
                    row_group: 0,
                    column: 0,
                    page: 99_999,
                },
                0,
                10,
            )
            .is_err()
        );
    }

    #[test]
    fn open_rejects_an_unreadable_required_page_inventory() {
        struct ScratchPath(PathBuf);

        impl Drop for ScratchPath {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let (original, _) = opened(6);
        let page_window = serde_json::to_value(
            get_parquet_pages(&original, 0, 0, 0, 500).expect("fixture Page inventory should load"),
        )
        .expect("fixture Page inventory should serialize");
        let data_pages = page_window["items"]
            .as_array()
            .expect("fixture Page items should be an array")
            .iter()
            .filter(|page| page["previewAvailable"] == true)
            .collect::<Vec<_>>();
        assert!(
            data_pages.len() >= 2,
            "fixture must have a later data Page that a one-row Preview need not read"
        );
        let corrupt_offset = data_pages
            .last()
            .and_then(|page| page["offset"].as_u64())
            .expect("later data Page should expose its physical offset");

        let scratch = ScratchPath(unique_scratch_path("optional-page-inventory"));
        std::fs::copy(parquet_fixture(), &scratch.0).expect("fixture copy should succeed");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&scratch.0)
            .expect("scratch fixture should reopen");
        file.seek(SeekFrom::Start(corrupt_offset))
            .expect("later Page header should be seekable");
        file.write_all(&[0])
            .expect("later Page header should become unreadable");
        drop(file);

        let page_error = inspect_parquet_file(&scratch.0, 7)
            .err()
            .expect("Open must reject a partial required Page inventory");
        assert!(
            page_error.contains("Could not decode Parquet Page header"),
            "Open should preserve the capture failure: {page_error}"
        );
    }

    #[test]
    fn random_access_overview_matches_the_local_footer_projection() {
        struct MemoryReader(bytes::Bytes);

        impl ParquetRandomAccess for MemoryReader {
            fn len(&self) -> u64 {
                self.0.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    let start = usize::try_from(range.start)
                        .map_err(|_| "range start is not addressable".to_owned())?;
                    let end = usize::try_from(range.end)
                        .map_err(|_| "range end is not addressable".to_owned())?;
                    self.0
                        .get(start..end)
                        .map(bytes::Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }

        let path = parquet_fixture();
        let bytes =
            std::fs::read(&path).expect("read local Parquet fixture once for the leaf test");
        let reader = MemoryReader(bytes.into());
        let policy = ParquetOpenBudget::default();
        let (_, local) =
            inspect_parquet_file_with_policy(&path, 70, &policy).expect("local fixture overview");
        let remote = futures::executor::block_on(inspect_parquet_overview_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: "prisena-demo.parquet".to_owned(),
                source_path: "s3://warehouse/tables/prisena-demo.parquet".to_owned(),
                source_revision: "remote-revision.fixture".to_owned(),
                modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
            },
            71,
            &policy,
        ))
        .expect("remote random-access footer should project an Overview");

        assert_eq!(remote.file_size, local.file_size);
        assert_eq!(remote.footer_bytes, local.footer_bytes);
        assert_eq!(remote.row_count, local.row_count);
        assert_eq!(remote.row_group_count, local.row_group_count);
        assert_eq!(remote.leaf_column_count, local.leaf_column_count);
        assert_eq!(remote.compressed_bytes, local.compressed_bytes);
        assert_eq!(remote.uncompressed_bytes, local.uncompressed_bytes);
        assert_eq!(remote.codec_summary, local.codec_summary);
        assert_eq!(remote.has_column_index, local.has_column_index);
        assert_eq!(remote.has_offset_index, local.has_offset_index);
        assert_eq!(remote.has_bloom_filter, local.has_bloom_filter);
        assert_eq!(
            serde_json::to_value(&remote.schema).expect("serialize remote schema"),
            serde_json::to_value(&local.schema).expect("serialize local schema")
        );
        assert_eq!(remote.source_revision, "remote-revision.fixture");
        assert_eq!(remote.modified_at, "2015-10-21T07:28:00.000Z");
    }

    #[test]
    fn random_access_open_retains_the_complete_local_structure_projection() {
        struct MemoryReader(bytes::Bytes);

        impl ParquetRandomAccess for MemoryReader {
            fn len(&self) -> u64 {
                self.0.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    let start = usize::try_from(range.start)
                        .map_err(|_| "range start is not addressable".to_owned())?;
                    let end = usize::try_from(range.end)
                        .map_err(|_| "range end is not addressable".to_owned())?;
                    self.0
                        .get(start..end)
                        .map(bytes::Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }

        let path = parquet_fixture();
        let bytes = std::fs::read(&path).expect("read the checked-in Parquet fixture");
        let reader = MemoryReader(bytes.into());
        let policy = ParquetOpenBudget::default();
        let (local, _) = inspect_parquet_file_with_policy(&path, 72, &policy)
            .expect("local fixture should open");
        for source_path in [
            "hdfs://nn.example:8020/tables/%20prisena-demo.parquet%20",
            "s3://bucket/tables/%20prisena-demo.parquet%20",
        ] {
            let (remote, overview) =
                futures::executor::block_on(inspect_parquet_file_from_random_access(
                    &reader,
                    RemoteParquetOverviewProvenance {
                        source_name: " prisena-demo.parquet ".to_owned(),
                        source_path: source_path.to_owned(),
                        source_revision: "remote-revision.complete-fixture".to_owned(),
                        modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
                    },
                    73,
                    &policy,
                ))
                .expect("random-access fixture should retain a complete structure arena");

            assert_eq!(remote.structure_counts(), local.structure_counts());
            assert_eq!(
                serde_json::to_value(get_row_groups(&remote, 0, 500)).unwrap(),
                serde_json::to_value(get_row_groups(&local, 0, 500)).unwrap()
            );
            for row_group in 0..local.structure_counts().row_groups {
                assert_eq!(
                    serde_json::to_value(get_column_chunks(&remote, row_group, 0, 500)).unwrap(),
                    serde_json::to_value(get_column_chunks(&local, row_group, 0, 500)).unwrap()
                );
                let columns = local.structure.column_chunks[row_group].len();
                for column in 0..columns {
                    assert_eq!(
                        serde_json::to_value(
                            get_parquet_pages(&remote, row_group, column, 0, 500).unwrap()
                        )
                        .unwrap(),
                        serde_json::to_value(
                            get_parquet_pages(&local, row_group, column, 0, 500).unwrap()
                        )
                        .unwrap()
                    );
                }
            }
            assert_eq!(overview.source_revision, "remote-revision.complete-fixture");
            assert_eq!(overview.source_name, " prisena-demo.parquet ");
            assert!(remote.retained_bytes() > overview.footer_bytes);
            assert!(remote.metadata_source_read_bytes() >= overview.footer_bytes);
            assert!(
                overview
                    .warnings
                    .iter()
                    .all(|warning| !warning.contains("does not publish"))
            );
        }
    }

    /// Four Int64 columns in two row groups. Every Column Chunk holds four
    /// plain, uncompressed 512 KiB Pages, so the 16 MiB file has 32 Pages
    /// whose bodies a Page-header scan never needs.
    fn large_page_fixture(path: &Path, offset_index: bool) {
        use datafusion::arrow::array::{ArrayRef, Int64Array};
        use datafusion::parquet::file::properties::EnabledStatistics;
        const COLUMNS: i64 = 4;
        const ROWS: i64 = 524_288;
        const BATCH_ROWS: i64 = 65_536;
        let schema = Arc::new(Schema::new(
            (0..COLUMNS)
                .map(|column| Field::new(format!("c{column}"), DataType::Int64, false))
                .collect::<Vec<_>>(),
        ));
        let mut properties = WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_encoding(Encoding::PLAIN)
            .set_data_page_size_limit(512 * 1024)
            .set_data_page_row_count_limit(usize::MAX)
            .set_max_row_group_row_count(Some(usize::try_from(ROWS / 2).unwrap()));
        if !offset_index {
            properties = properties
                .set_statistics_enabled(EnabledStatistics::Chunk)
                .set_offset_index_disabled(true);
        }
        let mut writer = ArrowWriter::try_new(
            File::create(path).expect("large-Page fixture should be created"),
            Arc::clone(&schema),
            Some(properties.build()),
        )
        .expect("large-Page fixture writer should open");
        for start in (0..ROWS).step_by(usize::try_from(BATCH_ROWS).unwrap()) {
            let columns = (0..COLUMNS)
                .map(|column| {
                    Arc::new(Int64Array::from_iter_values(
                        (start..start + BATCH_ROWS).map(|row| row * COLUMNS + column),
                    )) as ArrayRef
                })
                .collect();
            writer
                .write(&RecordBatch::try_new(Arc::clone(&schema), columns).unwrap())
                .expect("large-Page fixture batch should write");
        }
        writer.close().expect("large-Page fixture should close");
    }

    fn remote_provenance(name: &str) -> RemoteParquetOverviewProvenance {
        RemoteParquetOverviewProvenance {
            source_name: name.to_owned(),
            source_path: format!("hdfs://nn.example:8020/warehouse/{name}"),
            source_revision: format!("remote-revision.{name}"),
            modified_at: "2026-11-25T00:00:00.000Z".to_owned(),
        }
    }

    /// Remote and local Opens of one file retain the same structure: counts,
    /// row groups, Column Chunks and every physical Page.
    fn assert_same_structure(remote: &ParquetSubject, local: &ParquetSubject) {
        assert_eq!(remote.structure_counts(), local.structure_counts());
        assert_eq!(
            serde_json::to_value(get_row_groups(remote, 0, 500)).unwrap(),
            serde_json::to_value(get_row_groups(local, 0, 500)).unwrap()
        );
        for row_group in 0..local.structure_counts().row_groups {
            assert_eq!(
                serde_json::to_value(get_column_chunks(remote, row_group, 0, 500)).unwrap(),
                serde_json::to_value(get_column_chunks(local, row_group, 0, 500)).unwrap()
            );
            for column in 0..local.structure.column_chunks[row_group].len() {
                assert_eq!(
                    serde_json::to_value(
                        get_parquet_pages(remote, row_group, column, 0, 500).unwrap()
                    )
                    .unwrap(),
                    serde_json::to_value(
                        get_parquet_pages(local, row_group, column, 0, 500).unwrap()
                    )
                    .unwrap()
                );
            }
        }
    }

    #[test]
    fn random_access_open_reads_page_header_windows_instead_of_page_bodies() {
        for offset_index in [true, false] {
            let scratch = ScratchParquet(unique_scratch_path(if offset_index {
                "header-windows-indexed"
            } else {
                "header-windows-unindexed"
            }));
            large_page_fixture(&scratch.0, offset_index);
            let bytes = std::fs::read(&scratch.0).expect("read the large-Page fixture");
            let file_bytes = bytes.len() as u64;
            let reader = CountedMemory {
                bytes: bytes.into(),
                read: AtomicU64::new(0),
            };
            let policy = ParquetOpenBudget::default();
            let (remote, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
                &reader,
                remote_provenance("large-pages.parquet"),
                91,
                &policy,
            ))
            .expect("the large-Page fixture should open through random access");
            let (local, _) = inspect_parquet_file_with_policy(&scratch.0, 92, &policy)
                .expect("the large-Page fixture should open locally");

            assert_eq!(remote.structure_counts().pages, 32);
            assert_same_structure(&remote, &local);
            let read = reader.read.load(Ordering::Acquire);
            assert_eq!(remote.metadata_source_read_bytes(), read);
            // 32 header windows of 16 KiB plus the footer and Offset Index:
            // about 3% of the file. Reading Page bodies would read nearly all.
            assert!(
                read * 20 <= file_bytes,
                "remote Open (Offset Index: {offset_index}) read {read} of {file_bytes} bytes"
            );
        }
    }

    /// Serves reads from memory, declares eight concurrent reads, and yields
    /// once inside every read so overlapping reads are observable.
    struct OverlappingMemory {
        bytes: bytes::Bytes,
        in_flight: AtomicU64,
        most_in_flight: AtomicU64,
    }

    impl ParquetRandomAccess for OverlappingMemory {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn concurrent_reads(&self) -> usize {
            8
        }

        fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
            Box::pin(async move {
                let now = self.in_flight.fetch_add(1, Ordering::AcqRel) + 1;
                self.most_in_flight.fetch_max(now, Ordering::AcqRel);
                let mut yielded = false;
                futures::future::poll_fn(|context| {
                    if yielded {
                        std::task::Poll::Ready(())
                    } else {
                        yielded = true;
                        context.waker().wake_by_ref();
                        std::task::Poll::Pending
                    }
                })
                .await;
                self.in_flight.fetch_sub(1, Ordering::AcqRel);
                let start = usize::try_from(range.start)
                    .map_err(|_| "range start is not addressable".to_owned())?;
                let end = usize::try_from(range.end)
                    .map_err(|_| "range end is not addressable".to_owned())?;
                self.bytes
                    .get(start..end)
                    .map(bytes::Bytes::copy_from_slice)
                    .ok_or_else(|| "range is outside the fixture".to_owned())
            })
        }
    }

    #[test]
    fn random_access_open_overlaps_column_chunk_scans_under_one_page_allowance() {
        let scratch = ScratchParquet(unique_scratch_path("overlapping-scans"));
        large_page_fixture(&scratch.0, true);
        let reader = OverlappingMemory {
            bytes: std::fs::read(&scratch.0)
                .expect("read the large-Page fixture")
                .into(),
            in_flight: AtomicU64::new(0),
            most_in_flight: AtomicU64::new(0),
        };
        let open = |policy: &ParquetOpenBudget| {
            futures::executor::block_on(inspect_parquet_file_from_random_access(
                &reader,
                remote_provenance("overlapping.parquet"),
                93,
                policy,
            ))
        };

        let policy = ParquetOpenBudget::default();
        let (remote, _) = open(&policy).expect("overlapping scans should open the fixture");
        let (local, _) = inspect_parquet_file_with_policy(&scratch.0, 94, &policy)
            .expect("the large-Page fixture should open locally");
        assert!(
            reader.most_in_flight.load(Ordering::Acquire) > 1,
            "eight Column Chunks should be scanned with overlapping reads"
        );
        assert_same_structure(&remote, &local);

        // The aggregate Page allowance stays exact across overlapping scans.
        let pages = remote.structure_counts().pages as u64;
        let exact = ParquetOpenBudget { pages, ..policy };
        assert_eq!(
            open(&exact)
                .expect("an allowance of exactly every Page should open")
                .0
                .structure_counts()
                .pages as u64,
            pages
        );
        let short = ParquetOpenBudget {
            pages: pages - 1,
            ..policy
        };
        let Err(error) = open(&short) else {
            panic!("one Page over the allowance must fail");
        };
        assert!(
            error.contains("Open budget for aggregate Parquet physical Pages was exhausted"),
            "{error}"
        );
    }

    /// Counts the requests a random-access Open makes.
    struct CountedRequests {
        bytes: bytes::Bytes,
        requests: AtomicU64,
    }

    impl ParquetRandomAccess for CountedRequests {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn concurrent_reads(&self) -> usize {
            8
        }

        fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
            Box::pin(async move {
                self.requests.fetch_add(1, Ordering::AcqRel);
                let start = usize::try_from(range.start)
                    .map_err(|_| "range start is not addressable".to_owned())?;
                let end = usize::try_from(range.end)
                    .map_err(|_| "range end is not addressable".to_owned())?;
                self.bytes
                    .get(start..end)
                    .map(bytes::Bytes::copy_from_slice)
                    .ok_or_else(|| "range is outside the fixture".to_owned())
            })
        }
    }

    #[test]
    fn random_access_open_reads_each_small_column_chunk_in_one_request() {
        use datafusion::arrow::array::{ArrayRef, Int64Array};
        use datafusion::parquet::file::properties::EnabledStatistics;
        // No Offset Index, as pyarrow writes by default. Eight Int64 columns
        // in four row groups: every 80,000-byte Column Chunk holds four plain
        // Pages of about 24 KiB. A first read of one header window would need
        // a second request per chunk; one whole-block read never did.
        const COLUMNS: i64 = 8;
        const ROWS: i64 = 40_000;
        let scratch = ScratchParquet(unique_scratch_path("small-column-chunks"));
        let schema = Arc::new(Schema::new(
            (0..COLUMNS)
                .map(|column| Field::new(format!("c{column}"), DataType::Int64, false))
                .collect::<Vec<_>>(),
        ));
        let properties = WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_encoding(Encoding::PLAIN)
            .set_data_page_size_limit(24 * 1024)
            .set_data_page_row_count_limit(usize::MAX)
            .set_max_row_group_row_count(Some(10_000))
            .set_statistics_enabled(EnabledStatistics::Chunk)
            .set_offset_index_disabled(true)
            .build();
        let mut writer = ArrowWriter::try_new(
            File::create(&scratch.0).expect("small-chunk fixture should be created"),
            Arc::clone(&schema),
            Some(properties),
        )
        .expect("small-chunk fixture writer should open");
        let columns = (0..COLUMNS)
            .map(|column| {
                Arc::new(Int64Array::from_iter_values(
                    (0..ROWS).map(|row| row * COLUMNS + column),
                )) as ArrayRef
            })
            .collect();
        writer
            .write(&RecordBatch::try_new(Arc::clone(&schema), columns).unwrap())
            .expect("small-chunk fixture batch should write");
        writer.close().expect("small-chunk fixture should close");

        let reader = CountedRequests {
            bytes: std::fs::read(&scratch.0)
                .expect("read the small-chunk fixture")
                .into(),
            requests: AtomicU64::new(0),
        };
        let policy = ParquetOpenBudget::default();
        let (remote, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
            &reader,
            remote_provenance("small-chunks.parquet"),
            95,
            &policy,
        ))
        .expect("the small-chunk fixture should open through random access");
        let (local, _) = inspect_parquet_file_with_policy(&scratch.0, 96, &policy)
            .expect("the small-chunk fixture should open locally");
        assert_same_structure(&remote, &local);
        let counts = remote.structure_counts();
        assert_eq!(counts.column_chunks, 32);
        assert!(counts.pages >= 4 * counts.column_chunks);
        // One request per Column Chunk plus the footer's tail and body.
        let requests = reader.requests.load(Ordering::Acquire);
        assert!(
            requests <= counts.column_chunks as u64 + 4,
            "{requests} requests for {} Column Chunks",
            counts.column_chunks
        );
    }

    #[test]
    fn random_access_open_scans_one_hundred_thousand_pages_in_bounded_blocks() {
        const PAGE_COUNT: usize = 100_000;

        struct CountingMemoryReader {
            bytes: bytes::Bytes,
            reads: AtomicU64,
        }

        impl ParquetRandomAccess for CountingMemoryReader {
            fn len(&self) -> u64 {
                self.bytes.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    self.reads.fetch_add(1, Ordering::AcqRel);
                    let start = usize::try_from(range.start)
                        .map_err(|_| "range start is not addressable".to_owned())?;
                    let end = usize::try_from(range.end)
                        .map_err(|_| "range end is not addressable".to_owned())?;
                    self.bytes
                        .get(start..end)
                        .map(bytes::Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }

        let scratch = ScratchParquet(unique_scratch_path("one-hundred-thousand-pages"));
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )]));
        let values = Int32Array::from_iter_values(0..i32::try_from(PAGE_COUNT).unwrap());
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)])
            .expect("many-Page fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_data_page_row_count_limit(1)
            .set_write_batch_size(1)
            .set_max_row_group_row_count(Some(PAGE_COUNT))
            .build();
        let file = File::create(&scratch.0).expect("many-Page fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("many-Page fixture writer should open");
        writer
            .write(&batch)
            .expect("many-Page fixture batch should write");
        writer.close().expect("many-Page fixture should close");

        let reader = CountingMemoryReader {
            bytes: std::fs::read(&scratch.0)
                .expect("read the generated many-Page fixture")
                .into(),
            reads: AtomicU64::new(0),
        };
        let policy = ParquetOpenBudget::default();
        let (subject, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: "many-pages.parquet".to_owned(),
                source_path: "s3://warehouse/tables/many-pages.parquet".to_owned(),
                source_revision: "remote-revision.many-pages".to_owned(),
                modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
            },
            74,
            &policy,
        ))
        .expect("the measured many-Page random-access fixture should open");

        assert_eq!(subject.structure_counts().pages, PAGE_COUNT);
        assert!(
            reader.reads.load(Ordering::Acquire) <= 256,
            "format-native scanning must decode many Page headers per source range; observed {} reads",
            reader.reads.load(Ordering::Acquire)
        );
    }

    #[test]
    fn random_access_preview_matches_the_local_live_read_projection() {
        #[derive(Clone)]
        struct MemoryReader(bytes::Bytes);

        impl ParquetRandomAccess for MemoryReader {
            fn len(&self) -> u64 {
                self.0.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    let start = usize::try_from(range.start)
                        .map_err(|_| "range start is not addressable".to_owned())?;
                    let end = usize::try_from(range.end)
                        .map_err(|_| "range end is not addressable".to_owned())?;
                    self.0
                        .get(start..end)
                        .map(bytes::Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }

        let path = parquet_fixture();
        let reader = MemoryReader(
            std::fs::read(&path)
                .expect("read the checked-in fixture")
                .into(),
        );
        let policy = ParquetOpenBudget::default();
        let (local, _) = inspect_parquet_file_with_policy(&path, 74, &policy)
            .expect("local fixture should open");
        let (remote, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: "prisena-demo.parquet".to_owned(),
                source_path: "s3://warehouse/tables/prisena-demo.parquet".to_owned(),
                source_revision: "remote-revision.preview-fixture".to_owned(),
                modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
            },
            75,
            &policy,
        ))
        .expect("random-access fixture should open");

        let pages = get_parquet_pages(&local, 0, 0, 0, 100).expect("retained Page inventory");
        let page = serde_json::to_value(pages).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("a previewable Page") as usize;
        for scope in [
            ParquetPreviewScope::File,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            ParquetPreviewScope::ColumnChunk {
                row_group: 0,
                column: 0,
            },
            ParquetPreviewScope::SchemaField {
                field_path: "vendor_id".into(),
            },
        ] {
            let local_preview =
                preview_parquet_data(&local, scope.clone(), 3, 7).expect("local preview");
            let remote_preview =
                futures::executor::block_on(preview_parquet_data_from_random_access(
                    &remote,
                    Arc::new(reader.clone()),
                    scope.clone(),
                    3,
                    7,
                ))
                .expect("random-access preview");
            let remote_json = inspection::preview_json(&remote_preview);
            let columns = remote_json["columns"].as_array().expect("preview columns");
            for row in remote_json["rows"].as_array().expect("preview rows") {
                assert_eq!(
                    row.as_array().expect("preview row").len(),
                    columns.len(),
                    "random-access {scope:?} row width must match its columns"
                );
            }
            assert_eq!(
                remote_json,
                inspection::preview_json(&local_preview),
                "random-access {scope:?} must match local Preview"
            );
        }
    }

    #[test]
    fn random_access_page_detail_matches_the_local_live_read_projection() {
        #[derive(Clone)]
        struct MemoryReader(bytes::Bytes);

        impl ParquetRandomAccess for MemoryReader {
            fn len(&self) -> u64 {
                self.0.len() as u64
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    let start = usize::try_from(range.start)
                        .map_err(|_| "range start is not addressable".to_owned())?;
                    let end = usize::try_from(range.end)
                        .map_err(|_| "range end is not addressable".to_owned())?;
                    self.0
                        .get(start..end)
                        .map(bytes::Bytes::copy_from_slice)
                        .ok_or_else(|| "range is outside the fixture".to_owned())
                })
            }
        }

        let path = parquet_fixture();
        let reader = MemoryReader(
            std::fs::read(&path)
                .expect("read the checked-in fixture")
                .into(),
        );
        let policy = ParquetOpenBudget::default();
        let (local, _) = inspect_parquet_file_with_policy(&path, 76, &policy)
            .expect("local fixture should open");
        let (remote, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: "prisena-demo.parquet".to_owned(),
                source_path: "s3://warehouse/tables/prisena-demo.parquet".to_owned(),
                source_revision: "remote-revision.detail-fixture".to_owned(),
                modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
            },
            77,
            &policy,
        ))
        .expect("random-access fixture should open");
        let page_window = serde_json::to_value(
            get_parquet_pages(&remote, 0, 0, 0, 500).expect("retained Page inventory"),
        )
        .expect("serialize Page inventory");
        let page = page_window["items"]
            .as_array()
            .and_then(|pages| pages.iter().find(|page| page["previewAvailable"] == true))
            .and_then(|page| page["ordinal"].as_u64())
            .and_then(|ordinal| usize::try_from(ordinal).ok())
            .expect("fixture should have a readable data Page");

        let local_detail =
            inspect_parquet_page_detail(&local, 0, 0, page).expect("local Page Detail");
        let remote_detail = futures::executor::block_on(
            inspect_parquet_page_detail_from_random_access(&remote, Arc::new(reader), 0, 0, page),
        )
        .expect("random-access Page Detail");
        assert!(matches!(
            &local_detail.header.fields,
            PageHeaderFields::Recorded { fields } if !fields.is_empty()
        ));
        assert_eq!(
            serde_json::to_value(remote_detail).unwrap(),
            serde_json::to_value(local_detail).unwrap()
        );
    }

    #[test]
    fn single_random_access_range_preserves_reader_owner_through_last_alias() {
        struct Owner {
            bytes: Vec<u8>,
            drops: Arc<AtomicU64>,
        }
        impl AsRef<[u8]> for Owner {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        impl Drop for Owner {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::AcqRel);
            }
        }
        struct Reader {
            range: std::ops::Range<u64>,
            bytes: std::sync::Mutex<Option<Bytes>>,
        }
        impl ParquetRandomAccess for Reader {
            fn len(&self) -> u64 {
                self.range.end
            }

            fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
                Box::pin(async move {
                    assert_eq!(range, self.range);
                    Ok(self.bytes.lock().unwrap().take().expect("one source read"))
                })
            }
        }

        for length in [16, REMOTE_METADATA_RANGE_BYTES as usize] {
            let drops = Arc::new(AtomicU64::new(0));
            let original = Bytes::from_owner(Owner {
                bytes: vec![42; length],
                drops: Arc::clone(&drops),
            });
            let pointer = original.as_ptr();
            let range = 7..7 + length as u64;
            let reader = Reader {
                range: range.clone(),
                bytes: std::sync::Mutex::new(Some(original)),
            };
            let bytes = futures::executor::block_on(read_random_access_range(&reader, range))
                .expect("one complete reader-owned range");
            assert_eq!(bytes.len(), length);
            assert_eq!(bytes.as_ptr(), pointer);
            let clone = bytes.clone();
            let slice = clone.slice(1..length - 1);
            assert_eq!(clone.as_ptr(), pointer);
            assert_eq!(slice.as_ptr(), pointer.wrapping_add(1));
            assert_eq!(slice.len(), length - 2);
            assert_eq!(slice[0], 42);
            drop(reader);
            drop(bytes);
            assert_eq!(drops.load(Ordering::Acquire), 0);
            drop(clone);
            assert_eq!(drops.load(Ordering::Acquire), 0);
            drop(slice);
            assert_eq!(drops.load(Ordering::Acquire), 1);
        }
    }

    /// A Parquet file held in memory, read through the random-access interface
    /// the Worker's readers implement, counting the bytes each read takes.
    struct CountedMemory {
        bytes: bytes::Bytes,
        read: AtomicU64,
    }

    impl ParquetRandomAccess for CountedMemory {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
            Box::pin(async move {
                self.read
                    .fetch_add(range.end.saturating_sub(range.start), Ordering::AcqRel);
                let start = usize::try_from(range.start)
                    .map_err(|_| "range start is not addressable".to_owned())?;
                let end = usize::try_from(range.end)
                    .map_err(|_| "range end is not addressable".to_owned())?;
                self.bytes
                    .get(start..end)
                    .map(bytes::Bytes::copy_from_slice)
                    .ok_or_else(|| "range is outside the fixture".to_owned())
            })
        }
    }

    /// Open `bytes` as a remote Session does, through the random-access reader.
    fn memory_subject(bytes: Vec<u8>) -> (Arc<CountedMemory>, ParquetSubject) {
        let reader = Arc::new(CountedMemory {
            bytes: bytes.into(),
            read: AtomicU64::new(0),
        });
        let (subject, _) = futures::executor::block_on(inspect_parquet_file_from_random_access(
            reader.as_ref(),
            RemoteParquetOverviewProvenance {
                source_name: "paged.parquet".to_owned(),
                source_path: "s3://warehouse/tables/paged.parquet".to_owned(),
                source_revision: "remote-revision.paged".to_owned(),
                modified_at: "2015-10-21T07:28:00.000Z".to_owned(),
            },
            90,
            &ParquetOpenBudget::default(),
        ))
        .expect("the in-memory fixture should open");
        (reader, subject)
    }

    /// One nullable text column of 12,000 rows written as Data Page V1 Pages of
    /// about 48 KiB each under `compression`, most several windows long.
    /// The writer splits Pages by their encoded size, so the codec changes no
    /// Page boundary.
    fn paged_text_fixture(compression: Compression) -> Vec<u8> {
        let schema = Arc::new(Schema::new(vec![Field::new("note", DataType::Utf8, true)]));
        let values = datafusion::arrow::array::StringArray::from_iter((0..12_000_u32).map(|row| {
            let hash = u64::from(row).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            (row % 17 != 0)
                .then(|| format!("row {row:06} · {hash:016x}{:016x}", hash.rotate_left(29)))
        }));
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)]).unwrap();
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_1_0)
            .set_compression(compression)
            .set_dictionary_enabled(false)
            .set_encoding(Encoding::PLAIN)
            .set_data_page_size_limit(48 * 1_024)
            .set_write_batch_size(64)
            .build();
        let mut writer = ArrowWriter::try_new(Vec::new(), schema, Some(properties)).unwrap();
        writer.write(&batch).unwrap();
        writer.into_inner().unwrap()
    }

    fn window(
        subject: &ParquetSubject,
        reader: &Arc<CountedMemory>,
        page: usize,
        view: ParquetPageByteView,
        window: u64,
    ) -> CommandResult<ParquetPageWindow> {
        futures::executor::block_on(read_parquet_page_window_from_random_access(
            subject,
            reader.clone(),
            0,
            0,
            page,
            view,
            window,
        ))
    }

    /// Every window of one view, in order, joined.
    fn whole_view(
        subject: &ParquetSubject,
        reader: &Arc<CountedMemory>,
        page: usize,
        view: ParquetPageByteView,
    ) -> (u64, Vec<u8>) {
        let first = window(subject, reader, page, view, 0).expect("the first window reads");
        let length = first.length;
        let mut joined = first.bytes.to_vec();
        for ordinal in 1..prisena_model::document::byte_window_count(length) {
            let next = window(subject, reader, page, view, ordinal).expect("every window reads");
            assert_eq!(next.length, length, "every window states the same view");
            joined.extend_from_slice(&next.bytes);
        }
        (length, joined)
    }

    #[test]
    fn page_windows_join_into_the_pages_exact_stored_bytes() {
        let file = paged_text_fixture(Compression::SNAPPY);
        let (reader, subject) = memory_subject(file.clone());
        let pages = get_parquet_pages(&subject, 0, 0, 0, 500).unwrap().items;
        assert!(
            pages
                .iter()
                .filter(|page| page.header_bytes + page.compressed_bytes > 2 * BYTE_WINDOW_BYTES)
                .count()
                >= 3,
            "the fixture needs several Pages of several windows"
        );
        for page in &pages {
            let start = page.offset as usize;
            let stored = (page.header_bytes + page.compressed_bytes) as usize;
            assert_eq!(
                parquet_page_stored_extent(&subject, 0, 0, page.ordinal).unwrap(),
                (page.offset, stored as u64)
            );
            let (length, joined) =
                whole_view(&subject, &reader, page.ordinal, ParquetPageByteView::Stored);
            assert_eq!(length, stored as u64);
            assert_eq!(
                joined,
                file[start..start + stored],
                "header first, then the stored payload"
            );
            // The last window holds only what remains; there is none after it.
            let count = prisena_model::document::byte_window_count(length);
            let last = window(
                &subject,
                &reader,
                page.ordinal,
                ParquetPageByteView::Stored,
                count - 1,
            )
            .unwrap();
            assert_eq!(
                last.bytes.len() as u64,
                length - (count - 1) * BYTE_WINDOW_BYTES
            );
            let past = window(
                &subject,
                &reader,
                page.ordinal,
                ParquetPageByteView::Stored,
                count,
            )
            .unwrap_err();
            assert!(past.contains("outside"), "{past}");
            assert!(
                window(
                    &subject,
                    &reader,
                    page.ordinal,
                    ParquetPageByteView::Stored,
                    u64::MAX
                )
                .is_err(),
                "a window past any grid is refused, never wrapped"
            );
        }
        // A Page the Column Chunk does not hold has no windows.
        assert!(
            window(
                &subject,
                &reader,
                pages.len(),
                ParquetPageByteView::Stored,
                0
            )
            .is_err()
        );
    }

    #[test]
    fn decoded_windows_join_into_the_payload_the_codec_decodes() {
        // The same rows stored plain: its Pages' stored payloads are what the
        // compressed file's Pages decode to.
        let plain = paged_text_fixture(Compression::UNCOMPRESSED);
        let (_, plain_subject) = memory_subject(plain.clone());
        let plain_pages = get_parquet_pages(&plain_subject, 0, 0, 0, 500)
            .unwrap()
            .items;
        let (reader, subject) = memory_subject(paged_text_fixture(Compression::SNAPPY));
        let pages = get_parquet_pages(&subject, 0, 0, 0, 500).unwrap().items;
        assert_eq!(pages.len(), plain_pages.len());
        for (page, twin) in pages.iter().zip(&plain_pages) {
            let payload = (twin.offset + twin.header_bytes) as usize;
            let expected = &plain[payload..payload + twin.compressed_bytes as usize];
            let (length, joined) = whole_view(
                &subject,
                &reader,
                page.ordinal,
                ParquetPageByteView::Decoded,
            );
            assert_eq!(length, page.uncompressed_bytes);
            assert_eq!(
                joined, expected,
                "decoded Page {} matches its plain twin",
                page.ordinal
            );

            // The detail read states the same payload's first window, and the
            // stored view's first window from the header's first byte.
            let detail =
                futures::executor::block_on(inspect_parquet_page_detail_from_random_access(
                    &subject,
                    reader.clone(),
                    0,
                    0,
                    page.ordinal,
                ))
                .unwrap();
            assert!(detail.storage.compression_applied);
            let PageDecodedPayload::Available {
                length: decoded,
                first_window,
            } = &detail.decoded_payload
            else {
                panic!("a compressed Data Page's payload decodes");
            };
            assert_eq!(*decoded, length);
            assert_eq!(
                first_window[..],
                joined[..length.min(BYTE_WINDOW_BYTES) as usize]
            );
            assert_eq!(
                detail.storage.on_disk_first_window.len() as u64,
                (page.header_bytes + page.compressed_bytes).min(BYTE_WINDOW_BYTES)
            );
            // Its sections partition exactly that payload.
            let sections = &detail.layout.sections;
            assert_eq!(sections.first().unwrap().decompressed_offset, 0);
            let last = sections.last().unwrap();
            assert_eq!(last.decompressed_offset + last.byte_length, length);
        }
    }

    #[test]
    fn dictionary_and_data_pages_decode_their_own_payloads_alone() {
        let fixture = std::fs::read(parquet_fixture()).expect("read the checked-in fixture");
        let (reader, subject) = memory_subject(fixture);
        let pages = get_parquet_pages(&subject, 0, 0, 0, 500).unwrap().items;
        let dictionary = pages
            .iter()
            .find(|page| page.kind == ParquetPageKind::Dictionary)
            .expect("the fixture has a dictionary");
        let data = pages
            .iter()
            .find(|page| page.kind != ParquetPageKind::Dictionary)
            .expect("the fixture has a Data Page");
        for page in [dictionary, data] {
            let detail =
                futures::executor::block_on(inspect_parquet_page_detail_from_random_access(
                    &subject,
                    reader.clone(),
                    0,
                    0,
                    page.ordinal,
                ))
                .unwrap();
            let PageDecodedPayload::Available {
                length,
                first_window,
            } = &detail.decoded_payload
            else {
                panic!("Page {} decodes", page.ordinal);
            };
            let read = reader.read.load(Ordering::Acquire);
            let (decoded, joined) = whole_view(
                &subject,
                &reader,
                page.ordinal,
                ParquetPageByteView::Decoded,
            );
            assert_eq!(
                (decoded, &joined[..first_window.len()]),
                (*length, &first_window[..])
            );
            // A decoded window reads the Page alone, never its dictionary.
            let windows = prisena_model::document::byte_window_count(decoded);
            assert!(
                reader.read.load(Ordering::Acquire) - read
                    <= windows * (page.header_bytes + page.compressed_bytes),
                "Page {} read only itself",
                page.ordinal
            );
        }
    }

    #[test]
    fn a_page_past_the_decode_limit_is_browsed_as_stored_and_never_read_whole() {
        // Nine incompressible values of one MiB in one Page: past the 8 MiB
        // Page Detail limit.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let values = (0..9)
            .map(|_| {
                (0..1_024 * 1_024)
                    .map(|_| {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        state as u8
                    })
                    .collect::<Vec<u8>>()
            })
            .collect::<Vec<_>>();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "blob",
            DataType::Binary,
            false,
        )]));
        let column = datafusion::arrow::array::BinaryArray::from_iter_values(values.iter());
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(column)]).unwrap();
        let properties = WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(datafusion::parquet::file::properties::EnabledStatistics::None)
            .set_data_page_size_limit(32 * 1_024 * 1_024)
            .set_write_batch_size(16)
            .build();
        let mut writer = ArrowWriter::try_new(Vec::new(), schema, Some(properties)).unwrap();
        writer.write(&batch).unwrap();
        let file = writer.into_inner().unwrap();
        let (reader, subject) = memory_subject(file.clone());
        let page = get_parquet_pages(&subject, 0, 0, 0, 500)
            .unwrap()
            .items
            .into_iter()
            .find(|page| page.compressed_bytes > 8 * 1_024 * 1_024)
            .expect("one Page holds every value");

        let before = reader.read.load(Ordering::Acquire);
        let detail = futures::executor::block_on(inspect_parquet_page_detail_from_random_access(
            &subject,
            reader.clone(),
            0,
            0,
            page.ordinal,
        ))
        .expect("a large Page's detail reads its header and first bytes");
        assert!(
            reader.read.load(Ordering::Acquire) - before < 256 * 1_024,
            "the detail read never reads a Page past the decode limit whole"
        );
        assert!(matches!(
            &detail.decoded_payload,
            PageDecodedPayload::Unavailable { message } if message.contains("at most 8388608 bytes")
        ));
        assert!(matches!(
            &detail.decoded_entries,
            PageDecodedEntries::Unavailable {
                code: "pageDetailPayloadTooLarge",
                ..
            }
        ));
        let start = page.offset as usize;
        let length = page.header_bytes + page.compressed_bytes;
        assert_eq!(
            detail.storage.on_disk_first_window,
            file[start..start + BYTE_WINDOW_BYTES as usize]
        );
        // Its first, a middle and its last window are the file's own bytes.
        let count = prisena_model::document::byte_window_count(length);
        for ordinal in [0, count / 2, count - 1] {
            let read = window(
                &subject,
                &reader,
                page.ordinal,
                ParquetPageByteView::Stored,
                ordinal,
            )
            .unwrap();
            let first = start + (ordinal * BYTE_WINDOW_BYTES) as usize;
            assert_eq!(read.bytes, file[first..first + read.bytes.len()]);
            assert_eq!(read.length, length);
        }
        let refused = window(
            &subject,
            &reader,
            page.ordinal,
            ParquetPageByteView::Decoded,
            0,
        )
        .unwrap_err();
        assert!(refused.contains("at most 8388608 bytes"), "{refused}");
    }
}

#[cfg(test)]
mod captured_copy_open_measurements {
    use super::*;
    use std::os::unix::fs::FileExt;

    /// A local file at the remote Open seam. Counts every delivered byte,
    /// including repeated/overlapping footer, index and 1 MiB read-ahead reads.
    struct CountedFile {
        file: File,
        length: u64,
        bytes: AtomicU64,
        requests: AtomicU64,
        cap: Option<u64>,
    }

    impl CountedFile {
        fn open(path: &Path, cap: Option<u64>) -> Self {
            let file = File::open(path).expect("generate the M1 fixtures first");
            Self {
                length: file.metadata().unwrap().len(),
                file,
                bytes: AtomicU64::new(0),
                requests: AtomicU64::new(0),
                cap,
            }
        }
    }

    impl ParquetRandomAccess for CountedFile {
        fn len(&self) -> u64 {
            self.length
        }

        fn read_range(&self, range: std::ops::Range<u64>) -> ParquetRangeFuture<'_> {
            Box::pin(async move {
                let length = range
                    .end
                    .checked_sub(range.start)
                    .filter(|_| range.end <= self.length)
                    .ok_or_else(|| "measurement range outside fixture".to_owned())?;
                if self
                    .cap
                    .is_some_and(|cap| self.bytes.load(Ordering::Acquire) + length > cap)
                {
                    return Err("measurement source-byte cap".into());
                }
                let mut bytes = vec![0; usize::try_from(length).unwrap()];
                self.file
                    .read_exact_at(&mut bytes, range.start)
                    .map_err(|_| "measurement file read failed".to_owned())?;
                self.requests.fetch_add(1, Ordering::AcqRel);
                self.bytes.fetch_add(length, Ordering::AcqRel);
                Ok(bytes.into())
            })
        }
    }

    fn capture(reader: &CountedFile) -> CommandResult<(ParquetSubject, ParquetOverview)> {
        futures::executor::block_on(inspect_parquet_file_from_random_access(
            reader,
            RemoteParquetOverviewProvenance {
                source_name: "measurement.parquet".into(),
                source_path: "s3://example.invalid/measurement.parquet".into(),
                source_revision: "remote-revision.measurement".into(),
                modified_at: "2026-10-31T00:00:00Z".into(),
            },
            0,
            &ParquetOpenBudget::default(),
        ))
    }

    fn plain_pages(path: &Path, page_bytes: usize, blocks: i64) {
        // These named deterministic fixtures are shared by repeated local
        // measurements. Reuse them instead of rewriting hundreds of MiB.
        if path.is_file() {
            return;
        }
        use datafusion::arrow::{
            array::Int64Array,
            datatypes::{DataType, Field, Schema},
            record_batch::RecordBatch,
        };
        use datafusion::parquet::{
            arrow::ArrowWriter,
            basic::{Compression, Encoding},
            file::properties::WriterProperties,
        };
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int64,
            false,
        )]));
        let properties = WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_encoding(Encoding::PLAIN)
            .set_data_page_size_limit(page_bytes)
            .set_data_page_row_count_limit(usize::MAX)
            .set_max_row_group_row_count(Some(4 * 1024 * 1024))
            .build();
        let mut writer = ArrowWriter::try_new(
            File::create(path).unwrap(),
            schema.clone(),
            Some(properties),
        )
        .unwrap();
        for block in 0..blocks {
            let batch = RecordBatch::try_new(
                schema.clone(),
                vec![Arc::new(Int64Array::from_iter_values(
                    (0..65_536_i64).map(|row| block * 65_536 + row),
                ))],
            )
            .unwrap();
            writer.write(&batch).unwrap();
        }
        writer.close().unwrap();
    }

    /// B-R29 / M1 and #1257. Test fixture sizes are measurements, not new
    /// application limits. The test writes its plain Int64 fixtures (about
    /// 1.1 GiB in all) under `target/m1-remote-open-measurement/fixtures` and
    /// reuses them; run it with --ignored --nocapture. No server, container or
    /// network is used. This measures remote Open with
    /// ParquetOpenBudget::default(). Captured copies use the local descriptor
    /// path, whose Page-header reads are smaller. Application Open budgets are
    /// frozen and truncated by the Session allowance; optional-index fallback
    /// can change the read count.
    #[test]
    #[ignore = "M1 source-byte measurement; writes about 1.1 GiB of fixtures"]
    fn measure_remote_open_source_bytes() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fixtures = root.join("target/m1-remote-open-measurement/fixtures");
        std::fs::create_dir_all(&fixtures).unwrap();
        let one_mib_pages = fixtures.join("1mib-pages.parquet");
        plain_pages(&one_mib_pages, 1024 * 1024, 512);
        let small_pages = fixtures.join("64kib-pages.parquet");
        plain_pages(&small_pages, 64 * 1024, 512);
        let joined_pages = fixtures.join("32kib-pages.parquet");
        plain_pages(&joined_pages, 32 * 1024, 512);
        let large = fixtures.join("8mib-pages.parquet");
        plain_pages(&large, 8 * 1024 * 1024, 64);
        // A 513 MiB plain payload crosses the existing source-byte budget.
        // This fixture size is a probe, not a new application limit (D8).
        let boundary = fixtures.join("512mib-boundary.parquet");
        plain_pages(&boundary, 1024 * 1024, 1026);
        let cap = prisena_model::RemoteReadBudgetPolicy::default()
            .operations
            .parquet_open
            .source_bytes;
        // ADR-0242's existing parquetOpen bound; this test introduces no cap.
        assert_eq!(cap, 512 * 1024 * 1024);
        println!(
            "| Fixture | File bytes | Pages | Source bytes | Source/file | Requests | File ≤512 MiB | Capped outcome |"
        );
        println!("| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |");
        for (label, path) in [
            ("demo", root.join("test-data/prisena-demo.parquet")),
            ("256 MiB payload / 1 MiB pages", one_mib_pages),
            // 65,536-byte bodies plus a header: each just over the join limit.
            ("256 MiB payload / 64 KiB pages, one read each", small_pages),
            ("256 MiB payload / 32 KiB pages, joined", joined_pages),
            ("8 MiB pages (uncompressed)", large),
            ("513 MiB payload / 1 MiB pages", boundary.clone()),
        ] {
            let reader = CountedFile::open(&path, None);
            let (subject, _) =
                capture(&reader).expect("uncapped remote Open should capture the fixture");
            let bytes = reader.bytes.load(Ordering::Acquire);
            assert_eq!(subject.metadata_source_read_bytes(), bytes);
            let capped = CountedFile::open(&path, Some(cap));
            let outcome = capture(&capped);
            assert!(capped.bytes.load(Ordering::Acquire) <= cap);
            assert_eq!(outcome.is_ok(), bytes <= cap);
            if path == boundary {
                // #1257: a file larger than the Open allowance still opens,
                // because the scan reads Page-header windows, not Page bodies.
                assert!(reader.length > cap && outcome.is_ok());
            }
            println!(
                "| {label} | {} | {} | {bytes} | {:.4} | {} | {} | {} |",
                reader.length,
                subject.structure_counts().pages,
                bytes as f64 / reader.length as f64,
                reader.requests.load(Ordering::Acquire),
                if reader.length <= cap { "yes" } else { "no" },
                if outcome.is_ok() {
                    "complete"
                } else {
                    "source-byte cap"
                }
            );
        }
    }
}
