//! Zero-copy Arrow views whose individual buffers retain the original helper
//! lease and its same-W forwarding payment. This is a flat checked-reader
//! handoff, not a general Arrow object-graph or schema-alias funding policy.
use super::{HeldRangeBatch, HeldRangeScope, RangeError};
use deltalake_core::datafusion::arrow::{
    array::{
        Array, ArrayRef, BinaryArray, BooleanArray, DictionaryArray, Int32Array, Int64Array,
        StringArray, UInt16Array, builder::StringBuilder,
    },
    buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer},
    datatypes::{DataType, SchemaRef, UInt16Type},
    record_batch::RecordBatch,
};
use deltalake_core::delta_datafusion::native_layout;
use prisena_plugin_sdk::query_funding::WorkingLease;
use prisena_plugin_sdk::table_source_test_support::Bytes;
use std::{
    alloc::Layout,
    sync::{Arc, Weak, atomic::AtomicUsize},
};

struct BatchOwner {
    original: HeldRangeBatch,
    additional: Option<ArrayRef>,
    _source_payment: Option<Arc<super::super::query_execution::PlanningPayment>>,
    // Payload and its original physical lease drop before forwarding credit.
    _forwarding: WorkingLease,
}
struct BufferOwner {
    original: Buffer,
    _batch: Arc<BatchOwner>,
}
impl AsRef<[u8]> for BufferOwner {
    fn as_ref(&self) -> &[u8] {
        self.original.as_slice()
    }
}

/// Observation only; this Weak cannot mint a read, working owner or credit.
#[derive(Clone)]
pub struct ForwardedBatchWitness(Weak<BatchOwner>);
impl ForwardedBatchWitness {
    pub fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }
}
/// Schema remains the original P-covered schema. Each returned data/validity
/// buffer independently holds the original physical batch and W payment,
/// including after ArrayRef/ArrayData/Buffer clones and slices escape this view.
pub struct ForwardedRangeBatch {
    batch: RecordBatch,
    first_physical_row: u64,
    witness: ForwardedBatchWitness,
}
impl ForwardedRangeBatch {
    pub fn batch(&self) -> &RecordBatch {
        &self.batch
    }
    pub fn first_physical_row(&self) -> u64 {
        self.first_physical_row
    }
    pub fn witness(&self) -> ForwardedBatchWitness {
        self.witness.clone()
    }
    pub fn into_batch(self) -> RecordBatch {
        self.batch
    }
}

fn sum(a: usize, b: usize) -> Result<usize, RangeError> {
    a.checked_add(b)
        .ok_or(RangeError::Invalid("Arrow forwarding arithmetic"))
}
fn array_bytes(array: &dyn Array) -> Result<(usize, usize), RangeError> {
    let (body, buffers) = match array.data_type() {
        DataType::Boolean => (native_layout::arc_bytes::<BooleanArray>(), 1usize),
        DataType::Int32 => (native_layout::arc_bytes::<Int32Array>(), 1),
        DataType::Int64 => (native_layout::arc_bytes::<Int64Array>(), 1),
        DataType::Utf8 => (native_layout::arc_bytes::<StringArray>(), 2),
        DataType::Binary => (native_layout::arc_bytes::<BinaryArray>(), 2),
        _ => return Err(RangeError::Invalid("Arrow forwarding flat scalar profile")),
    };
    let body = body.map_err(|_| RangeError::Invalid("Arrow forwarding Layout"))?;
    Ok((body, sum(buffers, usize::from(array.nulls().is_some()))?))
}
fn buffer_bytes() -> Result<usize, RangeError> {
    // bytes1.12.1 Owned<T> is repr(C): AtomicUsize followed by the actual T.
    // Arrow's conversion then makes Arc<bytes::Bytes> and Arc<ArrowBytes>.
    // The existing inventoried getter covers Arrow's selected feature union.
    let owner = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<BufferOwner>())
        .map_err(|_| RangeError::Invalid("Arrow forwarding owner Layout"))?
        .0
        .pad_to_align()
        .size();
    sum(
        sum(
            owner,
            native_layout::arc_bytes::<Bytes>()
                .map_err(|_| RangeError::Invalid("Arrow Bytes Layout"))?,
        )?,
        native_layout::arrow_buffer_owner_bytes()
            .map_err(|_| RangeError::Invalid("Arrow buffer Layout"))?,
    )
}
impl HeldRangeBatch {
    /// Pure requested control storage; every payload buffer stays zero-copy.
    /// This is payable from this batch's original W before any new owner/Vec.
    pub fn forwarding_bytes(&self) -> Result<usize, RangeError> {
        let mut total = sum(
            native_layout::arc_bytes::<BatchOwner>()
                .map_err(|_| RangeError::Invalid("Arrow batch owner Layout"))?,
            Layout::array::<ArrayRef>(self.batch.num_columns())
                .map_err(|_| RangeError::Invalid("Arrow column Vec Layout"))?
                .size(),
        )?;
        let per_buffer = buffer_bytes()?;
        if self.batch.num_columns() == 0 {
            return Err(RangeError::Invalid(
                "Arrow forwarding requires a physical column",
            ));
        }
        for array in self.batch.columns() {
            let (body, count) = array_bytes(array.as_ref())?;
            total = sum(total, body)?;
            total = sum(
                total,
                count
                    .checked_mul(per_buffer)
                    .ok_or(RangeError::Invalid("Arrow buffer count"))?,
            )?;
        }
        Ok(total)
    }
    fn forward(self, schema: SchemaRef) -> Result<ForwardedRangeBatch, RangeError> {
        let credit = self.working.reserve(self.forwarding_bytes()?)?;
        let first_physical_row = self.first_physical_row;
        let owner = Arc::new(BatchOwner {
            original: self,
            additional: None,
            _source_payment: None,
            _forwarding: credit,
        });
        let mut columns = Vec::with_capacity(owner.original.batch.num_columns());
        for array in owner.original.batch.columns() {
            columns.push(forward_array(array, &owner));
        }
        // Only this module can make the original HeldRangeBatch, and the
        // checked reader returns these concrete flat arrays. We changed no
        // type, length, schema, offset, validity bit or payload byte; therefore
        // Arrow's checked constructors cannot take their input-error branches.
        let batch = RecordBatch::try_new(schema, columns)
            .expect("same checked columns preserve original RecordBatch invariants");
        let witness = ForwardedBatchWitness(Arc::downgrade(&owner));
        Ok(ForwardedRangeBatch {
            batch,
            first_physical_row,
            witness,
        })
    }
}
impl HeldRangeScope {
    /// A caller cannot substitute a generic W/owner or export the helper's
    /// W-created SchemaRef. Use the same joined source's genuine C-paid schema.
    /// Bare schema aliases still require the caller's P/Job escrow lifetime;
    /// buffer forwarding does not attach a lease to an arbitrary Schema Arc.
    pub fn forward_batch(&self, batch: HeldRangeBatch) -> Result<ForwardedRangeBatch, RangeError> {
        if !Arc::ptr_eq(&self.payment.0, &batch.origin.0) {
            return Err(RangeError::Invalid(
                "Arrow batch belongs to a different original range source",
            ));
        }
        let schema = self.payment.0.schema.as_ref().ok_or(RangeError::Invalid(
            "joined original provider schema required for Arrow forwarding",
        ))?;
        if schema.fields() != batch.batch.schema_ref().fields() {
            return Err(RangeError::Invalid(
                "checked physical fields differ from original provider schema",
            ));
        }
        batch.forward(schema.clone())
    }
}
impl HeldRangeScope {
    /// Internal whole-file NoDV source handoff. The exact official TableSchema
    /// is paid/retained by its concrete read context; no generic authority is
    /// inferred from this schema or from a caller-supplied column count.
    pub(in crate::logical_component_fixture) fn forward_file_batch(
        &self,
        original: HeldRangeBatch,
        schema: SchemaRef,
        file_id: &str,
        payment: Arc<super::super::query_execution::PlanningPayment>,
    ) -> Result<RecordBatch, RangeError> {
        if !Arc::ptr_eq(&self.payment.0, &original.origin.0)
            || schema.fields().is_empty()
            || schema.fields().len() > original.batch.num_columns() + 1
            || file_id.is_empty()
            || file_id.len() > 20
        {
            return Err(RangeError::Invalid(
                "whole-file Arrow identity/schema profile",
            ));
        }
        let expected = schema
            .fields()
            .last()
            .ok_or(RangeError::Invalid("file identity field"))?;
        if !matches!(expected.data_type(), DataType::Dictionary(key, value)
            if **key == DataType::UInt16 && **value == DataType::Utf8)
        {
            return Err(RangeError::Invalid("official compact file identity type"));
        }
        for field in &schema.fields()[..schema.fields().len() - 1] {
            if !original.batch.schema_ref().fields().iter().any(|actual| {
                field.name() == actual.name() && field.data_type() == actual.data_type()
            }) {
                return Err(RangeError::Invalid(
                    "physical fields differ from official FileSource request",
                ));
            }
        }
        let rows = original.batch.num_rows();
        // Builder requests: key Vec<u16>[rows]; StringBuilder offsets cap2,
        // value bytes exactly id.len(), finish resets offsets to cap4. Finished
        // keys/offsets/value buffers own three Arrow headers. No null is added.
        // The raw dictionary and the independently forwarded dictionary each
        // construct two DataType Boxes. The wrapper adds three independent
        // Bytes owners, and a forwarded StringArray Arc for dictionary values.
        let raw = sum(
            sum(
                sum(
                    rows.checked_mul(2)
                        .ok_or(RangeError::Invalid("file id rows"))?,
                    8 + 16 + file_id.len(),
                )?,
                native_layout::arc_bytes::<StringArray>()
                    .map_err(|_| RangeError::Invalid("file id Layout"))?,
            )?,
            native_layout::arc_bytes::<DictionaryArray<UInt16Type>>()
                .map_err(|_| RangeError::Invalid("file id Layout"))?,
        )?;
        let raw = sum(raw, 2 * std::mem::size_of::<DataType>())?;
        let raw = sum(
            raw,
            3 * native_layout::arrow_buffer_owner_bytes()
                .map_err(|_| RangeError::Invalid("file id buffer Layout"))?,
        )?;
        let wrapped = sum(
            sum(
                native_layout::arc_bytes::<DictionaryArray<UInt16Type>>()
                    .map_err(|_| RangeError::Invalid("file id Layout"))?,
                native_layout::arc_bytes::<StringArray>()
                    .map_err(|_| RangeError::Invalid("file id Layout"))?,
            )?,
            2 * std::mem::size_of::<DataType>(),
        )?;
        let wrapped = sum(wrapped, 3 * buffer_bytes()?)?;
        let amount = sum(
            sum(sum(original.forwarding_bytes()?, raw)?, wrapped)?,
            std::mem::size_of::<ArrayRef>(),
        )?;
        let forwarding = original.working.reserve(amount)?;
        let keys = UInt16Array::from(vec![0u16; rows]);
        let mut strings = StringBuilder::with_capacity(1, file_id.len());
        strings.append_value(file_id);
        let values: ArrayRef = Arc::new(strings.finish());
        let dictionary: ArrayRef = Arc::new(
            DictionaryArray::try_new(keys, values)
                .expect("zero keys select the one nonempty compact file id"),
        );
        let owner = Arc::new(BatchOwner {
            original,
            additional: Some(dictionary),
            _source_payment: Some(payment),
            _forwarding: forwarding,
        });
        let mut columns = Vec::with_capacity(owner.original.batch.num_columns() + 1);
        for field in &schema.fields()[..schema.fields().len() - 1] {
            let index = owner
                .original
                .batch
                .schema_ref()
                .fields()
                .iter()
                .position(|actual| {
                    actual.name() == field.name() && actual.data_type() == field.data_type()
                })
                .expect("official physical fields validated before allocation");
            columns.push(forward_array(owner.original.batch.column(index), &owner));
        }
        let dictionary = owner
            .additional
            .as_ref()
            .unwrap()
            .as_any()
            .downcast_ref::<DictionaryArray<UInt16Type>>()
            .unwrap();
        let keys = UInt16Array::new(
            ScalarBuffer::from(buffer(dictionary.keys().values().inner().clone(), &owner)),
            None,
        );
        let values = forward_array(dictionary.values(), &owner);
        columns.push(Arc::new(
            DictionaryArray::try_new(keys, values)
                .expect("same zero keys retain original compact file id"),
        ) as ArrayRef);
        Ok(RecordBatch::try_new(schema, columns)
            .expect("validated exact source columns preserve official whole-file schema"))
    }
}

fn buffer(original: Buffer, owner: &Arc<BatchOwner>) -> Buffer {
    Buffer::from(Bytes::from_owner(BufferOwner {
        original,
        _batch: owner.clone(),
    }))
}
fn nulls(original: Option<NullBuffer>, owner: &Arc<BatchOwner>) -> Option<NullBuffer> {
    original.map(|nulls| {
        NullBuffer::new(BooleanBuffer::new(
            buffer(nulls.buffer().clone(), owner),
            nulls.offset(),
            nulls.len(),
        ))
    })
}
fn forward_array(array: &ArrayRef, owner: &Arc<BatchOwner>) -> ArrayRef {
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
