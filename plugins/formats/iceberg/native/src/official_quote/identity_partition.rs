//! Borrowed finite Identity spec/type facts and their NEW constructor stores.
//! Values come only from captured declarations/typed Manifest slots, never a path.
//! This buys no source, decoder, task or row authority.
use std::{alloc::Layout, sync::Arc};

use iceberg::spec::{
    Literal, NestedField, PartitionField, PartitionSpec, PrimitiveLiteral, PrimitiveType, Schema,
    Struct, Transform, Type, UnboundPartitionField,
};
use serde_json::Value;

use super::layout_math as m;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Profile,
    Arithmetic,
}
impl From<m::Overflow> for Error {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Dimensions {
    pub fields: usize,
    pub names: usize,
}
fn identifier(s: &str) -> bool {
    let mut b = s.bytes();
    matches!(b.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && b.all(|v| v.is_ascii_alphanumeric() || v == b'_')
}
pub(crate) fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Primitive(
            PrimitiveType::Boolean
                | PrimitiveType::Int
                | PrimitiveType::Long
                | PrimitiveType::Double
                | PrimitiveType::String
        )
    )
}
fn json_scalar(ty: Option<&str>) -> bool {
    matches!(ty, Some("boolean" | "int" | "long" | "double" | "string"))
}
/// All public metadata-column IDs must be excluded before the original
/// get_metadata_field probe: its success route can initialize a process Lazy.
pub(crate) fn data_id(id: i32) -> bool {
    use iceberg::metadata_columns::*;
    id > 0
        && !matches!(
            id,
            RESERVED_FIELD_ID_FILE
                | RESERVED_FIELD_ID_POS
                | RESERVED_FIELD_ID_DELETED
                | RESERVED_FIELD_ID_SPEC_ID
                | RESERVED_FIELD_ID_PARTITION
                | RESERVED_FIELD_ID_DELETE_FILE_PATH
                | RESERVED_FIELD_ID_DELETE_FILE_POS
                | RESERVED_FIELD_ID_CHANGE_TYPE
                | RESERVED_FIELD_ID_CHANGE_ORDINAL
                | RESERVED_FIELD_ID_COMMIT_SNAPSHOT_ID
                | RESERVED_FIELD_ID_ROW_ID
                | RESERVED_FIELD_ID_LAST_UPDATED_SEQUENCE_NUMBER
        )
}
/// Actual captured spec and source schema, with no cache getter/clone.
/// The first family keeps spec0, stable scalar sources and unique Identity keys.
pub(crate) fn spec(value: &PartitionSpec, schema: &Schema) -> Result<Dimensions, Error> {
    // Preserve the prior truly-unpartitioned family; its task spec ID does
    // not create constants or require this new Identity proof.
    if value.fields().is_empty() {
        return Ok(Dimensions::default());
    }
    if value.spec_id() != 0 || value.fields().len() > 16 {
        return Err(Error::Profile);
    }
    let mut out = Dimensions::default();
    for (i, p) in value.fields().iter().enumerate() {
        let source = schema
            .as_struct()
            .fields()
            .iter()
            .find(|f| f.id == p.source_id)
            .ok_or(Error::Profile)?;
        if p.transform != Transform::Identity
            || !data_id(p.source_id)
            || p.field_id != 1000 + i as i32
            || !identifier(&p.name)
            || !scalar(&source.field_type)
            || value.fields()[..i]
                .iter()
                .any(|b| b.source_id == p.source_id || b.field_id == p.field_id || b.name == p.name)
            || schema
                .as_struct()
                .fields()
                .iter()
                .any(|f| f.name == p.name && f.id != p.source_id)
        {
            return Err(Error::Profile);
        }
        out.fields += 1;
        out.names = m::add(out.names, p.name.len())?;
    }
    Ok(out)
}
/// Original JSON declaration guard; schemas have already passed the flat
/// schema guard. Identity source IDs/types must remain identical in ALL those
/// declared schemas in this first family; no spec/source-type evolution inferred.
pub(crate) fn json_fields(fields: &[Value], schemas: &[Value]) -> Result<Dimensions, Error> {
    if fields.len() > 16 {
        return Err(Error::Profile);
    }
    let mut out = Dimensions::default();
    for (i, p) in fields.iter().enumerate() {
        let p = p.as_object().ok_or(Error::Profile)?;
        if p.len() != 4
            || !p
                .keys()
                .all(|k| matches!(k.as_str(), "source-id" | "field-id" | "name" | "transform"))
        {
            return Err(Error::Profile);
        }
        let source = p
            .get("source-id")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(Error::Profile)?;
        let id = p
            .get("field-id")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(Error::Profile)?;
        let name = p
            .get("name")
            .and_then(Value::as_str)
            .ok_or(Error::Profile)?;
        if !data_id(source)
            || id != 1000 + i as i32
            || !identifier(name)
            || p.get("transform").and_then(Value::as_str) != Some("identity")
            || fields[..i].iter().any(|b| {
                b.get("source-id").and_then(Value::as_i64) == Some(i64::from(source))
                    || b.get("field-id").and_then(Value::as_i64) == Some(i64::from(id))
                    || b.get("name").and_then(Value::as_str) == Some(name)
            })
        {
            return Err(Error::Profile);
        }
        let mut ty = None;
        for schema in schemas {
            let fs = schema
                .get("fields")
                .and_then(Value::as_array)
                .ok_or(Error::Profile)?;
            let f = fs
                .iter()
                .find(|f| f.get("id").and_then(Value::as_i64) == Some(i64::from(source)))
                .ok_or(Error::Profile)?;
            let actual = f.get("type").and_then(Value::as_str);
            if !json_scalar(actual)
                || ty.is_some_and(|t| Some(t) != actual)
                || fs.iter().any(|f| {
                    f.get("name").and_then(Value::as_str) == Some(name)
                        && f.get("id").and_then(Value::as_i64) != Some(i64::from(source))
                })
            {
                return Err(Error::Profile);
            }
            ty = actual;
        }
        if ty.is_none() {
            return Err(Error::Profile);
        }
        out.fields += 1;
        out.names = m::add(out.names, name.len())?;
    }
    Ok(out)
}
pub(crate) fn literal(ty: &Type, value: &PrimitiveLiteral) -> bool {
    matches!(
        (ty, value),
        (
            Type::Primitive(PrimitiveType::Boolean),
            PrimitiveLiteral::Boolean(_)
        ) | (
            Type::Primitive(PrimitiveType::Int),
            PrimitiveLiteral::Int(_)
        ) | (
            Type::Primitive(PrimitiveType::Long),
            PrimitiveLiteral::Long(_)
        ) | (
            Type::Primitive(PrimitiveType::Double),
            PrimitiveLiteral::Double(_)
        ) | (
            Type::Primitive(PrimitiveType::String),
            PrimitiveLiteral::String(_)
        )
    )
}
/// Typed partition shape and deep clone requests. A NULL SLOT is legal;
/// absence of the Struct/spec pair is handled at the actual caller boundary.
pub(crate) fn partition(
    value: &Struct,
    specification: &PartitionSpec,
    schema: &Schema,
) -> Result<usize, Error> {
    let d = spec(specification, schema)?;
    if value.fields().len() != d.fields {
        return Err(Error::Profile);
    }
    let mut q = m::vector(d.fields, Layout::new::<Option<Literal>>())?;
    for (p, value) in specification.fields().iter().zip(value.fields()) {
        let source = schema
            .as_struct()
            .fields()
            .iter()
            .find(|f| f.id == p.source_id)
            .ok_or(Error::Profile)?;
        if let Some(value) = value {
            let Literal::Primitive(value) = value else {
                return Err(Error::Profile);
            };
            if !literal(&source.field_type, value) {
                return Err(Error::Profile);
            }
            if let PrimitiveLiteral::String(s) = value {
                q = m::add(q, s.len())?;
            }
        }
    }
    Ok(q)
}
/// Each real partition_type call allocates its own pointer Vec, one name,
/// Box<Type> and NestedField Arc per field. StructType itself stays inline.
/// Only the captured TableMetadata default type is eagerly cache-warmed;
/// task validate does not use lazy lookups. Manifest normalization additionally
/// uses the separately billed name cache below through RawLiteral::try_into.
pub(crate) fn derived_type(d: Dimensions, warmed: bool) -> Result<usize, Error> {
    let mut q = m::sum(&[
        m::vector(d.fields, Layout::new::<Arc<NestedField>>())?,
        m::mul(d.fields, Layout::new::<Type>().size())?,
        m::mul(d.fields, m::arc(Layout::new::<NestedField>())?)?,
        d.names,
    ])?;
    if warmed {
        q = m::sum(&[
            q,
            m::hash(d.fields, Layout::new::<(i32, usize)>())?,
            m::hash(d.fields, Layout::new::<(String, usize)>())?,
            d.names,
        ])?;
    }
    Ok(q)
}
/// Original RawLiteral record conversion calls field_by_name, creating this
/// map once on the local derived StructType. It never calls its id lookup.
pub(crate) fn name_cache(d: Dimensions) -> Result<usize, Error> {
    Ok(m::add(
        m::hash(d.fields, Layout::new::<(String, usize)>())?,
        d.names,
    )?)
}
/// Successful TableMetadata DTO spec Vec plus its separately deep-cloned
/// default spec. Input String copies are already charged by the parent quote;
/// ONLY the default clone and derived-type/cache names are new here.
pub(crate) fn table_stores(d: Dimensions) -> Result<usize, Error> {
    Ok(m::sum(&[
        m::mul(2, m::vector(d.fields, Layout::new::<PartitionField>())?)?,
        d.names,
        derived_type(d, true)?,
    ])?)
}
/// Manifest header parses Vec<PartitionField>, moves each name through one
/// UnboundPartitionField/source_ids Vec and builder Vec, then into a fresh
/// bound Vec. `set_field_ids` has a real assigned-ID HashSet. Header owns no
/// partition_type; that separate call occurs in actual Manifest normalization.
pub(crate) fn header_stores(d: Dimensions) -> Result<usize, Error> {
    Ok(m::sum(&[
        m::vector(d.fields, Layout::new::<PartitionField>())?,
        d.names,
        m::mul(d.fields, "identity".len())?, // Transform::deserialize actual temporary String
        m::vector(d.fields, Layout::new::<UnboundPartitionField>())?,
        m::mul(d.fields, Layout::new::<i32>().size())?,
        m::hash(d.fields, Layout::new::<i32>())?,
        m::vector(d.fields, Layout::new::<PartitionField>())?,
    ])?)
}
