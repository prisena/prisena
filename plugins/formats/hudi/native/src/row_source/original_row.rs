//! Private MOR selected-original-row construction. SOURCE ONLY / UNRUN.
//! The caller supplies an already checked, already aliased complete batch and
//! the same actual W control. This module confers no source or row authority.
use super::value_alias::{self, AliasError, Input, Limits};
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Date32Array, Decimal128Array, Float32Array,
    Float64Array, Int32Array, Int64Array, ListArray, MapArray, RecordBatch, StringArray,
    StructArray, TimestampMicrosecondArray,
};
use arrow_schema::DataType;
use prisena_parquet_admission::physical::PhysicalControl;
use std::alloc::Layout;
use std::fmt;
use std::sync::{Arc, OnceLock, atomic::AtomicUsize};

/// Additional SUM of requested Layouts for one selected full original row.
/// This is neither a new W allowance nor the COW W policy. All amounts must be
/// admitted from the caller's SAME original W; live retained rows accumulate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Quote {
    pub slice_requested_bytes: usize,
    pub bridge_requested_bytes_upper: usize,
    pub total_requested_bytes_upper: usize,
    pub sliced_nodes: usize,
    pub slice_vectors: usize,
    pub full_graph: value_alias::Quote,
}

/// No source, reader, Session, Task, checkpoint callback, or runtime is stored.
/// Only the two actual original-W subdivisions survive value/error aliases.
/// The bridge subdivision drops before the covering slice control subdivision.
struct SliceLease<P> {
    bridge: OnceLock<P>,
    _slice: P,
}

#[derive(Debug)]
enum ControlError<E> {
    Original(E),
    Protocol(&'static str),
}
#[derive(Debug)]
enum Cause<E> {
    Bounds(&'static str),
    Alias(AliasError<ControlError<E>>),
}

/// The cause drops before the original payment. In particular a dynamic
/// ArrowError produced during bridge validation cannot escape its payment.
/// The error cannot expose/move an ArrowError or a raw payment owner.
pub(super) struct Error<E, P> {
    cause: Cause<E>,
    _payment: Option<Arc<SliceLease<P>>>,
}
impl<E: fmt::Debug, P> fmt::Debug for Error<E, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OriginalRowError")
            .field("cause", &self.cause)
            .finish_non_exhaustive()
    }
}
/// Pure borrowed classification only; no dynamic cause or payment extraction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Limit,
    Unsupported,
    Allocation,
    Malformed,
    Interrupted,
}
impl<E, P> Error<E, P> {
    pub(super) fn kind(&self) -> Kind {
        match &self.cause {
            Cause::Alias(AliasError::Limit(_)) => Kind::Limit,
            Cause::Alias(AliasError::Unsupported(_)) => Kind::Unsupported,
            Cause::Alias(AliasError::Allocation) => Kind::Allocation,
            Cause::Alias(AliasError::Interrupted(ControlError::Original(_))) => Kind::Interrupted,
            Cause::Bounds(_)
            | Cause::Alias(AliasError::Arrow(_))
            | Cause::Alias(AliasError::Interrupted(ControlError::Protocol(_))) => Kind::Malformed,
        }
    }
    pub(super) fn classification(&self) -> &'static str {
        match &self.cause {
            Cause::Bounds(axis) => axis,
            Cause::Alias(AliasError::Limit(axis)) => axis,
            Cause::Alias(AliasError::Unsupported(axis)) => axis,
            Cause::Alias(AliasError::Allocation) => "original row allocation",
            Cause::Alias(AliasError::Arrow(_)) => "original row Arrow validation",
            Cause::Alias(AliasError::Interrupted(ControlError::Original(_))) => {
                "original row interrupted"
            }
            Cause::Alias(AliasError::Interrupted(ControlError::Protocol(axis))) => axis,
        }
    }

    /// Preserve the exact callback/reservation error, whose own original SDK
    /// payment is already part of that error's contract. Other dynamic causes
    /// are dropped here BEFORE their SliceLease rather than extracted raw.
    pub(super) fn into_interrupted(self) -> Option<E> {
        let Self { cause, _payment } = self;
        let result = match cause {
            Cause::Alias(AliasError::Interrupted(ControlError::Original(error))) => Some(error),
            other => {
                drop(other);
                None
            }
        };
        drop(_payment);
        result
    }
}
fn unpaid<E, P>(cause: Cause<E>) -> Error<E, P> {
    Error {
        cause,
        _payment: None,
    }
}
fn paid<E, P>(cause: Cause<E>, payment: Arc<SliceLease<P>>) -> Error<E, P> {
    Error {
        cause,
        _payment: Some(payment),
    }
}
fn checked_add<E>(left: usize, right: usize) -> Result<usize, Cause<E>> {
    left.checked_add(right)
        .ok_or(Cause::Bounds("original row Layout sum"))
}
fn array_layout<T, E>(count: usize) -> Result<Layout, Cause<E>> {
    Layout::array::<T>(count).map_err(|_| Cause::Bounds("original row Layout"))
}
/// Exact 1.98.1 alloc::sync::ArcInner repr(C) constructor Layout, identical to
/// the existing source-bound bridge profile. SOURCE_LAYOUTS.md binds this to
/// the actual std source, not an assumption about a private type's size.
fn arc_layout<T, E>() -> Result<Layout, Cause<E>> {
    Ok(array_layout::<AtomicUsize, E>(2)?
        .extend(Layout::new::<T>())
        .map_err(|_| Cause::Bounds("original row Arc Layout"))?
        .0
        .pad_to_align())
}

struct SliceLayouts {
    bytes: usize,
    nodes: usize,
    vectors: usize,
}
impl SliceLayouts {
    fn allocation<E>(&mut self, layout: Layout) -> Result<(), Cause<E>> {
        self.bytes = checked_add(self.bytes, layout.size())?;
        Ok(())
    }
    fn vector<T, E>(&mut self, count: usize) -> Result<(), Cause<E>> {
        self.vectors = checked_add(self.vectors, 1)?;
        self.allocation(array_layout::<T, E>(count)?)
    }
    fn node<C: PhysicalControl>(
        &mut self,
        array: &dyn Array,
        control: &mut C,
    ) -> Result<(), Cause<C::Error>> {
        control.checkpoint().map_err(|error| {
            Cause::Alias(AliasError::Interrupted(ControlError::Original(error)))
        })?;
        self.nodes = checked_add(self.nodes, 1)?;
        macro_rules! scalar {
            ($type:ty) => {{
                if array.as_any().downcast_ref::<$type>().is_none() {
                    return Err(Cause::Bounds("original row concrete array"));
                }
                self.allocation(arc_layout::<$type, C::Error>()?)?;
            }};
        }
        // Complete shape/type/concrete-array admission has ALREADY succeeded.
        // This second bounded traversal counts only actual slice constructors.
        match array.data_type() {
            DataType::Boolean => scalar!(BooleanArray),
            DataType::Int32 => scalar!(Int32Array),
            DataType::Int64 => scalar!(Int64Array),
            DataType::Float32 => scalar!(Float32Array),
            DataType::Float64 => scalar!(Float64Array),
            DataType::Date32 => scalar!(Date32Array),
            DataType::Timestamp(_, _) => scalar!(TimestampMicrosecondArray),
            DataType::Decimal128(_, _) => scalar!(Decimal128Array),
            DataType::Utf8 => scalar!(StringArray),
            DataType::Binary => scalar!(BinaryArray),
            DataType::List(_) => scalar!(ListArray),
            DataType::Struct(_) => {
                let array = array
                    .as_any()
                    .downcast_ref::<StructArray>()
                    .ok_or(Cause::Bounds("original row concrete struct"))?;
                self.allocation(arc_layout::<StructArray, C::Error>()?)?;
                self.vector::<ArrayRef, C::Error>(array.num_columns())?;
                for child in array.columns() {
                    self.node(child.as_ref(), control)?;
                }
            }
            DataType::Map(_, _) => {
                let array = array
                    .as_any()
                    .downcast_ref::<MapArray>()
                    .ok_or(Cause::Bounds("original row concrete map"))?;
                self.allocation(arc_layout::<MapArray, C::Error>()?)?;
                // Map::slice clones its by-value entries StructArray: exactly
                // one Vec clone, without slicing/rebuilding its child arrays.
                self.vector::<ArrayRef, C::Error>(array.entries().num_columns())?;
            }
            _ => return Err(Cause::Bounds("original row unsupported slice")),
        }
        Ok(())
    }
}

/// Private one-call recording adapter. Every reserve forwards to the SAME
/// actual W control; neither a quote nor a unit token creates an admission.
/// It stores only the actual successful bridge subdivision in data-only state,
/// so early/partial bridge errors keep their original payment until real Drop.
struct BridgeControl<'a, C: PhysicalControl> {
    actual: &'a mut C,
    payment: Option<&'a Arc<SliceLease<C::Permit>>>,
    maximum: usize,
}
impl<C: PhysicalControl> PhysicalControl for BridgeControl<'_, C> {
    type Error = ControlError<C::Error>;
    type Permit = Arc<SliceLease<C::Permit>>;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.actual.checkpoint().map_err(ControlError::Original)
    }
    fn reserve(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        let payment = self
            .payment
            .ok_or(ControlError::Protocol("original row quote reserve"))?;
        if payment.bridge.get().is_some() {
            return Err(ControlError::Protocol(
                "original row repeated bridge reserve",
            ));
        }
        let bytes_usize = usize::try_from(bytes)
            .map_err(|_| ControlError::Protocol("original row bridge Layout"))?;
        if bytes_usize > self.maximum {
            return Err(ControlError::Protocol("original row bridge quote exceeded"));
        }
        let original = self.actual.reserve(bytes).map_err(ControlError::Original)?;
        payment
            .bridge
            .set(original)
            .map_err(|_| ControlError::Protocol("original row repeated bridge payment"))?;
        Ok(payment.clone())
    }
}

/// Allocation-free bounds + complete graph admission + constructor quote.
/// It does not establish the caller's existing original-P schema authority.
/// The selected row is a full original row; empty tables/zero columns refuse.
pub(super) fn quote<C: PhysicalControl>(
    batch: &RecordBatch,
    row: usize,
    limits: Limits,
    control: &mut C,
) -> Result<Quote, Error<C::Error, C::Permit>> {
    control.checkpoint().map_err(|error| {
        unpaid(Cause::Alias(AliasError::Interrupted(
            ControlError::Original(error),
        )))
    })?;
    if row >= batch.num_rows() {
        return Err(unpaid(Cause::Bounds("original row index")));
    }
    if batch.num_columns() == 0 {
        return Err(unpaid(Cause::Bounds("original row requires full columns")));
    }
    let mut bridge = BridgeControl {
        actual: control,
        payment: None,
        maximum: 0,
    };
    // Existing quote walks the ENTIRE arrays/schema/type graph, including
    // unsliced List values and Map entries; a tiny visible row cannot bypass it.
    let full_graph =
        value_alias::quote::<Arc<SliceLease<C::Permit>>, _>(batch, limits, &mut bridge)
            .map_err(|cause| unpaid(Cause::Alias(cause)))?;
    let mut slices = SliceLayouts {
        bytes: 0,
        nodes: 0,
        vectors: 0,
    };
    slices
        .allocation(arc_layout::<SliceLease<C::Permit>, C::Error>().map_err(unpaid)?)
        .map_err(unpaid)?;
    slices
        .vector::<ArrayRef, C::Error>(batch.num_columns())
        .map_err(unpaid)?;
    for column in batch.columns() {
        slices.node(column.as_ref(), control).map_err(unpaid)?;
    }
    let total = checked_add(slices.bytes, full_graph.requested_bytes).map_err(unpaid)?;
    Ok(Quote {
        slice_requested_bytes: slices.bytes,
        bridge_requested_bytes_upper: full_graph.requested_bytes,
        total_requested_bytes_upper: total,
        sliced_nodes: slices.nodes,
        slice_vectors: slices.vectors,
        full_graph,
    })
}

/// One original row, same columns/order/types/nulls/values and SAME SchemaRef.
/// Original buffer aliases retain the input's existing physical W; the bridge
/// additionally retains this row's actual slice+bridge subdivisions. Live MOR
/// output rows each consume this exact extra sum, rather than sharing one cap.
pub(super) fn slice<C: PhysicalControl>(
    batch: &RecordBatch,
    row: usize,
    limits: Limits,
    control: &mut C,
) -> Result<RecordBatch, Error<C::Error, C::Permit>>
where
    C::Permit: Send + Sync + 'static,
{
    let q = quote(batch, row, limits, control)?;
    let bytes = u64::try_from(q.slice_requested_bytes)
        .map_err(|_| unpaid(Cause::Bounds("original row reserve size")))?;
    let original = control.reserve(bytes).map_err(|error| {
        unpaid(Cause::Alias(AliasError::Interrupted(
            ControlError::Original(error),
        )))
    })?;
    // Includes this exact Arc< SliceLease > Layout before its constructor.
    let payment = Arc::new(SliceLease {
        bridge: OnceLock::new(),
        _slice: original,
    });
    control.checkpoint().map_err(|error| {
        paid(
            Cause::Alias(AliasError::Interrupted(ControlError::Original(error))),
            payment.clone(),
        )
    })?;
    // Bounds and every supported stored graph were admitted before entering
    // Arrow's infallible slice constructors. No take/filter/normalization.
    let sliced = batch.slice(row, 1);
    let mut bridge = BridgeControl {
        actual: control,
        payment: Some(&payment),
        maximum: q.bridge_requested_bytes_upper,
    };
    let result = value_alias::attach(Input::new(sliced, payment.clone()), limits, &mut bridge);
    match result {
        Ok(output) => {
            // The existing bridge reuses Input's exact SchemaRef. No second
            // schema graph or logical/schema authority is manufactured here.
            Ok(output)
        }
        Err(cause) => Err(paid(Cause::Alias(cause), payment)),
    }
}

#[cfg(test)]
#[path = "original_row_tests.rs"]
mod tests;
