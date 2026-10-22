//! Exact checkpoint instance selection from one complete bounded observation.
//!
//! This module chooses a recipe; it performs no source I/O and never interprets
//! a classic filename as a checkpoint specification version. The selected
//! members must subsequently be captured and decoded in full.

use crate::budget::{DeltaLimit, Meter, limit, limit64};
use crate::json::invalid;
use crate::{
    DeltaCheckpointEncoding, DeltaCheckpointInstance, DeltaCheckpointMemberRole, DeltaError,
    DeltaInput, DeltaLogEntry, DeltaLogEntryKind,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// An exact metadata-member request produced after bounded recipe validation.
/// It conveys no ambient filesystem capability. Native adapters must retain
/// their own descriptor witness and enforce max_bytes before allocation/read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeltaCheckpointMemberRequest {
    pub relative_path: String,
    pub declared_size: u64,
    pub role: DeltaCheckpointMemberRole,
    pub part: Option<u32>,
    pub encoding: DeltaCheckpointEncoding,
    pub max_bytes: usize,
}

/// Additional source operation used only by explicit checkpoint replay.
/// Existing JSON-only inputs need not implement checkpoint/sidecar authority.
pub trait DeltaCheckpointInput: DeltaInput {
    fn capture_checkpoint_member(
        &mut self,
        request: &DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, Self::Error>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LogMember {
    pub relative_path: String,
    pub declared_size: u64,
}

#[derive(Debug)]
pub(crate) struct LogInventory {
    pub hint: Option<LogMember>,
    commits: BTreeMap<u64, LogMember>,
    checkpoints: BTreeMap<(u64, DeltaCheckpointInstance), Vec<DeltaCheckpointMemberRequest>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlannedCheckpoint {
    pub version: u64,
    pub instance: DeltaCheckpointInstance,
    pub members: Vec<DeltaCheckpointMemberRequest>,
}

#[derive(Debug)]
pub(crate) struct CheckpointPlan {
    pub version: u64,
    pub latest_observed_version: u64,
    pub requested_version: Option<u64>,
    pub base: Option<PlannedCheckpoint>,
    pub tail: Vec<(u64, LogMember)>,
    /// All observed canonical checkpoint Versions, including a Discovery hint.
    pub checkpoint_versions: Vec<u64>,
}

#[derive(Debug)]
pub(crate) struct HintIdentity {
    pub version: u64,
    pub instance: DeltaCheckpointInstance,
    /// Actual V2 root length, only checked if the identity matches selection.
    pub root_size: Option<u64>,
}

enum ParsedName<'a> {
    Commit(u64),
    Checkpoint {
        version: u64,
        kind: ParsedInstance<'a>,
        part: Option<u32>,
        encoding: DeltaCheckpointEncoding,
    },
}

enum ParsedInstance<'a> {
    Classic,
    Multipart { parts: u32 },
    Uuid { filename: &'a str },
}

fn parsed_name<E>(name: &str) -> Result<Option<ParsedName<'_>>, DeltaError<E>> {
    let Some(prefix) = name.get(..20) else {
        return Ok(None);
    };
    if !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(None);
    }
    let suffix = &name[20..];
    if suffix != ".json" && !suffix.starts_with(".checkpoint.") {
        return Ok(None);
    }
    let version = prefix
        .parse::<u64>()
        .ok()
        .filter(|version| *version <= i64::MAX as u64)
        .ok_or_else(|| invalid("Version", "outside supported integer range"))?;
    if suffix == ".json" {
        return Ok(Some(ParsedName::Commit(version)));
    }
    if suffix == ".checkpoint.parquet" {
        return Ok(Some(ParsedName::Checkpoint {
            version,
            kind: ParsedInstance::Classic,
            part: None,
            encoding: DeltaCheckpointEncoding::Parquet,
        }));
    }
    let checkpoint = &suffix[12..]; // literal .checkpoint. prefix
    if let Some(parts) = checkpoint.strip_suffix(".parquet")
        && let Some((part, total)) = parts.split_once('.')
        && part.len() == 10
        && total.len() == 10
        && part
            .bytes()
            .chain(total.bytes())
            .all(|b| b.is_ascii_digit())
    {
        let part = part
            .parse::<u32>()
            .ok()
            .filter(|part| *part > 0)
            .ok_or_else(|| invalid("checkpoint name", "invalid part ordinal"))?;
        let parts = total
            .parse::<u32>()
            .ok()
            .filter(|parts| *parts > 0)
            .ok_or_else(|| invalid("checkpoint name", "invalid part count"))?;
        if part > parts {
            return Err(invalid(
                "checkpoint name",
                "part ordinal exceeds part count",
            ));
        }
        return Ok(Some(ParsedName::Checkpoint {
            version,
            kind: ParsedInstance::Multipart { parts },
            part: Some(part),
            encoding: DeltaCheckpointEncoding::Parquet,
        }));
    }
    let (uuid, encoding) = if let Some(uuid) = checkpoint.strip_suffix(".json") {
        (uuid, DeltaCheckpointEncoding::Json)
    } else if let Some(uuid) = checkpoint.strip_suffix(".parquet") {
        (uuid, DeltaCheckpointEncoding::Parquet)
    } else {
        return Err(invalid("checkpoint name", "unadmitted checkpoint filename"));
    };
    if uuid.len() != 36
        || !uuid.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
    {
        return Err(invalid("checkpoint name", "invalid checkpoint UUID"));
    }
    Ok(Some(ParsedName::Checkpoint {
        version,
        kind: ParsedInstance::Uuid { filename: name },
        part: None,
        encoding,
    }))
}

fn owned_instance(kind: ParsedInstance<'_>) -> DeltaCheckpointInstance {
    match kind {
        ParsedInstance::Classic => DeltaCheckpointInstance::Classic,
        ParsedInstance::Multipart { parts } => DeltaCheckpointInstance::Multipart { parts },
        ParsedInstance::Uuid { filename } => DeltaCheckpointInstance::Uuid {
            filename: filename.to_owned(),
        },
    }
}

pub(crate) fn inventory<I: DeltaInput>(
    entries: Vec<DeltaLogEntry>,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<LogInventory, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    let budget = meter.budget;
    limit(
        DeltaLimit::LogEntries,
        entries.len(),
        budget.max_log_entries,
    )?;
    let name_bytes = entries.iter().try_fold(0u64, |total, entry| {
        total
            .checked_add(entry.name.len() as u64)
            .ok_or(DeltaError::Allocation)
    })?;
    // A source Vec, duplicate-name set, low-occupancy instance/commit nodes,
    // bounded part vectors and the final selected plan can overlap. Charge
    // their combined allowance before allocating any derived collection.
    let allowance = (entries.len() as u64)
        .checked_mul(4096)
        .and_then(|bytes| name_bytes.checked_mul(8).and_then(|n| bytes.checked_add(n)))
        .and_then(|bytes| bytes.checked_add(2048))
        .ok_or(DeltaError::Allocation)?;
    meter.retain(allowance)?;
    let mut names = BTreeSet::new();
    let mut commits = BTreeMap::new();
    let mut checkpoints =
        BTreeMap::<(u64, DeltaCheckpointInstance), Vec<DeltaCheckpointMemberRequest>>::new();
    let mut hint = None;
    for entry in entries {
        input.checkpoint().map_err(DeltaError::Input)?;
        crate::path::listing_name(&entry.name, budget)?;
        if !names.insert(entry.name.clone()) {
            return Err(invalid("log listing", "duplicate entry name"));
        }
        if entry.name == "_last_checkpoint" {
            if entry.kind != DeltaLogEntryKind::File {
                return Err(invalid("last checkpoint", "not a regular file"));
            }
            hint = Some(LogMember {
                relative_path: "_delta_log/_last_checkpoint".into(),
                declared_size: entry.bytes,
            });
            continue;
        }
        let Some(parsed) = parsed_name(&entry.name)? else {
            continue;
        };
        if entry.kind != DeltaLogEntryKind::File {
            return Err(invalid(
                "log listing",
                "Version member is not a regular file",
            ));
        }
        let relative_path = format!("_delta_log/{}", entry.name);
        match parsed {
            ParsedName::Commit(version) => {
                commits.insert(
                    version,
                    LogMember {
                        relative_path,
                        declared_size: entry.bytes,
                    },
                );
            }
            ParsedName::Checkpoint {
                version,
                kind,
                part,
                encoding,
            } => {
                if let ParsedInstance::Multipart { parts } = &kind {
                    limit(
                        DeltaLimit::CheckpointParts,
                        *parts as usize,
                        budget.max_checkpoint_parts,
                    )?;
                }
                let instance = owned_instance(kind);
                let role = if part.is_some() {
                    DeltaCheckpointMemberRole::Part
                } else {
                    DeltaCheckpointMemberRole::Root
                };
                let group = checkpoints.entry((version, instance)).or_default();
                if group.iter().any(|member| member.part == part) {
                    return Err(invalid("checkpoint instance", "duplicate part ordinal"));
                }
                group
                    .try_reserve_exact(1)
                    .map_err(|_| DeltaError::Allocation)?;
                group.push(DeltaCheckpointMemberRequest {
                    relative_path,
                    declared_size: entry.bytes,
                    role,
                    part,
                    encoding,
                    max_bytes: budget.max_checkpoint_bytes,
                });
            }
        }
    }
    for members in checkpoints.values_mut() {
        members.sort_unstable_by_key(|member| member.part);
    }
    Ok(LogInventory {
        hint,
        commits,
        checkpoints,
    })
}

fn optional_unsigned<E>(
    value: Option<&Value>,
    subject: &'static str,
) -> Result<Option<u64>, DeltaError<E>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| invalid(subject, "invalid nonnegative integer")),
    }
}

pub(crate) fn parse_hint_identity<I: DeltaInput>(
    value: &Value,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<HintIdentity, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid("last checkpoint", "expected object"))?;
    let version = object
        .get("version")
        .and_then(Value::as_u64)
        .filter(|version| *version <= i64::MAX as u64)
        .ok_or_else(|| invalid("last checkpoint", "invalid version"))?;
    let parts = optional_unsigned(object.get("parts"), "last checkpoint parts")?;
    if let Some(parts) = parts {
        if parts == 0 {
            return Err(invalid("last checkpoint", "zero part count"));
        }
        limit64(
            DeltaLimit::CheckpointParts,
            parts,
            meter.budget.max_checkpoint_parts as u64,
        )?;
    }
    let (instance, root_size) = match object.get("v2Checkpoint").filter(|v| !v.is_null()) {
        None => (
            match parts {
                Some(parts) => DeltaCheckpointInstance::Multipart {
                    parts: u32::try_from(parts).map_err(|_| DeltaError::Allocation)?,
                },
                None => DeltaCheckpointInstance::Classic,
            },
            None,
        ),
        Some(v2) => {
            let v2 = v2
                .as_object()
                .ok_or_else(|| invalid("last checkpoint", "invalid V2 descriptor"))?;
            let name = v2
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("last checkpoint", "V2 path missing"))?;
            crate::path::listing_name(name, meter.budget)?;
            match parsed_name(name)? {
                Some(ParsedName::Checkpoint {
                    version: path_version,
                    kind: ParsedInstance::Uuid { .. },
                    ..
                }) if path_version == version => {}
                _ => {
                    return Err(invalid(
                        "last checkpoint",
                        "V2 path does not name its Version",
                    ));
                }
            }
            meter.retain(name.len() as u64 + 256)?;
            (
                DeltaCheckpointInstance::Uuid {
                    filename: name.to_owned(),
                },
                optional_unsigned(v2.get("sizeInBytes"), "V2 checkpoint bytes")?,
            )
        }
    };
    // Declared aggregate sizes/counts are retained in the original hint tree.
    // They never substitute for reads or become authoritative replay totals.
    optional_unsigned::<I::Error>(object.get("sizeInBytes"), "checkpoint bytes")?;
    optional_unsigned::<I::Error>(object.get("size"), "checkpoint actions")?;
    Ok(HintIdentity {
        version,
        instance,
        root_size,
    })
}

fn complete(instance: &DeltaCheckpointInstance, members: &[DeltaCheckpointMemberRequest]) -> bool {
    match instance {
        DeltaCheckpointInstance::Multipart { parts } => {
            members.len() == *parts as usize
                && members
                    .iter()
                    .enumerate()
                    .all(|(index, member)| member.part == u32::try_from(index + 1).ok())
        }
        DeltaCheckpointInstance::Classic | DeltaCheckpointInstance::Uuid { .. } => {
            members.len() == 1 && members[0].part.is_none()
        }
    }
}

pub(crate) fn select<I: DeltaInput>(
    inventory: LogInventory,
    hint: Option<&HintIdentity>,
    requested: Option<u64>,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<CheckpointPlan, DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    let LogInventory {
        hint: hint_member,
        mut commits,
        mut checkpoints,
    } = inventory;
    let latest_commit = commits.last_key_value().map(|(version, _)| *version);
    let latest_checkpoint = checkpoints
        .last_key_value()
        .map(|((version, _), _)| *version);
    let actual_head = latest_commit.into_iter().chain(latest_checkpoint).max();
    let latest = latest_commit
        .into_iter()
        .chain(latest_checkpoint)
        .chain(hint.map(|hint| hint.version))
        .max()
        .ok_or(DeltaError::NoVersion)?;
    let version = requested.unwrap_or(latest);
    if version > latest {
        return Err(DeltaError::VersionNotFound { version });
    }
    let mut observed_versions = BTreeSet::new();
    for (checkpoint_version, _) in checkpoints.keys() {
        observed_versions.insert(*checkpoint_version);
    }
    if let Some(hint) = hint {
        observed_versions.insert(hint.version);
    }
    let highest_candidate = checkpoints
        .keys()
        .filter_map(|(candidate, _)| (*candidate <= version).then_some(*candidate))
        .max();
    let chosen = checkpoints
        .iter()
        .filter(|((candidate, instance), members)| {
            *candidate <= version && complete(instance, members)
        })
        .map(|(key, _)| key)
        .next_back()
        .cloned();
    if highest_candidate.is_some_and(|candidate| {
        chosen
            .as_ref()
            .is_none_or(|(chosen, _)| candidate > *chosen)
    }) {
        return Err(invalid(
            "checkpoint instance",
            "highest observed checkpoint is incomplete",
        ));
    }
    let mut base = if let Some(key) = chosen {
        let members = checkpoints
            .remove(&key)
            .ok_or_else(|| invalid("checkpoint instance", "selection disappeared"))?;
        for member in &members {
            input.checkpoint().map_err(DeltaError::Input)?;
            limit64(
                DeltaLimit::CheckpointBytes,
                member.declared_size,
                meter.budget.max_checkpoint_bytes as u64,
            )?;
        }
        Some(PlannedCheckpoint {
            version: key.0,
            instance: key.1,
            members,
        })
    } else {
        None
    };
    // A hint alone may expose a newer head, but may never invent its members.
    // A stale hint for a different identity at an already observed Version
    // contributes no optimization and does not retarget the chosen recipe.
    if let Some(hint) = hint
        && hint.version <= version
    {
        let observed_at_hint = checkpoints
            .keys()
            .any(|(candidate, _)| *candidate == hint.version)
            || base
                .as_ref()
                .is_some_and(|base| base.version == hint.version);
        let raises_head = actual_head.is_none_or(|actual| hint.version > actual);
        if !observed_at_hint && raises_head {
            return Err(invalid(
                "last checkpoint",
                "hint names an unobserved checkpoint head",
            ));
        }
        if let Some(base) = &base
            && hint.version == base.version
            && hint.instance == base.instance
            && let Some(size) = hint.root_size
            && (base.members.len() != 1 || base.members[0].declared_size != size)
        {
            return Err(invalid(
                "last checkpoint",
                "selected V2 root size disagrees with observation",
            ));
        }
    }
    let first = match &base {
        Some(base) => base.version.checked_add(1).ok_or(DeltaError::Allocation)?,
        None => 0,
    };
    let tail_count = if first > version {
        0
    } else {
        usize::try_from(version - first + 1).map_err(|_| DeltaError::Allocation)?
    };
    limit(DeltaLimit::Commits, tail_count, meter.budget.max_commits)?;
    let initial_members = base
        .as_ref()
        .map_or(0, |base| base.members.len())
        .checked_add(tail_count)
        .and_then(|members| members.checked_add(usize::from(hint_member.is_some())))
        .ok_or(DeltaError::Allocation)?;
    check_member_count(initial_members, meter)?;
    let mut tail = Vec::new();
    tail.try_reserve_exact(tail_count)
        .map_err(|_| DeltaError::Allocation)?;
    if tail_count > 0 {
        for commit_version in first..=version {
            input.checkpoint().map_err(DeltaError::Input)?;
            let member =
                commits
                    .remove(&commit_version)
                    .ok_or_else(|| DeltaError::MissingHistory {
                        selected: version,
                        missing: commit_version,
                    })?;
            limit64(
                DeltaLimit::CommitBytes,
                member.declared_size,
                meter.budget.max_commit_bytes as u64,
            )?;
            tail.push((commit_version, member));
        }
    }
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(CheckpointPlan {
        version,
        latest_observed_version: latest,
        requested_version: requested,
        base: base.take(),
        tail,
        checkpoint_versions: observed_versions.into_iter().collect(),
    })
}

/// The combined metadata member count includes hint, JSON tail, checkpoint
/// root/parts and every sidecar. Individual axis ceilings do not multiply.
pub(crate) fn check_member_count<E>(count: usize, meter: &Meter<'_>) -> Result<(), DeltaError<E>> {
    limit(
        DeltaLimit::MetadataMembers,
        count,
        meter.budget.max_metadata_members,
    )
}

pub(crate) fn resolve_sidecar<I: DeltaInput>(
    raw_path: &str,
    declared_size: u64,
    ordinal: usize,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaCheckpointMemberRequest, DeltaError<I::Error>> {
    const PREFIX: &str = "_delta_log/_sidecars/";
    input.checkpoint().map_err(DeltaError::Input)?;
    let count = ordinal.checked_add(1).ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::Sidecars, count, meter.budget.max_sidecars)?;
    limit64(
        DeltaLimit::CheckpointBytes,
        declared_size,
        meter.budget.max_checkpoint_bytes as u64,
    )?;
    let full_bytes = raw_path
        .len()
        .checked_add(PREFIX.len())
        .ok_or(DeltaError::Allocation)?;
    limit(
        DeltaLimit::PathBytes,
        full_bytes,
        meter.budget.max_path_bytes,
    )?;
    // Decode scratch, decoded spelling, prefixed request and its collection
    // node may coexist. The source Arrow/JSON value is already separately paid.
    meter.retain(
        (full_bytes as u64)
            .checked_mul(4)
            .and_then(|n| n.checked_add(512))
            .ok_or(DeltaError::Allocation)?,
    )?;
    let decoded = crate::path::relative(raw_path, meter.budget)?;
    let depth = decoded
        .split('/')
        .count()
        .checked_add(2)
        .ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::PathDepth, depth, meter.budget.max_path_depth)?;
    let relative_path = format!("{PREFIX}{decoded}");
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(DeltaCheckpointMemberRequest {
        relative_path,
        declared_size,
        role: DeltaCheckpointMemberRole::Sidecar,
        part: None,
        encoding: DeltaCheckpointEncoding::Parquet,
        max_bytes: meter.budget.max_checkpoint_bytes,
    })
}

#[cfg(test)]
#[path = "checkpoint_tests.rs"]
mod tests;
