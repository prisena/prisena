//! A table plugin's SQL metadata tables (ADR-0234): rows its Session
//! retained, registered beside `data` and paid from the Query's original
//! planning P.
//!
//! The plugin lends the rows through [`RetainedRows`]: fixed columns, each a
//! SQL name, one of five types and its nullability, and cells borrowed in
//! place. Nothing is read from the source and nothing new is retained.
//!
//! Binding pays the provider and its schema from P before making them. The
//! schema's payment sits in a value hold, [`FundedMetadataTable::values`],
//! which the binder's guard returns with `data`'s values
//! ([`combined_value_owner`], ADR-0222): a result can keep the schema through
//! encoding.
//!
//! A plan's scan prices the whole batch first and reserves that from the same
//! P. The price covers:
//! - each buffer's storage, its owner and Arrow's buffer control;
//! - the arrays and the column and slice vectors;
//! - the copied projection.
//!
//! It then builds every column. Each buffer is a custom allocation whose
//! owner holds that payment and the schema's hold, so the batch stays paid
//! until the last alias of any buffer drops. The plan reads the batch in
//! slices of the Query's batch size, and DataFusion applies the projection;
//! its own plan bookkeeping stays its framework boundary.

use std::alloc::Layout;
use std::fmt;
use std::mem::size_of;
use std::panic::RefUnwindSafe;
use std::ptr::NonNull;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use datafusion::arrow::alloc::Allocation;
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Int64Array, RecordBatch, RecordBatchOptions, StringArray,
    TimestampMillisecondArray, UInt64Array,
};
use datafusion::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, FieldRef, Schema, SchemaRef, TimeUnit};
use datafusion::catalog::{Session, TableProvider};
use datafusion::datasource::TableType;
use datafusion::datasource::memory::MemorySourceConfig;
use datafusion::error::{DataFusionError, Result};
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::ExecutionPlan;
use prisena_model::document::{DocumentQueryTableV1, valid_query_table_name};

use crate::adapter::{MetadataTable, RetainedValueOwner};
use crate::query_funding::{FundingError, PlanningLease, QueryPlanningOwner, arc_layout};

/// The most columns one metadata table declares.
pub const MAX_COLUMNS: usize = 64;
/// The longest column name, in bytes.
pub const MAX_COLUMN_NAME_BYTES: usize = 64;
/// The most rows one metadata table lends; a larger table refuses its scan.
pub const MAX_ROWS: usize = 65_536;
/// The timezone of every timestamp column.
const UTC: &str = "UTC";

/// The SQL type of one metadata column.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataKind {
    /// `Utf8` text, borrowed from the Session.
    Utf8,
    /// `UInt64`: an ordinal, a count or declared bytes.
    UInt64,
    /// `Int64`.
    Int64,
    /// `Boolean`.
    Boolean,
    /// `Timestamp(Millisecond, "UTC")`: milliseconds since the Unix epoch.
    TimestampMillis,
}

/// One column of a metadata table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetadataColumn {
    /// A lowercase SQL identifier, unique in its table.
    pub name: &'static str,
    pub kind: MetadataKind,
    /// Whether a row may leave it `NULL`: a reading the source does not
    /// declare.
    pub nullable: bool,
}

impl MetadataColumn {
    /// A reading every row states.
    pub const fn new(name: &'static str, kind: MetadataKind) -> Self {
        Self {
            name,
            kind,
            nullable: false,
        }
    }

    /// A reading that is `NULL` where the source does not declare it.
    pub const fn nullable(name: &'static str, kind: MetadataKind) -> Self {
        Self {
            name,
            kind,
            nullable: true,
        }
    }
}

/// One cell of a metadata table, borrowed from the Session's rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MetadataCell<'a> {
    Null,
    Utf8(&'a str),
    UInt64(u64),
    Int64(i64),
    Boolean(bool),
    /// Milliseconds since the Unix epoch, UTC.
    TimestampMillis(i64),
}

/// Rows a Session retained, lent to one metadata table.
///
/// The rows must not change while the table lives. A scan reads each cell
/// more than once: to price the batch, to size a column and to fill it. A
/// cell whose type differs from its column, or a `NULL` in a column that is
/// not nullable, refuses the scan.
pub trait RetainedRows: Send + Sync + 'static {
    /// The table's columns, in schema order.
    fn columns(&self) -> &'static [MetadataColumn];
    /// How many rows the table has.
    fn rows(&self) -> usize;
    /// The cell at `row` of `column`.
    fn cell(&self, row: usize, column: usize) -> MetadataCell<'_>;
}

/// Why a metadata table could not be made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataTableError {
    /// The name or the columns are not valid SQL declarations.
    Declaration,
    /// A cell differs from its column, or the rows exceed a table's bounds.
    Rows,
    /// The Query's planning P could not pay for the provider or its schema.
    Funding(FundingError),
}

impl fmt::Display for MetadataTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declaration => f.write_str("a metadata table's declaration is invalid"),
            Self::Rows => f.write_str("a metadata table's rows do not fit its columns"),
            Self::Funding(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for MetadataTableError {}

impl From<FundingError> for MetadataTableError {
    fn from(error: FundingError) -> Self {
        Self::Funding(error)
    }
}

/// One metadata table, ready to register beside `data`.
pub struct FundedMetadataTable {
    pub table: MetadataTable,
    /// The schema's value hold. The binder's guard returns it with `data`'s
    /// values ([`combined_value_owner`]), so a result can keep the schema
    /// through encoding (ADR-0222).
    pub values: RetainedValueOwner,
}

/// Make the metadata table `name` over `rows`, paying its provider and its
/// schema from `planning`, the Query's original P, before making them. Each
/// scan pays for its own batch from the same P when a plan makes it.
pub fn funded_metadata_table<R: RetainedRows>(
    name: &'static str,
    rows: R,
    planning: &QueryPlanningOwner,
) -> std::result::Result<FundedMetadataTable, MetadataTableError> {
    if !valid_query_table_name(name) {
        return Err(MetadataTableError::Declaration);
    }
    let (provider, hold) = provider(rows, planning)?;
    Ok(FundedMetadataTable {
        table: MetadataTable { name, provider },
        values: RetainedValueOwner::from_arc(hold),
    })
}

/// The bytes [`funded_metadata_table`] pays at bind for a table of
/// `columns` lent by `R`: the schema, its hold and the provider.
pub fn funded_metadata_table_bytes<R: RetainedRows>(
    columns: &[MetadataColumn],
) -> std::result::Result<usize, FundingError> {
    add(
        add(schema_bytes(columns)?, arc_layout::<SchemaHold>()?)?,
        arc_layout::<FundedTable<R>>()?,
    )
}

/// The exact bytes one scan of `rows` pays at the Query's `batch_size`,
/// projecting every column once: what a binder with an exact P adds for each
/// scan it admits. A scan still pays its own quote when a plan makes it.
pub fn metadata_scan_bytes<R: RetainedRows>(
    rows: &R,
    batch_size: usize,
) -> std::result::Result<usize, MetadataTableError> {
    quote(rows, batch_size, rows.columns().len())
        .map(|quote| quote.bytes)
        .map_err(|_| MetadataTableError::Rows)
}

/// The bytes [`combined_value_owner`] pays for `N` owners.
pub fn combined_value_owner_bytes<const N: usize>() -> std::result::Result<usize, FundingError> {
    arc_layout::<CombinedValues<N>>()
}

fn provider<R: RetainedRows>(
    rows: R,
    planning: &QueryPlanningOwner,
) -> std::result::Result<(Arc<FundedTable<R>>, Arc<SchemaHold>), MetadataTableError> {
    let columns = rows.columns();
    if !valid_columns(columns) {
        return Err(MetadataTableError::Declaration);
    }
    let schema_payment =
        planning.reserve(add(schema_bytes(columns)?, arc_layout::<SchemaHold>()?)?)?;
    let hold = Arc::new(schema_hold(columns, schema_payment)?);
    let provider_payment = planning.reserve(arc_layout::<FundedTable<R>>()?)?;
    let provider = Arc::new(FundedTable {
        hold: Arc::clone(&hold),
        rows,
        planning: planning.clone(),
        _payment: provider_payment,
    });
    Ok((provider, hold))
}

/// One value hold over `owners`, whose own storage is paid from `planning`
/// first. A binder's guard returns it from `retained_value_owner`, so `data`'s
/// values and every metadata schema stay paid through encoding (ADR-0222).
pub fn combined_value_owner<const N: usize>(
    owners: [RetainedValueOwner; N],
    planning: &QueryPlanningOwner,
) -> std::result::Result<RetainedValueOwner, FundingError> {
    let payment = planning.reserve(arc_layout::<CombinedValues<N>>()?)?;
    Ok(RetainedValueOwner::from_arc(Arc::new(CombinedValues {
        _owners: owners,
        _payment: payment,
    })))
}

/// The table as Open states it in `query_tables`: the name and columns the
/// Query registers. It allocates [`describe_bytes`] and builds no batch.
pub fn describe(name: &str, columns: &[MetadataColumn]) -> DocumentQueryTableV1 {
    let mut names = Vec::with_capacity(columns.len());
    for column in columns {
        names.push(column.name.to_owned());
    }
    DocumentQueryTableV1 {
        name: name.to_owned(),
        columns: names,
    }
}

/// What [`describe`] allocates: the name, the column names and their vector.
pub fn describe_bytes(name: &str, columns: &[MetadataColumn]) -> Option<usize> {
    columns
        .iter()
        .try_fold(name.len(), |sum, column| sum.checked_add(column.name.len()))?
        .checked_add(columns.len().checked_mul(size_of::<String>())?)
}

fn valid_columns(columns: &[MetadataColumn]) -> bool {
    !columns.is_empty()
        && columns.len() <= MAX_COLUMNS
        && columns.iter().enumerate().all(|(index, column)| {
            valid_column_name(column.name)
                && columns[..index]
                    .iter()
                    .all(|earlier| earlier.name != column.name)
        })
}

fn valid_column_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_COLUMN_NAME_BYTES
        && !bytes[0].is_ascii_digit()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

fn add(sum: usize, bytes: usize) -> std::result::Result<usize, FundingError> {
    sum.checked_add(bytes).ok_or(FundingError::Arithmetic)
}

fn mul(count: usize, bytes: usize) -> std::result::Result<usize, FundingError> {
    count.checked_mul(bytes).ok_or(FundingError::Arithmetic)
}

/// The storage of one `Arc<[T]>` of `len` elements.
fn arc_slice_bytes<T>(len: usize) -> std::result::Result<usize, FundingError> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<T>(len).map_err(|_| FundingError::Arithmetic)?)
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| FundingError::Arithmetic)
}

/// The base schema's storage: each field's name and Arc, the field vector
/// and its Arc slice, the schema's Arc and, with a timestamp, one timezone.
fn schema_bytes(columns: &[MetadataColumn]) -> std::result::Result<usize, FundingError> {
    let names = columns
        .iter()
        .try_fold(0usize, |sum, column| add(sum, column.name.len()))?;
    let mut bytes = add(names, mul(columns.len(), arc_layout::<Field>()?)?)?;
    bytes = add(bytes, mul(columns.len(), size_of::<FieldRef>())?)?;
    bytes = add(bytes, arc_slice_bytes::<FieldRef>(columns.len())?)?;
    bytes = add(bytes, arc_layout::<Schema>()?)?;
    if columns
        .iter()
        .any(|column| column.kind == MetadataKind::TimestampMillis)
    {
        bytes = add(bytes, arc_slice_bytes::<u8>(UTC.len())?)?;
    }
    Ok(bytes)
}

fn schema_hold(
    columns: &[MetadataColumn],
    payment: PlanningLease,
) -> std::result::Result<SchemaHold, FundingError> {
    let timezone = columns
        .iter()
        .any(|column| column.kind == MetadataKind::TimestampMillis)
        .then(|| Arc::<str>::from(UTC));
    let mut fields: Vec<FieldRef> = Vec::new();
    fields
        .try_reserve_exact(columns.len())
        .map_err(|_| FundingError::Capacity)?;
    for column in columns {
        let data_type = match column.kind {
            MetadataKind::Utf8 => DataType::Utf8,
            MetadataKind::UInt64 => DataType::UInt64,
            MetadataKind::Int64 => DataType::Int64,
            MetadataKind::Boolean => DataType::Boolean,
            MetadataKind::TimestampMillis => {
                DataType::Timestamp(TimeUnit::Millisecond, timezone.clone())
            }
        };
        fields.push(Arc::new(Field::new(
            column.name,
            data_type,
            column.nullable,
        )));
    }
    Ok(SchemaHold {
        schema: Arc::new(Schema::new(fields)),
        timezone,
        _payment: payment,
    })
}

/// The base schema and its payment. The provider, every scan's buffers and
/// the guard's value owner hold it, so the schema outlives none of them
/// unpaid.
struct SchemaHold {
    schema: SchemaRef,
    timezone: Option<Arc<str>>,
    // Last: the schema drops before its payment.
    _payment: PlanningLease,
}

struct CombinedValues<const N: usize> {
    _owners: [RetainedValueOwner; N],
    _payment: PlanningLease,
}

struct FundedTable<R> {
    hold: Arc<SchemaHold>,
    rows: R,
    planning: QueryPlanningOwner,
    // Last: the provider's own storage drops before its payment.
    _payment: PlanningLease,
}

impl<R> fmt::Debug for FundedTable<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FundedMetadataTable")
            .field("schema", &self.hold.schema)
            .finish_non_exhaustive()
    }
}

/// One buffer's storage, in the order a column consumes them.
enum Storage {
    /// A `Utf8` column's offsets.
    Offsets(Vec<i32>),
    /// A `UInt64`, `Int64` or timestamp column's values.
    Words(Vec<u64>),
    /// A `Utf8` column's text, or a `Boolean` column's bits.
    Bytes(Vec<u8>),
    /// A validity bitmap: only for a column with a `NULL`.
    Nulls(Vec<u8>),
}

impl Storage {
    fn region(&self) -> (NonNull<u8>, usize) {
        let (pointer, bytes) = match self {
            Self::Offsets(values) => (values.as_ptr().cast::<u8>(), size_of_val(&values[..])),
            Self::Words(values) => (values.as_ptr().cast::<u8>(), size_of_val(&values[..])),
            Self::Bytes(values) | Self::Nulls(values) => (values.as_ptr(), values.len()),
        };
        // A Vec's pointer is never null, even when it holds nothing.
        (
            NonNull::new(pointer.cast_mut()).unwrap_or(NonNull::dangling()),
            bytes,
        )
    }
}

/// Every buffer of one scan's batch and the scan's payment. Each buffer's
/// custom allocation owns a clone, so the payment lasts until the last alias
/// of any buffer drops.
struct ScanStorage {
    storages: Vec<Storage>,
    _schema: Arc<SchemaHold>,
    // Last: the storage drops before its payment.
    _payment: PlanningLease,
}

// The storage is immutable once shared, and Arrow only drops this owner. An
// unwind observes no state of it.
impl RefUnwindSafe for ScanStorage {}

/// What one column of a scan holds: its text bytes and whether a row is
/// `NULL`.
#[derive(Clone, Copy)]
struct Shape {
    text: usize,
    nulls: bool,
}

impl Shape {
    const EMPTY: Self = Self {
        text: 0,
        nulls: false,
    };

    fn buffers(self, kind: MetadataKind) -> usize {
        let values = if kind == MetadataKind::Utf8 { 2 } else { 1 };
        values + usize::from(self.nulls)
    }

    fn storage_bytes(
        self,
        kind: MetadataKind,
        rows: usize,
    ) -> std::result::Result<usize, FundingError> {
        let bitmap = rows.div_ceil(8);
        let values = match kind {
            MetadataKind::Utf8 => add(mul(add(rows, 1)?, size_of::<i32>())?, self.text)?,
            MetadataKind::UInt64 | MetadataKind::Int64 | MetadataKind::TimestampMillis => {
                mul(rows, size_of::<u64>())?
            }
            MetadataKind::Boolean => bitmap,
        };
        add(values, if self.nulls { bitmap } else { 0 })
    }
}

/// One scan's exact price, its buffer count and each column's shape, measured
/// before anything is built. The shapes stay on the stack.
struct Quote {
    bytes: usize,
    buffers: usize,
    shapes: [Shape; MAX_COLUMNS],
}

/// The storage of one array's Arc, by its column's type.
fn array_bytes(kind: MetadataKind) -> std::result::Result<usize, FundingError> {
    match kind {
        MetadataKind::Utf8 => arc_layout::<StringArray>(),
        MetadataKind::UInt64 => arc_layout::<UInt64Array>(),
        MetadataKind::Int64 => arc_layout::<Int64Array>(),
        MetadataKind::Boolean => arc_layout::<BooleanArray>(),
        MetadataKind::TimestampMillis => arc_layout::<TimestampMillisecondArray>(),
    }
}

/// An upper bound of the `Arc<Bytes>` Arrow 59.3 makes for each custom
/// buffer: a pointer, a length and the custom deallocation's owner and size,
/// with room for the optional `pool` feature's reservation lock.
fn buffer_control_bytes() -> std::result::Result<usize, FundingError> {
    arc_layout::<([usize; 6], Mutex<Option<Box<dyn Send>>>)>()
}

fn mismatch() -> DataFusionError {
    DataFusionError::Internal("a metadata table's cell differs from its column".into())
}

fn funded(value: std::result::Result<usize, FundingError>) -> Result<usize> {
    value.map_err(FundingError::execution_error)
}

/// Check one column's cells and measure them.
fn shape<R: RetainedRows>(
    lent: &R,
    column: usize,
    spec: MetadataColumn,
    rows: usize,
) -> Result<Shape> {
    let mut shape = Shape::EMPTY;
    for row in 0..rows {
        match (spec.kind, lent.cell(row, column)) {
            (_, MetadataCell::Null) if spec.nullable => shape.nulls = true,
            (MetadataKind::Utf8, MetadataCell::Utf8(text)) => {
                shape.text = shape.text.checked_add(text.len()).ok_or_else(mismatch)?;
            }
            (MetadataKind::UInt64, MetadataCell::UInt64(_))
            | (MetadataKind::Int64, MetadataCell::Int64(_))
            | (MetadataKind::Boolean, MetadataCell::Boolean(_))
            | (MetadataKind::TimestampMillis, MetadataCell::TimestampMillis(_)) => {}
            _ => return Err(mismatch()),
        }
    }
    if spec.kind == MetadataKind::Utf8 && i32::try_from(shape.text).is_err() {
        return Err(DataFusionError::Execution(
            "a metadata table's text exceeds one Utf8 column".into(),
        ));
    }
    Ok(shape)
}

/// The exact bytes one scan of `lent` builds, before it builds anything:
/// `projection` is the length of the projection the plan copies.
fn quote<R: RetainedRows>(lent: &R, batch_size: usize, projection: usize) -> Result<Quote> {
    let batch_size = batch_size.max(1);
    let rows = lent.rows();
    let columns = lent.columns();
    if rows > MAX_ROWS || columns.len() > MAX_COLUMNS {
        return Err(DataFusionError::Execution(
            "a metadata table exceeds its row bound".into(),
        ));
    }
    let mut quote = Quote {
        bytes: 0,
        buffers: 0,
        shapes: [Shape::EMPTY; MAX_COLUMNS],
    };
    let (mut storage, mut arrays) = (0usize, 0usize);
    for (index, spec) in columns.iter().enumerate() {
        let shape = shape(lent, index, *spec, rows)?;
        quote.shapes[index] = shape;
        quote.buffers = funded(add(quote.buffers, shape.buffers(spec.kind)))?;
        storage = funded(add(storage, funded(shape.storage_bytes(spec.kind, rows))?))?;
        arrays = funded(add(arrays, funded(array_bytes(spec.kind))?))?;
    }
    let column_vec = funded(mul(columns.len(), size_of::<ArrayRef>()))?;
    let batch = funded(add(arrays, column_vec))?;
    let slices = slice_count(rows, batch_size);
    let parts = [
        funded(arc_layout::<ScanStorage>())?,
        storage,
        funded(mul(quote.buffers, size_of::<Storage>()))?,
        funded(mul(quote.buffers, funded(buffer_control_bytes())?))?,
        batch,
        // A sliced batch: every slice has its own columns and arrays, while
        // the whole batch is still alive.
        if slices > 1 {
            funded(mul(slices, batch))?
        } else {
            0
        },
        funded(mul(slices, size_of::<RecordBatch>()))?,
        funded(mul(projection, size_of::<usize>()))?,
    ];
    quote.bytes = parts
        .into_iter()
        .try_fold(0usize, |sum, part| funded(add(sum, part)))?;
    Ok(quote)
}

impl<R: RetainedRows> FundedTable<R> {
    /// Pay for and build one scan's batch, in slices of `batch_size` rows.
    fn build(&self, batch_size: usize, projection: usize) -> Result<Vec<RecordBatch>> {
        let batch_size = batch_size.max(1);
        let quote = quote(&self.rows, batch_size, projection)?;
        let payment = self
            .planning
            .reserve(quote.bytes)
            .map_err(FundingError::execution_error)?;
        let rows = self.rows.rows();
        let columns = self.rows.columns();
        let mut storages = exact::<Storage>(quote.buffers)?;
        for (index, spec) in columns.iter().enumerate() {
            self.fill(index, *spec, quote.shapes[index], rows, &mut storages)?;
        }
        let owner = Arc::new(ScanStorage {
            storages,
            _schema: Arc::clone(&self.hold),
            _payment: payment,
        });
        let mut arrays = exact::<ArrayRef>(columns.len())?;
        let mut next = 0;
        for spec in columns {
            arrays.push(self.array(*spec, rows, &owner, &mut next)?);
        }
        let batch = RecordBatch::try_new_with_options(
            Arc::clone(&self.hold.schema),
            arrays,
            &RecordBatchOptions::new().with_row_count(Some(rows)),
        )?;
        let slices = slice_count(rows, batch_size);
        let mut batches = exact::<RecordBatch>(slices)?;
        if slices > 1 {
            for offset in (0..rows).step_by(batch_size) {
                batches.push(batch.slice(offset, batch_size.min(rows - offset)));
            }
        } else {
            batches.push(batch);
        }
        Ok(batches)
    }

    /// Write one column's buffers, each exactly as large as priced.
    fn fill(
        &self,
        column: usize,
        spec: MetadataColumn,
        shape: Shape,
        rows: usize,
        storages: &mut Vec<Storage>,
    ) -> Result<()> {
        let bitmap = rows.div_ceil(8);
        let mut nulls = if shape.nulls {
            let mut bits = exact::<u8>(bitmap)?;
            bits.resize(bitmap, 0);
            Some(bits)
        } else {
            None
        };
        // Mark a row valid, refusing a `NULL` the quote did not see.
        let mut valid = |row: usize, cell: &MetadataCell<'_>| -> Result<()> {
            match (&mut nulls, cell) {
                (Some(_), MetadataCell::Null) => Ok(()),
                (None, MetadataCell::Null) => Err(mismatch()),
                (Some(bits), _) => {
                    bits[row / 8] |= 1 << (row % 8);
                    Ok(())
                }
                (None, _) => Ok(()),
            }
        };
        match spec.kind {
            MetadataKind::Utf8 => {
                let mut offsets = exact::<i32>(rows + 1)?;
                let mut text = exact::<u8>(shape.text)?;
                offsets.push(0);
                for row in 0..rows {
                    let cell = self.rows.cell(row, column);
                    valid(row, &cell)?;
                    if let MetadataCell::Utf8(value) = cell {
                        if text.len() + value.len() > text.capacity() {
                            return Err(mismatch());
                        }
                        text.extend_from_slice(value.as_bytes());
                    }
                    offsets.push(i32::try_from(text.len()).map_err(|_| mismatch())?);
                }
                storages.push(Storage::Offsets(offsets));
                storages.push(Storage::Bytes(text));
            }
            MetadataKind::Boolean => {
                let mut bits = exact::<u8>(bitmap)?;
                bits.resize(bitmap, 0);
                for row in 0..rows {
                    let cell = self.rows.cell(row, column);
                    valid(row, &cell)?;
                    if let MetadataCell::Boolean(true) = cell {
                        bits[row / 8] |= 1 << (row % 8);
                    }
                }
                storages.push(Storage::Bytes(bits));
            }
            MetadataKind::UInt64 | MetadataKind::Int64 | MetadataKind::TimestampMillis => {
                let mut words = exact::<u64>(rows)?;
                for row in 0..rows {
                    let cell = self.rows.cell(row, column);
                    valid(row, &cell)?;
                    words.push(match cell {
                        MetadataCell::UInt64(value) => value,
                        // The same bits: the array reads them as `i64`.
                        MetadataCell::Int64(value) | MetadataCell::TimestampMillis(value) => {
                            value as u64
                        }
                        _ => 0,
                    });
                }
                storages.push(Storage::Words(words));
            }
        }
        if let Some(bits) = nulls {
            storages.push(Storage::Nulls(bits));
        }
        Ok(())
    }

    /// One column's array over the buffers `fill` wrote, from `next` on.
    fn array(
        &self,
        spec: MetadataColumn,
        rows: usize,
        owner: &Arc<ScanStorage>,
        next: &mut usize,
    ) -> Result<ArrayRef> {
        let values = buffer(owner, next)?;
        let text = if spec.kind == MetadataKind::Utf8 {
            Some(buffer(owner, next)?)
        } else {
            None
        };
        let nulls = if matches!(owner.storages.get(*next), Some(Storage::Nulls(_))) {
            Some(NullBuffer::new(BooleanBuffer::new(
                buffer(owner, next)?,
                0,
                rows,
            )))
        } else {
            None
        };
        let array: ArrayRef = match (spec.kind, text) {
            (MetadataKind::Utf8, Some(text)) => Arc::new(StringArray::try_new(
                OffsetBuffer::new(ScalarBuffer::new(values, 0, rows + 1)),
                text,
                nulls,
            )?),
            (MetadataKind::UInt64, None) => Arc::new(UInt64Array::try_new(
                ScalarBuffer::new(values, 0, rows),
                nulls,
            )?),
            (MetadataKind::Int64, None) => Arc::new(Int64Array::try_new(
                ScalarBuffer::new(values, 0, rows),
                nulls,
            )?),
            (MetadataKind::TimestampMillis, None) => Arc::new(
                TimestampMillisecondArray::try_new(ScalarBuffer::new(values, 0, rows), nulls)?
                    .with_timezone_opt(self.hold.timezone.clone()),
            ),
            (MetadataKind::Boolean, None) => Arc::new(BooleanArray::new(
                BooleanBuffer::new(values, 0, rows),
                nulls,
            )),
            _ => return Err(mismatch()),
        };
        Ok(array)
    }
}

/// The next storage of `owner` as an Arrow buffer that keeps `owner` alive.
fn buffer(owner: &Arc<ScanStorage>, next: &mut usize) -> Result<Buffer> {
    let storage = owner.storages.get(*next).ok_or_else(mismatch)?;
    *next += 1;
    let (pointer, bytes) = storage.region();
    let allocation: Arc<dyn Allocation> = Arc::clone(owner) as Arc<dyn Allocation>;
    // SAFETY: the region is a live Vec of `owner`, never written once shared;
    // `owner` follows every alias and slice of the Buffer.
    Ok(unsafe { Buffer::from_custom_allocation(pointer, bytes, allocation) })
}

/// How many batches a scan of `rows` rows makes: one when they fit a batch,
/// including none.
fn slice_count(rows: usize, batch_size: usize) -> usize {
    if rows > batch_size {
        rows.div_ceil(batch_size)
    } else {
        1
    }
}

/// An empty vector holding exactly `capacity` elements, as priced.
fn exact<T>(capacity: usize) -> Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(|_| FundingError::Capacity.execution_error())?;
    if values.capacity() != capacity && size_of::<T>() != 0 {
        return Err(FundingError::Accounting.execution_error());
    }
    Ok(values)
}

#[async_trait]
impl<R: RetainedRows> TableProvider for FundedTable<R> {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.hold.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&[usize]>,
        _filters: &[Expr],
        _limit: Option<usize>,
    ) -> Result<Arc<dyn ExecutionPlan>> {
        let batches = self.build(
            state.config().batch_size(),
            projection.map_or(0, |columns| columns.len()),
        )?;
        let plan: Arc<dyn ExecutionPlan> = MemorySourceConfig::try_new_exec(
            &[batches],
            self.schema(),
            projection.map(<[usize]>::to_vec),
        )?;
        Ok(plan)
    }
}

#[cfg(test)]
#[path = "metadata_table_tests.rs"]
mod tests;
