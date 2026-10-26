//! Actual checked Parquet rows to shared typed Delta actions. No synthetic JSON.
use std::collections::BTreeMap;
use std::mem::size_of;

use arrow_array::{
    Array, BooleanArray, Int32Array, Int64Array, ListArray, MapArray, RecordBatch, StringArray,
    StructArray,
};
use arrow_schema::DataType;
use prisena_parquet_admission::physical::{
    PhysicalControl, PhysicalError, PhysicalLimits, PhysicalReadStats, prepare,
};
use prisena_parquet_admission::{FooterError, FooterSyntax};

use crate::actions::{
    self, AddFields, DeltaAction, DvFields, MetadataFields, ProtocolFields, RemoveFields,
};
use crate::budget::{DeltaLimit, Meter, WorkingPermit, limit};
use crate::json::invalid;
use crate::*;

pub(crate) struct SidecarFields {
    pub raw_path: String,
    pub size: u64,
    pub modification_time: Option<i64>,
    pub tags: BTreeMap<String, Option<String>>,
}
pub(crate) enum CheckpointRecord {
    State(Box<DeltaAction>),
    Metadata(DeltaCheckpointMetadata),
    Sidecar(SidecarFields),
}
pub(crate) struct MemberRead {
    pub physical: PhysicalReadStats,
    pub unprojected_fields: Vec<String>,
}
struct Control<'job, 'ledger, I> {
    input: &'job mut I,
    meter: &'job mut Meter<'ledger>,
}
impl<'job, 'ledger, I: DeltaInput> PhysicalControl for Control<'job, 'ledger, I> {
    type Error = DeltaError<I::Error>;
    type Permit = WorkingPermit<'ledger>;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.input.checkpoint().map_err(DeltaError::Input)
    }
    fn reserve(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        self.meter.working(bytes)
    }
}
fn unsupported<E>(reason: &'static str) -> DeltaError<E> {
    DeltaError::CheckpointPhysical {
        kind: DeltaPhysicalFailure::Unsupported,
        reason,
    }
}
fn physical_error<E>(error: PhysicalError<DeltaError<E>>) -> DeltaError<E> {
    match error {
        PhysicalError::Interrupted(error)
        | PhysicalError::Footer(FooterError::Interrupted(error)) => error,
        PhysicalError::Allocation => DeltaError::Allocation,
        PhysicalError::Invalid(reason) => DeltaError::CheckpointPhysical {
            kind: DeltaPhysicalFailure::Invalid,
            reason,
        },
        PhysicalError::Unsupported(reason) => unsupported(reason),
        PhysicalError::Limit(reason) => DeltaError::CheckpointPhysical {
            kind: DeltaPhysicalFailure::Limit,
            reason,
        },
        PhysicalError::Footer(FooterError::InvalidPolicy { axis }) => {
            DeltaError::CheckpointFooter(FooterError::InvalidPolicy { axis })
        }
        PhysicalError::Footer(FooterError::Limit { axis, offset }) => {
            DeltaError::CheckpointFooter(FooterError::Limit { axis, offset })
        }
        PhysicalError::Footer(FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        }) => unsupported("footer-field"),
        PhysicalError::Footer(FooterError::Syntax { kind, offset }) => {
            DeltaError::CheckpointFooter(FooterError::Syntax { kind, offset })
        }
    }
}
fn add_size<E>(a: u64, b: u64) -> Result<u64, DeltaError<E>> {
    a.checked_add(b).ok_or(DeltaError::Allocation)
}
fn step<I: DeltaInput>(
    input: &mut I,
    meter: &mut Meter<'_>,
    bytes: usize,
) -> Result<(), DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    meter.work = meter
        .work
        .checked_add(bytes)
        .ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::JsonWork, meter.work, meter.budget.max_json_work)
}
fn owned<E>(s: &str) -> Result<String, DeltaError<E>> {
    let mut out = String::new();
    out.try_reserve_exact(s.len())
        .map_err(|_| DeltaError::Allocation)?;
    out.push_str(s);
    Ok(out)
}
fn scalar_string<E>(array: &dyn Array, row: usize) -> Result<&str, DeltaError<E>> {
    array
        .as_any()
        .downcast_ref::<StringArray>()
        .map(|a| a.value(row))
        .ok_or_else(|| invalid("checkpoint field", "expected UTF-8 string"))
}
fn integer<E>(array: &dyn Array, row: usize) -> Result<i64, DeltaError<E>> {
    array
        .as_any()
        .downcast_ref::<Int64Array>()
        .map(|a| a.value(row))
        .ok_or_else(|| invalid("checkpoint field", "expected signed INT64"))
}
#[derive(Clone, Copy)]
struct Row<'a> {
    array: &'a StructArray,
    at: usize,
}
impl<'a> Row<'a> {
    fn field<E>(&self, name: &'static str) -> Result<Option<&'a dyn Array>, DeltaError<E>> {
        let Some(array) = self.array.column_by_name(name) else {
            return Ok(None);
        };
        if self.at >= array.len() {
            return Err(invalid("checkpoint field", "row outside array"));
        }
        Ok((!array.is_null(self.at)).then_some(array.as_ref()))
    }
    fn required<E>(&self, name: &'static str) -> Result<&'a dyn Array, DeltaError<E>> {
        self.field(name)?
            .ok_or_else(|| invalid(name, "required value is absent"))
    }
    fn text<E>(&self, name: &'static str) -> Result<String, DeltaError<E>> {
        owned(scalar_string(self.required(name)?, self.at)?)
    }
    fn limited_text<E>(
        &self,
        name: &'static str,
        max: usize,
        axis: DeltaLimit,
    ) -> Result<String, DeltaError<E>> {
        let value = scalar_string(self.required(name)?, self.at)?;
        limit(axis, value.len(), max)?;
        owned(value)
    }
    fn optional_limited_text<E>(
        &self,
        name: &'static str,
        max: usize,
        axis: DeltaLimit,
    ) -> Result<Option<String>, DeltaError<E>> {
        self.field::<E>(name)?
            .map(|_| self.limited_text(name, max, axis))
            .transpose()
    }
    fn optional_text<E>(&self, name: &'static str) -> Result<Option<String>, DeltaError<E>> {
        self.field(name)?
            .map(|a| owned(scalar_string(a, self.at)?))
            .transpose()
    }
    fn signed<E>(&self, name: &'static str) -> Result<i64, DeltaError<E>> {
        integer(self.required(name)?, self.at)
    }
    fn unsigned<E>(&self, name: &'static str) -> Result<u64, DeltaError<E>> {
        u64::try_from(self.signed(name)?)
            .map_err(|_| invalid("checkpoint field", "negative unsigned value"))
    }
    fn unsigned32<E>(&self, name: &'static str) -> Result<u64, DeltaError<E>> {
        let value = self
            .required(name)?
            .as_any()
            .downcast_ref::<Int32Array>()
            .ok_or_else(|| invalid("checkpoint field", "expected signed INT32"))?
            .value(self.at);
        u64::try_from(value).map_err(|_| invalid("checkpoint field", "negative unsigned value"))
    }
    fn optional_unsigned32<E>(&self, name: &'static str) -> Result<Option<u64>, DeltaError<E>> {
        self.field::<E>(name)?
            .map(|_| self.unsigned32(name))
            .transpose()
    }
    fn optional_signed<E>(&self, name: &'static str) -> Result<Option<i64>, DeltaError<E>> {
        self.field(name)?.map(|a| integer(a, self.at)).transpose()
    }
    fn optional_unsigned<E>(&self, name: &'static str) -> Result<Option<u64>, DeltaError<E>> {
        self.optional_signed(name)?
            .map(|v| {
                u64::try_from(v).map_err(|_| invalid("checkpoint field", "negative unsigned value"))
            })
            .transpose()
    }
    fn boolean<E>(&self, name: &'static str) -> Result<bool, DeltaError<E>> {
        self.required(name)?
            .as_any()
            .downcast_ref::<BooleanArray>()
            .map(|a| a.value(self.at))
            .ok_or_else(|| invalid("checkpoint field", "expected boolean"))
    }
    fn optional_boolean<E>(&self, name: &'static str) -> Result<Option<bool>, DeltaError<E>> {
        self.field(name)?
            .map(|a| {
                a.as_any()
                    .downcast_ref::<BooleanArray>()
                    .map(|a| a.value(self.at))
                    .ok_or_else(|| invalid("checkpoint field", "expected boolean"))
            })
            .transpose()
    }
    fn structure<E>(&self, name: &'static str) -> Result<Option<Row<'a>>, DeltaError<E>> {
        self.field(name)?
            .map(|a| {
                a.as_any()
                    .downcast_ref::<StructArray>()
                    .map(|array| Row { array, at: self.at })
                    .ok_or_else(|| invalid("checkpoint field", "expected Struct"))
            })
            .transpose()
    }
    fn optional_strings<E>(
        &self,
        name: &'static str,
    ) -> Result<Option<Vec<String>>, DeltaError<E>> {
        self.field::<E>(name)?
            .map(|_| self.strings(name))
            .transpose()
    }
    fn required_strings<E>(&self, name: &'static str) -> Result<Vec<String>, DeltaError<E>> {
        self.required::<E>(name)?;
        self.strings(name)
    }
    fn required_map<E>(
        &self,
        name: &'static str,
    ) -> Result<BTreeMap<String, Option<String>>, DeltaError<E>> {
        self.required::<E>(name)?;
        self.map(name)
    }
    fn required_map_with<E, T>(
        &self,
        name: &'static str,
        value: impl FnMut(Option<String>) -> Result<T, DeltaError<E>>,
    ) -> Result<BTreeMap<String, T>, DeltaError<E>> {
        self.required::<E>(name)?;
        self.map_with(name, value)
    }
    fn strings<E>(&self, name: &'static str) -> Result<Vec<String>, DeltaError<E>> {
        let Some(array) = self.field(name)? else {
            return Ok(Vec::new());
        };
        let list = array
            .as_any()
            .downcast_ref::<ListArray>()
            .ok_or_else(|| invalid("checkpoint field", "expected string List"))?;
        let (start, end) = range(list.value_offsets(), self.at)?;
        let values = list
            .values()
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| invalid("checkpoint field", "expected string List values"))?;
        // Null entries pay no owned String slots in the borrowed pass. Reject
        // every null before reserving even an invalid list's destination Vec.
        if (start..end).any(|i| values.is_null(i)) {
            return Err(invalid("checkpoint field", "null string List item"));
        }
        #[cfg(test)]
        LIST_COPY_RESERVATIONS.with(|n| n.set(n.get() + 1));
        let mut out = Vec::new();
        out.try_reserve_exact(end - start)
            .map_err(|_| DeltaError::Allocation)?;
        for i in start..end {
            out.push(owned(values.value(i))?);
        }
        Ok(out)
    }
    fn optional_map<E>(
        &self,
        name: &'static str,
    ) -> Result<Option<BTreeMap<String, Option<String>>>, DeltaError<E>> {
        // Borrow the ORIGINAL typed cell before any semantic copy. Missing and
        // NULL are None; a valid zero-entry Map is Some(empty), not erased.
        self.field::<E>(name)?.map(|_| self.map(name)).transpose()
    }
    fn map<E>(
        &self,
        name: &'static str,
    ) -> Result<BTreeMap<String, Option<String>>, DeltaError<E>> {
        self.map_with(name, Ok)
    }
    fn map_with<E, T>(
        &self,
        name: &'static str,
        mut value: impl FnMut(Option<String>) -> Result<T, DeltaError<E>>,
    ) -> Result<BTreeMap<String, T>, DeltaError<E>> {
        let Some(array) = self.field(name)? else {
            return Ok(BTreeMap::new());
        };
        let map = array
            .as_any()
            .downcast_ref::<MapArray>()
            .ok_or_else(|| invalid("checkpoint field", "expected string Map"))?;
        let (start, end) = range(map.value_offsets(), self.at)?;
        let keys = map
            .keys()
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| invalid("checkpoint field", "expected string Map keys"))?;
        let values = map
            .values()
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| invalid("checkpoint field", "expected string Map values"))?;
        let mut out = BTreeMap::new();
        for i in start..end {
            if keys.is_null(i) {
                return Err(invalid("checkpoint Map", "null key"));
            }
            let key = keys.value(i);
            if out.contains_key(key) {
                return Err(invalid("checkpoint Map", "duplicate key"));
            }
            out.insert(
                owned(key)?,
                value(if values.is_null(i) {
                    None
                } else {
                    Some(owned(values.value(i))?)
                })?,
            );
        }
        Ok(out)
    }
}
fn range<E>(offsets: &[i32], row: usize) -> Result<(usize, usize), DeltaError<E>> {
    let start = offsets
        .get(row)
        .copied()
        .and_then(|n| usize::try_from(n).ok());
    let end = offsets
        .get(row + 1)
        .copied()
        .and_then(|n| usize::try_from(n).ok());
    match (start, end) {
        (Some(start), Some(end)) if start <= end => Ok((start, end)),
        _ => Err(invalid("checkpoint collection", "invalid offsets")),
    }
}

// Charge all owned field copies before constructing the first String/Vec/map.
// No synthetic serde tree exists on this path. Each scalar/collection gets a
// conservative node allowance plus four bytes per UTF-8 byte; shared semantic
// validators separately charge their own indices, normalized paths and JSON.
fn copy_allowance<I: DeltaInput>(
    array: &dyn Array,
    row: usize,
    depth: usize,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<u64, DeltaError<I::Error>> {
    step(input, meter, 1)?;
    if row >= array.len() || depth > 32 {
        return Err(invalid("checkpoint cell", "invalid extent or depth"));
    }
    if array.is_null(row) {
        return Ok(0);
    }
    let mut bytes = 2048u64;
    match array.data_type() {
        DataType::Utf8 => {
            let text = scalar_string(array, row)?;
            limit(
                DeltaLimit::ActionBytes,
                text.len(),
                meter.budget.max_action_bytes,
            )?;
            step(input, meter, text.len())?;
            bytes = add_size(
                bytes,
                (text.len() as u64)
                    .checked_mul(4)
                    .ok_or(DeltaError::Allocation)?,
            )?;
        }
        DataType::Boolean | DataType::Int32 | DataType::Int64 => {}
        DataType::Struct(_) => {
            let a = array
                .as_any()
                .downcast_ref::<StructArray>()
                .ok_or_else(|| invalid("checkpoint cell", "Struct representation"))?;
            for column in a.columns() {
                bytes = add_size(
                    bytes,
                    copy_allowance(column.as_ref(), row, depth + 1, input, meter)?,
                )?;
            }
        }
        DataType::List(_) => {
            let a = array
                .as_any()
                .downcast_ref::<ListArray>()
                .ok_or_else(|| invalid("checkpoint cell", "List representation"))?;
            let (start, end) = range(a.value_offsets(), row)?;
            if end > a.values().len() {
                return Err(invalid("checkpoint cell", "List extent"));
            }
            for at in start..end {
                bytes = add_size(
                    bytes,
                    copy_allowance(a.values().as_ref(), at, depth + 1, input, meter)?,
                )?;
            }
        }
        DataType::Map(_, _) => {
            let a = array
                .as_any()
                .downcast_ref::<MapArray>()
                .ok_or_else(|| invalid("checkpoint cell", "Map representation"))?;
            let (start, end) = range(a.value_offsets(), row)?;
            if end > a.entries().len() {
                return Err(invalid("checkpoint cell", "Map extent"));
            }
            for at in start..end {
                bytes = add_size(
                    bytes,
                    copy_allowance(a.entries(), at, depth + 1, input, meter)?,
                )?;
            }
        }
        _ => return Err(unsupported("action-cell-type")),
    }
    Ok(bytes)
}
fn names(action: &str) -> Option<&'static [&'static str]> {
    match action {
        "add" => Some(&[
            "path",
            "partitionValues",
            "size",
            "modificationTime",
            "dataChange",
            "stats",
            "tags",
            "deletionVector",
            "baseRowId",
            "defaultRowCommitVersion",
            "clusteringProvider",
        ]),
        "remove" => Some(&[
            "path",
            "deletionTimestamp",
            "dataChange",
            "extendedFileMetadata",
            "partitionValues",
            "size",
            "deletionVector",
            "tags",
            "stats",
            "baseRowId",
            "defaultRowCommitVersion",
        ]),
        "metaData" => Some(&[
            "id",
            "name",
            "description",
            "format",
            "schemaString",
            "partitionColumns",
            "configuration",
            "createdTime",
        ]),
        "protocol" => Some(&[
            "minReaderVersion",
            "minWriterVersion",
            "readerFeatures",
            "writerFeatures",
        ]),
        // The standard checkpoint schema includes this known action column
        // with all values null. A present CDC action is forbidden below.
        "cdc" => Some(&["path", "partitionValues", "size", "dataChange", "tags"]),
        "txn" => Some(&["appId", "version", "lastUpdated"]),
        "domainMetadata" => Some(&["domain", "configuration", "removed"]),
        "sidecar" => Some(&["path", "sizeInBytes", "modificationTime", "tags"]),
        "checkpointMetadata" => Some(&["version", "tags"]),
        _ => None,
    }
}
fn validate_layout<E>(kind: &str, array: &StructArray) -> Result<(), DeltaError<E>> {
    let fields = names(kind).ok_or_else(|| unsupported("action-kind"))?;
    for field in array.fields() {
        if !fields.contains(&field.name().as_str()) {
            return Err(unsupported("action-field"));
        }
        if let DataType::Struct(children) = field.data_type() {
            let nested: &[&str] = match field.name().as_str() {
                "deletionVector" => &[
                    "storageType",
                    "pathOrInlineDv",
                    "offset",
                    "sizeInBytes",
                    "cardinality",
                    "maxRowIndex",
                ],
                "format" => &["provider", "options"],
                _ => return Err(unsupported("action-struct")),
            };
            if children
                .iter()
                .any(|f| !nested.contains(&f.name().as_str()))
            {
                return Err(unsupported("action-struct-field"));
            }
        }
    }
    Ok(())
}
fn dv<E>(row: Row<'_>) -> Result<Option<DvFields>, DeltaError<E>> {
    row.structure("deletionVector")?
        .map(|r| {
            Ok(DvFields {
                storage_type: r.text("storageType")?,
                path_or_inline: r.text("pathOrInlineDv")?,
                offset: r.optional_unsigned32("offset")?,
                size_in_bytes: r.unsigned32("sizeInBytes")?,
                cardinality: r.unsigned("cardinality")?,
                max_row_index: r.optional_unsigned("maxRowIndex")?,
            })
        })
        .transpose()
}
fn action<I: DeltaInput>(
    kind: &str,
    row: Row<'_>,
    origin: DeltaActionOrigin,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<CheckpointRecord, DeltaError<I::Error>> {
    let state = match kind {
        "protocol" => DeltaAction::Protocol(actions::protocol(
            ProtocolFields {
                reader: row.unsigned32("minReaderVersion")?,
                writer: row.unsigned32("minWriterVersion")?,
                reader_features: row.optional_strings("readerFeatures")?,
                writer_features: row.optional_strings("writerFeatures")?,
            },
            meter,
        )?),
        "metaData" => {
            let format = row
                .structure("format")?
                .ok_or_else(|| invalid("checkpoint metadata", "format missing"))?;
            let options = format.required_map_with("options", |value| {
                value
                    .map(DeltaJsonValue::string)
                    .ok_or_else(|| invalid("checkpoint format", "null option value"))
            })?;
            DeltaAction::Metadata(actions::metadata(
                MetadataFields {
                    id: row.text("id")?,
                    name: row.optional_text("name")?,
                    description: row.optional_text("description")?,
                    format_provider: format.text("provider")?,
                    format_options: options,
                    schema_string: row.limited_text(
                        "schemaString",
                        meter.budget.max_schema_bytes,
                        DeltaLimit::SchemaBytes,
                    )?,
                    partition_columns: row.required_strings("partitionColumns")?,
                    configuration: row.required_map_with("configuration", |value| {
                        value
                            .map(Some)
                            .ok_or_else(|| invalid("checkpoint configuration", "null map value"))
                    })?,
                    created_time: row.optional_signed("createdTime")?,
                },
                input,
                meter,
            )?)
        }
        "add" => DeltaAction::Add(actions::add(
            AddFields {
                path: row.text("path")?,
                size: row.unsigned("size")?,
                modification_time: Some(row.signed("modificationTime")?),
                data_change: row.boolean("dataChange")?,
                partition_values: row.required_map("partitionValues")?,
                dv: dv(row)?,
                stats_raw: row.optional_limited_text(
                    "stats",
                    meter.budget.max_stats_bytes,
                    DeltaLimit::StatsBytes,
                )?,
                tags: row.optional_map("tags")?,
                base_row_id: row.optional_unsigned("baseRowId")?,
                default_row_commit_version: row.optional_unsigned("defaultRowCommitVersion")?,
                clustering_provider: row.optional_text("clusteringProvider")?,
            },
            origin,
            input,
            meter,
        )?),
        "remove" => DeltaAction::Remove(actions::remove(
            RemoveFields {
                path: row.text("path")?,
                dv: dv(row)?,
                deletion_timestamp: row.optional_signed("deletionTimestamp")?,
                data_change: Some(row.boolean("dataChange")?),
                extended_file_metadata: row.optional_boolean("extendedFileMetadata")?,
                size: row.optional_unsigned("size")?,
                stats_raw: row.optional_limited_text(
                    "stats",
                    meter.budget.max_stats_bytes,
                    DeltaLimit::StatsBytes,
                )?,
                partition_values: row.map("partitionValues")?,
                tags: row.map("tags")?,
                base_row_id: row.optional_unsigned("baseRowId")?,
                default_row_commit_version: row.optional_unsigned("defaultRowCommitVersion")?,
            },
            origin,
            input,
            meter,
        )?),
        "txn" => DeltaAction::Txn(DeltaTransaction {
            app_id: row.text("appId")?,
            version: row.signed("version")?,
            last_updated: row.optional_signed("lastUpdated")?,
            origin,
        }),
        "domainMetadata" => DeltaAction::Domain(DeltaDomainMetadata {
            domain: row.text("domain")?,
            configuration: row.text("configuration")?,
            removed: row.boolean("removed")?,
            origin,
        }),
        "checkpointMetadata" => {
            return Ok(CheckpointRecord::Metadata(DeltaCheckpointMetadata {
                version: row.unsigned("version")?,
                tags: row.map("tags")?,
            }));
        }
        "sidecar" => {
            return Ok(CheckpointRecord::Sidecar(SidecarFields {
                raw_path: row.text("path")?,
                size: row.unsigned("sizeInBytes")?,
                modification_time: Some(row.signed("modificationTime")?),
                tags: row.map("tags")?,
            }));
        }
        "cdc" => {
            return Err(invalid(
                "checkpoint",
                "change-data action in checkpoint state",
            ));
        }
        _ => return Err(unsupported("action-kind")),
    };
    Ok(CheckpointRecord::State(Box::new(state)))
}
pub(crate) fn visit<I: DeltaInput>(
    bytes: &[u8],
    version: u64,
    member: usize,
    input: &mut I,
    meter: &mut Meter<'_>,
    mut visitor: impl FnMut(
        CheckpointRecord,
        &mut I,
        &mut Meter<'_>,
    ) -> Result<(), DeltaError<I::Error>>,
) -> Result<MemberRead, DeltaError<I::Error>> {
    let file_limit = meter.budget.max_checkpoint_bytes;
    let mut control = Control { input, meter };
    let limits = PhysicalLimits {
        max_file_bytes: file_limit,
        ..PhysicalLimits::default()
    };
    let prepared = prepare(bytes, limits, &mut control).map_err(physical_error)?;
    let mut leaves = [0usize; 512];
    let mut selected = 0;
    let mut ignored_count = 0usize;
    let mut ignored_bytes = 0usize;
    for (index, column) in prepared.schema().columns().iter().enumerate() {
        let path = column.path().parts();
        step(
            control.input,
            control.meter,
            path.iter().map(String::len).sum::<usize>() + 1,
        )?;
        let first = path
            .first()
            .ok_or_else(|| invalid("checkpoint schema", "empty leaf path"))?;
        if names(first).is_none() {
            return Err(unsupported("action-kind"));
        }
        let ignored = matches!(first.as_str(), "add" | "remove")
            && path
                .get(1)
                .is_some_and(|s| matches!(s.as_str(), "stats_parsed" | "partitionValues_parsed"));
        if ignored {
            ignored_count += 1;
            ignored_bytes = ignored_bytes
                .checked_add(path.iter().map(String::len).sum::<usize>())
                .and_then(|n| n.checked_add(path.len()))
                .ok_or(DeltaError::Allocation)?;
        } else {
            let slot = leaves
                .get_mut(selected)
                .ok_or_else(|| unsupported("projection-leaf-count"))?;
            *slot = index;
            selected += 1;
        }
    }
    control.meter.retain(
        (ignored_bytes as u64)
            .checked_mul(4)
            .and_then(|n| n.checked_add((ignored_count as u64).checked_mul(2048)?))
            .ok_or(DeltaError::Allocation)?,
    )?;
    let mut unprojected_fields = Vec::new();
    unprojected_fields
        .try_reserve_exact(ignored_count)
        .map_err(|_| DeltaError::Allocation)?;
    for column in prepared.schema().columns() {
        let path = column.path().parts();
        step(
            control.input,
            control.meter,
            path.iter().map(String::len).sum::<usize>() + 1,
        )?;
        if matches!(path[0].as_str(), "add" | "remove")
            && path
                .get(1)
                .is_some_and(|s| matches!(s.as_str(), "stats_parsed" | "partitionValues_parsed"))
        {
            let length = path.iter().map(String::len).sum::<usize>() + path.len() - 1;
            let mut name = String::new();
            name.try_reserve_exact(length)
                .map_err(|_| DeltaError::Allocation)?;
            for (i, part) in path.iter().enumerate() {
                if i != 0 {
                    name.push('.')
                }
                name.push_str(part);
            }
            unprojected_fields.push(name);
        }
    }
    if selected == 0 {
        return Err(unsupported("empty-action-projection"));
    }
    let mut absolute_row = 0u64;
    let physical = prepared
        .visit_batches(
            &leaves[..selected],
            256,
            &mut control,
            |batch: &RecordBatch, current| {
                let batch_schema = batch.schema();
                for (field, column) in batch_schema.fields().iter().zip(batch.columns()) {
                    step(current.input, current.meter, field.name().len() + 1)?;
                    let array = column
                        .as_any()
                        .downcast_ref::<StructArray>()
                        .ok_or_else(|| {
                            invalid("checkpoint action", "top-level action must be Struct")
                        })?;
                    validate_layout::<I::Error>(field.name(), array)?;
                }
                for row in 0..batch.num_rows() {
                    current.checkpoint()?;
                    let mut present = None;
                    for (field, column) in batch_schema.fields().iter().zip(batch.columns()) {
                        if !column.is_null(row) {
                            if present.is_some() {
                                return Err(invalid("checkpoint row", "multiple non-null actions"));
                            }
                            present = Some((field.name().as_str(), column.as_ref()));
                        }
                    }
                    let (kind, column) =
                        present.ok_or_else(|| invalid("checkpoint row", "no non-null action"))?;
                    current.meter.action()?;
                    let allowance = copy_allowance(column, row, 0, current.input, current.meter)?;
                    // Covers the owned fields and the enclosing action before any copy.
                    current.meter.retain(add_size(
                        allowance,
                        (size_of::<CheckpointRecord>() + size_of::<DeltaAction>()) as u64 + 320,
                    )?)?;
                    let array = column
                        .as_any()
                        .downcast_ref::<StructArray>()
                        .ok_or_else(|| invalid("checkpoint action", "Struct representation"))?;
                    let origin = DeltaActionOrigin::Checkpoint {
                        version,
                        member,
                        row: absolute_row,
                    };
                    let record = action(
                        kind,
                        Row { array, at: row },
                        origin,
                        current.input,
                        current.meter,
                    )?;
                    visitor(record, current.input, current.meter)?;
                    absolute_row = absolute_row.checked_add(1).ok_or(DeltaError::Allocation)?;
                }
                Ok(())
            },
        )
        .map_err(physical_error)?;
    drop(prepared);
    Ok(MemberRead {
        physical,
        unprojected_fields,
    })
}

#[cfg(test)]
thread_local! {
    static LIST_COPY_RESERVATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
#[path = "checkpoint_rows_tests.rs"]
mod tests;

// BTree entry policy used by the borrowed-row allowance, checked in both
// isolated and preserve_order feature graphs. Value::String has no hidden map.
const _: () = assert!(
    size_of::<String>() <= 24
        && 11 * (size_of::<String>() + size_of::<Option<String>>()) + 12 * size_of::<usize>() + 128
            <= 2048
        && 11 * (size_of::<String>() + size_of::<DeltaJsonValue>()) + 12 * size_of::<usize>() + 128
            <= 2048
);
