//! Source-qualified scalar forwarding after the official processing stage.
//!
//! Forwarding pays only NEW controls; the original task and position receipts
//! separately prepay schema conversion, index/parser, mask, actual Arrow filter
//! buffers and owning failures. Equality compilation remains unqualified.
//! None of these stage subtotals is a whole-W production qualification.
use std::alloc::Layout;
use std::panic::RefUnwindSafe;
use std::ptr::NonNull;
use std::sync::Arc;

use datafusion::arrow::array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use datafusion::arrow::datatypes::DataType;
use prisena_plugin_sdk::query_funding::{FundingError, QueryWorkingOwner, WorkingLease};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Arithmetic,
    ScalarProfile,
    EmptyProjection,
}
fn add(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn up(n: usize, alignment: usize) -> Result<usize, Refusal> {
    Ok(add(n, alignment - 1)? & !(alignment - 1))
}
fn arc(t: Layout) -> Result<usize, Refusal> {
    Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(t)
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| Refusal::Arithmetic)
}
/// Field-order-independent upper Layout, NOT a reflection of a private type.
/// Locked rust source: round every actual field to maximum alignment. This
/// covers every repr(Rust) order. See SOURCE-LEDGER.md for the exact inventory.
fn foreign_fields<const N: usize>(fields: [Layout; N]) -> Result<Layout, Refusal> {
    let a = fields.iter().map(Layout::align).max().unwrap_or(1);
    let mut l = Layout::from_size_align(0, a).map_err(|_| Refusal::Arithmetic)?;
    for f in fields {
        l = l
            .extend(Layout::from_size_align(up(f.size(), a)?, a).map_err(|_| Refusal::Arithmetic)?)
            .map_err(|_| Refusal::Arithmetic)?
            .0;
    }
    Ok(l.pad_to_align())
}
/// arrow-buffer59.3.0, default (NO pool) cohort only. Deallocation is a
/// two-variant enum Standard(Layout) | Custom(Arc<dyn Allocation>, usize).
/// Use a complete payload plus a full machine word tag; do not assume niches.
/// Bytes = NonNull<u8>, usize, Deallocation. No source-derived term is omitted.
fn custom_bytes_upper() -> Result<Layout, Refusal> {
    let payload = foreign_fields([
        Layout::new::<Arc<dyn datafusion::arrow::alloc::Allocation>>(),
        Layout::new::<usize>(),
    ])?;
    if Layout::new::<Layout>().size() > payload.size()
        || Layout::new::<Layout>().align() > payload.align()
    {
        return Err(Refusal::Arithmetic);
    }
    let deallocation = foreign_fields([payload, Layout::new::<usize>()])?;
    foreign_fields([
        Layout::new::<NonNull<u8>>(),
        Layout::new::<usize>(),
        deallocation,
    ])
}

pub(super) fn buffer_control_bytes() -> Result<usize, Refusal> {
    arc(custom_bytes_upper()?)
}

struct BatchPayment<H> {
    // Raw source buffers, original helper/schema aliases, execution/P owners
    // all die before the new forwarding WorkingLease below.
    _input: Option<RecordBatch>,
    _hold: H,
    _payment: WorkingLease,
}
struct BufferPayment<H> {
    _original: Buffer,
    _payment: Arc<BatchPayment<H>>,
}
// These immutable owners expose no H access through Allocation. Unwinding
// only drops original immutable buffers, then H, then the real WorkingLease.
impl<H> RefUnwindSafe for BufferPayment<H> {}

/// A prior source formula. It borrows typed scalar arrays; no to_data(), clone,
/// constructor, allocator observation or allocation-sized guessed constant.
/// The opaque H must be the actual ownership payload used by forward().
pub fn forwarding_bytes<H>(batch: &RecordBatch) -> Result<usize, Refusal> {
    if batch.num_columns() == 0 {
        // A buffer-free public RecordBatch cannot retain a last-alias token.
        return Err(Refusal::EmptyProjection);
    }
    let per_buffer = add(
        arc(Layout::new::<BufferPayment<H>>())?,
        arc(custom_bytes_upper()?)?,
    )?;
    let mut total = add(
        arc(Layout::new::<BatchPayment<H>>())?,
        mul(batch.num_columns(), Layout::new::<ArrayRef>().size())?,
    )?;
    for column in batch.columns() {
        let (array, buffers) = match column.data_type() {
            DataType::Boolean if column.as_any().is::<BooleanArray>() => {
                (Layout::new::<BooleanArray>(), 1)
            }
            DataType::Int32 if column.as_any().is::<Int32Array>() => {
                (Layout::new::<Int32Array>(), 1)
            }
            DataType::Int64 if column.as_any().is::<Int64Array>() => {
                (Layout::new::<Int64Array>(), 1)
            }
            DataType::Float64 if column.as_any().is::<Float64Array>() => {
                (Layout::new::<Float64Array>(), 1)
            }
            DataType::Utf8 if column.as_any().is::<StringArray>() => {
                (Layout::new::<StringArray>(), 2)
            }
            _ => return Err(Refusal::ScalarProfile),
        };
        total = add(total, arc(array)?)?;
        total = add(
            total,
            mul(buffers + usize::from(column.nulls().is_some()), per_buffer)?,
        )?;
    }
    Ok(total)
}

/// Owns both already-paid values on an allocation-free refusal. A caller must
/// preserve this owning value or move it into its PREPAID first-error carrier;
/// formatting and a new error Box/Arc are not silently paid by this function.
pub struct ForwardRefusal<H> {
    pub reason: ForwardReason,
    pub output: RecordBatch,
    pub input: RecordBatch,
    pub hold: H,
}
#[derive(Debug)]
pub enum ForwardReason {
    Profile(Refusal),
    Funding(FundingError),
}
impl<H> std::fmt::Debug for ForwardRefusal<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardRefusal")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}
fn tag<H: Send + Sync + 'static>(buffer: &Buffer, owner: &Arc<BatchPayment<H>>) -> Buffer {
    let ptr = NonNull::new(buffer.as_ptr().cast_mut()).expect("Arrow Buffer pointer is non-null");
    let len = buffer.len();
    let payment = Arc::new(BufferPayment {
        _original: buffer.clone(),
        _payment: owner.clone(),
    });
    // SAFETY: ptr and len are taken from this immutable live Buffer, including
    // its visible slice. BufferPayment owns exactly that Buffer to last Drop.
    // Empty buffers still allocate a custom Bytes Arc and retain payment.
    unsafe { Buffer::from_custom_allocation(ptr, len, payment) }
}
fn nulls<H: Send + Sync + 'static>(
    value: Option<&NullBuffer>,
    owner: &Arc<BatchPayment<H>>,
) -> Option<NullBuffer> {
    value.map(|n| {
        let bits = BooleanBuffer::new(tag(n.buffer(), owner), n.offset(), n.len());
        // SAFETY: immutable bits, offset and length are identical to the live
        // original NullBuffer, so its already-validated null count is unchanged.
        unsafe { NullBuffer::new_unchecked(bits, n.null_count()) }
    })
}
fn rebuild<H: Send + Sync + 'static>(array: &ArrayRef, owner: &Arc<BatchPayment<H>>) -> ArrayRef {
    match array.data_type() {
        DataType::Boolean => {
            let a = array
                .as_any()
                .downcast_ref::<BooleanArray>()
                .expect("prior typed profile");
            Arc::new(BooleanArray::new(
                BooleanBuffer::new(tag(a.values().inner(), owner), a.values().offset(), a.len()),
                nulls(a.nulls(), owner),
            ))
        }
        DataType::Int32 => {
            let a = array
                .as_any()
                .downcast_ref::<Int32Array>()
                .expect("prior typed profile");
            Arc::new(Int32Array::new(
                ScalarBuffer::new(tag(a.values().inner(), owner), 0, a.len()),
                nulls(a.nulls(), owner),
            ))
        }
        DataType::Int64 => {
            let a = array
                .as_any()
                .downcast_ref::<Int64Array>()
                .expect("prior typed profile");
            Arc::new(Int64Array::new(
                ScalarBuffer::new(tag(a.values().inner(), owner), 0, a.len()),
                nulls(a.nulls(), owner),
            ))
        }
        DataType::Float64 => {
            let a = array
                .as_any()
                .downcast_ref::<Float64Array>()
                .expect("prior typed profile");
            Arc::new(Float64Array::new(
                ScalarBuffer::new(tag(a.values().inner(), owner), 0, a.len()),
                nulls(a.nulls(), owner),
            ))
        }
        DataType::Utf8 => {
            let a = array
                .as_any()
                .downcast_ref::<StringArray>()
                .expect("prior typed profile");
            // SAFETY: immutable offsets/values/nulls are unchanged from an
            // existing valid StringArray, including nonzero offset slices.
            let offsets = unsafe {
                OffsetBuffer::new_unchecked(ScalarBuffer::new(
                    tag(a.offsets().inner().inner(), owner),
                    0,
                    a.offsets().len(),
                ))
            };
            Arc::new(unsafe {
                StringArray::new_unchecked(offsets, tag(a.values(), owner), nulls(a.nulls(), owner))
            })
        }
        _ => unreachable!("prior typed profile"),
    }
}
/// Attach the SAME original W, source execution and original schema/input
/// owners after processing. The caller supplies the actual H; H must contain
/// its prior processing receipt, helper schema owner and expected-schema P.
/// Input is MOVED: cloning its columns Vec before this call needs a prior q.
/// Native factory/ordinary Rows must remain disabled until those obligations
/// and the exact NO-pool cohort are qualified.
pub fn forward<H: Send + Sync + 'static>(
    output: RecordBatch,
    input: RecordBatch,
    hold: H,
    original: &QueryWorkingOwner,
) -> Result<RecordBatch, ForwardRefusal<H>> {
    let q = match forwarding_bytes::<H>(&output) {
        Ok(q) => q,
        Err(reason) => {
            return Err(ForwardRefusal {
                reason: ForwardReason::Profile(reason),
                output,
                input,
                hold,
            });
        }
    };
    let payment = match original.reserve(q) {
        Ok(payment) => payment,
        Err(cause) => {
            return Err(ForwardRefusal {
                reason: ForwardReason::Funding(cause),
                output,
                input,
                hold,
            });
        }
    };
    let owner = Arc::new(BatchPayment {
        _input: Some(input),
        _hold: hold,
        _payment: payment,
    });
    let mut columns = Vec::with_capacity(output.num_columns());
    for column in output.columns() {
        columns.push(rebuild(column, &owner));
    }
    // SAFETY: the existing valid batch's schema, field count, data types,
    // lengths and row_count are unchanged. Rebuild only adds immutable owners.
    Ok(unsafe { RecordBatch::new_unchecked(output.schema(), columns, output.num_rows()) })
}

// This adapter is enabled only after the additive core source patch and exact
// source/cohort qualification. H is an existing original-P/context owner.
use iceberg::arrow::{
    CheckedEqualityControl, CheckedPositionControl, CheckedPositionRequest, CheckedWorkOwner,
};
struct PositionPayment<H> {
    _input: Option<RecordBatch>,
    // A parser error can retain a private raw file Schema beyond stream EOF.
    // Keep that actual closed-reader P owner before the original W is refunded.
    _schema: Option<CheckedWorkOwner>,
    _hold: Arc<H>,
    _payment: WorkingLease,
}
struct PositionError {
    cause: iceberg::Error,
    _owner: CheckedWorkOwner,
}
impl std::fmt::Display for PositionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::fmt::Debug for PositionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for PositionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
/// Complete NEW immutable checked-index requests plus actual receipt shell.
pub fn positions_bytes<H>(request: CheckedPositionRequest<'_>) -> Result<usize, Refusal> {
    add(
        request.storage_bytes().ok_or(Refusal::Arithmetic)?,
        arc(Layout::new::<PositionPayment<H>>())?,
    )
}
/// Full per-batch positional parser allocation scope (apart from physical
/// decoder which already supplied batch). Includes run Vec, input clone,
/// receipt and one actual owning typed-error shell plus message request growth.
/// Error::new's Backtrace is only qualified in the separate empty-env closed
/// Worker cohort; this function does not change error/backtrace semantics.
pub fn position_batch_bytes<H>(batch: &RecordBatch) -> Result<usize, Refusal> {
    let mut message = "Could not downcast file paths array to StringArray"
        .len()
        .max("Could not downcast positions array to Int64Array".len())
        .max("null values in delete file".len());
    if let Some(paths) = batch
        .columns()
        .first()
        .and_then(|a| a.as_any().downcast_ref::<StringArray>())
    {
        for path in paths.iter().flatten() {
            message = message.max(add(
                "negative position in delete file : ".len() + 20,
                path.len(),
            )?);
        }
    }
    let mut q = arc(Layout::new::<PositionPayment<H>>())?;
    q = add(q, arc(Layout::new::<PositionError>())?)?;
    q = add(
        q,
        mul(batch.num_columns(), Layout::new::<ArrayRef>().size())?,
    )?;
    q = add(q, mul(batch.num_rows(), Layout::new::<u64>().size())?)?;
    // Source format!/String amortized growth, including first allocation,
    // all geometric earlier requests, and exact final error message bytes.
    add(q, mul(4, message.max(8))?)
}
/// Existing originalW + source/bootstrap owner. refuse must preserve its
/// ALREADY-PAID typed cause (e.g. finite Shared errors) without new Box/String.
/// It is deliberately caller-supplied so this stage does not mint source/P.
pub struct PositionControl<H, R> {
    original: QueryWorkingOwner,
    hold: Arc<H>,
    refuse: R,
}
impl<H, R> PositionControl<H, R> {
    pub fn new(original: QueryWorkingOwner, hold: Arc<H>, refuse: R) -> Self {
        Self {
            original,
            hold,
            refuse,
        }
    }
}
impl<H: Send + Sync + 'static, R> CheckedPositionControl for PositionControl<H, R>
where
    R: Fn(FundingError) -> iceberg::Error + Send + Sync,
{
    fn before_positions(
        &self,
        request: CheckedPositionRequest<'_>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        let q =
            positions_bytes::<H>(request).map_err(|_| (self.refuse)(FundingError::Arithmetic))?;
        let payment = self.original.reserve(q).map_err(&self.refuse)?;
        Ok(Arc::new(PositionPayment {
            _input: None,
            _schema: None,
            _hold: self.hold.clone(),
            _payment: payment,
        }))
    }
    fn before_position_batch(&self, batch: &RecordBatch) -> iceberg::Result<CheckedWorkOwner> {
        self.batch_owner(batch, None)
    }
    fn before_position_batch_with_schema(
        &self,
        batch: &RecordBatch,
        schema_owner: &CheckedWorkOwner,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.batch_owner(batch, Some(schema_owner))
    }
    fn filter_positions(
        &self,
        input: RecordBatch,
        first_physical_row: u64,
        positions: Arc<iceberg::arrow::CheckedPositions>,
        schema_owner: CheckedWorkOwner,
    ) -> iceberg::Result<RecordBatch> {
        self.filter_position_batch(input, first_physical_row, positions, schema_owner)
    }
    fn own_position_error(&self, cause: iceberg::Error, owner: CheckedWorkOwner) -> iceberg::Error {
        let kind = cause.kind();
        let retryable = cause.retryable();
        iceberg::Error::from_shared_source(
            kind,
            Arc::new(PositionError {
                cause,
                _owner: owner,
            }),
        )
        .with_retryable(retryable)
    }
    fn position_refusal(&self) -> iceberg::Error {
        (self.refuse)(FundingError::Arithmetic)
    }
}

fn vector_requests(n: usize, item: Layout) -> Result<usize, Refusal> {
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
    mul(mul(4, n)?.max(minimum), item.size())
}
fn bitmap(n: usize) -> Result<usize, Refusal> {
    up(add(n, 7)? / 8, 64)
}
fn array_layout(column: &ArrayRef) -> Result<Layout, Refusal> {
    match column.data_type() {
        DataType::Boolean if column.as_any().is::<BooleanArray>() => {
            Ok(Layout::new::<BooleanArray>())
        }
        DataType::Int32 if column.as_any().is::<Int32Array>() => Ok(Layout::new::<Int32Array>()),
        DataType::Int64 if column.as_any().is::<Int64Array>() => Ok(Layout::new::<Int64Array>()),
        DataType::Float64 if column.as_any().is::<Float64Array>() => {
            Ok(Layout::new::<Float64Array>())
        }
        DataType::Utf8 if column.as_any().is::<StringArray>() => Ok(Layout::new::<StringArray>()),
        _ => Err(Refusal::ScalarProfile),
    }
}
/// Actual bounded RecordBatch dimensions before official filter_record_batch.
/// This covers ALL selection strategies (All/None/index/slices), every returned
/// scalar array/buffer, optional null bitmap, optimizer Vec, result Vec, and
/// the positional BooleanArray mask constructed by the caller. See ledger.
/// NO-pool / NO-force_validate source-artifact cohort is a separate gate.
pub fn position_kernel_bytes(batch: &RecordBatch) -> Result<usize, Refusal> {
    if batch.num_columns() == 0 {
        return Err(Refusal::EmptyProjection);
    }
    let rows = batch.num_rows();
    let bytes_arc = arc(custom_bytes_upper()?)?;
    // BooleanArray::from_iter(bool): BooleanBuilder -> values MutableBuffer,
    // Bytes Arc and ArrayDataBuilder::add_buffer Vec (no NULL values).
    let mut q = add(bitmap(rows)?, bytes_arc)?;
    q = add(q, vector_requests(1, Layout::new::<Buffer>())?)?;
    // FilterBuilder.optimize: either indices Vec or geometric slices Vec.
    // Both are summed to avoid assuming a particular source-data selectivity.
    q = add(q, mul(rows, Layout::new::<usize>().size())?)?;
    q = add(q, vector_requests(rows, Layout::new::<(usize, usize)>())?)?;
    q = add(
        q,
        vector_requests(batch.num_columns(), Layout::new::<ArrayRef>())?,
    )?;
    for column in batch.columns() {
        q = add(q, arc(array_layout(column)?)?)?;
        let (buffers, value_bytes) = match column.data_type() {
            DataType::Boolean => (1, bitmap(rows)?),
            DataType::Int32 => (1, up(mul(rows, 4)?, 64)?),
            DataType::Int64 | DataType::Float64 => (1, up(mul(rows, 8)?, 64)?),
            DataType::Utf8 => {
                let array = column
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or(Refusal::ScalarProfile)?;
                // FilterBytes::dst_offsets with_capacity(count+1), and
                // dst_values.reserve_exact(cur_offset). No compressed estimate.
                (
                    2,
                    add(up(mul(add(rows, 1)?, 4)?, 64)?, array.values().len())?,
                )
            }
            _ => return Err(Refusal::ScalarProfile),
        };
        // The None strategy uses ArrayData::new_empty/new_null: exact buffers
        // Vec plus values Bytes and zero-length NullBuffer Bytes Arc. This sum
        // also covers the nonempty typed filter paths (which need no such Vec).
        q = add(q, vector_requests(buffers, Layout::new::<Buffer>())?)?;
        q = add(q, mul(buffers + 1, bytes_arc)?)?;
        q = add(q, add(value_bytes, bitmap(rows)?)?)?;
    }
    Ok(q)
}
/// Upper forwarding control for a filtered result BEFORE its construction:
/// columns/types unchanged; returned rows <= input rows; any column can carry
/// an optional validity bitmap. This is a control count, not data-byte sizing.
fn filtered_forwarding_bytes<H>(batch: &RecordBatch) -> Result<usize, Refusal> {
    let per_buffer = add(
        arc(Layout::new::<BufferPayment<H>>())?,
        arc(custom_bytes_upper()?)?,
    )?;
    let mut q = add(
        arc(Layout::new::<BatchPayment<H>>())?,
        mul(batch.num_columns(), Layout::new::<ArrayRef>().size())?,
    )?;
    for column in batch.columns() {
        let buffers = if column.data_type() == &DataType::Utf8 {
            3
        } else {
            2
        };
        q = add(q, arc(array_layout(column)?)?)?;
        q = add(q, mul(buffers, per_buffer)?)?;
    }
    Ok(q)
}
struct PositionKernelError<H> {
    cause: datafusion::arrow::error::ArrowError,
    _input: RecordBatch,
    _hold: H,
    _payment: WorkingLease,
}
impl<H> std::fmt::Debug for PositionKernelError<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl<H> std::fmt::Display for PositionKernelError<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl<H> std::error::Error for PositionKernelError<H> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
struct PositionFilterHold<H> {
    _source: Arc<H>,
    _positions: Arc<iceberg::arrow::CheckedPositions>,
    _schema: Arc<dyn std::any::Any + Send + Sync>,
}
/// Complete NEW positive position-mask/kernel/forwarding/error-shell stage.
/// It excludes official transformation/equality construction and physical input
/// admission, each paid on its own original scope before reaching this stage.
pub fn position_filter_bytes<H>(input: &RecordBatch) -> Result<usize, Refusal> {
    add(
        add(
            position_kernel_bytes(input)?,
            filtered_forwarding_bytes::<PositionFilterHold<H>>(input)?,
        )?,
        arc(Layout::new::<PositionKernelError<PositionFilterHold<H>>>())?,
    )
}
impl<H: Send + Sync + 'static, R> PositionControl<H, R>
where
    R: Fn(FundingError) -> iceberg::Error + Send + Sync,
{
    fn batch_owner(
        &self,
        batch: &RecordBatch,
        schema_owner: Option<&CheckedWorkOwner>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        let q = position_batch_bytes::<H>(batch)
            .map_err(|_| (self.refuse)(FundingError::Arithmetic))?;
        let payment = self.original.reserve(q).map_err(&self.refuse)?;
        Ok(Arc::new(PositionPayment {
            _input: Some(batch.clone()),
            _schema: schema_owner.cloned(),
            _hold: self.hold.clone(),
            _payment: payment,
        }))
    }
    /// Reuse the official Arrow filter. Physical ordinals and membership are
    /// supplied by the shared official parse path; SQL residuals stay outside.
    pub fn filter_position_batch(
        &self,
        input: RecordBatch,
        first_physical_row: u64,
        positions: Arc<iceberg::arrow::CheckedPositions>,
        schema_owner: Arc<dyn std::any::Any + Send + Sync>,
    ) -> iceberg::Result<RecordBatch> {
        let Some(end) = first_physical_row.checked_add(input.num_rows() as u64) else {
            return Err((self.refuse)(FundingError::Arithmetic));
        };
        let q = position_filter_bytes::<H>(&input)
            .map_err(|_| (self.refuse)(FundingError::Arithmetic))?;
        let payment = self.original.reserve(q).map_err(&self.refuse)?;
        let hold = PositionFilterHold {
            _source: self.hold.clone(),
            _positions: positions.clone(),
            _schema: schema_owner,
        };
        let selected =
            BooleanArray::from_iter((first_physical_row..end).map(|row| !positions.contains(row)));
        let output = match datafusion::arrow::compute::filter_record_batch(&input, &selected) {
            Ok(output) => output,
            Err(cause) => {
                // Same typed Arrow cause, moved without Anyhow/default error
                // allocation. Shell is in q BEFORE constructing the mask.
                return Err(iceberg::Error::from_shared_source(
                    iceberg::ErrorKind::Unexpected,
                    Arc::new(PositionKernelError {
                        cause,
                        _input: input,
                        _hold: hold,
                        _payment: payment,
                    }),
                ));
            }
        };
        let owner = Arc::new(BatchPayment {
            _input: Some(input),
            _hold: hold,
            _payment: payment,
        });
        let mut columns = Vec::with_capacity(output.num_columns());
        for column in output.columns() {
            columns.push(rebuild(column, &owner));
        }
        // SAFETY: only immutable buffer owners change; all schema/type/length
        // invariants are copied from a valid official filtered RecordBatch.
        Ok(unsafe { RecordBatch::new_unchecked(output.schema(), columns, output.num_rows()) })
    }
}

/// Owning refusal when H ALREADY contains the original input batch receipt.
pub struct RetainedForwardRefusal<H> {
    pub reason: ForwardReason,
    pub output: RecordBatch,
    pub hold: H,
}
impl<H> std::fmt::Debug for RetainedForwardRefusal<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetainedForwardRefusal")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}
/// after_batch variant: the actual private batch receipt in H already owns
/// its input, helper schema, original processing W and bootstrap P. No second
/// RecordBatch clone is made here. This pays only new forwarding controls.
pub fn forward_retained<H: Send + Sync + 'static>(
    output: RecordBatch,
    hold: H,
    original: &QueryWorkingOwner,
) -> Result<RecordBatch, RetainedForwardRefusal<H>> {
    let q = match forwarding_bytes::<H>(&output) {
        Ok(q) => q,
        Err(reason) => {
            return Err(RetainedForwardRefusal {
                reason: ForwardReason::Profile(reason),
                output,
                hold,
            });
        }
    };
    let payment = match original.reserve(q) {
        Ok(payment) => payment,
        Err(cause) => {
            return Err(RetainedForwardRefusal {
                reason: ForwardReason::Funding(cause),
                output,
                hold,
            });
        }
    };
    let owner = Arc::new(BatchPayment {
        _input: None,
        _hold: hold,
        _payment: payment,
    });
    let mut columns = Vec::with_capacity(output.num_columns());
    for column in output.columns() {
        columns.push(rebuild(column, &owner));
    }
    // SAFETY: exact existing valid schema/row count/types; only owners change.
    Ok(unsafe { RecordBatch::new_unchecked(output.schema(), columns, output.num_rows()) })
}

/// One non-Clone PREPAID first-error shell; actual cause construction remains
/// in the corresponding source-derived beforeCtor scope.
pub struct FirstErrorSlot<H> {
    payment: WorkingLease,
    marker: std::marker::PhantomData<fn() -> H>,
}
struct PaidOfficialError<H> {
    cause: iceberg::Error,
    _input: Option<RecordBatch>,
    _hold: H,
    _payment: WorkingLease,
}
impl<H> std::fmt::Display for PaidOfficialError<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl<H> std::fmt::Debug for PaidOfficialError<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl<H> std::error::Error for PaidOfficialError<H> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
pub fn first_error_bytes<H>() -> Result<usize, Refusal> {
    arc(Layout::new::<PaidOfficialError<H>>())
}
pub fn reserve_first_error<H>(
    original: &QueryWorkingOwner,
) -> Result<FirstErrorSlot<H>, ForwardReason> {
    let q = first_error_bytes::<H>().map_err(ForwardReason::Profile)?;
    let payment = original.reserve(q).map_err(ForwardReason::Funding)?;
    Ok(FirstErrorSlot {
        payment,
        marker: std::marker::PhantomData,
    })
}
impl<H: Send + Sync + 'static> FirstErrorSlot<H> {
    /// Move original cause and already-paid input into the prepaid typed shell.
    pub fn own(self, cause: iceberg::Error, input: RecordBatch, hold: H) -> iceberg::Error {
        self.own_inner(cause, Some(input), hold)
    }
    /// The actual H already contains the original input receipt; no extra clone.
    pub fn own_retained(self, cause: iceberg::Error, hold: H) -> iceberg::Error {
        self.own_inner(cause, None, hold)
    }
    fn own_inner(
        self,
        cause: iceberg::Error,
        input: Option<RecordBatch>,
        hold: H,
    ) -> iceberg::Error {
        let kind = cause.kind();
        let retryable = cause.retryable();
        iceberg::Error::from_shared_source(
            kind,
            Arc::new(PaidOfficialError {
                cause,
                _input: input,
                _hold: hold,
                _payment: self.payment,
            }),
        )
        .with_retryable(retryable)
    }
}

/// Initial core allocations that occur BEFORE any data file/before_task:
/// builder/new makes one DeleteFilter Arc and first ScanMetrics Arc;
/// serial read makes the second counter Arc. All maps start capacity zero.
/// Layouts are borrowed typed reflection from the actual private source family.
pub fn reader_startup_bytes(
    layouts: iceberg::arrow::CheckedReaderLayouts,
) -> Result<usize, Refusal> {
    add(
        arc(layouts.filter_state())?,
        mul(2, arc(layouts.counter())?)?,
    )
}
/// Both concrete Box requests, quoted on their STACK values before Box::pin.
/// Opaque Tokio task cells are not involved: these futures are polled inline on
/// the existing SDK producer. Native receipt/error shell is a separate term.
pub fn stream_boxes_bytes(inner: Layout, wrapper: Layout) -> Result<usize, Refusal> {
    add(inner.size(), wrapper.size())
}
/// Exact Vec request made by RecordBatch::clone() for a retained input. Schema
/// and array Arc clones themselves allocate nothing. Caller adds its actual
/// native batch receipt/error shell and then clones only after reserve.
pub fn input_clone_bytes(input: &RecordBatch) -> Result<usize, Refusal> {
    mul(input.num_columns(), Layout::new::<ArrayRef>().size())
}
/// This positive slice constructs no projection map, delete index, predicate
/// or transformer schema. Strict source witness selects the very same official
/// PassThrough result; other profiles are Required. The ACTUAL native task
/// receipt/first-error Arc and its input/source/schema owners remain additions.
pub fn identity_task_source_bytes(
    task: &iceberg::scan::FileScanTask,
    file: &iceberg::arrow::CheckedParquetFile,
    expected: &datafusion::arrow::datatypes::SchemaRef,
) -> Result<usize, Refusal> {
    if iceberg::arrow::checked_identity_profile(task, file, expected) {
        Ok(0)
    } else {
        Err(Refusal::ScalarProfile)
    }
}

/// Allocation-free finite refusal. Embedding R returns an already-P-paid typed
/// source (never capture its Reader Arc, format a message, or allocate on fail).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityRefusal {
    Funding(FundingError),
    Profile,
    Owner,
    Repeated,
}
/// Concrete original-W identity/registered flat controller. Only NativeReader
/// additionally selects its same-Arc position view with sealed source/schema.
/// H is the native private execution + Arc<ProjectedExpected> + actual planner
/// payment owner; it must contain no Reader, Control, metrics or strong Task.
/// The constructor creates no executor, account, source grant or admission.
pub struct IdentityControl<H, R> {
    original: QueryWorkingOwner,
    expected: datafusion::arrow::datatypes::SchemaRef,
    hold: Arc<H>,
    refuse: R,
    // Sealed true prior insertion into the actual current Query P escrow.
    // No generic H or naked SchemaRef can fabricate the row-only branch.
    registered: Option<super::schema_escrow::RegisteredExpected>,
    // Selected only by the concrete NativeReader's SAME-Arc dual trait view.
    // The existing public generic/registered constructors retain no delete grant.
    registered_positions: bool,
    reader_started: std::sync::atomic::AtomicBool,
    initial: std::sync::OnceLock<Arc<IdentityReceipt<H>>>,
    _payment: WorkingLease,
}
/// Named owner: drop raw input/schema before its original payments. Edges only
/// point to PREVIOUS owners. No Reader/metrics/control back-edge exists.
struct IdentityReceipt<H> {
    _input: Option<RecordBatch>,
    input_schema: Option<datafusion::arrow::datatypes::SchemaRef>,
    _equality: Option<CheckedWorkOwner>,
    projection_columns: usize,
    partition_materializers: super::partition_source::Materializers,
    filtering_deletes: bool,
    _schema: Option<CheckedWorkOwner>,
    _parent: Option<CheckedWorkOwner>,
    origin: Option<Arc<IdentityReceipt<H>>>,
    _hold: Option<Arc<H>>,
    error_used: std::sync::atomic::AtomicBool,
    _payment: WorkingLease,
}
struct IdentityError {
    cause: iceberg::Error,
    _output: Option<RecordBatch>,
    _owner: CheckedWorkOwner,
}
impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::fmt::Debug for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for IdentityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
/// Actual control Arc request before constructor, not a private layout mirror.
pub fn identity_control_bytes<H, R>() -> Result<usize, Refusal> {
    arc(Layout::new::<IdentityControl<H, R>>())
}
/// Actual native receipt Arc and ONE first-error shell in every scope. The
/// original Error cause/decoded input already carries its own prior payment.
pub fn identity_receipt_bytes<H>() -> Result<usize, Refusal> {
    add(
        arc(Layout::new::<IdentityReceipt<H>>())?,
        arc(Layout::new::<IdentityError>())?,
    )
}
impl<H: Send + Sync + 'static, R> IdentityControl<H, R>
where
    R: Fn(IdentityRefusal) -> iceberg::Error + Send + Sync + 'static,
{
    /// Actual funded Fn4 calls this before wrapping the Reader in its Arc. H's
    /// original P/Expected/source identity has already been checked by that
    /// private constructor. The exact selected NO-pool/NO-force_validate cohort
    /// is a prerequisite to use this production candidate, not inferred here.
    pub fn new(
        original: QueryWorkingOwner,
        expected: datafusion::arrow::datatypes::SchemaRef,
        hold: Arc<H>,
        refuse: R,
    ) -> Result<Arc<Self>, FundingError> {
        if expected.fields().is_empty() {
            return Err(FundingError::ResourceContext);
        }
        Self::construct(original, expected, None, false, hold, refuse)
    }
    /// A zero-column output additionally needs this sealed current-Query
    /// registration. Read the schema ONLY from the token, validate its actual
    /// source, and obtain W ONLY from the same bound ExecutionSource.
    pub fn new_registered(
        execution: &super::ranges::ExecutionSource,
        registered: super::schema_escrow::RegisteredExpected,
        hold: Arc<H>,
        refuse: R,
    ) -> Result<Arc<Self>, FundingError> {
        Self::registered(execution, registered, false, hold, refuse)
    }
    /// Concrete NativeReader only: both processing/position trait views refer
    /// to this same prior-paid Arc, so a preflighted position task cannot enter
    /// a stock membership/filter route. A generic H/Schema or bool is no grant.
    pub(super) fn new_registered_positions(
        execution: &super::ranges::ExecutionSource,
        registered: super::schema_escrow::RegisteredExpected,
        hold: Arc<H>,
        refuse: R,
    ) -> Result<Arc<Self>, FundingError> {
        Self::registered(execution, registered, true, hold, refuse)
    }
    fn registered(
        execution: &super::ranges::ExecutionSource,
        registered: super::schema_escrow::RegisteredExpected,
        registered_positions: bool,
        hold: Arc<H>,
        refuse: R,
    ) -> Result<Arc<Self>, FundingError> {
        if !registered.matches(execution.query_source()) {
            return Err(FundingError::ResourceContext);
        }
        let expected = registered.schema().clone();
        Self::construct(
            execution.working_owner(),
            expected,
            Some(registered),
            registered_positions,
            hold,
            refuse,
        )
    }
    fn construct(
        original: QueryWorkingOwner,
        expected: datafusion::arrow::datatypes::SchemaRef,
        registered: Option<super::schema_escrow::RegisteredExpected>,
        registered_positions: bool,
        hold: Arc<H>,
        refuse: R,
    ) -> Result<Arc<Self>, FundingError> {
        let q = identity_control_bytes::<H, R>().map_err(|_| FundingError::Arithmetic)?;
        let payment = original.reserve(q)?;
        Ok(Arc::new(Self {
            original,
            expected,
            hold,
            refuse,
            registered,
            registered_positions,
            reader_started: std::sync::atomic::AtomicBool::new(false),
            initial: std::sync::OnceLock::new(),
            _payment: payment,
        }))
    }
    fn belongs(&self, owner: &CheckedWorkOwner) -> bool {
        let (Some(initial), Some(receipt)) = (
            self.initial.get(),
            owner.downcast_ref::<IdentityReceipt<H>>(),
        ) else {
            return false;
        };
        match &receipt.origin {
            Some(origin) => Arc::ptr_eq(initial, origin),
            None => std::ptr::eq(initial.as_ref(), receipt),
        }
    }
    fn scope(
        &self,
        source: usize,
        parent: Option<CheckedWorkOwner>,
        schema: Option<CheckedWorkOwner>,
        input_schema: Option<datafusion::arrow::datatypes::SchemaRef>,
        // (selected columns, this actual task has checked position deletes)
        projection: (usize, bool),
        input: Option<&RecordBatch>,
    ) -> iceberg::Result<Arc<IdentityReceipt<H>>> {
        let q = add(
            source,
            identity_receipt_bytes::<H>()
                .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?,
        )
        .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let payment = self
            .original
            .reserve(q)
            .map_err(|e| (self.refuse)(IdentityRefusal::Funding(e)))?;
        // A clone allocates its columns Vec only AFTER q has reserved that
        // exact request. All remaining Arc clones allocate no new storage.
        let (projection_columns, filtering_deletes) = projection;
        let input = input.cloned();
        let partition_materializers = parent
            .as_ref()
            .and_then(|p| p.downcast_ref::<IdentityReceipt<H>>())
            .map_or_else(super::partition_source::Materializers::default, |p| {
                p.partition_materializers
            });
        let equality = parent
            .as_ref()
            .and_then(|parent| parent.downcast_ref::<IdentityReceipt<H>>())
            .and_then(|parent| parent._equality.clone());
        Ok(Arc::new(IdentityReceipt {
            _input: input,
            input_schema,
            _equality: equality,
            projection_columns,
            partition_materializers,
            filtering_deletes,
            _schema: schema,
            _parent: parent,
            origin: self.initial.get().cloned(),
            _hold: Some(self.hold.clone()),
            error_used: std::sync::atomic::AtomicBool::new(false),
            _payment: payment,
        }))
    }
    fn own(
        &self,
        cause: iceberg::Error,
        output: Option<RecordBatch>,
        owner: CheckedWorkOwner,
    ) -> iceberg::Error {
        if !self.belongs(&owner) {
            return (self.refuse)(IdentityRefusal::Owner);
        }
        let receipt = owner
            .downcast_ref::<IdentityReceipt<H>>()
            .expect("belongs checked exact private receipt");
        if receipt
            .error_used
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            // The closed stream stops after one error. This allocation-free
            // refusal cannot create a second payload shell from the same slot.
            return (self.refuse)(IdentityRefusal::Repeated);
        }
        let kind = cause.kind();
        let retryable = cause.retryable();
        iceberg::Error::from_shared_source(
            kind,
            Arc::new(IdentityError {
                cause,
                _output: output,
                _owner: owner,
            }),
        )
        .with_retryable(retryable)
    }
}
impl<H: Send + Sync + 'static, R> IdentityControl<H, R>
where
    R: Fn(IdentityRefusal) -> iceberg::Error + Send + Sync + 'static,
{
    fn positions(&self) -> PositionControl<H, impl Fn(FundingError) -> iceberg::Error + '_> {
        PositionControl::new(self.original.clone(), self.hold.clone(), |reason| {
            (self.refuse)(IdentityRefusal::Funding(reason))
        })
    }
    fn equalities(
        &self,
    ) -> super::equality_source::EqualityControl<H, impl Fn(FundingError) -> iceberg::Error + '_>
    {
        super::equality_source::EqualityControl::new(
            self.original.clone(),
            self.hold.clone(),
            |reason| (self.refuse)(IdentityRefusal::Funding(reason)),
        )
    }
    fn checked_positions_ready(&self) -> iceberg::Result<()> {
        if !self.registered_positions || self.registered.is_none() || self.initial.get().is_none() {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        Ok(())
    }
}
impl<H: Send + Sync + 'static, R> CheckedPositionControl for IdentityControl<H, R>
where
    R: Fn(IdentityRefusal) -> iceberg::Error + Send + Sync + 'static,
{
    fn before_positions(
        &self,
        request: CheckedPositionRequest<'_>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        self.positions().before_positions(request)
    }
    fn before_position_batch(&self, _batch: &RecordBatch) -> iceberg::Result<CheckedWorkOwner> {
        // A native closed reader MUST transfer the actual file-schema owner.
        Err((self.refuse)(IdentityRefusal::Owner))
    }
    fn before_position_batch_with_schema(
        &self,
        batch: &RecordBatch,
        schema_owner: &CheckedWorkOwner,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        self.positions()
            .before_position_batch_with_schema(batch, schema_owner)
    }
    fn filter_positions(
        &self,
        input: RecordBatch,
        first_physical_row: u64,
        positions: Arc<iceberg::arrow::CheckedPositions>,
        schema_owner: CheckedWorkOwner,
    ) -> iceberg::Result<RecordBatch> {
        self.checked_positions_ready()?;
        self.positions()
            .filter_positions(input, first_physical_row, positions, schema_owner)
    }
    fn own_position_error(&self, cause: iceberg::Error, owner: CheckedWorkOwner) -> iceberg::Error {
        self.positions().own_position_error(cause, owner)
    }
    fn position_refusal(&self) -> iceberg::Error {
        (self.refuse)(IdentityRefusal::Profile)
    }
}
impl<H: Send + Sync + 'static, R> iceberg::arrow::CheckedEqualityControl for IdentityControl<H, R>
where
    R: Fn(IdentityRefusal) -> iceberg::Error + Send + Sync + 'static,
{
    fn before_file(
        &self,
        task_owner: &CheckedWorkOwner,
        delete: &iceberg::scan::FileScanTaskDeleteFile,
        file: &iceberg::arrow::CheckedParquetFile,
        table: &iceberg::spec::SchemaRef,
        buffer: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        if !self.belongs(task_owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        self.equalities()
            .before_file(task_owner, delete, file, table, buffer)
    }
    fn before_parse(
        &self,
        owner: &CheckedWorkOwner,
        delete: &iceberg::scan::FileScanTaskDeleteFile,
        batches: &[RecordBatch],
        table: &iceberg::spec::SchemaRef,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        self.equalities()
            .before_parse(owner, delete, batches, table)
    }
    fn before_compilation(
        &self,
        owner: &CheckedWorkOwner,
        carrier: Layout,
        slots: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        if !self.belongs(owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        self.equalities().before_compilation(owner, carrier, slots)
    }
    fn before_compile(
        &self,
        owner: &CheckedWorkOwner,
        compilation: &iceberg::arrow::CheckedEqualityCompilation,
        task: &iceberg::scan::FileScanTask,
        file: &iceberg::arrow::CheckedParquetFile,
    ) -> iceberg::Result<CheckedWorkOwner> {
        self.checked_positions_ready()?;
        if !self.belongs(owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        self.equalities()
            .before_compile(owner, compilation, task, file)
    }
    fn own_equality_error(&self, cause: iceberg::Error, owner: CheckedWorkOwner) -> iceberg::Error {
        self.equalities().own_equality_error(cause, owner)
    }
    fn equality_refusal(&self) -> iceberg::Error {
        (self.refuse)(IdentityRefusal::Profile)
    }
}

impl<H: Send + Sync + 'static, R> iceberg::arrow::CheckedProcessingControl for IdentityControl<H, R>
where
    R: Fn(IdentityRefusal) -> iceberg::Error + Send + Sync + 'static,
{
    fn identity_only(&self) -> bool {
        true
    }
    fn flat_projection_only(&self) -> bool {
        self.registered.is_some()
    }
    fn before_reader(
        &self,
        layouts: iceberg::arrow::CheckedReaderLayouts,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if self
            .reader_started
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_err()
        {
            return Err((self.refuse)(IdentityRefusal::Repeated));
        }
        let q = reader_startup_bytes(layouts)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let initial = self.scope(q, None, None, None, (0, false), None)?;
        if self.initial.set(initial.clone()).is_err() {
            return Err((self.refuse)(IdentityRefusal::Repeated));
        }
        Ok(initial)
    }
    fn before_stream(
        &self,
        owner: &CheckedWorkOwner,
        inner: Layout,
        wrapper: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if !self.belongs(owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        let source = stream_boxes_bytes(inner, wrapper)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        Ok(self.scope(source, Some(owner.clone()), None, None, (0, false), None)?)
    }
    fn before_task(
        &self,
        task: &iceberg::scan::FileScanTask,
        file: &iceberg::arrow::CheckedParquetFile,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if !task.deletes().is_empty() && !self.registered_positions {
            return Err((self.refuse)(IdentityRefusal::Profile));
        }
        let (source, projection_columns) =
            if identity_task_source_bytes(task, file, &self.expected).is_ok() {
                (0, 0)
            } else if self.registered.is_some() {
                (
                    super::projection_source::task_bytes(task, file, &self.expected)
                        .map_err(|_| (self.refuse)(IdentityRefusal::Profile))?,
                    self.expected.fields().len(),
                )
            } else {
                return Err((self.refuse)(IdentityRefusal::Profile));
            };
        let partition = super::partition_source::task_quote(task, file, &self.expected)
            .map_err(|_| (self.refuse)(IdentityRefusal::Profile))?;
        let source = add(source, partition.total)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let Some(initial) = self.initial.get() else {
            return Err((self.refuse)(IdentityRefusal::Owner));
        };
        let mut receipt = self.scope(
            source,
            Some(initial.clone()),
            Some(file.schema_owner.clone()),
            Some(file.arrow_schema.clone()),
            (projection_columns, !task.deletes().is_empty()),
            None,
        )?;
        Arc::get_mut(&mut receipt)
            .expect("new unpublished task receipt")
            .partition_materializers = partition.materializers;
        Ok(receipt)
    }
    fn retain_equality(
        &self,
        task_owner: &CheckedWorkOwner,
        compilation: Arc<iceberg::arrow::CheckedEqualityCompilation>,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if !self.belongs(task_owner) || !self.equalities().same_task(&compilation, task_owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        let previous = task_owner
            .downcast_ref::<IdentityReceipt<H>>()
            .ok_or_else(|| (self.refuse)(IdentityRefusal::Owner))?;
        if previous._equality.is_some() {
            return Err((self.refuse)(IdentityRefusal::Repeated));
        }
        let mut receipt = self.scope(
            0,
            Some(task_owner.clone()),
            None,
            previous.input_schema.clone(),
            (previous.projection_columns, true),
            None,
        )?;
        Arc::get_mut(&mut receipt)
            .expect("new unpublished task receipt")
            ._equality = Some(compilation);
        Ok(receipt)
    }
    fn before_batch(
        &self,
        task: &CheckedWorkOwner,
        input: &RecordBatch,
        _: u64,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if !self.belongs(task) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        let Some(receipt) = task.downcast_ref::<IdentityReceipt<H>>() else {
            return Err((self.refuse)(IdentityRefusal::Owner));
        };
        let Some(input_schema) = receipt.input_schema.as_ref() else {
            return Err((self.refuse)(IdentityRefusal::Owner));
        };
        if input.schema_ref() != input_schema {
            return Err((self.refuse)(IdentityRefusal::Profile));
        }
        let clone = input_clone_bytes(input)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let transform = super::projection_source::batch_bytes(receipt.projection_columns)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let evolution = if receipt.projection_columns == 0 {
            0
        } else {
            super::evolution_source::batch_bytes_with_identity(
                &self.expected,
                input,
                &receipt.partition_materializers,
            )
            .map_err(|reason| {
                (self.refuse)(match reason {
                    Refusal::Arithmetic => IdentityRefusal::Funding(FundingError::Arithmetic),
                    _ => IdentityRefusal::Profile,
                })
            })?
        };
        let constants = receipt
            .partition_materializers
            .batch_bytes(input.num_rows())
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let evolution = add(evolution, constants)
            .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        let equality = match receipt._equality.as_ref() {
            Some(owner) => super::equality_source::batch_bytes::<H>(owner, input)
                .map_err(|_| (self.refuse)(IdentityRefusal::Profile))?,
            None => 0,
        };
        let source = add(
            add(clone, transform)
                .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?,
            add(equality, evolution)
                .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?,
        )
        .map_err(|_| (self.refuse)(IdentityRefusal::Funding(FundingError::Arithmetic)))?;
        Ok(self.scope(
            source,
            Some(task.clone()),
            None,
            None,
            (receipt.projection_columns, receipt.filtering_deletes),
            Some(input),
        )?)
    }
    fn after_batch(
        &self,
        output: RecordBatch,
        owner: CheckedWorkOwner,
    ) -> iceberg::Result<RecordBatch> {
        if !self.belongs(&owner) {
            return Err((self.refuse)(IdentityRefusal::Owner));
        }
        if !Arc::ptr_eq(output.schema_ref(), &self.expected) {
            return Err(self.own((self.refuse)(IdentityRefusal::Profile), Some(output), owner));
        }
        let Some(receipt) = owner.downcast_ref::<IdentityReceipt<H>>() else {
            return Err(self.own((self.refuse)(IdentityRefusal::Owner), Some(output), owner));
        };
        let Some(input) = receipt._input.as_ref() else {
            return Err(self.own((self.refuse)(IdentityRefusal::Owner), Some(output), owner));
        };
        // A decrease is possible ONLY for a preflighted task with the mandatory
        // same-control positional callback. The original filter uses physical
        // ordinals; ordinary projection/rename must preserve exact row count.
        if output.num_rows() > input.num_rows()
            || (!receipt.filtering_deletes && output.num_rows() != input.num_rows())
        {
            return Err(self.own((self.refuse)(IdentityRefusal::Profile), Some(output), owner));
        }
        if self.expected.fields().is_empty() {
            if self.registered.is_none() || output.num_columns() != 0 {
                return Err(self.own((self.refuse)(IdentityRefusal::Profile), Some(output), owner));
            }
            // No data buffer escapes. Its actual physical input/decoder batch
            // receipt can drop now; the sealed Query escrow, NOT arbitrary H
            // or an owning-SchemaRef claim, keeps expected Schema P to framing.
            drop(owner);
            return Ok(output);
        }
        match forward_retained(output, owner, &self.original) {
            Ok(output) => Ok(output),
            Err(failure) => {
                let reason = match failure.reason {
                    ForwardReason::Funding(e) => IdentityRefusal::Funding(e),
                    ForwardReason::Profile(_) => IdentityRefusal::Profile,
                };
                Err(self.own((self.refuse)(reason), Some(failure.output), failure.hold))
            }
        }
    }
    fn own_error(&self, cause: iceberg::Error, owner: CheckedWorkOwner) -> iceberg::Error {
        self.own(cause, None, owner)
    }
}

/// Borrow-only test observation of the actual typed native parser receipt.
/// No Arc/Schema/owner is cloned or exposed as a new owning value.
#[cfg(feature = "test-support")]
pub(super) struct NativePositionErrorView<'a> {
    pub(super) original: &'a iceberg::Error,
    pub(super) payment: &'a CheckedWorkOwner,
    pub(super) schema: &'a CheckedWorkOwner,
    pub(super) raw_schema: &'a datafusion::arrow::datatypes::SchemaRef,
}
#[cfg(feature = "test-support")]
pub(super) fn native_position_error_view<'a, H: Send + Sync + 'static>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<NativePositionErrorView<'a>> {
    let mut cause = Some(error);
    for _ in 0..32 {
        let current = cause?;
        if let Some(original) = current.downcast_ref::<PositionError>() {
            // A supplied-owner generic unit is deliberately not this native
            // ReaderOwner family; the actual caller fixes H privately.
            let payment = original
                ._owner
                .as_ref()
                .downcast_ref::<PositionPayment<H>>()?;
            return Some(NativePositionErrorView {
                original: &original.cause,
                payment: &original._owner,
                schema: payment._schema.as_ref()?,
                raw_schema: payment._input.as_ref()?.schema_ref(),
            });
        }
        cause = current.source();
    }
    None
}
