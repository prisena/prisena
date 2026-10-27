//! Private value handoff for the finite append reader; no reader/source authority.
//!
//! A checked decoder gives us an owning batch and its original physical lease.
//! Every forwarded Arrow buffer independently retains that same lease plus one
//! original execution-W reservation for these new wrapper allocations. There is
//! no parallel batch/lease registry. This module neither pays the original data
//! twice nor creates a Task, runtime, source grant or new funding allowance.
//!
//! The logical schema must already have its own original planning payment and
//! result owner. Buffer aliases cannot keep a separate SchemaRef paid. The
//! caller must bind physical field IDs/types before this handoff; equal labels
//! here are only a defensive coherence check, not schema-ID admission.

use std::alloc::Layout;
use std::fmt;
use std::mem::{align_of, size_of};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use datafusion::arrow::array::{
    Array, ArrayRef, BooleanArray, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, SchemaRef};
use datafusion::execution::memory_pool::MemoryPool;
use prisena_plugin_sdk::query_funding::{FundingError, QueryWorkingOwner, WorkingLease};

const MAX_COLUMNS: usize = 32;
const MAX_ROWS: usize = 256;
const MAX_FIELD_NAME_BYTES: usize = 4096;
const MAX_BUFFER_BYTES: usize = 32 * 1024 * 1024;
const MAX_REFERENCED_BYTES: usize = 64 * 1024 * 1024;
const MAX_LEASE_BYTES: usize = 4096;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Boolean,
    Int32,
    Int64,
    Utf8,
}
fn closed_kind(data_type: &DataType) -> Option<Kind> {
    match data_type {
        DataType::Boolean => Some(Kind::Boolean),
        DataType::Int32 => Some(Kind::Int32),
        DataType::Int64 => Some(Kind::Int64),
        DataType::Utf8 => Some(Kind::Utf8),
        _ => None,
    }
}

/// Static, allocation-free refusal; never retains a source string or Arrow error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ForwardError {
    Platform,
    Arithmetic,
    Limit,
    Unsupported,
    Schema,
    Shape,
    Allocation,
    Funding(FundingError),
}
impl fmt::Display for ForwardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Platform => "Paimon value handoff requires the checked macOS 64-bit profile",
            Self::Arithmetic => "Paimon value handoff accounting overflowed",
            Self::Limit => "Paimon value handoff exceeded its finite profile",
            Self::Unsupported => "Paimon value handoff encountered an unsupported Arrow type",
            Self::Schema => "Paimon value handoff schema differs from the admitted schema",
            Self::Shape => "Paimon value handoff encountered an invalid Arrow buffer shape",
            Self::Allocation => "Paimon value handoff could not allocate its paid column slots",
            Self::Funding(_) => {
                "Paimon value handoff could not reserve its original working credit"
            }
        })
    }
}
impl std::error::Error for ForwardError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(cause) => Some(cause),
            _ => None,
        }
    }
}

/// Drop the decoder's complete payload BEFORE its physical lease on every exit.
/// Construct directly from the checked physical batch's one consuming into_parts.
/// The caller must not split the tuple into independently retained raw aliases.
/// L must contain covering original physical/value credit, without a strong
/// readable Session/Task/runtime back-reference. This type cannot establish that
/// source-specific requirement on behalf of a decoder adapter.
pub(super) struct LeasedBatch<L> {
    batch: RecordBatch,
    first_physical_row: Option<u64>,
    physical: Option<L>,
}
impl<L> LeasedBatch<L> {
    pub(super) fn from_parts((batch, first_physical_row, lease): (RecordBatch, u64, L)) -> Self {
        Self {
            batch,
            first_physical_row: Some(first_physical_row),
            physical: Some(lease),
        }
    }
    /// Owned logical output has no physical-row ordinal. It uses the same paid
    /// buffer handoff, without inventing source provenance for merged values.
    pub(super) fn from_owned_values(batch: RecordBatch, lease: L) -> Self {
        Self {
            batch,
            first_physical_row: None,
            physical: Some(lease),
        }
    }
    /// Borrow only while the original lease remains in this hold. PK callers
    /// copy values into separately prepaid storage; raw aliases must not escape.
    pub(super) fn batch_ref(&self) -> &RecordBatch {
        &self.batch
    }
    pub(super) fn first_physical_row(&self) -> Option<u64> {
        self.first_physical_row
    }
}

struct Payment<L> {
    // Physical owners/permits retire before the wrapper reservation that owns
    // this token's allocation. Field order is part of the unwind contract.
    _physical: Option<L>,
    _storage: WorkingLease,
}
struct BufferOwner<L> {
    original: Buffer,
    // Last field: do not release the physical payment before this original
    // buffer alias. Bytes::from_owner safely pins the entire owning value.
    _payment: Arc<Payment<L>>,
}
impl<L> AsRef<[u8]> for BufferOwner<L> {
    fn as_ref(&self) -> &[u8] {
        self.original.as_slice()
    }
}
struct ForwardHold<L> {
    columns: Vec<ArrayRef>,
    original: LeasedBatch<L>,
    // Last field also protects partially rebuilt arrays and the original batch
    // when a constructor/consumer unwinds before returning the final batch.
    payment: Arc<Payment<L>>,
}

/// Worst-case new wrapper Layout for this closed 32-column profile. Payload
/// bytes remain covered by the physical lease; schema storage is caller P.
/// This quote is pure and grants no production W default or allocator proof.
pub(super) fn maximum_wrapper_bytes<L>() -> Result<usize, ForwardError> {
    check_platform::<L>()?;
    let largest_array = [
        arc_bytes::<BooleanArray>()?,
        arc_bytes::<Int32Array>()?,
        arc_bytes::<Int64Array>()?,
        arc_bytes::<StringArray>()?,
    ]
    .into_iter()
    .max()
    .ok_or(ForwardError::Arithmetic)?;
    let per_column = add(largest_array, mul(buffer_wrapper_bytes::<L>()?, 3)?)?;
    add(
        arc_bytes::<Payment<L>>()?,
        mul(add(per_column, size_of::<ArrayRef>())?, MAX_COLUMNS)?,
    )
}

/// Validate the entire finite shape and quote all NEW native allocations before
/// reserve/Arc/Bytes/Vec construction. This never calls Array::to_data(), which
/// would allocate intermediate buffer/child vectors even on the quote path.
pub(super) fn requested_wrapper_bytes<L>(
    input: &LeasedBatch<L>,
    logical_schema: &SchemaRef,
) -> Result<usize, ForwardError> {
    check_platform::<L>()?;
    let batch = &input.batch;
    let count = batch.num_columns();
    if count == 0 || count > MAX_COLUMNS || batch.num_rows() > MAX_ROWS {
        return Err(ForwardError::Limit);
    }
    if logical_schema.fields().len() != count || batch.schema_ref().fields().len() != count {
        return Err(ForwardError::Schema);
    }
    let mut quote = add(
        arc_bytes::<Payment<L>>()?,
        mul(count, size_of::<ArrayRef>())?,
    )?;
    let mut referenced_bytes = 0;
    for (index, array) in batch.columns().iter().enumerate() {
        let physical = &batch.schema_ref().fields()[index];
        let logical = &logical_schema.fields()[index];
        // Classify before comparing schemas: equality on an unsupported nested
        // DataType could recursively traverse source-controlled child shapes.
        let kind = closed_kind(logical.data_type()).ok_or(ForwardError::Unsupported)?;
        if closed_kind(physical.data_type()) != Some(kind)
            || closed_kind(array.data_type()) != Some(kind)
        {
            return Err(ForwardError::Schema);
        }
        if physical.name().len() > MAX_FIELD_NAME_BYTES
            || logical.name().len() > MAX_FIELD_NAME_BYTES
        {
            return Err(ForwardError::Limit);
        }
        if physical.name() != logical.name() || physical.is_nullable() != logical.is_nullable() {
            return Err(ForwardError::Schema);
        }
        if array.len() != batch.num_rows() || (!logical.is_nullable() && array.null_count() != 0) {
            return Err(ForwardError::Shape);
        }
        if let Some(nulls) = array.nulls() {
            if nulls.len() != array.len() {
                return Err(ForwardError::Shape);
            }
            check_bits(nulls.inner())?;
            charge_buffer::<L>(nulls.inner().inner(), &mut referenced_bytes, &mut quote)?;
        }
        match kind {
            Kind::Boolean => {
                let array = concrete::<BooleanArray>(array)?;
                check_bits(array.values())?;
                charge_buffer::<L>(array.values().inner(), &mut referenced_bytes, &mut quote)?;
                quote = add(quote, arc_bytes::<BooleanArray>()?)?;
            }
            Kind::Int32 => {
                let array = concrete::<Int32Array>(array)?;
                check_scalar::<i32>(array.values().inner(), array.len())?;
                charge_buffer::<L>(array.values().inner(), &mut referenced_bytes, &mut quote)?;
                quote = add(quote, arc_bytes::<Int32Array>()?)?;
            }
            Kind::Int64 => {
                let array = concrete::<Int64Array>(array)?;
                check_scalar::<i64>(array.values().inner(), array.len())?;
                charge_buffer::<L>(array.values().inner(), &mut referenced_bytes, &mut quote)?;
                quote = add(quote, arc_bytes::<Int64Array>()?)?;
            }
            Kind::Utf8 => {
                let array = concrete::<StringArray>(array)?;
                let offsets = array.offsets();
                let offset_count = add(array.len(), 1)?;
                if offsets.len() != offset_count {
                    return Err(ForwardError::Shape);
                }
                check_scalar::<i32>(offsets.inner().inner(), offset_count)?;
                // Bound all bytes BEFORE UTF-8 validation or iterating offsets.
                charge_buffer::<L>(offsets.inner().inner(), &mut referenced_bytes, &mut quote)?;
                charge_buffer::<L>(array.values(), &mut referenced_bytes, &mut quote)?;
                let text = std::str::from_utf8(array.values().as_slice())
                    .map_err(|_| ForwardError::Shape)?;
                let mut previous = 0;
                for (ordinal, &offset) in offsets.iter().enumerate() {
                    let offset = usize::try_from(offset).map_err(|_| ForwardError::Shape)?;
                    if (ordinal != 0 && offset < previous) || !text.is_char_boundary(offset) {
                        return Err(ForwardError::Shape);
                    }
                    previous = offset;
                }
                quote = add(quote, arc_bytes::<StringArray>()?)?;
            }
        }
    }
    Ok(quote)
}

/// The caller supplies the SAME original W used by the physical decoder. The
/// output has the separately paid logical schema and original first-row value.
/// Every output buffer is zero-copy and keeps the physical/wrapper payments
/// through its own last alias, including non-byte-aligned null/Boolean slices.
/// All output alias containers subsequently created by a consumer still need
/// that consumer's prior admission; this quote covers only these constructors.
pub(super) fn forward<L: Send + Sync + 'static>(
    input: LeasedBatch<L>,
    logical_schema: SchemaRef,
    working: &QueryWorkingOwner,
) -> Result<(RecordBatch, u64), ForwardError> {
    let first = input.first_physical_row.ok_or(ForwardError::Shape)?;
    let batch = forward_values_inner(input, logical_schema, working)?;
    Ok((batch, first))
}

/// Value-only owned output shares all original alias/accounting constructors;
/// it supplies no physical-row observation and returns none.
pub(super) fn forward_owned_values<L: Send + Sync + 'static>(
    input: LeasedBatch<L>,
    logical_schema: SchemaRef,
    working: &QueryWorkingOwner,
) -> Result<RecordBatch, ForwardError> {
    if input.first_physical_row.is_some() {
        return Err(ForwardError::Shape);
    }
    forward_values_inner(input, logical_schema, working)
}

fn forward_values_inner<L: Send + Sync + 'static>(
    input: LeasedBatch<L>,
    logical_schema: SchemaRef,
    working: &QueryWorkingOwner,
) -> Result<RecordBatch, ForwardError> {
    let bytes = requested_wrapper_bytes(&input, &logical_schema)?;
    let storage = working.reserve(bytes).map_err(ForwardError::Funding)?;
    #[cfg(test)]
    test_construction_step(0);
    let mut hold = ForwardHold {
        columns: Vec::new(),
        original: input,
        payment: Arc::new(Payment {
            _physical: None,
            _storage: storage,
        }),
    };
    // Get the unique target BEFORE removing the original lease. No fallible or
    // user-controlled operation can intervene between take and attachment.
    let payment = Arc::get_mut(&mut hold.payment).ok_or(ForwardError::Shape)?;
    payment._physical = hold.original.physical.take();
    #[cfg(test)]
    test_construction_step(1);
    hold.columns
        .try_reserve_exact(hold.original.batch.num_columns())
        .map_err(|_| ForwardError::Allocation)?;
    for index in 0..hold.original.batch.num_columns() {
        let array = rebuild(hold.original.batch.column(index), &hold.payment)?;
        hold.columns.push(array);
        #[cfg(test)]
        test_construction_step(2);
    }
    #[cfg(test)]
    test_construction_step(3);
    // Coherence was checked before reserve; this only repeats bounded Arrow
    // validation. On error, the callee's moved columns drop before hold/payment.
    let batch = RecordBatch::try_new(logical_schema, std::mem::take(&mut hold.columns))
        .map_err(|_| ForwardError::Shape)?;
    #[cfg(test)]
    test_construction_step(4);
    Ok(batch)
}

fn rebuild<L: Send + Sync + 'static>(
    array: &ArrayRef,
    payment: &Arc<Payment<L>>,
) -> Result<ArrayRef, ForwardError> {
    let nulls = array.nulls().map(|nulls| {
        let bits = nulls.inner();
        NullBuffer::new(BooleanBuffer::new(
            wrap(bits.inner(), payment),
            bits.offset(),
            bits.len(),
        ))
    });
    Ok(match array.data_type() {
        DataType::Boolean => {
            let array = concrete::<BooleanArray>(array)?;
            let values = array.values();
            Arc::new(BooleanArray::new(
                BooleanBuffer::new(wrap(values.inner(), payment), values.offset(), values.len()),
                nulls,
            ))
        }
        DataType::Int32 => {
            let array = concrete::<Int32Array>(array)?;
            Arc::new(Int32Array::new(
                ScalarBuffer::new(wrap(array.values().inner(), payment), 0, array.len()),
                nulls,
            ))
        }
        DataType::Int64 => {
            let array = concrete::<Int64Array>(array)?;
            Arc::new(Int64Array::new(
                ScalarBuffer::new(wrap(array.values().inner(), payment), 0, array.len()),
                nulls,
            ))
        }
        DataType::Utf8 => {
            let array = concrete::<StringArray>(array)?;
            let offsets = OffsetBuffer::new(ScalarBuffer::new(
                wrap(array.offsets().inner().inner(), payment),
                0,
                array.offsets().len(),
            ));
            Arc::new(
                StringArray::try_new(offsets, wrap(array.values(), payment), nulls)
                    .map_err(|_| ForwardError::Shape)?,
            )
        }
        _ => return Err(ForwardError::Unsupported),
    })
}
fn wrap<L: Send + Sync + 'static>(buffer: &Buffer, payment: &Arc<Payment<L>>) -> Buffer {
    Buffer::from(bytes::Bytes::from_owner(BufferOwner {
        original: buffer.clone(),
        _payment: Arc::clone(payment),
    }))
}
fn concrete<T: Array + 'static>(array: &ArrayRef) -> Result<&T, ForwardError> {
    array
        .as_any()
        .downcast_ref::<T>()
        .ok_or(ForwardError::Shape)
}
fn check_bits(bits: &BooleanBuffer) -> Result<(), ForwardError> {
    if add(bits.offset(), bits.len())? > mul(bits.inner().len(), 8)? {
        return Err(ForwardError::Shape);
    }
    Ok(())
}
fn check_scalar<T>(buffer: &Buffer, count: usize) -> Result<(), ForwardError> {
    if buffer.len() != mul(count, size_of::<T>())?
        || !(buffer.as_ptr() as usize).is_multiple_of(align_of::<T>())
    {
        return Err(ForwardError::Shape);
    }
    Ok(())
}
fn charge_buffer<L>(
    buffer: &Buffer,
    referenced: &mut usize,
    quote: &mut usize,
) -> Result<(), ForwardError> {
    if buffer.len() > MAX_BUFFER_BYTES {
        return Err(ForwardError::Limit);
    }
    *referenced = add(*referenced, buffer.len())?;
    if *referenced > MAX_REFERENCED_BYTES {
        return Err(ForwardError::Limit);
    }
    *quote = add(*quote, buffer_wrapper_bytes::<L>()?)?;
    Ok(())
}
fn check_platform<L>() -> Result<(), ForwardError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        return Err(ForwardError::Platform);
    }
    if size_of::<L>() > MAX_LEASE_BYTES || align_of::<L>() > 64 {
        return Err(ForwardError::Limit);
    }
    Ok(())
}
fn buffer_wrapper_bytes<L>() -> Result<usize, ForwardError> {
    // bytes1.12.1 Owned<T> is repr(C): one AtomicUsize then the pinned owner.
    let owned = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<BufferOwner<L>>())
        .map_err(|_| ForwardError::Arithmetic)?
        .0
        .pad_to_align()
        .size();
    // Arrow59.3's private Bytes has ptr+len+Deallocation (five words). Six
    // words conservatively include its existing enum/padding. Optional pool
    // storage is a Mutex<Option<Box<dyn MemoryReservation>>> (fat pointer),
    // covered by this same-sized public trait-object surrogate. This path does
    // not claim a pool reservation or lock/allocate that optional Mutex.
    let arrow_bytes = arc_bytes::<([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>()?;
    add(add(owned, arc_bytes::<bytes::Bytes>()?)?, arrow_bytes)
}
fn arc_bytes<T>() -> Result<usize, ForwardError> {
    // Exact selected Rust1.98 std ArcInner repr(C), not an allocator/RSS margin.
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| ForwardError::Arithmetic)
}
fn add(a: usize, b: usize) -> Result<usize, ForwardError> {
    a.checked_add(b).ok_or(ForwardError::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, ForwardError> {
    a.checked_mul(b).ok_or(ForwardError::Arithmetic)
}

#[cfg(test)]
thread_local! {
    static CONSTRUCTION_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PANIC_AT_STEP: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
fn test_construction_step(step: u8) {
    CONSTRUCTION_STEPS.with(|count| count.set(count.get() + 1));
    PANIC_AT_STEP.with(|selected| {
        super::append_test_alloc::test_framework(|| {
            assert_ne!(selected.get(), Some(step), "test-only constructor unwind");
        });
    });
}

#[cfg(test)]
#[path = "append_arrays_tests.rs"]
mod tests;
