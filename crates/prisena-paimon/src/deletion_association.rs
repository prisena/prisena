//! Finite, allocation-free selected-index to active-file association.
//!
//! Inputs must be the complete captured selected roles and the untouched result
//! of `manifest::reconcile` over these SAME complete base+delta records. Public
//! `SnapshotFiles` can be handmade: this module cannot establish completeness or
//! source authority from it. Defensive bounds/identity checks are not that proof.
//! No reconciliation, source, path ownership, physical rows or second PK recipe
//! is created here. Conditional Bitmap32 geometry is not confirmed encoding.

use crate::{
    json::{Schema, Snapshot},
    manifest::{FileKind, ManifestEntry, SnapshotFiles},
    normalize::{DeletionVectorRange, IndexManifestEntry},
};
use std::{fmt, mem::size_of};

const FILES: usize = 16;
const NAME: usize = 255;
const PARTITION: usize = 64 * 1024;
const ROWS: u64 = 16_384;
const FRAME: u64 = 65_559;
const STORAGE: usize = 4096;
const WORK: u64 = 64 * 1024 * 1024;
const INDEX_TYPE: &str = "DELETION_VECTORS";

pub struct Input<'a> {
    pub schema: &'a Schema,
    /// None is the caller's complete captured no-Snapshot role, not a guess
    /// inferred from empty entries. The caller also proves no changelog role.
    pub snapshot: Option<&'a Snapshot>,
    pub entries: &'a [ManifestEntry],
    /// Original matching complete reconciliation result, never a selected subset.
    pub reconciled: &'a SnapshotFiles,
    /// None means uncaptured when a Snapshot reference exists, not known empty.
    pub indexes: Option<&'a [IndexManifestEntry]>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_files: usize,
    pub max_payloads: usize,
    pub max_ranges: usize,
    pub max_storage_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_files: FILES,
            max_payloads: FILES,
            max_ranges: FILES,
            max_storage_bytes: STORAGE,
            max_work_steps: WORK,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndexRole {
    KnownAbsent,
    /// A complete selected manifest; payload_count may be zero.
    Complete,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Payload<'a> {
    /// Ordinal in the complete caller-owned typed selected index manifest.
    pub index_record: usize,
    pub metadata: &'a IndexManifestEntry,
    /// Requested `index/` plus basename bytes, not an allocated/native path.
    pub relative_path_bytes: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Range {
    pub payload: usize,
    pub range_ordinal: usize,
    /// Complete original ManifestEntry index, retaining its full identity.
    pub file_entry: usize,
    pub offset: u64,
    pub declared_body_bytes: u64,
    pub declared_cardinality: u64,
}
#[derive(Debug)]
pub struct Association<'a> {
    role: IndexRole,
    active_count: usize,
    payload_count: usize,
    range_count: usize,
    payloads: [Option<Payload<'a>>; FILES],
    by_file: [Option<Range>; FILES],
    charged_work_steps: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LookupError {
    OutOfRange,
}
impl<'a> Association<'a> {
    pub fn role(&self) -> IndexRole {
        self.role
    }
    pub fn active_count(&self) -> usize {
        self.active_count
    }
    pub fn payload_count(&self) -> usize {
        self.payload_count
    }
    pub fn range_count(&self) -> usize {
        self.range_count
    }
    pub fn payload(&self, ordinal: usize) -> Option<Payload<'a>> {
        if ordinal < self.payload_count {
            self.payloads[ordinal]
        } else {
            None
        }
    }
    /// None is known-unmapped only within the validated active ordinal domain.
    pub fn range_for_file(&self, active_ordinal: usize) -> Result<Option<Range>, LookupError> {
        if active_ordinal >= self.active_count {
            return Err(LookupError::OutOfRange);
        }
        Ok(self.by_file[active_ordinal])
    }
    /// Already debited through the original charge callback; never charge twice.
    pub fn charged_work_steps(&self) -> u64 {
        self.charged_work_steps
    }
    pub fn requested_storage_bytes(&self) -> usize {
        size_of::<Self>()
    }
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon DV association caller stopped"),
            Self::Invalid(axis) => write!(f, "Invalid Paimon DV association: {axis}"),
            Self::Unsupported(axis) => write!(f, "Unadmitted Paimon DV association: {axis}"),
            Self::Limit(axis) => write!(f, "Paimon DV association limit exceeded: {axis}"),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for Error<E> {}

// Exact named data types inventoried from the implementation below. This type
// is never constructed: it quotes result/control data, not a new runtime object.
// Summing mutually exclusive phases avoids relying on compiler slot reuse. Loop
// iterators include the current profile's owned seven-pair array. Generic E and
// actual closure captures are not stored here and remain caller-paid.
type ProfileIterator<'a> = std::iter::Zip<
    std::collections::btree_map::Iter<'a, String, String>,
    std::array::IntoIter<(&'static str, &'static str), 7>,
>;
struct ScalarValues<'a> {
    // associate's active/role bindings borrow already caller-paid containers.
    _active: &'a Vec<usize>,
    _role: IndexRole,
    _indexes: &'a [IndexManifestEntry],
    // Explicit Option views introduced by no-Snapshot support; the current
    // Input and these temporaries are re-quoted by size_of at the unchanged cap.
    _selected_snapshot: Option<&'a Snapshot>,
    _declared_index: Option<&'a String>,
    // active validation bindings.
    _ordinal: usize,
    _index: usize,
    _entry: &'a ManifestEntry,
    _previous: usize,
    _other_entry: &'a ManifestEntry,
    // payload-loop bindings.
    _payload: usize,
    _index_entry: &'a IndexManifestEntry,
    _other_index_entry: &'a IndexManifestEntry,
    _size: u64,
    _ranges: &'a [Option<DeletionVectorRange>],
    _covered: u64,
    // range-loop, overlap and matching bindings.
    _range_ordinal: usize,
    _range: &'a DeletionVectorRange,
    _other_range: &'a DeletionVectorRange,
    _declared_cardinality: i64,
    _cardinality: u64,
    _start: u64,
    _end: u64,
    _other_start: u64,
    _other_end: u64,
    _matched: Option<usize>,
    _matched_ordinal: usize,
    _file_entry: usize,
    _data: &'a ManifestEntry,
    // One constructor value before assignment into the result's fixed arrays.
    _range_constructor: Option<Range>,
    _payload_constructor: Option<Payload<'a>>,
}
struct HelperValues<'a> {
    // profile's destructured key/value pair and expected constant pair.
    _option_pair: (&'a String, &'a String),
    _expected_pair: (&'static str, &'static str),
    // Budget::take/equal arguments/next value; no E or closure capture held.
    _step: u64,
    _next: u64,
    _left: &'a [u8],
    _right: &'a [u8],
    // basename: includes the actual Bytes iterator and byte argument.
    _name: &'a str,
    _prefix: &'a str,
    _name_bytes: std::str::Bytes<'a>,
    _byte: u8,
    // conditional: argument data, named locals and returned pair.
    _conditional_args: (i32, i32, u64),
    _conditional_values: (u64, u64, u64, u64),
    _conditional_return: (u64, u64),
}
struct FixedStorage<'a> {
    _result: Association<'a>,
    _input_wrapper: Input<'a>,
    _limits: Limits,
    // Budget stores only u64s and the fat callback reference, never E.
    _budget_control: Budget<'a, ()>,
    _profile_iterator: ProfileIterator<'a>,
    _active_iterator: std::iter::Enumerate<std::slice::Iter<'a, usize>>,
    _previous_active_iterator: std::slice::Iter<'a, usize>,
    _payload_iterator: std::iter::Enumerate<std::slice::Iter<'a, IndexManifestEntry>>,
    _previous_payload_iterator: std::slice::Iter<'a, IndexManifestEntry>,
    _range_iterator: std::iter::Enumerate<std::slice::Iter<'a, Option<DeletionVectorRange>>>,
    _previous_range_iterator: std::slice::Iter<'a, Option<DeletionVectorRange>>,
    _scalars: ScalarValues<'a>,
    _helpers: HelperValues<'a>,
}

/// Selected result/control data Layout: Input, Limits, Budget, every named
/// iterator, scalar/reference helper and one Range/Payload construction overlap.
/// Mutually exclusive phases are summed; 4096 is only the unchanged policy cap.
/// Hidden compiler/ABI temporaries, machine frames/spills, std/intrinsic frames,
/// callback captures, generic errors and caller return overlap are not priced by
/// this source inventory. They and backing metadata remain separately caller-paid.
/// This is not machine stack/RSS, allocator qualification or original P/W.
pub fn working_storage_bytes() -> usize {
    size_of::<FixedStorage<'_>>()
}
struct Budget<'a, E> {
    used: u64,
    limit: u64,
    charge: &'a mut dyn FnMut(u64) -> Result<(), E>,
}
impl<E> Budget<'_, E> {
    fn take(&mut self, steps: u64) -> Result<(), Error<E>> {
        let next = self
            .used
            .checked_add(steps)
            .filter(|n| *n <= self.limit)
            .ok_or(Error::Limit("work"))?;
        (self.charge)(steps).map_err(Error::Interrupted)?;
        self.used = next;
        Ok(())
    }
    fn equal(&mut self, left: &[u8], right: &[u8]) -> Result<bool, Error<E>> {
        self.take((left.len() + right.len() + 1) as u64)?;
        Ok(left == right)
    }
}
fn basename(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix)
        && name.len() > prefix.len()
        && name.is_ascii()
        && !name
            .bytes()
            .any(|b| b.is_ascii_control() || matches!(b, b'/' | b'\\' | b':'))
}
fn profile<E>(schema: &Schema, b: &mut Budget<'_, E>) -> Result<(), Error<E>> {
    const OPTIONS: [(&str, &str); 7] = [
        ("bucket", "1"),
        ("deletion-vectors.enabled", "true"),
        ("file.compression", "uncompressed"),
        ("file.format", "parquet"),
        ("lookup-compact", "radical"),
        ("lookup-wait", "true"),
        ("merge-engine", "deduplicate"),
    ];
    if schema.options.len() != OPTIONS.len() {
        return Err(Error::Unsupported("options"));
    }
    for ((key, value), (expected_key, expected_value)) in schema.options.iter().zip(OPTIONS) {
        if key.len() > NAME || value.len() > 8192 {
            return Err(Error::Limit("option bytes"));
        }
        if !b.equal(key.as_bytes(), expected_key.as_bytes())?
            || !b.equal(value.as_bytes(), expected_value.as_bytes())?
        {
            return Err(Error::Unsupported("options"));
        }
    }
    Ok(())
}
fn conditional<E>(offset: i32, length: i32, size: u64) -> Result<(u64, u64), Error<E>> {
    let start = u64::try_from(offset)
        .ok()
        .filter(|n| *n >= 1)
        .ok_or(Error::Invalid("range offset"))?;
    let body = u64::try_from(length)
        .ok()
        .filter(|n| *n >= 4)
        .ok_or(Error::Invalid("range body declaration"))?;
    let span = body
        .checked_add(8)
        .filter(|n| *n <= FRAME)
        .ok_or(Error::Limit("conditional frame bytes"))?;
    let end = start
        .checked_add(span)
        .filter(|n| *n <= size)
        .ok_or(Error::Unsupported("conditional Bitmap32 coverage"))?;
    Ok((start, end))
}

/// Associate the exact seven-option DV metadata profile with all reconciled
/// active files. Callers separately admit Schema/PK/partition/evolution policy.
/// Any active L0 refuses, even if no index range refers to it.
///
/// `charge` must debit the SAME original cumulative Work and checkpoint BEFORE
/// returning Ok. The local narrowable counter is only an algorithm cap/audit,
/// never payment, a replacement ledger, a refill or permission to read sources.
/// No callback runs after a local-cap refusal; no operation follows a failed
/// callback. Inputs and complete result/workspace must be paid before entry.
///
/// None still validates the exact seven-option profile and requires the
/// complete empty reconciliation (including zero observed ADD/DELETE counts),
/// absent selected index and caller-proven absent changelog. It returns the SAME
/// KnownAbsent association with zero payloads; no physical-read bypass is minted.
/// Existing Some Snapshot validation and its charge order are unchanged.
///
/// Success confirms neither encoding nor actual bytes. Query must read every
/// payload's actual version byte (including empty payloads), inspect each actual
/// eight-byte prefix with `deletion_vector::inspect_bitmap32_prefix`, then read
/// its returned span and fully admit with measured per-file EOF. Never pass a
/// metadata row count as that physical bound or fabricate version1.
pub fn associate<'a, E>(
    input: Input<'a>,
    limits: Limits,
    mut charge: impl FnMut(u64) -> Result<(), E>,
) -> Result<Association<'a>, Error<E>> {
    if limits.max_files > FILES
        || limits.max_payloads > FILES
        || limits.max_ranges > FILES
        || limits.max_storage_bytes > STORAGE
        || limits.max_work_steps > WORK
    {
        return Err(Error::Limit("policy"));
    }
    if working_storage_bytes() > limits.max_storage_bytes {
        return Err(Error::Limit("storage"));
    }
    let mut b = Budget {
        used: 0,
        limit: limits.max_work_steps,
        charge: &mut charge,
    };
    b.take(1)?;
    profile(input.schema, &mut b)?;
    if input.schema.version != 3 || input.snapshot.is_some_and(|snapshot| snapshot.version != 3) {
        return Err(Error::Unsupported("version"));
    }
    if input.schema.id < 0
        || input
            .snapshot
            .is_some_and(|snapshot| snapshot.id <= 0 || snapshot.schema_id != input.schema.id)
    {
        return Err(Error::Invalid("selected Snapshot/Schema"));
    }
    let active = &input.reconciled.active_indices;
    if input.entries.len() > 16_384 || active.len() > limits.max_files {
        return Err(Error::Limit("active files"));
    }
    if !input.reconciled.row_limitations.is_empty() {
        return Err(Error::Unsupported("active file features"));
    }
    if input.snapshot.is_none() {
        b.take(7)?;
        if !input.entries.is_empty()
            || !active.is_empty()
            || input.reconciled.observed_adds != 0
            || input.reconciled.observed_deletes != 0
            || input.reconciled.input_storage_bytes != 0
            || input.reconciled.work_steps != 0
            || input.indexes.is_some()
        {
            return Err(Error::Invalid("no Snapshot metadata roles"));
        }
    }
    for (ordinal, &index) in active.iter().enumerate() {
        b.take(1)?;
        let entry = input
            .entries
            .get(index)
            .ok_or(Error::Invalid("active index"))?;
        if entry.kind != FileKind::Add || entry.version != 2 {
            return Err(Error::Invalid("active ADD"));
        }
        if entry.file.level < 0 {
            return Err(Error::Invalid("active level"));
        }
        if entry.file.level == 0 {
            return Err(Error::Unsupported("active DV Level-0"));
        }
        if entry.bucket != 0 || entry.total_buckets != 1 {
            return Err(Error::Unsupported("fixed bucket"));
        }
        if entry.partition.len() > PARTITION || entry.file.file_name.len() > NAME {
            return Err(Error::Limit("active identity bytes"));
        }
        if !entry.file.extra_files.is_empty()
            || entry.file.embedded_index.is_some()
            || entry.file.external_path.is_some()
        {
            return Err(Error::Unsupported("active identity features"));
        }
        b.take(4 * entry.file.file_name.len() as u64 + 32)?;
        if !basename(&entry.file.file_name, "data-") || !entry.file.file_name.ends_with(".parquet")
        {
            return Err(Error::Unsupported("data basename"));
        }
        for &previous in &active[..ordinal] {
            b.take(2)?;
            if previous == index {
                return Err(Error::Invalid("duplicate active index"));
            }
            let other = &input.entries[previous];
            if entry.bucket == other.bucket
                && b.equal(&entry.partition, &other.partition)?
                && b.equal(
                    entry.file.file_name.as_bytes(),
                    other.file.file_name.as_bytes(),
                )?
            {
                return Err(Error::Invalid("ambiguous active data identity"));
            }
        }
    }
    let (role, indexes) = match (
        input
            .snapshot
            .and_then(|snapshot| snapshot.index_manifest.as_ref()),
        input.indexes,
    ) {
        (None, None) => (IndexRole::KnownAbsent, &[][..]),
        (Some(_), Some(entries)) => (IndexRole::Complete, entries),
        (Some(_), None) => return Err(Error::Unsupported("uncaptured index role")),
        (None, Some(_)) => return Err(Error::Invalid("undeclared index role")),
    };
    if indexes.len() > limits.max_payloads {
        return Err(Error::Limit("payloads"));
    }
    b.take(size_of::<Association<'_>>() as u64)?;
    let mut result = Association {
        role,
        active_count: active.len(),
        payload_count: indexes.len(),
        range_count: 0,
        payloads: [None; FILES],
        by_file: [None; FILES],
        charged_work_steps: 0,
    };
    for (payload, entry) in indexes.iter().enumerate() {
        b.take(1)?;
        if entry.version != 1 || entry.kind != FileKind::Add {
            return Err(Error::Unsupported("final ADD-only index"));
        }
        if entry.index_type.len() > NAME
            || entry.partition.len() > PARTITION
            || entry.file_name.len() > NAME
        {
            return Err(Error::Limit("index identity bytes"));
        }
        if !b.equal(entry.index_type.as_bytes(), INDEX_TYPE.as_bytes())? || entry.bucket != 0 {
            return Err(Error::Unsupported("index type/bucket"));
        }
        if entry.external_path.is_some() || entry.global_index.is_some() {
            return Err(Error::Unsupported("external/global index"));
        }
        b.take(4 * entry.file_name.len() as u64 + 32)?;
        if !basename(&entry.file_name, "index-") {
            return Err(Error::Unsupported("index basename"));
        }
        for other in &indexes[..payload] {
            b.take(1)?;
            if b.equal(entry.file_name.as_bytes(), other.file_name.as_bytes())? {
                return Err(Error::Invalid("aliased index payload"));
            }
            if entry.bucket == other.bucket && b.equal(&entry.partition, &other.partition)? {
                return Err(Error::Invalid("duplicate bucketed index lifecycle"));
            }
        }
        let size = u64::try_from(entry.file_size)
            .ok()
            .filter(|n| *n >= 1)
            .ok_or(Error::Invalid("index file size"))?;
        let ranges = entry
            .deletion_vector_ranges
            .as_deref()
            .ok_or(Error::Unsupported("unknown DV ranges"))?;
        result.range_count = result
            .range_count
            .checked_add(ranges.len())
            .filter(|n| *n <= limits.max_ranges)
            .ok_or(Error::Limit("ranges"))?;
        if entry.row_count != ranges.len() as i64 {
            return Err(Error::Invalid("declared range count"));
        }
        let mut covered = 1_u64;
        for (range_ordinal, range) in ranges.iter().enumerate() {
            b.take(1)?;
            let range = range.as_ref().ok_or(Error::Unsupported("null DV range"))?;
            if range.data_file_name.len() > NAME {
                return Err(Error::Limit("range target bytes"));
            }
            b.take(4 * range.data_file_name.len() as u64 + 32)?;
            if !basename(&range.data_file_name, "data-")
                || !range.data_file_name.ends_with(".parquet")
            {
                return Err(Error::Unsupported("range target basename"));
            }
            let cardinality = range
                .cardinality
                .ok_or(Error::Unsupported("unknown DV cardinality"))?;
            let cardinality =
                u64::try_from(cardinality).map_err(|_| Error::Invalid("DV cardinality"))?;
            if cardinality > ROWS {
                return Err(Error::Limit("declared cardinality"));
            }
            b.take(6)?;
            let (start, end) = conditional(range.offset, range.length, size)?;
            covered = covered
                .checked_add(end - start)
                .ok_or(Error::Limit("coverage"))?;
            for other in &ranges[..range_ordinal] {
                b.take(5)?;
                let other = other.as_ref().ok_or(Error::Unsupported("null DV range"))?;
                let (other_start, other_end) = conditional(other.offset, other.length, size)?;
                if start < other_end && other_start < end {
                    return Err(Error::Invalid("overlapping conditional ranges"));
                }
            }
            let mut matched = None;
            for (ordinal, &file_entry) in active.iter().enumerate() {
                b.take(2)?;
                let data = &input.entries[file_entry];
                if entry.bucket == data.bucket
                    && b.equal(&entry.partition, &data.partition)?
                    && b.equal(
                        range.data_file_name.as_bytes(),
                        data.file.file_name.as_bytes(),
                    )?
                    && matched.replace(ordinal).is_some()
                {
                    return Err(Error::Invalid("ambiguous range target"));
                }
            }
            let ordinal = matched.ok_or(Error::Unsupported("inactive range target"))?;
            if result.by_file[ordinal].is_some() {
                return Err(Error::Invalid("duplicate range target"));
            }
            b.take(size_of::<Range>() as u64)?;
            result.by_file[ordinal] = Some(Range {
                payload,
                range_ordinal,
                file_entry: active[ordinal],
                offset: start,
                declared_body_bytes: range.length as u64,
                declared_cardinality: cardinality,
            });
        }
        if covered != size {
            return Err(Error::Unsupported("conditional Bitmap32 coverage"));
        }
        b.take(size_of::<Payload<'_>>() as u64 + 1)?;
        result.payloads[payload] = Some(Payload {
            index_record: payload,
            metadata: entry,
            relative_path_bytes: "index/".len() + entry.file_name.len(),
        });
    }
    b.take(1)?;
    result.charged_work_steps = b.used;
    Ok(result)
}

#[cfg(test)]
#[path = "deletion_association_tests.rs"]
mod tests;
