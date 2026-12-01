//! Prior original-W invoice for the existing direct Rows encoder over staged,
//! already-source-funded nested arrays. No source/account/result authority.
//! Quote borrows typed public fields only: never to_data, slice, Display or IPC.
//! Locked Arrow60.2/flatbuffers25.12.19/std1.98.1/defaultV5/alignment64/no pool,
//! no compression/dictionary/view/run-end arrays. See the source-family guide.
use crate::{
    document_support::{ROWS_CELL_CHARACTERS, RowsWindow, encode_rows_frame_from_iter_to_writer},
    query_funding::{FundingError, QueryWorkingOwner, working_control_bytes},
    rows_annotation_funding,
};
use datafusion::arrow::{
    array::{
        Array, ArrayData, ArrayRef, BinaryArray, BooleanArray, BufferSpec, Date32Array,
        Decimal128Array, Float32Array, Float64Array, Int32Array, Int64Array, ListArray, MapArray,
        RecordBatch, StringArray, StructArray, TimestampMicrosecondArray,
    },
    buffer::Buffer,
    datatypes::{DataType, Field, Metadata, Schema, SchemaRef, TimeUnit},
    ipc::{Buffer as IpcBuffer, FieldNode},
};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_model::document::{
    DOCUMENT_ROWS_SCHEMA_V1, DocumentRowsColumn, MAX_ROWS_NAME_CHARS, MAX_ROWS_NOTES,
    MAX_ROWS_WINDOW, MAX_TEXT_BYTES, MAX_WARNINGS,
};
use std::{alloc::Layout, ptr::NonNull, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowsStagingQuote {
    scratch: usize,
    working: usize,
}
impl RowsStagingQuote {
    pub fn scratch_bytes(self) -> usize {
        self.scratch
    }
    pub fn working_bytes(self) -> usize {
        self.working
    }
}
/// Exact capacity backing, not geometric growth; caller must try_reserve_exact
/// and reject a larger capacity BEFORE moving a source batch into this Vec.
pub fn rows_staging_quote(batch_capacity: usize) -> Result<RowsStagingQuote, FundingError> {
    if batch_capacity > MAX_ROWS_WINDOW as usize {
        return Err(FundingError::Capacity);
    }
    let scratch = Layout::array::<RecordBatch>(batch_capacity)
        .map_err(|_| FundingError::Arithmetic)?
        .size();
    Ok(RowsStagingQuote {
        scratch,
        working: add(working_control_bytes(0)?, scratch)?,
    })
}
/// Narrowable borrowed-input/work bounds, aligned with the full Hudi alias
/// profile. Per batch spans/elements are NOT a cumulative window memory grant.
/// Original source leases continue to cover all retained input bytes/aliases.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowsArrayBounds {
    pub columns: usize,
    pub depth: usize,
    pub array_nodes: usize,
    pub schema_nodes: usize,
    pub buffers: usize,
    pub elements: usize,
    pub buffer_bytes: usize,
    pub total_buffer_bytes: usize,
    pub field_bytes: usize,
    pub schema_bytes: usize,
    pub metadata_entries: usize,
    pub work_steps: usize,
}
impl Default for RowsArrayBounds {
    fn default() -> Self {
        Self {
            columns: 512,
            depth: 8,
            array_nodes: 2048,
            schema_nodes: 32768,
            buffers: 8192,
            elements: 262144,
            buffer_bytes: 256 * 1024,
            total_buffer_bytes: 32 * 1024 * 1024,
            field_bytes: 4096,
            schema_bytes: 256 * 1024,
            metadata_entries: 64,
            work_steps: 64 * 1024 * 1024,
        }
    }
}
impl RowsArrayBounds {
    fn narrow(self) -> bool {
        let d = Self::default();
        [
            (self.columns, d.columns),
            (self.depth, d.depth),
            (self.array_nodes, d.array_nodes),
            (self.schema_nodes, d.schema_nodes),
            (self.buffers, d.buffers),
            (self.elements, d.elements),
            (self.buffer_bytes, d.buffer_bytes),
            (self.total_buffer_bytes, d.total_buffer_bytes),
            (self.field_bytes, d.field_bytes),
            (self.schema_bytes, d.schema_bytes),
            (self.metadata_entries, d.metadata_entries),
            (self.work_steps, d.work_steps),
        ]
        .into_iter()
        .all(|(a, b)| a <= b)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowsFrameQuote {
    scratch: usize,
    working: usize,
    schema_messages: usize,
    batch_messages: usize,
    rows: usize,
    batches: usize,
}
impl RowsFrameQuote {
    pub fn scratch_bytes(self) -> usize {
        self.scratch
    }
    pub fn working_bytes(self) -> usize {
        self.working
    }
    pub fn schema_messages(self) -> usize {
        self.schema_messages
    }
    pub fn batch_messages(self) -> usize {
        self.batch_messages
    }
    pub fn rows(self) -> usize {
        self.rows
    }
    pub fn batches(self) -> usize {
        self.batches
    }
}
fn add(a: usize, b: usize) -> Result<usize, FundingError> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(FundingError::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, FundingError> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(FundingError::Arithmetic)
}
fn sum<const N: usize>(v: [usize; N]) -> Result<usize, FundingError> {
    v.into_iter().try_fold(0, add)
}
fn round(n: usize, a: usize) -> Result<usize, FundingError> {
    Ok(add(n, a - 1)? & !(a - 1))
}
// Sum of std Vec requested backings from the selected min_non_zero_cap and
// doubling history, independent of a live-peak measurement. Zero stays zero.
fn vector(n: usize, l: Layout) -> Result<usize, FundingError> {
    if n == 0 || l.size() == 0 {
        return Ok(0);
    }
    let min = if l.size() == 1 {
        8
    } else if l.size() <= 1024 {
        4
    } else {
        1
    };
    mul(mul(n.max(min), l.size())?, 4)
}
fn bytes(n: usize) -> Result<usize, FundingError> {
    vector(n, Layout::new::<u8>())
}
fn fields<const N: usize>(p: [Layout; N]) -> Result<Layout, FundingError> {
    let a = p.iter().map(Layout::align).max().unwrap_or(1);
    let n = p
        .into_iter()
        .try_fold(0, |n, l| add(n, round(l.size(), a)?))?;
    Layout::from_size_align(n, a).map_err(|_| FundingError::Arithmetic)
}
fn arc(l: Layout) -> Result<usize, FundingError> {
    Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(l)
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| FundingError::Arithmetic)
}
fn buffer_control() -> Result<usize, FundingError> {
    let p = fields([
        Layout::new::<Arc<dyn datafusion::arrow::alloc::Allocation>>(),
        Layout::new::<usize>(),
    ])?;
    if p.size() < Layout::new::<Layout>().size() || p.align() < Layout::new::<Layout>().align() {
        return Err(FundingError::Platform);
    }
    arc(fields([
        Layout::new::<NonNull<u8>>(),
        Layout::new::<usize>(),
        fields([p, Layout::new::<usize>()])?,
    ])?)
}
fn array_layout(t: &DataType) -> Result<Layout, FundingError> {
    Ok(match t {
        DataType::Boolean => Layout::new::<BooleanArray>(),
        DataType::Int32 => Layout::new::<Int32Array>(),
        DataType::Int64 => Layout::new::<Int64Array>(),
        DataType::Float32 => Layout::new::<Float32Array>(),
        DataType::Float64 => Layout::new::<Float64Array>(),
        DataType::Date32 => Layout::new::<Date32Array>(),
        DataType::Timestamp(TimeUnit::Microsecond, _) => Layout::new::<TimestampMicrosecondArray>(),
        DataType::Decimal128(10, 5) => Layout::new::<Decimal128Array>(),
        DataType::Utf8 => Layout::new::<StringArray>(),
        DataType::Binary => Layout::new::<BinaryArray>(),
        DataType::List(_) => Layout::new::<ListArray>(),
        DataType::Map(_, _) => Layout::new::<MapArray>(),
        DataType::Struct(_) => Layout::new::<StructArray>(),
        _ => return Err(FundingError::ControlStorage),
    })
}
struct Work {
    used: usize,
    b: RowsArrayBounds,
    text: usize,
    nodes: usize,
}
impl Work {
    fn take(&mut self, n: usize) -> Result<(), FundingError> {
        self.used = add(self.used, n)?;
        if self.used > self.b.work_steps {
            return Err(FundingError::Capacity);
        }
        Ok(())
    }
    fn text(&mut self, s: &str) -> Result<(), FundingError> {
        if s.len() > self.b.field_bytes {
            return Err(FundingError::Capacity);
        }
        self.text = add(self.text, s.len())?;
        if self.text > self.b.schema_bytes {
            return Err(FundingError::Capacity);
        }
        self.take(s.len() + 1)
    }
}
#[derive(Clone, Copy, Default)]
struct Meta {
    wire: usize,
    pairs: usize,
    temporary: usize,
    display: usize,
    display_temporary: usize,
}
fn metadata(m: &Metadata, w: &mut Work) -> Result<Meta, FundingError> {
    if m.len() > w.b.metadata_entries {
        return Err(FundingError::Capacity);
    }
    w.take(m.len() + 1)?;
    let mut raw = 0;
    for (k, v) in m {
        w.text(k)?;
        w.text(v)?;
        raw = add(raw, add(k.len(), v.len())?)?;
    }
    // Arrow 60 metadata is an ordered map: IPC encoding only collects the
    // KeyValue offsets, and Display sorts nothing.
    let temporary = vector(m.len(), Layout::new::<u32>())?;
    let display = if m.is_empty() {
        0
    } else {
        sum([16, mul(raw, 6)?, mul(m.len(), 8)?])?
    };
    Ok(Meta {
        wire: add(mul(m.len(), 96)?, raw)?,
        pairs: m.len(),
        temporary,
        display,
        display_temporary: bytes(display)?,
    })
}
#[derive(Clone, Copy, Default)]
struct Shape {
    nodes: usize,
    wire: usize,
    tables: usize,
    temp: usize,
    flatten: usize,
    display: usize,
    display_temp: usize,
    field_display: usize,
    field_temp: usize,
}
fn field(f: &Field, depth: usize, w: &mut Work) -> Result<Shape, FundingError> {
    if depth > w.b.depth {
        return Err(FundingError::Capacity);
    }
    w.nodes = add(w.nodes, 1)?;
    if w.nodes > w.b.schema_nodes {
        return Err(FundingError::Capacity);
    }
    w.text(f.name())?;
    array_layout(f.data_type())?;
    let meta = metadata(f.metadata(), w)?;
    let mut s = Shape {
        nodes: 1,
        wire: add(256, add(f.name().len(), meta.wire)?)?,
        tables: add(2, meta.pairs)?,
        temp: meta.temporary,
        ..Default::default()
    };
    let mut count = 0;
    let mut child_fields = 0;
    let mut child_cost = 0;
    let mut child = |c: &Field| -> Result<(), FundingError> {
        let x = field(c, depth + 1, w)?;
        count += 1;
        s.nodes = add(s.nodes, x.nodes)?;
        s.wire = add(s.wire, x.wire)?;
        s.tables = add(s.tables, x.tables)?;
        s.temp = add(s.temp, x.temp)?;
        s.flatten = add(s.flatten, x.flatten)?;
        child_fields = add(child_fields, add(x.field_display, 2)?)?;
        child_cost = add(child_cost, x.field_temp)?;
        Ok(())
    };
    match f.data_type() {
        DataType::List(c) | DataType::Map(c, _) => child(c)?,
        DataType::Struct(cs) => {
            for c in cs {
                child(c)?
            }
        }
        _ => (),
    };
    match f.data_type() {
        DataType::Struct(_) => {
            s.temp = add(s.temp, vector(count, Layout::new::<u32>())?)?;
            s.flatten = add(s.flatten, vector(s.nodes - 1, Layout::new::<&Field>())?)?;
            s.display = add(16, child_fields)?;
            s.display_temp = sum([
                child_cost,
                vector(count, Layout::new::<String>())?,
                bytes(child_fields)?,
            ])?;
        }
        DataType::List(_) | DataType::Map(_, _) => {
            s.display = add(32, child_fields)?;
            s.display_temp = add(child_cost, bytes(child_fields)?)?;
        }
        DataType::Timestamp(TimeUnit::Microsecond, tz) => {
            let n = tz.as_ref().map_or(0, |s| s.len());
            if let Some(t) = tz {
                w.text(t)?;
            }
            s.wire = add(s.wire, n)?;
            s.display = add(32, mul(n, 6)?)?;
        }
        _ => s.display = 32,
    }
    s.flatten = add(s.flatten, vector(s.nodes, Layout::new::<&Field>())?)?;
    s.field_display = sum([mul(f.name().len(), 6)?, s.display, meta.display, 16])?;
    s.field_temp = sum([
        s.display_temp,
        meta.display_temporary,
        bytes(s.field_display)?,
    ])?;
    Ok(s)
}
fn schema_shape(schema: &Schema, w: &mut Work) -> Result<Shape, FundingError> {
    let m = metadata(schema.metadata(), w)?;
    let mut s = Shape {
        wire: add(256, m.wire)?,
        tables: add(2, m.pairs)?,
        temp: add(
            m.temporary,
            vector(schema.fields().len(), Layout::new::<u32>())?,
        )?,
        ..Default::default()
    };
    for f in schema.fields() {
        let x = field(f, 0, w)?;
        s.nodes = add(s.nodes, x.nodes)?;
        s.wire = add(s.wire, x.wire)?;
        s.tables = add(s.tables, x.tables)?;
        s.temp = add(s.temp, x.temp)?;
        s.flatten = add(s.flatten, x.flatten)?;
        s.display = add(s.display, x.display)?;
        s.display_temp = add(s.display_temp, x.display_temp)?;
    }
    s.flatten = add(s.flatten, vector(s.nodes, Layout::new::<&Field>())?)?;
    Ok(s)
}
fn flatbuffer(wire: usize, tables: usize) -> Result<usize, FundingError> {
    sum([
        bytes(wire)?,
        wire,
        vector(16, fields([Layout::new::<u32>(), Layout::new::<u16>()])?)?,
        vector(tables, Layout::new::<u32>())?,
    ])
}
#[derive(Clone, Copy, Default)]
struct Batch {
    nodes: usize,
    buffers: usize,
    elements: usize,
    buffer_bytes: usize,
    to_data: usize,
    slicing: usize,
    ipc: usize,
    segments: usize,
    truncation: usize,
}
impl Batch {
    fn buffer(&mut self, b: &Buffer, w: &mut Work) -> Result<(), FundingError> {
        self.buffers = add(self.buffers, 1)?;
        self.buffer_bytes = add(self.buffer_bytes, b.len())?;
        if self.buffers > w.b.buffers
            || b.len() > w.b.buffer_bytes
            || self.buffer_bytes > w.b.total_buffer_bytes
        {
            return Err(FundingError::Capacity);
        }
        w.take(1)
    }
}
fn down<T: 'static>(a: &dyn Array) -> Result<&T, FundingError> {
    a.as_any()
        .downcast_ref::<T>()
        .ok_or(FundingError::ControlStorage)
}
fn offsets(
    v: &[i32],
    start: usize,
    len: usize,
    children: usize,
    w: &mut Work,
) -> Result<(usize, usize), FundingError> {
    w.take(v.len())?;
    if start
        .checked_add(len)
        .and_then(|n| n.checked_add(1))
        .is_none_or(|n| n > v.len())
    {
        return Err(FundingError::ControlStorage);
    }
    let mut prior = 0;
    for &x in v {
        let n = usize::try_from(x).map_err(|_| FundingError::ControlStorage)?;
        if n < prior || n > children {
            return Err(FundingError::ControlStorage);
        }
        prior = n;
    }
    if len == 0 {
        return Ok((0, 0));
    }
    let first = v[start] as usize;
    Ok((first, v[start + len] as usize - first))
}
fn array(
    a: &dyn Array,
    expected: &DataType,
    depth: usize,
    start: usize,
    len: usize,
    q: &mut Batch,
    w: &mut Work,
) -> Result<(), FundingError> {
    if depth > w.b.depth
        || a.data_type() != expected
        || start.checked_add(len).is_none_or(|n| n > a.len())
    {
        return Err(FundingError::ControlStorage);
    }
    q.nodes = add(q.nodes, 1)?;
    q.elements = add(q.elements, a.len())?;
    if q.nodes > w.b.array_nodes || q.elements > w.b.elements {
        return Err(FundingError::Capacity);
    }
    w.take(1)?;
    let mut nb = 1;
    let mut nc = 0;
    let mut extra = 0;
    if let Some(n) = a.nulls() {
        if n.len() != a.len() {
            return Err(FundingError::ControlStorage);
        }
        q.buffer(n.inner().inner(), w)?;
    }
    let bit = round(len.div_ceil(8), 64)?;
    q.ipc = add(q.ipc, add(bit, buffer_control()?)?)?;
    q.segments = add(q.segments, 1)?;
    macro_rules! scalar {
        ($t:ty) => {{
            let x = down::<$t>(a)?;
            q.buffer(x.values().inner(), w)?;
            q.ipc = add(q.ipc, vector(1, Layout::new::<BufferSpec>())?)?;
        }};
    }
    match expected {
        DataType::Boolean => {
            let x = down::<BooleanArray>(a)?;
            q.buffer(x.values().inner(), w)?;
            q.ipc = add(q.ipc, add(bit, buffer_control()?)?)?;
        }
        DataType::Int32 => scalar!(Int32Array),
        DataType::Int64 => scalar!(Int64Array),
        DataType::Float32 => scalar!(Float32Array),
        DataType::Float64 => scalar!(Float64Array),
        DataType::Date32 => scalar!(Date32Array),
        DataType::Timestamp(TimeUnit::Microsecond, _) => scalar!(TimestampMicrosecondArray),
        DataType::Decimal128(10, 5) => scalar!(Decimal128Array),
        DataType::Utf8 => {
            let x = down::<StringArray>(a)?;
            nb = 2;
            q.buffer(x.offsets().inner().inner(), w)?;
            q.buffer(x.values(), w)?;
            offsets(x.value_offsets(), start, len, x.values().len(), w)?;
            q.ipc = add(
                q.ipc,
                sum([
                    round(mul(add(len, 1)?, 4)?, 64)?,
                    mul(2, buffer_control()?)?,
                ])?,
            )?;
        }
        DataType::Binary => {
            let x = down::<BinaryArray>(a)?;
            nb = 2;
            q.buffer(x.offsets().inner().inner(), w)?;
            q.buffer(x.values(), w)?;
            offsets(x.value_offsets(), start, len, x.values().len(), w)?;
            q.ipc = add(
                q.ipc,
                sum([
                    round(mul(add(len, 1)?, 4)?, 64)?,
                    mul(2, buffer_control()?)?,
                ])?,
            )?;
        }
        DataType::List(f) => {
            let x = down::<ListArray>(a)?;
            nc = 1;
            q.buffer(x.offsets().inner().inner(), w)?;
            let (s, n) = offsets(x.value_offsets(), start, len, x.values().len(), w)?;
            array(x.values().as_ref(), f.data_type(), depth + 1, s, n, q, w)?;
            q.ipc = add(
                q.ipc,
                add(round(mul(add(len, 1)?, 4)?, 64)?, buffer_control()?)?,
            )?;
        }
        DataType::Map(f, _) => {
            let x = down::<MapArray>(a)?;
            nc = 1;
            q.buffer(x.offsets().inner().inner(), w)?;
            let (s, n) = offsets(x.value_offsets(), start, len, x.entries().len(), w)?;
            extra = vector(x.entries().num_columns(), Layout::new::<ArrayRef>())?;
            array(x.entries(), f.data_type(), depth + 1, s, n, q, w)?;
            q.ipc = add(
                q.ipc,
                add(round(mul(add(len, 1)?, 4)?, 64)?, buffer_control()?)?,
            )?;
        }
        DataType::Struct(fs) => {
            let x = down::<StructArray>(a)?;
            nb = 0;
            nc = x.num_columns();
            if nc != fs.len() {
                return Err(FundingError::ControlStorage);
            }
            extra = vector(nc, Layout::new::<ArrayRef>())?;
            for (c, f) in x.columns().iter().zip(fs) {
                array(c.as_ref(), f.data_type(), depth + 1, start, len, q, w)?;
            }
        }
        _ => return Err(FundingError::ControlStorage),
    }
    q.segments = add(q.segments, nb)?;
    // Full to_data trees and each possible List/Map ancestor's ArrayData::slice
    // clone complete Vec controls, even if the visible child span is tiny.
    let shell = add(
        vector(nb, Layout::new::<Buffer>())?,
        vector(nc, Layout::new::<ArrayData>())?,
    )?;
    q.to_data = add(q.to_data, add(mul(shell, depth + 1)?, extra)?)?;
    q.slicing = add(q.slicing, add(arc(array_layout(expected)?)?, extra)?)?;
    Ok(())
}
fn rebuilt(rows: usize, values: usize, layout: Layout) -> Result<usize, FundingError> {
    sum([
        bytes(values.max(1024))?,
        round(mul(add(rows, 1)?, 4)?, 64)?,
        round(rows.div_ceil(8), 64)?,
        mul(3, buffer_control()?)?,
        arc(layout)?,
        vector(2, Layout::new::<Buffer>())?,
        16,
    ])
}
fn truncate(a: &dyn Array, w: &mut Work) -> Result<usize, FundingError> {
    let mut count = 0;
    let mut output = 0;
    match a.data_type() {
        DataType::Utf8 => {
            let x = down::<StringArray>(a)?;
            for v in x.iter().flatten() {
                w.take(v.len().min(ROWS_CELL_CHARACTERS * 4 + 4) + 1)?;
                let p = if v.len() > ROWS_CELL_CHARACTERS {
                    v.char_indices()
                        .nth(ROWS_CELL_CHARACTERS)
                        .map(|(n, _)| &v[..n])
                } else {
                    None
                };
                if p.is_some() {
                    count += 1
                }
                output = add(output, p.unwrap_or(v).len())?;
            }
        }
        DataType::Binary => {
            let x = down::<BinaryArray>(a)?;
            for v in x.iter().flatten() {
                w.take(1)?;
                if v.len() > ROWS_CELL_CHARACTERS {
                    count += 1
                }
                output = add(output, v.len().min(ROWS_CELL_CHARACTERS))?;
            }
        }
        _ => return Ok(0),
    }
    if count == 0 {
        return Ok(0);
    }
    add(
        vector(count, Layout::new::<usize>())?,
        rebuilt(a.len(), output, array_layout(a.data_type())?)?,
    )
}
fn batch_quote(schema: &Schema, batch: &RecordBatch, w: &mut Work) -> Result<Batch, FundingError> {
    if batch.num_rows() == 0
        || batch.num_rows() > MAX_ROWS_WINDOW as usize
        || batch.num_columns() != schema.fields().len()
    {
        return Err(FundingError::ControlStorage);
    }
    // Bound a separately represented schema before equality can traverse it.
    if !std::ptr::eq(batch.schema_ref().as_ref(), schema) {
        let mut other = Work {
            used: 0,
            text: 0,
            nodes: 0,
            b: w.b,
        };
        schema_shape(batch.schema_ref(), &mut other)?;
        w.take(other.used)?;
        if batch.schema_ref().as_ref() != schema {
            return Err(FundingError::ControlStorage);
        }
    }
    let mut q = Batch::default();
    for (c, f) in batch.columns().iter().zip(schema.fields()) {
        array(c.as_ref(), f.data_type(), 0, 0, c.len(), &mut q, w)?;
        q.truncation = add(q.truncation, truncate(c.as_ref(), w)?)?;
    }
    Ok(q)
}
fn ipc_batch(schema: &Shape, q: &Batch) -> Result<usize, FundingError> {
    // Raw(Buffer)|Compressed(Vec) payload upper+word tag; no private enum layout.
    let enc = fields([
        fields([Layout::new::<Buffer>(), Layout::new::<Vec<u8>>()])?,
        Layout::new::<usize>(),
    ])?;
    sum([
        flatbuffer(add(256, mul(q.nodes, 128)?)?, 2)?,
        schema.flatten,
        // collect_all_dicts preallocates one private DictionaryToEncode
        // {i64, ArrayData, bool} per flattened field, even with no dictionary.
        vector(
            schema.nodes,
            fields([
                Layout::new::<i64>(),
                Layout::new::<ArrayData>(),
                Layout::new::<bool>(),
            ])?,
        )?,
        vector(q.segments, enc)?,
        vector(q.nodes, Layout::new::<FieldNode>())?,
        vector(q.segments, Layout::new::<IpcBuffer>())?,
        q.to_data,
        q.ipc,
    ])
}
fn header(schema: &Schema, shape: &Shape, window: &RowsWindow<'_>) -> Result<usize, FundingError> {
    let n = schema.fields().len();
    let names = schema
        .fields()
        .iter()
        .try_fold(0, |s, f| add(s, f.name().len()))?;
    let mut models = sum([
        mul(vector(n, Layout::new::<DocumentRowsColumn>())?, 3)?,
        mul(names, 3)?,
        bytes(shape.display)?,
        mul(shape.display, 2)?,
        shape.display_temp,
        mul(DOCUMENT_ROWS_SCHEMA_V1.len(), 2)?,
        // Each header build's copies of the scope and annotations, and its
        // validation of them.
        rows_annotation_funding::models(window)?,
    ])?;
    let mut text = sum([
        DOCUMENT_ROWS_SCHEMA_V1.len(),
        names,
        shape.display,
        mul(n, 8)?,
    ])?;
    for list in [window.notes, window.warnings] {
        models = add(
            models,
            mul(vector(list.len(), Layout::new::<String>())?, 2)?,
        )?;
        for s in list {
            models = add(models, mul(s.len(), 2)?)?;
            text = add(text, s.len())?;
        }
    }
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
    for k in KEYS {
        wire = add(wire, k.len() + 4 + 20)?;
    }
    wire = sum([
        wire,
        mul(text, 6)?,
        mul(n, "name".len() + "type".len() + "typeFamily".len() + 32)?,
        mul(window.notes.len() + window.warnings.len(), 3)?,
        rows_annotation_funding::wire(window)?,
    ])?;
    add(models, mul(bytes(wire.max(128))?, 2)?)
}
/// Pure borrowing invoice for already staged nonempty batches. Schema/array
/// preflight is bounded and allocates ZERO; no source grant follows from it.
/// The window's scope and annotations, with their targets, are priced by
/// their actual lengths and counts within the model's caps; an unavailable
/// record refuses.
pub fn staged_rows_frame_quote(
    schema: &Schema,
    batches: &[RecordBatch],
    window: &RowsWindow<'_>,
    bounds: RowsArrayBounds,
) -> Result<RowsFrameQuote, FundingError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        return Err(FundingError::Platform);
    }
    if !bounds.narrow()
        || schema.fields().len() > bounds.columns
        || batches.len() > MAX_ROWS_WINDOW as usize
        || !(1..=MAX_ROWS_WINDOW).contains(&window.limit)
        || !rows_annotation_funding::admitted(window)
        || window.unavailable.is_some()
        || window.total_columns < schema.fields().len() as u64
        || window.total.is_some_and(|n| window.offset > n)
        || window.notes.len() > MAX_ROWS_NOTES
        || window.warnings.len() > MAX_WARNINGS
    {
        return Err(FundingError::ControlStorage);
    }
    let mut w = Work {
        used: 0,
        text: 0,
        nodes: 0,
        b: bounds,
    };
    let shape = schema_shape(schema, &mut w)?;
    for f in schema.fields() {
        if f.name().is_empty()
            || f.name().chars().count() > MAX_ROWS_NAME_CHARS
            || f.name().chars().any(char::is_control)
        {
            return Err(FundingError::ControlStorage);
        }
    }
    for s in window.notes.iter().chain(window.warnings) {
        if s.len() > MAX_TEXT_BYTES
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(FundingError::ControlStorage);
        }
    }
    let mut rows = 0;
    let mut max_rows = 0;
    let mut max_ipc = 0;
    let mut max_slice = 0;
    let mut retained = 0;
    for b in batches {
        rows = add(rows, b.num_rows())?;
        if rows > window.limit as usize {
            return Err(FundingError::Capacity);
        }
        max_rows = max_rows.max(b.num_rows());
        let q = batch_quote(schema, b, &mut w)?;
        max_ipc = max_ipc.max(ipc_batch(&shape, &q)?);
        max_slice = max_slice.max(add(
            vector(schema.fields().len(), Layout::new::<ArrayRef>())?,
            q.slicing,
        )?);
        retained = add(retained, q.truncation)?;
    }
    let count = batches.len();
    let search = usize::BITS as usize - max_rows.leading_zeros() as usize;
    // Each offer measures once; only ONE failing offer searches. trim can search
    // once per retained batch; final stream writes each retained batch once.
    let searches = mul(add(count, 1)?, search)?;
    let batch_messages = add(mul(count, 2)?, searches)?;
    let schema_messages = add(add(count, searches)?, 2)?;
    let slices = add(count, searches)?;
    let n = schema.fields().len();
    retained = sum([
        retained,
        vector(count, Layout::new::<RecordBatch>())?,
        vector(count, Layout::new::<u64>())?,
        mul(count, mul(vector(n, Layout::new::<ArrayRef>())?, 4)?)?,
        mul(count, vector(n, Layout::new::<Vec<usize>>())?)?,
    ])?;
    let err = "failed to write whole buffer".len();
    let errors = add(
        bytes(err)?,
        bytes("Could not encode an Arrow record batch: Io error: ".len() + err)?,
    )?;
    let scratch = sum([
        mul(
            schema_messages,
            add(flatbuffer(shape.wire, shape.tables)?, shape.temp)?,
        )?,
        mul(batch_messages, max_ipc)?,
        mul(slices, max_slice)?,
        retained,
        header(schema, &shape, window)?,
        errors,
        rows_annotation_funding::VALIDATION_SUBJECT_BYTES,
    ])?;
    Ok(RowsFrameQuote {
        scratch,
        working: add(working_control_bytes(0)?, scratch)?,
        schema_messages,
        batch_messages,
        rows,
        batches: count,
    })
}
// Only the final destination is wrapped. Arrow formats Write errors internally;
// a caller-defined error String is otherwise unbounded even when the frame is
// bounded. The original encoder already reports every such failure as its
// fixed privateResult/arrow. The actual receiver retains its typed failure.
struct Destination<'a, W>(&'a mut W);
impl<W: std::io::Write> std::io::Write for Destination<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .write(bytes)
            .map_err(|_| std::io::ErrorKind::WriteZero.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0
            .flush()
            .map_err(|_| std::io::ErrorKind::WriteZero.into())
    }
}
/// Source W pays BEFORE the first RowRetainer/header/slice/IPC constructor.
/// Staging/source owners are separate actual same-P/Task admissions and remain
/// live. The caller's real LiveRead receiver alone pays/mints final frame bytes.
pub fn encode_staged_rows_frame_with_source_funding(
    work: &QueryWorkingOwner,
    schema: SchemaRef,
    batches: &[RecordBatch],
    window: RowsWindow<'_>,
    bounds: RowsArrayBounds,
    payload_limit_bytes: u64,
    writer: &mut impl std::io::Write,
) -> Result<(), AdapterFailure> {
    let q = staged_rows_frame_quote(&schema, batches, &window, bounds).map_err(|error| {
        AdapterFailure::new("resourceLimit", "nested-rows-encoding-input")
            .with_static_developer_detail(error.message())
    })?;
    let _source = work.reserve(q.scratch_bytes()).map_err(|error| {
        AdapterFailure::new("resourceLimit", "nested-rows-encoding")
            .with_static_developer_detail(error.message())
    })?;
    encode_rows_frame_from_iter_to_writer(
        schema.clone(),
        batches.iter().cloned().map(Ok),
        window,
        payload_limit_bytes,
        &mut Destination(writer),
    )
}
#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
#[path = "nested_rows_frame_funding_tests.rs"]
mod tests;
