//! Original-W source invoice for the existing direct Rows encoder's closed
//! flat profile. This is neither a result allowance nor a physical decoder
//! budget. The final fixed writer is separately paid by the actual LiveRead
//! result receiver. Source schema/arrays already retain their original owners.
//!
//! Locked source: Arrow/arrow-ipc 60.2.0, flatbuffers 25.12.19, Rust 1.98.1,
//! no Arrow buffer-pool feature, default IPC V5/alignment64/no compression.
//! The source/ABI/actual compiled cohort still requires qualification; a cfg
//! predicate alone does not establish those facts. See the accompanying source
//! ledger for every request family and finite call-count derivation.
use std::alloc::Layout;
use std::ptr::NonNull;
use std::sync::Arc;

use datafusion::arrow::array::{
    ArrayData, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int32Array, Int64Array,
    StringArray,
};
use datafusion::arrow::buffer::Buffer;
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::ipc::{Buffer as IpcBuffer, FieldNode};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::execution::TaskContext;
use prisena_format_worker_runtime::{AdapterFailure, LiveReadResultReceiver, LiveReadResultWriter};
use prisena_model::document::{
    DOCUMENT_ROWS_SCHEMA_V1, DocumentRowsColumn, MAX_LABEL_BYTES, MAX_ROWS_NOTES, MAX_TEXT_BYTES,
    MAX_WARNINGS,
};

use crate::document_support::{
    ROWS_CELL_CHARACTERS, RowsWindow, encode_rows_frame_from_iter_to_writer,
};
use crate::query_funding::{
    FundingError, QueryEncodingScope, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
    working_control_bytes,
};
use crate::rows_annotation_funding;

/// The shared first profile's maximum flat columns. This is an admission
/// condition, not a charge multiplied by an unrelated guessed allowance.
pub const MAX_FLAT_ROWS_COLUMNS: usize = 16;
/// The existing source's original row window, unchanged by byte trimming.
pub const MAX_FLAT_ROWS: usize = 100;

/// A pure, borrowed, checked sum of the actual source-request families.
/// `scratch_bytes` is reserved before calling the first iterator method;
/// `working_bytes` additionally includes the real SDK W admission controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FlatRowsFrameQuote {
    scratch_bytes: usize,
    working_bytes: usize,
    schema_messages: usize,
    batch_messages: usize,
}
impl FlatRowsFrameQuote {
    /// One prior logical W lease retained through all temporary encoder values.
    pub fn scratch_bytes(self) -> usize {
        self.scratch_bytes
    }
    /// Finite upper of fresh schema-message constructors in this invoice.
    pub fn schema_messages(self) -> usize {
        self.schema_messages
    }
    /// Finite upper of actual batch-message writes in this invoice.
    pub fn batch_messages(self) -> usize {
        self.batch_messages
    }
    /// The derived real W admission including its actual SDK controls.
    pub fn working_bytes(self) -> usize {
        self.working_bytes
    }
}
pub(crate) fn add(a: usize, b: usize) -> Result<usize, FundingError> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(FundingError::Arithmetic)
}
pub(crate) fn mul(a: usize, b: usize) -> Result<usize, FundingError> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(FundingError::Arithmetic)
}
pub(crate) fn sum<const N: usize>(values: [usize; N]) -> Result<usize, FundingError> {
    values.into_iter().try_fold(0, add)
}
pub(crate) fn round(n: usize, alignment: usize) -> Result<usize, FundingError> {
    Ok(add(n, alignment - 1)? & !(alignment - 1))
}
/// Selected std Vec starts at min(8 bytes / 4 small elements / 1 large
/// element), doubles, and has no remove/shrink in the named histories. Four
/// times the final element bound covers the SUM of every requested backing,
/// including the minimum allocation; this is stronger than a live peak bound.
pub(crate) fn vector(n: usize, item: Layout) -> Result<usize, FundingError> {
    if n == 0 || item.size() == 0 {
        return Ok(0);
    }
    let minimum = if item.size() == 1 {
        8
    } else if item.size() <= 1024 {
        4
    } else {
        1
    };
    mul(mul(n.max(minimum), item.size())?, 4)
}
pub(crate) fn bytes(n: usize) -> Result<usize, FundingError> {
    vector(n, Layout::new::<u8>())
}
fn arc(t: Layout) -> Result<usize, FundingError> {
    Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(t)
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| FundingError::Arithmetic)
}
/// All actual public payload fields are rounded to their maximum alignment,
/// covering every repr(Rust) order. No private type is mirrored or transmuted.
fn fields<const N: usize>(parts: [Layout; N]) -> Result<Layout, FundingError> {
    let alignment = parts.iter().map(Layout::align).max().unwrap_or(1);
    let size = parts
        .into_iter()
        .try_fold(0, |n, l| add(n, round(l.size(), alignment)?))?;
    Layout::from_size_align(size, alignment).map_err(|_| FundingError::Arithmetic)
}
/// arrow-buffer Bytes: pointer, len, Deallocation. The latter's largest
/// public payload is (Arc<dyn Allocation>,usize); add a full machine-word tag.
/// A Standard(Layout) payload fits that upper layout in the checked cohort.
fn buffer_control() -> Result<usize, FundingError> {
    let payload = fields([
        Layout::new::<Arc<dyn datafusion::arrow::alloc::Allocation>>(),
        Layout::new::<usize>(),
    ])?;
    if payload.size() < Layout::new::<Layout>().size()
        || payload.align() < Layout::new::<Layout>().align()
    {
        return Err(FundingError::Platform);
    }
    let deallocation = fields([payload, Layout::new::<usize>()])?;
    arc(fields([
        Layout::new::<NonNull<u8>>(),
        Layout::new::<usize>(),
        deallocation,
    ])?)
}
fn array_layout(t: &DataType) -> Result<Layout, FundingError> {
    match t {
        DataType::Boolean => Ok(Layout::new::<BooleanArray>()),
        DataType::Int32 => Ok(Layout::new::<Int32Array>()),
        DataType::Int64 => Ok(Layout::new::<Int64Array>()),
        DataType::Float64 => Ok(Layout::new::<Float64Array>()),
        DataType::Utf8 => Ok(Layout::new::<StringArray>()),
        DataType::Binary => Ok(Layout::new::<BinaryArray>()),
        _ => Err(FundingError::ControlStorage),
    }
}
fn text_valid(text: &str, maximum: usize, multiline: bool) -> bool {
    !text.is_empty()
        && text.len() <= maximum
        && !text
            .chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\r' | '\t')))
}
fn validate(schema: &Schema, window: &RowsWindow<'_>) -> Result<(), FundingError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        return Err(FundingError::Platform);
    }
    if schema.fields().len() > MAX_FLAT_ROWS_COLUMNS
        || !(1..=MAX_FLAT_ROWS as u64).contains(&window.limit)
        || !rows_annotation_funding::admitted(window)
        || window.unavailable.is_some()
        || window.total_columns < schema.fields().len() as u64
        || window.total.is_some_and(|total| window.offset > total)
        || window.notes.len() > MAX_ROWS_NOTES
        || window.warnings.len() > MAX_WARNINGS
    {
        return Err(FundingError::ControlStorage);
    }
    for field in schema.fields() {
        array_layout(field.data_type())?;
        if !text_valid(field.name(), MAX_LABEL_BYTES, false) {
            return Err(FundingError::ControlStorage);
        }
    }
    for text in window.notes.iter().chain(window.warnings) {
        if !text_valid(text, MAX_TEXT_BYTES, true) {
            return Err(FundingError::ControlStorage);
        }
    }
    Ok(())
}
/// The schema FlatBuffer's unshared wire upper: each table with s slots has
/// <=15+17*s bytes (uoffset/header/vtable, field alignment and full 8B values).
/// Field7+primitive2+name/emptychildren/offset <=256; each metadata KeyValue2
/// plus two strings/vector entry <=96. Schema4+Message5+root/vectors <=256.
/// Vtable dedup cannot increase this all-unshared bound. UTF8 stays raw bytes.
fn schema_message(schema: &Schema) -> Result<(usize, usize, usize), FundingError> {
    let n = schema.fields().len();
    let mut wire = add(256, mul(n, 256)?)?;
    let mut pairs = 0;
    let mut temporaries = vector(n, Layout::new::<u32>())?;
    for metadata in
        std::iter::once(schema.metadata()).chain(schema.fields().iter().map(|f| f.metadata()))
    {
        pairs = add(pairs, metadata.len())?;
        wire = add(wire, mul(metadata.len(), 96)?)?;
        for (key, value) in metadata {
            wire = add(wire, add(key.len(), value.len())?)?;
        }
        // Arrow 60 metadata is an ordered map, so convert.rs only collects
        // the KeyValue offsets. Strings are written into the FBB.
        temporaries = add(temporaries, vector(metadata.len(), Layout::new::<u32>())?)?;
    }
    for field in schema.fields() {
        wire = add(wire, field.name().len())?;
    }
    // One Field and its primitive type per column, one KV per pair, then
    // Schema+Message. Every table is counted even if its vtable is shared.
    let tables = sum([mul(n, 2)?, pairs, 2])?;
    Ok((wire, tables, temporaries))
}
fn flatbuffer(wire: usize, tables: usize) -> Result<usize, FundingError> {
    // DefaultAllocator Vec grows from 0 by powers of two; requested sum<=4M.
    // field_locs has private {u32,u16}: public payload upper below (8B).
    // The largest generated table has seven slots, covered by sixteen slots;
    // strings_pool stays empty: converter calls create_string, never shared.
    let field_loc = fields([Layout::new::<u32>(), Layout::new::<u16>()])?;
    sum([
        bytes(wire)?,
        // finished_data().to_vec for a schema message; a batch message is
        // written from the builder, so this copy only over-prices it.
        wire,
        vector(16, field_loc)?,
        vector(tables, Layout::new::<u32>())?,
    ])
}
fn schema_encode(schema: &Schema) -> Result<usize, FundingError> {
    let (wire, tables, temporaries) = schema_message(schema)?;
    add(flatbuffer(wire, tables)?, temporaries)
}
// Schema::flattened_fields collects the outer ref Vec separately from
// Field::fields' exact vec![self] allocation for EACH admitted flat field.
// The empty primitive _fields result does not allocate.
fn flattened_field_singletons(columns: usize) -> Result<usize, FundingError> {
    mul(columns, Layout::new::<&Field>().size())
}
// Each GenericByteBuilder::finish starts a new ArrayDataBuilder and its two
// add_buffer calls push into a fresh Vec<Buffer>. Rebuilt arrays cannot share
// this backing with another offer or with the IPC to_data Buffer Vec.
fn rebuilt_byte_array_buffers(arrays: usize) -> Result<usize, FundingError> {
    mul(arrays, vector(2, Layout::new::<Buffer>())?)
}
// collect_all_dicts preallocates one private DictionaryToEncode
// {i64, ArrayData, bool} per flattened field, even with no dictionary.
fn dictionary_slots(fields_n: usize) -> Result<usize, FundingError> {
    let slot = fields([
        Layout::new::<i64>(),
        Layout::new::<ArrayData>(),
        Layout::new::<bool>(),
    ])?;
    vector(fields_n, slot)
}
fn batch_encode(schema: &Schema, rows: usize) -> Result<usize, FundingError> {
    let n = schema.fields().len();
    // Raw(Buffer)|Compressed(Vec<u8>): maximum PUBLIC payload + full word
    // tag, so neither enum niche nor its private discriminant is assumed.
    let payload = fields([Layout::new::<Buffer>(), Layout::new::<Vec<u8>>()])?;
    let encoded = fields([payload, Layout::new::<usize>()])?;
    let wire = add(256, mul(n, 128)?)?;
    let mut quote = sum([
        flatbuffer(wire, 2)?,
        vector(n, Layout::new::<&Field>())?, // flattened_fields outer collect
        flattened_field_singletons(n)?,      // Field::fields exact vec![self]
        dictionary_slots(n)?,
        vector(mul(n, 3)?, encoded)?,
        vector(n, Layout::new::<FieldNode>())?,
        vector(mul(n, 3)?, Layout::new::<IpcBuffer>())?,
    ])?;
    for field in schema.fields() {
        let buffers = if matches!(field.data_type(), DataType::Utf8 | DataType::Binary) {
            2
        } else {
            1
        };
        quote = add(quote, vector(buffers, Layout::new::<Buffer>())?)?; // to_data
        // At most one null-bit realignment, Boolean bit slice and UTF8 offset
        // rebase per field. Charge each possible requested backing separately;
        // fields using fewer branches do not borrow another family's invoice.
        let bit_bytes = round(rows.div_ceil(8), 64)?;
        quote = add(
            quote,
            sum([
                mul(add(bit_bytes, buffer_control()?)?, 2)?,
                round(mul(add(rows, 1)?, 4)?, 64)?,
                buffer_control()?,
            ])?,
        )?;
    }
    Ok(quote)
}
fn slicing(schema: &Schema) -> Result<usize, FundingError> {
    let mut quote = vector(schema.fields().len(), Layout::new::<ArrayRef>())?;
    for field in schema.fields() {
        quote = add(quote, arc(array_layout(field.data_type())?)?)?;
    }
    Ok(quote)
}
fn retained(schema: &Schema, rows: usize) -> Result<usize, FundingError> {
    let n = schema.fields().len();
    let mut quote = sum([
        vector(rows, Layout::new::<RecordBatch>())?,
        vector(rows, Layout::new::<u64>())?,
        // Per nonempty offer: truncate_cells columns and marks, candidate
        // clone, and an unchanged-result clone. Their Vecs are independent.
        mul(rows, mul(vector(n, Layout::new::<ArrayRef>())?, 3)?)?,
        mul(rows, vector(n, Layout::new::<Vec<usize>>())?)?,
    ])?;
    for field in schema.fields() {
        if matches!(field.data_type(), DataType::Utf8 | DataType::Binary) {
            let utf8 = field.data_type() == &DataType::Utf8;
            let prefix_bytes = mul(ROWS_CELL_CHARACTERS, if utf8 { 4 } else { 1 })?;
            let array = if utf8 {
                Layout::new::<StringArray>()
            } else {
                Layout::new::<BinaryArray>()
            };
            // Total candidate rows<=window rows: only the last byte-limited
            // candidate can fail, and that closes the retainer. Each rebuilt
            // array starts a real 1024B values buffer, offsets and lazy nulls.
            // UTF8 prefix bytes<=FOUR bytes per original character, not 4096B.
            quote = add(
                quote,
                sum([
                    vector(rows, Layout::new::<usize>())?, // truncation marks
                    mul(4, add(mul(rows, prefix_bytes)?, mul(rows, 1024)?)?)?,
                    // c<=rows rebuilt arrays, sum(m_i)<=rows: initial
                    // offsets 4*sum(m_i+1) plus reset pushes 16*c are
                    // <=4*rows+20*c<=24*rows. This existing offset family
                    // is >=64*rows and covers both, without another fee.
                    mul(rows, round(mul(add(rows, 1)?, 4)?, 64)?)?,
                    mul(rows, round(rows.div_ceil(8), 64)?)?,
                    mul(rows, mul(buffer_control()?, 3)?)?,
                    mul(rows, arc(array)?)?,
                    rebuilt_byte_array_buffers(rows)?,
                ])?,
            )?;
        }
    }
    Ok(quote)
}
fn headers(schema: &Schema, window: &RowsWindow<'_>) -> Result<usize, FundingError> {
    let n = schema.fields().len();
    let mut clones = mul(vector(n, Layout::new::<DocumentRowsColumn>())?, 3)?;
    let mut string_wire = DOCUMENT_ROWS_SCHEMA_V1.len();
    for field in schema.fields() {
        // Flat datatype Display has at most seven ASCII bytes. Its format
        // String starts empty and may grow; two subsequent column clones are
        // exact-length. Names have one original model clone and two headers.
        clones = add(clones, sum([mul(field.name().len(), 3)?, bytes(7)?, 14])?)?;
        string_wire = add(string_wire, add(field.name().len(), 7 + 7)?)?;
    }
    for list in [window.notes, window.warnings] {
        clones = add(
            clones,
            mul(vector(list.len(), Layout::new::<String>())?, 2)?,
        )?;
        for text in list {
            clones = add(clones, mul(text.len(), 2)?)?;
            string_wire = add(string_wire, text.len())?;
        }
    }
    clones = add(clones, mul(DOCUMENT_ROWS_SCHEMA_V1.len(), 2)?)?;
    // Each of the two header builds copies the scope and the annotations and
    // validates them; their JSON is counted below from the borrowed window.
    clones = add(clones, rows_annotation_funding::models(window)?)?;
    // Each scalar has <=20 decimal bytes (bool<=5, null<=4). Each actual key
    // contributes quoted name+colon+comma; array/object punctuation is included
    // explicitly. JSON string escaping emits at most SIX bytes per input byte.
    const KEYS: [&str; 15] = [
        "schemaVersion",
        "offset",
        "limit",
        "total",
        "scope",
        "columns",
        "capturedColumns",
        "totalColumns",
        "retainedRows",
        "byteLimited",
        "cellCharacterLimit",
        "truncatedCells",
        "annotations",
        "notes",
        "warnings",
    ];
    let mut wire = 2;
    for key in KEYS {
        wire = add(wire, add(key.len(), 4 + 20)?)?;
    }
    wire = add(wire, mul(string_wire, 6)?)?;
    wire = add(wire, rows_annotation_funding::wire(window)?)?;
    // Per column: three keys, quotes/braces/commas, plus per string item in
    // notes/warnings.
    wire = add(
        wire,
        mul(n, "name".len() + "type".len() + "typeFamily".len() + 32)?,
    )?;
    wire = add(
        wire,
        mul(add(window.notes.len(), window.warnings.len())?, 3)?,
    )?;
    add(clones, mul(bytes(wire.max(128))?, 2)?)
}
fn errors() -> Result<usize, FundingError> {
    // The actual fixed LiveRead writer returns only ErrorKind (Other,
    // BrokenPipe, WriteZero), not user-owned dynamic std::io::Error payloads.
    // core::io::ErrorKind display max is "broken pipe". Arrow's From<io::Error>
    // creates that String; retention adds a fixed context and "Io error: ".
    // They are temporary and dropped before the source fee. Returned bounded
    // AdapterFailure DTOs use the existing framework error owner, not Arrow.
    let io = "broken pipe".len();
    let prefix = "Could not encode an Arrow record batch: ".len();
    sum([
        bytes(io)?,
        bytes(sum([prefix, "Io error: ".len(), io])?)?,
        // A temporary DocumentError if the header fails its validation.
        rows_annotation_funding::VALIDATION_SUBJECT_BYTES,
    ])
}
/// Price the existing RowRetainer/trim/default IPC implementation by source,
/// without constructing Arrow data, cloning schema or allocating. The first
/// profile is the whole source's flat Bool/I32/I64/F64/UTF8/Binary window, <=16 columns
/// and <=100 rows, with no unavailable record. Its scope and annotations, with
/// their targets, are priced by their actual lengths and counts within the
/// model's caps, as is arbitrary borrowed Arrow field/schema metadata.
/// Notes/warnings retain the existing model limits and multiline semantics.
/// This function neither admits an account nor grants row/source authority.
pub fn flat_rows_frame_quote(
    schema: &Schema,
    window: &RowsWindow<'_>,
) -> Result<FlatRowsFrameQuote, FundingError> {
    validate(schema, window)?;
    let rows = usize::try_from(window.limit).map_err(|_| FundingError::Arithmetic)?;
    let search = usize::BITS as usize - rows.leading_zeros() as usize;
    // Initial schema; <=rows offers each measures once then <=search prefix
    // measures; trim pops <=rows batches and searches <=search per batch;
    // final direct writer emits one schema and <=rows batches. All counts are
    // request SUMs, not assumptions about a particular fixture's live peak.
    let batch_messages = mul(rows, add(mul(search, 2)?, 2)?)?;
    let schema_messages = add(batch_messages, 2)?;
    let slices = mul(rows, add(mul(search, 2)?, 3)?)?;
    let scratch_bytes = sum([
        mul(schema_messages, schema_encode(schema)?)?,
        mul(batch_messages, batch_encode(schema, rows)?)?,
        mul(slices, slicing(schema)?)?,
        retained(schema, rows)?,
        headers(schema, window)?,
        errors()?,
    ])?;
    Ok(FlatRowsFrameQuote {
        scratch_bytes,
        working_bytes: add(working_control_bytes(0)?, scratch_bytes)?,
        schema_messages,
        batch_messages,
    })
}
fn typed_batch(batch: &RecordBatch, schema: &Schema) -> bool {
    batch.schema_ref().as_ref() == schema
        && batch.columns().iter().all(|array| match array.data_type() {
            DataType::Boolean => array.as_any().is::<BooleanArray>(),
            DataType::Int32 => array.as_any().is::<Int32Array>(),
            DataType::Int64 => array.as_any().is::<Int64Array>(),
            DataType::Float64 => array.as_any().is::<Float64Array>(),
            DataType::Utf8 => array.as_any().is::<StringArray>(),
            DataType::Binary => array.as_any().is::<BinaryArray>(),
            _ => false,
        })
}

/// Closed flat Rows encoder for an actual LocalLiveRead. Its scratch values
/// die inside `write`; source aliases and the fixed writer keep their own
/// original permissions and payments.
pub struct LocalFlatRowsFrame<'a> {
    schema: SchemaRef,
    window: RowsWindow<'a>,
    work: Option<(QueryWorkingOwner, FlatRowsFrameQuote)>,
}

impl<'a> LocalFlatRowsFrame<'a> {
    /// Prepare an ADR-0296 qualified operation before stream construction.
    /// Admission uses the exact flat quote in either mode. An epoch with an
    /// unset ceiling must also admit the original W for encoder scratch.
    pub fn prepare(
        receiver: &LiveReadResultReceiver,
        schema: SchemaRef,
        window: RowsWindow<'a>,
        planning: &QueryPlanningOwner,
        task: &Arc<TaskContext>,
        refuse: impl Fn(&'static str) -> AdapterFailure,
    ) -> Result<Self, AdapterFailure> {
        let quote =
            flat_rows_frame_quote(&schema, &window).map_err(|_| refuse("encoding-quote"))?;
        let work = if receiver.worker_memory_ceiling_active() {
            None
        } else {
            let mut scope = QueryEncodingScope::bind(planning, task, quote.working_bytes())
                .map_err(|_| refuse("encoding-scope"))?;
            let work = scope
                .enter(planning, task)
                .map_err(|_| refuse("encoding-working"))?;
            Some((work, quote))
        };
        Ok(Self {
            schema,
            window,
            work,
        })
    }

    pub fn write(
        self,
        batches: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
        payload_limit_bytes: u64,
        writer: &mut LiveReadResultWriter,
    ) -> Result<(), AdapterFailure> {
        let _payment = self
            .work
            .as_ref()
            .map(|(work, quote)| reserve_scratch(work, *quote))
            .transpose()?;
        encode_checked(
            self.schema,
            batches,
            self.window,
            payload_limit_bytes,
            writer,
        )
    }
}

/// Reserve the entire source invoice BEFORE asking the iterator for a batch,
/// then call the ONE existing direct encoder. Its temporary retainer, models,
/// truncation buffers, measurements, FlatBuffers and final IPC scratch drop
/// before this fee refunds on success/error/cancel/unwind. No source P/W enters
/// the sink's separately paid final bytes. Input buffers already retain their
/// source leases; any arbitrary iterator's own unbounded allocations are not
/// granted credit here. Native callers must bind the real same-Task scope first.
///
/// The writer must be the fixed LiveRead receiver writer (or a nonallocating
/// counting/refusal sink in tests), whose bounded ErrorKind failures the source
/// invoice covers. General writers/compression/dictionaries are not qualified.
pub fn encode_rows_frame_with_source_funding(
    work: &QueryWorkingOwner,
    schema: SchemaRef,
    batches: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
    writer: &mut impl std::io::Write,
) -> Result<(), AdapterFailure> {
    let quote = flat_rows_frame_quote(&schema, &window).map_err(|error| {
        AdapterFailure::new("unsupported", "rows-encoding-profile")
            .with_static_developer_detail(error.message())
    })?;
    let _payment = reserve_scratch(work, quote)?;
    encode_checked(schema, batches, window, payload_limit_bytes, writer)
}

fn reserve_scratch(
    work: &QueryWorkingOwner,
    quote: FlatRowsFrameQuote,
) -> Result<WorkingLease, AdapterFailure> {
    work.reserve(quote.scratch_bytes()).map_err(|error| {
        AdapterFailure::new("resourceLimit", "rows-encoding")
            .with_static_developer_detail(error.message())
    })
}

fn encode_checked(
    schema: SchemaRef,
    batches: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
    writer: &mut impl std::io::Write,
) -> Result<(), AdapterFailure> {
    let checked = batches.map(|batch| {
        let batch = batch?;
        if !typed_batch(&batch, &schema) {
            return Err(AdapterFailure::new("unsupported", "rows-encoding-array"));
        }
        Ok(batch)
    });
    encode_rows_frame_from_iter_to_writer(
        schema.clone(),
        checked,
        window,
        payload_limit_bytes,
        writer,
    )
}

#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
#[path = "rows_frame_funding_tests.rs"]
mod tests;
