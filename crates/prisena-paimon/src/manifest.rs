//! Typed manifest evidence and bounded batch-Snapshot file reconciliation.
//!
//! Field inventory and identity follow apache/paimon-rust v0.4.0, commit
//! 29727bfe9bffd4a8d775999bc35015547772280c, `spec/manifest_entry.rs`,
//! `spec/data_file.rs`, `spec/manifest_file_meta.rs`, and the batch scan's
//! `merge_manifest_entries`. This is an independent implementation, not the
//! upstream parser/provider. Callers must supply every selected base AND delta
//! manifest record, after their own bounded OCF decoding and source admission.
//! Typed-input validation does not retroactively fund its construction.
//!
//! Results retain indices into caller-owned evidence, never copied identities,
//! native sources, row readers or purported logical row counts. Even an empty
//! `row_limitations` list grants no row, codec, schema-evolution or DV authority.

use std::cmp::Ordering;
use std::fmt;
use std::mem::size_of;

/// Original BinaryRow statistics; the schema-dependent bytes remain opaque.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BinaryTableStats {
    pub min_values: Vec<u8>,
    pub max_values: Vec<u8>,
    /// A null array differs from an explicitly empty array; null items are unknown.
    pub null_counts: Option<Vec<Option<i64>>>,
}

/// The complete current official manifest-list record, including nullable tails.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ManifestListEntry {
    pub version: i32,
    pub file_name: String,
    pub file_size: i64,
    pub num_added_files: i64,
    pub num_deleted_files: i64,
    pub partition_stats: Option<BinaryTableStats>,
    pub schema_id: i64,
    pub min_bucket: Option<i32>,
    pub max_bucket: Option<i32>,
    pub min_level: Option<i32>,
    pub max_level: Option<i32>,
    pub min_row_id: Option<i64>,
    pub max_row_id: Option<i64>,
    pub total_buckets: Option<i32>,
    pub extra_files: Option<Vec<String>>,
}

/// The 21 current `_FILE` fields. Missing optional declarations stay absent.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DataFileMeta {
    pub file_name: String,
    pub file_size: i64,
    /// -1 is the official unknown sentinel; otherwise a physical record count.
    pub row_count: i64,
    pub min_key: Vec<u8>,
    pub max_key: Vec<u8>,
    pub key_stats: Option<BinaryTableStats>,
    pub value_stats: Option<BinaryTableStats>,
    pub min_sequence_number: i64,
    pub max_sequence_number: i64,
    pub schema_id: i64,
    pub level: i32,
    pub extra_files: Vec<String>,
    pub creation_time_millis: Option<i64>,
    pub delete_row_count: Option<i64>,
    pub embedded_index: Option<Vec<u8>>,
    pub file_source: Option<i32>,
    pub value_stats_cols: Option<Vec<String>>,
    /// Preserved declaration only; this module never opens or resolves this path.
    pub external_path: Option<String>,
    pub first_row_id: Option<i64>,
    pub write_cols: Option<Vec<String>>,
    pub write_cols_sequences: Option<Vec<i64>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    Add,
    Delete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestEntry {
    pub version: i32,
    pub kind: FileKind,
    /// The original serialized partition BinaryRow, not a decoded path/value.
    pub partition: Vec<u8>,
    pub bucket: i32,
    pub total_buckets: i32,
    pub file: DataFileMeta,
}

/// All seven official identity fields, borrowed without allocation or rewriting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileIdentity<'a> {
    pub partition: &'a [u8],
    pub bucket: i32,
    pub level: i32,
    pub file_name: &'a str,
    pub extra_files: &'a [String],
    pub embedded_index: Option<&'a [u8]>,
    pub external_path: Option<&'a str>,
}

impl ManifestEntry {
    pub fn identity(&self) -> FileIdentity<'_> {
        FileIdentity {
            partition: &self.partition,
            bucket: self.bucket,
            level: self.file.level,
            file_name: &self.file.file_name,
            extra_files: &self.file.extra_files,
            embedded_index: self.file.embedded_index.as_deref(),
            external_path: self.file.external_path.as_deref(),
        }
    }
}

/// Hard maxima. A request may only narrow these independent axes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManifestLimits {
    pub max_entries: usize,
    pub max_manifest_list_entries: usize,
    /// Typed slice storage plus observed dynamic capacities, not process RSS.
    pub max_total_bytes: usize,
    pub max_field_bytes: usize,
    pub max_collection_items: usize,
    pub max_path_bytes: usize,
    pub max_path_components: usize,
    /// Requested scratch/output index and limitation-vector storage.
    pub max_output_bytes: usize,
    pub max_work_steps: u64,
}

impl Default for ManifestLimits {
    fn default() -> Self {
        Self {
            max_entries: 16_384,
            max_manifest_list_entries: 1_024,
            max_total_bytes: 16 * 1024 * 1024,
            max_field_bytes: 64 * 1024,
            max_collection_items: 4_096,
            max_path_bytes: 4_096,
            max_path_components: 32,
            max_output_bytes: 1024 * 1024,
            max_work_steps: 128 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestLimit {
    Policy,
    Entries,
    ManifestListEntries,
    TotalBytes,
    FieldBytes,
    CollectionItems,
    PathBytes,
    PathComponents,
    OutputBytes,
    Work,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestField {
    Version,
    FileName,
    ExtraFiles,
    FileSize,
    RowCount,
    DeclaredFileCounts,
    SchemaId,
    Bucket,
    Level,
    Bounds,
    Sequence,
    DeleteRowCount,
    NullCount,
    FirstRowId,
    WriteColumns,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ManifestError<E> {
    Interrupted(E),
    Limit(ManifestLimit),
    Invalid {
        record: usize,
        field: ManifestField,
    },
    DuplicateManifest {
        first: usize,
        second: usize,
    },
    /// Same kind and full identity, with the same remaining evidence.
    DuplicateIdentity {
        first: usize,
        second: usize,
        kind: FileKind,
    },
    /// Same kind and full identity, with disagreeing remaining evidence.
    ConflictingIdentity {
        first: usize,
        second: usize,
        kind: FileKind,
    },
    Allocation,
}

impl<E: fmt::Display> fmt::Display for ManifestError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(error) => write!(f, "Paimon manifest interrupted: {error}"),
            Self::Limit(limit) => write!(f, "Paimon manifest limit: {limit:?}"),
            Self::Invalid { record, field } => {
                write!(f, "Paimon manifest record {record}: invalid {field:?}")
            }
            Self::DuplicateManifest { first, second } => write!(
                f,
                "Paimon manifest-list records {first}/{second} repeat one name"
            ),
            Self::DuplicateIdentity {
                first,
                second,
                kind,
            } => write!(
                f,
                "Paimon {kind:?} records {first}/{second} repeat one full identity"
            ),
            Self::ConflictingIdentity {
                first,
                second,
                kind,
            } => write!(
                f,
                "Paimon {kind:?} records {first}/{second} disagree for one full identity"
            ),
            Self::Allocation => write!(f, "Paimon manifest allocation refused"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ManifestError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Interrupted(cause) = self {
            Some(cause)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowSourceLimitation {
    ExternalPath,
    RowTracking,
    DataEvolution,
    UnknownFileSource,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct SnapshotFiles {
    /// Full-identity order; these refer to the original, complete input slice.
    pub active_indices: Vec<usize>,
    pub observed_adds: usize,
    pub observed_deletes: usize,
    pub input_storage_bytes: usize,
    pub work_steps: u64,
    pub row_limitations: Vec<RowSourceLimitation>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ManifestListSummary {
    pub entries: usize,
    /// Source declarations, not verified file/row totals.
    pub declared_adds: u64,
    pub declared_deletes: u64,
    pub input_storage_bytes: usize,
    pub work_steps: u64,
}

struct Budget<'a, E> {
    limits: ManifestLimits,
    check: &'a mut dyn FnMut() -> Result<(), E>,
    input: usize,
    output: usize,
    work: u64,
}

impl<'a, E> Budget<'a, E> {
    fn new(
        limits: ManifestLimits,
        check: &'a mut dyn FnMut() -> Result<(), E>,
    ) -> Result<Self, ManifestError<E>> {
        check().map_err(ManifestError::Interrupted)?;
        let hard = ManifestLimits::default();
        if limits.max_entries > hard.max_entries
            || limits.max_manifest_list_entries > hard.max_manifest_list_entries
            || limits.max_total_bytes > hard.max_total_bytes
            || limits.max_field_bytes > hard.max_field_bytes
            || limits.max_collection_items > hard.max_collection_items
            || limits.max_path_bytes > hard.max_path_bytes
            || limits.max_path_components > hard.max_path_components
            || limits.max_output_bytes > hard.max_output_bytes
            || limits.max_work_steps > hard.max_work_steps
        {
            return Err(ManifestError::Limit(ManifestLimit::Policy));
        }
        Ok(Self {
            limits,
            check,
            input: 0,
            output: 0,
            work: 0,
        })
    }

    fn step(&mut self, amount: usize) -> Result<(), ManifestError<E>> {
        (self.check)().map_err(ManifestError::Interrupted)?;
        let amount =
            u64::try_from(amount).map_err(|_| ManifestError::Limit(ManifestLimit::Work))?;
        self.work = self
            .work
            .checked_add(amount)
            .filter(|n| *n <= self.limits.max_work_steps)
            .ok_or(ManifestError::Limit(ManifestLimit::Work))?;
        Ok(())
    }

    fn storage(&mut self, bytes: usize) -> Result<(), ManifestError<E>> {
        self.input = self
            .input
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.max_total_bytes)
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?;
        Ok(())
    }

    fn output(&mut self, count: usize, unit: usize) -> Result<(), ManifestError<E>> {
        let bytes = count
            .checked_mul(unit)
            .ok_or(ManifestError::Limit(ManifestLimit::OutputBytes))?;
        self.output = self
            .output
            .checked_add(bytes)
            .filter(|n| *n <= self.limits.max_output_bytes)
            .ok_or(ManifestError::Limit(ManifestLimit::OutputBytes))?;
        Ok(())
    }

    fn bytes(&mut self, bytes: &[u8], capacity: usize) -> Result<(), ManifestError<E>> {
        if bytes.len() > self.limits.max_field_bytes || capacity > self.limits.max_field_bytes {
            return Err(ManifestError::Limit(ManifestLimit::FieldBytes));
        }
        self.storage(capacity)?;
        self.step(bytes.len().saturating_add(1))
    }

    fn text(&mut self, text: &String) -> Result<(), ManifestError<E>> {
        self.bytes(text.as_bytes(), text.capacity())
    }

    fn collection<T>(&mut self, values: &Vec<T>) -> Result<(), ManifestError<E>> {
        if values.len() > self.limits.max_collection_items
            || values.capacity() > self.limits.max_collection_items
        {
            return Err(ManifestError::Limit(ManifestLimit::CollectionItems));
        }
        let bytes = values
            .capacity()
            .checked_mul(size_of::<T>())
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?;
        self.storage(bytes)?;
        self.step(values.len().saturating_add(1))
    }

    fn path(
        &mut self,
        text: &String,
        record: usize,
        field: ManifestField,
    ) -> Result<(), ManifestError<E>> {
        self.text(text)?;
        if text.len() > self.limits.max_path_bytes {
            return Err(ManifestError::Limit(ManifestLimit::PathBytes));
        }
        if text.is_empty()
            || text.starts_with('/')
            || text.contains(['\\', ':'])
            || text.chars().any(char::is_control)
        {
            return invalid(record, field);
        }
        let mut count = 0;
        for component in text.split('/') {
            self.step(1)?;
            count += 1;
            if count > self.limits.max_path_components {
                return Err(ManifestError::Limit(ManifestLimit::PathComponents));
            }
            if matches!(component, "" | "." | "..") {
                return invalid(record, field);
            }
        }
        Ok(())
    }

    fn strings(
        &mut self,
        values: &Vec<String>,
        paths: bool,
        record: usize,
    ) -> Result<(), ManifestError<E>> {
        self.collection(values)?;
        for text in values {
            if paths {
                self.path(text, record, ManifestField::ExtraFiles)?;
            } else {
                self.text(text)?;
            }
        }
        Ok(())
    }

    fn stats(
        &mut self,
        stats: &BinaryTableStats,
        record: usize,
        row_count: Option<i64>,
    ) -> Result<(), ManifestError<E>> {
        self.bytes(&stats.min_values, stats.min_values.capacity())?;
        self.bytes(&stats.max_values, stats.max_values.capacity())?;
        if let Some(counts) = &stats.null_counts {
            self.collection(counts)?;
            for count in counts.iter().flatten() {
                self.step(1)?;
                if *count < 0 || row_count.is_some_and(|rows| rows >= 0 && *count > rows) {
                    return invalid(record, ManifestField::NullCount);
                }
            }
        }
        Ok(())
    }
}

fn invalid<T, E>(record: usize, field: ManifestField) -> Result<T, ManifestError<E>> {
    Err(ManifestError::Invalid { record, field })
}

fn validate_entry<E>(
    entry: &ManifestEntry,
    index: usize,
    budget: &mut Budget<'_, E>,
) -> Result<(), ManifestError<E>> {
    budget.step(1)?;
    if entry.version != 2 {
        return invalid(index, ManifestField::Version);
    }
    if entry.bucket < 0
        || (entry.total_buckets != -1
            && (entry.total_buckets <= 0 || entry.bucket >= entry.total_buckets))
    {
        return invalid(index, ManifestField::Bucket);
    }
    budget.bytes(&entry.partition, entry.partition.capacity())?;
    let file = &entry.file;
    budget.path(&file.file_name, index, ManifestField::FileName)?;
    if file.file_size < 0 {
        return invalid(index, ManifestField::FileSize);
    }
    if file.row_count < -1 {
        return invalid(index, ManifestField::RowCount);
    }
    if file.schema_id < 0 {
        return invalid(index, ManifestField::SchemaId);
    }
    if file.level < 0 {
        return invalid(index, ManifestField::Level);
    }
    if file.min_sequence_number > file.max_sequence_number {
        return invalid(index, ManifestField::Sequence);
    }
    if file
        .delete_row_count
        .is_some_and(|n| n < 0 || (file.row_count >= 0 && n > file.row_count))
    {
        return invalid(index, ManifestField::DeleteRowCount);
    }
    if file.first_row_id.is_some_and(|n| n < 0) {
        return invalid(index, ManifestField::FirstRowId);
    }
    budget.bytes(&file.min_key, file.min_key.capacity())?;
    budget.bytes(&file.max_key, file.max_key.capacity())?;
    for stats in [&file.key_stats, &file.value_stats].into_iter().flatten() {
        budget.stats(stats, index, Some(file.row_count))?;
    }
    budget.strings(&file.extra_files, true, index)?;
    if let Some(bytes) = &file.embedded_index {
        budget.bytes(bytes, bytes.capacity())?;
    }
    if let Some(columns) = &file.value_stats_cols {
        budget.strings(columns, false, index)?;
    }
    if let Some(path) = &file.external_path {
        budget.text(path)?;
    }
    if let Some(columns) = &file.write_cols {
        budget.strings(columns, false, index)?;
    }
    if let Some(sequences) = &file.write_cols_sequences {
        budget.collection(sequences)?;
        if file
            .write_cols
            .as_ref()
            .is_none_or(|columns| columns.len() != sequences.len())
        {
            return invalid(index, ManifestField::WriteColumns);
        }
    }
    Ok(())
}

fn bytes_cmp<E>(
    left: &[u8],
    right: &[u8],
    budget: &mut Budget<'_, E>,
) -> Result<Ordering, ManifestError<E>> {
    budget.step(left.len().min(right.len()).saturating_add(1))?;
    Ok(left.cmp(right))
}

fn optional_bytes_cmp<E>(
    left: Option<&[u8]>,
    right: Option<&[u8]>,
    budget: &mut Budget<'_, E>,
) -> Result<Ordering, ManifestError<E>> {
    budget.step(1)?;
    match (left, right) {
        (None, None) => Ok(Ordering::Equal),
        (None, Some(_)) => Ok(Ordering::Less),
        (Some(_), None) => Ok(Ordering::Greater),
        (Some(left), Some(right)) => bytes_cmp(left, right, budget),
    }
}

fn identity_cmp<E>(
    left: FileIdentity<'_>,
    right: FileIdentity<'_>,
    budget: &mut Budget<'_, E>,
) -> Result<Ordering, ManifestError<E>> {
    let mut order = bytes_cmp(left.partition, right.partition, budget)?;
    if order != Ordering::Equal {
        return Ok(order);
    }
    budget.step(1)?;
    order = left
        .bucket
        .cmp(&right.bucket)
        .then(left.level.cmp(&right.level));
    if order != Ordering::Equal {
        return Ok(order);
    }
    order = bytes_cmp(
        left.file_name.as_bytes(),
        right.file_name.as_bytes(),
        budget,
    )?;
    if order != Ordering::Equal {
        return Ok(order);
    }
    for (left, right) in left.extra_files.iter().zip(right.extra_files) {
        order = bytes_cmp(left.as_bytes(), right.as_bytes(), budget)?;
        if order != Ordering::Equal {
            return Ok(order);
        }
    }
    budget.step(1)?;
    order = left.extra_files.len().cmp(&right.extra_files.len());
    if order != Ordering::Equal {
        return Ok(order);
    }
    order = optional_bytes_cmp(left.embedded_index, right.embedded_index, budget)?;
    if order != Ordering::Equal {
        return Ok(order);
    }
    optional_bytes_cmp(
        left.external_path.map(str::as_bytes),
        right.external_path.map(str::as_bytes),
        budget,
    )
}

/// Explicit fallible merge-sort: checkpoints/work failures stop immediately,
/// unlike an infallible comparator that continues sorting after interruption.
fn sorted_indices<E>(
    count: usize,
    budget: &mut Budget<'_, E>,
    mut compare: impl FnMut(usize, usize, &mut Budget<'_, E>) -> Result<Ordering, ManifestError<E>>,
) -> Result<Vec<usize>, ManifestError<E>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    budget.output(count, 2 * size_of::<usize>())?;
    let mut indices = Vec::new();
    let mut scratch = Vec::new();
    indices
        .try_reserve_exact(count)
        .map_err(|_| ManifestError::Allocation)?;
    scratch
        .try_reserve_exact(count)
        .map_err(|_| ManifestError::Allocation)?;
    indices.extend(0..count);
    scratch.resize(count, 0);
    let mut width = 1;
    while width < count {
        for start in (0..count).step_by(2 * width) {
            let middle = (start + width).min(count);
            let end = (middle + width).min(count);
            let (mut left, mut right) = (start, middle);
            for output in &mut scratch[start..end] {
                budget.step(1)?;
                if right == end
                    || (left < middle
                        && compare(indices[left], indices[right], budget)? != Ordering::Greater)
                {
                    *output = indices[left];
                    left += 1;
                } else {
                    *output = indices[right];
                    right += 1;
                }
            }
        }
        std::mem::swap(&mut indices, &mut scratch);
        width *= 2;
    }
    Ok(indices)
}

/// Validate complete base+delta list records. Repeated manifest names refuse;
/// no record is silently discarded because its counts or stats look redundant.
pub fn validate_manifest_list<E>(
    entries: &[ManifestListEntry],
    limits: ManifestLimits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<ManifestListSummary, ManifestError<E>> {
    let mut budget = Budget::new(limits, &mut checkpoint)?;
    if entries.len() > limits.max_manifest_list_entries {
        return Err(ManifestError::Limit(ManifestLimit::ManifestListEntries));
    }
    budget.storage(
        entries
            .len()
            .checked_mul(size_of::<ManifestListEntry>())
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?,
    )?;
    let mut summary = ManifestListSummary {
        entries: entries.len(),
        ..Default::default()
    };
    for (index, entry) in entries.iter().enumerate() {
        budget.step(1)?;
        if entry.version != 2 {
            return invalid(index, ManifestField::Version);
        }
        budget.path(&entry.file_name, index, ManifestField::FileName)?;
        if entry.file_size < 0 {
            return invalid(index, ManifestField::FileSize);
        }
        if entry.schema_id < 0 {
            return invalid(index, ManifestField::SchemaId);
        }
        if entry.num_added_files < 0 || entry.num_deleted_files < 0 {
            return invalid(index, ManifestField::DeclaredFileCounts);
        }
        for (min, max) in [
            (
                entry.min_bucket.map(i64::from),
                entry.max_bucket.map(i64::from),
            ),
            (
                entry.min_level.map(i64::from),
                entry.max_level.map(i64::from),
            ),
            (entry.min_row_id, entry.max_row_id),
        ] {
            if !matches!((min, max), (None, None))
                && !matches!((min, max), (Some(low), Some(high)) if low >= 0 && low <= high)
            {
                return invalid(index, ManifestField::Bounds);
            }
        }
        if entry.total_buckets.is_some_and(|n| n <= 0) {
            return invalid(index, ManifestField::Bucket);
        }
        if let Some(stats) = &entry.partition_stats {
            budget.stats(stats, index, None)?;
        }
        if let Some(paths) = &entry.extra_files {
            budget.strings(paths, true, index)?;
        }
        summary.declared_adds = summary
            .declared_adds
            .checked_add(entry.num_added_files as u64)
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?;
        summary.declared_deletes = summary
            .declared_deletes
            .checked_add(entry.num_deleted_files as u64)
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?;
    }
    let indices = sorted_indices(entries.len(), &mut budget, |a, b, budget| {
        bytes_cmp(
            entries[a].file_name.as_bytes(),
            entries[b].file_name.as_bytes(),
            budget,
        )
    })?;
    for pair in indices.windows(2) {
        if bytes_cmp(
            entries[pair[0]].file_name.as_bytes(),
            entries[pair[1]].file_name.as_bytes(),
            &mut budget,
        )? == Ordering::Equal
        {
            return Err(ManifestError::DuplicateManifest {
                first: pair[0],
                second: pair[1],
            });
        }
    }
    summary.input_storage_bytes = budget.input;
    summary.work_steps = budget.work;
    Ok(summary)
}

/// Validate bounded declarations without imposing a batch active-set recipe.
/// Changelog records retain their own stream role: repeated identities are
/// permitted here and no ADD/DELETE net state or logical count is produced.
pub fn validate_entries<E>(
    entries: &[ManifestEntry],
    limits: ManifestLimits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<(), ManifestError<E>> {
    let mut budget = Budget::new(limits, &mut checkpoint)?;
    if entries.len() > limits.max_entries {
        return Err(ManifestError::Limit(ManifestLimit::Entries));
    }
    budget.storage(
        entries
            .len()
            .checked_mul(size_of::<ManifestEntry>())
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?,
    )?;
    for (index, entry) in entries.iter().enumerate() {
        validate_entry(entry, index, &mut budget)?;
    }
    Ok(())
}

/// Net every selected base+delta record by COMPLETE identifier, independent of
/// manifest/record order. An ADD and DELETE of one identity cancel even when
/// their non-identity stats differ (DELETE metadata may legitimately drop stats).
/// Duplicate records of the SAME kind refuse, with a separate conflicting-data
/// error, instead of producing duplicated rows or choosing one arbitrary value.
pub fn reconcile<E>(
    entries: &[ManifestEntry],
    limits: ManifestLimits,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<SnapshotFiles, ManifestError<E>> {
    let mut budget = Budget::new(limits, &mut checkpoint)?;
    if entries.len() > limits.max_entries {
        return Err(ManifestError::Limit(ManifestLimit::Entries));
    }
    budget.storage(
        entries
            .len()
            .checked_mul(size_of::<ManifestEntry>())
            .ok_or(ManifestError::Limit(ManifestLimit::TotalBytes))?,
    )?;
    let mut result = SnapshotFiles::default();
    for (index, entry) in entries.iter().enumerate() {
        validate_entry(entry, index, &mut budget)?;
        match entry.kind {
            FileKind::Add => result.observed_adds += 1,
            FileKind::Delete => result.observed_deletes += 1,
        }
    }
    let indices = sorted_indices(entries.len(), &mut budget, |a, b, budget| {
        identity_cmp(entries[a].identity(), entries[b].identity(), budget)
    })?;
    if !entries.is_empty() {
        budget.output(entries.len(), size_of::<usize>())?;
        budget.output(4, size_of::<RowSourceLimitation>())?;
        result
            .active_indices
            .try_reserve_exact(entries.len())
            .map_err(|_| ManifestError::Allocation)?;
        result
            .row_limitations
            .try_reserve_exact(4)
            .map_err(|_| ManifestError::Allocation)?;
    }
    let mut start = 0;
    while start < indices.len() {
        let mut end = start + 1;
        while end < indices.len()
            && identity_cmp(
                entries[indices[start]].identity(),
                entries[indices[end]].identity(),
                &mut budget,
            )? == Ordering::Equal
        {
            end += 1;
        }
        let (mut add, mut delete) = (None, None);
        for index in &indices[start..end] {
            budget.step(1)?;
            let slot = match entries[*index].kind {
                FileKind::Add => &mut add,
                FileKind::Delete => &mut delete,
            };
            if let Some(first) = *slot {
                // Complete equality may inspect all evidence, not only the key.
                budget.step(budget.input.saturating_add(1))?;
                let same = entries[first] == entries[*index];
                return Err(if same {
                    ManifestError::DuplicateIdentity {
                        first,
                        second: *index,
                        kind: entries[*index].kind,
                    }
                } else {
                    ManifestError::ConflictingIdentity {
                        first,
                        second: *index,
                        kind: entries[*index].kind,
                    }
                });
            }
            *slot = Some(*index);
        }
        if let (Some(index), None) = (add, delete) {
            result.active_indices.push(index);
            let file = &entries[index].file;
            for (present, reason) in [
                (
                    file.external_path.is_some(),
                    RowSourceLimitation::ExternalPath,
                ),
                (
                    file.first_row_id.is_some(),
                    RowSourceLimitation::RowTracking,
                ),
                (
                    file.write_cols.is_some() || file.write_cols_sequences.is_some(),
                    RowSourceLimitation::DataEvolution,
                ),
                (
                    file.file_source.is_some_and(|n| n != 0 && n != 1),
                    RowSourceLimitation::UnknownFileSource,
                ),
            ] {
                budget.step(1)?;
                if present && !result.row_limitations.contains(&reason) {
                    result.row_limitations.push(reason);
                }
            }
        }
        start = end;
    }
    // Limitation ordering is a fixed projection, independent of record order.
    result
        .row_limitations
        .sort_unstable_by_key(|reason| match reason {
            RowSourceLimitation::ExternalPath => 0,
            RowSourceLimitation::RowTracking => 1,
            RowSourceLimitation::DataEvolution => 2,
            RowSourceLimitation::UnknownFileSource => 3,
        });
    result.input_storage_bytes = budget.input;
    result.work_steps = budget.work;
    Ok(result)
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
