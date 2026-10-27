//! A finite, source-bound Arrow 59.3 buffer-owner bridge. No row/source authority.
//! Input must be an actual checked-helper batch and its ORIGINAL lease. The
//! adapter must reserve controls through that operation's original W. `L` must
//! contain only already-admitted value/payment state, never operational sources.
use arrow_array::{
    Array, BinaryArray, BooleanArray, Date32Array, Decimal128Array, Float32Array, Float64Array,
    Int32Array, Int64Array, ListArray, MapArray, RecordBatch, RecordBatchOptions, StringArray,
    StructArray, TimestampMicrosecondArray, make_array,
};
use arrow_buffer::{BooleanBuffer, Buffer, NullBuffer};
use arrow_data::{ArrayData, BufferSpec};
use arrow_schema::{ArrowError, DataType, Field, TimeUnit};
use bytes::Bytes;
use prisena_parquet_admission::physical::PhysicalControl;
use std::alloc::Layout;
use std::collections::HashMap;
use std::mem::{align_of, size_of};
use std::sync::{Arc, atomic::AtomicUsize};

/// Caller-owned pair. Field order protects arrays on every preflight refusal.
/// This pairs an EXISTING lease; it neither creates nor proves a payment.
pub struct Input<L> {
    batch: RecordBatch,
    lease: Option<L>,
}
impl<L> Input<L> {
    pub fn new(batch: RecordBatch, original_lease: L) -> Self {
        Self {
            batch,
            lease: Some(original_lease),
        }
    }
}

/// Profile ceilings may only be narrowed. Schema/typed-empty P remains external.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub columns: usize,
    pub depth: usize,
    pub nodes: usize,
    pub type_nodes: usize,
    pub fields: usize,
    pub buffers: usize,
    pub elements: usize,
    pub buffer_bytes: usize,
    pub total_buffer_bytes: usize,
    pub field_bytes: usize,
    pub schema_bytes: usize,
    pub metadata_entries: usize,
    pub metadata_slots: usize,
    pub work: usize,
    pub requested_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            columns: 512,
            depth: 8,
            nodes: 2048,
            type_nodes: 32768,
            fields: 32768,
            buffers: 8192,
            elements: 262_144,
            buffer_bytes: 256 * 1024,
            total_buffer_bytes: 32 * 1024 * 1024,
            field_bytes: 4096,
            schema_bytes: 256 * 1024,
            metadata_entries: 64,
            metadata_slots: 112,
            work: 64 * 1024 * 1024,
            requested_bytes: 8 * 1024 * 1024,
        }
    }
}
impl Limits {
    fn validate<E>(self) -> Result<Self, AliasError<E>> {
        let max = Self::default();
        if self.columns > max.columns
            || self.depth > max.depth
            || self.nodes > max.nodes
            || self.type_nodes > max.type_nodes
            || self.fields > max.fields
            || self.buffers > max.buffers
            || self.elements > max.elements
            || self.buffer_bytes > max.buffer_bytes
            || self.total_buffer_bytes > max.total_buffer_bytes
            || self.field_bytes > max.field_bytes
            || self.schema_bytes > max.schema_bytes
            || self.metadata_entries > max.metadata_entries
            || self.metadata_slots > max.metadata_slots
            || self.work > max.work
            || self.requested_bytes > max.requested_bytes
        {
            return Err(AliasError::Limit("limits may only narrow"));
        }
        Ok(self)
    }
}

#[derive(Debug)]
pub enum AliasError<E> {
    Limit(&'static str),
    Unsupported(&'static str),
    Allocation,
    Arrow(ArrowError),
    Interrupted(E),
}
#[cfg(test)]
impl<E> AliasError<E> {
    pub fn into_interrupted(self) -> Option<E> {
        match self {
            Self::Interrupted(e) => Some(e),
            _ => None,
        }
    }
}

/// Upper bound on SUM of requested heap Layout sizes during construction. Thus
/// also bounds live constructor overlap and returned controls, not data bytes/RSS.
/// No caller can use a Quote to bypass recomputation in `attach`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quote {
    pub requested_bytes: usize,
    pub nodes: usize,
    pub type_nodes: usize,
    pub fields: usize,
    pub buffers: usize,
    pub nonempty_buffers: usize,
    pub source_buffer_bytes: usize,
    pub schema_bytes: usize,
    pub charged_work: usize,
}
struct Meter<'a, C: PhysicalControl> {
    control: &'a mut C,
    limits: Limits,
    quote: Quote,
}
impl<C: PhysicalControl> Meter<'_, C> {
    fn check(&mut self) -> Result<(), AliasError<C::Error>> {
        self.control.checkpoint().map_err(AliasError::Interrupted)
    }
    fn work(&mut self, n: usize) -> Result<(), AliasError<C::Error>> {
        self.quote.charged_work = add(self.quote.charged_work, n)?;
        if self.quote.charged_work > self.limits.work {
            return Err(AliasError::Limit("work"));
        }
        self.check()
    }
    fn allocation(&mut self, layout: Layout) -> Result<(), AliasError<C::Error>> {
        self.quote.requested_bytes = add(self.quote.requested_bytes, layout.size())?;
        Ok(())
    }
    fn vec<T>(&mut self, n: usize) -> Result<(), AliasError<C::Error>> {
        self.allocation(Layout::array::<T>(n).map_err(|_| AliasError::Limit("Layout"))?)
    }
    fn metadata(
        &mut self,
        metadata: &HashMap<String, String>,
        schema: bool,
    ) -> Result<(), AliasError<C::Error>> {
        if metadata.len() > self.limits.metadata_entries {
            return Err(AliasError::Limit(if schema {
                "schema metadata entries"
            } else {
                "field metadata entries"
            }));
        }
        // HashMap traversal depends on capacity, even at len zero.
        if metadata.capacity() > self.limits.metadata_slots {
            return Err(AliasError::Limit(if schema {
                "schema metadata slots"
            } else {
                "field metadata slots"
            }));
        }
        self.work((metadata.capacity() + 1) * 2 * (self.limits.depth + 1))?;
        // Equality may probe every entry of an independently represented
        // metadata map. Prepay bounded worst-case collision/key-comparison
        // work; do not assume random hashing or shared Arc identity is free.
        let probes = self.limits.metadata_entries + 1;
        for (k, v) in metadata {
            self.text_with_probes(k, probes)?;
            self.text_with_probes(v, probes)?;
        }
        Ok(())
    }
    fn field(&mut self, field: &Field, depth: usize) -> Result<(), AliasError<C::Error>> {
        if depth > self.limits.depth {
            return Err(AliasError::Limit("datatype depth"));
        }
        self.quote.fields = add(self.quote.fields, 1)?;
        if self.quote.fields > self.limits.fields {
            return Err(AliasError::Limit("fields"));
        }
        self.metadata(field.metadata(), false)?;
        self.text(field.name())?;
        self.datatype(field.data_type(), depth)
    }
    fn datatype(&mut self, datatype: &DataType, depth: usize) -> Result<(), AliasError<C::Error>> {
        if depth > self.limits.depth {
            return Err(AliasError::Limit("datatype depth"));
        }
        self.quote.type_nodes = add(self.quote.type_nodes, 1)?;
        if self.quote.type_nodes > self.limits.type_nodes {
            return Err(AliasError::Limit("datatype nodes"));
        }
        // Visit logical occurrences, including equivalent-but-distinct graphs.
        // Never infer representation/cost identity from datatype equality.
        self.work((self.limits.depth + 1) * 128)?;
        match datatype {
            DataType::Boolean
            | DataType::Int32
            | DataType::Int64
            | DataType::Float32
            | DataType::Float64
            | DataType::Date32
            | DataType::Decimal128(10, 5)
            | DataType::Binary
            | DataType::Utf8 => Ok(()),
            DataType::Timestamp(TimeUnit::Microsecond, timezone) => {
                // Timestamp clones share the stored Arc<str>, but safe Arrow
                // equality still reads its bytes. Visit every stored occurrence
                // independently, including nested declarations and the schema.
                if let Some(timezone) = timezone {
                    self.text(timezone)?;
                }
                Ok(())
            }
            DataType::List(field) | DataType::Map(field, _) => self.field(field, depth + 1),
            DataType::Struct(fields) => {
                if fields.len() > self.limits.columns {
                    return Err(AliasError::Limit("datatype width"));
                }
                if fields.is_empty() {
                    return Err(AliasError::Unsupported("bufferless struct"));
                }
                for field in fields {
                    self.field(field, depth + 1)?;
                }
                Ok(())
            }
            DataType::Dictionary(_, _) => Err(AliasError::Unsupported("Arrow dictionary array")),
            _ => Err(AliasError::Unsupported("Arrow datatype")),
        }
    }
    fn text(&mut self, text: &str) -> Result<(), AliasError<C::Error>> {
        self.text_with_probes(text, 1)
    }
    fn text_with_probes(&mut self, text: &str, probes: usize) -> Result<(), AliasError<C::Error>> {
        if text.len() > self.limits.field_bytes {
            return Err(AliasError::Limit("field text"));
        }
        self.quote.schema_bytes = add(self.quote.schema_bytes, text.len())?;
        if self.quote.schema_bytes > self.limits.schema_bytes {
            return Err(AliasError::Limit("schema text"));
        }
        // Recursive datatype comparisons in safe Arrow constructors can revisit
        // child fields. Depth bounds their repetitions; this is charged before
        // those comparisons, without reading or cloning the text.
        self.work(
            add(text.len(), 1)?
                .checked_mul((self.limits.depth + 1) * 4 * probes)
                .ok_or(AliasError::Limit("schema work"))?,
        )
    }
    fn buffer<L, P>(&mut self, b: &Buffer) -> Result<(), AliasError<C::Error>> {
        self.quote.buffers = add(self.quote.buffers, 1)?;
        if self.quote.buffers > self.limits.buffers {
            return Err(AliasError::Limit("buffers"));
        }
        if b.len() > self.limits.buffer_bytes {
            return Err(AliasError::Limit("one buffer"));
        }
        self.quote.source_buffer_bytes = add(self.quote.source_buffer_bytes, b.len())?;
        if self.quote.source_buffer_bytes > self.limits.total_buffer_bytes {
            return Err(AliasError::Limit("total buffers"));
        }
        // Bounded validation/null-count passes plus offsets/UTF8 traversal.
        // A published validation call can traverse a whole admitted subtree;
        // these aggregate prepaid units do not promise per-buffer preemption.
        self.work(add(
            8,
            b.len().checked_mul(4).ok_or(AliasError::Limit("work"))?,
        )?)?;
        if !b.is_empty() {
            self.quote.nonempty_buffers = add(self.quote.nonempty_buffers, 1)?;
        }
        {
            // Every buffer gets an owner, even at visible length/capacity zero.
            // Neither can prove the absence of retained external/backing data.
            // bytes Owned<T> is repr(C): AtomicUsize followed by T.
            self.allocation(owned_layout::<BufferOwner<L, P>, _>()?)?;
            self.allocation(arc_layout::<Bytes, _>()?)?;
            // arrow-buffer's private Bytes/Deallocation are source-bound.
            // Include the optional pool field as well, even with pool disabled.
            // See SOURCE_LAYOUTS.md; this is a derived Layout upper bound,
            // not an assumed Rust layout mirror or a magic per-buffer margin.
            self.allocation(arrow_bytes_arc_upper()?)?;
        }
        Ok(())
    }
}
fn add<E>(a: usize, b: usize) -> Result<usize, AliasError<E>> {
    a.checked_add(b).ok_or(AliasError::Limit("addressability"))
}
fn arc_layout<T, E>() -> Result<Layout, AliasError<E>> {
    let header = Layout::array::<AtomicUsize>(2).map_err(|_| AliasError::Limit("Arc Layout"))?;
    header
        .extend(Layout::new::<T>())
        .map(|(x, _)| x.pad_to_align())
        .map_err(|_| AliasError::Limit("Arc Layout"))
}
fn owned_layout<T, E>() -> Result<Layout, AliasError<E>> {
    Layout::new::<AtomicUsize>()
        .extend(Layout::new::<T>())
        .map(|(x, _)| x.pad_to_align())
        .map_err(|_| AliasError::Limit("Bytes Layout"))
}
fn arrow_bytes_arc_upper<E>() -> Result<Layout, AliasError<E>> {
    // private Deallocation has Standard(Layout) and Custom(Arc<dyn Allocation>,usize).
    // Rust repr: payload max + one full usize discriminant (source enum has two
    // variants); include field padding conservatively via aligned slots. Every
    // private field has <= usize alignment in this exact published source.
    let words = 2 // Arc atomic counters
        + 2 // private Bytes ptr/len
        + 4 // Deallocation discriminant + max three-word payload
        + (size_of::<std::sync::Mutex<Option<Box<dyn Send + Sync>>>>()
            .div_ceil(size_of::<usize>())); // optional pool reservation
    Layout::from_size_align(words * size_of::<usize>(), align_of::<usize>())
        .map_err(|_| AliasError::Limit("Arrow Bytes Layout"))
}
// Conversion only erases the impossible error type, never a caller error.
fn layout<T, E>() -> Result<Layout, AliasError<E>> {
    arc_layout::<T, E>().map_err(|_| AliasError::Limit("Arc Layout"))
}

struct LeaseBundle<L, P> {
    _original: L,
    _controls: P,
}
// Dropping the original Buffer before its covering last lease is intentional.
struct BufferOwner<L, P> {
    original: Buffer,
    _shared: Arc<LeaseBundle<L, P>>,
}
impl<L, P> AsRef<[u8]> for BufferOwner<L, P> {
    fn as_ref(&self) -> &[u8] {
        self.original.as_slice()
    }
}

/// Allocation-free, data-copy-free shape pass. No `Array::to_data` call. Valid
/// Arrow is a prerequisite (the unsafe Array trait contract / checked producer).
/// Type IDs are checked against concrete finite arrays before construction.
pub fn quote<L, C: PhysicalControl>(
    batch: &RecordBatch,
    limits: Limits,
    control: &mut C,
) -> Result<Quote, AliasError<C::Error>> {
    let limits = limits.validate()?;
    if size_of::<usize>() != 8
        || align_of::<usize>() != 8
        || size_of::<Layout>() != 16
        || align_of::<Layout>() != 8
        || size_of::<Arc<dyn Send + Sync>>() != 16
        || size_of::<ArrayData>() < 4 * size_of::<arrow_array::ArrayRef>()
        || align_of::<ArrayData>() < align_of::<arrow_array::ArrayRef>()
    {
        return Err(AliasError::Unsupported("qualified 64-bit Layout profile"));
    }
    let mut m = Meter {
        control,
        limits,
        quote: Quote::default(),
    };
    m.check()?;
    if batch.num_columns() > limits.columns {
        return Err(AliasError::Limit("columns"));
    }
    if batch.num_rows() > limits.elements {
        return Err(AliasError::Limit("rows"));
    }
    // These are retained/compared independently of concrete child arrays.
    // Inspect every stored declaration graph before Arrow's comparisons run.
    let schema = batch.schema_ref();
    m.metadata(schema.metadata(), true)?;
    for field in schema.fields() {
        m.field(field, 0)?;
    }
    for array in batch.columns() {
        measure::<L, C>(array.as_ref(), 0, &mut m)?;
    }
    if m.quote.buffers == 0 {
        // True no-buffer output only: caller's separate P covers schema state.
        m.quote.requested_bytes = 0;
    } else {
        m.allocation(layout::<LeaseBundle<L, C::Permit>, _>()?)?;
    }
    if m.quote.requested_bytes > limits.requested_bytes {
        return Err(AliasError::Limit("requested storage"));
    }
    m.check()?;
    Ok(m.quote)
}

fn down<T: 'static, E>(a: &dyn Array) -> Result<&T, AliasError<E>> {
    a.as_any()
        .downcast_ref::<T>()
        .ok_or(AliasError::Unsupported("concrete Arrow array"))
}
fn measure<L, C: PhysicalControl>(
    a: &dyn Array,
    depth: usize,
    m: &mut Meter<'_, C>,
) -> Result<(), AliasError<C::Error>> {
    if depth > m.limits.depth {
        return Err(AliasError::Limit("depth"));
    }
    m.work((m.limits.depth + 1) * 128)?;
    m.quote.nodes = add(m.quote.nodes, 1)?;
    if m.quote.nodes > m.limits.nodes {
        return Err(AliasError::Limit("nodes"));
    }
    if a.len() > m.limits.elements {
        return Err(AliasError::Limit("elements"));
    }
    m.datatype(a.data_type(), 0)?;
    let (buffers, children, array_layout) = match a.data_type() {
        DataType::Boolean => {
            let a = down::<BooleanArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<BooleanArray, _>()?)
        }
        DataType::Int32 => {
            let a = down::<Int32Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Int32Array, _>()?)
        }
        DataType::Int64 => {
            let a = down::<Int64Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Int64Array, _>()?)
        }
        DataType::Float32 => {
            let a = down::<Float32Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Float32Array, _>()?)
        }
        DataType::Float64 => {
            let a = down::<Float64Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Float64Array, _>()?)
        }
        DataType::Date32 => {
            let a = down::<Date32Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Date32Array, _>()?)
        }
        DataType::Timestamp(TimeUnit::Microsecond, _) => {
            let a = down::<TimestampMicrosecondArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<TimestampMicrosecondArray, _>()?)
        }
        DataType::Decimal128(10, 5) => {
            let a = down::<Decimal128Array, _>(a)?;
            m.buffer::<L, C::Permit>(a.values().inner())?;
            (1, 0, layout::<Decimal128Array, _>()?)
        }
        DataType::Binary => {
            let a = down::<BinaryArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.offsets().inner().inner())?;
            m.buffer::<L, C::Permit>(a.values())?;
            (2, 0, layout::<BinaryArray, _>()?)
        }
        DataType::Utf8 => {
            let a = down::<StringArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.offsets().inner().inner())?;
            m.buffer::<L, C::Permit>(a.values())?;
            (2, 0, layout::<StringArray, _>()?)
        }
        DataType::List(_) => {
            let a = down::<ListArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.offsets().inner().inner())?;
            measure::<L, C>(a.values().as_ref(), depth + 1, m)?;
            (1, 1, layout::<ListArray, _>()?)
        }
        DataType::Struct(_) => {
            let a = down::<StructArray, _>(a)?;
            // Bound child count BEFORE loops/container constructors.
            if a.num_columns() > m.limits.columns {
                return Err(AliasError::Limit("struct width"));
            }
            if a.num_columns() == 0 {
                return Err(AliasError::Unsupported("bufferless struct"));
            }
            for child in a.columns() {
                measure::<L, C>(child.as_ref(), depth + 1, m)?;
            }
            // Rust's in-place collect can reuse the larger ArrayData allocation
            // and shrink to a capacity measured in ArrayRef elements. A len-
            // sized ArrayRef Vec is not a valid requested-storage bound. Price
            // one additional request up to the original child-data Layout.
            m.vec::<ArrayData>(a.num_columns())?; // make_array Struct fields bound
            (0, a.num_columns(), layout::<StructArray, _>()?)
        }
        DataType::Map(_, _) => {
            let a = down::<MapArray, _>(a)?;
            m.buffer::<L, C::Permit>(a.offsets().inner().inner())?;
            measure::<L, C>(a.entries(), depth + 1, m)?;
            // Arc<StructArray> for entries is conservatively included by measure,
            // although MapArray holds its entries by value.
            (1, 1, layout::<MapArray, _>()?)
        }
        DataType::Dictionary(_, _) => {
            return Err(AliasError::Unsupported("Arrow dictionary array"));
        }
        _ => return Err(AliasError::Unsupported("Arrow datatype")),
    };
    if let Some(n) = a.nulls() {
        m.buffer::<L, C::Permit>(n.inner().inner())?;
    }
    m.vec::<Buffer>(buffers)?;
    m.vec::<ArrayData>(children)?;
    // Each ancestor build recursively calls descendant validate(). This node
    // contributes one BufferSpec Vec per build at depths 0..=depth.
    m.vec::<BufferSpec>(
        buffers
            .checked_mul(depth + 1)
            .ok_or(AliasError::Limit("validation Layout"))?,
    )?;
    m.allocation(array_layout)?;
    // DataType clones in this profile contain only inline scalars / shared
    // Field/Fields/timezone Arcs. Dictionary's Box clones are deliberately excluded.
    Ok(())
}

/// Consume exactly one original checked batch lease. `control` must subdivide
/// the SAME operation's W. One prior reservation covers cumulative constructor
/// requests, so all temporary overlaps are included. No source handles are read.
pub fn attach<L, C>(
    mut input: Input<L>,
    limits: Limits,
    control: &mut C,
) -> Result<RecordBatch, AliasError<C::Error>>
where
    L: Send + Sync + 'static,
    C: PhysicalControl,
    C::Permit: Send + Sync + 'static,
{
    let q = quote::<L, C>(&input.batch, limits, control)?;
    if q.buffers == 0 {
        return Ok(input.batch);
    }
    let controls = control
        .reserve(
            u64::try_from(q.requested_bytes).map_err(|_| AliasError::Limit("requested storage"))?,
        )
        .map_err(AliasError::Interrupted)?;
    control.checkpoint().map_err(AliasError::Interrupted)?;
    // Root established before any new buffer/container; it outlives all error
    // cleanup. Struct fields and BufferOwner fields drop data before payments.
    let shared = Arc::new(LeaseBundle {
        _original: input.lease.take().expect("private original lease"),
        _controls: controls,
    });
    let (schema, mut columns, rows) = input.batch.into_parts();
    for column in &mut columns {
        let data = rebuild(column.as_ref(), &shared, control)?;
        control.checkpoint().map_err(AliasError::Interrupted)?;
        *column = make_array(data);
    }
    control.checkpoint().map_err(AliasError::Interrupted)?;
    // Reuses the original columns allocation. Safe constructor performs no
    // allocation on valid same-schema input; schema stays the original Arc.
    RecordBatch::try_new_with_options(
        schema,
        columns,
        &RecordBatchOptions::new().with_row_count(Some(rows)),
    )
    .map_err(AliasError::Arrow)
}
fn reserve_vec<T, E>(len: usize) -> Result<Vec<T>, AliasError<E>> {
    let mut result = Vec::new();
    #[cfg(test)]
    let reserved = crate::row_source::value_alias_tests::fallible(|| result.try_reserve_exact(len));
    #[cfg(not(test))]
    let reserved = result.try_reserve_exact(len);
    reserved.map_err(|_| AliasError::Allocation)?;
    Ok(result)
}
fn wrap<L, P, C: PhysicalControl>(
    b: &Buffer,
    shared: &Arc<LeaseBundle<L, P>>,
    control: &mut C,
) -> Result<Buffer, AliasError<C::Error>>
where
    L: Send + Sync + 'static,
    P: Send + Sync + 'static,
{
    control.checkpoint().map_err(AliasError::Interrupted)?;
    Ok(Buffer::from(Bytes::from_owner(BufferOwner {
        original: b.clone(),
        _shared: Arc::clone(shared),
    })))
}
fn rebuild<L, P, C: PhysicalControl>(
    a: &dyn Array,
    shared: &Arc<LeaseBundle<L, P>>,
    control: &mut C,
) -> Result<ArrayData, AliasError<C::Error>>
where
    L: Send + Sync + 'static,
    P: Send + Sync + 'static,
{
    control.checkpoint().map_err(AliasError::Interrupted)?;
    let (nb, nc) = match a.data_type() {
        DataType::Boolean
        | DataType::Int32
        | DataType::Int64
        | DataType::Float32
        | DataType::Float64
        | DataType::Date32
        | DataType::Timestamp(TimeUnit::Microsecond, _)
        | DataType::Decimal128(10, 5) => (1, 0),
        DataType::Binary | DataType::Utf8 => (2, 0),
        DataType::List(_) | DataType::Map(_, _) => (1, 1),
        DataType::Struct(_) => (0, down::<StructArray, _>(a)?.num_columns()),
        _ => return Err(AliasError::Unsupported("preflight invariant")),
    };
    let mut buffers = reserve_vec(nb)?;
    let mut children = reserve_vec(nc)?;
    let mut offset = 0;
    match a.data_type() {
        DataType::Boolean => {
            let a = down::<BooleanArray, _>(a)?;
            offset = a.values().offset();
            buffers.push(wrap(a.values().inner(), shared, control)?);
        }
        DataType::Int32 => buffers.push(wrap(
            down::<Int32Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Int64 => buffers.push(wrap(
            down::<Int64Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Float32 => buffers.push(wrap(
            down::<Float32Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Float64 => buffers.push(wrap(
            down::<Float64Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Date32 => buffers.push(wrap(
            down::<Date32Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Timestamp(TimeUnit::Microsecond, _) => buffers.push(wrap(
            down::<TimestampMicrosecondArray, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Decimal128(10, 5) => buffers.push(wrap(
            down::<Decimal128Array, _>(a)?.values().inner(),
            shared,
            control,
        )?),
        DataType::Binary => {
            let a = down::<BinaryArray, _>(a)?;
            buffers.push(wrap(a.offsets().inner().inner(), shared, control)?);
            buffers.push(wrap(a.values(), shared, control)?);
        }
        DataType::Utf8 => {
            let a = down::<StringArray, _>(a)?;
            buffers.push(wrap(a.offsets().inner().inner(), shared, control)?);
            buffers.push(wrap(a.values(), shared, control)?);
        }
        DataType::List(_) => {
            let a = down::<ListArray, _>(a)?;
            buffers.push(wrap(a.offsets().inner().inner(), shared, control)?);
            children.push(rebuild(a.values().as_ref(), shared, control)?);
        }
        DataType::Struct(_) => {
            for child in down::<StructArray, _>(a)?.columns() {
                children.push(rebuild(child.as_ref(), shared, control)?);
            }
        }
        DataType::Map(_, _) => {
            let a = down::<MapArray, _>(a)?;
            buffers.push(wrap(a.offsets().inner().inner(), shared, control)?);
            children.push(rebuild(a.entries(), shared, control)?);
        }
        _ => return Err(AliasError::Unsupported("preflight invariant")),
    }
    let nulls = a
        .nulls()
        .map(|nulls| {
            let b = nulls.inner();
            wrap(b.inner(), shared, control)
                .map(|b| NullBuffer::new(BooleanBuffer::new(b, nulls.offset(), nulls.len())))
        })
        .transpose()?;
    control.checkpoint().map_err(AliasError::Interrupted)?;
    ArrayData::builder(a.data_type().clone())
        .len(a.len())
        .offset(offset)
        .buffers(buffers)
        .child_data(children)
        .nulls(nulls)
        .build()
        .map_err(AliasError::Arrow)
}
