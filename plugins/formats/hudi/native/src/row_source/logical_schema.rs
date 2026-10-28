//! Compare the actual latest commit declaration with checked physical fields.
//!
//! No evolution, defaults, missing-field fill, cast, virtual metadata or Arrow
//! schema normalization occurs. The Query keeps its observed physical schema.
//! A physical required field is contained by a nullable logical declaration;
//! a nullable physical field cannot satisfy a required logical declaration.
use super::ranges::{Control, HeldRange, ReadError, ReadState};
use super::read_allocation::ReadAllocation;
use crate::{HudiSession, cow_capture::CowScope};
use arrow_schema::{DataType, Field, FieldRef, SchemaRef, TimeUnit};
use prisena_hudi::cow_schema::{self, OwnedSchema, PureNodeKind};
use prisena_hudi::cow_selection::SchemaSource;
use prisena_json::{self as json, JsonError, JsonLimits, Kind};
use prisena_parquet_admission::physical::PhysicalControl;

/// Hudi's stored meta columns, first in every row when populated.
pub(crate) const META: [&str; 5] = [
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
/// Input-wide MOR schema work includes original JSON/schema parser steps and
/// the same comparison walker; COW continues through a fresh original counter.
pub(super) struct MorWork {
    used: usize,
}
impl MorWork {
    pub(super) fn new() -> Self {
        Self { used: 0 }
    }
    fn remaining(&self) -> usize {
        cow_schema::MAX_WORK_STEPS.saturating_sub(self.used)
    }
    fn take(&mut self, n: usize) -> Result<(), Error> {
        self.used = self
            .used
            .checked_add(n)
            .filter(|n| *n <= cow_schema::MAX_WORK_STEPS)
            .ok_or_else(|| refused("hudiQueryBudgetExceeded", "mor-schema-work"))?;
        Ok(())
    }
}
fn compare_root<C: PhysicalControl<Error = ReadError>>(
    logical: &OwnedSchema,
    physical: &SchemaRef,
    populated: bool,
    full_stored: bool,
    control: &mut C,
    used: &mut usize,
) -> Result<(), Error> {
    let mut walk = Compare {
        logical,
        control,
        work: *used,
    };
    let result = (|| {
        walk.step(1)?;
        let all: &[FieldRef] = physical.fields();
        let mut fields = all;
        if fields.len() > cow_schema::MAX_FIELDS + META.len() {
            return Err(mismatch("record-fields"));
        }
        // The flag controls value population, not the physical writer schema:
        // pinned HudiWriteHandle always adds metadata fields. When disabled,
        // accept only an actually observed, complete fixed prefix or no prefix.
        // No field is manufactured and user fields still match the declaration.
        let observed_prefix = fields.first().is_some_and(|field| field.name() == META[0]);
        if populated || observed_prefix {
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
        walk.record(0, if full_stored { all } else { fields }, 0)
    })();
    *used = walk.work;
    result
}

fn compare<C: PhysicalControl<Error = ReadError>>(
    logical: &OwnedSchema,
    physical: &SchemaRef,
    populated: bool,
    control: &mut C,
) -> Result<(), Error> {
    compare_root(logical, physical, populated, false, control, &mut 0)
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
    admit_outer(
        encoded,
        expected_decoded,
        physical,
        || meta_fields(&scope.get().session),
        &mut control,
        None,
    )
}
fn admit_outer<C: PhysicalControl<Error = ReadError>, F: FnOnce() -> Result<bool, Error>>(
    encoded: &[u8],
    expected_decoded: usize,
    physical: &SchemaRef,
    population: F,
    control: &mut C,
    mut work: Option<&mut MorWork>,
) -> Result<(), Error> {
    let mut json_limits = outer_limits();
    if let Some(work) = work.as_ref() {
        json_limits.max_work_steps = work.remaining();
    }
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
    if let Some(work) = work.as_mut() {
        work.take(index.stats.work_steps)?;
    }
    let mut limits = cow_schema::Limits::default();
    if let Some(work) = work.as_ref() {
        limits.work_steps = work.remaining();
    }
    let quote = cow_schema::storage_quote(text, &limits)
        .map_err(|_| refused("hudiQueryBudgetExceeded", "latest-schema-storage"))?;
    let semantic_permit = control
        .reserve(quote.peak_requested_bytes as u64)
        .map_err(Error::Read)?;
    let logical =
        cow_schema::inspect(text, &limits, || control.checkpoint()).map_err(declaration_failure)?;
    let populated = population()?;
    let result = if let Some(work) = work.as_mut() {
        work.take(logical.stats().work_steps)?;
        compare_root(
            &logical,
            physical,
            populated,
            false,
            control,
            &mut work.used,
        )
    } else {
        compare(&logical, physical, populated, control)
    };
    drop(logical);
    drop(semantic_permit);
    drop(index);
    drop(index_permit);
    result
}

/// Latest user schema is an actual captured outer JSON token located by the
/// completed MOR projection. No Properties/create.schema or empty-schema path.
pub(super) fn admit_mor_latest(
    scope: &ReadAllocation<ReadState>,
    token: &super::mor_plan::SchemaToken,
    physical: &SchemaRef,
    work: &mut MorWork,
) -> Result<(), Error> {
    let bytes = scope
        .get()
        .session
        .source
        .metadata_bytes(token.member)
        .map_err(|_| malformed("mor-latest-source"))?;
    let encoded = bytes
        .get(token.range.clone())
        .ok_or_else(|| malformed("mor-latest-span"))?;
    let mut control = Control::planning(scope).map_err(Error::Read)?;
    admit_outer(
        encoded,
        token.decoded_len,
        physical,
        || Ok(true),
        &mut control,
        Some(work),
    )
}
/// Genuine full stored writer/TABLE header, including the fixed five meta
/// fields. Borrowed-inner parser and the same walker compare all real fields.
pub(super) fn admit_mor_writer(
    scope: &ReadAllocation<ReadState>,
    header: &[u8],
    physical: &SchemaRef,
    work: &mut MorWork,
) -> Result<(), Error> {
    let mut control = Control::planning(scope).map_err(Error::Read)?;
    let limits = cow_schema::Limits {
        work_steps: work.remaining(),
        ..Default::default()
    };
    let quote = cow_schema::inner_storage_quote(header.len(), &limits)
        .map_err(|_| refused("hudiQueryBudgetExceeded", "writer-schema-storage"))?;
    let _original = control
        .reserve(quote.peak_requested_bytes as u64)
        .map_err(Error::Read)?;
    let logical = cow_schema::inspect_inner(
        header,
        cow_schema::InnerSchemaForm::FullStoredMetadata,
        &limits,
        || control.checkpoint(),
    )
    .map_err(declaration_failure)?;
    work.take(logical.stats().work_steps)?;
    compare_root(&logical, physical, true, true, &mut control, &mut work.used)
}

#[cfg(test)]
#[path = "logical_schema_tests.rs"]
mod tests;
