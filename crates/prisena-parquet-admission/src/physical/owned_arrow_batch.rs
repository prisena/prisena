//! Zero-copy flat Arrow aliases over the exact original checked range batch.
//! This moves existing payload/lease ownership; callers still prove original
//! P/W/Job/source identity and keep the separately-paid target schema alive.
use std::alloc::Layout;
use std::sync::{Arc, atomic::AtomicUsize};

use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int32Array, Int64Array, RecordBatch,
    StringArray,
};
use arrow_buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use arrow_schema::{DataType, SchemaRef};
use bytes::Bytes;

use super::cursor;
use super::{PhysicalControl, PhysicalError, RangeBatchLease, RangePhysicalBatch};
type Result<T, E> = std::result::Result<T, PhysicalError<E>>;

struct BatchOwner<S, P, M, O, W> {
    original: RecordBatch,
    _lease: RangeBatchLease<S, P, M, O>,
    // The unwrapped batch + original helper lease die before new controls.
    _forwarding: W,
}
struct BufferOwner<S, P, M, O, W> {
    original: Buffer,
    _batch: Arc<BatchOwner<S, P, M, O, W>>,
}
impl<S, P, M, O, W> AsRef<[u8]> for BufferOwner<S, P, M, O, W> {
    fn as_ref(&self) -> &[u8] {
        self.original.as_slice()
    }
}
/// Each data/offset/validity Buffer owns the same original helper batch/lease
/// and original-control forwarding permit. Clones/slices keep that owner after
/// iterator EOF. The caller's target SchemaRef needs its own original P owner;
/// no arbitrary bare schema Arc gains payment from buffer forwarding.
pub struct ForwardedRangeBatch {
    batch: RecordBatch,
    first_physical_row: u64,
}
impl ForwardedRangeBatch {
    pub fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    pub fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
    pub fn into_parts(self) -> (RecordBatch, u64) {
        (self.batch, self.first_physical_row)
    }
}
fn add<E>(a: u64, b: u64) -> Result<u64, E> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("range Arrow forwarding storage"))
}
fn mul<E>(a: usize, b: u64) -> Result<u64, E> {
    (a as u64)
        .checked_mul(b)
        .ok_or(PhysicalError::Limit("range Arrow forwarding storage"))
}
fn array_bytes<E>(array: &dyn Array) -> Result<(u64, usize), E> {
    let (body, buffers) = match array.data_type() {
        DataType::Boolean => (cursor::arc_bytes::<BooleanArray, E>()?, 1usize),
        DataType::Int32 => (cursor::arc_bytes::<Int32Array, E>()?, 1),
        DataType::Int64 => (cursor::arc_bytes::<Int64Array, E>()?, 1),
        DataType::Float64 => (cursor::arc_bytes::<Float64Array, E>()?, 1),
        DataType::Utf8 => (cursor::arc_bytes::<StringArray, E>()?, 2),
        DataType::Binary => (cursor::arc_bytes::<BinaryArray, E>()?, 2),
        _ => {
            return Err(PhysicalError::Unsupported(
                "range Arrow forwarding flat scalar profile",
            ));
        }
    };
    Ok((body, buffers + usize::from(array.nulls().is_some())))
}
fn buffer_bytes<S, P, M, O, W, E>() -> Result<u64, E> {
    // Exact bytes1.12.1 Owned<T> repr(C) AtomicUsize + actual owner. Buffer::from
    // then allocates Arc<bytes::Bytes> and arrow-buffer59.3's internal Bytes.
    let owner = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<BufferOwner<S, P, M, O, W>>())
        .map_err(|_| PhysicalError::Limit("range Bytes owner layout"))?
        .0
        .pad_to_align()
        .size() as u64;
    // Complete selected ArrowBytes feature union from bytes.rs: ptr/len plus
    // Deallocation(3words), optional real fat-pointer Mutex pool reservation.
    // No user pool is invoked. The selected macOS std native lock term is64B,
    // separately included rather than hidden in size_of::<Buffer>.
    if !cfg!(target_os = "macos") || std::mem::size_of::<usize>() != 8 {
        return Err(PhysicalError::Unsupported(
            "range Arrow forwarding platform",
        ));
    }
    let bytes_layout = Layout::new::<[usize; 5]>()
        .extend(Layout::new::<
            std::sync::Mutex<Option<Box<dyn std::any::Any + Send + Sync>>>,
        >())
        .map_err(|_| PhysicalError::Limit("range ArrowBytes layout"))?
        .0
        .pad_to_align();
    let arrow_arc = Layout::new::<[AtomicUsize; 2]>()
        .extend(bytes_layout)
        .map_err(|_| PhysicalError::Limit("range ArrowBytes Arc layout"))?
        .0
        .pad_to_align()
        .size() as u64;
    add(
        add(owner, cursor::arc_bytes::<Bytes, E>()?)?,
        add(arrow_arc, 64)?,
    )
}
impl<S, P, M, O> RangePhysicalBatch<S, P, M, O> {
    /// Pure new control storage only. Payload buffers and the original helper
    /// lease stay unwrapped/zero-copy. Actual constructor always recomputes for
    /// its concrete supplied control Permit; a generic quote grants no credit.
    pub fn forwarding_bytes<W, E>(&self) -> Result<u64, E> {
        if self.batch().num_columns() == 0 {
            return Err(PhysicalError::Unsupported(
                "range Arrow forwarding physical column",
            ));
        }
        let mut total = add(
            cursor::arc_bytes::<BatchOwner<S, P, M, O, W>, E>()?,
            mul(
                self.batch().num_columns(),
                std::mem::size_of::<ArrayRef>() as u64,
            )?,
        )?;
        let each = buffer_bytes::<S, P, M, O, W, E>()?;
        for array in self.batch().columns() {
            let (body, n) = array_bytes(array.as_ref())?;
            total = add(add(total, body)?, mul(n, each)?)?;
        }
        Ok(total)
    }
    /// Transfer only the original checked batch. The trusted native caller
    /// supplies this batch's same original W/control and its prior-paid schema;
    /// clone, a matching pool, or this neutral trait supplies no new authority.
    pub fn forward<C: PhysicalControl>(
        self,
        schema: SchemaRef,
        control: &mut C,
    ) -> Result<ForwardedRangeBatch, C::Error>
    where
        S: Send + Sync + 'static,
        P: Send + Sync + 'static,
        M: Send + Sync + 'static,
        O: Send + Sync + 'static,
        C::Permit: Send + Sync + 'static,
    {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        if schema.fields() != self.batch().schema_ref().fields() {
            return Err(PhysicalError::Invalid("range Arrow forwarding schema"));
        }
        let payment = control
            .reserve(self.forwarding_bytes::<C::Permit, C::Error>()?)
            .map_err(PhysicalError::Interrupted)?;
        let (original, first_physical_row, lease) = self.into_parts();
        let owner = Arc::new(BatchOwner {
            original,
            _lease: lease,
            _forwarding: payment,
        });
        let mut columns = Vec::with_capacity(owner.original.num_columns());
        for array in owner.original.columns() {
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            columns.push(forward_array(array, &owner));
        }
        // Checked helper's concrete flat arrays plus unchanged schema/types,
        // lengths/offsets/validity preserve the original batch invariants.
        let batch = RecordBatch::try_new(schema, columns)
            .expect("same checked physical columns preserve batch invariants");
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        Ok(ForwardedRangeBatch {
            batch,
            first_physical_row,
        })
    }
}
fn buffer<S, P, M, O, W>(original: Buffer, owner: &Arc<BatchOwner<S, P, M, O, W>>) -> Buffer
where
    S: Send + Sync + 'static,
    P: Send + Sync + 'static,
    M: Send + Sync + 'static,
    O: Send + Sync + 'static,
    W: Send + Sync + 'static,
{
    Buffer::from(Bytes::from_owner(BufferOwner {
        original,
        _batch: owner.clone(),
    }))
}
fn nulls<S, P, M, O, W>(
    original: Option<NullBuffer>,
    owner: &Arc<BatchOwner<S, P, M, O, W>>,
) -> Option<NullBuffer>
where
    S: Send + Sync + 'static,
    P: Send + Sync + 'static,
    M: Send + Sync + 'static,
    O: Send + Sync + 'static,
    W: Send + Sync + 'static,
{
    original.map(|nulls| {
        NullBuffer::new(BooleanBuffer::new(
            buffer(nulls.buffer().clone(), owner),
            nulls.offset(),
            nulls.len(),
        ))
    })
}
fn forward_array<S, P, M, O, W>(
    array: &ArrayRef,
    owner: &Arc<BatchOwner<S, P, M, O, W>>,
) -> ArrayRef
where
    S: Send + Sync + 'static,
    P: Send + Sync + 'static,
    M: Send + Sync + 'static,
    O: Send + Sync + 'static,
    W: Send + Sync + 'static,
{
    match array.data_type() {
        DataType::Boolean => {
            let (values, valid) = array
                .as_any()
                .downcast_ref::<BooleanArray>()
                .expect("checked BooleanArray")
                .clone()
                .into_parts();
            Arc::new(BooleanArray::new(
                BooleanBuffer::new(
                    buffer(values.inner().clone(), owner),
                    values.offset(),
                    values.len(),
                ),
                nulls(valid, owner),
            ))
        }
        DataType::Int32 => {
            let (_, values, valid) = array
                .as_any()
                .downcast_ref::<Int32Array>()
                .expect("checked Int32Array")
                .clone()
                .into_parts();
            Arc::new(Int32Array::new(
                ScalarBuffer::from(buffer(values.into_inner(), owner)),
                nulls(valid, owner),
            ))
        }
        DataType::Int64 => {
            let (_, values, valid) = array
                .as_any()
                .downcast_ref::<Int64Array>()
                .expect("checked Int64Array")
                .clone()
                .into_parts();
            Arc::new(Int64Array::new(
                ScalarBuffer::from(buffer(values.into_inner(), owner)),
                nulls(valid, owner),
            ))
        }
        DataType::Float64 => {
            let (_, values, valid) = array
                .as_any()
                .downcast_ref::<Float64Array>()
                .expect("checked Float64Array")
                .clone()
                .into_parts();
            Arc::new(Float64Array::new(
                ScalarBuffer::from(buffer(values.into_inner(), owner)),
                nulls(valid, owner),
            ))
        }
        DataType::Utf8 => {
            let (offsets, values, valid) = array
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("checked StringArray")
                .clone()
                .into_parts();
            Arc::new(StringArray::new(
                OffsetBuffer::new(ScalarBuffer::from(buffer(
                    offsets.into_inner().into_inner(),
                    owner,
                ))),
                buffer(values, owner),
                nulls(valid, owner),
            ))
        }
        DataType::Binary => {
            let (offsets, values, valid) = array
                .as_any()
                .downcast_ref::<BinaryArray>()
                .expect("checked BinaryArray")
                .clone()
                .into_parts();
            Arc::new(BinaryArray::new(
                OffsetBuffer::new(ScalarBuffer::from(buffer(
                    offsets.into_inner().into_inner(),
                    owner,
                ))),
                buffer(values, owner),
                nulls(valid, owner),
            ))
        }
        _ => unreachable!("forwarding quote checked the private reader profile before allocation"),
    }
}
