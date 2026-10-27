//! Borrowed original recipe geometry only; no source/row or payment authority.
//! Called solely from the private checked constructor's immutable covered input.
use prisena_delta::{
    DeltaActionOrigin, DeltaCheckpointEncoding, DeltaCheckpointFormat, DeltaCheckpointInstance,
    DeltaCheckpointMember, DeltaCheckpointMemberRole, DeltaCoverage, DeltaInspection,
};

pub(super) const MAX_CHECKPOINT_PARTS: usize = 32;
pub(super) const MAX_SIDECARS: usize = 32;
pub(super) const MAX_RECIPE_FILES: usize = 96; // actual roots<=32 + actual JSON tail<=64
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Member {
    Json(usize),
    Root(usize),
    Sidecar(usize),
}
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub(crate) json_first: u64,
    pub(crate) parsed_members: usize,
    pub(crate) json_bytes: usize,
}
fn plus(a: usize, b: usize) -> Result<usize, &'static str> {
    a.checked_add(b).ok_or("original recipe arithmetic")
}
fn member_ok(member: &DeltaCheckpointMember) -> bool {
    member.declared_size == member.bytes.len() as u64
        && member.bytes.len() <= 1024 * 1024
        && match member.encoding {
            DeltaCheckpointEncoding::Json => member.physical_stats.is_none(),
            DeltaCheckpointEncoding::Parquet => member
                .physical_stats
                .as_ref()
                .is_some_and(|stats| stats.rows >= member.action_count),
        }
}
fn base_name(i: &DeltaInspection, index: usize, member: &DeltaCheckpointMember) -> bool {
    let Some(base) = &i.recipe.base else {
        return false;
    };
    let Some(name) = member.relative_path.strip_prefix("_delta_log/") else {
        return false;
    };
    let Some((version, suffix)) = name.split_once('.') else {
        return false;
    };
    if version.len() != 20
        || !version.bytes().all(|b| b.is_ascii_digit())
        || version.parse::<u64>().ok() != Some(base.version)
    {
        return false;
    }
    match &base.instance {
        DeltaCheckpointInstance::Classic => {
            name.len() == 20 + ".checkpoint.parquet".len()
                && suffix == "checkpoint.parquet"
                && member.role == DeltaCheckpointMemberRole::Root
                && member.part.is_none()
        }
        DeltaCheckpointInstance::Multipart { parts } => {
            let mut pieces = suffix.split('.');
            pieces.next() == Some("checkpoint")
                && pieces.next().is_some_and(|part| {
                    part.len() == 10
                        && part.bytes().all(|b| b.is_ascii_digit())
                        && part.parse::<usize>().ok() == Some(index + 1)
                })
                && pieces.next().is_some_and(|count| {
                    count.len() == 10
                        && count.bytes().all(|b| b.is_ascii_digit())
                        && count.parse::<u32>().ok() == Some(*parts)
                })
                && pieces.next() == Some("parquet")
                && pieces.next().is_none()
                && member.role == DeltaCheckpointMemberRole::Part
                && member.part == Some(index as u32 + 1)
        }
        DeltaCheckpointInstance::Uuid { filename } => {
            let extension = match member.encoding {
                DeltaCheckpointEncoding::Json => "json",
                DeltaCheckpointEncoding::Parquet => "parquet",
            };
            let mut pieces = suffix.split('.');
            filename == name
                && pieces.next() == Some("checkpoint")
                && pieces.next().is_some_and(|uuid| {
                    uuid.len() == 36
                        && uuid.bytes().enumerate().all(|(n, b)| {
                            if [8, 13, 18, 23].contains(&n) {
                                b == b'-'
                            } else {
                                b.is_ascii_hexdigit()
                            }
                        })
                })
                && pieces.next() == Some(extension)
                && pieces.next().is_none()
                && member.role == DeltaCheckpointMemberRole::Root
                && member.part.is_none()
        }
    }
}
/// Exactly the original complete base and contiguous captured tail. Bounds are
/// unchanged leaf ceilings. Current bounded NoDV schema can differ from the
/// original base; DV retains its old same-schema guard. Both real schemas remain
/// captured, and physical compatibility is checked from each actual data file.
pub(super) fn profile(i: &DeltaInspection) -> Result<Shape, &'static str> {
    let mut json_bytes = 0usize;
    let mut actions = 0usize;
    let roots = i.recipe.base.as_ref().map_or(0, |base| base.members.len());
    let first = match &i.recipe.base {
        None => {
            if i.coverage != DeltaCoverage::CompleteJsonActionReplay {
                return Err("original complete JSON coverage");
            }
            0
        }
        Some(base) => {
            if i.coverage
                != (DeltaCoverage::CompleteCheckpointReplay {
                    checkpoint_version: base.version,
                })
                || base.version > i.version
                || roots == 0
                || roots > MAX_CHECKPOINT_PARTS
                || base.sidecars.len() > MAX_SIDECARS
                || base.state.protocol != i.protocol
                || base.state.metadata.id != i.metadata.id
                || (i
                    .protocol
                    .reader_features
                    .iter()
                    .any(|feature| feature == "deletionVectors")
                    && base.state.metadata.schema_string != i.metadata.schema.raw)
                || base.state.metadata.partition_columns != i.metadata.partition_columns
                || base
                    .checkpoint_metadata
                    .as_ref()
                    .is_some_and(|m| m.version != base.version)
                || base.format != DeltaCheckpointFormat::V1 && base.checkpoint_metadata.is_none()
                || base.sidecars.len() != base.sidecar_declarations.len()
            {
                return Err("original checkpoint state/profile");
            }
            let count = match base.instance {
                DeltaCheckpointInstance::Multipart { parts } => parts as usize,
                _ => 1,
            };
            if count != roots
                || matches!(base.instance, DeltaCheckpointInstance::Multipart { .. })
                    && base.format != DeltaCheckpointFormat::V1
            {
                return Err("original checkpoint instance");
            }
            for (index, member) in base.members.iter().enumerate() {
                let encoding_matches = match base.format {
                    DeltaCheckpointFormat::V1 | DeltaCheckpointFormat::V2Parquet => {
                        member.encoding == DeltaCheckpointEncoding::Parquet
                    }
                    DeltaCheckpointFormat::V2Json => {
                        member.encoding == DeltaCheckpointEncoding::Json
                    }
                };
                if !encoding_matches || !member_ok(member) || !base_name(i, index, member) {
                    return Err("original checkpoint member profile");
                }
                if member.encoding == DeltaCheckpointEncoding::Json {
                    json_bytes = plus(json_bytes, member.bytes.len())?;
                }
                actions = plus(actions, member.action_count)?;
            }
            for (index, (member, declaration)) in base
                .sidecars
                .iter()
                .zip(&base.sidecar_declarations)
                .enumerate()
            {
                if !member_ok(member)
                    || member.role != DeltaCheckpointMemberRole::Sidecar
                    || member.encoding != DeltaCheckpointEncoding::Parquet
                    || member.part.is_some()
                    || member.relative_path != declaration.relative_path
                    || member.declared_size != declaration.size_in_bytes
                    || !member
                        .relative_path
                        .strip_prefix("_delta_log/_sidecars/")
                        .is_some_and(|name| {
                            !name.is_empty()
                                && name
                                    .split('/')
                                    .all(|part| !part.is_empty() && !matches!(part, "." | ".."))
                        })
                    || base.sidecars[..index]
                        .iter()
                        .any(|old| old.relative_path == member.relative_path)
                {
                    return Err("original sidecar identity");
                }
                actions = plus(actions, member.action_count)?;
            }
            base.version
                .checked_add(1)
                .ok_or("original checkpoint Version overflow")?
        }
    };
    if i.captured_logs.len() > super::MAX_JSON_LOGS || i.history.len() != i.captured_logs.len() {
        return Err("original JSON tail extent");
    }
    if i.captured_logs.is_empty() {
        if i.recipe
            .base
            .as_ref()
            .is_none_or(|base| base.version != i.version)
            || i.recipe.tail.is_some()
        {
            return Err("original checkpoint-only Version");
        }
    } else if i
        .recipe
        .tail
        .as_ref()
        .is_none_or(|tail| tail.first_version != first || tail.last_version != i.version)
        || first.checked_add(i.captured_logs.len() as u64 - 1) != Some(i.version)
    {
        return Err("original contiguous selected JSON tail");
    }
    for log in &i.captured_logs {
        json_bytes = plus(json_bytes, log.bytes.len())?;
        actions = plus(actions, log.action_count)?;
    }
    let parsed_members = plus(roots, i.captured_logs.len())?;
    if !(1..=MAX_RECIPE_FILES).contains(&parsed_members)
        || json_bytes > super::MAX_LOG_BYTES
        || actions != i.action_count
    {
        return Err("original recipe bounds/action census");
    }
    Ok(Shape {
        json_first: first,
        parsed_members,
        json_bytes,
    })
}
pub(super) fn json_index(i: &DeltaInspection, version: u64) -> Option<usize> {
    i.captured_logs
        .iter()
        .position(|log| log.version == version)
}
pub(super) fn checkpoint_member(
    i: &DeltaInspection,
    member: usize,
) -> Option<(Member, &DeltaCheckpointMember)> {
    let base = i.recipe.base.as_ref()?;
    if let Some(value) = base.members.get(member) {
        Some((Member::Root(member), value))
    } else {
        let index = member.checked_sub(base.members.len())?;
        Some((Member::Sidecar(index), base.sidecars.get(index)?))
    }
}
pub(super) fn origins(i: &DeltaInspection) -> Result<(), &'static str> {
    for (index, add) in i.active_files.iter().enumerate() {
        if i.active_files[..index]
            .iter()
            .any(|old| old.origin == add.origin || old.relative_path == add.relative_path)
        {
            return Err("unique original active Add origin/path");
        }
        match add.origin {
            DeltaActionOrigin::Json { version, line } => {
                let log = json_index(i, version)
                    .and_then(|index| i.captured_logs.get(index))
                    .ok_or("original active Add JSON provenance")?;
                if add.added_version != Some(version)
                    || line == 0
                    || log
                        .bytes
                        .split(|b| *b == b'\n')
                        .nth(line - 1)
                        .is_none_or(|bytes| bytes.iter().all(u8::is_ascii_whitespace))
                {
                    return Err("original active Add JSON provenance");
                }
            }
            DeltaActionOrigin::Checkpoint {
                version,
                member,
                row,
            } => {
                let Some((_, source)) = checkpoint_member(i, member) else {
                    return Err("original active Add checkpoint provenance");
                };
                if i.recipe
                    .base
                    .as_ref()
                    .is_none_or(|base| base.version != version)
                    || add.added_version.is_some()
                {
                    return Err("original checkpoint Add Version");
                }
                let exists = match source.encoding {
                    DeltaCheckpointEncoding::Json => usize::try_from(row)
                        .ok()
                        .and_then(|n| source.bytes.split(|b| *b == b'\n').nth(n))
                        .is_some_and(|bytes| !bytes.iter().all(u8::is_ascii_whitespace)),
                    DeltaCheckpointEncoding::Parquet => source
                        .physical_stats
                        .as_ref()
                        .is_some_and(|stats| row < stats.rows as u64),
                };
                if !exists {
                    return Err("original checkpoint Add row");
                }
            }
        }
    }
    Ok(())
}
