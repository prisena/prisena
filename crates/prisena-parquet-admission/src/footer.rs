//! A zero-tree Compact walk of FileMetaData and its known nested shapes.
//!
//! The field table follows parquet 59.3.0's file/metadata/thrift module,
//! basic logical-type declarations and optional encryption declarations.
//! Successful protocol/shape preflight does NOT admit metadata materialization,
//! schema conversion, Page decompression, Arrow rows or checkpoint semantics.

use std::fmt;

#[cfg(feature = "physical")]
#[path = "footer_capture.rs"]
mod capture;
#[cfg(feature = "physical")]
pub(crate) use capture::{Capture as FooterCapture, ChunkRecord, RowRecord, SchemaRecord};

#[cfg(feature = "metadata-admission")]
#[path = "footer_schema.rs"]
mod schema;
#[cfg(feature = "metadata-admission")]
pub use schema::{FooterSchemaStats, MAX_METADATA_SCHEMA_DEPTH};
#[cfg(feature = "metadata-admission")]
#[path = "footer_metadata.rs"]
mod metadata;
#[cfg(feature = "metadata-admission")]
pub use metadata::FooterMetadataStats;

const HARD_DEPTH: usize = 32;
const HARD_FIELDS_PER_STRUCT: usize = 128;
const CHECKPOINT_STEPS: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FooterLimit {
    InputBytes,
    Depth,
    FieldsPerStruct,
    Fields,
    ContainerItems,
    TotalContainerItems,
    BinaryBytes,
    TotalBinaryBytes,
    WorkSteps,
    SchemaElements,
    RowGroups,
    ColumnsPerRowGroup,
    ColumnChunks,
    Rows,
    ColumnValues,
}

/// Neutral preflight's conservative table-metadata profile may only be narrowed.
/// A separate crate-private physical Hudi profile selects its own fixed ceilings.
/// Neither is the default Parquet product's policy or a decoder/RSS bound.
/// Zero limits are meaningful, including zero rows/values and root depth zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FooterLimits {
    pub max_input_bytes: usize,
    /// Root FileMetaData is depth zero. Every nested struct/list/set/map adds one.
    pub max_depth: usize,
    pub max_fields_per_struct: usize,
    pub max_fields: usize,
    pub max_container_items: usize,
    /// Lists/sets count elements; maps count key/value pairs.
    pub max_total_container_items: usize,
    pub max_binary_bytes: usize,
    pub max_total_binary_bytes: usize,
    pub max_work_steps: usize,
    pub max_schema_elements: usize,
    pub max_row_groups: usize,
    pub max_columns_per_row_group: usize,
    pub max_column_chunks: usize,
    /// Root and individual Row Group declarations are bounded independently.
    /// Their sum/equality is a later semantic check, not asserted here.
    pub max_rows: u64,
    /// One ColumnMetaData.num_values declaration, not the sum across columns.
    pub max_column_values: u64,
}
impl Default for FooterLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 256 * 1024,
            max_depth: HARD_DEPTH,
            max_fields_per_struct: HARD_FIELDS_PER_STRUCT,
            max_fields: 65_536,
            max_container_items: 16_384,
            max_total_container_items: 65_536,
            max_binary_bytes: 64 * 1024,
            max_total_binary_bytes: 256 * 1024,
            max_work_steps: 8 * 1024 * 1024,
            max_schema_elements: 2048,
            max_row_groups: 32,
            max_columns_per_row_group: 512,
            max_column_chunks: 16_384,
            max_rows: 16_384,
            max_column_values: 262_144,
        }
    }
}

/// Counts of wire declarations observed by the walk, never decoded rows,
/// materialized metadata capacity, allocation measurements or source I/O.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FooterStats {
    pub input_bytes: usize,
    pub structs: usize,
    pub fields: usize,
    pub container_items: usize,
    pub max_container_items: usize,
    pub binary_values: usize,
    pub binary_bytes: usize,
    /// UTF-8 bytes of known text fields, also included in binary_bytes.
    pub text_bytes: usize,
    pub depth: usize,
    pub work_steps: usize,
    pub schema_elements: usize,
    pub row_groups: usize,
    pub column_chunks: usize,
    pub declared_rows: u64,
    pub row_group_rows: u64,
    pub column_values: u64,
    pub max_column_values: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FooterSyntax {
    UnexpectedEnd,
    TrailingInput,
    InvalidType,
    WrongFieldType,
    WrongElementType,
    InvalidBoolean,
    InvalidContainerSize,
    IntegerOverflow,
    OverlongVarint,
    DuplicateField,
    MissingRequiredField,
    NegativeValue,
    InvalidUtf8,
    InvalidUnion,
    #[cfg(feature = "metadata-admission")]
    InvalidSchemaTopology,
    NonEmptyMarker,
    /// The physical-only closed profile refuses this otherwise bounded field.
    UnadmittedField,
}

/// Offsets and fixed classifications only; no source excerpts or allocations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FooterError<E> {
    InvalidPolicy { axis: FooterLimit },
    Limit { axis: FooterLimit, offset: usize },
    Syntax { kind: FooterSyntax, offset: usize },
    Interrupted(E),
}
impl<E> FooterError<E> {
    pub fn into_interrupted(self) -> Result<E, Self> {
        match self {
            Self::Interrupted(error) => Ok(error),
            error => Err(error),
        }
    }
}
impl<E: fmt::Display> fmt::Display for FooterError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPolicy { axis } => {
                write!(f, "Parquet footer {axis:?} policy exceeds its ceiling")
            }
            Self::Limit { axis, offset } => {
                write!(f, "Parquet footer {axis:?} limit at byte {offset}")
            }
            Self::Syntax { kind, offset } => {
                write!(f, "Invalid Parquet footer {kind:?} at byte {offset}")
            }
            Self::Interrupted(error) => write!(f, "Parquet footer preflight interrupted: {error}"),
        }
    }
}
impl<E: fmt::Debug + fmt::Display> std::error::Error for FooterError<E> {}

/// Walk exactly one complete Compact FileMetaData body (without PAR1/tail).
/// Known fields check wire and list-element types even when empty. Unknown
/// fields are traversed with bounded work/depth and binary-safe strings; all
/// field IDs, including unknown/nonpositive IDs, participate in duplicate checks.
/// No tree, list or source buffer is allocated. Fixed duplicate-ID scratch is
/// bounded by 128 slots for each of at most 33 active struct depths. Known text
/// is validated in at most 64 KiB slices. Other loops check the caller within
/// 1024 charged steps, and on entry/exit; its original error is preserved.
///
/// Passing is not permission to call an upstream metadata/row constructor.
pub fn preflight_footer<E>(
    bytes: &[u8],
    limits: &FooterLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<FooterStats, FooterError<E>> {
    let mut parser = Parser {
        bytes,
        at: 0,
        limits,
        checkpoint,
        next_check: CHECKPOINT_STEPS,
        #[cfg(feature = "physical")]
        strict: false,
        #[cfg(feature = "physical")]
        capture: None,
        #[cfg(any(feature = "physical", feature = "metadata-admission"))]
        field_owner: NodeKind::Unknown,
        #[cfg(any(feature = "physical", feature = "metadata-admission"))]
        field_id: 0,
        #[cfg(feature = "physical")]
        field_boolean: false,
        #[cfg(feature = "metadata-admission")]
        schema: None,
        #[cfg(feature = "metadata-admission")]
        metadata: None,
        stats: FooterStats {
            input_bytes: bytes.len(),
            ..FooterStats::default()
        },
    };
    parser.check()?;
    validate_limits(limits)?;
    parser.bound(FooterLimit::InputBytes, bytes.len(), limits.max_input_bytes)?;
    parser.structure(NodeKind::File, 0)?;
    if parser.at != bytes.len() {
        return Err(parser.syntax(FooterSyntax::TrailingInput));
    }
    parser.check()?;
    Ok(parser.stats)
}

/// Adds allocation-free flattened schema geometry admission to the same Compact
/// preflight. It bounds the selected schema constructors' recursion and path
/// expansions; it does NOT admit a metadata materializer, statistics, Arrow,
/// source reads or rows. The caller still needs the full source-qualified
/// constructor allocation profile and its original prior-paid resources.
#[cfg(feature = "metadata-admission")]
pub fn preflight_footer_schema<E>(
    bytes: &[u8],
    limits: &FooterLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(FooterStats, FooterSchemaStats), FooterError<E>> {
    let (footer, schema, _) =
        preflight_metadata_profile(bytes, limits, checkpoint, false, &FooterLimits::default())?;
    Ok((footer, schema))
}

/// Source terms for the unencrypted, no-external-file, default-options59.3
/// materializer. Rejects unknown/crypto fields and incoherent column lists before
/// that constructor. Counts alone are NOT its full price, source authority or
/// permission to invoke it; original prior funding and complete error/temporary
/// source qualification remain required.
#[cfg(feature = "metadata-admission")]
pub fn preflight_footer_allocations<E>(
    bytes: &[u8],
    limits: &FooterLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(FooterStats, FooterSchemaStats, FooterMetadataStats), FooterError<E>> {
    let (footer, schema, metadata) =
        preflight_metadata_profile(bytes, limits, checkpoint, true, &FooterLimits::default())?;
    let metadata = metadata.ok_or(FooterError::Syntax {
        kind: FooterSyntax::UnadmittedField,
        offset: 0,
    })?;
    Ok((footer, schema, metadata))
}

/// Separate inspection metadata ceiling matching the widest existing Parquet
/// Open declarations. Row/value declarations do not authorize row materializing.
/// This does not raise the neutral table/physical preflight ceilings. Actual
/// source/account/constructor/semantic-depth gates remain independent.
#[cfg(feature = "metadata-admission")]
pub fn inspection_footer_ceiling() -> FooterLimits {
    const BODY: usize = 64 * 1024 * 1024;
    FooterLimits {
        max_input_bytes: BODY,
        max_depth: HARD_DEPTH,
        max_fields_per_struct: HARD_FIELDS_PER_STRUCT,
        // Every field/container item requires source bytes. The checkpointed
        // duplicate-field comparison costs at most128 tests per field.256 per
        // input byte bounds this walk's declared logical work, not CPU/RSS or a
        // wall deadline; the original live/deadline callback is still mandatory.
        max_fields: BODY,
        max_container_items: BODY,
        max_total_container_items: BODY,
        max_binary_bytes: BODY,
        max_total_binary_bytes: BODY,
        max_work_steps: BODY.saturating_mul(256),
        max_schema_elements: 8_192 + 1,
        max_row_groups: 16_384,
        max_columns_per_row_group: 8_192,
        max_column_chunks: 262_144,
        max_rows: i64::MAX as u64,
        max_column_values: i64::MAX as u64,
    }
}

/// Inspector-specific, no-heap allocation counters. The caller narrows this
/// separate ceiling to its frozen actual Parquet Open policy BEFORE source
/// read/construction; original128MiB resource/account limits are not enlarged.
/// Passing still is not permission to run a materializer: its complete selected
/// source/error/temporary profile, prior actual loans and final source fences
/// remain mandatory. Default/table/physical entrances keep their own ceilings.
#[cfg(feature = "metadata-admission")]
pub fn preflight_footer_inspection<E>(
    bytes: &[u8],
    limits: &FooterLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(FooterStats, FooterSchemaStats, FooterMetadataStats), FooterError<E>> {
    let (footer, schema, metadata) = preflight_metadata_profile(
        bytes,
        limits,
        checkpoint,
        true,
        &inspection_footer_ceiling(),
    )?;
    let metadata = metadata.ok_or(FooterError::Syntax {
        kind: FooterSyntax::UnadmittedField,
        offset: 0,
    })?;
    Ok((footer, schema, metadata))
}

#[cfg(feature = "metadata-admission")]
fn preflight_metadata_profile<E>(
    bytes: &[u8],
    limits: &FooterLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
    with_allocations: bool,
    ceiling: &FooterLimits,
) -> Result<(FooterStats, FooterSchemaStats, Option<FooterMetadataStats>), FooterError<E>> {
    let mut parser = Parser {
        bytes,
        at: 0,
        limits,
        checkpoint,
        next_check: CHECKPOINT_STEPS,
        #[cfg(feature = "physical")]
        strict: false,
        #[cfg(feature = "physical")]
        capture: None,
        field_owner: NodeKind::Unknown,
        field_id: 0,
        #[cfg(feature = "physical")]
        field_boolean: false,
        schema: Some(schema::SchemaTracker::new()),
        metadata: with_allocations.then(metadata::MetadataTracker::new),
        stats: FooterStats {
            input_bytes: bytes.len(),
            ..FooterStats::default()
        },
    };
    parser.check()?;
    validate_limits_against(limits, ceiling)?;
    parser.bound(FooterLimit::InputBytes, bytes.len(), limits.max_input_bytes)?;
    parser.structure(NodeKind::File, 0)?;
    if parser.at != bytes.len() {
        return Err(parser.syntax(FooterSyntax::TrailingInput));
    }
    parser.check()?;
    let schema = parser
        .schema
        .take()
        .and_then(schema::SchemaTracker::finish)
        .ok_or_else(|| parser.syntax(FooterSyntax::InvalidSchemaTopology))?;
    let metadata = match parser.metadata.take() {
        Some(tracker) => Some(
            tracker
                .finish()
                .ok_or_else(|| parser.syntax(FooterSyntax::UnadmittedField))?,
        ),
        None => None,
    };
    Ok((parser.stats, schema, metadata))
}

fn validate_limits<E>(limits: &FooterLimits) -> Result<(), FooterError<E>> {
    validate_limits_against(limits, &FooterLimits::default())
}
fn validate_limits_against<E>(
    limits: &FooterLimits,
    cap: &FooterLimits,
) -> Result<(), FooterError<E>> {
    macro_rules! ceiling {
        ($($field:ident => $axis:ident),+ $(,)?) => {$(
            if limits.$field > cap.$field {
                return Err(FooterError::InvalidPolicy { axis: FooterLimit::$axis });
            }
        )+};
    }
    ceiling!(
        max_input_bytes => InputBytes, max_depth => Depth,
        max_fields_per_struct => FieldsPerStruct, max_fields => Fields,
        max_container_items => ContainerItems, max_total_container_items => TotalContainerItems,
        max_binary_bytes => BinaryBytes, max_total_binary_bytes => TotalBinaryBytes,
        max_work_steps => WorkSteps, max_schema_elements => SchemaElements,
        max_row_groups => RowGroups, max_columns_per_row_group => ColumnsPerRowGroup,
        max_column_chunks => ColumnChunks, max_rows => Rows, max_column_values => ColumnValues,
    );
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Wire {
    Bool,
    Byte,
    I16,
    I32,
    I64,
    Double,
    Binary,
    List,
    Set,
    Map,
    Struct,
    Uuid,
}
#[derive(Clone, Copy)]
enum NodeKind {
    Unknown,
    Empty,
    File,
    SchemaElement,
    RowGroup,
    ColumnChunk,
    ColumnMetadata,
    KeyValue,
    Statistics,
    SizeStatistics,
    GeoStatistics,
    BoundingBox,
    SortingColumn,
    PageEncodingStats,
    ColumnOrder,
    LogicalType,
    TimeUnit,
    Decimal,
    Timestamp,
    Integer,
    Variant,
    Geometry,
    Geography,
    EncryptionAlgorithm,
    Aes,
    ColumnCrypto,
    ColumnKey,
    #[cfg(feature = "physical")]
    PageHeader,
    #[cfg(feature = "physical")]
    DataPage,
    #[cfg(feature = "physical")]
    DataPageV2,
    #[cfg(feature = "physical")]
    DictionaryPage,
}
#[derive(Clone, Copy)]
enum Element {
    I32,
    NonNegativeI64,
    Text,
    Struct(NodeKind),
}
#[derive(Clone, Copy)]
enum ListRole {
    General,
    Schema,
    RowGroups,
    Columns,
}
#[derive(Clone, Copy)]
enum Spec {
    Bool,
    Byte,
    I32,
    NonNegativeI16,
    NonNegativeI32,
    SchemaChildren,
    NonNegativeI64,
    FileRows,
    GroupRows,
    ColumnValues,
    Double,
    Binary,
    Text,
    Struct(NodeKind),
    List(Element, ListRole),
}
impl NodeKind {
    fn union(self) -> bool {
        matches!(
            self,
            Self::ColumnOrder
                | Self::LogicalType
                | Self::TimeUnit
                | Self::EncryptionAlgorithm
                | Self::ColumnCrypto
        )
    }
    fn required(self) -> u32 {
        match self {
            Self::File => bits(&[1, 2, 3, 4]),
            Self::SchemaElement => bits(&[4]),
            Self::RowGroup | Self::SortingColumn | Self::PageEncodingStats => bits(&[1, 2, 3]),
            Self::ColumnChunk => bits(&[2]),
            Self::ColumnMetadata => bits(&[1, 2, 3, 4, 5, 6, 7, 9]),
            Self::KeyValue | Self::ColumnKey => bits(&[1]),
            Self::BoundingBox => bits(&[1, 2, 3, 4]),
            Self::Decimal | Self::Timestamp | Self::Integer => bits(&[1, 2]),
            #[cfg(feature = "physical")]
            Self::PageHeader => bits(&[1, 2, 3]),
            #[cfg(feature = "physical")]
            Self::DataPage => bits(&[1, 2, 3, 4]),
            #[cfg(feature = "physical")]
            Self::DataPageV2 => bits(&[1, 2, 3, 4, 5, 6]),
            #[cfg(feature = "physical")]
            Self::DictionaryPage => bits(&[1, 2]),
            _ => 0,
        }
    }
}
fn bits(ids: &[u32]) -> u32 {
    ids.iter().fold(0, |mask, id| mask | (1 << id))
}

// Schema-directed wire shapes from the exact parquet 59.3.0 reader/IDL mirrors.
// Unknown IDs still receive the full generic Compact walk, never raw skipping.
fn known(schema: NodeKind, id: i16) -> Option<Spec> {
    use Element::{NonNegativeI64 as ENonNegativeI64, Text as EText};
    use ListRole::{Columns, General, RowGroups};
    use NodeKind::*;
    use Spec::*;
    Some(match (schema, id) {
        (File, 1) => NonNegativeI32,
        (File, 2) => List(Element::Struct(SchemaElement), ListRole::Schema),
        (File, 3) => FileRows,
        (File, 4) => List(Element::Struct(RowGroup), RowGroups),
        (File, 5) => List(Element::Struct(KeyValue), General),
        (File, 6) => Text,
        (File, 7) => List(Element::Struct(ColumnOrder), General),
        (File, 8) => Struct(EncryptionAlgorithm),
        (File, 9) => Binary,
        (SchemaElement, 1 | 2 | 3 | 6 | 8) => NonNegativeI32,
        (SchemaElement, 5) => SchemaChildren,
        (SchemaElement, 4) => Text,
        (SchemaElement, 7 | 9) => I32,
        (SchemaElement, 10) => Struct(LogicalType),
        (RowGroup, 1) => List(Element::Struct(ColumnChunk), Columns),
        (RowGroup, 2 | 5 | 6) => NonNegativeI64,
        (RowGroup, 3) => GroupRows,
        (RowGroup, 4) => List(Element::Struct(SortingColumn), General),
        (RowGroup, 7) => NonNegativeI16,
        (ColumnChunk, 1) => Text,
        (ColumnChunk, 2 | 4 | 6) => NonNegativeI64,
        (ColumnChunk, 3) => Struct(ColumnMetadata),
        (ColumnChunk, 5 | 7) => NonNegativeI32,
        (ColumnChunk, 8) => Struct(ColumnCrypto),
        (ColumnChunk, 9) => Binary,
        (ColumnMetadata, 1 | 4) => NonNegativeI32,
        (ColumnMetadata, 2) => List(Element::I32, General),
        (ColumnMetadata, 3) => List(EText, General),
        (ColumnMetadata, 5) => ColumnValues,
        (ColumnMetadata, 6 | 7 | 9 | 10 | 11 | 14) => NonNegativeI64,
        (ColumnMetadata, 8) => List(Element::Struct(KeyValue), General),
        (ColumnMetadata, 12) => Struct(Statistics),
        (ColumnMetadata, 13) => List(Element::Struct(PageEncodingStats), General),
        (ColumnMetadata, 15) => NonNegativeI32,
        (ColumnMetadata, 16) => Struct(SizeStatistics),
        (ColumnMetadata, 17) => Struct(GeoStatistics),
        (KeyValue, 1 | 2) => Text,
        (Statistics, 1 | 2 | 5 | 6) => Binary,
        (Statistics, 3 | 4) => NonNegativeI64,
        (Statistics, 7 | 8) => Bool,
        (SizeStatistics, 1) => NonNegativeI64,
        (SizeStatistics, 2 | 3) => List(ENonNegativeI64, General),
        (GeoStatistics, 1) => Struct(BoundingBox),
        (GeoStatistics, 2) => List(Element::I32, General),
        (BoundingBox, 1..=8) => Double,
        (SortingColumn, 1) | (PageEncodingStats, 1..=3) => NonNegativeI32,
        (SortingColumn, 2 | 3) => Bool,
        (ColumnOrder, 1) | (TimeUnit, 1..=3) => Struct(Empty),
        (LogicalType, 1..=4 | 6 | 11..=15) => Struct(Empty),
        (LogicalType, 5) => Struct(Decimal),
        (LogicalType, 7 | 8) => Struct(Timestamp),
        (LogicalType, 10) => Struct(Integer),
        (LogicalType, 16) => Struct(Variant),
        (LogicalType, 17) => Struct(Geometry),
        (LogicalType, 18) => Struct(Geography),
        (Decimal, 1) => I32,
        (Decimal, 2) => NonNegativeI32,
        (Timestamp, 1) => Bool,
        (Timestamp, 2) => Struct(TimeUnit),
        (Integer, 1) | (Variant, 1) => Byte,
        (Integer, 2) => Bool,
        (Geometry, 1) | (Geography, 1) => Text,
        (Geography, 2) => NonNegativeI32,
        (EncryptionAlgorithm, 1 | 2) => Struct(Aes),
        (Aes, 1 | 2) => Binary,
        (Aes, 3) => Bool,
        (ColumnCrypto, 1) => Struct(Empty),
        (ColumnCrypto, 2) => Struct(ColumnKey),
        (ColumnKey, 1) => List(EText, General),
        (ColumnKey, 2) => Binary,
        #[cfg(feature = "physical")]
        (PageHeader, 1..=3) => NonNegativeI32,
        #[cfg(feature = "physical")]
        (PageHeader, 4) => I32,
        #[cfg(feature = "physical")]
        (PageHeader, 5) => Struct(DataPage),
        #[cfg(feature = "physical")]
        (PageHeader, 6) => Struct(Empty),
        #[cfg(feature = "physical")]
        (PageHeader, 7) => Struct(DictionaryPage),
        #[cfg(feature = "physical")]
        (PageHeader, 8) => Struct(DataPageV2),
        #[cfg(feature = "physical")]
        (DataPage, 1..=4) | (DataPageV2, 1..=6) | (DictionaryPage, 1 | 2) => NonNegativeI32,
        #[cfg(feature = "physical")]
        (DataPage, 5) | (DataPageV2, 8) => Struct(Statistics),
        #[cfg(feature = "physical")]
        (DataPageV2, 7) | (DictionaryPage, 3) => Bool,
        _ => return None,
    })
}

struct Parser<'a, 'l, F> {
    bytes: &'a [u8],
    at: usize,
    limits: &'l FooterLimits,
    checkpoint: F,
    next_check: usize,
    #[cfg(feature = "physical")]
    strict: bool,
    #[cfg(feature = "physical")]
    capture: Option<&'l mut FooterCapture<'a>>,
    #[cfg(any(feature = "physical", feature = "metadata-admission"))]
    field_owner: NodeKind,
    #[cfg(any(feature = "physical", feature = "metadata-admission"))]
    field_id: i16,
    #[cfg(feature = "physical")]
    field_boolean: bool,
    #[cfg(feature = "metadata-admission")]
    schema: Option<schema::SchemaTracker>,
    #[cfg(feature = "metadata-admission")]
    metadata: Option<metadata::MetadataTracker>,
    stats: FooterStats,
}
impl<'a, F, E> Parser<'a, '_, F>
where
    F: FnMut() -> Result<(), E>,
{
    fn syntax(&self, kind: FooterSyntax) -> FooterError<E> {
        FooterError::Syntax {
            kind,
            offset: self.at,
        }
    }
    fn limit(&self, axis: FooterLimit) -> FooterError<E> {
        FooterError::Limit {
            axis,
            offset: self.at,
        }
    }
    fn check(&mut self) -> Result<(), FooterError<E>> {
        (self.checkpoint)().map_err(FooterError::Interrupted)
    }
    fn bound(&self, axis: FooterLimit, value: usize, max: usize) -> Result<(), FooterError<E>> {
        if value > max {
            Err(self.limit(axis))
        } else {
            Ok(())
        }
    }
    fn work(&mut self, n: usize) -> Result<(), FooterError<E>> {
        let next = self
            .stats
            .work_steps
            .checked_add(n)
            .ok_or_else(|| self.limit(FooterLimit::WorkSteps))?;
        self.bound(FooterLimit::WorkSteps, next, self.limits.max_work_steps)?;
        while self.stats.work_steps < next {
            let until_check = self.next_check - self.stats.work_steps;
            self.stats.work_steps += (next - self.stats.work_steps).min(until_check);
            if self.stats.work_steps == self.next_check {
                self.check()?;
                self.next_check = self.stats.work_steps + CHECKPOINT_STEPS;
            }
        }
        Ok(())
    }
    fn byte(&mut self) -> Result<u8, FooterError<E>> {
        let byte = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| self.syntax(FooterSyntax::UnexpectedEnd))?;
        self.work(1)?;
        self.at += 1;
        Ok(byte)
    }
    fn skip_bytes(&mut self, length: usize) -> Result<(), FooterError<E>> {
        let end = self
            .at
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| self.syntax(FooterSyntax::UnexpectedEnd))?;
        while self.at < end {
            let step = (end - self.at).min(CHECKPOINT_STEPS);
            self.work(step)?;
            self.at += step;
        }
        Ok(())
    }
    fn unsigned(&mut self) -> Result<u64, FooterError<E>> {
        let mut value = 0_u64;
        for i in 0..10 {
            let byte = self.byte()?;
            let payload = byte & 0x7f;
            if i == 9 && payload > 1 {
                return Err(self.syntax(FooterSyntax::IntegerOverflow));
            }
            value |= u64::from(payload) << (i * 7);
            if byte & 0x80 == 0 {
                if i != 0 && payload == 0 {
                    return Err(self.syntax(FooterSyntax::OverlongVarint));
                }
                return Ok(value);
            }
        }
        Err(self.syntax(FooterSyntax::IntegerOverflow))
    }
    fn integer(&mut self, bits: u32) -> Result<i64, FooterError<E>> {
        let raw = self.unsigned()?;
        let signed = (raw >> 1) as i64 ^ -((raw & 1) as i64);
        if bits == 16 && i16::try_from(signed).is_err()
            || bits == 32 && i32::try_from(signed).is_err()
        {
            return Err(self.syntax(FooterSyntax::IntegerOverflow));
        }
        Ok(signed)
    }
    fn nonnegative(&self, value: i64) -> Result<u64, FooterError<E>> {
        u64::try_from(value).map_err(|_| self.syntax(FooterSyntax::NegativeValue))
    }
    fn depth(&mut self, depth: usize) -> Result<(), FooterError<E>> {
        self.bound(FooterLimit::Depth, depth, self.limits.max_depth)?;
        self.stats.depth = self.stats.depth.max(depth);
        Ok(())
    }
    fn wire(&self, value: u8) -> Result<Wire, FooterError<E>> {
        Ok(match value {
            1 | 2 => Wire::Bool,
            3 => Wire::Byte,
            4 => Wire::I16,
            5 => Wire::I32,
            6 => Wire::I64,
            7 => Wire::Double,
            8 => Wire::Binary,
            9 => Wire::List,
            10 => Wire::Set,
            11 => Wire::Map,
            12 => Wire::Struct,
            13 => Wire::Uuid,
            _ => return Err(self.syntax(FooterSyntax::InvalidType)),
        })
    }
    fn structure(&mut self, schema: NodeKind, depth: usize) -> Result<(), FooterError<E>> {
        self.depth(depth)?;
        self.work(1)?;
        self.stats.structs += 1;
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.metadata.as_mut() {
            tracker.begin(schema);
        }
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.schema.as_mut() {
            tracker.begin(schema);
        }
        #[cfg(feature = "physical")]
        if let Some(capture) = self.capture.as_mut()
            && !capture.begin(schema)
        {
            return Err(self.limit(FooterLimit::Fields));
        }
        let mut last_id = 0_i16;
        let mut ids = [0_i16; HARD_FIELDS_PER_STRUCT];
        let mut count = 0;
        let mut seen = 0_u32;
        loop {
            let header = self.byte()?;
            if header == 0 {
                break;
            }
            let wire = self.wire(header & 0x0f)?;
            let delta = i16::from(header >> 4);
            let id = if delta == 0 {
                self.integer(16)? as i16
            } else {
                last_id
                    .checked_add(delta)
                    .ok_or_else(|| self.syntax(FooterSyntax::IntegerOverflow))?
            };
            self.bound(
                FooterLimit::FieldsPerStruct,
                count + 1,
                self.limits.max_fields_per_struct,
            )?;
            self.bound(
                FooterLimit::Fields,
                self.stats.fields + 1,
                self.limits.max_fields,
            )?;
            for previous in &ids[..count] {
                self.work(1)?;
                if *previous == id {
                    return Err(self.syntax(FooterSyntax::DuplicateField));
                }
            }
            if matches!(schema, NodeKind::Empty) {
                return Err(self.syntax(FooterSyntax::NonEmptyMarker));
            }
            if schema.union() && count != 0 {
                return Err(self.syntax(FooterSyntax::InvalidUnion));
            }
            ids[count] = id;
            count += 1;
            self.stats.fields += 1;
            if let Ok(bit) = u32::try_from(id)
                && bit < 32
            {
                seen |= 1 << bit;
            }
            #[cfg(feature = "physical")]
            if self.strict
                && (known(schema, id).is_none()
                    || matches!(schema, NodeKind::File) && id == 4 && seen & (1 << 2) == 0
                    || matches!(
                        (schema, id),
                        (NodeKind::File, 8 | 9)
                            | (NodeKind::ColumnChunk, 1 | 8 | 9)
                            | (NodeKind::ColumnMetadata, 17)
                            | (NodeKind::LogicalType, 16..=18)
                    ))
            {
                return Err(self.syntax(FooterSyntax::UnadmittedField));
            }
            #[cfg(feature = "metadata-admission")]
            if self.metadata.is_some()
                && !metadata::MetadataTracker::admitted_field(
                    schema,
                    id,
                    known(schema, id).is_some(),
                )
            {
                return Err(self.syntax(FooterSyntax::UnadmittedField));
            }
            #[cfg(any(feature = "physical", feature = "metadata-admission"))]
            {
                self.field_owner = schema;
                self.field_id = id;
            }
            #[cfg(feature = "physical")]
            {
                self.field_boolean = header & 0x0f == 1;
                if let Some(capture) = self.capture.as_mut() {
                    capture.field(schema, id);
                }
            }
            if let Some(spec) = known(schema, id) {
                self.value(spec, wire, depth + 1)?;
            } else {
                self.unknown(wire, depth + 1, true)?;
            }
            last_id = id;
        }
        if schema.union() && count != 1 {
            return Err(self.syntax(FooterSyntax::InvalidUnion));
        }
        let required = schema.required();
        if seen & required != required {
            return Err(self.syntax(FooterSyntax::MissingRequiredField));
        }
        #[cfg(feature = "physical")]
        if let Some(capture) = self.capture.as_mut() {
            capture.end(schema);
        }
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.metadata.as_mut() {
            tracker.end(schema);
        }
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.schema.as_mut()
            && !tracker.end(schema)
        {
            return Err(self.syntax(FooterSyntax::InvalidSchemaTopology));
        }
        Ok(())
    }
    fn value(&mut self, spec: Spec, wire: Wire, depth: usize) -> Result<(), FooterError<E>> {
        let expected = match spec {
            Spec::Bool => Wire::Bool,
            Spec::Byte => Wire::Byte,
            Spec::NonNegativeI16 => Wire::I16,
            Spec::I32 | Spec::NonNegativeI32 | Spec::SchemaChildren => Wire::I32,
            Spec::NonNegativeI64 | Spec::FileRows | Spec::GroupRows | Spec::ColumnValues => {
                Wire::I64
            }
            Spec::Double => Wire::Double,
            Spec::Binary | Spec::Text => Wire::Binary,
            Spec::Struct(_) => Wire::Struct,
            Spec::List(_, _) => Wire::List,
        };
        if wire != expected {
            return Err(self.syntax(FooterSyntax::WrongFieldType));
        }
        match spec {
            Spec::Bool =>
            {
                #[cfg(feature = "physical")]
                if let Some(capture) = self.capture.as_mut() {
                    capture.boolean(self.field_owner, self.field_id, self.field_boolean);
                }
            }
            Spec::Byte => {
                let n = i64::from(self.byte()? as i8);
                self.observe_number(n);
            }
            Spec::I32 => {
                let n = self.integer(32)?;
                self.observe_number(n);
            }
            Spec::NonNegativeI16 => {
                let n = self.integer(16)?;
                self.nonnegative(n)?;
                self.observe_number(n);
            }
            Spec::NonNegativeI32 => {
                let n = self.integer(32)?;
                self.nonnegative(n)?;
                self.observe_number(n);
            }
            Spec::SchemaChildren => {
                let n = self.integer(32)?;
                let n = self.nonnegative(n)?;
                // A count-profile cap only. This does not construct or prove
                // the flattened schema's topology, child sum or expanded size.
                if n > self.limits.max_schema_elements as u64 {
                    return Err(self.limit(FooterLimit::SchemaElements));
                }
                self.observe_number(n as i64);
            }
            Spec::NonNegativeI64 => {
                let n = self.integer(64)?;
                self.nonnegative(n)?;
                self.observe_number(n);
            }
            Spec::FileRows | Spec::GroupRows | Spec::ColumnValues => {
                let n = self.integer(64)?;
                let n = self.nonnegative(n)?;
                let (axis, max) = if matches!(spec, Spec::ColumnValues) {
                    (FooterLimit::ColumnValues, self.limits.max_column_values)
                } else {
                    (FooterLimit::Rows, self.limits.max_rows)
                };
                if n > max {
                    return Err(self.limit(axis));
                }
                self.observe_number(n as i64);
                match spec {
                    Spec::FileRows => self.stats.declared_rows = n,
                    Spec::GroupRows => {
                        self.stats.row_group_rows = self
                            .stats
                            .row_group_rows
                            .checked_add(n)
                            .ok_or_else(|| self.syntax(FooterSyntax::IntegerOverflow))?
                    }
                    _ => {
                        self.stats.column_values = self
                            .stats
                            .column_values
                            .checked_add(n)
                            .ok_or_else(|| self.syntax(FooterSyntax::IntegerOverflow))?;
                        self.stats.max_column_values = self.stats.max_column_values.max(n);
                    }
                }
            }
            Spec::Double => self.skip_bytes(8)?,
            Spec::Binary => self.binary(false)?,
            Spec::Text => self.binary(true)?,
            Spec::Struct(schema) => self.structure(schema, depth)?,
            Spec::List(element, role) => self.list(Some(element), role, depth)?,
        }
        Ok(())
    }
    fn observe_number(&mut self, n: i64) {
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.schema.as_mut() {
            tracker.number(self.field_owner, self.field_id, n);
        }
        #[cfg(feature = "physical")]
        if let Some(capture) = self.capture.as_mut() {
            capture.number(self.field_owner, self.field_id, n);
        }
        #[cfg(not(feature = "physical"))]
        let _ = n;
    }
    fn binary(&mut self, text: bool) -> Result<(), FooterError<E>> {
        let length = self.unsigned()?;
        let length =
            i32::try_from(length).map_err(|_| self.syntax(FooterSyntax::IntegerOverflow))? as usize;
        self.bound(
            FooterLimit::BinaryBytes,
            length,
            self.limits.max_binary_bytes,
        )?;
        let total = self
            .stats
            .binary_bytes
            .checked_add(length)
            .ok_or_else(|| self.limit(FooterLimit::TotalBinaryBytes))?;
        self.bound(
            FooterLimit::TotalBinaryBytes,
            total,
            self.limits.max_total_binary_bytes,
        )?;
        let start = self.at;
        self.skip_bytes(length)?;
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.metadata.as_mut()
            && !tracker.binary(self.field_owner, self.field_id, length)
        {
            return Err(self.limit(FooterLimit::TotalBinaryBytes));
        }
        if text {
            let text = std::str::from_utf8(&self.bytes[start..self.at])
                .map_err(|_| self.syntax(FooterSyntax::InvalidUtf8))?;
            #[cfg(feature = "physical")]
            if let Some(capture) = self.capture.as_mut()
                && !capture.text(self.field_owner, self.field_id, text)
            {
                return Err(self.limit(FooterLimit::TotalContainerItems));
            }
            #[cfg(not(feature = "physical"))]
            let _ = text;
            #[cfg(feature = "metadata-admission")]
            if let Some(tracker) = self.schema.as_mut() {
                tracker.text(self.field_owner, self.field_id, length);
            }
            self.stats.text_bytes += length;
        }
        self.stats.binary_values += 1;
        self.stats.binary_bytes = total;
        Ok(())
    }
    fn items(&mut self, count: usize) -> Result<(), FooterError<E>> {
        self.bound(
            FooterLimit::ContainerItems,
            count,
            self.limits.max_container_items,
        )?;
        let total = self
            .stats
            .container_items
            .checked_add(count)
            .ok_or_else(|| self.limit(FooterLimit::TotalContainerItems))?;
        self.bound(
            FooterLimit::TotalContainerItems,
            total,
            self.limits.max_total_container_items,
        )?;
        self.stats.container_items = total;
        self.stats.max_container_items = self.stats.max_container_items.max(count);
        Ok(())
    }
    fn list(
        &mut self,
        element: Option<Element>,
        role: ListRole,
        depth: usize,
    ) -> Result<(), FooterError<E>> {
        self.depth(depth)?;
        let header = self.byte()?;
        // Even an empty List/Set carries a valid element type. Compact's
        // special zero-only empty Map encoding does not apply here.
        let wire = self.wire(header & 0x0f)?;
        let count = if header >> 4 == 15 {
            let count = self.count()?;
            if count < 15 {
                return Err(self.syntax(FooterSyntax::InvalidContainerSize));
            }
            count
        } else {
            usize::from(header >> 4)
        };
        if let Some(element) = element {
            let expected = match element {
                Element::I32 => Wire::I32,
                Element::NonNegativeI64 => Wire::I64,
                Element::Text => Wire::Binary,
                Element::Struct(_) => Wire::Struct,
            };
            if wire != expected {
                return Err(self.syntax(FooterSyntax::WrongElementType));
            }
        }
        self.items(count)?;
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.metadata.as_mut() {
            let schema = self
                .schema
                .as_ref()
                .and_then(schema::SchemaTracker::completed);
            if !tracker.list(self.field_owner, self.field_id, count, schema) {
                return Err(self.syntax(FooterSyntax::UnadmittedField));
            }
        }
        #[cfg(feature = "metadata-admission")]
        if let Some(tracker) = self.schema.as_mut() {
            tracker.list(self.field_owner, self.field_id, count);
        }
        #[cfg(feature = "physical")]
        if let Some(capture) = self.capture.as_mut() {
            capture.list(self.field_owner, self.field_id, count);
        }
        match role {
            ListRole::Schema => {
                self.bound(
                    FooterLimit::SchemaElements,
                    count,
                    self.limits.max_schema_elements,
                )?;
                self.stats.schema_elements += count;
            }
            ListRole::RowGroups => {
                self.bound(FooterLimit::RowGroups, count, self.limits.max_row_groups)?;
                self.stats.row_groups += count;
            }
            ListRole::Columns => {
                self.bound(
                    FooterLimit::ColumnsPerRowGroup,
                    count,
                    self.limits.max_columns_per_row_group,
                )?;
                let total = self.stats.column_chunks + count;
                self.bound(
                    FooterLimit::ColumnChunks,
                    total,
                    self.limits.max_column_chunks,
                )?;
                self.stats.column_chunks = total;
            }
            ListRole::General => {}
        }
        for _ in 0..count {
            self.work(1)?;
            match element {
                Some(Element::I32) => {
                    let value = self.integer(32)?;
                    #[cfg(feature = "physical")]
                    if self.strict
                        && matches!(self.field_owner, NodeKind::ColumnMetadata)
                        && self.field_id == 2
                        && !matches!(value, 0 | 2..=9)
                    {
                        return Err(self.syntax(FooterSyntax::UnadmittedField));
                    }
                    #[cfg(not(feature = "physical"))]
                    let _ = value;
                }
                Some(Element::NonNegativeI64) => {
                    let n = self.integer(64)?;
                    self.nonnegative(n)?;
                }
                Some(Element::Text) => self.binary(true)?,
                Some(Element::Struct(schema)) => self.structure(schema, depth + 1)?,
                None => self.unknown(wire, depth + 1, false)?,
            }
        }
        Ok(())
    }
    fn count(&mut self) -> Result<usize, FooterError<E>> {
        let n = self.unsigned()?;
        i32::try_from(n)
            .map(|n| n as usize)
            .map_err(|_| self.syntax(FooterSyntax::IntegerOverflow))
    }
    fn unknown(&mut self, wire: Wire, depth: usize, field: bool) -> Result<(), FooterError<E>> {
        match wire {
            Wire::Bool if field => {}
            Wire::Bool => {
                // Compact element payloads are true=1 or false=2; the
                // published reader's legacy zero tolerance is not grammar.
                if !matches!(self.byte()?, 1 | 2) {
                    return Err(self.syntax(FooterSyntax::InvalidBoolean));
                }
            }
            Wire::Byte => {
                self.byte()?;
            }
            Wire::I16 => {
                self.integer(16)?;
            }
            Wire::I32 => {
                self.integer(32)?;
            }
            Wire::I64 => {
                self.integer(64)?;
            }
            Wire::Double => self.skip_bytes(8)?,
            Wire::Binary => self.binary(false)?,
            Wire::Uuid => self.skip_bytes(16)?,
            Wire::Struct => self.structure(NodeKind::Unknown, depth)?,
            Wire::List | Wire::Set => self.list(None, ListRole::General, depth)?,
            Wire::Map => {
                self.depth(depth)?;
                let count = self.count()?;
                self.items(count)?;
                if count != 0 {
                    let types = self.byte()?;
                    let key = self.wire(types >> 4)?;
                    let value = self.wire(types & 0x0f)?;
                    for _ in 0..count {
                        self.work(1)?;
                        self.unknown(key, depth + 1, false)?;
                        self.unknown(value, depth + 1, false)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "footer_tests.rs"]
mod tests;

/// Closed physical-only ceiling selection; neutral preflight always retains
/// its original default caps. No caller can supply an arbitrary larger ceiling.
#[cfg(feature = "physical")]
#[derive(Clone, Copy)]
pub(crate) enum PhysicalFooterProfile {
    Standard,
    HudiV6,
}
#[cfg(feature = "physical")]
impl PhysicalFooterProfile {
    pub(crate) fn limits(self) -> FooterLimits {
        let mut limits = FooterLimits::default();
        if matches!(self, Self::HudiV6) {
            // Exact official v6 inventory: largest footer438774, KV value431380.
            // This is a named finite compatibility profile, not a memory quote.
            limits.max_input_bytes = 512 * 1024;
            limits.max_binary_bytes = 512 * 1024;
            limits.max_total_binary_bytes = 512 * 1024;
        }
        limits
    }
}

#[cfg(feature = "physical")]
pub(crate) fn physical_footer<'a, 'l, E>(
    bytes: &'a [u8],
    limits: &'l FooterLimits,
    capture: Option<&'l mut FooterCapture<'a>>,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<FooterStats, FooterError<E>> {
    physical_footer_profile(
        bytes,
        limits,
        capture,
        checkpoint,
        PhysicalFooterProfile::Standard,
    )
}
#[cfg(feature = "physical")]
pub(crate) fn physical_footer_profile<'a, 'l, E>(
    bytes: &'a [u8],
    limits: &'l FooterLimits,
    capture: Option<&'l mut FooterCapture<'a>>,
    checkpoint: impl FnMut() -> Result<(), E>,
    profile: PhysicalFooterProfile,
) -> Result<FooterStats, FooterError<E>> {
    let mut parser = Parser {
        bytes,
        at: 0,
        limits,
        checkpoint,
        next_check: CHECKPOINT_STEPS,
        strict: true,
        capture,
        field_owner: NodeKind::Unknown,
        field_id: 0,
        field_boolean: false,
        #[cfg(feature = "metadata-admission")]
        schema: None,
        #[cfg(feature = "metadata-admission")]
        metadata: None,
        stats: FooterStats {
            input_bytes: bytes.len(),
            ..FooterStats::default()
        },
    };
    parser.check()?;
    validate_limits_against(limits, &profile.limits())?;
    parser.bound(FooterLimit::InputBytes, bytes.len(), limits.max_input_bytes)?;
    parser.structure(NodeKind::File, 0)?;
    if parser.at != bytes.len() {
        return Err(parser.syntax(FooterSyntax::TrailingInput));
    }
    parser.check()?;
    Ok(parser.stats)
}

#[cfg(feature = "physical")]
pub(crate) fn preflight_page_header_prefix<E>(
    bytes: &[u8],
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<usize, crate::physical::PhysicalError<E>> {
    use crate::physical::PhysicalError;
    let limits = FooterLimits {
        max_input_bytes: 64 * 1024,
        max_binary_bytes: 64 * 1024,
        max_total_binary_bytes: 64 * 1024,
        ..FooterLimits::default()
    };
    let mut parser = Parser {
        bytes: &bytes[..bytes.len().min(limits.max_input_bytes)],
        at: 0,
        limits: &limits,
        checkpoint,
        next_check: CHECKPOINT_STEPS,
        strict: true,
        capture: None,
        field_owner: NodeKind::Unknown,
        field_id: 0,
        field_boolean: false,
        #[cfg(feature = "metadata-admission")]
        schema: None,
        #[cfg(feature = "metadata-admission")]
        metadata: None,
        stats: FooterStats::default(),
    };
    let result = (|| {
        parser.check()?;
        parser.structure(NodeKind::PageHeader, 0)?;
        parser.check()?;
        Ok(parser.at)
    })();
    result.map_err(|error| match error {
        FooterError::Interrupted(error) => PhysicalError::Interrupted(error),
        FooterError::Limit { .. } | FooterError::InvalidPolicy { .. } => {
            PhysicalError::Limit("Page header protocol")
        }
        FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        } => PhysicalError::Unsupported("Page header extension"),
        FooterError::Syntax { .. } => PhysicalError::Invalid("Page header Compact grammar"),
    })
}
