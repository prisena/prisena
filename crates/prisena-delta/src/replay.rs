use crate::budget::{DeltaLimit, Meter, limit};
use crate::json::{self, invalid};
use crate::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) fn inspect<I: DeltaInput>(
    input: &mut I,
    budget: &DeltaOpenBudget,
    requested: Option<u64>,
) -> Result<DeltaInspection, DeltaError<I::Error>> {
    budget.validate()?;
    input.checkpoint().map_err(DeltaError::Input)?;
    let mut meter = Meter::new(budget);
    let entries = input
        .list_log(DeltaListingLimits {
            max_entries: budget.max_log_entries,
            max_name_bytes: budget.max_name_bytes,
        })
        .map_err(DeltaError::Input)?;
    limit(
        DeltaLimit::LogEntries,
        entries.len(),
        budget.max_log_entries,
    )?;
    // Immediate-name, commit and checkpoint indexes can each have a
    // low-occupancy BTree node. With String=24B and u64=8B their combined
    // 11-slot nodes plus source Vec slots fit below 2048 bytes per entry;
    // owned name buffers are charged separately below. Do not depend on
    // later JSON allowances: a listing can fail before any JSON is parsed.
    meter.retain(
        (entries.len() as u64)
            .checked_mul(2048)
            .ok_or(DeltaError::Allocation)?,
    )?;
    let mut names = BTreeSet::new();
    let mut commits = BTreeMap::new();
    let mut checkpoints = BTreeSet::new();
    let mut last_size = None;
    for entry in entries {
        input.checkpoint().map_err(DeltaError::Input)?;
        crate::path::listing_name(&entry.name, budget)?;
        meter.retain(entry.name.len() as u64)?;
        if !names.insert(entry.name.clone()) {
            return Err(invalid("log listing", "duplicate entry name"));
        }
        if entry.name == "_last_checkpoint" {
            if entry.kind != DeltaLogEntryKind::File {
                return Err(invalid("last checkpoint", "not a regular file"));
            }
            last_size = Some(entry.bytes);
            continue;
        }
        if let Some((version, kind)) = log_name(&entry.name)? {
            if entry.kind != DeltaLogEntryKind::File {
                return Err(invalid(
                    "log listing",
                    "Version member is not a regular file",
                ));
            }
            match kind {
                LogKind::Commit => {
                    commits.insert(version, (entry.name, entry.bytes));
                }
                LogKind::Checkpoint => {
                    checkpoints.insert(version);
                }
            }
        }
    }
    let last_checkpoint = if let Some(size) = last_size {
        let bytes = capture(
            input,
            "_delta_log/_last_checkpoint",
            size,
            budget.max_action_bytes,
            &mut meter,
        )?;
        let value = json::parse(&bytes, "last checkpoint JSON", input, &mut meter)?;
        let object = value
            .as_object()
            .ok_or_else(|| invalid("last checkpoint", "expected object"))?;
        let version = object
            .get("version")
            .and_then(Value::as_u64)
            .filter(|v| *v <= i64::MAX as u64)
            .ok_or_else(|| invalid("last checkpoint", "invalid version"))?;
        if let Some(parts) = object.get("parts").filter(|v| !v.is_null()) {
            let n = parts
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("last checkpoint", "invalid part count"))?;
            if n > budget.max_log_entries as u64 {
                return Err(DeltaError::Limit {
                    axis: DeltaLimit::LogEntries,
                    limit: budget.max_log_entries as u64,
                    attempted: n,
                });
            }
        }
        if let Some(v2) = object.get("v2Checkpoint").filter(|v| !v.is_null()) {
            let path = v2
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("last checkpoint", "v2 checkpoint path missing"))?;
            crate::path::relative::<I::Error>(path, budget)?;
        }
        checkpoints.insert(version);
        Some(DeltaCheckpointHint {
            version,
            bytes,
            value: DeltaJsonValue::admitted(value),
        })
    } else {
        None
    };
    let latest = commits
        .last_key_value()
        .map(|(v, _)| *v)
        .into_iter()
        .chain(checkpoints.last().copied())
        .max()
        .ok_or(DeltaError::NoVersion)?;
    let selected = requested.unwrap_or(latest);
    if selected > latest {
        return Err(DeltaError::VersionNotFound { version: selected });
    }
    let mut expected = 0u64;
    let gap = |missing| {
        if checkpoints.range(..=selected).next().is_some() {
            DeltaError::CheckpointRequired { selected, missing }
        } else {
            DeltaError::MissingHistory { selected, missing }
        }
    };
    for version in commits.keys().copied().take_while(|v| *v <= selected) {
        if version != expected {
            return Err(gap(expected));
        }
        expected = expected.checked_add(1).ok_or(DeltaError::Allocation)?;
    }
    if expected <= selected {
        return Err(gap(expected));
    }
    let count = usize::try_from(expected).map_err(|_| DeltaError::Allocation)?;
    limit(DeltaLimit::Commits, count, budget.max_commits)?;
    meter.retain(
        (count as u64)
            .checked_mul(512)
            .ok_or(DeltaError::Allocation)?,
    )?;
    let mut active = BTreeMap::<DeltaFileIdentity, DeltaFile>::new();
    let mut references = BTreeMap::<String, Vec<DeltaReference>>::new();
    let mut history = Vec::new();
    let mut captured_logs = Vec::new();
    let mut metadata = None;
    let mut protocol = None;
    let mut has_dv = false;
    let mut has_cdf = false;
    for version in 0..=selected {
        input.checkpoint().map_err(DeltaError::Input)?;
        let (name, size) = commits.get(&version).ok_or_else(|| gap(version))?;
        let relative_path = format!("_delta_log/{name}");
        let bytes = capture(
            input,
            &relative_path,
            *size,
            budget.max_commit_bytes,
            &mut meter,
        )?;
        let mut commit = DeltaCommit {
            version,
            counts: DeltaActionCounts::default(),
            commit_info: None,
            timestamp: None,
            operation: None,
            metadata_change: None,
            protocol_change: None,
        };
        let start = meter.actions;
        let mut identities = BTreeSet::new();
        for line in bytes.split(|byte| *byte == b'\n') {
            input.checkpoint().map_err(DeltaError::Input)?;
            limit(DeltaLimit::ActionBytes, line.len(), budget.max_action_bytes)?;
            let line = trim_json(line);
            if line.is_empty() {
                continue;
            }
            meter.action()?;
            let value = json::parse(line, "action JSON", input, &mut meter)?;
            let action = json::object(value, "action")?;
            if action.len() != 1 {
                return Err(invalid("action", "exactly one action kind is required"));
            }
            let (kind, value) = action
                .into_iter()
                .next()
                .ok_or_else(|| invalid("action", "empty action"))?;
            match kind.as_str() {
                "add" => {
                    let file = parse_add(value, version, input, &mut meter)?;
                    if identities.contains(&file.identity) {
                        return Err(invalid("commit", "multiple file actions have one identity"));
                    }
                    meter.retain(identity_allowance(&file.identity))?;
                    identities.insert(file.identity.clone());
                    add_reference(
                        &file.identity.path,
                        &file.relative_path,
                        DeltaReferenceKind::Data,
                        &mut references,
                        &mut meter,
                    )?;
                    has_dv |= file.deletion_vector.is_some();
                    if !active.contains_key(&file.identity) {
                        limit(
                            DeltaLimit::References,
                            active.len() + 1,
                            budget.max_references,
                        )?;
                    }
                    active.insert(file.identity.clone(), file);
                    commit.counts.add += 1;
                }
                "remove" => {
                    let mut object = json::object(value, "remove")?;
                    let raw = json::string(&mut object, "path", "remove")?;
                    let path = crate::path::relative(&raw, budget)?;
                    let dv = parse_dv(object.remove("deletionVector"), budget)?;
                    let identity = DeltaFileIdentity {
                        path: raw,
                        deletion_vector: dv.as_ref().map(|v| v.identity.clone()),
                    };
                    if identities.contains(&identity) {
                        return Err(invalid("commit", "multiple file actions have one identity"));
                    }
                    meter.retain(identity_allowance(&identity))?;
                    identities.insert(identity.clone());
                    add_reference(
                        &identity.path,
                        &path,
                        DeltaReferenceKind::Data,
                        &mut references,
                        &mut meter,
                    )?;
                    has_dv |= dv.is_some();
                    active.remove(&identity);
                    commit.counts.remove += 1;
                }
                "metaData" => {
                    if commit.counts.metadata != 0 {
                        return Err(invalid("commit", "multiple metadata actions"));
                    }
                    let next = parse_metadata(value, input, &mut meter)?;
                    if metadata
                        .as_ref()
                        .is_some_and(|previous: &DeltaMetadata| previous.id != next.id)
                    {
                        return Err(invalid(
                            "metadata",
                            "table ID changed within the selected history",
                        ));
                    }
                    meter.retain(
                        (next.id.len()
                            + next.schema.raw.len()
                            + next
                                .partition_columns
                                .iter()
                                .map(String::len)
                                .sum::<usize>()
                            + 256) as u64,
                    )?;
                    commit.metadata_change = Some(DeltaMetadataChange {
                        id: next.id.clone(),
                        schema_string: next.schema.raw.clone(),
                        partition_columns: next.partition_columns.clone(),
                    });
                    metadata = Some(next);
                    commit.counts.metadata = 1;
                }
                "protocol" => {
                    if commit.counts.protocol != 0 {
                        return Err(invalid("commit", "multiple protocol actions"));
                    }
                    let next = parse_protocol(value)?;
                    meter.retain(
                        (256 + next
                            .reader_features
                            .iter()
                            .chain(next.writer_features.iter())
                            .map(String::len)
                            .sum::<usize>()) as u64,
                    )?;
                    commit.protocol_change = Some(next.clone());
                    protocol = Some(next);
                    commit.counts.protocol = 1;
                }
                "commitInfo" => {
                    if commit.counts.commit_info != 0 {
                        return Err(invalid("commit", "multiple commitInfo actions"));
                    }
                    let object = value
                        .as_object()
                        .ok_or_else(|| invalid("commitInfo", "expected object"))?;
                    commit.timestamp = match object.get("timestamp") {
                        None | Some(Value::Null) => None,
                        Some(value) => Some(
                            value
                                .as_i64()
                                .ok_or_else(|| invalid("commitInfo", "invalid timestamp"))?,
                        ),
                    };
                    commit.operation = match object.get("operation") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(s)) => {
                            meter.retain(s.len() as u64)?;
                            Some(s.clone())
                        }
                        _ => return Err(invalid("commitInfo", "invalid operation")),
                    };
                    commit.commit_info = Some(DeltaJsonValue::admitted(value));
                    commit.counts.commit_info = 1;
                }
                "txn" => {
                    let mut o = json::object(value, "txn")?;
                    json::string::<I::Error>(&mut o, "appId", "txn")?;
                    json::unsigned::<I::Error>(&mut o, "version", "txn")?;
                    commit.counts.txn += 1;
                }
                "domainMetadata" => {
                    let mut o = json::object(value, "domain metadata")?;
                    json::string::<I::Error>(&mut o, "domain", "domain metadata")?;
                    json::string::<I::Error>(&mut o, "configuration", "domain metadata")?;
                    json::boolean::<I::Error>(&mut o, "removed", "domain metadata")?;
                    commit.counts.domain_metadata += 1;
                }
                "cdc" => {
                    let mut o = json::object(value, "CDC")?;
                    let raw = json::string(&mut o, "path", "CDC")?;
                    let path = crate::path::relative(&raw, budget)?;
                    json::unsigned::<I::Error>(&mut o, "size", "CDC")?;
                    json::string_map::<I::Error>(o.remove("partitionValues"), "CDC partitions")?;
                    add_reference(
                        &raw,
                        &path,
                        DeltaReferenceKind::ChangeData,
                        &mut references,
                        &mut meter,
                    )?;
                    has_cdf = true;
                    commit.counts.cdc += 1;
                }
                _ => return Err(DeltaError::UnsupportedAction { name: kind }),
            }
        }
        if start == meter.actions {
            return Err(invalid("commit", "contains no actions"));
        }
        history
            .try_reserve_exact(1)
            .map_err(|_| DeltaError::Allocation)?;
        captured_logs
            .try_reserve_exact(1)
            .map_err(|_| DeltaError::Allocation)?;
        history.push(commit);
        captured_logs.push(DeltaCapturedLog {
            version,
            relative_path,
            bytes,
            action_count: meter.actions - start,
        });
    }
    let metadata = metadata.ok_or_else(|| invalid("history", "no metadata action"))?;
    let protocol = protocol.ok_or_else(|| invalid("history", "no protocol action"))?;
    // Partition names belong to the current logical schema. Mapped physical
    // partition map keys are retained verbatim; no row conversion is inferred.
    let root_fields: BTreeSet<_> = metadata
        .schema
        .nodes
        .iter()
        .filter(|n| n.parent == Some(0))
        .map(|n| n.name.as_str())
        .collect();
    if metadata
        .partition_columns
        .iter()
        .any(|name| !root_fields.contains(name.as_str()))
    {
        return Err(invalid(
            "metadata",
            "partition column is absent from schema",
        ));
    }
    let row_strings = protocol
        .reader_features
        .iter()
        .map(String::len)
        .sum::<usize>()
        + metadata.format_provider.len()
        + metadata
            .configuration
            .get("delta.columnMapping.mode")
            .and_then(Option::as_ref)
            .map_or(0, String::len);
    meter.retain(
        (row_strings as u64)
            .checked_mul(2)
            .and_then(|n| n.checked_add((protocol.reader_features.len() as u64 + 8) * 256))
            .ok_or(DeltaError::Allocation)?,
    )?;
    let mut rows_unadmitted = vec![DeltaRowUnadmitted::MetadataOnly];
    if protocol.min_reader_version > 1 {
        rows_unadmitted.push(DeltaRowUnadmitted::ReaderVersion(
            protocol.min_reader_version,
        ));
    }
    for feature in &protocol.reader_features {
        rows_unadmitted.push(DeltaRowUnadmitted::ReaderFeature(feature.clone()));
    }
    if let Some(Some(mapping)) = metadata.configuration.get("delta.columnMapping.mode")
        && mapping != "none"
    {
        rows_unadmitted.push(DeltaRowUnadmitted::ColumnMapping(mapping.clone()));
    }
    if metadata.format_provider != "parquet" {
        rows_unadmitted.push(DeltaRowUnadmitted::NonParquet(
            metadata.format_provider.clone(),
        ));
    }
    if has_dv {
        rows_unadmitted.push(DeltaRowUnadmitted::DeletionVectors);
    }
    if has_cdf {
        rows_unadmitted.push(DeltaRowUnadmitted::ChangeData);
    }
    // Every final Vec grows only after its count and a conservative allowance
    // have already passed. Active-key order is deterministic evidence order.
    meter.retain(
        ((active.len() + meter.references + rows_unadmitted.len() + checkpoints.len()) as u64)
            .checked_mul(256)
            .ok_or(DeltaError::Allocation)?,
    )?;
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(DeltaInspection {
        version: selected,
        latest_observed_version: latest,
        requested_version: requested,
        recipe: DeltaJsonRecipe {
            first_version: 0,
            last_version: selected,
        },
        protocol,
        metadata,
        history,
        active_files: active.into_values().collect(),
        referenced_files: references.into_values().flatten().collect(),
        captured_logs,
        last_checkpoint,
        checkpoint_versions: checkpoints.into_iter().collect(),
        coverage: DeltaCoverage::CompleteJsonActionReplay,
        rows_unadmitted,
        retained_bytes_upper_bound: meter.retained,
        peak_working_bytes_upper_bound: meter.peak_working,
        metadata_source_bytes: meter.source,
        action_count: meter.actions,
    })
}

fn trim_json(mut bytes: &[u8]) -> &[u8] {
    while bytes
        .first()
        .is_some_and(|v| matches!(v, b' ' | b'\t' | b'\r'))
    {
        bytes = &bytes[1..];
    }
    while bytes
        .last()
        .is_some_and(|v| matches!(v, b' ' | b'\t' | b'\r'))
    {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}
fn capture<I: DeltaInput>(
    input: &mut I,
    path: &str,
    size: u64,
    max: usize,
    meter: &mut Meter<'_>,
) -> Result<Arc<[u8]>, DeltaError<I::Error>> {
    let size = usize::try_from(size).map_err(|_| DeltaError::Allocation)?;
    limit(DeltaLimit::CommitBytes, size, max)?;
    meter.source(size)?;
    input.checkpoint().map_err(DeltaError::Input)?;
    let bytes = input.capture(path, max).map_err(DeltaError::Input)?;
    if bytes.len() != size {
        return Err(DeltaError::SourceChanged);
    }
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(bytes)
}
#[derive(Clone, Copy)]
enum LogKind {
    Commit,
    Checkpoint,
}
fn log_name<E>(name: &str) -> Result<Option<(u64, LogKind)>, DeltaError<E>> {
    let Some(prefix) = name.get(..20) else {
        return Ok(None);
    };
    if !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    let suffix = &name[20..];
    let kind = if suffix == ".json" {
        LogKind::Commit
    } else if suffix == ".checkpoint.parquet" {
        LogKind::Checkpoint
    } else if let Some(parts) = suffix.strip_prefix(".checkpoint.") {
        let multipart = parts
            .strip_suffix(".parquet")
            .and_then(|s| s.split_once('.'))
            .is_some_and(|(a, b)| {
                a.len() == 10
                    && b.len() == 10
                    && a.bytes().chain(b.bytes()).all(|b| b.is_ascii_digit())
                    && a.parse::<u64>().is_ok_and(|n| n > 0)
                    && b.parse::<u64>().is_ok_and(|n| n > 0)
            });
        let uuid = parts
            .strip_suffix(".json")
            .or_else(|| parts.strip_suffix(".parquet"))
            .is_some_and(|s| {
                s.len() == 36
                    && s.bytes().enumerate().all(|(i, b)| {
                        if [8, 13, 18, 23].contains(&i) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    })
            });
        if !multipart && !uuid {
            return Err(invalid("checkpoint name", "unadmitted checkpoint filename"));
        }
        LogKind::Checkpoint
    } else {
        return Ok(None);
    };
    let version = prefix
        .parse::<u64>()
        .ok()
        .filter(|v| *v <= i64::MAX as u64)
        .ok_or_else(|| invalid("Version", "outside supported integer range"))?;
    Ok(Some((version, kind)))
}
fn add_reference<E>(
    raw: &str,
    path: &str,
    kind: DeltaReferenceKind,
    refs: &mut BTreeMap<String, Vec<DeltaReference>>,
    meter: &mut Meter<'_>,
) -> Result<(), DeltaError<E>> {
    if let Some(group) = refs.get(path) {
        if group.iter().any(|r| r.raw_path != raw) {
            return Err(DeltaError::AmbiguousPath);
        }
        if group.iter().any(|r| r.kind == kind) {
            return Ok(());
        }
    }
    let count = meter
        .references
        .checked_add(1)
        .ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::References, count, meter.budget.max_references)?;
    meter.retain(
        (std::mem::size_of::<DeltaReference>() + raw.len() + path.len() * 2 + 256) as u64,
    )?;
    let group = refs.entry(path.into()).or_default();
    group
        .try_reserve_exact(1)
        .map_err(|_| DeltaError::Allocation)?;
    group.push(DeltaReference {
        raw_path: raw.into(),
        relative_path: path.into(),
        kind,
    });
    meter.references = count;
    Ok(())
}
fn identity_allowance(identity: &DeltaFileIdentity) -> u64 {
    (512 + identity.path.len() * 2
        + identity
            .deletion_vector
            .as_ref()
            .map_or(0, |d| d.path_or_inline.len() * 2)) as u64
}
fn parse_protocol<E>(value: Value) -> Result<DeltaProtocol, DeltaError<E>> {
    let mut o = json::object(value, "protocol")?;
    let reader = json::unsigned(&mut o, "minReaderVersion", "protocol")?;
    let writer = json::unsigned(&mut o, "minWriterVersion", "protocol")?;
    if reader == 0 || writer == 0 {
        return Err(invalid("protocol", "versions must be positive"));
    }
    let reader =
        u32::try_from(reader).map_err(|_| invalid("protocol", "reader version too large"))?;
    let writer =
        u32::try_from(writer).map_err(|_| invalid("protocol", "writer version too large"))?;
    let readers = json::strings(o.remove("readerFeatures"), "reader features")?;
    let writers = json::strings(o.remove("writerFeatures"), "writer features")?;
    for features in [&readers, &writers] {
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
        reader_features: readers,
        writer_features: writers,
    })
}
fn parse_metadata<I: DeltaInput>(
    value: Value,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaMetadata, DeltaError<I::Error>> {
    let mut o = json::object(value, "metadata")?;
    let id = json::string(&mut o, "id", "metadata")?;
    if id.is_empty() {
        return Err(invalid("metadata", "empty table ID"));
    }
    let name = json::optional_string(&mut o, "name", "metadata")?;
    let description = json::optional_string(&mut o, "description", "metadata")?;
    let mut format = json::object(
        o.remove("format")
            .ok_or_else(|| invalid("metadata", "format missing"))?,
        "format",
    )?;
    let format_provider = json::string(&mut format, "provider", "format")?;
    let format_options = match format.remove("options") {
        None => BTreeMap::new(),
        Some(v) => json::object(v, "format options")?
            .into_iter()
            .map(|(key, value)| (key, DeltaJsonValue::admitted(value)))
            .collect(),
    };
    let raw = json::string(&mut o, "schemaString", "metadata")?;
    let schema = crate::schema::parse(raw, input, meter)?;
    let partition_columns = json::strings(o.remove("partitionColumns"), "partition columns")?;
    let mut seen = BTreeSet::new();
    if partition_columns.iter().any(|s| !seen.insert(s)) {
        return Err(invalid("metadata", "duplicate partition column"));
    }
    let configuration = json::string_map(o.remove("configuration"), "configuration")?;
    let created_time = json::optional_signed(&mut o, "createdTime", "metadata")?;
    Ok(DeltaMetadata {
        id,
        name,
        description,
        format_provider,
        format_options,
        schema,
        partition_columns,
        configuration,
        created_time,
    })
}
fn parse_dv<E>(
    value: Option<Value>,
    budget: &DeltaOpenBudget,
) -> Result<Option<DeltaDeletionVector>, DeltaError<E>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let mut o = json::object(value, "deletion vector")?;
    let storage = json::string(&mut o, "storageType", "deletion vector")?;
    let path_or_inline = json::string(&mut o, "pathOrInlineDv", "deletion vector")?;
    let offset = json::optional_unsigned(&mut o, "offset", "deletion vector")?;
    let size_in_bytes = json::unsigned(&mut o, "sizeInBytes", "deletion vector")?;
    let cardinality = json::unsigned(&mut o, "cardinality", "deletion vector")?;
    if size_in_bytes == 0 || offset.is_some_and(|o| o.checked_add(size_in_bytes).is_none()) {
        return Err(invalid("deletion vector", "invalid size/offset"));
    }
    let storage = match storage.as_str() {
        "u" => {
            crate::path::dv_uuid_spelling(&path_or_inline, budget)?;
            DeltaDvStorage::UuidRelative
        }
        "i" => {
            if offset.is_some() {
                return Err(invalid("deletion vector", "inline offset is forbidden"));
            }
            crate::path::dv_inline_spelling(&path_or_inline)?;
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
            path_or_inline,
            offset,
        },
        size_in_bytes,
        cardinality,
    }))
}
fn parse_add<I: DeltaInput>(
    value: Value,
    version: u64,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaFile, DeltaError<I::Error>> {
    let mut o = json::object(value, "add")?;
    let raw = json::string(&mut o, "path", "add")?;
    let relative_path = crate::path::relative(&raw, meter.budget)?;
    let size = json::unsigned(&mut o, "size", "add")?;
    let modification_time = json::optional_signed(&mut o, "modificationTime", "add")?;
    let data_change = json::boolean(&mut o, "dataChange", "add")?;
    let partition_values = json::string_map(o.remove("partitionValues"), "partition values")?;
    let deletion_vector = parse_dv(o.remove("deletionVector"), meter.budget)?;
    let stats_raw = json::optional_string(&mut o, "stats", "add statistics")?;
    let stats = if let Some(raw) = &stats_raw {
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
    let declared_records = match stats.as_ref().and_then(|v| v.get("numRecords")) {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .ok_or_else(|| invalid("statistics", "invalid numRecords"))?,
        ),
    };
    meter.retain(
        (deletion_vector
            .as_ref()
            .map_or(0, |v| v.identity.path_or_inline.len())
            + 128) as u64,
    )?;
    let identity = DeltaFileIdentity {
        path: raw,
        deletion_vector: deletion_vector.as_ref().map(|v| v.identity.clone()),
    };
    Ok(DeltaFile {
        identity,
        relative_path,
        added_version: version,
        size,
        modification_time,
        data_change,
        partition_values,
        deletion_vector,
        stats_raw,
        stats,
        declared_records,
    })
}
