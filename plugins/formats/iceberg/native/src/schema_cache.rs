//! Eagerly initialize official StructType's two lazy indexes while its original
//! TableMetadata/ManifestMetadata constructor payment is still alive. A final
//! resident audit must read the resulting cache capacities independently.
//!
//! This does not create a payment, retained owner or Session. A later clone or
//! newly constructed StructType remains the later Job's own funding obligation.
use std::fmt;

use iceberg::spec::{Schema, StructType, TableMetadata, Type};
use prisena_ocf::complete::CompleteCheck;

use super::ocf_import::{Constructor, Control};

#[derive(Debug)]
pub enum CacheFailure<E> {
    Current(E),
    Depth,
}
impl<E: fmt::Display> fmt::Display for CacheFailure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current(error) => error.fmt(f),
            Self::Depth => f.write_str("Official schema cache depth limit"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for CacheFailure<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Current(error) => Some(error),
            Self::Depth => None,
        }
    }
}
fn check<C: Control>(
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CacheFailure<C::Error>> {
    control.checkpoint().map_err(CacheFailure::Current)?;
    alive().map_err(CacheFailure::Current)
}
fn kind<C: Control>(
    value: &Type,
    depth: usize,
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CacheFailure<C::Error>> {
    check(control, alive)?;
    if depth > 64 {
        return Err(CacheFailure::Depth);
    }
    match value {
        Type::Struct(value) => structure(value, depth, control, alive),
        Type::List(value) => kind(&value.element_field.field_type, depth + 1, control, alive),
        Type::Map(value) => {
            kind(&value.key_field.field_type, depth + 1, control, alive)?;
            kind(&value.value_field.field_type, depth + 1, control, alive)
        }
        Type::Primitive(_) | Type::Variant(_) => Ok(()),
    }
}
fn structure<C: Control>(
    value: &StructType,
    depth: usize,
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CacheFailure<C::Error>> {
    check(control, alive)?;
    if depth > 64 {
        return Err(CacheFailure::Depth);
    }
    // The keys are irrelevant: these actual public methods initialize the
    // complete corresponding map, not a partial index for the requested key.
    control.constructor(Constructor::SchemaCache);
    check(control, alive)?;
    let _ = value.field_by_id(i32::MIN);
    control.constructor(Constructor::SchemaCache);
    check(control, alive)?;
    let _ = value.field_by_name("");
    for field in value.fields() {
        kind(&field.field_type, depth + 1, control, alive)?;
    }
    Ok(())
}
/// Call only while the original Schema's complete constructor/cache payment is
/// alive. Traversal itself borrows the immutable official tree and allocates no
/// visitor result Vecs, copies, sources or error messages.
pub fn schema<C: Control>(
    value: &Schema,
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CacheFailure<C::Error>> {
    structure(value.as_struct(), 0, control, alive)
}
/// Root metadata has an independently stored default partition type in addition
/// to its Arc schemas. Warm that exact object as well, without constructing a
/// new partition type or pretending another clone is the same evidence.
pub fn table<C: Control>(
    value: &TableMetadata,
    control: &mut C,
    alive: &CompleteCheck<C::Error>,
) -> Result<(), CacheFailure<C::Error>> {
    for value in value.schemas_iter() {
        schema(value, control, alive)?;
    }
    structure(value.default_partition_type(), 0, control, alive)
}
