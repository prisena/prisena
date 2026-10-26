use crate::budget::{DeltaLimit, Meter, WorkingLedger, limit};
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
    let ledger = WorkingLedger::new(budget);
    let mut meter = Meter::new(budget, &ledger);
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
    let mut reducer = crate::reconcile::Reducer::new();
    let mut history = Vec::new();
    // New inline fields are paid through the actual typed requested history
    // extent, independently of the existing 512-byte capture/index allowance.
    meter.retain(
        count
            .checked_mul(std::mem::size_of::<DeltaCommit>())
            .and_then(|n| u64::try_from(n).ok())
            .ok_or(DeltaError::Allocation)?,
    )?;
    history
        .try_reserve_exact(count)
        .map_err(|_| DeltaError::Allocation)?;
    let mut captured_logs = Vec::new();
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
        let start = meter.actions;
        let commit = apply_json_bytes(&bytes, version, input, &mut meter, &mut reducer)?;
        let log = DeltaCapturedLog {
            version,
            relative_path,
            bytes,
            action_count: meter.actions - start,
        };
        captured_logs
            .try_reserve_exact(1)
            .map_err(|_| DeltaError::Allocation)?;
        history.push(commit);
        captured_logs.push(log);
    }
    meter.retain(
        (checkpoints.len() as u64)
            .checked_mul(std::mem::size_of::<u64>() as u64)
            .ok_or(DeltaError::Allocation)?,
    )?;
    reducer.finish(
        input,
        &mut meter,
        crate::reconcile::InspectionParts {
            version: selected,
            latest,
            requested,
            recipe: DeltaReplayRecipe {
                base: None,
                tail: Some(DeltaJsonRecipe {
                    first_version: 0,
                    last_version: selected,
                }),
            },
            history,
            captured_logs,
            last_checkpoint,
            checkpoint_versions: checkpoints.into_iter().collect(),
            coverage: DeltaCoverage::CompleteJsonActionReplay,
        },
    )
}

/// Shared ordered JSON-tail replay; caller captures/charges this exact member once.
pub(crate) fn apply_json_bytes<I: DeltaInput>(
    bytes: &[u8],
    version: u64,
    input: &mut I,
    meter: &mut Meter<'_>,
    reducer: &mut crate::reconcile::Reducer,
) -> Result<DeltaCommit, DeltaError<I::Error>> {
    let mut commit = DeltaCommit {
        version,
        counts: DeltaActionCounts::default(),
        commit_info: None,
        timestamp: None,
        operation: None,
        metadata_change: None,
        protocol_change: None,
        actions: Vec::new(),
        change_data: Vec::new(),
        cdf_configuration_change: None,
        cdf_enabled: DeltaCdfEnablement::Unknown,
    };
    let start = meter.actions;
    let mut offset = 0usize;
    for (index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
        input.checkpoint().map_err(DeltaError::Input)?;
        limit(
            DeltaLimit::ActionBytes,
            line.len(),
            meter.budget.max_action_bytes,
        )?;
        let raw_offset = offset;
        let raw_len = line.len();
        let end = offset.checked_add(raw_len).ok_or(DeltaError::Allocation)?;
        offset = end
            .checked_add(usize::from(end < bytes.len()))
            .ok_or(DeltaError::Allocation)?;
        let line = trim_json(line);
        if line.is_empty() {
            continue;
        }
        meter.action()?;
        let value = json::parse(line, "action JSON", input, meter)?;
        let action = json::object(value, "action")?;
        if action.len() != 1 {
            return Err(invalid("action", "exactly one action kind is required"));
        }
        let (kind, value) = action
            .into_iter()
            .next()
            .ok_or_else(|| invalid("action", "empty action"))?;
        let action = crate::actions::from_json(
            &kind,
            value,
            DeltaActionOrigin::Json {
                version,
                line: index + 1,
            },
            input,
            meter,
        )?;
        let kind = match &action {
            crate::actions::DeltaAction::Add(_) => DeltaActionKind::Add,
            crate::actions::DeltaAction::Remove(_) => DeltaActionKind::Remove,
            crate::actions::DeltaAction::Metadata(_) => DeltaActionKind::Metadata,
            crate::actions::DeltaAction::Protocol(_) => DeltaActionKind::Protocol,
            crate::actions::DeltaAction::CommitInfo { .. } => DeltaActionKind::CommitInfo,
            crate::actions::DeltaAction::Txn(_) => DeltaActionKind::Transaction,
            crate::actions::DeltaAction::Domain(_) => DeltaActionKind::DomainMetadata,
            crate::actions::DeltaAction::Cdc(_) => DeltaActionKind::ChangeData,
        };
        let (data_change, deletion_vector) = match &action {
            crate::actions::DeltaAction::Add(file) => {
                (Some(file.data_change), Some(file.deletion_vector.is_some()))
            }
            crate::actions::DeltaAction::Remove(file) => {
                (file.data_change, Some(file.deletion_vector.is_some()))
            }
            _ => (None, None),
        };
        crate::action_history::reserve_next(&mut commit.actions, meter)?;
        reducer.apply_json(action, &mut commit, meter)?;
        commit.actions.push(DeltaActionOccurrence {
            kind,
            data_change,
            deletion_vector,
            line: index + 1,
            offset: raw_offset,
            len: raw_len,
        });
    }
    if start == meter.actions {
        return Err(invalid("commit", "contains no actions"));
    }
    reducer.finish_json_commit(input, meter)?;
    commit.cdf_enabled = reducer.cdf_enabled();
    Ok(commit)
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
