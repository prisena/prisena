//! Finite ordinary-append profile and selected relative data-member recipe.
//!
//! Input is the exact selected schema and ALL base+delta records. This module
//! reconciles those records itself: a caller cannot supply an incomplete active
//! index set. Capture completeness and original source ownership remain the
//! caller's obligation. No paths are opened and no physical/row/P-W authority is
//! granted. Unknown profiles remain successful metadata-only refusals.
//!
//! Prepay `working_storage_bytes()` and the maximum requested recipe storage
//! before entry. The former covers the existing 1MiB reconciliation request and
//! the gated fixed composition/partition workspace, not machine stack or RSS.
//! All complete file paths, types, geometry and aggregate output/work quotes
//! precede this module's owned Vec/String constructors. Reconciliation's paid
//! temporary vectors are separate. Rendering writes directly into prepaid final
//! String capacity, without a temporary Partition or an extra path allocation.

use crate::json::{LogicalType, Schema, SchemaField, Snapshot};
use crate::manifest::{self, ManifestEntry, ManifestError, ManifestLimits};
use crate::normalize::IndexManifestEntry;
use crate::partition;
use std::{fmt, fmt::Write as _, mem::size_of};

const MAX_FILES: usize = 16;
const MAX_COLUMNS: usize = 32;
const FIXED_WORKSPACE_BYTES: usize = 4096;
const RECONCILE_SCRATCH_BYTES: usize = 1024 * 1024;

pub struct AppendInput<'a> {
    pub schema: &'a Schema,
    pub snapshot: Option<&'a Snapshot>,
    /// Every selected base+delta entry, without a caller-selected active subset.
    pub entries: &'a [ManifestEntry],
    /// Declared-but-empty is not the same as an absent role.
    pub indexes: Option<&'a [IndexManifestEntry]>,
    pub changelog: Option<&'a [ManifestEntry]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppendLimits {
    pub max_files: usize,
    pub max_columns: usize,
    pub max_partition_keys: usize,
    pub max_name_bytes: usize,
    pub max_component_bytes: usize,
    pub max_path_bytes: usize,
    pub max_output_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for AppendLimits {
    fn default() -> Self {
        Self {
            max_files: MAX_FILES,
            max_columns: MAX_COLUMNS,
            max_partition_keys: 30,
            max_name_bytes: 255,
            max_component_bytes: 255,
            max_path_bytes: 4096,
            max_output_bytes: 256 * 1024,
            max_work_steps: 32 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarKind {
    Boolean,
    Int,
    BigInt,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnRef<'a> {
    pub field_index: usize,
    pub field: &'a SchemaField,
    pub kind: ScalarKind,
    pub nullable: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub struct FileRecipe {
    /// Index into the caller-owned complete input slice, not a copied identity.
    pub entry_index: usize,
    pub relative_path: String,
    pub declared_size: u64,
    /// -1 remains unknown; it never becomes a synthetic zero or SQL COUNT.
    pub declared_rows: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub struct AppendRecipe<'a> {
    pub schema_id: i64,
    /// None is a real schema-only table, never an invented Snapshot0.
    pub snapshot_id: Option<i64>,
    pub columns: Vec<ColumnRef<'a>>,
    pub files: Vec<FileRecipe>,
    /// Inline recipe plus exact requested Vec/String capacities. Borrowed
    /// metadata, temporary reconciliation and allocator controls are separate.
    pub requested_storage_bytes: usize,
    /// Deterministic charged policy, not a CPU instruction/timing measurement.
    pub charged_work_steps: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppendRefusal {
    Version,
    PrimaryKey,
    Options,
    LogicalType,
    SnapshotFeature,
    IndexOrChangelog,
    Deletes,
    FileFeature,
    SchemaEvolution,
    FileLayout,
    Partition(&'static str),
}

#[derive(Debug, PartialEq)]
pub enum AppendAdmission<'a> {
    Unsupported(AppendRefusal),
    Append(AppendRecipe<'a>),
}

#[derive(Debug, Eq, PartialEq)]
pub enum AppendError<E> {
    Interrupted(E),
    Invalid(&'static str),
    Limit(&'static str),
    Manifest(ManifestError<E>),
    Partition(partition::Error<E>),
    Allocation,
    WorkspaceLayout,
}
impl<E> fmt::Display for AppendError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon append recipe interrupted"),
            Self::Invalid(reason) => write!(f, "Invalid Paimon append recipe: {reason}"),
            Self::Limit(axis) => write!(f, "Paimon append recipe limit exceeded: {axis}"),
            Self::Manifest(_) => f.write_str("Paimon append manifest reconciliation refused"),
            Self::Partition(_) => f.write_str("Paimon append partition protocol refused"),
            Self::Allocation => f.write_str("Cannot allocate admitted Paimon append recipe"),
            Self::WorkspaceLayout => f.write_str("Unadmitted Paimon append workspace Layout"),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for AppendError<E> {}

struct Budget<F> {
    remaining: u64,
    checkpoint: F,
}
impl<F> Budget<F> {
    fn charge<E>(&mut self, work: u64) -> Result<(), AppendError<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(AppendError::Interrupted)?;
        self.remaining = self
            .remaining
            .checked_sub(work)
            .ok_or(AppendError::Limit("work"))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct FilePlan {
    entry_index: usize,
    path_bytes: usize,
    render_work: u64,
}
struct Plan<'a> {
    columns: [Option<ColumnRef<'a>>; MAX_COLUMNS],
    files: [FilePlan; MAX_FILES],
}

/// Existing reconciler request plus the gated fixed composition and partition
/// workspace. Source/caller containers, owning errors and native stack controls
/// are not observable through this leaf quote and need original caller payment.
pub fn working_storage_bytes() -> usize {
    RECONCILE_SCRATCH_BYTES + FIXED_WORKSPACE_BYTES
}
fn fixed_workspace_bytes() -> usize {
    size_of::<Plan<'static>>() + partition::working_storage_bytes()
}
fn reconciliation_workspace_bytes() -> usize {
    // Two merge-sort index arrays plus the resulting active-index array can
    // overlap. Four limitation slots and the result/control shells are small
    // additional requests, independently gated inside the 1MiB envelope.
    // Opaque caller checkpoint captures and native machine-stack frames remain
    // outside this source-level quote.
    3 * ManifestLimits::default().max_entries * size_of::<usize>()
        + 4 * size_of::<manifest::RowSourceLimitation>()
        + size_of::<manifest::SnapshotFiles>()
        + size_of::<AppendInput<'static>>()
        + size_of::<AppendLimits>()
        + size_of::<partition::Limits>()
        + size_of::<partition::Options<'static>>()
        + size_of::<[usize; 8]>()
}

fn policy<E>(limits: AppendLimits) -> Result<(), AppendError<E>> {
    let hard = AppendLimits::default();
    if limits.max_files > hard.max_files
        || limits.max_columns > hard.max_columns
        || limits.max_partition_keys > hard.max_partition_keys
        || limits.max_name_bytes > hard.max_name_bytes
        || limits.max_component_bytes > hard.max_component_bytes
        || limits.max_path_bytes > hard.max_path_bytes
        || limits.max_output_bytes > hard.max_output_bytes
        || limits.max_work_steps > hard.max_work_steps
    {
        return Err(AppendError::Limit("policy"));
    }
    if fixed_workspace_bytes() > FIXED_WORKSPACE_BYTES
        || reconciliation_workspace_bytes() > RECONCILE_SCRATCH_BYTES
    {
        return Err(AppendError::WorkspaceLayout);
    }
    Ok(())
}

fn partition_limits(limits: AppendLimits, work: u64) -> partition::Limits {
    partition::Limits {
        max_schema_fields: limits.max_columns,
        max_fields: limits.max_partition_keys,
        max_name_bytes: limits.max_name_bytes,
        max_component_bytes: limits.max_component_bytes,
        max_path_bytes: limits.max_path_bytes,
        max_work_steps: work.min(partition::Limits::default().max_work_steps),
        ..partition::Limits::default()
    }
}

fn selected_options(schema: &Schema) -> Option<partition::Options<'_>> {
    if schema.options.len() > 6
        || schema.options.get("file.format").map(String::as_str) != Some("parquet")
        || schema.options.get("file.compression").map(String::as_str) != Some("uncompressed")
        || schema.options.get("write-only").map(String::as_str) != Some("true")
    {
        return None;
    }
    let mut options = partition::Options::default();
    for (key, value) in &schema.options {
        if key.len() > 255 || value.len() > 8192 {
            return None;
        }
        match key.as_str() {
            "file.format" | "file.compression" | "write-only" => {}
            "partition.default-name" if !value.is_empty() => options.default_name = value,
            "partition.legacy-name" if value == "true" => options.legacy_name = true,
            "partition.legacy-name" if value == "false" => options.legacy_name = false,
            "format-table.partition-path-only-value" if value == "false" => {}
            _ => return None,
        }
    }
    Some(options)
}

fn logical_type(field: &SchemaField) -> Option<(ScalarKind, bool)> {
    let LogicalType::Scalar(text) = &field.logical_type else {
        return None;
    };
    let (text, nullable) = text
        .strip_suffix(" NOT NULL")
        .map_or((text.as_str(), true), |text| (text, false));
    let kind = match text {
        "BOOLEAN" => ScalarKind::Boolean,
        "INT" => ScalarKind::Int,
        "BIGINT" => ScalarKind::BigInt,
        "STRING" => ScalarKind::String,
        _ => return None,
    };
    Some((kind, nullable))
}

fn decimal_bytes(mut number: u32) -> usize {
    let mut length = 1;
    while number >= 10 {
        number /= 10;
        length += 1;
    }
    length
}
fn basename(name: &str) -> bool {
    name.len() > ".parquet".len()
        && name.ends_with(".parquet")
        && name.is_ascii()
        && !name
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b'/' | b'\\' | b':'))
}
fn manifest_error<E>(error: ManifestError<E>) -> AppendError<E> {
    match error {
        ManifestError::Interrupted(cause) => AppendError::Interrupted(cause),
        other => AppendError::Manifest(other),
    }
}
fn partition_error<E>(error: partition::Error<E>) -> AppendError<E> {
    match error {
        partition::Error::Interrupted(cause) => AppendError::Interrupted(cause),
        other => AppendError::Partition(other),
    }
}

/// Classify and build a complete finite ordinary append recipe. Unsupported
/// row semantics do not invalidate retained metadata. Errors publish no recipe.
pub fn plan_append<'a, E, F>(
    input: AppendInput<'a>,
    limits: AppendLimits,
    checkpoint: F,
) -> Result<AppendAdmission<'a>, AppendError<E>>
where
    F: FnMut() -> Result<(), E>,
{
    policy(limits)?;
    let mut budget = Budget {
        remaining: limits.max_work_steps,
        checkpoint,
    };
    budget.charge(1)?;
    let schema = input.schema;
    if schema.id < 0 || schema.highest_field_id < 0 || schema.fields.is_empty() {
        return Err(AppendError::Invalid("selected Schema"));
    }
    if schema.fields.len() > limits.max_columns
        || schema.partition_keys.len() > limits.max_partition_keys
    {
        return Err(AppendError::Limit("columns/partition keys"));
    }
    if schema.version != 3 {
        return Ok(AppendAdmission::Unsupported(AppendRefusal::Version));
    }
    if !schema.primary_keys.is_empty() {
        return Ok(AppendAdmission::Unsupported(AppendRefusal::PrimaryKey));
    }
    let Some(options) = selected_options(schema) else {
        return Ok(AppendAdmission::Unsupported(AppendRefusal::Options));
    };
    budget.charge(
        schema
            .options
            .iter()
            .map(|(k, v)| (k.len() + v.len() + 1) as u64)
            .sum(),
    )?;
    let mut plan = Plan {
        columns: [None; MAX_COLUMNS],
        files: [FilePlan::default(); MAX_FILES],
    };
    for (index, field) in schema.fields.iter().enumerate() {
        if field.name.len() > limits.max_name_bytes {
            return Err(AppendError::Limit("name bytes"));
        }
        if field.id < 0
            || field.id > schema.highest_field_id
            || field.name.is_empty()
            || field.name.chars().any(char::is_control)
        {
            return Err(AppendError::Invalid("column declaration"));
        }
        for previous in &schema.fields[..index] {
            budget.charge(field.name.len().max(previous.name.len()) as u64 + 1)?;
            if previous.id == field.id || previous.name == field.name {
                return Err(AppendError::Invalid("duplicate column identity"));
            }
        }
        let Some((kind, nullable)) = logical_type(field) else {
            return Ok(AppendAdmission::Unsupported(AppendRefusal::LogicalType));
        };
        plan.columns[index] = Some(ColumnRef {
            field_index: index,
            field,
            kind,
            nullable,
        });
    }
    for (index, key) in schema.partition_keys.iter().enumerate() {
        if key.len() > limits.max_name_bytes {
            return Err(AppendError::Limit("name bytes"));
        }
        budget.charge((key.len() + 1) as u64 * (schema.fields.len() + index + 1) as u64)?;
        if !schema.fields.iter().any(|f| f.name == *key)
            || schema.partition_keys[..index].contains(key)
        {
            return Err(AppendError::Invalid("partition key declaration"));
        }
    }
    match input.snapshot {
        None if !input.entries.is_empty()
            || input.indexes.is_some()
            || input.changelog.is_some() =>
        {
            return Err(AppendError::Invalid(
                "no Snapshot has selected metadata roles",
            ));
        }
        Some(snapshot) => {
            if snapshot.id <= 0 || snapshot.schema_id != schema.id {
                return Err(AppendError::Invalid("selected Snapshot/Schema ID"));
            }
            if snapshot.version != 3 {
                return Ok(AppendAdmission::Unsupported(AppendRefusal::Version));
            }
            if snapshot.index_manifest.is_some()
                || snapshot.changelog_manifest_list.is_some()
                || input.indexes.is_some()
                || input.changelog.is_some()
            {
                return Ok(AppendAdmission::Unsupported(
                    AppendRefusal::IndexOrChangelog,
                ));
            }
            // The official non-row-tracking writer still declares nextRowId=0.
            // Positive row IDs or active per-file row IDs remain unadmitted.
            if snapshot.commit_kind != "APPEND"
                || snapshot.next_row_id.is_some_and(|n| n != 0)
                || snapshot.statistics.is_some()
                || !snapshot.properties.is_empty()
                || !snapshot.log_offsets.is_empty()
            {
                return Ok(AppendAdmission::Unsupported(AppendRefusal::SnapshotFeature));
            }
        }
        None => {}
    }
    let reconciled = manifest::reconcile(
        input.entries,
        ManifestLimits {
            max_output_bytes: RECONCILE_SCRATCH_BYTES,
            max_work_steps: budget.remaining,
            ..ManifestLimits::default()
        },
        &mut budget.checkpoint,
    )
    .map_err(manifest_error)?;
    budget.charge(reconciled.work_steps)?;
    if reconciled.observed_deletes != 0 {
        return Ok(AppendAdmission::Unsupported(AppendRefusal::Deletes));
    }
    if !reconciled.row_limitations.is_empty() {
        return Ok(AppendAdmission::Unsupported(AppendRefusal::FileFeature));
    }
    if reconciled.active_indices.len() > limits.max_files {
        return Err(AppendError::Limit("files"));
    }
    let file_count = reconciled.active_indices.len();
    let mut requested = size_of::<AppendRecipe<'_>>()
        .checked_add(schema.fields.len() * size_of::<ColumnRef<'_>>())
        .and_then(|n| n.checked_add(file_count * size_of::<FileRecipe>()))
        .ok_or(AppendError::Limit("output bytes"))?;
    for (ordinal, &entry_index) in reconciled.active_indices.iter().enumerate() {
        budget.charge(1)?;
        let entry = &input.entries[entry_index];
        let file = &entry.file;
        if file.schema_id != schema.id {
            return Ok(AppendAdmission::Unsupported(AppendRefusal::SchemaEvolution));
        }
        if !file.extra_files.is_empty()
            || file.embedded_index.is_some()
            || file.delete_row_count.is_some_and(|n| n != 0)
            || file.first_row_id.is_some()
            || file.write_cols.is_some()
            || file.write_cols_sequences.is_some()
            || file.external_path.is_some()
            || file.file_source.is_some_and(|n| n != 0 && n != 1)
        {
            return Ok(AppendAdmission::Unsupported(AppendRefusal::FileFeature));
        }
        if entry.bucket < 0 || !basename(&file.file_name) {
            return Ok(AppendAdmission::Unsupported(AppendRefusal::FileLayout));
        }
        if file.file_name.len() > limits.max_name_bytes {
            return Err(AppendError::Limit("name bytes"));
        }
        if file.file_size < 12 {
            return Err(AppendError::Invalid("Parquet declared size"));
        }
        let bucket_bytes = "bucket-".len() + decimal_bytes(entry.bucket as u32);
        if bucket_bytes > limits.max_component_bytes
            || file.file_name.len() > limits.max_component_bytes
        {
            return Err(AppendError::Limit("component bytes"));
        }
        let measured = match partition::measure(
            schema,
            &entry.partition,
            options,
            partition_limits(limits, budget.remaining),
            &mut budget.checkpoint,
        ) {
            Err(partition::Error::Unsupported(reason)) => {
                return Ok(AppendAdmission::Unsupported(AppendRefusal::Partition(
                    reason,
                )));
            }
            other => other.map_err(partition_error)?,
        };
        budget.charge(measured.work_steps())?;
        // A later render repeats preflight and writes the path. Shared code
        // bounds it by two preflights plus two steps; charge it globally NOW,
        // before constructing any owned output, rather than resetting policy.
        let render_work = measured
            .work_steps()
            .checked_mul(2)
            .and_then(|n| n.checked_add(2))
            .ok_or(AppendError::Limit("work"))?;
        if render_work > partition::Limits::default().max_work_steps {
            return Err(AppendError::Limit("partition render work"));
        }
        budget.charge(render_work)?;
        let path_bytes = measured
            .path_bytes()
            .checked_add(bucket_bytes + 1)
            .and_then(|n| n.checked_add(file.file_name.len()))
            .ok_or(AppendError::Limit("path bytes"))?;
        if path_bytes > limits.max_path_bytes {
            return Err(AppendError::Limit("path bytes"));
        }
        requested = requested
            .checked_add(path_bytes)
            .ok_or(AppendError::Limit("output bytes"))?;
        plan.files[ordinal] = FilePlan {
            entry_index,
            path_bytes,
            render_work,
        };
    }
    // Pairwise path comparisons after rendering inspect at most this fixed
    // bounded cross product. They cannot be bypassed by raw identity variants.
    budget.charge((file_count * file_count * limits.max_path_bytes) as u64)?;
    if requested > limits.max_output_bytes {
        return Err(AppendError::Limit("output bytes"));
    }
    let mut columns = Vec::new();
    columns
        .try_reserve_exact(schema.fields.len())
        .map_err(|_| AppendError::Allocation)?;
    let mut files = Vec::new();
    files
        .try_reserve_exact(file_count)
        .map_err(|_| AppendError::Allocation)?;
    if columns.capacity() != schema.fields.len() || files.capacity() != file_count {
        return Err(AppendError::Allocation);
    }
    for column in &plan.columns[..schema.fields.len()] {
        columns.push(column.ok_or(AppendError::Invalid("column quote disagreement"))?);
    }
    for file_plan in &plan.files[..file_count] {
        (budget.checkpoint)().map_err(AppendError::Interrupted)?;
        let entry = &input.entries[file_plan.entry_index];
        let mut relative_path = String::new();
        relative_path
            .try_reserve_exact(file_plan.path_bytes)
            .map_err(|_| AppendError::Allocation)?;
        if relative_path.capacity() != file_plan.path_bytes {
            return Err(AppendError::Allocation);
        }
        partition::render_path_into(
            schema,
            &entry.partition,
            options,
            partition_limits(limits, file_plan.render_work),
            &mut relative_path,
            &mut budget.checkpoint,
        )
        .map_err(partition_error)?;
        write!(
            &mut relative_path,
            "bucket-{}/{}",
            entry.bucket, entry.file.file_name
        )
        .map_err(|_| AppendError::Invalid("path rendering"))?;
        if relative_path.len() != file_plan.path_bytes {
            return Err(AppendError::Invalid("path quote disagreement"));
        }
        if files
            .iter()
            .any(|previous: &FileRecipe| previous.relative_path == relative_path)
        {
            return Err(AppendError::Invalid("aliased relative data path"));
        }
        files.push(FileRecipe {
            entry_index: file_plan.entry_index,
            relative_path,
            declared_size: entry.file.file_size as u64,
            declared_rows: (entry.file.row_count >= 0).then_some(entry.file.row_count as u64),
        });
    }
    (budget.checkpoint)().map_err(AppendError::Interrupted)?;
    Ok(AppendAdmission::Append(AppendRecipe {
        schema_id: schema.id,
        snapshot_id: input.snapshot.map(|s| s.id),
        columns,
        files,
        requested_storage_bytes: requested,
        charged_work_steps: limits.max_work_steps - budget.remaining,
    }))
}

#[cfg(test)]
#[path = "append_tests.rs"]
mod tests;
