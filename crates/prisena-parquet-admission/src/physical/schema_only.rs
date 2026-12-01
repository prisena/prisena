//! Paid schema construction for a closed checked reader, including empty files.
//!
//! Arrow's Schema/Field/DataType representations cannot carry an arbitrary
//! reservation. The concrete consumer must keep the returned lease until all
//! schema aliases are dead; this module grants no generic bare-Arc escape.
use std::mem::size_of;
use std::sync::Arc;

use arrow_schema::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::{
    PARQUET_FIELD_ID_META_KEY, ProjectionMask, parquet_to_arrow_schema_by_columns,
};
use parquet::schema::types::{SchemaDescriptor, Type};

use super::cursor;
use super::levels;
use super::payload::Work;
use super::prepared::PreparedView;
use super::{PhysicalControl, PhysicalError};

type Result<T, E> = std::result::Result<T, PhysicalError<E>>;

struct Owner<P, O> {
    // Every real schema/descriptor drops before its original payment/owner.
    schema: SchemaRef,
    descriptor: Arc<SchemaDescriptor>,
    _source: O,
    _permit: P,
    bytes: u64,
    flat_owned: bool,
}
/// An admitted schema construction, with no row/batch/completeness claim.
///
/// Intended for a closed reader whose internal Schema/Field/DataType aliases
/// are source-audited. It does not attach payment to arbitrary naked Arrow Arcs.
/// Consumers keep the explicit lease through the last corresponding alias,
/// rebind emitted flat batches to their separately-paid expected schema, and
/// never publish this file schema. An empty file produces no synthetic batch.
pub struct PhysicalSchema<P, O> {
    owner: Arc<Owner<P, O>>,
}
impl<P, O> Clone for PhysicalSchema<P, O> {
    fn clone(&self) -> Self {
        Self {
            owner: self.owner.clone(),
        }
    }
}
/// Same original schema reservation/source owner, without another allowance.
/// Keep it through every corresponding SchemaRef, nested Field and DataType
/// alias, including after the stream/producer has stopped. Dropping a wrapper
/// alone is not evidence that such aliases have died.
pub struct PhysicalSchemaLease<P, O> {
    _owner: Arc<Owner<P, O>>,
}
impl<P, O> Clone for PhysicalSchemaLease<P, O> {
    fn clone(&self) -> Self {
        Self {
            _owner: self._owner.clone(),
        }
    }
}
impl<P, O> PhysicalSchema<P, O> {
    pub(super) fn source(&self) -> &O {
        &self.owner._source
    }
    pub(super) fn is_flat_owned(&self) -> bool {
        self.owner.flat_owned
    }
    pub(super) fn bytes(&self) -> u64 {
        self.owner.bytes
    }

    /// Share the original owner with a closed Send+Sync consumer without a
    /// second owner allocation. The concrete stream must drop all private
    /// schemas/descriptors before this owner and publish only its paid expected
    /// schema. Any/Send/Sync is type erasure, never source or funding authority.
    pub fn into_shared_parts(
        self,
    ) -> (
        Arc<SchemaDescriptor>,
        SchemaRef,
        Arc<dyn std::any::Any + Send + Sync>,
    )
    where
        P: Send + Sync + 'static,
        O: Send + Sync + 'static,
    {
        (
            self.owner.descriptor.clone(),
            self.owner.schema.clone(),
            self.owner,
        )
    }
    /// Transfer only to the source-audited closed consumer described above.
    /// The lease is mandatory through every returned schema/descriptor alias;
    /// this split is not automatic alias ownership or row-reader authority.
    pub fn into_parts(self) -> (Arc<SchemaDescriptor>, SchemaRef, PhysicalSchemaLease<P, O>) {
        (
            self.owner.descriptor.clone(),
            self.owner.schema.clone(),
            PhysicalSchemaLease { _owner: self.owner },
        )
    }
}
fn add<E>(a: u64, b: u64) -> Result<u64, E> {
    a.checked_add(b)
        .ok_or(PhysicalError::Limit("schema-only storage"))
}
fn mul<E>(a: usize, b: usize) -> Result<u64, E> {
    a.checked_mul(b)
        .and_then(|n| u64::try_from(n).ok())
        .ok_or(PhysicalError::Limit("schema-only storage"))
}
/// Parquet59.3 complex::ParquetField has i16/i16/bool/DataType plus a tagged
/// Primitive{usize,TypePtr}/Group{Vec<ParquetField>}/Virtual enum. This sum (both
/// concrete largest payloads plus a usize discriminant) bounds that private
/// inline layout. It is a source upper bound, not copied conversion semantics.
type ParquetFieldUpper = (i16, i16, bool, DataType, usize, Arc<Type>, Vec<usize>);

pub(super) fn quote<P, O, C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
) -> Result<u64, C::Error> {
    quote_profile::<P, O, C>(view, control, false)
}
pub(super) fn quote_flat_owned<P, O, C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
) -> Result<u64, C::Error> {
    quote_profile::<P, O, C>(view, control, true)
}
fn quote_profile<P, O, C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
    flat_owned: bool,
) -> Result<u64, C::Error> {
    let mut bytes = quote_construction_profile(view, control, flat_owned)?;
    bytes = add(bytes, cursor::arc_bytes::<Owner<P, O>, C::Error>()?)?;
    bytes = add(bytes, cursor::arc_bytes::<SchemaDescriptor, C::Error>()?)?;
    // Only the schema-only API clones the descriptor: shared Type/column Arcs,
    // one column-pointer Vec and one leaf_to_base Vec, not another source tree.
    bytes = add(
        bytes,
        mul(
            view.schema().num_columns(),
            size_of::<Arc<Type>>() + size_of::<usize>(),
        )?,
    )?;
    if add(view.metadata_allowance, bytes)? > view.limits.max_working_bytes {
        return Err(PhysicalError::Limit("schema-only joint working bytes"));
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(bytes)
}
/// Shared *constructor* requests only. No schema-only Owner, source/metadata
/// tree clone or descriptor bill is used to pay a different consumer.
pub(super) fn quote_flat_construction<C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
) -> Result<u64, C::Error> {
    quote_construction_profile(view, control, true)
}
/// The existing complete Parquet59.3 source upper, additionally wrapped in the
/// actual Arc allocation pattern. This is not reflection of its private ABI.
pub(super) fn root_field_owner_bytes<E>() -> Result<u64, E> {
    cursor::arc_bytes::<ParquetFieldUpper, E>()
}
fn quote_construction_profile<C: PhysicalControl>(
    view: &PreparedView<'_>,
    control: &mut C,
    flat_owned: bool,
) -> Result<u64, C::Error> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let schema = view.schema();
    let fields = schema.root_schema().get_fields();
    // Flat scalar output prevents a file Field Arc escaping through an array's
    // DataType after the concrete consumer rebinds its expected output schema.
    if fields.is_empty()
        || fields.len() != schema.num_columns()
        || fields.iter().any(|f| !f.is_primitive())
    {
        return Err(PhysicalError::Unsupported(
            "schema-only flat scalar profile",
        ));
    }
    if view
        .metadata
        .file_metadata()
        .key_value_metadata()
        .is_some_and(|items| items.iter().any(|v| v.key == "ARROW:schema"))
    {
        return Err(PhysicalError::Unsupported(
            "schema-only embedded Arrow hint",
        ));
    }
    let mut selected = [0usize; 512];
    if fields.len() > selected.len() {
        return Err(PhysicalError::Limit("schema-only leaves"));
    }
    for (i, v) in selected[..fields.len()].iter_mut().enumerate() {
        *v = i;
    }
    let mut work = Work::new(view.limits.max_work_steps);
    // Existing admission checks exact scalar/logical/repetition/profile before
    // calling any published Arrow schema constructor; this pass allocates zero.
    let estimate = if flat_owned {
        levels::estimate_flat_owned
    } else {
        levels::estimate
    };
    estimate(
        schema,
        &selected[..fields.len()],
        &view.limits,
        super::scalar::ScalarPolicy::Original,
        &mut work,
        control,
    )?;
    let mut bytes = cursor::arc_bytes::<Schema, C::Error>()?;
    // complex::visit_struct allocates SchemaBuilder Vec + children Vec; its
    // finish copies FieldRefs into an Arc slice while both Vecs still overlap.
    bytes = add(
        bytes,
        mul(
            fields.len(),
            size_of::<ParquetFieldUpper>() + 2 * size_of::<Arc<Field>>(),
        )?,
    )?;
    bytes = add(bytes, cursor::arc_bytes::<[usize; 0], C::Error>()?)?;
    for field in fields {
        bytes = add(bytes, cursor::arc_bytes::<Field, C::Error>()?)?;
        bytes = add(bytes, field.name().len() as u64)?;
        if field.get_basic_info().has_id() {
            // std/hashbrown one-entry HashMap: 4 buckets and one16-byte ctrl
            // group, rounded to pair alignment. Both new key/value Strings
            // overlap the map. A signed i32 formats in <=11 characters;32B
            // covers one8->16 formatter growth including old/new blocks.
            bytes = add(bytes, mul(4, size_of::<(String, String)>())?)?;
            bytes = add(bytes, 16 + std::mem::align_of::<(String, String)>() as u64)?;
            bytes = add(bytes, (PARQUET_FIELD_ID_META_KEY.len() + 32) as u64)?;
            // Arrow 60 then copies that map into its ordered Metadata.
            bytes = add(bytes, cursor::field_id_metadata_bytes::<C::Error>()?)?;
        }
    }
    Ok(bytes)
}
pub(super) fn prepare<C: PhysicalControl, O>(
    view: PreparedView<'_>,
    source: O,
    control: &mut C,
) -> Result<PhysicalSchema<C::Permit, O>, C::Error> {
    let bytes = quote::<C::Permit, O, C>(&view, control)?;
    prepare_quoted(view, source, control, bytes, false)
}
pub(super) fn prepare_flat_owned<C: PhysicalControl, O>(
    view: PreparedView<'_>,
    source: O,
    control: &mut C,
) -> Result<PhysicalSchema<C::Permit, O>, C::Error> {
    let bytes = quote_flat_owned::<C::Permit, O, C>(&view, control)?;
    prepare_quoted(view, source, control, bytes, true)
}
fn prepare_quoted<C: PhysicalControl, O>(
    view: PreparedView<'_>,
    source: O,
    control: &mut C,
    bytes: u64,
    flat_owned: bool,
) -> Result<PhysicalSchema<C::Permit, O>, C::Error> {
    let permit = control.reserve(bytes).map_err(PhysicalError::Interrupted)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    // None is deliberate. Embedded Arrow metadata never selects a constructor,
    // external type or schema hint, even for a file with no Row Groups.
    let schema = parquet_to_arrow_schema_by_columns(view.schema(), ProjectionMask::all(), None)
        .map_err(|_| PhysicalError::Invalid("schema-only admitted constructor"))?;
    let descriptor = Arc::new(view.schema().clone());
    let schema = Arc::new(schema);
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let owner = Arc::new(Owner {
        schema,
        descriptor,
        _source: source,
        _permit: permit,
        bytes,
        flat_owned,
    });
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(PhysicalSchema { owner })
}
