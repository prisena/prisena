//! Complete captured checkpoint state followed by its exact contiguous JSON tail.
//! No source fallback, fabricated JSON action, pre-checkpoint commit or row scan.

use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::Arc;

use serde_json::Value;

use crate::actions::{self, DeltaAction};
use crate::budget::{DeltaLimit, Meter, WorkingLedger, limit, limit64};
use crate::checkpoint::{self, DeltaCheckpointMemberRequest, LogMember, PlannedCheckpoint};
use crate::checkpoint_rows::{self, CheckpointRecord, SidecarFields};
use crate::json::{self, invalid};
use crate::reconcile::{InspectionParts, Reducer};
use crate::*;

pub(crate) fn inspect<I: DeltaCheckpointInput>(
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
    let inventory = checkpoint::inventory(entries, input, &mut meter)?;
    let (hint_identity, last_checkpoint) = if let Some(member) = &inventory.hint {
        let bytes = capture_json(
            member,
            budget.max_action_bytes,
            DeltaLimit::ActionBytes,
            input,
            &mut meter,
        )?;
        let value = json::parse(&bytes, "last checkpoint JSON", input, &mut meter)?;
        let hint = checkpoint::parse_hint_identity(&value, input, &mut meter)?;
        let retained = DeltaCheckpointHint {
            version: hint.version,
            bytes,
            value: DeltaJsonValue::admitted(value),
        };
        (Some(hint), Some(retained))
    } else {
        (None, None)
    };
    let plan = checkpoint::select(
        inventory,
        hint_identity.as_ref(),
        requested,
        input,
        &mut meter,
    )?;
    let mut reducer = Reducer::new();
    let tail_members = plan.tail.len();
    let base = plan
        .base
        .map(|base| replay_checkpoint(base, tail_members, input, &mut meter, &mut reducer))
        .transpose()?;
    let tail_recipe = plan.tail.first().map(|(first, _)| DeltaJsonRecipe {
        first_version: *first,
        last_version: plan.version,
    });
    reserve_slots::<DeltaCommit, I::Error>(plan.tail.len(), &mut meter)?;
    reserve_slots::<DeltaCapturedLog, I::Error>(plan.tail.len(), &mut meter)?;
    let mut history = Vec::new();
    history
        .try_reserve_exact(plan.tail.len())
        .map_err(|_| DeltaError::Allocation)?;
    let mut captured_logs = Vec::new();
    captured_logs
        .try_reserve_exact(plan.tail.len())
        .map_err(|_| DeltaError::Allocation)?;
    for (version, member) in plan.tail {
        let bytes = capture_json(
            &member,
            budget.max_commit_bytes,
            DeltaLimit::CommitBytes,
            input,
            &mut meter,
        )?;
        let first_action = meter.actions;
        let commit =
            crate::replay::apply_json_bytes(&bytes, version, input, &mut meter, &mut reducer)?;
        history.push(commit);
        captured_logs.push(DeltaCapturedLog {
            version,
            relative_path: member.relative_path,
            bytes,
            action_count: meter.actions - first_action,
        });
    }
    let coverage = match &base {
        Some(base) => DeltaCoverage::CompleteCheckpointReplay {
            checkpoint_version: base.version,
        },
        None => DeltaCoverage::CompleteJsonActionReplay,
    };
    reducer.finish(
        input,
        &mut meter,
        InspectionParts {
            version: plan.version,
            latest: plan.latest_observed_version,
            requested: plan.requested_version,
            recipe: DeltaReplayRecipe {
                base,
                tail: tail_recipe,
            },
            history,
            captured_logs,
            last_checkpoint,
            checkpoint_versions: plan.checkpoint_versions,
            coverage,
        },
    )
}

fn reserve_slots<T, E>(count: usize, meter: &mut Meter<'_>) -> Result<(), DeltaError<E>> {
    if count == 0 {
        return Ok(());
    }
    // Source and destination capacities can coexist during reallocations. The
    // account is cumulative, so twice the final slots covers every such overlap.
    let bytes = (count as u64)
        .checked_mul(size_of::<T>() as u64)
        .and_then(|n| n.checked_mul(2))
        .and_then(|n| n.checked_add(512))
        .ok_or(DeltaError::Allocation)?;
    meter.retain(bytes)
}

fn capture_json<I: DeltaInput>(
    member: &LogMember,
    max_bytes: usize,
    axis: DeltaLimit,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<Arc<[u8]>, DeltaError<I::Error>> {
    limit64(axis, member.declared_size, max_bytes as u64)?;
    let size = usize::try_from(member.declared_size).map_err(|_| DeltaError::Allocation)?;
    meter.source(size)?;
    input.checkpoint().map_err(DeltaError::Input)?;
    let bytes = input
        .capture(&member.relative_path, max_bytes)
        .map_err(DeltaError::Input)?;
    if bytes.len() != size {
        return Err(DeltaError::SourceChanged);
    }
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(bytes)
}

fn capture_checkpoint<I: DeltaCheckpointInput>(
    member: &DeltaCheckpointMemberRequest,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<Arc<[u8]>, DeltaError<I::Error>> {
    limit64(
        DeltaLimit::CheckpointBytes,
        member.declared_size,
        member.max_bytes as u64,
    )?;
    limit64(
        DeltaLimit::CheckpointBytes,
        member.declared_size,
        meter.budget.max_checkpoint_bytes as u64,
    )?;
    let size = usize::try_from(member.declared_size).map_err(|_| DeltaError::Allocation)?;
    meter.source(size)?;
    input.checkpoint().map_err(DeltaError::Input)?;
    let bytes = input
        .capture_checkpoint_member(member)
        .map_err(DeltaError::Input)?;
    if bytes.len() != size {
        return Err(DeltaError::SourceChanged);
    }
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(bytes)
}

struct ReadMember {
    action_count: usize,
    physical_stats: Option<DeltaCheckpointPhysicalStats>,
    unprojected_fields: Vec<String>,
}

fn read_member<I: DeltaInput>(
    request: &DeltaCheckpointMemberRequest,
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
) -> Result<ReadMember, DeltaError<I::Error>> {
    let first_action = meter.actions;
    let (physical_stats, unprojected_fields) = match request.encoding {
        DeltaCheckpointEncoding::Parquet => {
            let read = checkpoint_rows::visit(bytes, version, member, input, meter, visitor)?;
            let stats = read.physical;
            (
                Some(DeltaCheckpointPhysicalStats {
                    rows: stats.rows,
                    batches: stats.batches,
                    row_groups: stats.row_groups,
                    column_chunks: stats.column_chunks,
                    pages: stats.pages,
                    physical_values: stats.physical_values,
                    decoded_bytes: stats.decoded_bytes,
                    dictionary_bytes: stats.dictionary_bytes,
                    expanded_binary_bytes: stats.expanded_binary_bytes,
                    work_steps: stats.work_steps,
                    peak_working_bytes_upper_bound: stats.peak_working_bytes_upper_bound,
                }),
                read.unprojected_fields,
            )
        }
        DeltaCheckpointEncoding::Json => {
            for (line, bytes) in bytes.split(|byte| *byte == b'\n').enumerate() {
                input.checkpoint().map_err(DeltaError::Input)?;
                limit(
                    DeltaLimit::ActionBytes,
                    bytes.len(),
                    meter.budget.max_action_bytes,
                )?;
                let bytes = trim_line(bytes);
                if bytes.is_empty() {
                    continue;
                }
                meter.action()?;
                let value = json::parse(bytes, "checkpoint action JSON", input, meter)?;
                let action = json::object(value, "checkpoint action")?;
                if action.len() != 1 {
                    return Err(invalid(
                        "checkpoint action",
                        "exactly one action kind is required",
                    ));
                }
                let (kind, value) = action
                    .into_iter()
                    .next()
                    .ok_or_else(|| invalid("checkpoint action", "empty action"))?;
                let origin = DeltaActionOrigin::Checkpoint {
                    version,
                    member,
                    row: u64::try_from(line).map_err(|_| DeltaError::Allocation)?,
                };
                let record = json_record(&kind, value, origin, input, meter)?;
                visitor(record, input, meter)?;
            }
            (None, Vec::new())
        }
    };
    let action_count = meter.actions - first_action;
    if action_count == 0 {
        return Err(invalid("checkpoint member", "contains no actions"));
    }
    Ok(ReadMember {
        action_count,
        physical_stats,
        unprojected_fields,
    })
}

fn trim_line(mut bytes: &[u8]) -> &[u8] {
    while bytes
        .first()
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r'))
    {
        bytes = &bytes[1..]
    }
    while bytes
        .last()
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r'))
    {
        bytes = &bytes[..bytes.len() - 1]
    }
    bytes
}

fn typed_tags<E>(
    value: Option<Value>,
    subject: &'static str,
    meter: &mut Meter<'_>,
) -> Result<BTreeMap<String, Option<String>>, DeltaError<E>> {
    let count = match &value {
        None | Some(Value::Null) => 0,
        Some(Value::Object(map)) => map.len(),
        _ => return Err(invalid(subject, "expected string Map")),
    };
    // These fresh typed BTree nodes can overlap the admitted serde object.
    // String ownership moves; no synthetic serde tree or hidden capacity escapes.
    if count > 0 {
        meter.retain(
            (count as u64)
                .checked_mul(2048)
                .and_then(|n| n.checked_add(2048))
                .ok_or(DeltaError::Allocation)?,
        )?;
    }
    json::string_map(value, subject)
}

fn json_record<I: DeltaInput>(
    kind: &str,
    value: Value,
    origin: DeltaActionOrigin,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<CheckpointRecord, DeltaError<I::Error>> {
    match kind {
        "checkpointMetadata" => {
            let mut object = json::object(value, "checkpoint metadata")?;
            if object
                .keys()
                .any(|key| !matches!(key.as_str(), "version" | "tags"))
            {
                return Err(invalid("checkpoint metadata", "unadmitted field"));
            }
            Ok(CheckpointRecord::Metadata(DeltaCheckpointMetadata {
                version: json::unsigned(&mut object, "version", "checkpoint metadata")?,
                tags: typed_tags(object.remove("tags"), "checkpoint metadata tags", meter)?,
            }))
        }
        "sidecar" => {
            let mut object = json::object(value, "sidecar")?;
            if object.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "path" | "sizeInBytes" | "modificationTime" | "tags"
                )
            }) {
                return Err(invalid("sidecar", "unadmitted field"));
            }
            Ok(CheckpointRecord::Sidecar(SidecarFields {
                raw_path: json::string(&mut object, "path", "sidecar")?,
                size: json::unsigned(&mut object, "sizeInBytes", "sidecar")?,
                modification_time: Some(
                    json::optional_signed(&mut object, "modificationTime", "sidecar")?
                        .ok_or_else(|| invalid("sidecar", "modificationTime is required"))?,
                ),
                tags: typed_tags(object.remove("tags"), "sidecar tags", meter)?,
            }))
        }
        _ => {
            meter.retain((size_of::<DeltaAction>() + 64) as u64)?;
            Ok(CheckpointRecord::State(Box::new(actions::from_json(
                kind, value, origin, input, meter,
            )?)))
        }
    }
}

fn captured_member(
    request: DeltaCheckpointMemberRequest,
    bytes: Arc<[u8]>,
    read: ReadMember,
) -> DeltaCheckpointMember {
    DeltaCheckpointMember {
        relative_path: request.relative_path,
        bytes,
        declared_size: request.declared_size,
        role: request.role,
        part: request.part,
        encoding: request.encoding,
        action_count: read.action_count,
        physical_stats: read.physical_stats,
        unprojected_fields: read.unprojected_fields,
    }
}

fn sidecar<I: DeltaInput>(
    fields: SidecarFields,
    requests: &mut Vec<DeltaCheckpointMemberRequest>,
    declarations: &mut Vec<DeltaSidecarDeclaration>,
    names: &mut BTreeMap<String, String>,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<(), DeltaError<I::Error>> {
    // Both source adapters must supply this required declaration before its
    // path can authorize even a bounded sidecar capture.
    if fields.modification_time.is_none() {
        return Err(invalid("sidecar", "modificationTime is required"));
    }
    let request =
        checkpoint::resolve_sidecar(&fields.raw_path, fields.size, requests.len(), input, meter)?;
    if let Some(previous) = names.get(&request.relative_path) {
        return Err(if previous != &fields.raw_path {
            DeltaError::AmbiguousPath
        } else {
            invalid("sidecar", "duplicate member reference")
        });
    }
    let strings = (request.relative_path.len() as u64)
        .checked_mul(4)
        .and_then(|n| n.checked_add(fields.raw_path.len() as u64))
        .ok_or(DeltaError::Allocation)?;
    meter.retain(strings.checked_add(2048).ok_or(DeltaError::Allocation)?)?;
    reserve_slots::<DeltaCheckpointMemberRequest, I::Error>(1, meter)?;
    reserve_slots::<DeltaSidecarDeclaration, I::Error>(1, meter)?;
    requests
        .try_reserve_exact(1)
        .map_err(|_| DeltaError::Allocation)?;
    declarations
        .try_reserve_exact(1)
        .map_err(|_| DeltaError::Allocation)?;
    names.insert(request.relative_path.clone(), fields.raw_path.clone());
    declarations.push(DeltaSidecarDeclaration {
        raw_path: fields.raw_path,
        relative_path: request.relative_path.clone(),
        size_in_bytes: fields.size,
        modification_time: fields.modification_time,
        tags: fields.tags,
    });
    requests.push(request);
    Ok(())
}

fn replay_checkpoint<I: DeltaCheckpointInput>(
    planned: PlannedCheckpoint,
    tail_members: usize,
    input: &mut I,
    meter: &mut Meter<'_>,
    reducer: &mut Reducer,
) -> Result<DeltaCheckpointRecipe, DeltaError<I::Error>> {
    reserve_slots::<DeltaCheckpointMember, I::Error>(planned.members.len(), meter)?;
    let mut members = Vec::new();
    members
        .try_reserve_exact(planned.members.len())
        .map_err(|_| DeltaError::Allocation)?;
    let mut requests = Vec::new();
    let mut declarations = Vec::new();
    let mut names = BTreeMap::new();
    let mut metadata = None;
    let mut inline_file_actions = 0usize;
    let mut v2_protocol_eligible = false;
    let mut v2_feature_declared = false;
    let multipart = matches!(&planned.instance, DeltaCheckpointInstance::Multipart { .. });
    for (member, request) in planned.members.into_iter().enumerate() {
        let bytes = capture_checkpoint(&request, input, meter)?;
        let read = read_member(
            &request,
            &bytes,
            planned.version,
            member,
            input,
            meter,
            |record, current, meter| match record {
                CheckpointRecord::State(action) => {
                    match action.as_ref() {
                        DeltaAction::Protocol(protocol) => {
                            let reader = protocol
                                .reader_features
                                .iter()
                                .any(|feature| feature == "v2Checkpoint");
                            let writer = protocol
                                .writer_features
                                .iter()
                                .any(|feature| feature == "v2Checkpoint");
                            v2_feature_declared = reader || writer;
                            v2_protocol_eligible = reader
                                && writer
                                && protocol.min_reader_version >= 3
                                && protocol.min_writer_version >= 7;
                        }
                        DeltaAction::Add(_) | DeltaAction::Remove(_) => {
                            inline_file_actions = inline_file_actions
                                .checked_add(1)
                                .ok_or(DeltaError::Allocation)?;
                        }
                        _ => {}
                    }
                    reducer.apply_checkpoint(*action, meter)
                }
                CheckpointRecord::Metadata(value) => {
                    if multipart {
                        return Err(invalid(
                            "checkpoint metadata",
                            "V2 action in multipart V1 instance",
                        ));
                    }
                    if value.version != planned.version {
                        return Err(invalid(
                            "checkpoint metadata",
                            "Version disagrees with selected instance",
                        ));
                    }
                    if metadata.is_some() {
                        return Err(invalid("checkpoint metadata", "multiple metadata actions"));
                    }
                    metadata = Some(value);
                    Ok(())
                }
                CheckpointRecord::Sidecar(fields) => {
                    if multipart {
                        return Err(invalid(
                            "sidecar",
                            "sidecar action in multipart V1 instance",
                        ));
                    }
                    sidecar(
                        fields,
                        &mut requests,
                        &mut declarations,
                        &mut names,
                        current,
                        meter,
                    )
                }
            },
        )?;
        members.push(captured_member(request, bytes, read));
    }
    let format = match (&planned.instance, metadata.as_ref()) {
        (DeltaCheckpointInstance::Multipart { .. }, None) => DeltaCheckpointFormat::V1,
        (DeltaCheckpointInstance::Uuid { .. }, None) => {
            return Err(invalid(
                "checkpoint metadata",
                "UUID checkpoint requires exactly one checkpointMetadata action",
            ));
        }
        (DeltaCheckpointInstance::Classic, None) => {
            if !requests.is_empty() {
                return Err(invalid(
                    "checkpoint metadata",
                    "sidecars require checkpointMetadata",
                ));
            }
            DeltaCheckpointFormat::V1
        }
        (_, Some(_)) => {
            if members
                .first()
                .is_some_and(|member| member.encoding == DeltaCheckpointEncoding::Json)
            {
                DeltaCheckpointFormat::V2Json
            } else {
                DeltaCheckpointFormat::V2Parquet
            }
        }
    };
    // V2 checkpoint shape and protocol permission are independent evidence.
    // Future protocol versions remain inspectable; this checks only the known
    // feature's minimum versions and both feature declarations.
    if multipart && v2_feature_declared {
        return Err(invalid(
            "checkpoint protocol",
            "v2Checkpoint forbids multipart checkpoints",
        ));
    }
    if format != DeltaCheckpointFormat::V1 && !v2_protocol_eligible {
        return Err(invalid(
            "checkpoint protocol",
            "V2 requires reader 3 / writer 7 and v2Checkpoint in both feature lists",
        ));
    }
    if !requests.is_empty() && inline_file_actions != 0 {
        return Err(invalid(
            "checkpoint",
            "inline file actions and sidecar references cannot be mixed",
        ));
    }
    // The plan already includes hint + tail + roots. Source() counts each
    // successful new sidecar against that same joint metadata-member ceiling.
    // Precheck the entire known closure before capturing the first sidecar.
    checkpoint::check_member_count(
        meter
            .metadata_members
            .checked_add(requests.len())
            .and_then(|count| count.checked_add(tail_members))
            .ok_or(DeltaError::Allocation)?,
        meter,
    )?;
    reserve_slots::<DeltaCheckpointMember, I::Error>(requests.len(), meter)?;
    let mut sidecars = Vec::new();
    sidecars
        .try_reserve_exact(requests.len())
        .map_err(|_| DeltaError::Allocation)?;
    let first_sidecar = members.len();
    for (ordinal, request) in requests.into_iter().enumerate() {
        let member = first_sidecar
            .checked_add(ordinal)
            .ok_or(DeltaError::Allocation)?;
        let bytes = capture_checkpoint(&request, input, meter)?;
        let read = read_member(
            &request,
            &bytes,
            planned.version,
            member,
            input,
            meter,
            |record, _, meter| match record {
                CheckpointRecord::State(action)
                    if matches!(
                        action.as_ref(),
                        DeltaAction::Add(_) | DeltaAction::Remove(_)
                    ) =>
                {
                    reducer.apply_checkpoint(*action, meter)
                }
                _ => Err(invalid(
                    "sidecar",
                    "only Add and Remove file actions are admitted",
                )),
            },
        )?;
        sidecars.push(captured_member(request, bytes, read));
    }
    reducer.finish_checkpoint(input, meter)?;
    input.checkpoint().map_err(DeltaError::Input)?;
    let state = reducer.checkpoint_state(input, meter)?;
    Ok(DeltaCheckpointRecipe {
        version: planned.version,
        state,
        instance: planned.instance,
        format,
        members,
        sidecars,
        checkpoint_metadata: metadata,
        sidecar_declarations: declarations,
    })
}

#[cfg(test)]
#[path = "checkpoint_validation_tests.rs"]
mod tests;
