//! Private cached PK binding coherence, not a fresh source fence or independent
//! physical/DV/schema-evolution qualification. Constructor reconciles ALL
//! entries; this audit covers every captured active entry exactly once.
use super::{
    append_binding_audit,
    input::{Inspection, MemberKind},
    pk_sources::Bindings,
};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::local_table::FrozenTableInput;
use std::path::Path;
fn invalid() -> AdapterFailure {
    AdapterFailure::new("paimonInvalidMetadata", "pk-binding-coherence")
}
pub(super) fn validate(
    pk: &Bindings,
    source: &FrozenTableInput,
    inspection: &Inspection,
) -> Result<(), AdapterFailure> {
    let rows = &pk.base;
    let schema = inspection.schema();
    if rows.schema_id != schema.id
        || rows.snapshot_id != inspection.snapshot.as_ref().map(|s| s.id)
        || inspection
            .snapshot
            .as_ref()
            .is_some_and(|s| s.schema_id != schema.id)
        || rows.columns.len() != schema.fields.len()
        || rows.columns.is_empty()
        || rows.columns.len() > 32
        || rows.files.len() > 16
        || rows.files.len() != inspection.files.active_indices.len()
        || schema.primary_keys.len() != schema.partition_keys.len() + 1
        || pk.group_count == 0
        || pk.group_count > 16
        || pk.key_field_index >= schema.fields.len()
        || rows.revision != inspection.source_revision
        || !rows.revision.starts_with("rev·paimon-pk-held-v1·")
        || rows.revision.len() != "rev·paimon-pk-held-v1·".len() + 64
    {
        return Err(invalid());
    }
    // An empty Vec is not a no-Snapshot proof: this is the actual Inspection
    // frozen by the ordinary complete metadata capture and its Open fence.
    // Its Discovery observations stay Frozen; later commits need a fresh Open.
    if inspection.snapshot.is_none()
        && (inspection.snapshot_member.is_some()
            || inspection.schemas.len() != 1
            || !rows.files.is_empty()
            || pk.group_count != 1
            || pk.dv_role != prisena_paimon::deletion_association::IndexRole::KnownAbsent
            || pk.dv_payload_count != 0
            || pk.dv_payloads.iter().any(Option::is_some)
            || pk.dv_ranges.iter().any(Option::is_some)
            || !inspection.entries.is_empty()
            || !inspection.files.active_indices.is_empty()
            || inspection.files.observed_adds != 0
            || inspection.files.observed_deletes != 0
            || inspection.files.input_storage_bytes != 0
            || inspection.files.work_steps != 0
            || !inspection.files.row_limitations.is_empty()
            || !inspection.changelog_entries.is_empty()
            || !inspection.lists.is_empty()
            || !inspection.manifests.is_empty()
            || !inspection.indexes.is_empty()
            || inspection.decoded_bytes != 0
            || inspection
                .members
                .iter()
                .any(|member| !matches!(member.kind, MemberKind::Schema | MemberKind::LatestHint)))
    {
        return Err(invalid());
    }
    if inspection.snapshot.is_none() {
        let selected = inspection
            .members
            .get(inspection.schemas[0].member)
            .ok_or_else(invalid)?;
        if selected.kind != MemberKind::Schema
            || selected
                .relative
                .strip_prefix("schema/schema-")
                .and_then(|id| id.parse::<i64>().ok())
                != Some(schema.id)
            || inspection
                .members
                .iter()
                .filter(|member| member.kind == MemberKind::Schema)
                .count()
                != 1
            || inspection
                .members
                .iter()
                .filter(|member| member.kind == MemberKind::LatestHint)
                .count()
                > 1
        {
            return Err(invalid());
        }
        // SchemaCapture.member is an Inspection ordinal, NOT a SDK member ID.
        // The original capture_metadata Required descriptor and its unchanged
        // FrozenTableInput remain owned by this Session and its final fence.
    }
    let key = &schema.fields[pk.key_field_index];
    if !schema.primary_keys.contains(&key.name)
        || schema.partition_keys.contains(&key.name)
        || key.id.checked_add(1_073_741_823) != Some(pk.stored_key_field_id)
        || pk.stored_key_field_id >= i32::MAX - 5
    {
        return Err(invalid());
    }
    append_binding_audit::validate_columns(rows, schema).map_err(|_| invalid())?;
    if rows.columns[pk.key_field_index].kind != prisena_paimon::append::ScalarKind::Int
        || rows.columns[pk.key_field_index].nullable
    {
        return Err(invalid());
    }
    let mut visited = [false; 16];
    let mut previous_group = 0;
    for &file in &pk.file_order[..rows.files.len()] {
        if file >= rows.files.len()
            || visited[file]
            || pk.file_groups[file] as usize >= pk.group_count
            || pk.file_groups[file] < previous_group
        {
            return Err(invalid());
        }
        visited[file] = true;
        previous_group = pk.file_groups[file];
    }
    for (ordinal, file) in rows.files.iter().enumerate() {
        if !inspection.files.active_indices.contains(&file.entry_index) {
            return Err(invalid());
        }
        let entry = inspection
            .entries
            .get(file.entry_index)
            .ok_or_else(invalid)?;
        if entry.bucket != 0
            || entry.total_buckets != 1
            || !(file.relative_path.strip_prefix("bucket-0/")
                == Some(entry.file.file_name.as_str())
                || file
                    .relative_path
                    .rsplit_once("/bucket-0/")
                    .is_some_and(|(_, name)| name == entry.file.file_name))
            || source.member_path(file.member)? != Path::new(&file.relative_path)
        {
            return Err(invalid());
        }
        let original = inspection
            .schemas
            .get(pk.file_schemas[ordinal])
            .ok_or_else(invalid)?;
        if original.schema.id != entry.file.schema_id || original.schema.id > schema.id {
            return Err(invalid());
        }
        append_binding_audit::validate_member(original.schema.id, file, entry, source)
            .map_err(|_| invalid())?;
        if rows.files[..ordinal].iter().any(|previous| {
            previous.entry_index == file.entry_index
                || previous.member == file.member
                || previous.relative_path == file.relative_path
                || (previous.witness.device == file.witness.device
                    && previous.witness.inode == file.witness.inode)
        }) {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn validate_dv<E>(
    pk: &Bindings,
    source: &FrozenTableInput,
    inspection: &Inspection,
    work: &mut super::pk_cache::Work,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), super::pk_cache::Error<E>> {
    use prisena_paimon::{deletion_association::IndexRole, manifest::FileKind};
    let invalid = || super::pk_cache::Error::Invalid("DV cached binding coherence");
    work.charge(64, check)?;

    if pk.base.files.len() > 16
        || pk.dv_payload_count > 16
        || pk.dv_payloads[pk.dv_payload_count..]
            .iter()
            .any(Option::is_some)
        || pk.dv_ranges[pk.base.files.len()..]
            .iter()
            .any(Option::is_some)
    {
        return Err(invalid());
    }
    if !pk.dv_enabled {
        return if pk.dv_payload_count == 0
            && pk.dv_ranges.iter().all(Option::is_none)
            && pk.dv_role == IndexRole::KnownAbsent
        {
            Ok(())
        } else {
            Err(invalid())
        };
    }
    if !inspection.schema().partition_keys.is_empty()
        || pk.user_sequence.is_some()
        || pk.group_count != 1
    {
        return Err(invalid());
    }
    let declared = inspection
        .snapshot
        .as_ref()
        .and_then(|s| s.index_manifest.as_ref())
        .is_some();
    if declared != (pk.dv_role == IndexRole::Complete)
        || (declared && inspection.indexes.len() != 1)
        || (!declared && !inspection.indexes.is_empty())
    {
        return Err(invalid());
    }
    let indexes = inspection
        .indexes
        .first()
        .map(|x| x.entries.as_slice())
        .unwrap_or_default();
    if indexes.len() != pk.dv_payload_count {
        return Err(invalid());
    }
    for ordinal in 0..pk.dv_payload_count {
        work.charge(8, check)?;

        let payload = pk.dv_payloads[ordinal].as_ref().ok_or_else(invalid)?;
        let metadata = indexes.get(payload.index_record).ok_or_else(invalid)?;
        if payload.relative_path.len() > 261
            || metadata.partition.len() > 65536
            || metadata.file_name.len() > 255
        {
            return Err(invalid());
        }
        work.charge(
            payload.relative_path.len()
                + metadata.file_name.len()
                + metadata.index_type.len()
                + 128,
            check,
        )?;
        if payload.index_record != ordinal
            || metadata.version != 1
            || metadata.kind != FileKind::Add
            || metadata.index_type != "DELETION_VECTORS"
            || metadata.external_path.is_some()
            || metadata.global_index.is_some()
            || metadata.file_size < 1
            || payload.declared_size != metadata.file_size as u64
            || payload.witness.length != payload.declared_size
            || source.member_path(payload.member).map_err(|_| invalid())?
                != Path::new(&payload.relative_path)
            || source
                .member_witness(payload.member)
                .map_err(|_| invalid())?
                != payload.witness
            || payload.relative_path.strip_prefix("index/") != Some(metadata.file_name.as_str())
        {
            return Err(invalid());
        }
        let ranges = metadata
            .deletion_vector_ranges
            .as_deref()
            .ok_or_else(invalid)?;
        if ranges.len() > 16 {
            return Err(invalid());
        }
        if metadata.row_count != ranges.len() as i64 {
            return Err(invalid());
        }
        let probes = inspection.members.len() + pk.base.files.len() + ordinal;
        work.charge(
            probes.checked_mul(2 * 4096 + 32).ok_or_else(invalid)?,
            check,
        )?;
        if inspection.members.iter().any(|m| {
            m.relative == payload.relative_path
                || (m.witness.device == payload.witness.device
                    && m.witness.inode == payload.witness.inode)
        }) || pk.base.files.iter().any(|f| {
            f.member == payload.member
                || f.relative_path == payload.relative_path
                || (f.witness.device == payload.witness.device
                    && f.witness.inode == payload.witness.inode)
        }) || pk.dv_payloads[..ordinal].iter().flatten().any(|p| {
            p.member == payload.member
                || p.relative_path == payload.relative_path
                || (p.witness.device == payload.witness.device
                    && p.witness.inode == payload.witness.inode)
        }) {
            return Err(invalid());
        }
        for (range_ordinal, range) in ranges.iter().enumerate() {
            work.charge(8, check)?;

            let range = range.as_ref().ok_or_else(invalid)?;
            if range.data_file_name.len() > 255 {
                return Err(invalid());
            }
            let mut matches = 0;
            for (file, binding) in pk.base.files.iter().enumerate() {
                work.charge(8, check)?;

                let data = inspection
                    .entries
                    .get(binding.entry_index)
                    .ok_or_else(invalid)?;
                if data.partition.len() > 65536 || data.file.file_name.len() > 255 {
                    return Err(invalid());
                }
                work.charge(
                    metadata.partition.len()
                        + data.partition.len()
                        + range.data_file_name.len()
                        + data.file.file_name.len()
                        + 32,
                    check,
                )?;
                if data.file.level == 0 || data.file.schema_id != pk.base.schema_id {
                    return Err(invalid());
                }
                if metadata.bucket == data.bucket
                    && metadata.partition == data.partition
                    && range.data_file_name == data.file.file_name
                {
                    matches += 1;
                    let selected = pk.dv_ranges[file].ok_or_else(invalid)?;
                    if selected.payload != ordinal
                        || selected.range_ordinal != range_ordinal
                        || selected.file_entry != binding.entry_index
                        || range.offset < 1
                        || selected.offset != range.offset as u64
                        || range.length < 4
                        || selected.declared_body_bytes != range.length as u64
                        || range.cardinality.and_then(|n| u64::try_from(n).ok())
                            != Some(selected.declared_cardinality)
                    {
                        return Err(invalid());
                    }
                }
            }
            if matches != 1 {
                return Err(invalid());
            }
        }
    }
    for (file, binding) in pk.base.files.iter().enumerate() {
        work.charge(8, check)?;
        let data = inspection
            .entries
            .get(binding.entry_index)
            .ok_or_else(invalid)?;
        if data.file.level == 0 || data.file.schema_id != pk.base.schema_id {
            return Err(invalid());
        }
        if let Some(range) = pk.dv_ranges[file] {
            if range.payload >= pk.dv_payload_count {
                return Err(invalid());
            }
            let payload = pk.dv_payloads[range.payload].as_ref().ok_or_else(invalid)?;
            if indexes
                .get(payload.index_record)
                .ok_or_else(invalid)?
                .deletion_vector_ranges
                .as_ref()
                .and_then(|r| r.get(range.range_ordinal))
                .and_then(Option::as_ref)
                .is_none()
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}
