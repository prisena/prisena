//! Bounded coherence of retained append bindings and their held input.
//! This reads cached descriptor witnesses only; the actual Required filesystem
//! fence remains owned by the SDK and the current operation. Suffix checks bind
//! the cached path to its entry basename and bucket. The complete partition
//! prefix is the private leaf-recipe constructor's invariant, bound once with
//! the full entry/path into Revision; this walk does not decode BinaryRows or
//! independently re-admit the complete append profile/P-W policy.

use std::path::Path;

use prisena_format_worker_runtime::AdapterFailure;
use prisena_paimon::{append::ScalarKind, json::LogicalType, manifest::FileKind};
use prisena_plugin_sdk::local_table::FrozenTableInput;

use super::{
    append_sources::{DataBinding, RowBindings},
    input::Inspection,
};

fn invalid() -> AdapterFailure {
    AdapterFailure::new("paimonInvalidMetadata", "append-binding-coherence")
}

/// Original Open pays this bounded traversal; Query binding also performs it
/// before giving the logical schema or member IDs to the checked reader.
/// The successful walk creates no containers; fixed framework failures still
/// construct their bounded code/subject strings. Cached identity agreement does
/// not establish a fresh filesystem Revision.
pub(super) fn validate(
    rows: &RowBindings,
    source: &FrozenTableInput,
    inspection: &Inspection,
) -> Result<(), AdapterFailure> {
    let schema = inspection.schema();
    if rows.schema_id != schema.id
        || rows.snapshot_id != inspection.snapshot.as_ref().map(|snapshot| snapshot.id)
        || inspection
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.schema_id != schema.id)
        || rows.columns.len() != schema.fields.len()
        || rows.columns.is_empty()
        || rows.columns.len() > 32
        || rows.files.len() > 16
        // This finite profile rejects every DELETE and duplicate ADD before
        // construction, so unique references must cover every original entry.
        || rows.files.len() != inspection.entries.len()
        || rows.revision != inspection.source_revision
        || !rows.revision.starts_with("rev·paimon-append-held-v1·")
        || rows.revision.len() != "rev·paimon-append-held-v1·".len() + 64
        || (rows.snapshot_id.is_none() && !rows.files.is_empty())
    {
        return Err(invalid());
    }
    validate_columns(rows, schema)?;
    for (ordinal, file) in rows.files.iter().enumerate() {
        let entry = inspection
            .entries
            .get(file.entry_index)
            .ok_or_else(invalid)?;
        validate_member(rows.schema_id, file, entry, source)?;
        if !entry_suffix_matches(&file.relative_path, &entry.file.file_name, entry.bucket) {
            return Err(invalid());
        }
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

pub(super) fn validate_columns(
    rows: &RowBindings,
    schema: &prisena_paimon::json::Schema,
) -> Result<(), AdapterFailure> {
    for (ordinal, column) in rows.columns.iter().enumerate() {
        if column.field_index != ordinal {
            return Err(invalid());
        }
        let field = schema.fields.get(column.field_index).ok_or_else(invalid)?;
        let LogicalType::Scalar(logical) = &field.logical_type else {
            return Err(invalid());
        };
        let (name, nullable) = logical
            .strip_suffix(" NOT NULL")
            .map_or((logical.as_str(), true), |name| (name, false));
        let expected = match name {
            "BOOLEAN" => ScalarKind::Boolean,
            "INT" => ScalarKind::Int,
            "BIGINT" => ScalarKind::BigInt,
            "STRING" => ScalarKind::String,
            _ => return Err(invalid()),
        };
        if column.kind != expected || column.nullable != nullable {
            return Err(invalid());
        }
    }
    Ok(())
}
pub(super) fn validate_member(
    schema_id: i64,
    file: &DataBinding,
    entry: &prisena_paimon::manifest::ManifestEntry,
    source: &FrozenTableInput,
) -> Result<(), AdapterFailure> {
    let declared_size = u64::try_from(entry.file.file_size).map_err(|_| invalid())?;
    let declared_rows = match entry.file.row_count {
        -1 => None,
        n if n >= 0 => Some(n as u64),
        _ => return Err(invalid()),
    };
    if entry.kind != FileKind::Add
        || entry.file.schema_id != schema_id
        || declared_size != file.declared_size
        || declared_rows != file.declared_rows
        || file.relative_path.len() > 4096
        || source.member_path(file.member)? != Path::new(&file.relative_path)
        || source.member_size(file.member)? != file.declared_size
        || source.member_witness(file.member)? != file.witness
    {
        return Err(invalid());
    }
    Ok(())
}

fn entry_suffix_matches(path: &str, basename: &str, bucket: i32) -> bool {
    let mut parts = path.rsplit('/');
    if parts.next() != Some(basename) || bucket < 0 {
        return false;
    }
    let Some(digits) = parts.next().and_then(|part| part.strip_prefix("bucket-")) else {
        return false;
    };
    !digits.is_empty()
        && digits.len() <= 10
        && (digits.len() == 1 || !digits.starts_with('0'))
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits.parse::<i32>() == Ok(bucket)
}

#[cfg(test)]
#[path = "append_binding_audit_tests.rs"]
mod tests;
