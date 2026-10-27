//! Finite deduplicate PK member recipe; per-file compatibility is a separate mandatory gate.
//!
//! Complete selected base+delta entries are reconciled here. Inputs remain
//! caller-owned and paid; this module opens nothing and grants no source, row,
//! native or P/W authority. Prepay the working and requested output ceilings
//! before entry. All output geometry/work checks precede owned constructors.

use crate::append::{ColumnRef, FileRecipe, ScalarKind};
use crate::json::{LogicalType, Schema, Snapshot};
use crate::manifest::{self, ManifestEntry, ManifestError, ManifestLimits};
use crate::normalize::IndexManifestEntry;
use crate::{deletion_association, field_mapping, partition};
use std::{fmt, mem::size_of};

const FILES: usize = 16;
const COLUMNS: usize = 32;
const SCRATCH: usize = 1024 * 1024;
const FIXED: usize = 4096;
const KEY_BASE: i32 = 1_073_741_823;
// Lowest reserved non-key system ID is ROW_ID (Integer.MAX_VALUE-5).
const RESERVED_SYSTEM_ID: i32 = 2_147_483_642;

pub struct Input<'a> {
    pub schema: &'a Schema,
    /// Complete captured selected role. None requires genuinely absent
    /// Snapshot/index/changelog roles; empty entries are not absence evidence.
    pub snapshot: Option<&'a Snapshot>,
    /// Every selected base AND delta record, not an active subset.
    pub entries: &'a [ManifestEntry],
    /// Absent, declared empty and unknown roles are not interchangeable.
    pub indexes: Option<&'a [IndexManifestEntry]>,
    pub changelog: Option<&'a [ManifestEntry]>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_files: usize,
    pub max_columns: usize,
    pub max_name_bytes: usize,
    pub max_path_bytes: usize,
    pub max_output_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_files: FILES,
            max_columns: COLUMNS,
            max_name_bytes: 255,
            max_path_bytes: 4096,
            max_output_bytes: 256 * 1024,
            max_work_steps: 128 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    NoSnapshot,
    Version,
    Key,
    Partition,
    Options,
    LogicalType,
    SnapshotFeature,
    IndexOrChangelog,
    FileFeature,
    SchemaEvolution,
    FileLayout,
    DeletionVectors(&'static str),
}
#[derive(Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the bounded recipe inline under its existing requested-storage quote and fallible allocation contract."
)]
pub enum Admission<'a> {
    Unsupported(Refusal),
    PrimaryKey(Recipe<'a>),
}
#[derive(Debug, PartialEq)]
pub struct Recipe<'a> {
    pub schema_id: i64,
    /// None is a captured schema-only table, never a fabricated Snapshot 0.
    pub snapshot_id: Option<i64>,
    /// Index in the complete selected Schema, not a physical ordinal.
    pub key_field_index: usize,
    pub stored_key_field_id: i32,
    pub columns: Vec<ColumnRef<'a>>,
    pub files: Vec<FileRecipe>,
    /// Conditional metadata association only. Native Open must mint every
    /// payload member; Query must still prove actual version/prefix/CRC/EOF.
    pub dv_enabled: bool,
    pub dv_role: deletion_association::IndexRole,
    pub dv_payload_count: usize,
    pub dv_payloads: [Option<deletion_association::Payload<'a>>; FILES],
    pub dv_ranges: [Option<deletion_association::Range>; FILES],
    /// Requested owned result capacity; borrowed inputs/working are separate.
    pub requested_storage_bytes: usize,
    /// Charged policy, not measured CPU or physical/logical row totals.
    pub charged_work_steps: u64,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Limit(&'static str),
    Manifest(ManifestError<E>),
    Partition(partition::Error<E>),
    Allocation,
    WorkspaceLayout,
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon PK recipe interrupted"),
            Self::Invalid(axis) => write!(f, "Invalid Paimon PK recipe: {axis}"),
            Self::Limit(axis) => write!(f, "Paimon PK recipe limit exceeded: {axis}"),
            Self::Manifest(_) => f.write_str("Paimon PK manifest reconciliation refused"),
            Self::Partition(_) => f.write_str("Paimon PK partition protocol refused"),
            Self::Allocation => f.write_str("Cannot allocate admitted Paimon PK recipe"),
            Self::WorkspaceLayout => f.write_str("Unadmitted Paimon PK recipe Layout"),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for Error<E> {}

#[derive(Clone, Copy, Default)]
struct FilePlan {
    entry: usize,
    path_bytes: usize,
    render_work: u64,
}
struct Plan<'a> {
    columns: [Option<ColumnRef<'a>>; COLUMNS],
    files: [FilePlan; FILES],
}
/// Prior shared reconciliation request and fixed composition/partition workspace;
/// not caller inputs, native stack/RSS or a new reservation/payment token.
pub fn working_storage_bytes() -> usize {
    SCRATCH
        + FIXED
        + field_mapping::working_storage_bytes()
        + deletion_association::working_storage_bytes()
        + size_of::<(
            bool,
            deletion_association::IndexRole,
            usize,
            [Option<deletion_association::Payload<'_>>; FILES],
            [Option<deletion_association::Range>; FILES],
        )>()
}
struct Budget<F> {
    left: u64,
    checkpoint: F,
}
impl<F> Budget<F> {
    fn charge<E>(&mut self, steps: u64) -> Result<(), Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(Error::Interrupted)?;
        self.left = self.left.checked_sub(steps).ok_or(Error::Limit("work"))?;
        Ok(())
    }
}
fn scalar(field: &crate::json::SchemaField) -> Option<(ScalarKind, bool)> {
    let LogicalType::Scalar(text) = &field.logical_type else {
        return None;
    };
    let (text, nullable) = text
        .strip_suffix(" NOT NULL")
        .map_or((text.as_str(), true), |t| (t, false));
    Some((
        match text {
            "BOOLEAN" => ScalarKind::Boolean,
            "INT" => ScalarKind::Int,
            "BIGINT" => ScalarKind::BigInt,
            "STRING" => ScalarKind::String,
            _ => return None,
        },
        nullable,
    ))
}
fn options(schema: &Schema) -> bool {
    const OBSERVED: [(&str, &str); 5] = [
        ("bucket", "1"),
        ("file.format", "parquet"),
        ("file.compression", "uncompressed"),
        ("write-only", "true"),
        ("merge-engine", "deduplicate"),
    ];
    let sequence = match (
        schema.options.get("sequence.field"),
        schema.options.get("sequence.field.sort-order"),
    ) {
        (None, None) => 0,
        (Some(name), Some(direction))
            if !name.is_empty()
                && name.len() <= 255
                && matches!(direction.as_str(), "ascending" | "descending") =>
        {
            2
        }
        _ => return false,
    };
    schema.options.len() == OBSERVED.len() + sequence
        && OBSERVED
            .iter()
            .all(|(key, value)| schema.options.get(*key).map(String::as_str) == Some(*value))
}
fn basename(name: &str) -> bool {
    name.len() > ".parquet".len()
        && name.ends_with(".parquet")
        && name.is_ascii()
        && !name
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b'/' | b'\\' | b':'))
}
fn manifest_error<E>(cause: ManifestError<E>) -> Error<E> {
    match cause {
        ManifestError::Interrupted(cause) => Error::Interrupted(cause),
        other => Error::Manifest(other),
    }
}
fn partition_error<E>(cause: partition::Error<E>) -> Error<E> {
    match cause {
        partition::Error::Interrupted(cause) => Error::Interrupted(cause),
        other => Error::Partition(other),
    }
}

/// Finite private native prerequisite under the existing exact PK/type/options
/// policy. A selected Snapshot keeps its original validation; genuinely absent
/// Snapshot metadata produces a distinct None recipe after complete empty-role
/// checks. The caller owns capture completeness and original P/W funding.
/// Unsupported semantics retain metadata; malformed admitted input is an error.
pub fn plan_primary_key<'a, E, F: FnMut() -> Result<(), E>>(
    input: Input<'a>,
    limits: Limits,
    checkpoint: F,
) -> Result<Admission<'a>, Error<E>> {
    let hard = Limits::default();
    if limits.max_files > hard.max_files
        || limits.max_columns > hard.max_columns
        || limits.max_name_bytes > hard.max_name_bytes
        || limits.max_path_bytes > hard.max_path_bytes
        || limits.max_output_bytes > hard.max_output_bytes
        || limits.max_work_steps > hard.max_work_steps
    {
        return Err(Error::Limit("policy"));
    }
    if size_of::<Plan<'_>>() + partition::working_storage_bytes() > FIXED {
        return Err(Error::WorkspaceLayout);
    }
    let mut budget = Budget {
        left: limits.max_work_steps,
        checkpoint,
    };
    budget.charge(1)?;
    let schema = input.schema;
    if schema.id < 0 || schema.highest_field_id < 0 || schema.fields.is_empty() {
        return Err(Error::Invalid("selected Schema"));
    }
    if schema.version != 3 {
        return Ok(Admission::Unsupported(Refusal::Version));
    }
    if schema.fields.len() > limits.max_columns {
        return Err(Error::Limit("columns"));
    }
    if schema.options.len() > 7 {
        return Ok(Admission::Unsupported(Refusal::Options));
    }
    for (key, value) in &schema.options {
        if key.len() > 255 || value.len() > 8192 {
            return Err(Error::Limit("option bytes"));
        }
        budget.charge((key.len() + value.len() + 1) as u64)?;
    }
    // Presence chooses only a delegation branch; the association owns the
    // complete seven-option DV policy, including the exact true value.
    budget.charge((schema.options.len() * 2 * limits.max_name_bytes) as u64)?;
    let dv_enabled = schema.options.contains_key("deletion-vectors.enabled");
    if !dv_enabled && !options(schema) {
        return Ok(Admission::Unsupported(Refusal::Options));
    }
    let fields = match field_mapping::plan_file_fields(
        schema,
        schema,
        field_mapping::Limits {
            max_columns: limits.max_columns,
            max_name_bytes: limits.max_name_bytes,
            max_work_steps: budget
                .left
                .min(field_mapping::Limits::default().max_work_steps),
            ..Default::default()
        },
        &mut budget.checkpoint,
    ) {
        Ok(fields) => fields,
        Err(field_mapping::Error::Interrupted(cause)) => return Err(Error::Interrupted(cause)),
        Err(field_mapping::Error::Limit(axis)) => return Err(Error::Limit(axis)),
        Err(field_mapping::Error::Invalid(axis)) => return Err(Error::Invalid(axis)),
        Err(field_mapping::Error::Unsupported(_)) => {
            return Ok(Admission::Unsupported(Refusal::Key));
        }
    };
    budget.charge(fields.charged_work_steps())?;
    if dv_enabled && (!schema.partition_keys.is_empty() || fields.user_sequence().is_some()) {
        return Ok(Admission::Unsupported(Refusal::DeletionVectors(
            "unpartitioned internal-sequence profile",
        )));
    }
    let selected_key = fields.key_target();
    let mut plan = Plan {
        columns: [None; COLUMNS],
        files: [FilePlan::default(); FILES],
    };
    let mut key_field_index = None;
    for (index, field) in schema.fields.iter().enumerate() {
        if field.name.len() > limits.max_name_bytes {
            return Err(Error::Limit("name bytes"));
        }
        budget.charge(field.name.len() as u64 + 1)?;
        if field.id < 0
            || field.id > schema.highest_field_id
            || field.id >= KEY_BASE
            || field.name.is_empty()
            || field.name.chars().any(char::is_control)
        {
            return Err(Error::Invalid("column declaration"));
        }
        for previous in &schema.fields[..index] {
            budget.charge((previous.name.len() + field.name.len() + 1) as u64)?;
            if previous.id == field.id || previous.name == field.name {
                return Err(Error::Invalid("duplicate column identity"));
            }
        }
        let Some((kind, nullable)) = scalar(field) else {
            return Ok(Admission::Unsupported(Refusal::LogicalType));
        };
        plan.columns[index] = Some(ColumnRef {
            field_index: index,
            field,
            kind,
            nullable,
        });
        budget.charge(1)?;
        if index == selected_key {
            if kind != ScalarKind::Int || nullable {
                return Ok(Admission::Unsupported(Refusal::Key));
            }
            key_field_index = Some(index);
        }
    }
    let Some(key_field_index) = key_field_index else {
        return Err(Error::Invalid("missing primary-key field"));
    };
    let stored_key_field_id = schema.fields[key_field_index]
        .id
        .checked_add(KEY_BASE)
        .filter(|id| *id < RESERVED_SYSTEM_ID)
        .ok_or(Error::Invalid("stored key field ID"))?;
    let snapshot = input.snapshot;
    if snapshot.is_none() {
        // The caller supplies complete captured roles. Reconciliation of an
        // empty slice alone does not prove the absence of a selected Snapshot.
        budget.charge(4)?;
        if !input.entries.is_empty() || input.indexes.is_some() || input.changelog.is_some() {
            return Err(Error::Invalid("no Snapshot metadata roles"));
        }
    }
    if let Some(snapshot) = snapshot {
        if snapshot.id <= 0 || snapshot.schema_id != schema.id {
            return Err(Error::Invalid("selected Snapshot/Schema ID"));
        }
        if snapshot.version != 3 {
            return Ok(Admission::Unsupported(Refusal::Version));
        }
        if (!dv_enabled && (snapshot.index_manifest.is_some() || input.indexes.is_some()))
            || snapshot.changelog_manifest_list.is_some()
            || input.changelog.is_some()
        {
            return Ok(Admission::Unsupported(Refusal::IndexOrChangelog));
        }
        if !matches!(snapshot.commit_kind.as_str(), "APPEND" | "COMPACT")
            || snapshot.next_row_id.is_some_and(|n| n != 0)
            || snapshot.statistics.is_some()
            || !snapshot.properties.is_empty()
            || !snapshot.log_offsets.is_empty()
        {
            return Ok(Admission::Unsupported(Refusal::SnapshotFeature));
        }
    }
    let reconciled = manifest::reconcile(
        input.entries,
        ManifestLimits {
            max_output_bytes: SCRATCH,
            max_work_steps: budget.left,
            ..ManifestLimits::default()
        },
        &mut budget.checkpoint,
    )
    .map_err(manifest_error)?;
    budget.charge(reconciled.work_steps)?;
    if !reconciled.row_limitations.is_empty() {
        return Ok(Admission::Unsupported(Refusal::FileFeature));
    }
    if reconciled.active_indices.len() > limits.max_files {
        return Err(Error::Limit("files"));
    }
    budget.charge(size_of::<(
        bool,
        deletion_association::IndexRole,
        usize,
        [Option<deletion_association::Payload<'_>>; FILES],
        [Option<deletion_association::Range>; FILES],
    )>() as u64)?;
    let mut dv_role = deletion_association::IndexRole::KnownAbsent;
    let mut dv_payload_count = 0;
    let mut dv_payloads = [None; FILES];
    let mut dv_ranges = [None; FILES];
    if dv_enabled {
        let association = match deletion_association::associate(
            deletion_association::Input {
                schema,
                snapshot,
                entries: input.entries,
                reconciled: &reconciled,
                indexes: input.indexes,
            },
            deletion_association::Limits {
                max_files: limits.max_files,
                max_work_steps: budget
                    .left
                    .min(deletion_association::Limits::default().max_work_steps),
                ..Default::default()
            },
            |steps| budget.charge(steps),
        ) {
            Ok(value) => value,
            Err(deletion_association::Error::Interrupted(cause)) => return Err(cause),
            Err(deletion_association::Error::Invalid(axis)) => return Err(Error::Invalid(axis)),
            Err(deletion_association::Error::Limit(axis)) => return Err(Error::Limit(axis)),
            Err(deletion_association::Error::Unsupported(axis)) => {
                return Ok(Admission::Unsupported(Refusal::DeletionVectors(axis)));
            }
        };
        dv_role = association.role();
        dv_payload_count = association.payload_count();
        // Do not retain a borrow of local SnapshotFiles in the result. Only
        // scalars and an original-input index are copied/reborrowed here.
        for (ordinal, slot) in dv_payloads.iter_mut().enumerate().take(dv_payload_count) {
            budget.charge(size_of::<deletion_association::Payload<'_>>() as u64)?;
            let payload = association
                .payload(ordinal)
                .ok_or(Error::Invalid("DV payload index"))?;
            let metadata = input
                .indexes
                .and_then(|entries| entries.get(payload.index_record))
                .ok_or(Error::Invalid("DV original metadata index"))?;
            *slot = Some(deletion_association::Payload {
                index_record: payload.index_record,
                metadata,
                relative_path_bytes: payload.relative_path_bytes,
            });
        }
        for (ordinal, slot) in dv_ranges
            .iter_mut()
            .enumerate()
            .take(association.active_count())
        {
            budget.charge(size_of::<Option<deletion_association::Range>>() as u64)?;
            *slot = association
                .range_for_file(ordinal)
                .map_err(|_| Error::Invalid("DV active index"))?;
        }
    }
    let count = reconciled.active_indices.len();
    let mut request = size_of::<Recipe<'_>>()
        .checked_add(schema.fields.len() * size_of::<ColumnRef<'_>>())
        .and_then(|n| n.checked_add(count * size_of::<FileRecipe>()))
        .ok_or(Error::Limit("output bytes"))?;
    for (ordinal, &entry_index) in reconciled.active_indices.iter().enumerate() {
        budget.charge(1)?;
        let entry = &input.entries[entry_index];
        let file = &entry.file;
        if file.schema_id < 0 || file.schema_id > schema.id {
            return Err(Error::Invalid("original file Schema ID"));
        }
        if dv_enabled && file.schema_id != schema.id {
            return Ok(Admission::Unsupported(Refusal::DeletionVectors(
                "same original Schema",
            )));
        }
        // Every active original Schema is captured and compatibility-checked by
        // pk_sources before observing any data member. This recipe alone grants
        // no field evolution or physical admission authority.
        if !file.extra_files.is_empty()
            || file.embedded_index.is_some()
            || file.first_row_id.is_some()
            || file.write_cols.is_some()
            || file.write_cols_sequences.is_some()
            || file.external_path.is_some()
            || file.file_source.is_some_and(|n| n != 0 && n != 1)
        {
            return Ok(Admission::Unsupported(Refusal::FileFeature));
        }
        // delete_row_count is preserved declared retract evidence, never a DV
        // instruction or a replacement for decoding physical hidden RowKinds.
        if entry.bucket != 0 || entry.total_buckets != 1 {
            return Ok(Admission::Unsupported(Refusal::FileLayout));
        }
        if file.file_name.len() > limits.max_name_bytes {
            return Err(Error::Limit("name bytes"));
        }
        budget.charge(file.file_name.len() as u64 + 1)?;
        if !basename(&file.file_name) {
            return Ok(Admission::Unsupported(Refusal::FileLayout));
        }
        if file.file_size < 12 {
            return Err(Error::Invalid("Parquet declared size"));
        }
        let measured = partition::measure(
            schema,
            &entry.partition,
            partition::Options::default(),
            partition::Limits {
                max_schema_fields: limits.max_columns,
                max_fields: 30,
                max_work_steps: budget.left.min(partition::Limits::default().max_work_steps),
                ..Default::default()
            },
            &mut budget.checkpoint,
        )
        .map_err(partition_error)?;
        budget.charge(measured.work_steps())?;
        let render_work = measured
            .work_steps()
            .checked_mul(2)
            .and_then(|n| n.checked_add(2))
            .ok_or(Error::Limit("work"))?;
        if render_work > partition::Limits::default().max_work_steps {
            return Err(Error::Limit("partition render work"));
        }
        budget.charge(render_work)?;
        let path_bytes = measured
            .path_bytes()
            .checked_add("bucket-0/".len())
            .and_then(|n| n.checked_add(file.file_name.len()))
            .ok_or(Error::Limit("path bytes"))?;
        if path_bytes > limits.max_path_bytes {
            return Err(Error::Limit("path bytes"));
        }
        request = request
            .checked_add(path_bytes)
            .ok_or(Error::Limit("output bytes"))?;
        budget.charge(path_bytes as u64 + 1)?;
        plan.files[ordinal] = FilePlan {
            entry: entry_index,
            path_bytes,
            render_work,
        };
    }
    budget.charge((count * count * limits.max_path_bytes) as u64)?;
    if request > limits.max_output_bytes {
        return Err(Error::Limit("output bytes"));
    }
    budget.charge((schema.fields.len() + count * 2 + 1) as u64)?;
    let mut columns = Vec::new();
    let mut files = Vec::new();
    columns
        .try_reserve_exact(schema.fields.len())
        .map_err(|_| Error::Allocation)?;
    files
        .try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    if columns.capacity() != schema.fields.len() || files.capacity() != count {
        return Err(Error::Allocation);
    }
    for column in &plan.columns[..schema.fields.len()] {
        columns.push(column.ok_or(Error::Invalid("column quote disagreement"))?);
    }
    for prepared in &plan.files[..count] {
        (budget.checkpoint)().map_err(Error::Interrupted)?;
        let entry = &input.entries[prepared.entry];
        let mut relative_path = String::new();
        relative_path
            .try_reserve_exact(prepared.path_bytes)
            .map_err(|_| Error::Allocation)?;
        if relative_path.capacity() != prepared.path_bytes {
            return Err(Error::Allocation);
        }
        partition::render_path_into(
            schema,
            &entry.partition,
            partition::Options::default(),
            partition::Limits {
                max_schema_fields: limits.max_columns,
                max_fields: 30,
                max_work_steps: prepared.render_work,
                ..Default::default()
            },
            &mut relative_path,
            &mut budget.checkpoint,
        )
        .map_err(partition_error)?;
        relative_path.push_str("bucket-0/");
        relative_path.push_str(&entry.file.file_name);
        if relative_path.len() != prepared.path_bytes {
            return Err(Error::Invalid("path quote disagreement"));
        }
        if files
            .iter()
            .any(|previous: &FileRecipe| previous.relative_path == relative_path)
        {
            return Err(Error::Invalid("aliased relative data path"));
        }
        files.push(FileRecipe {
            entry_index: prepared.entry,
            relative_path,
            declared_size: entry.file.file_size as u64,
            declared_rows: (entry.file.row_count >= 0).then_some(entry.file.row_count as u64),
        });
    }
    (budget.checkpoint)().map_err(Error::Interrupted)?;
    Ok(Admission::PrimaryKey(Recipe {
        schema_id: schema.id,
        snapshot_id: snapshot.map(|snapshot| snapshot.id),
        key_field_index,
        stored_key_field_id,
        columns,
        files,
        dv_enabled,
        dv_role,
        dv_payload_count,
        dv_payloads,
        dv_ranges,
        requested_storage_bytes: request,
        charged_work_steps: limits.max_work_steps - budget.left,
    }))
}

#[cfg(test)]
#[path = "pk_tests.rs"]
mod tests;
