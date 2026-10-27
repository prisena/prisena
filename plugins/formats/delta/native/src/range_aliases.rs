//! Zero-copy Arrow views whose individual buffers retain the original helper
//! lease and its same-W forwarding payment. This is a flat checked-reader
//! handoff, not a general Arrow object-graph or schema-alias funding policy.
use super::{HeldRangeBatch, HeldRangeScope, RangeError};
#[path = "dv_filter_quote.rs"]
mod dv_filter_quote;
#[path = "range_missing_columns.rs"]
mod missing_columns;
use bytes::Bytes;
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
use std::{
    alloc::Layout,
    sync::{Arc, Weak, atomic::AtomicUsize},
};

struct FileBatchOptions {
    physical_position: bool,
    mapping: Option<Arc<super::super::mapping_source::ReadPlan>>,
}

struct MappedBatch {
    batch: RecordBatch,
    _plan: Arc<super::super::mapping_source::ReadPlan>,
    _fee: WorkingLease,
}
struct BatchOwner {
    // Fixed arrays may alias raw payload. Destroy them before the original
    // helper lease; the final owner must not refund raw W between these drops.
    mapped: Option<MappedBatch>,
    original: HeldRangeBatch,
    additional: Vec<ArrayRef>,
    dv_mask: Option<Arc<super::super::dv_source::PaidMask>>,
    _source_payment: Option<Arc<super::super::query_execution::PlanningPayment>>,
    // Payload and its original physical lease drop before forwarding credit.
    _forwarding: WorkingLease,
}
impl BatchOwner {
    fn data(&self) -> &RecordBatch {
        self.mapped
            .as_ref()
            .map_or(&self.original.batch, |mapped| &mapped.batch)
    }
}
#[derive(Clone)]
enum BufferCover {
    Physical { _owner: Arc<BatchOwner> },
    Projection { _owner: Arc<ProjectionOwner> },
}
struct BufferOwner {
    original: Buffer,
    _batch: BufferCover,
}
impl AsRef<[u8]> for BufferOwner {
    fn as_ref(&self) -> &[u8] {
        self.original.as_slice()
    }
}

/// Observation only; this Weak cannot mint a read, working owner or credit.
#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct ForwardedBatchWitness(Weak<BatchOwner>);
#[cfg(feature = "test-support")]
impl ForwardedBatchWitness {
    pub fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }
}
/// Schema remains the original P-covered schema. Each returned data/validity
/// buffer independently holds the original physical batch and W payment,
/// including after ArrayRef/ArrayData/Buffer clones and slices escape this view.
#[cfg(feature = "test-support")]
pub struct ForwardedRangeBatch {
    batch: RecordBatch,
    first_physical_row: u64,
    witness: ForwardedBatchWitness,
}
#[cfg(feature = "test-support")]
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
    typed_array_bytes(array.data_type(), array.nulls().is_some())
}
fn typed_array_bytes(data_type: &DataType, nullable: bool) -> Result<(usize, usize), RangeError> {
    let (body, buffers) = match data_type {
        DataType::Boolean => (native_layout::arc_bytes::<BooleanArray>(), 1usize),
        DataType::Int32 => (native_layout::arc_bytes::<Int32Array>(), 1),
        DataType::Int64 => (native_layout::arc_bytes::<Int64Array>(), 1),
        DataType::Utf8 => (native_layout::arc_bytes::<StringArray>(), 2),
        DataType::Binary => (native_layout::arc_bytes::<BinaryArray>(), 2),
        _ => return Err(RangeError::Invalid("Arrow forwarding flat scalar profile")),
    };
    let body = body.map_err(|_| RangeError::Invalid("Arrow forwarding Layout"))?;
    Ok((body, sum(buffers, usize::from(nullable))?))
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
    #[cfg(feature = "test-support")]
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
    #[cfg(feature = "test-support")]
    fn forward(self, schema: SchemaRef) -> Result<ForwardedRangeBatch, RangeError> {
        let credit = self.working.reserve(self.forwarding_bytes()?)?;
        let first_physical_row = self.first_physical_row;
        let owner = Arc::new(BatchOwner {
            original: self,
            mapped: None,
            additional: Vec::new(),
            dv_mask: None,
            _source_payment: None,
            _forwarding: credit,
        });
        let cover = BufferCover::Physical {
            _owner: owner.clone(),
        };
        let mut columns = Vec::with_capacity(owner.original.batch.num_columns());
        for array in owner.original.batch.columns() {
            columns.push(forward_array(array, &cover));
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
    #[cfg(feature = "test-support")]
    pub fn forward_batch(&self, batch: HeldRangeBatch) -> Result<ForwardedRangeBatch, RangeError> {
        if !Arc::ptr_eq(&self.payment.0, &batch.origin.0) {
            return Err(RangeError::Invalid(
                "Arrow batch belongs to a different original range source",
            ));
        }
        let schema = self.payment.0._schema.as_ref().ok_or(RangeError::Invalid(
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
    pub(in crate::checked_rows) fn allows_missing_nullable(
        &self,
        field: &deltalake_core::datafusion::arrow::datatypes::Field,
    ) -> bool {
        // Use the genuine held Delta field, not Arrow's possibly relaxed
        // physical nullability or a decoder/caller assertion. Name mapping is
        // still outside this explicit unmapped-flat input profile.
        field.is_nullable()
            && self
                .payment
                .0
                .held
                .session
                .inspection
                .metadata
                .schema
                .nodes
                .iter()
                .skip(1)
                .any(|original| {
                    original.name == *field.name()
                        && original.nullable == Some(true)
                        && matches!(
                            (original.data_type.as_str(), field.data_type()),
                            ("boolean", DataType::Boolean)
                                | ("integer", DataType::Int32)
                                | ("long", DataType::Int64)
                                | ("string", DataType::Utf8)
                                | ("binary", DataType::Binary)
                        )
                })
    }
    /// Internal whole-file NoDV source handoff. The exact official TableSchema
    /// is paid/retained by its concrete read context; no generic authority is
    /// inferred from this schema or from a caller-supplied column count.
    pub(in crate::checked_rows) fn forward_file_batch(
        &self,
        original: HeldRangeBatch,
        schema: SchemaRef,
        file_id: &str,
        payment: Arc<super::super::query_execution::PlanningPayment>,
    ) -> Result<ForwardedFileBatch, RangeError> {
        self.forward_file_batch_inner(
            original,
            schema,
            file_id,
            payment,
            None,
            FileBatchOptions {
                physical_position: false,
                mapping: None,
            },
        )
    }
    pub(in crate::checked_rows) fn forward_dv_file_batch(
        &self,
        original: HeldRangeBatch,
        schema: SchemaRef,
        file_id: &str,
        payment: Arc<super::super::query_execution::PlanningPayment>,
        mask: Option<Arc<super::super::dv_source::PaidMask>>,
    ) -> Result<ForwardedFileBatch, RangeError> {
        self.forward_file_batch_inner(
            original,
            schema,
            file_id,
            payment,
            mask,
            FileBatchOptions {
                physical_position: true,
                mapping: None,
            },
        )
    }
    pub(in crate::checked_rows) fn forward_mapped_file_batch(
        &self,
        original: HeldRangeBatch,
        schema: SchemaRef,
        file_id: &str,
        payment: Arc<super::super::query_execution::PlanningPayment>,
        plan: Arc<super::super::mapping_source::ReadPlan>,
    ) -> Result<ForwardedFileBatch, RangeError> {
        self.forward_file_batch_inner(
            original,
            schema,
            file_id,
            payment,
            None,
            FileBatchOptions {
                physical_position: false,
                mapping: Some(plan),
            },
        )
    }
    fn forward_file_batch_inner(
        &self,
        original: HeldRangeBatch,
        schema: SchemaRef,
        file_id: &str,
        payment: Arc<super::super::query_execution::PlanningPayment>,
        mask: Option<Arc<super::super::dv_source::PaidMask>>,
        options: FileBatchOptions,
    ) -> Result<ForwardedFileBatch, RangeError> {
        let FileBatchOptions {
            physical_position,
            mapping,
        } = options;
        // Authenticate the genuine helper input before any normalization. No
        // caller can stamp an unrelated RecordBatch with this original origin.
        if !Arc::ptr_eq(&self.payment.0, &original.origin.0)
            || physical_position && mapping.is_some()
        {
            return Err(RangeError::Invalid("mapped batch original source identity"));
        }
        let mapped = if let Some(plan) = mapping {
            let quote =
                super::super::mapping_quote::batch(&plan.requested, &original.batch)?.total()?;
            let fee = original.working.reserve(quote)?;
            let fixed = match delta_kernel::engine::arrow_utils::fixup_parquet_read(
                original.batch.clone(),
                &plan.reorder,
                None,
                None,
                Some(&plan.requested),
            ) {
                Ok(data) => data.into(),
                Err(cause) => return Err(super::super::mapping_source::paid(cause, fee)),
            };
            Some(MappedBatch {
                batch: fixed,
                _plan: plan,
                _fee: fee,
            })
        } else {
            None
        };
        let data = mapped
            .as_ref()
            .map_or(&original.batch, |mapped| &mapped.batch);
        let ordinal = usize::from(physical_position);
        let id_index = schema
            .fields()
            .len()
            .checked_sub(1 + ordinal)
            .ok_or(RangeError::Invalid("whole-file schema width"))?;
        if physical_position {
            let field = schema
                .fields()
                .last()
                .ok_or(RangeError::Invalid("DV ordinal field"))?;
            if field.name() != "__delta_rs_physical_position"
                || field.data_type() != &DataType::Int64
            {
                return Err(RangeError::Invalid("official DV ordinal profile"));
            }
            if data
                .schema()
                .fields()
                .iter()
                .any(|field| field.name() == "__delta_rs_physical_position")
            {
                return Err(RangeError::Invalid(
                    "physical field collides with DV ordinal",
                ));
            }
        }
        if !Arc::ptr_eq(&self.payment.0, &original.origin.0)
            || schema.fields().is_empty()
            || schema.fields().len() > 17 + ordinal
            || file_id.is_empty()
            || file_id.len() > 20
        {
            return Err(RangeError::Invalid(
                "whole-file Arrow identity/schema profile",
            ));
        }
        let expected = schema
            .fields()
            .get(id_index)
            .ok_or(RangeError::Invalid("file identity field"))?;
        if !matches!(expected.data_type(), DataType::Dictionary(key, value)
            if **key == DataType::UInt16 && **value == DataType::Utf8)
        {
            return Err(RangeError::Invalid("official compact file identity type"));
        }
        let mut missing = 0usize;
        for field in &schema.fields()[..id_index] {
            let index = data
                .schema_ref()
                .fields()
                .iter()
                .position(|actual| field.name() == actual.name());
            match index {
                Some(index) => {
                    let array = data.column(index);
                    if array.data_type() != field.data_type()
                        || (!field.is_nullable() && array.null_count() != 0)
                    {
                        return Err(RangeError::Invalid(
                            "physical fields differ from official FileSource request",
                        ));
                    }
                }
                None if self.allows_missing_nullable(field) => {
                    missing_columns::requested_bytes(field.data_type(), data.num_rows())?;
                    missing = sum(missing, 1)?;
                }
                None => {
                    return Err(RangeError::Invalid(
                        "non-null Delta field is absent from physical file",
                    ));
                }
            }
        }
        let rows = data.num_rows();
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
        let mut amount = sum(
            native_layout::arc_bytes::<BatchOwner>()
                .map_err(|_| RangeError::Invalid("whole-file owner Layout"))?,
            Layout::array::<ArrayRef>(schema.fields().len())
                .map_err(|_| RangeError::Invalid("whole-file output Vec Layout"))?
                .size(),
        )?;
        amount = sum(
            amount,
            Layout::array::<ArrayRef>(sum(missing, 1 + ordinal)?)
                .map_err(|_| RangeError::Invalid("whole-file added Vec Layout"))?
                .size(),
        )?;
        for field in &schema.fields()[..id_index] {
            let actual = data
                .schema_ref()
                .fields()
                .iter()
                .position(|actual| actual.name() == field.name());
            let (body, buffers) = match actual {
                Some(index) => array_bytes(data.column(index).as_ref())?,
                None => {
                    amount = sum(
                        amount,
                        missing_columns::requested_bytes(field.data_type(), rows)?,
                    )?;
                    typed_array_bytes(field.data_type(), true)?
                }
            };
            amount = sum(
                amount,
                sum(
                    body,
                    buffers
                        .checked_mul(buffer_bytes()?)
                        .ok_or(RangeError::Invalid("whole-file buffer count"))?,
                )?,
            )?;
        }
        if physical_position {
            // Vec<i64> becomes the raw Buffer without copying/rounding. Its
            // raw Arc/Buffer and separately forwarded ArrayData/Buffer owners
            // are independent; use their actual existing typed Layout getters.
            let (view_body, view_buffers) = typed_array_bytes(&DataType::Int64, false)?;
            amount = sum(
                amount,
                sum(
                    rows.checked_mul(8)
                        .ok_or(RangeError::Invalid("DV ordinal values"))?,
                    sum(
                        native_layout::arc_bytes::<Int64Array>()
                            .map_err(|_| RangeError::Invalid("DV ordinal array Layout"))?,
                        native_layout::arrow_buffer_owner_bytes()
                            .map_err(|_| RangeError::Invalid("DV ordinal buffer Layout"))?,
                    )?,
                )?,
            )?;
            amount = sum(
                amount,
                sum(
                    view_body,
                    view_buffers
                        .checked_mul(buffer_bytes()?)
                        .ok_or(RangeError::Invalid("DV ordinal wrappers"))?,
                )?,
            )?;
            original
                .first_physical_row
                .checked_add(rows as u64)
                .filter(|end| *end <= i64::MAX as u64)
                .ok_or(RangeError::Invalid("DV ordinal signed range"))?;
        }
        let amount = sum(sum(amount, raw)?, wrapped)?;
        // A registry Weak can keep this Arc allocation after its W payload
        // has dropped. Pay that exact owner-header allocation from original P
        // for the Weak's complete lifetime; no new source/credit is minted.
        let header = payment.reserve_header(
            native_layout::arc_bytes::<BatchOwner>()
                .map_err(|_| RangeError::Invalid("batch token header Layout"))?,
        )?;
        let forwarding = original.working.reserve(amount)?;
        let mut additional = Vec::with_capacity(missing + 1 + ordinal);
        for field in &schema.fields()[..id_index] {
            if !data
                .schema_ref()
                .fields()
                .iter()
                .any(|actual| actual.name() == field.name())
            {
                additional.push(missing_columns::build(field.data_type(), rows));
            }
        }
        if physical_position {
            let values: Vec<i64> = (0..rows)
                .map(|row| (original.first_physical_row + row as u64) as i64)
                .collect();
            additional.push(Arc::new(Int64Array::from(values)));
        }
        let keys = UInt16Array::from(vec![0u16; rows]);
        let mut strings = StringBuilder::with_capacity(1, file_id.len());
        strings.append_value(file_id);
        let values: ArrayRef = Arc::new(strings.finish());
        let dictionary: ArrayRef = Arc::new(
            DictionaryArray::try_new(keys, values)
                .expect("zero keys select the one nonempty compact file id"),
        );
        additional.push(dictionary);
        let owner = Arc::new(BatchOwner {
            original,
            mapped,
            additional,
            dv_mask: mask,
            _source_payment: Some(payment),
            _forwarding: forwarding,
        });
        let cover = BufferCover::Physical {
            _owner: owner.clone(),
        };
        let mut columns = Vec::with_capacity(schema.fields().len());
        let mut missing_index = 0usize;
        for field in &schema.fields()[..id_index] {
            let index = owner
                .data()
                .schema_ref()
                .fields()
                .iter()
                .position(|actual| actual.name() == field.name());
            let array = match index {
                Some(index) => owner.data().column(index),
                None => {
                    let array = &owner.additional[missing_index];
                    missing_index += 1;
                    array
                }
            };
            columns.push(forward_array(array, &cover));
        }
        let dictionary = owner
            .additional
            .last()
            .unwrap()
            .as_any()
            .downcast_ref::<DictionaryArray<UInt16Type>>()
            .unwrap();
        let keys = UInt16Array::new(
            ScalarBuffer::from(buffer(dictionary.keys().values().inner().clone(), &cover)),
            None,
        );
        let values = forward_array(dictionary.values(), &cover);
        columns.push(Arc::new(
            DictionaryArray::try_new(keys, values)
                .expect("same zero keys retain original compact file id"),
        ) as ArrayRef);
        if physical_position {
            columns.push(forward_array(&owner.additional[missing], &cover));
        }
        let token = BatchToken {
            original: Arc::downgrade(&owner),
            _header: header,
        };
        Ok(ForwardedFileBatch {
            batch: RecordBatch::try_new(schema, columns)
                .expect("validated exact source columns preserve official whole-file schema"),
            token,
        })
    }
}

fn buffer(original: Buffer, owner: &BufferCover) -> Buffer {
    Buffer::from(Bytes::from_owner(BufferOwner {
        original,
        _batch: owner.clone(),
    }))
}
fn nulls(original: Option<NullBuffer>, owner: &BufferCover) -> Option<NullBuffer> {
    original.map(|nulls| {
        NullBuffer::new(BooleanBuffer::new(
            buffer(nulls.buffer().clone(), owner),
            nulls.offset(),
            nulls.len(),
        ))
    })
}
fn forward_array(array: &ArrayRef, owner: &BufferCover) -> ArrayRef {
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

pub(in crate::checked_rows) struct ForwardedFileBatch {
    pub(in crate::checked_rows) batch: RecordBatch,
    pub(in crate::checked_rows) token: BatchToken,
}
/// A real source-produced token, not an allocator observation or caller flag.
/// The Weak drops before its original-P header receipt.
pub(in crate::checked_rows) struct BatchToken {
    original: Weak<BatchOwner>,
    _header: prisena_plugin_sdk::query_funding::PlanningLease,
}
pub(in crate::checked_rows) struct ProjectionOrigin(Arc<BatchOwner>);
impl BatchToken {
    pub(in crate::checked_rows) fn match_input(
        &self,
        batch: &RecordBatch,
        file_id: &str,
        expected: &Arc<super::super::query_execution::PlanningPayment>,
    ) -> Option<ProjectionOrigin> {
        let original = self.original.upgrade()?;
        if !original
            ._source_payment
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, expected))
        {
            return None;
        }
        let index = batch
            .schema_ref()
            .fields()
            .iter()
            .position(|f| f.name() == file_id)?;
        let id = batch
            .column(index)
            .as_any()
            .downcast_ref::<DictionaryArray<UInt16Type>>()?;
        let input = id.values().as_any().downcast_ref::<StringArray>()?;
        let source = original
            .additional
            .last()?
            .as_any()
            .downcast_ref::<DictionaryArray<UInt16Type>>()?;
        let source = source.values().as_any().downcast_ref::<StringArray>()?;
        // A live original owner prevents pointer reuse. The canonical compact
        // dictionary value remains shared through ordinary clones/slices.
        if input.value_data().as_ptr() != source.value_data().as_ptr()
            || input.len() != 1
            || input.value(0) != source.value(0)
            || id.keys().iter().any(|key| key != Some(0))
            || batch.num_rows() > original.original.batch.num_rows()
        {
            return None;
        }
        Some(ProjectionOrigin(original))
    }
}
struct ProjectionPayment {
    _input: ProjectionOrigin,
    _lease: WorkingLease,
}
struct ProjectionOwner {
    original: RecordBatch,
    _payment: Arc<ProjectionPayment>,
}
struct ProjectionReceipt {
    payment: Arc<ProjectionPayment>,
    schema: SchemaRef,
    scope: Weak<super::super::query_execution::Scope>,
}
impl std::fmt::Debug for ProjectionReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalDeltaProjectionReceipt")
    }
}
#[derive(Debug)]
enum ProjectionCause {
    Engine(deltalake_core::datafusion::error::DataFusionError),
    Shape,
}
#[derive(Debug)]
struct ProjectionFailure {
    cause: ProjectionCause,
    _payment: Arc<ProjectionPayment>,
}
impl std::fmt::Debug for ProjectionPayment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalDeltaProjectionPayment")
    }
}
impl std::fmt::Display for ProjectionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.cause {
            ProjectionCause::Engine(cause) => cause.fmt(f),
            ProjectionCause::Shape => {
                f.write_str("projected values differ from the admitted Delta result fields")
            }
        }
    }
}
impl std::error::Error for ProjectionFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            ProjectionCause::Engine(cause) => Some(cause),
            ProjectionCause::Shape => None,
        }
    }
}
fn schema_view_upper(schema: &SchemaRef) -> Result<usize, RangeError> {
    let mut total = sum(
        native_layout::arc_bytes::<ProjectionOwner>()
            .map_err(|_| RangeError::Invalid("projected owner Layout"))?,
        Layout::array::<ArrayRef>(schema.fields().len())
            .map_err(|_| RangeError::Invalid("projected column Layout"))?
            .size(),
    )?;
    for field in schema.fields() {
        let (array, buffers) = match field.data_type() {
            DataType::Boolean => (native_layout::arc_bytes::<BooleanArray>(), 2usize),
            DataType::Int32 => (native_layout::arc_bytes::<Int32Array>(), 2),
            DataType::Int64 => (native_layout::arc_bytes::<Int64Array>(), 2),
            DataType::Utf8 => (native_layout::arc_bytes::<StringArray>(), 3),
            DataType::Binary => (native_layout::arc_bytes::<BinaryArray>(), 3),
            _ => return Err(RangeError::Invalid("projected flat scalar profile")),
        };
        total = sum(
            total,
            array.map_err(|_| RangeError::Invalid("projected array Layout"))?,
        )?;
        total = sum(
            total,
            buffers
                .checked_mul(buffer_bytes()?)
                .ok_or(RangeError::Invalid("projected buffer arithmetic"))?,
        )?;
    }
    Ok(total)
}
pub(in crate::checked_rows) fn projection_payment(
    origin: ProjectionOrigin,
    input: &RecordBatch,
    output: &SchemaRef,
    parts: [usize; 2],
    scope: Weak<super::super::query_execution::Scope>,
) -> Result<Box<dyn deltalake_core::delta_datafusion::DeltaBatchProjectionPayment>, RangeError> {
    // This sealed input has one compact file ID/run. Ordinary multi-file
    // coalescing is not inferred from a matching byte ceiling or an observed
    // allocation: match_input must retain its real original source token.
    let rows = input.num_rows();
    let filter = if origin.0.dv_mask.is_some() {
        dv_filter_quote::requested_bytes(input)?
    } else {
        0
    };
    let mapping = super::super::mapping_source::projection_metadata(output)?;
    let core = sum(
        sum(sum(parts[0], mapping)?, filter)?,
        rows.checked_mul(parts[1])
            .ok_or(RangeError::Invalid("row transformation extent"))?,
    )?;
    let total = sum(
        sum(
            sum(core, schema_view_upper(output)?)?,
            native_layout::arc_bytes::<ProjectionPayment>()
                .map_err(|_| RangeError::Invalid("projection payment Layout"))?,
        )?,
        std::mem::size_of::<ProjectionReceipt>()
            + std::mem::size_of::<ProjectionFailure>()
            + std::mem::size_of::<RecordBatch>(),
    )?;
    let lease = origin.0.original.working.reserve(total)?;
    let payment = Arc::new(ProjectionPayment {
        _input: origin,
        _lease: lease,
    });
    Ok(Box::new(ProjectionReceipt {
        payment,
        schema: output.clone(),
        scope,
    }))
}
impl deltalake_core::delta_datafusion::DeltaBatchProjectionPayment for ProjectionReceipt {
    fn checked_deletion_vector(
        &self,
        file_id: &str,
    ) -> deltalake_core::datafusion::error::Result<
        Option<deltalake_core::delta_datafusion::DeltaDvMaskView<'_>>,
    > {
        let owner = &self.payment._input.0;
        let id = owner
            .additional
            .last()
            .and_then(|array| array.as_any().downcast_ref::<DictionaryArray<UInt16Type>>())
            .and_then(|array| array.values().as_any().downcast_ref::<StringArray>());
        if id.is_none_or(|id| id.len() != 1 || id.value(0) != file_id) {
            return Err(
                deltalake_core::datafusion::error::DataFusionError::External(Box::new(
                    ProjectionFailure {
                        cause: ProjectionCause::Shape,
                        _payment: self.payment.clone(),
                    },
                )),
            );
        }
        Ok(owner.dv_mask.as_ref().map(|mask| mask.view()))
    }
    fn complete(
        self: Box<Self>,
        result: deltalake_core::datafusion::error::Result<Vec<RecordBatch>>,
    ) -> deltalake_core::datafusion::error::Result<Vec<RecordBatch>> {
        use deltalake_core::datafusion::error::DataFusionError;
        let batches = match result {
            Ok(value) => value,
            // The SDK's existing typed Shared already owns its exact stop and
            // original W; no new diagnostic/Box changes that identity here.
            Err(DataFusionError::Shared(original)) => {
                return Err(DataFusionError::Shared(original));
            }
            Err(cause) => {
                let error = DataFusionError::External(Box::new(ProjectionFailure {
                    cause: ProjectionCause::Engine(cause),
                    _payment: self.payment.clone(),
                }));
                return Err(match self.scope.upgrade() {
                    Some(scope) => scope.remember_projection(error),
                    None => error,
                });
            }
        };
        if batches.len() > 1
            || batches.iter().any(|batch| {
                batch.num_columns() != self.schema.fields().len()
                    || self
                        .schema
                        .fields()
                        .iter()
                        .enumerate()
                        .any(|(index, field)| {
                            let array = batch.column(index);
                            field.name() != batch.schema_ref().field(index).name()
                                || field.data_type() != array.data_type()
                                || (!field.is_nullable() && array.null_count() != 0)
                        })
            })
        {
            let error = DataFusionError::External(Box::new(ProjectionFailure {
                cause: ProjectionCause::Shape,
                _payment: self.payment.clone(),
            }));
            return Err(match self.scope.upgrade() {
                Some(scope) => scope.remember_projection(error),
                None => error,
            });
        }
        let mut output = Vec::with_capacity(batches.len());
        for original in batches {
            let owner = Arc::new(ProjectionOwner {
                original,
                _payment: self.payment.clone(),
            });
            let cover = BufferCover::Projection {
                _owner: owner.clone(),
            };
            let mut columns = Vec::with_capacity(owner.original.num_columns());
            for array in owner.original.columns() {
                columns.push(forward_array(array, &cover));
            }
            // Core may validly return zero columns for COUNT; no decoded
            // payload escapes that value. Fixed queue/Vec controls remain
            // covered by the actual checked planning context until cleanup.
            let options = deltalake_core::arrow::record_batch::RecordBatchOptions::new()
                .with_row_count(Some(owner.original.num_rows()));
            output.push(
                RecordBatch::try_new_with_options(self.schema.clone(), columns, &options)
                    .expect("same actual projected scalar columns/row count"),
            );
        }
        Ok(output)
    }
}
