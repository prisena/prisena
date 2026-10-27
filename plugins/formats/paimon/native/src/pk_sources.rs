//! Finite original-Open PK closure; native acceptance is qualified separately.
//! It uses the existing captured metadata, same delivered root and same SDK
//! capture/payment. No source factory, runtime or parallel ledger is created.
use super::pk_cache::Work;
use super::{
    append_sources::{self, Domain, Held, HeldRecipe, RowAdmission, RowBindings, RowRefusal},
    input::{self, Inspection, ListRole},
};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext, LocalSourceWitness};
use prisena_paimon::{deletion_association, field_mapping, manifest, merge, partition, pk};
use prisena_plugin_sdk::local_table::{TableInputCapture, TableMemberId};
use std::mem::size_of;
use std::path::Path;
#[derive(Debug)]
pub(super) struct DvPayload {
    pub member: TableMemberId,
    pub index_record: usize,
    pub relative_path: String,
    pub declared_size: u64,
    pub witness: LocalSourceWitness,
}
#[derive(Debug)]
pub(super) struct Bindings {
    pub base: RowBindings,
    pub dv_enabled: bool,
    pub dv_role: deletion_association::IndexRole,
    pub dv_payload_count: usize,
    pub dv_payloads: [Option<DvPayload>; 16],
    /// By ACTUAL file ordinal, never the grouped visit position.
    pub dv_ranges: [Option<deletion_association::Range>; 16],
    pub key_field_index: usize,
    pub stored_key_field_id: i32,
    pub file_schemas: [usize; 16],
    pub file_groups: [u8; 16],
    pub file_order: [usize; 16],
    pub group_count: usize,
    pub user_sequence: Option<(usize, merge::Direction)>,
}
impl Bindings {
    pub(super) fn retained_bytes(&self) -> Result<u64, AdapterFailure> {
        let mut bytes = self
            .base
            .retained_bytes()?
            .checked_add((size_of::<Self>() - size_of::<RowBindings>()) as u64)
            .ok_or_else(invalid)?;
        if self.dv_payload_count > 16 {
            return Err(invalid());
        }
        for payload in self.dv_payloads.iter().take(self.dv_payload_count) {
            let payload = payload.as_ref().ok_or_else(invalid)?;
            if payload.relative_path.capacity() > 261 {
                return Err(invalid());
            }
            bytes = bytes
                .checked_add(payload.relative_path.capacity() as u64)
                .ok_or_else(invalid)?;
        }
        Ok(bytes)
    }
}
pub(super) fn extra_open_storage_bytes() -> usize {
    size_of::<Bindings>() - size_of::<RowBindings>()
        + field_mapping::working_storage_bytes()
        + 2 * (partition::Limits::default().max_output_bytes + partition::working_storage_bytes())
        + size_of::<Work>()
        + size_of::<[usize; 16]>()
        + size_of::<[Option<String>; 16]>()
        + size_of::<[Option<DvPayload>; 16]>()
        + size_of::<[Option<deletion_association::Range>; 16]>()
        + 16 * 261
        + deletion_association::working_storage_bytes()
        + append_sources::pk_dv_revision_storage_bytes()
}
/// Decode retained manifest bytes under the caller's SAME cumulative Work.
/// The caller prepaid one partition result and workspace before entry.
pub(super) fn decode_partition<'a, E, F: FnMut() -> Result<(), E>>(
    schema: &prisena_paimon::json::Schema,
    wire: &'a [u8],
    work: &mut Work,
    check: &mut F,
) -> Result<partition::Partition<'a>, super::pk_cache::Error<E>> {
    use super::pk_cache::Error;
    let limits = partition::Limits {
        max_schema_fields: 32,
        max_fields: 30,
        max_work_steps: work
            .remaining()
            .min(partition::Limits::default().max_work_steps),
        ..Default::default()
    };
    let measured = partition::measure(
        schema,
        wire,
        partition::Options::default(),
        limits,
        &mut *check,
    )
    .map_err(|e| match e {
        partition::Error::Interrupted(cause) => Error::Interrupted(cause),
        partition::Error::Limit(axis) => Error::Limit(axis),
        partition::Error::Allocation => Error::Allocation,
        partition::Error::Invalid(axis) | partition::Error::Unsupported(axis) => {
            Error::Invalid(axis)
        }
    })?;
    work.charge(
        usize::try_from(measured.work_steps()).map_err(|_| Error::Limit("work"))?,
        check,
    )?;
    let render = measured
        .work_steps()
        .checked_mul(2)
        .and_then(|n| n.checked_add(2))
        .ok_or(Error::Limit("work"))?;
    if render > partition::Limits::default().max_work_steps {
        return Err(Error::Limit("partition decode work"));
    }
    work.charge(
        usize::try_from(render).map_err(|_| Error::Limit("work"))?,
        check,
    )?;
    partition::decode(
        schema,
        wire,
        partition::Options::default(),
        partition::Limits {
            max_work_steps: render,
            ..limits
        },
        check,
    )
    .map_err(|e| match e {
        partition::Error::Interrupted(cause) => Error::Interrupted(cause),
        partition::Error::Limit(axis) => Error::Limit(axis),
        partition::Error::Allocation => Error::Allocation,
        partition::Error::Invalid(axis) | partition::Error::Unsupported(axis) => {
            Error::Invalid(axis)
        }
    })
}
fn same_partition<E, F: FnMut() -> Result<(), E>>(
    a: &[partition::Value<'_>],
    b: &[partition::Value<'_>],
    work: &mut Work,
    check: &mut F,
) -> Result<bool, super::pk_cache::Error<E>> {
    work.charge(1, check)?;
    if a.len() != b.len() {
        return Ok(false);
    }
    for (a, b) in a.iter().zip(b) {
        work.charge(1, check)?;
        if let (partition::Value::String(a), partition::Value::String(b)) = (a, b) {
            work.charge(
                a.len()
                    .checked_add(b.len())
                    .ok_or(super::pk_cache::Error::Limit("work"))?,
                check,
            )?;
        }
        if a != b {
            return Ok(false);
        }
    }
    Ok(true)
}
fn invalid() -> AdapterFailure {
    AdapterFailure::new("paimonInvalidMetadata", "pk-held-closure")
}
fn allocation() -> AdapterFailure {
    AdapterFailure::new("paimonAllocationFailed", "pk-held-closure")
}
pub(super) fn capture(
    inspection: &Inspection,
    capture: &mut TableInputCapture,
    context: &JobExecutionContext,
) -> Result<RowAdmission, AdapterFailure> {
    if inspection.members.len() > input::MAX_MEMBERS
        || inspection.schemas.len() > input::MAX_SCHEMAS
        || inspection.lists.len() > 3
        || inspection.manifests.len() > input::MAX_MANIFESTS
        || inspection.entries.len() > input::MAX_ENTRIES
        || inspection.changelog_entries.len() > input::MAX_ENTRIES
    {
        return Err(invalid());
    }
    let schema = inspection.schemas.first().ok_or_else(invalid)?;
    let indexes = match inspection.indexes.as_slice() {
        [] => None,
        [index] => Some(index.entries.as_slice()),
        _ => return Err(invalid()),
    };
    let changelog = !inspection.changelog_entries.is_empty()
        || inspection
            .lists
            .iter()
            .any(|x| x.role == ListRole::Changelog)
        || inspection
            .manifests
            .iter()
            .any(|x| x.role == ListRole::Changelog);
    let recipe = match pk::plan_primary_key(
        pk::Input {
            schema: &schema.schema,
            snapshot: inspection.snapshot.as_ref(),
            entries: &inspection.entries,
            indexes,
            changelog: changelog.then_some(inspection.changelog_entries.as_slice()),
        },
        pk::Limits::default(),
        || capture.checkpoint(&mut || context.authorize_read_attempt()),
    ) {
        Ok(pk::Admission::PrimaryKey(recipe)) => recipe,
        Ok(pk::Admission::Unsupported(reason)) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::PrimaryKey(reason)));
        }
        Err(pk::Error::Interrupted(cause)) => return Err(cause),
        Err(pk::Error::Limit(axis)) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::PrimaryKeyLimit(
                axis,
            )));
        }
        Err(pk::Error::WorkspaceLayout) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::WorkspaceLayout));
        }
        Err(pk::Error::Manifest(manifest::ManifestError::Interrupted(cause)))
        | Err(pk::Error::Partition(partition::Error::Interrupted(cause))) => return Err(cause),
        Err(pk::Error::Manifest(manifest::ManifestError::Limit(axis))) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::ManifestLimit(axis)));
        }
        Err(pk::Error::Partition(partition::Error::Invalid(_))) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::InvalidPartition));
        }
        Err(pk::Error::Partition(partition::Error::Unsupported(axis))) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(
                RowRefusal::UnsupportedPartition(axis),
            ));
        }
        Err(pk::Error::Partition(partition::Error::Limit(axis))) => {
            context.admit_read_completion()?;
            return Ok(RowAdmission::MetadataOnly(RowRefusal::PartitionLimit(axis)));
        }
        Err(pk::Error::Allocation)
        | Err(pk::Error::Partition(partition::Error::Allocation))
        | Err(pk::Error::Manifest(manifest::ManifestError::Allocation)) => return Err(allocation()),
        Err(_) => return Err(invalid()),
    };
    // Every original compatibility/group decision completes before the first
    // data observe_member. Unknown compatibility preserves metadata only here;
    // once shared capture begins, all failures still abort the actual Open.
    macro_rules! preflight {
        ($operation:expr) => {
            match $operation {
                Ok(value) => value,
                Err(super::pk_cache::Error::Interrupted(cause)) => return Err(cause),
                Err(super::pk_cache::Error::Limit(axis)) => {
                    context.admit_read_completion()?;
                    return Ok(RowAdmission::MetadataOnly(RowRefusal::PrimaryKeyLimit(
                        axis,
                    )));
                }
                Err(super::pk_cache::Error::Allocation) => return Err(allocation()),
                Err(_) => return Err(invalid()),
            }
        };
    }
    let mut work = Work::new(192 * 1024 * 1024).map_err(|_| invalid())?;
    let mut check = || capture.checkpoint(&mut || context.authorize_read_attempt());
    preflight!(work.charge(
        usize::try_from(recipe.charged_work_steps).map_err(|_| invalid())?,
        &mut check,
    ));
    let mut file_schemas = [0usize; 16];
    let mut file_groups = [0u8; 16];
    let mut file_order = [0usize; 16];
    let mut representatives = [0usize; 16];
    let mut group_count = 0usize;
    let selected_fields = field_mapping::plan_file_fields(
        &schema.schema,
        &schema.schema,
        field_mapping::Limits {
            max_work_steps: work
                .remaining()
                .min(field_mapping::Limits::default().max_work_steps),
            ..Default::default()
        },
        &mut check,
    )
    .map_err(|e| match e {
        field_mapping::Error::Interrupted(cause) => cause,
        _ => invalid(),
    })?;
    preflight!(work.charge(
        usize::try_from(selected_fields.charged_work_steps()).map_err(|_| invalid())?,
        &mut check,
    ));
    let user_sequence = selected_fields.user_sequence();
    for (file, planned) in recipe.files.iter().enumerate() {
        let entry = &inspection.entries[planned.entry_index];
        let mut original = None;
        for (index, captured) in inspection.schemas.iter().enumerate() {
            preflight!(work.charge(1, &mut check));
            if captured.schema.id == entry.file.schema_id && original.replace(index).is_some() {
                return Err(invalid());
            }
        }
        let original = original.ok_or_else(invalid)?;
        file_schemas[file] = original;
        let limits = field_mapping::Limits {
            max_work_steps: work
                .remaining()
                .min(field_mapping::Limits::default().max_work_steps),
            ..Default::default()
        };
        let fields = match field_mapping::plan_file_fields(
            &schema.schema,
            &inspection.schemas[original].schema,
            limits,
            &mut check,
        ) {
            Ok(fields) => fields,
            Err(field_mapping::Error::Interrupted(cause)) => return Err(cause),
            Err(field_mapping::Error::Invalid(_)) => return Err(invalid()),
            Err(field_mapping::Error::Limit(axis)) => {
                context.admit_read_completion()?;
                return Ok(RowAdmission::MetadataOnly(RowRefusal::PrimaryKeyLimit(
                    axis,
                )));
            }
            Err(_) => {
                context.admit_read_completion()?;
                return Ok(RowAdmission::MetadataOnly(RowRefusal::PrimaryKey(
                    pk::Refusal::SchemaEvolution,
                )));
            }
        };
        preflight!(work.charge(
            usize::try_from(fields.charged_work_steps()).map_err(|_| invalid())?,
            &mut check,
        ));
        if fields.key_target() != recipe.key_field_index || fields.user_sequence() != user_sequence
        {
            return Err(invalid());
        }
        let current = preflight!(decode_partition(
            &schema.schema,
            &entry.partition,
            &mut work,
            &mut check
        ));
        let mut found = None;
        for (group, &other_file) in representatives.iter().take(group_count).enumerate() {
            preflight!(work.charge(1, &mut check));
            let other_entry = &inspection.entries[recipe.files[other_file].entry_index];
            let other = preflight!(decode_partition(
                &schema.schema,
                &other_entry.partition,
                &mut work,
                &mut check,
            ));
            if preflight!(same_partition(
                current.values(),
                other.values(),
                &mut work,
                &mut check
            )) {
                found = Some(group);
                break;
            }
        }
        let group = found.unwrap_or(group_count);
        if found.is_none() {
            representatives[group_count] = file;
            group_count += 1;
        }
        file_groups[file] = u8::try_from(group).map_err(|_| invalid())?;
    }
    let group_count = group_count.max(1);
    let mut visit = 0usize;
    for group in 0..group_count {
        for (file, &file_group) in file_groups.iter().take(recipe.files.len()).enumerate() {
            preflight!(work.charge(1, &mut check));
            if file_group as usize == group {
                file_order[visit] = file;
                visit += 1;
            }
        }
    }
    if visit != recipe.files.len() {
        return Err(invalid());
    }
    // Headroom, names and every source-free alias declaration precede the
    // first shared data/DV observe. Unknown profile/capacity may stop here only.
    if let Some(reason) = append_sources::capacity_with_extra(
        inspection.members.len(),
        recipe.files.len(),
        recipe.dv_payload_count,
    )? {
        context.admit_read_completion()?;
        return Ok(RowAdmission::MetadataOnly(reason));
    }
    preflight!(work.charge(
        size_of::<[Option<String>; 16]>()
            + size_of::<[Option<DvPayload>; 16]>()
            + size_of::<[Option<deletion_association::Range>; 16]>(),
        &mut check
    ));
    let mut dv_paths: [Option<String>; 16] = std::array::from_fn(|_| None);
    for (ordinal, path) in dv_paths
        .iter_mut()
        .enumerate()
        .take(recipe.dv_payload_count)
    {
        let planned = recipe.dv_payloads[ordinal].ok_or_else(invalid)?;
        preflight!(work.charge(planned.relative_path_bytes + 64, &mut check));
        let mut relative_path = String::new();
        relative_path
            .try_reserve_exact(planned.relative_path_bytes)
            .map_err(|_| allocation())?;
        if relative_path.capacity() != planned.relative_path_bytes {
            return Err(allocation());
        }
        relative_path.push_str("index/");
        relative_path.push_str(&planned.metadata.file_name);
        preflight!(
            work.charge(
                (inspection.members.len() + recipe.files.len())
                    .checked_mul(2 * 4096 + 1)
                    .ok_or_else(invalid)?,
                &mut check
            )
        );
        if inspection
            .members
            .iter()
            .any(|m| m.relative == relative_path)
            || recipe
                .files
                .iter()
                .any(|f| f.relative_path == relative_path)
        {
            return Err(invalid());
        }
        *path = Some(relative_path);
    }
    let key_field_index = recipe.key_field_index;
    let stored_key_field_id = recipe.stored_key_field_id;
    let dv_enabled = recipe.dv_enabled;
    let dv_role = recipe.dv_role;
    let dv_payload_count = recipe.dv_payload_count;
    let dv_metadata = recipe.dv_payloads;
    let dv_ranges = recipe.dv_ranges;
    let recipe = HeldRecipe {
        schema_id: recipe.schema_id,
        snapshot_id: recipe.snapshot_id,
        columns: recipe.columns,
        files: recipe.files,
        requested_storage_bytes: recipe.requested_storage_bytes,
    };
    match append_sources::capture_planned(recipe, Domain::PrimaryKey, inspection, capture, context)?
    {
        Held::Unavailable(reason) => Ok(RowAdmission::MetadataOnly(reason)),
        Held::Bindings(mut base) => {
            let mut dv_payloads: [Option<DvPayload>; 16] = std::array::from_fn(|_| None);
            // A data observe already occurred (or this is the same captured
            // zero-file closure). Never downgrade a later DV failure to NoDV.
            for ordinal in 0..dv_payload_count {
                let planned = dv_metadata[ordinal].ok_or_else(invalid)?;
                let relative_path = dv_paths[ordinal].take().ok_or_else(invalid)?;
                let member = capture.observe_member(Path::new(&relative_path), &mut || {
                    context.authorize_read_attempt()
                })?;
                let witness = capture.member_witness(member)?;
                let terms = inspection.members.len() + base.files.len() + ordinal;
                work.charge(
                    terms.checked_mul(2 * 4096 + 32).ok_or_else(invalid)?,
                    &mut || capture.checkpoint(&mut || context.authorize_read_attempt()),
                )
                .map_err(|e| match e {
                    super::pk_cache::Error::Interrupted(cause) => cause,
                    _ => invalid(),
                })?;
                append_sources::verify_observation(
                    &relative_path,
                    planned.metadata.file_size as u64,
                    witness,
                    &inspection.members,
                    base.files
                        .iter()
                        .map(|f| (f.relative_path.as_str(), f.witness))
                        .chain(
                            dv_payloads[..ordinal]
                                .iter()
                                .flatten()
                                .map(|p| (p.relative_path.as_str(), p.witness)),
                        ),
                )?;
                dv_payloads[ordinal] = Some(DvPayload {
                    member,
                    index_record: planned.index_record,
                    relative_path,
                    declared_size: planned.metadata.file_size as u64,
                    witness,
                });
            }
            if dv_enabled {
                base.revision = append_sources::pk_dv_revision(
                    inspection,
                    &base,
                    append_sources::DvRevisionFields {
                        payloads: &dv_payloads,
                        payload_count: dv_payload_count,
                        ranges: &dv_ranges,
                        role: dv_role,
                    },
                    &mut work,
                    &mut || capture.checkpoint(&mut || context.authorize_read_attempt()),
                )?;
            }
            capture.checkpoint(&mut || context.authorize_read_attempt())?;
            context.admit_read_completion()?;
            Ok(RowAdmission::PrimaryKey(Bindings {
                base,
                dv_enabled,
                dv_role,
                dv_payload_count,
                dv_payloads,
                dv_ranges,
                key_field_index,
                stored_key_field_id,
                file_schemas,
                file_groups,
                file_order,
                group_count,
                user_sequence,
            }))
        }
    }
}
