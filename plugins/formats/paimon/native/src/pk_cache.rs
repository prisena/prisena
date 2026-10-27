//! Owned version cache for the finite PK Query reader.
//!
//! One original execution W pays all requested capacities before construction.
//! Original physical batches stay leased until their complete copy finishes.
//! No source, Session, Task, runtime or provider is retained by this cache.

use std::alloc::Layout;
use std::convert::Infallible;
use std::fmt;
use std::mem::size_of;

use datafusion::arrow::array::{
    Array, BooleanArray, Int8Array, Int32Array, Int64Array, RecordBatch, StringArray,
};
use prisena_paimon::{field_mapping::FieldRead, merge, partition};
use prisena_plugin_sdk::query_funding::{FundingError, QueryWorkingOwner, WorkingLease};

use super::append_arrays::LeasedBatch;

pub(super) const ROWS: usize = 16_384;
pub(super) const COLUMNS: usize = 32;
const FILES: usize = 16;
pub(super) const VALUE_BYTES: usize = 16 * 1024 * 1024;
const ROW_BYTES: usize = 2 * 1024 * 1024;
const STRING_BYTES: usize = 64 * 1024;
const WORK: u64 = 192 * 1024 * 1024;

#[derive(Debug)]
pub(super) enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Limit(&'static str),
    Allocation,
    Funding(FundingError),
    Merge(merge::Refusal),
    Forward(super::append_arrays::ForwardError),
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon PK cache interrupted"),
            Self::Invalid(reason) => write!(f, "Invalid Paimon PK cache: {reason}"),
            Self::Limit(axis) => write!(f, "Paimon PK cache limit exceeded: {axis}"),
            Self::Allocation => f.write_str("Paimon PK cache allocation failed"),
            Self::Funding(_) => f.write_str("Paimon PK cache original W refused"),
            Self::Merge(_) => f.write_str("Paimon PK cache merge semantics refused"),
            Self::Forward(_) => f.write_str("Paimon PK output alias admission refused"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(cause) => Some(cause),
            Self::Funding(cause) => Some(cause),
            Self::Forward(cause) => Some(cause),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Quote {
    pub requested_storage_bytes: usize,
    #[cfg(test)]
    pub temporary_view_bytes: usize,
    pub cell_slots: usize,
    pub text_bytes: usize,
}
#[derive(Clone, Copy, Debug)]
enum Cell {
    Null,
    Boolean(bool),
    Int(i32),
    BigInt(i64),
    Text { start: u32, len: u32 },
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Version {
    pub key: i32,
    pub sequence: i64,
    pub kind: i8,
    pub file: usize,
    pub physical_ordinal: u64,
    start: usize,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Collecting,
    Poison,
    Sealed,
}

pub(super) struct Work {
    used: u64,
    limit: u64,
}
impl Work {
    pub(super) fn new(limit: u64) -> Result<Self, Error<Infallible>> {
        if limit > WORK {
            return Err(Error::Invalid("work policy"));
        }
        Ok(Self { used: 0, limit })
    }
    pub(super) fn remaining(&self) -> u64 {
        self.limit - self.used
    }
    #[cfg(test)]
    pub(super) fn used(&self) -> u64 {
        self.used
    }
    pub(super) fn charge<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        steps: usize,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        checkpoint().map_err(Error::Interrupted)?;
        let steps = u64::try_from(steps).map_err(|_| Error::Limit("work"))?;
        let next = self.used.checked_add(steps).ok_or(Error::Limit("work"))?;
        if next > self.limit {
            return Err(Error::Limit("work"));
        }
        self.used = next;
        Ok(())
    }
}

/// Mapping from the already bound selected physical projection. The native
/// schema/ID checker owns admission; this cache defensively checks uniqueness.
#[derive(Clone, Copy)]
pub(super) struct Mapping {
    pub key: usize,
    pub sequence: usize,
    pub kind: usize,
    /// Original logical -> selected physical Arrow ordinal.
    pub values: [usize; COLUMNS],
    pub source_columns: [merge::Column; COLUMNS],
    pub source_count: usize,
    /// Target logical -> original logical operation, never physical ordinal.
    pub target_reads: [FieldRead; COLUMNS],
    pub target_count: usize,
    pub selected_count: usize,
}

/// Location of one leased batch in its already selected physical file.
struct BatchPosition {
    first: u64,
    file: usize,
}

pub(super) struct Cache {
    columns: [merge::Column; COLUMNS],
    column_count: usize,
    key_column: usize,
    file_count: usize,
    file_rows: [u64; FILES],
    complete: [bool; FILES],
    dv_required: bool,
    dv_done: [bool; FILES],
    raw_rows: usize,
    versions: Vec<Version>,
    cells: Vec<Cell>,
    text: String,
    winners: Vec<usize>,
    value_bytes: usize,
    source_value_bytes: usize,
    file_groups: [u8; FILES],
    group_count: usize,
    user_sequence: Option<(usize, merge::Direction)>,
    phase: Phase,
    // LAST: all owned payload capacities retire before their original payment.
    _storage: WorkingLease,
}
fn add<E>(a: usize, b: usize) -> Result<usize, Error<E>> {
    a.checked_add(b).ok_or(Error::Limit("storage"))
}
fn array<E, T>(n: usize) -> Result<usize, Error<E>> {
    Layout::array::<T>(n)
        .map(|l| l.size())
        .map_err(|_| Error::Limit("storage"))
}
pub(super) fn from_static<E>(error: Error<Infallible>) -> Error<E> {
    match error {
        Error::Interrupted(cause) => match cause {},
        Error::Invalid(s) => Error::Invalid(s),
        Error::Limit(s) => Error::Limit(s),
        Error::Allocation => Error::Allocation,
        Error::Funding(e) => Error::Funding(e),
        Error::Merge(e) => Error::Merge(e),
        Error::Forward(e) => Error::Forward(e),
    }
}
/// Pure checked request, including temporary views/indices that overlap with
/// owned cells and arena. Cache's inline caller-paid shell is separate.
pub(super) fn quote(columns: &[merge::Column]) -> Result<Quote, Error<Infallible>> {
    if columns.is_empty()
        || columns.len() > COLUMNS
        || columns.iter().any(|c| c.kind == merge::Kind::Unsupported)
    {
        return Err(Error::Invalid("columns"));
    }
    let slots = ROWS
        .checked_mul(columns.len())
        .ok_or(Error::Limit("storage"))?;
    let text = if columns.iter().any(|c| c.kind == merge::Kind::String) {
        VALUE_BYTES
    } else {
        0
    };
    let indices = merge::storage_quote(ROWS, merge::Limits::default())
        .map_err(|_| Error::Limit("merge storage"))?;
    // Pure quote includes the inline Merged value; retain that conservative term
    // explicitly. Native allocator/stack/RSS claims need their separate gates.
    let temporary = add(
        array::<_, merge::Value<'_>>(slots)?,
        array::<_, merge::Row<'_>>(ROWS)?,
    )?;
    let mut bytes = add(array::<_, Version>(ROWS)?, array::<_, Cell>(slots)?)?;
    bytes = add(bytes, text)?;
    bytes = add(bytes, temporary)?;
    bytes = add(bytes, indices.requested_storage_bytes)?;
    Ok(Quote {
        requested_storage_bytes: bytes,
        #[cfg(test)]
        temporary_view_bytes: temporary,
        cell_slots: slots,
        text_bytes: text,
    })
}
fn reserve<E, T>(values: &mut Vec<T>, count: usize) -> Result<(), Error<E>> {
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    if values.capacity() != count {
        return Err(Error::Allocation);
    }
    Ok(())
}
fn value_bytes<E>(value: merge::Value<'_>) -> Result<usize, Error<E>> {
    Ok(match value {
        merge::Value::Null => 0,
        merge::Value::Boolean(_) => 1,
        merge::Value::Int(_) => 4,
        merge::Value::BigInt(_) => 8,
        merge::Value::String(v) if v.len() <= STRING_BYTES => v.len(),
        merge::Value::String(_) => return Err(Error::Limit("string bytes")),
    })
}
fn read_value<E>(
    batch: &RecordBatch,
    position: usize,
    kind: merge::Kind,
    row: usize,
) -> Result<merge::Value<'_>, Error<E>> {
    let array = batch
        .columns()
        .get(position)
        .ok_or(Error::Invalid("source physical ordinal"))?;
    macro_rules! scalar {
        ($ty:ty, $variant:ident) => {{
            let a = array
                .as_any()
                .downcast_ref::<$ty>()
                .ok_or(Error::Invalid("source value type"))?;
            if a.is_null(row) {
                merge::Value::Null
            } else {
                merge::Value::$variant(a.value(row))
            }
        }};
    }
    Ok(match kind {
        merge::Kind::Boolean => scalar!(BooleanArray, Boolean),
        merge::Kind::Int => scalar!(Int32Array, Int),
        merge::Kind::BigInt => scalar!(Int64Array, BigInt),
        merge::Kind::String => scalar!(StringArray, String),
        merge::Kind::Unsupported => return Err(Error::Invalid("source kind")),
    })
}
impl Cache {
    #[cfg(test)]
    pub(super) fn control_bytes() -> usize {
        size_of::<Self>()
    }
    pub(super) fn new(
        columns: &[merge::Column],
        key_column: usize,
        file_count: usize,
        working: &QueryWorkingOwner,
    ) -> Result<Self, Error<Infallible>> {
        let quote = quote(columns)?;
        if file_count > FILES
            || key_column >= columns.len()
            || columns[key_column].kind != merge::Kind::Int
            || columns[key_column].nullable
        {
            return Err(Error::Invalid("key/files"));
        }
        let storage = working
            .reserve(quote.requested_storage_bytes)
            .map_err(Error::Funding)?;
        let mut cache = Self {
            columns: [merge::Column {
                kind: merge::Kind::Unsupported,
                nullable: true,
            }; COLUMNS],
            column_count: columns.len(),
            key_column,
            file_count,
            file_rows: [0; FILES],
            complete: [false; FILES],
            dv_required: false,
            dv_done: [true; FILES],
            raw_rows: 0,
            versions: Vec::new(),
            cells: Vec::new(),
            text: String::new(),
            winners: Vec::new(),
            value_bytes: 0,
            source_value_bytes: 0,
            file_groups: [0; FILES],
            group_count: 1,
            user_sequence: None,
            phase: Phase::Collecting,
            _storage: storage,
        };
        cache.columns[..columns.len()].copy_from_slice(columns);
        reserve(&mut cache.versions, ROWS)?;
        reserve(&mut cache.cells, quote.cell_slots)?;
        cache
            .text
            .try_reserve_exact(quote.text_bytes)
            .map_err(|_| Error::Allocation)?;
        if cache.text.capacity() != quote.text_bytes {
            return Err(Error::Allocation);
        }
        reserve(&mut cache.winners, ROWS)?;
        Ok(cache)
    }
    pub(super) fn configure<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        file_groups: [u8; FILES],
        group_count: usize,
        user_sequence: Option<(usize, merge::Direction)>,
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        self.collecting()?;
        work.charge(self.file_count + FILES + 3, checkpoint)?;
        if !self.versions.is_empty()
            || self.phase != Phase::Poison
            || group_count == 0
            || group_count > FILES
            || file_groups[..self.file_count]
                .iter()
                .any(|g| *g as usize >= group_count)
            || user_sequence.is_some_and(|(i, _)| {
                i >= self.column_count || self.columns[i].kind != merge::Kind::BigInt
            })
        {
            return Err(Error::Invalid("group/sequence configuration"));
        }
        self.file_groups = file_groups;
        self.group_count = group_count;
        self.user_sequence = user_sequence;
        self.phase = Phase::Collecting;
        Ok(())
    }
    fn collecting<E>(&mut self) -> Result<(), Error<E>> {
        if self.phase != Phase::Collecting {
            return Err(Error::Invalid("cache phase"));
        }
        self.phase = Phase::Poison;
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn ingest<L, E, F: FnMut() -> Result<(), E>>(
        &mut self,
        input: LeasedBatch<L>,
        mapping: &Mapping,
        file: usize,
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        self.ingest_mapped(input, mapping, &[], file, work, checkpoint)
    }
    pub(super) fn ingest_mapped<L, E, F: FnMut() -> Result<(), E>>(
        &mut self,
        input: LeasedBatch<L>,
        mapping: &Mapping,
        partition: &[partition::Value<'_>],
        file: usize,
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        self.collecting()?;
        let result = self.ingest_inner(
            input.batch_ref(),
            BatchPosition {
                first: input
                    .first_physical_row()
                    .ok_or(Error::Invalid("physical ordinal required"))?,
                file,
            },
            mapping,
            partition,
            work,
            checkpoint,
        );
        // input's complete raw batch drops before its physical lease on every
        // path, including panic. No Arrow alias is copied into this owned cache.
        if result.is_ok() {
            self.phase = Phase::Collecting;
        }
        result
    }
    fn ingest_inner<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        batch: &RecordBatch,
        position: BatchPosition,
        mapping: &Mapping,
        partition: &[partition::Value<'_>],
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        let BatchPosition { first, file } = position;
        work.charge(1, checkpoint)?;
        if file >= self.file_count
            || self.complete[file]
            || first != self.file_rows[file]
            || batch.num_rows() > 256
            || mapping.target_count != self.column_count
            || mapping.source_count == 0
            || mapping.source_count > COLUMNS
            || mapping.selected_count != mapping.source_count + 3
            || mapping.selected_count > 35
            || batch.num_columns() != mapping.selected_count
        {
            return Err(Error::Invalid("physical batch"));
        }
        let mut used = [false; 35];
        for index in [mapping.key, mapping.sequence, mapping.kind]
            .into_iter()
            .chain(
                mapping.values[..mapping.source_count]
                    .iter()
                    .copied()
                    .filter(|i| *i != usize::MAX),
            )
        {
            work.charge(1, checkpoint)?;
            if index >= mapping.selected_count {
                return Err(Error::Invalid("physical mapping"));
            }
            let slot = used
                .get_mut(index)
                .ok_or(Error::Invalid("physical mapping"))?;
            if *slot {
                return Err(Error::Invalid("duplicate physical mapping"));
            }
            *slot = true;
        }
        for i in 0..mapping.source_count {
            work.charge(1, checkpoint)?;
            if mapping.values[i] == usize::MAX {
                return Err(Error::Invalid("missing original physical field"));
            }
        }
        if used[..mapping.selected_count].iter().any(|v| !v) {
            return Err(Error::Invalid("foreign physical field"));
        }
        if self
            .versions
            .last()
            .is_some_and(|v| self.file_groups[v.file] > self.file_groups[file])
        {
            return Err(Error::Invalid("noncontiguous partition visit"));
        }
        let key = batch
            .column(mapping.key)
            .as_any()
            .downcast_ref::<Int32Array>()
            .ok_or(Error::Invalid("key type"))?;
        let sequence = batch
            .column(mapping.sequence)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or(Error::Invalid("sequence type"))?;
        let kind = batch
            .column(mapping.kind)
            .as_any()
            .downcast_ref::<Int8Array>()
            .ok_or(Error::Invalid("kind type"))?;
        if key.null_count() != 0 || sequence.null_count() != 0 || kind.null_count() != 0 {
            return Err(Error::Invalid("null hidden field"));
        }
        for row in 0..batch.num_rows() {
            work.charge(1, checkpoint)?;
            if self.raw_rows == ROWS {
                return Err(Error::Limit("physical versions"));
            }
            let kind = kind.value(row);
            if !(0..=3).contains(&kind) {
                return Err(Error::Invalid("row kind"));
            }
            // Inspect every original physical scalar, including dropped fields,
            // before target normalization. Neither drops nor constants refund
            // original row/value limits or the monotonic physical row count.
            let mut source_row_bytes = 0usize;
            for source in 0..mapping.source_count {
                work.charge(1, checkpoint)?;
                let position = mapping.values[source];
                let value = read_value(batch, position, mapping.source_columns[source].kind, row)?;
                let bytes = value_bytes(value)?;
                source_row_bytes = add(source_row_bytes, bytes)?;
                if source_row_bytes > ROW_BYTES {
                    return Err(Error::Limit("source row value bytes"));
                }
                self.source_value_bytes = add(self.source_value_bytes, bytes)?;
                if self.source_value_bytes > VALUE_BYTES {
                    return Err(Error::Limit("source total value bytes"));
                }
                work.charge(bytes, checkpoint)?;
            }
            let start = self.cells.len();
            let mut row_bytes = 0usize;
            for target in 0..self.column_count {
                work.charge(1, checkpoint)?;
                let value = match mapping.target_reads[target] {
                    FieldRead::Identity { file_field } | FieldRead::IntToBigInt { file_field } => {
                        let source = file_field as usize;
                        if source >= mapping.source_count {
                            return Err(Error::Invalid("original logical ordinal"));
                        }
                        let value = read_value(
                            batch,
                            mapping.values[source],
                            mapping.source_columns[source].kind,
                            row,
                        )?;
                        if matches!(mapping.target_reads[target], FieldRead::IntToBigInt { .. }) {
                            match value {
                                merge::Value::Null => merge::Value::Null,
                                merge::Value::Int(v) => merge::Value::BigInt(i64::from(v)),
                                _ => return Err(Error::Invalid("widen source type")),
                            }
                        } else {
                            value
                        }
                    }
                    FieldRead::MissingNull => merge::Value::Null,
                    FieldRead::Partition { partition_field } => match partition
                        .get(partition_field as usize)
                        .ok_or(Error::Invalid("partition ordinal"))?
                    {
                        partition::Value::Null => merge::Value::Null,
                        partition::Value::Boolean(v) => merge::Value::Boolean(*v),
                        partition::Value::Int(v) => merge::Value::Int(*v),
                        partition::Value::BigInt(v) => merge::Value::BigInt(*v),
                        partition::Value::String(v) => merge::Value::String(v),
                        partition::Value::Date(_) => return Err(Error::Invalid("partition type")),
                    },
                };
                let bytes = value_bytes(value)?;
                row_bytes = add(row_bytes, bytes)?;
                if row_bytes > ROW_BYTES {
                    return Err(Error::Limit("target row value bytes"));
                }
                self.value_bytes = add(self.value_bytes, bytes)?;
                if self.value_bytes > VALUE_BYTES {
                    return Err(Error::Limit("target total value bytes"));
                }
                work.charge(bytes, checkpoint)?;
                let cell = match (self.columns[target].kind, value) {
                    (_, merge::Value::Null) => Cell::Null,
                    (merge::Kind::Boolean, merge::Value::Boolean(v)) => Cell::Boolean(v),
                    (merge::Kind::Int, merge::Value::Int(v)) => Cell::Int(v),
                    (merge::Kind::BigInt, merge::Value::BigInt(v)) => Cell::BigInt(v),
                    (merge::Kind::String, merge::Value::String(v)) => {
                        let end = add(self.text.len(), v.len())?;
                        if end > self.text.capacity() {
                            return Err(Error::Limit("text bytes"));
                        }
                        let cell = Cell::Text {
                            start: u32::try_from(self.text.len())
                                .map_err(|_| Error::Limit("text bytes"))?,
                            len: u32::try_from(v.len()).map_err(|_| Error::Limit("text bytes"))?,
                        };
                        self.text.push_str(v);
                        cell
                    }
                    _ => return Err(Error::Invalid("target value type")),
                };
                if self.cells.len() == self.cells.capacity() {
                    return Err(Error::Limit("cell slots"));
                }
                self.cells.push(cell);
            }
            let ordinal = first
                .checked_add(row as u64)
                .ok_or(Error::Limit("physical ordinal"))?;
            // Monotonic complete raw versions; DV compaction never refunds this.
            self.raw_rows = self
                .raw_rows
                .checked_add(1)
                .ok_or(Error::Limit("raw rows"))?;
            self.versions.push(Version {
                key: key.value(row),
                sequence: sequence.value(row),
                kind,
                file,
                physical_ordinal: ordinal,
                start,
            });
        }
        self.file_rows[file] = first
            .checked_add(batch.num_rows() as u64)
            .ok_or(Error::Limit("physical rows"))?;
        Ok(())
    }
    pub(super) fn complete_file<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        file: usize,
        actual: u64,
        declared: Option<u64>,
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<(), Error<E>> {
        self.collecting()?;
        work.charge(1, checkpoint)?;
        if file >= self.file_count
            || self.complete[file]
            || actual != self.file_rows[file]
            || declared.is_some_and(|n| n != actual)
        {
            return Err(Error::Invalid("physical EOF/count"));
        }
        self.complete[file] = true;
        self.phase = Phase::Collecting;
        Ok(())
    }
    pub(super) fn require_dv<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        work: &mut Work,
        check: &mut F,
    ) -> Result<(), Error<E>> {
        self.collecting()?;
        work.charge(self.file_count + 1, check)?;
        if self.raw_rows != 0
            || self.dv_required
            || self.complete[..self.file_count].iter().any(|n| *n)
        {
            return Err(Error::Invalid("DV cache initialization"));
        }
        self.dv_required = true;
        self.dv_done = [false; FILES];
        self.phase = Phase::Collecting;
        Ok(())
    }
    /// Called only after genuine complete_file EOF. NoDV is caller-proven from
    /// the complete association, never a failed lookup/parse. Cells/text stay
    /// allocated until Cache Drop; start offsets and raw/value counters persist.
    pub(super) fn apply_file_mask<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        file: usize,
        mask: Option<&[u64; ROWS.div_ceil(64)]>,
        work: &mut Work,
        check: &mut F,
    ) -> Result<(), Error<E>> {
        self.collecting()?;
        self.phase = Phase::Poison;
        work.charge(1, check)?;
        if file >= self.file_count
            || !self.dv_required
            || !self.complete[file]
            || self.dv_done[file]
            || self.file_rows[file] > ROWS as u64
        {
            return Err(Error::Invalid("DV file EOF/state"));
        }
        if let Some(mask) = mask {
            for (word_index, word) in mask.iter().enumerate() {
                work.charge(3, check)?;
                let first = word_index as u64 * 64;
                let valid = self.file_rows[file].saturating_sub(first).min(64);
                let allowed = if valid == 64 {
                    u64::MAX
                } else {
                    (1_u64 << valid) - 1
                };
                if *word & !allowed != 0 {
                    return Err(Error::Invalid("DV bit beyond actual EOF"));
                }
            }
            let count = self.versions.len();
            let mut output = 0;
            for index in 0..count {
                work.charge(4, check)?;
                let version = self.versions[index];
                let deleted = if version.file == file {
                    if version.physical_ordinal >= self.file_rows[file] {
                        return Err(Error::Invalid("DV cached ordinal"));
                    }
                    let ordinal = version.physical_ordinal as usize;
                    (mask[ordinal / 64] & (1_u64 << (ordinal % 64))) != 0
                } else {
                    false
                };
                if !deleted {
                    work.charge(size_of::<Version>(), check)?;
                    self.versions[output] = version;
                    output += 1;
                }
            }
            self.versions.truncate(output);
        }
        work.charge(1, check)?;
        self.dv_done[file] = true;
        self.phase = Phase::Collecting;
        Ok(())
    }
    pub(super) fn finish<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        work: &mut Work,
        checkpoint: &mut F,
    ) -> Result<merge::Stats, Error<E>> {
        self.collecting()?;
        work.charge(1, checkpoint)?;
        work.charge(self.file_count * 2, checkpoint)?;
        if !self.complete[..self.file_count].iter().all(|v| *v)
            || !self.dv_done[..self.file_count].iter().all(|v| *v)
        {
            return Err(Error::Invalid("incomplete selected files"));
        }
        // One aggregate pure subquota shared by every typed partition group.
        let mut pure_left = merge::Limits::default().max_work_steps;
        let mut values = Vec::new();
        let mut rows = Vec::new();
        let mut order = Vec::new();
        let mut sort = Vec::new();
        reserve(&mut values, ROWS * self.column_count)?;
        reserve(&mut rows, ROWS)?;
        reserve(&mut order, ROWS)?;
        reserve(&mut sort, ROWS)?;
        for cell in &self.cells {
            work.charge(1, checkpoint)?;
            values.push(match *cell {
                Cell::Null => merge::Value::Null,
                Cell::Boolean(v) => merge::Value::Boolean(v),
                Cell::Int(v) => merge::Value::Int(v),
                Cell::BigInt(v) => merge::Value::BigInt(v),
                Cell::Text { start, len } => {
                    let end = (start as usize)
                        .checked_add(len as usize)
                        .ok_or(Error::Invalid("text extent"))?;
                    // String's invariant preserves checked UTF8 across copies;
                    // get checks both boundaries without an uncharged full scan.
                    merge::Value::String(
                        self.text
                            .get(start as usize..end)
                            .ok_or(Error::Invalid("text extent"))?,
                    )
                }
            });
        }
        for version in &self.versions {
            work.charge(4, checkpoint)?;
            if version.file >= self.file_count
                || version.physical_ordinal >= self.file_rows[version.file]
            {
                return Err(Error::Invalid("cached physical provenance"));
            }
            let end = version
                .start
                .checked_add(self.column_count)
                .ok_or(Error::Invalid("cell extent"))?;
            rows.push(merge::Row {
                key: version.key,
                internal_sequence: version.sequence,
                kind: version.kind,
                values: values
                    .get(version.start..end)
                    .ok_or(Error::Invalid("cell extent"))?,
            });
        }
        work.charge(
            self.versions
                .len()
                .checked_mul(3)
                .ok_or(Error::Limit("work"))?,
            checkpoint,
        )?;
        order.resize(self.versions.len(), 0);
        sort.resize(self.versions.len(), 0);
        self.winners.resize(self.versions.len(), 0);
        let mut retained = 0usize;
        let mut stats = merge::Stats::default();
        let mut start = 0usize;
        let sequence_fields = [self.user_sequence.map_or(0, |(i, _)| i)];
        for group in 0..self.group_count {
            work.charge(1, checkpoint)?;
            let mut end = start;
            while end < self.versions.len() {
                work.charge(1, checkpoint)?;
                let actual = self.file_groups[self.versions[end].file] as usize;
                if actual < group {
                    return Err(Error::Invalid("partition group order"));
                }
                if actual != group {
                    break;
                }
                end += 1;
            }
            let count = end - start;
            let limits = merge::Limits {
                max_work_steps: pure_left.min(work.remaining()),
                ..Default::default()
            };
            let options = merge::Options {
                sequence: match self.user_sequence {
                    None => merge::Sequence::Internal,
                    Some((_, direction)) => merge::Sequence::UserFields {
                        fields: &sequence_fields,
                        direction,
                    },
                },
                ..Default::default()
            };
            let (kept, group_stats) = {
                let merged = merge::deduplicate(
                    merge::Input {
                        columns: &self.columns[..self.column_count],
                        rows: &rows[start..end],
                        options,
                    },
                    &mut order[..count],
                    &mut sort[..count],
                    &mut self.winners[retained..retained + count],
                    limits,
                    &mut *checkpoint,
                )
                .map_err(|error| match error {
                    merge::Error::Interrupted(cause) => Error::Interrupted(cause),
                    merge::Error::Invalid(s) => Error::Invalid(s),
                    merge::Error::Limit(s) => Error::Limit(s),
                    merge::Error::Unsupported(r) => Error::Merge(r),
                })?;
                (merged.indices().len(), merged.stats())
            };
            pure_left = pure_left
                .checked_sub(group_stats.charged_work_steps)
                .ok_or(Error::Limit("aggregate merge work"))?;
            work.charge(
                usize::try_from(group_stats.charged_work_steps)
                    .map_err(|_| Error::Limit("work"))?,
                checkpoint,
            )?;
            for index in &mut self.winners[retained..retained + kept] {
                work.charge(1, checkpoint)?;
                *index = index
                    .checked_add(start)
                    .filter(|i| *i < end)
                    .ok_or(Error::Invalid("group winner ordinal"))?;
            }
            retained = add(retained, kept)?;
            stats.supplied_rows = add(stats.supplied_rows, group_stats.supplied_rows)?;
            stats.distinct_keys = add(stats.distinct_keys, group_stats.distinct_keys)?;
            stats.logical_adds = add(stats.logical_adds, group_stats.logical_adds)?;
            stats.winning_retracts = add(stats.winning_retracts, group_stats.winning_retracts)?;
            stats.ignored_retracts = add(stats.ignored_retracts, group_stats.ignored_retracts)?;
            stats.charged_work_steps = stats
                .charged_work_steps
                .checked_add(group_stats.charged_work_steps)
                .ok_or(Error::Limit("work"))?;
            start = end;
        }
        if start != rows.len() {
            return Err(Error::Invalid("partition group coverage"));
        }
        for &index in &self.winners[..retained] {
            work.charge(1, checkpoint)?;
            let version = &self.versions[index];
            if !matches!(self.cells[version.start+self.key_column],Cell::Int(v) if v==version.key) {
                return Err(Error::Invalid("surviving logical/stored key"));
            }
        }
        self.winners.truncate(retained);
        self.phase = Phase::Sealed;
        Ok(stats)
    }
    pub(super) fn columns(&self) -> &[merge::Column] {
        &self.columns[..self.column_count]
    }
    pub(super) fn winner_count(&self) -> Option<usize> {
        if self.phase == Phase::Sealed {
            Some(self.winners.len())
        } else {
            None
        }
    }
    pub(super) fn winner_value(&self, ordinal: usize, column: usize) -> Option<merge::Value<'_>> {
        if column >= self.column_count {
            return None;
        }
        let version = self.winner(ordinal)?;
        Some(match *self.cells.get(version.start.checked_add(column)?)? {
            Cell::Null => merge::Value::Null,
            Cell::Boolean(value) => merge::Value::Boolean(value),
            Cell::Int(value) => merge::Value::Int(value),
            Cell::BigInt(value) => merge::Value::BigInt(value),
            Cell::Text { start, len } => {
                let end = (start as usize).checked_add(len as usize)?;
                merge::Value::String(self.text.get(start as usize..end)?)
            }
        })
    }
    pub(super) fn winner(&self, index: usize) -> Option<&Version> {
        if self.phase != Phase::Sealed {
            return None;
        }
        self.winners.get(index).and_then(|&i| self.versions.get(i))
    }
}

#[cfg(test)]
#[path = "pk_cache_tests.rs"]
mod tests;
