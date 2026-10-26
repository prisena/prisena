//! Compare the actual latest commit declaration with checked physical fields.
//!
//! No evolution, defaults, missing-field fill, cast, virtual metadata or Arrow
//! schema normalization occurs. The Query keeps its observed physical schema.
//! A physical required field is contained by a nullable logical declaration;
//! a nullable physical field cannot satisfy a required logical declaration.
use super::ranges::{HeldRange, ReadError, ReadState};
use super::read_allocation::ReadAllocation;
use crate::{HudiSession, cow_capture::CowScope};
use arrow_schema::{DataType, Field, FieldRef, SchemaRef, TimeUnit};
use prisena_hudi::cow_schema::{self, OwnedSchema, PureNodeKind};
use prisena_hudi::cow_selection::SchemaSource;
use prisena_json::{self as json, JsonError, JsonLimits, Kind};
use prisena_parquet_admission::physical::PhysicalControl;

const META: [&str; 5] = [
    "_hoodie_commit_time",
    "_hoodie_commit_seqno",
    "_hoodie_record_key",
    "_hoodie_partition_path",
    "_hoodie_file_name",
];
#[derive(Debug)]
pub(super) enum Error {
    Read(ReadError),
    Refused {
        code: &'static str,
        subject: &'static str,
    },
}
fn refused(code: &'static str, subject: &'static str) -> Error {
    Error::Refused { code, subject }
}
fn mismatch(subject: &'static str) -> Error {
    refused("hudiSchemaMismatch", subject)
}
fn malformed(subject: &'static str) -> Error {
    refused("hudiMalformedSchema", subject)
}
fn json_failure(error: JsonError<ReadError>) -> Error {
    match error {
        JsonError::Interrupted(error) => Error::Read(error),
        JsonError::Limit { .. } => refused("hudiQueryBudgetExceeded", "latest-schema-json"),
        JsonError::Allocation { .. } => refused("hudiQueryAllocationFailed", "latest-schema-json"),
        _ => malformed("latest-schema-json"),
    }
}
fn declaration_failure(error: cow_schema::Error<ReadError>) -> Error {
    match error {
        cow_schema::Error::Interrupted(error) => Error::Read(error),
        cow_schema::Error::Json(error) => json_failure(error),
        cow_schema::Error::Unsupported { feature, .. } => refused("hudiUnsupportedSchema", feature),
        cow_schema::Error::Invalid { field, .. } => malformed(field),
        cow_schema::Error::Limit { axis, .. } => refused("hudiQueryBudgetExceeded", axis),
        cow_schema::Error::Allocation => refused("hudiQueryAllocationFailed", "latest-schema"),
        cow_schema::Error::Quote(_) => refused("hudiQueryBudgetExceeded", "latest-schema-storage"),
    }
}
fn outer_limits() -> JsonLimits {
    JsonLimits {
        max_input_bytes: cow_schema::MAX_OUTER_BYTES,
        max_depth: 0,
        max_nodes: 1,
        max_string_bytes: cow_schema::MAX_DECODED_BYTES,
        max_total_string_bytes: cow_schema::MAX_DECODED_BYTES,
        max_container_items: 0,
        max_total_container_items: 0,
        max_number_bytes: 0,
        max_work_steps: cow_schema::MAX_WORK_STEPS,
    }
}
/// Additional source component for the final P policy: the leaf's actual fixed
/// Vec-family ceiling plus this one-node outer token index. No credit is minted.
pub(super) fn planning_bytes() -> Option<usize> {
    cow_schema::MAX_STORAGE_BYTES.checked_add(std::mem::size_of::<json::Node>())
}
fn declaration(session: &HudiSession) -> Result<(&[u8], usize), Error> {
    let CowScope::Frozen(recipe) = &session.cow else {
        return Err(refused("hudiSchemaUnavailable", "no-frozen-recipe"));
    };
    let SchemaSource::Commit {
        active_ordinal,
        outer_declaration: Some(span),
    } = recipe.selection.schema()
    else {
        return Err(refused("hudiSchemaUnavailable", "latest-completed-commit"));
    };
    if span.active_ordinal != active_ordinal {
        return Err(malformed("schema-source-ordinal"));
    }
    let entry = session
        .timeline
        .entries
        .get(active_ordinal)
        .ok_or_else(|| malformed("schema-source-ordinal"))?;
    if !entry.completed {
        return Err(malformed("schema-source-state"));
    }
    let member = entry
        .payload
        .ok_or_else(|| malformed("schema-source-payload"))?;
    let bytes = session
        .source
        .metadata_bytes(member)
        .map_err(|_| malformed("schema-source-payload"))?;
    let encoded = bytes
        .get(span.start..span.end)
        .ok_or_else(|| malformed("schema-source-span"))?;
    Ok((encoded, span.decoded_len))
}
fn meta_fields(session: &HudiSession) -> Result<bool, Error> {
    populated_meta(session.inspection.get("hoodie.populate.meta.fields"))
}
fn populated_meta(value: Option<&str>) -> Result<bool, Error> {
    match value {
        None | Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(refused("hudiUnsupportedSchema", "populate-meta-fields")),
    }
}

struct Compare<'a, C: PhysicalControl<Error = ReadError>> {
    logical: &'a OwnedSchema,
    control: &'a mut C,
    work: usize,
}
impl<C: PhysicalControl<Error = ReadError>> Compare<'_, C> {
    fn step(&mut self, units: usize) -> Result<(), Error> {
        self.work = self
            .work
            .checked_add(units)
            .filter(|work| *work <= cow_schema::MAX_WORK_STEPS)
            .ok_or_else(|| refused("hudiQueryBudgetExceeded", "schema-comparison-work"))?;
        self.control.checkpoint().map_err(Error::Read)
    }
    fn field(&mut self, id: usize, physical: &Field, depth: usize) -> Result<(), Error> {
        let name = self
            .logical
            .field_name(id)
            .ok_or_else(|| malformed("logical-field-name"))?;
        self.step(
            name.len()
                .checked_add(physical.name().len())
                .and_then(|n| n.checked_add(1))
                .ok_or_else(|| refused("hudiQueryBudgetExceeded", "schema-comparison-work"))?,
        )?;
        if name != physical.name() {
            return Err(mismatch("field-name-or-order"));
        }
        self.value(id, physical.data_type(), physical.is_nullable(), depth)
    }
    fn record(&mut self, id: usize, physical: &[FieldRef], depth: usize) -> Result<(), Error> {
        self.step(
            physical
                .len()
                .checked_add(1)
                .ok_or_else(|| mismatch("record-fields"))?,
        )?;
        if physical.len() > cow_schema::MAX_FIELDS {
            return Err(mismatch("record-fields"));
        }
        let node = self
            .logical
            .nodes()
            .get(id)
            .ok_or_else(|| malformed("logical-node"))?;
        if node.kind() != PureNodeKind::Record {
            return Err(mismatch("record-type"));
        }
        let end = node.next();
        let mut at = node.child().unwrap_or(end);
        for field in physical {
            if at >= end {
                return Err(mismatch("extra-physical-field"));
            }
            self.field(at, field, depth + 1)?;
            at = self
                .logical
                .nodes()
                .get(at)
                .ok_or_else(|| malformed("logical-node"))?
                .next();
        }
        if at != end {
            return Err(mismatch("missing-physical-field"));
        }
        Ok(())
    }
    fn value(
        &mut self,
        id: usize,
        physical: &DataType,
        nullable: bool,
        depth: usize,
    ) -> Result<(), Error> {
        self.step(1)?;
        if depth > cow_schema::MAX_DEPTH {
            return Err(mismatch("type-depth"));
        }
        let node = self
            .logical
            .nodes()
            .get(id)
            .ok_or_else(|| malformed("logical-node"))?;
        if !node.nullable() && nullable {
            return Err(mismatch("required-logical-field"));
        }
        let child = node.child();
        let scalar = match (node.kind(), physical) {
            (PureNodeKind::Boolean, DataType::Boolean)
            | (PureNodeKind::Int, DataType::Int32)
            | (PureNodeKind::Long, DataType::Int64)
            | (PureNodeKind::Float, DataType::Float32)
            | (PureNodeKind::Double, DataType::Float64)
            | (PureNodeKind::Bytes, DataType::Binary)
            | (PureNodeKind::String, DataType::Utf8)
            | (PureNodeKind::Date, DataType::Date32)
            | (PureNodeKind::Decimal10_5, DataType::Decimal128(10, 5)) => true,
            (
                PureNodeKind::TimestampMicros,
                DataType::Timestamp(TimeUnit::Microsecond, Some(zone)),
            ) => {
                self.step(
                    zone.len()
                        .checked_add(1)
                        .ok_or_else(|| mismatch("timestamp-zone"))?,
                )?;
                zone.as_ref() == "UTC"
            }
            (PureNodeKind::Record, DataType::Struct(fields)) => {
                return self.record(id, fields, depth);
            }
            (PureNodeKind::Array, DataType::List(item)) => {
                return self.value(
                    child.ok_or_else(|| malformed("array-item"))?,
                    item.data_type(),
                    item.is_nullable(),
                    depth + 1,
                );
            }
            (PureNodeKind::Map, DataType::Map(entry, false)) => {
                let DataType::Struct(fields) = entry.data_type() else {
                    return Err(mismatch("map-entry"));
                };
                if entry.is_nullable()
                    || fields.len() != 2
                    || fields[0].is_nullable()
                    || fields[0].data_type() != &DataType::Utf8
                    || fields[0].name() != "key"
                    || fields[1].name() != "value"
                {
                    return Err(mismatch("map-key-value"));
                }
                return self.value(
                    child.ok_or_else(|| malformed("map-value"))?,
                    fields[1].data_type(),
                    fields[1].is_nullable(),
                    depth + 1,
                );
            }
            _ => false,
        };
        if scalar {
            Ok(())
        } else {
            Err(mismatch("logical-physical-type"))
        }
    }
}
fn compare<C: PhysicalControl<Error = ReadError>>(
    logical: &OwnedSchema,
    physical: &SchemaRef,
    populated: bool,
    control: &mut C,
) -> Result<(), Error> {
    let mut walk = Compare {
        logical,
        control,
        work: 0,
    };
    walk.step(1)?;
    let mut fields: &[FieldRef] = physical.fields();
    if fields.len() > cow_schema::MAX_FIELDS + META.len() {
        return Err(mismatch("record-fields"));
    }
    if populated {
        if fields.len() < META.len() {
            return Err(mismatch("metadata-fields"));
        }
        for (field, name) in fields[..META.len()].iter().zip(META) {
            walk.step(
                field
                    .name()
                    .len()
                    .checked_add(name.len())
                    .and_then(|n| n.checked_add(1))
                    .ok_or_else(|| mismatch("metadata-fields"))?,
            )?;
            if field.name() != name || field.data_type() != &DataType::Utf8 {
                return Err(mismatch("metadata-fields"));
            }
        }
        fields = &fields[META.len()..];
    }
    for field in fields {
        walk.step(
            field
                .name()
                .len()
                .checked_add(1)
                .ok_or_else(|| mismatch("field-name"))?,
        )?;
        if field.name().starts_with("_hoodie_") {
            return Err(refused("hudiUnsupportedSchema", "reserved-data-field"));
        }
    }
    walk.record(0, fields, 0)
}

/// Called directly by the private binder. It parses the ORIGINAL latest source
/// token and compares real checked fields; it accepts no boolean/permission token.
pub(super) fn admit(scope: &ReadAllocation<ReadState>, physical: &SchemaRef) -> Result<(), Error> {
    let (encoded, expected_decoded) = declaration(&scope.get().session)?;
    let member = match &scope.get().session.cow {
        CowScope::Frozen(recipe) => recipe.selected_members.first().copied(),
        CowScope::MetadataOnly { .. } => None,
    }
    .ok_or_else(|| refused("hudiSchemaUnavailable", "empty-physical-recipe"))?;
    let (_, mut control) = HeldRange::planning(scope, member).map_err(Error::Read)?;
    let json_limits = outer_limits();
    let index_quote = json::index_storage_quote::<ReadError>(encoded.len(), &json_limits)
        .map_err(json_failure)?;
    let index_permit = control.reserve(index_quote as u64).map_err(Error::Read)?;
    let index =
        json::index(encoded, &json_limits, || control.checkpoint()).map_err(json_failure)?;
    if index.node(0).kind != Kind::String {
        return Err(malformed("schema-source-token"));
    }
    let text = index
        .text(0)
        .ok_or_else(|| malformed("schema-source-token"))?;
    if text.decoded_len() != expected_decoded {
        return Err(malformed("schema-source-span"));
    }
    let limits = cow_schema::Limits::default();
    let quote = cow_schema::storage_quote(text, &limits)
        .map_err(|_| refused("hudiQueryBudgetExceeded", "latest-schema-storage"))?;
    let semantic_permit = control
        .reserve(quote.peak_requested_bytes as u64)
        .map_err(Error::Read)?;
    let logical =
        cow_schema::inspect(text, &limits, || control.checkpoint()).map_err(declaration_failure)?;
    let result = compare(
        &logical,
        physical,
        meta_fields(&scope.get().session)?,
        &mut control,
    );
    drop(logical);
    drop(semantic_permit);
    drop(index);
    drop(index_permit);
    result
}

#[cfg(test)]
#[path = "logical_schema_tests.rs"]
mod tests;
