//! Shared semantic constructors. JSON moves admitted fields; checkpoint readers
//! precharge borrowed rows before copying them into these same owned fields.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::budget::{DeltaLimit, Meter, limit};
use crate::json::{self, invalid};
use crate::*;

pub(crate) struct ProtocolFields {
    pub reader: u64,
    pub writer: u64,
    pub reader_features: Option<Vec<String>>,
    pub writer_features: Option<Vec<String>>,
}
pub(crate) struct MetadataFields {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub format_provider: String,
    pub format_options: BTreeMap<String, DeltaJsonValue>,
    pub schema_string: String,
    pub partition_columns: Vec<String>,
    pub configuration: BTreeMap<String, Option<String>>,
    pub created_time: Option<i64>,
}
pub(crate) struct DvFields {
    pub storage_type: String,
    pub path_or_inline: String,
    pub offset: Option<u64>,
    pub size_in_bytes: u64,
    pub cardinality: u64,
    pub max_row_index: Option<u64>,
}
pub(crate) struct AddFields {
    pub path: String,
    pub size: u64,
    pub modification_time: Option<i64>,
    pub data_change: bool,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub dv: Option<DvFields>,
    pub stats_raw: Option<String>,
    pub tags: Option<BTreeMap<String, Option<String>>>,
    pub base_row_id: Option<u64>,
    pub default_row_commit_version: Option<u64>,
    pub clustering_provider: Option<String>,
}
pub(crate) struct RemoveFields {
    pub path: String,
    pub dv: Option<DvFields>,
    pub deletion_timestamp: Option<i64>,
    pub data_change: Option<bool>,
    pub extended_file_metadata: Option<bool>,
    pub size: Option<u64>,
    pub stats_raw: Option<String>,
    pub partition_values: BTreeMap<String, Option<String>>,
    pub tags: BTreeMap<String, Option<String>>,
    pub base_row_id: Option<u64>,
    pub default_row_commit_version: Option<u64>,
}
pub(crate) enum DeltaAction {
    Add(DeltaFile),
    Remove(DeltaTombstone),
    Metadata(DeltaMetadata),
    Protocol(DeltaProtocol),
    CommitInfo {
        value: DeltaJsonValue,
        timestamp: Option<i64>,
        operation: Option<String>,
    },
    Txn(DeltaTransaction),
    Domain(DeltaDomainMetadata),
    Cdc(DeltaChangeData),
}

pub(crate) fn protocol<E>(
    f: ProtocolFields,
    meter: &mut Meter<'_>,
) -> Result<DeltaProtocol, DeltaError<E>> {
    if f.reader == 0 || f.writer == 0 {
        return Err(invalid("protocol", "versions must be positive"));
    }
    let reader =
        u32::try_from(f.reader).map_err(|_| invalid("protocol", "reader version too large"))?;
    let writer =
        u32::try_from(f.writer).map_err(|_| invalid("protocol", "writer version too large"))?;
    let reader_features = feature_list(
        f.reader_features,
        reader >= 3,
        "reader feature-list presence",
    )?;
    let writer_features = feature_list(
        f.writer_features,
        writer >= 7,
        "writer feature-list presence",
    )?;
    // This borrowed uniqueness index is charged before its BTree nodes exist.
    for features in [&reader_features, &writer_features] {
        meter.retain(
            (features.len() as u64)
                .checked_mul(256)
                .ok_or(DeltaError::Allocation)?,
        )?;
        let mut seen = BTreeSet::new();
        for name in features {
            if name.is_empty() || !seen.insert(name) {
                return Err(invalid("protocol", "empty or duplicate feature"));
            }
        }
    }
    Ok(DeltaProtocol {
        min_reader_version: reader,
        min_writer_version: writer,
        reader_features,
        writer_features,
    })
}
fn feature_list<E>(
    value: Option<Vec<String>>,
    required: bool,
    reason: &'static str,
) -> Result<Vec<String>, DeltaError<E>> {
    match (value, required) {
        (Some(value), true) => Ok(value),
        (None, false) => Ok(Vec::new()),
        _ => Err(invalid("protocol", reason)),
    }
}
pub(crate) fn metadata<I: DeltaInput>(
    f: MetadataFields,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaMetadata, DeltaError<I::Error>> {
    if f.id.is_empty() {
        return Err(invalid("metadata", "empty table ID"));
    }
    if f.configuration.values().any(Option::is_none) {
        return Err(invalid("metadata", "null configuration value"));
    }
    if f.format_options.values().any(|v| !v.is_string()) {
        return Err(invalid("format options", "non-string option value"));
    }
    meter.retain(
        (f.partition_columns.len() as u64)
            .checked_mul(256)
            .ok_or(DeltaError::Allocation)?,
    )?;
    let mut seen = BTreeSet::new();
    if f.partition_columns.iter().any(|name| !seen.insert(name)) {
        return Err(invalid("metadata", "duplicate partition column"));
    }
    let schema = crate::schema::parse(f.schema_string, input, meter)?;
    Ok(DeltaMetadata {
        id: f.id,
        name: f.name,
        description: f.description,
        format_provider: f.format_provider,
        format_options: f.format_options,
        schema,
        partition_columns: f.partition_columns,
        configuration: f.configuration,
        created_time: f.created_time,
    })
}
pub(crate) fn dv<E>(
    f: Option<DvFields>,
    budget: &DeltaOpenBudget,
) -> Result<Option<DeltaDeletionVector>, DeltaError<E>> {
    let Some(f) = f else { return Ok(None) };
    if f.size_in_bytes == 0
        || f.offset
            .is_some_and(|o| o.checked_add(f.size_in_bytes).is_none())
    {
        return Err(invalid("deletion vector", "invalid size/offset"));
    }
    let storage = match f.storage_type.as_str() {
        "u" => {
            crate::path::dv_uuid_spelling(&f.path_or_inline, budget)?;
            DeltaDvStorage::UuidRelative
        }
        "i" => {
            if f.offset.is_some() {
                return Err(invalid("deletion vector", "inline offset is forbidden"));
            }
            crate::path::dv_inline_spelling(&f.path_or_inline)?;
            DeltaDvStorage::Inline
        }
        "p" => {
            return Err(DeltaError::OutsideScope {
                subject: "absolute deletion vector",
            });
        }
        _ => return Err(invalid("deletion vector", "unknown storage type")),
    };
    Ok(Some(DeltaDeletionVector {
        identity: DeltaDvIdentity {
            storage,
            path_or_inline: f.path_or_inline,
            offset: f.offset,
        },
        size_in_bytes: f.size_in_bytes,
        cardinality: f.cardinality,
        max_row_index: f.max_row_index,
    }))
}
fn path<I: DeltaInput>(raw: &str, meter: &mut Meter<'_>) -> Result<String, DeltaError<I::Error>> {
    // Normalization owns a second path buffer before any replay insertion.
    meter.retain(
        (raw.len() as u64)
            .checked_mul(2)
            .and_then(|n| n.checked_add(256))
            .ok_or(DeltaError::Allocation)?,
    )?;
    crate::path::relative(raw, meter.budget)
}
pub(crate) fn add<I: DeltaInput>(
    f: AddFields,
    origin: DeltaActionOrigin,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaFile, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    if f.modification_time.is_none() {
        return Err(invalid("add", "modificationTime is required"));
    }
    let relative_path = path::<I>(&f.path, meter)?;
    let deletion_vector = dv(f.dv, meter.budget)?;
    let (stats, declared_records) = statistics(f.stats_raw.as_deref(), input, meter)?;
    meter.retain(
        (deletion_vector
            .as_ref()
            .map_or(0, |v| v.identity.path_or_inline.len())
            + 128) as u64,
    )?;
    let identity = DeltaFileIdentity {
        path: f.path,
        deletion_vector: deletion_vector.as_ref().map(|v| v.identity.clone()),
    };
    Ok(DeltaFile {
        identity,
        relative_path,
        added_version: origin.added_version(),
        origin,
        size: f.size,
        modification_time: f.modification_time,
        data_change: f.data_change,
        partition_values: f.partition_values,
        deletion_vector,
        stats_raw: f.stats_raw,
        stats,
        declared_records,
        tags: f.tags,
        base_row_id: f.base_row_id,
        default_row_commit_version: f.default_row_commit_version,
        clustering_provider: f.clustering_provider,
    })
}
type ParsedStatistics = (Option<DeltaJsonValue>, Option<u64>);

fn statistics<I: DeltaInput>(
    raw: Option<&str>,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<ParsedStatistics, DeltaError<I::Error>> {
    let stats = if let Some(raw) = raw {
        limit(
            DeltaLimit::StatsBytes,
            raw.len(),
            meter.budget.max_stats_bytes,
        )?;
        let value = json::parse(raw.as_bytes(), "statistics JSON", input, meter)?;
        if !value.is_object() {
            return Err(invalid("statistics", "expected object"));
        }
        Some(DeltaJsonValue::admitted(value))
    } else {
        None
    };
    let records = match stats.as_ref().and_then(|v| v.get("numRecords")) {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .ok_or_else(|| invalid("statistics", "invalid numRecords"))?,
        ),
    };
    Ok((stats, records))
}
pub(crate) fn remove<I: DeltaInput>(
    f: RemoveFields,
    origin: DeltaActionOrigin,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaTombstone, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    if f.data_change.is_none() {
        return Err(invalid("remove", "dataChange is required"));
    }
    let relative_path = path::<I>(&f.path, meter)?;
    let deletion_vector = dv(f.dv, meter.budget)?;
    let (stats, declared_records) = statistics(f.stats_raw.as_deref(), input, meter)?;
    meter.retain(
        (deletion_vector
            .as_ref()
            .map_or(0, |v| v.identity.path_or_inline.len())
            + 128) as u64,
    )?;
    Ok(DeltaTombstone {
        identity: DeltaFileIdentity {
            path: f.path,
            deletion_vector: deletion_vector.as_ref().map(|v| v.identity.clone()),
        },
        relative_path,
        deletion_vector,
        deletion_timestamp: f.deletion_timestamp,
        data_change: f.data_change,
        extended_file_metadata: f.extended_file_metadata,
        size: f.size,
        stats_raw: f.stats_raw,
        stats,
        declared_records,
        partition_values: f.partition_values,
        tags: f.tags,
        base_row_id: f.base_row_id,
        default_row_commit_version: f.default_row_commit_version,
        origin,
    })
}
fn signed<E>(
    o: &mut serde_json::Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<i64, DeltaError<E>> {
    o.remove(key)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| invalid(subject, "missing or invalid signed integer"))
}
fn optional_strings<E>(
    value: Option<Value>,
    subject: &'static str,
) -> Result<Option<Vec<String>>, DeltaError<E>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => json::strings(Some(value), subject).map(Some),
    }
}
fn required<E>(value: Option<Value>, subject: &'static str) -> Result<Value, DeltaError<E>> {
    value
        .filter(|v| !v.is_null())
        .ok_or_else(|| invalid(subject, "required collection is absent"))
}
fn required_map<E>(
    value: Option<Value>,
    subject: &'static str,
) -> Result<BTreeMap<String, Option<String>>, DeltaError<E>> {
    json::string_map(Some(required(value, subject)?), subject)
}
fn json_dv<E>(value: Option<Value>) -> Result<Option<DvFields>, DeltaError<E>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let mut o = json::object(value, "deletion vector")?;
    Ok(Some(DvFields {
        storage_type: json::string(&mut o, "storageType", "deletion vector")?,
        path_or_inline: json::string(&mut o, "pathOrInlineDv", "deletion vector")?,
        offset: json::optional_unsigned(&mut o, "offset", "deletion vector")?,
        size_in_bytes: json::unsigned(&mut o, "sizeInBytes", "deletion vector")?,
        cardinality: json::unsigned(&mut o, "cardinality", "deletion vector")?,
        max_row_index: json::optional_unsigned(&mut o, "maxRowIndex", "deletion vector")?,
    }))
}
pub(crate) fn from_json<I: DeltaInput>(
    kind: &str,
    value: Value,
    origin: DeltaActionOrigin,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaAction, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    if kind == "commitInfo" {
        let o = value
            .as_object()
            .ok_or_else(|| invalid("commitInfo", "expected object"))?;
        let timestamp = match o.get("timestamp") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_i64()
                    .ok_or_else(|| invalid("commitInfo", "invalid timestamp"))?,
            ),
        };
        let operation = match o.get("operation") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                meter.retain(s.len() as u64)?;
                Some(s.clone())
            }
            _ => return Err(invalid("commitInfo", "invalid operation")),
        };
        return Ok(DeltaAction::CommitInfo {
            value: DeltaJsonValue::admitted(value),
            timestamp,
            operation,
        });
    }
    if !matches!(
        kind,
        "protocol" | "metaData" | "add" | "remove" | "txn" | "domainMetadata" | "cdc"
    ) {
        return Err(DeltaError::UnsupportedAction {
            name: kind.to_owned(),
        });
    }
    let mut o = json::object(value, "action")?;
    match kind {
        "protocol" => Ok(DeltaAction::Protocol(protocol(
            ProtocolFields {
                reader: json::unsigned(&mut o, "minReaderVersion", "protocol")?,
                writer: json::unsigned(&mut o, "minWriterVersion", "protocol")?,
                reader_features: optional_strings(o.remove("readerFeatures"), "reader features")?,
                writer_features: optional_strings(o.remove("writerFeatures"), "writer features")?,
            },
            meter,
        )?)),
        "metaData" => {
            let mut format = json::object(
                o.remove("format")
                    .ok_or_else(|| invalid("metadata", "format missing"))?,
                "format",
            )?;
            let options = json::object(
                required(format.remove("options"), "format options")?,
                "format options",
            )?
            .into_iter()
            .map(|(key, value)| (key, DeltaJsonValue::admitted(value)))
            .collect();
            let f = MetadataFields {
                id: json::string(&mut o, "id", "metadata")?,
                name: json::optional_string(&mut o, "name", "metadata")?,
                description: json::optional_string(&mut o, "description", "metadata")?,
                format_provider: json::string(&mut format, "provider", "format")?,
                format_options: options,
                schema_string: json::string(&mut o, "schemaString", "metadata")?,
                partition_columns: json::strings(
                    Some(required(o.remove("partitionColumns"), "partition columns")?),
                    "partition columns",
                )?,
                configuration: required_map(o.remove("configuration"), "configuration")?,
                created_time: json::optional_signed(&mut o, "createdTime", "metadata")?,
            };
            Ok(DeltaAction::Metadata(metadata(f, input, meter)?))
        }
        "add" => {
            let f = AddFields {
                path: json::string(&mut o, "path", "add")?,
                size: json::unsigned(&mut o, "size", "add")?,
                modification_time: Some(signed(&mut o, "modificationTime", "add")?),
                data_change: json::boolean(&mut o, "dataChange", "add")?,
                partition_values: required_map(o.remove("partitionValues"), "partition values")?,
                dv: json_dv(o.remove("deletionVector"))?,
                stats_raw: json::optional_string(&mut o, "stats", "add statistics")?,
                tags: match o.remove("tags") {
                    None | Some(Value::Null) => None,
                    value => Some(json::string_map(value, "add tags")?),
                },
                base_row_id: json::optional_unsigned(&mut o, "baseRowId", "add")?,
                default_row_commit_version: json::optional_unsigned(
                    &mut o,
                    "defaultRowCommitVersion",
                    "add",
                )?,
                clustering_provider: json::optional_string(&mut o, "clusteringProvider", "add")?,
            };
            Ok(DeltaAction::Add(add(f, origin, input, meter)?))
        }
        "remove" => {
            let f = RemoveFields {
                path: json::string(&mut o, "path", "remove")?,
                dv: json_dv(o.remove("deletionVector"))?,
                deletion_timestamp: json::optional_signed(&mut o, "deletionTimestamp", "remove")?,
                data_change: Some(json::boolean(&mut o, "dataChange", "remove")?),
                extended_file_metadata: match o.remove("extendedFileMetadata") {
                    None | Some(Value::Null) => None,
                    Some(Value::Bool(v)) => Some(v),
                    _ => return Err(invalid("remove", "invalid optional boolean")),
                },
                size: json::optional_unsigned(&mut o, "size", "remove")?,
                stats_raw: json::optional_string(&mut o, "stats", "remove statistics")?,
                partition_values: json::string_map(
                    o.remove("partitionValues"),
                    "remove partitions",
                )?,
                tags: json::string_map(o.remove("tags"), "remove tags")?,
                base_row_id: json::optional_unsigned(&mut o, "baseRowId", "remove")?,
                default_row_commit_version: json::optional_unsigned(
                    &mut o,
                    "defaultRowCommitVersion",
                    "remove",
                )?,
            };
            Ok(DeltaAction::Remove(remove(f, origin, input, meter)?))
        }
        "txn" => Ok(DeltaAction::Txn(DeltaTransaction {
            app_id: json::string(&mut o, "appId", "txn")?,
            version: signed(&mut o, "version", "txn")?,
            last_updated: json::optional_signed(&mut o, "lastUpdated", "txn")?,
            origin,
        })),
        "domainMetadata" => Ok(DeltaAction::Domain(DeltaDomainMetadata {
            domain: json::string(&mut o, "domain", "domain metadata")?,
            configuration: json::string(&mut o, "configuration", "domain metadata")?,
            removed: json::boolean(&mut o, "removed", "domain metadata")?,
            origin,
        })),
        "cdc" => {
            let raw_path = json::string(&mut o, "path", "CDC")?;
            let relative_path = path::<I>(&raw_path, meter)?;
            Ok(DeltaAction::Cdc(DeltaChangeData {
                raw_path,
                relative_path,
                size: json::unsigned(&mut o, "size", "CDC")?,
                partition_values: json::string_map(o.remove("partitionValues"), "CDC partitions")?,
                origin,
            }))
        }
        _ => Err(DeltaError::UnsupportedAction {
            name: kind.to_owned(),
        }),
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
