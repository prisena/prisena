//! Originally paid, value-only Arrow schema construction from checked metadata.
//!
//! The source/metadata preparation remains borrowed during construction. The
//! returned owner retains only the Arrow schema and the SAME original permit.
use super::cursor::{add, arc_bytes, field_id_metadata_bytes};
use super::levels;
use super::payload::Work;
use super::prepared::PreparedView;
use super::{PhysicalControl, PhysicalError};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::parquet_to_arrow_schema;
use parquet::schema::types::Type;
use std::mem::{align_of, size_of};
use std::sync::Arc;

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;

/// One originally admitted Arrow schema allocation and its covering permit.
///
/// A Query caller supplies a planning-only control whose permit is value-only
/// original payment, never a source, Session, guard, Task or runtime. Erasing the
/// returned SAME Arc through the SDK's RetainedValueOwner allocates no wrapper.
/// Bare SchemaRefs cloned out of this owner still require their covering owner
/// through their final alias; this is not an Arrow buffer attachment.
pub struct OwnedArrowSchema<P> {
    // Actual value FIRST, original payment LAST, including error/unwind cleanup.
    schema: SchemaRef,
    _permit: P,
}
impl<P> OwnedArrowSchema<P> {
    pub fn schema(&self) -> &SchemaRef {
        &self.schema
    }
}

#[derive(Default)]
struct Counts {
    nodes: u64,
    names: u64,
}
fn counts<C: PhysicalControl>(node: &Type, work: &mut Work, control: &mut C) -> Result<Counts, C> {
    work.step(1 + node.name().len(), control)?;
    let mut out = Counts {
        nodes: 1,
        names: u64::try_from(node.name().len())
            .map_err(|_| PhysicalError::Limit("arrow-schema-name-bytes"))?,
    };
    if !node.is_primitive() {
        for child in node.get_fields() {
            let child = counts(child, work, control)?;
            out.nodes = add(out.nodes, child.nodes)?;
            out.names = add(out.names, child.names)?;
        }
    }
    Ok(out)
}
fn mul<E>(a: u64, b: u64) -> std::result::Result<u64, PhysicalError<E>> {
    a.checked_mul(b)
        .ok_or(PhysicalError::Limit("arrow-schema-construction-bytes"))
}
fn quote<P, E>(count: &Counts) -> std::result::Result<u64, PhysicalError<E>> {
    // Selected Parquet/Arrow60.2.0, Rust1.98.1 64-bit source terms. No embedded
    // hint, virtual column, extension type or dictionary-type constructor runs.
    // ParquetField's private enum is at most Vec(24)+tag(8); its DataType<=64,
    // two i16, bool and field-order padding fit128. The guards keep these source
    // terms explicit rather than treating a measured successful peak as a quote.
    if size_of::<usize>() != 8
        || size_of::<Vec<usize>>() != 24
        || size_of::<DataType>() > 64
        || align_of::<DataType>() > 8
        || align_of::<Field>() > 8
    {
        return Err(PhysicalError::Unsupported("arrow-schema-layout"));
    }
    // Normalization creates at most two logical nodes per raw Parquet node.
    // Four slots cover their complete child-vector/Field allocation overlap:
    // private ParquetField vectors; Arc<Field>; Vec<FieldRef> -> Arc<[FieldRef]>;
    // and each field-ID map (one-entry HashMap has four48B buckets + controls,
    // bounded here by256), exact static key, at most32B decimal String work and
    // Arrow 60's copy of that map into its ordered Metadata.
    // Names have eight full copies including legacy-list `_tuple` formatting;
    //64/node covers generated suffixes and the UTC Arc<str> allocation. Counting
    // all raw nodes also includes list/map wrappers omitted by the logical walk.
    const PRIVATE_FIELD: u64 = 128;
    const FIELD_ID_TABLE: u64 = 256;
    const FIELD_ID_KEY: u64 = b"PARQUET:field_id".len() as u64;
    let per_slot = add(
        add(PRIVATE_FIELD, arc_bytes::<Field, E>()?)?,
        add(
            2 * size_of::<Arc<Field>>() as u64 + 2 * size_of::<usize>() as u64,
            add(
                FIELD_ID_TABLE + FIELD_ID_KEY + 32,
                field_id_metadata_bytes::<E>()?,
            )?,
        )?,
    )?;
    let nodes = mul(count.nodes, add(mul(4, per_slot)?, 64)?)?;
    let names = mul(count.names, 8)?;
    add(
        add(nodes, names)?,
        add(
            arc_bytes::<Schema, E>()?,
            arc_bytes::<OwnedArrowSchema<P>, E>()?,
        )?,
    )
}

pub(super) fn construct<C: PhysicalControl>(
    view: PreparedView<'_>,
    control: &mut C,
) -> Result<Arc<OwnedArrowSchema<C::Permit>>, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let mut work = Work::new(view.limits.max_work_steps);
    // The SAME checked physical shape validator runs allocation-free, including
    // the actual selected options. No arbitrary SchemaDescriptor constructor is
    // exported and an empty/unadmitted shape never reaches Arrow.
    levels::estimate_all(
        view.schema(),
        &view.limits,
        &mut work,
        control,
        view.options,
    )?;
    let count = counts(view.schema().root_schema(), &mut work, control)?;
    let allowance = quote::<C::Permit, C::Error>(&count)?;
    if add::<C::Error>(view.metadata_allowance, allowance)? > view.limits.max_working_bytes {
        return Err(PhysicalError::Limit("arrow-schema-joint-working-bytes"));
    }
    let steps = add(mul(count.nodes, 64)?, mul(count.names, 8)?)?;
    work.step(
        usize::try_from(steps).map_err(|_| PhysicalError::Limit("arrow-schema-work"))?,
        control,
    )?;
    // Reserve before ANY Arrow/name/type/SchemaArc/ownerArc constructor. Locals
    // declared later drain before this original payment on every failure path.
    let permit = control
        .reserve(allowance)
        .map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    #[cfg(test)]
    CONSTRUCTORS.with(|n| n.set(n.get() + 1));
    let result = parquet_to_arrow_schema(view.schema(), None);
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let schema = result.map_err(|_| PhysicalError::Invalid("arrow-schema-constructor"))?;
    if schema.fields().is_empty() {
        return Err(PhysicalError::Invalid("empty-admitted-arrow-schema"));
    }
    let schema = Arc::new(schema);
    let owner = Arc::new(OwnedArrowSchema {
        schema,
        _permit: permit,
    });
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(owner)
}

#[cfg(test)]
thread_local! { static CONSTRUCTORS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
#[path = "schema_tests.rs"]
mod tests;
