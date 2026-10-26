//! Finite pure deduplicate merge over complete caller-admitted borrowed rows.
//!
//! This module grants no source, decoding, schema-evolution or native authority.
//! All input cells and three index buffers remain paid by their caller. Counts
//! describe supplied rows only, never a measured complete Snapshot population.

use std::alloc::Layout;
use std::cmp::Ordering;
use std::convert::Infallible;
use std::fmt;
use std::mem::size_of;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Boolean,
    Int,
    BigInt,
    String,
    Unsupported,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Column {
    pub kind: Kind,
    pub nullable: bool,
}
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    Null,
    Boolean(bool),
    Int(i32),
    BigInt(i64),
    String(&'a str),
}
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    /// Initial key profile: one non-null signed INT32, already schema-bound.
    pub key: i32,
    pub internal_sequence: i64,
    /// Authoritative hidden row-kind byte:0/2 add,1/3 retract.
    pub kind: i8,
    /// Complete logical payload, never a projection made before merge.
    pub values: &'a [Value<'a>],
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    Deduplicate,
    PartialUpdate,
    Aggregate,
    FirstRow,
    Unsupported,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Ascending,
    Descending,
}
#[derive(Clone, Copy, Debug)]
pub enum Sequence<'a> {
    Internal,
    /// Exactly one non-null BIGINT field is admitted; other shapes refuse.
    UserFields {
        fields: &'a [usize],
        direction: Direction,
    },
}
#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    pub engine: Engine,
    pub sequence: Sequence<'a>,
    pub ignore_delete: bool,
    pub snapshot_ordering: bool,
}
impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            engine: Engine::Deduplicate,
            sequence: Sequence::Internal,
            ignore_delete: false,
            snapshot_ordering: false,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub columns: &'a [Column],
    pub rows: &'a [Row<'a>],
    pub options: Options<'a>,
}

/// Every independent hard axis can only narrow. Their cross-product need not fit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_rows: usize,
    pub max_columns: usize,
    pub max_string_bytes: usize,
    pub max_row_value_bytes: usize,
    pub max_total_value_bytes: usize,
    pub max_key_bytes: usize,
    pub max_storage_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rows: 16_384,
            max_columns: 32,
            max_string_bytes: 64 * 1024,
            max_row_value_bytes: 2 * 1024 * 1024,
            max_total_value_bytes: 16 * 1024 * 1024,
            max_key_bytes: 64 * 1024,
            max_storage_bytes: 1024 * 1024,
            max_work_steps: 64 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    MergeEngine,
    SnapshotOrdering,
    ValueType,
    UserSequenceFields,
    UserSequenceType,
    UserSequenceNull,
    AmbiguousEqualSequence,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Unsupported(Refusal),
    Limit(&'static str),
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon PK merge interrupted"),
            Self::Invalid(reason) => write!(f, "Invalid Paimon PK merge input: {reason}"),
            Self::Unsupported(reason) => write!(f, "Unadmitted Paimon PK merge: {reason:?}"),
            Self::Limit(axis) => write!(f, "Paimon PK merge limit exceeded: {axis}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub supplied_rows: usize,
    pub distinct_keys: usize,
    pub logical_adds: usize,
    pub winning_retracts: usize,
    pub ignored_retracts: usize,
    /// Deterministic charged policy, not CPU measurements.
    pub charged_work_steps: u64,
}
#[derive(Debug)]
pub struct Merged<'a, 'out> {
    rows: &'a [Row<'a>],
    indices: &'out [usize],
    stats: Stats,
}
impl Merged<'_, '_> {
    pub fn indices(&self) -> &[usize] {
        self.indices
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn row(&self, ordinal: usize) -> Option<&Row<'_>> {
        self.indices
            .get(ordinal)
            .and_then(|&index| self.rows.get(index))
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    /// Each of order, sort and output requires this many usize slots.
    pub index_slots: usize,
    /// Three requested index prefixes plus inline Merged; not spare capacity,
    /// input/callback storage, allocator controls, machine stack or native P/W.
    pub requested_storage_bytes: usize,
}
fn policy<E>(limits: Limits) -> Result<(), Error<E>> {
    let hard = Limits::default();
    macro_rules! ceilings { ($($field:ident),+) => { $(if limits.$field>hard.$field { return Err(Error::Invalid("limits")); })+ }; }
    ceilings!(
        max_rows,
        max_columns,
        max_string_bytes,
        max_row_value_bytes,
        max_total_value_bytes,
        max_key_bytes,
        max_storage_bytes,
        max_work_steps
    );
    Ok(())
}
fn quote_inner<E>(rows: usize, limits: Limits) -> Result<StorageQuote, Error<E>> {
    policy(limits)?;
    if rows > limits.max_rows {
        return Err(Error::Limit("rows"));
    }
    let keys = rows
        .checked_mul(size_of::<i32>())
        .ok_or(Error::Limit("key bytes"))?;
    if keys > limits.max_key_bytes {
        return Err(Error::Limit("key bytes"));
    }
    let indices = Layout::array::<usize>(rows).map_err(|_| Error::Limit("index storage"))?;
    let bytes = indices
        .size()
        .checked_mul(3)
        .and_then(|n| n.checked_add(size_of::<Merged<'_, '_>>()))
        .ok_or(Error::Limit("index storage"))?;
    if bytes > limits.max_storage_bytes {
        return Err(Error::Limit("index storage"));
    }
    Ok(StorageQuote {
        index_slots: rows,
        requested_storage_bytes: bytes,
    })
}
/// Pure quote before caller allocation; it creates no credit, input or buffers.
pub fn storage_quote(rows: usize, limits: Limits) -> Result<StorageQuote, Error<Infallible>> {
    quote_inner(rows, limits)
}

struct Budget<'a, F> {
    used: u64,
    limit: u64,
    checkpoint: &'a mut F,
}
impl<F> Budget<'_, F> {
    fn charge<E>(&mut self, steps: usize) -> Result<(), Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(Error::Interrupted)?;
        let steps = u64::try_from(steps).map_err(|_| Error::Limit("work"))?;
        let used = self.used.checked_add(steps).ok_or(Error::Limit("work"))?;
        if used > self.limit {
            return Err(Error::Limit("work"));
        }
        self.used = used;
        Ok(())
    }
}
fn is_add(kind: i8) -> bool {
    matches!(kind, 0 | 2)
}
fn user_field<E, F: FnMut() -> Result<(), E>>(
    input: &Input<'_>,
    limits: Limits,
    budget: &mut Budget<'_, F>,
) -> Result<Option<(usize, Direction)>, Error<E>> {
    budget.charge(1)?;
    if input.options.engine != Engine::Deduplicate {
        return Err(Error::Unsupported(Refusal::MergeEngine));
    }
    if input.options.snapshot_ordering {
        return Err(Error::Unsupported(Refusal::SnapshotOrdering));
    }
    if input.columns.is_empty() || input.columns.len() > limits.max_columns {
        return Err(Error::Limit("columns"));
    }
    for column in input.columns {
        budget.charge(1)?;
        if column.kind == Kind::Unsupported {
            return Err(Error::Unsupported(Refusal::ValueType));
        }
    }
    match input.options.sequence {
        Sequence::Internal => Ok(None),
        Sequence::UserFields { fields, direction } => {
            if fields.len() != 1 {
                return Err(Error::Unsupported(Refusal::UserSequenceFields));
            }
            let index = fields[0];
            let column = input
                .columns
                .get(index)
                .ok_or(Error::Unsupported(Refusal::UserSequenceFields))?;
            if column.kind != Kind::BigInt {
                return Err(Error::Unsupported(Refusal::UserSequenceType));
            }
            Ok(Some((index, direction)))
        }
    }
}
fn value_bytes<E>(value: Value<'_>, kind: Kind, limits: Limits) -> Result<usize, Error<E>> {
    match (value, kind) {
        (Value::Null, _) => Ok(0),
        (Value::Boolean(_), Kind::Boolean) => Ok(1),
        (Value::Int(_), Kind::Int) => Ok(4),
        (Value::BigInt(_), Kind::BigInt) => Ok(8),
        (Value::String(value), Kind::String) => {
            if value.len() > limits.max_string_bytes {
                return Err(Error::Limit("string bytes"));
            }
            Ok(value.len())
        }
        _ => Err(Error::Invalid("value type")),
    }
}
fn validate_rows<E, F: FnMut() -> Result<(), E>>(
    input: &Input<'_>,
    user: Option<(usize, Direction)>,
    limits: Limits,
    budget: &mut Budget<'_, F>,
) -> Result<(), Error<E>> {
    let mut total = 0usize;
    for row in input.rows {
        budget.charge(1)?;
        if !matches!(row.kind, 0..=3) {
            return Err(Error::Invalid("row kind"));
        }
        if row.values.len() != input.columns.len() {
            return Err(Error::Invalid("row arity"));
        }
        let mut row_bytes = 0usize;
        for (&value, column) in row.values.iter().zip(input.columns) {
            budget.charge(1)?;
            let bytes = value_bytes(value, column.kind, limits)?;
            budget.charge(bytes)?;
            row_bytes = row_bytes
                .checked_add(bytes)
                .ok_or(Error::Limit("row value bytes"))?;
            if row_bytes > limits.max_row_value_bytes {
                return Err(Error::Limit("row value bytes"));
            }
            total = total
                .checked_add(bytes)
                .ok_or(Error::Limit("total value bytes"))?;
            if total > limits.max_total_value_bytes {
                return Err(Error::Limit("total value bytes"));
            }
        }
        if let Some((index, _)) = user
            && matches!(row.values[index], Value::Null)
        {
            return Err(Error::Unsupported(Refusal::UserSequenceNull));
        }
    }
    Ok(())
}
fn compare<E, F: FnMut() -> Result<(), E>>(
    left: &Row<'_>,
    right: &Row<'_>,
    user: Option<(usize, Direction)>,
    budget: &mut Budget<'_, F>,
) -> Result<Ordering, Error<E>> {
    // Charge all four fixed comparisons before inspecting keys or sequence.
    budget.charge(4)?;
    let mut order = left.key.cmp(&right.key);
    if order == Ordering::Equal
        && let Some((index, direction)) = user
    {
        let (Value::BigInt(a), Value::BigInt(b)) = (left.values[index], right.values[index]) else {
            return Err(Error::Invalid("user sequence value"));
        };
        order = a.cmp(&b);
        if direction == Direction::Descending {
            order = order.reverse();
        }
    }
    if order == Ordering::Equal {
        order = left.internal_sequence.cmp(&right.internal_sequence);
    }
    if order == Ordering::Equal {
        order = is_add(left.kind).cmp(&is_add(right.kind));
    }
    Ok(order)
}
fn sort_indices<E, F: FnMut() -> Result<(), E>>(
    rows: &[Row<'_>],
    order: &mut [usize],
    scratch: &mut [usize],
    user: Option<(usize, Direction)>,
    budget: &mut Budget<'_, F>,
) -> Result<(), Error<E>> {
    let n = rows.len();
    for (index, slot) in order[..n].iter_mut().enumerate() {
        budget.charge(1)?;
        *slot = index;
    }
    let mut width = 1usize;
    while width < n {
        budget.charge(1)?;
        let mut start = 0usize;
        while start < n {
            let middle = start
                .checked_add(width)
                .ok_or(Error::Limit("sort index"))?
                .min(n);
            let end = middle
                .checked_add(width)
                .ok_or(Error::Limit("sort index"))?
                .min(n);
            let (mut left, mut right, mut out) = (start, middle, start);
            while left < middle && right < end {
                let take_left = compare(&rows[order[left]], &rows[order[right]], user, budget)?
                    != Ordering::Greater;
                budget.charge(1)?;
                scratch[out] = if take_left {
                    let index = order[left];
                    left += 1;
                    index
                } else {
                    let index = order[right];
                    right += 1;
                    index
                };
                out += 1;
            }
            while left < middle {
                budget.charge(1)?;
                scratch[out] = order[left];
                left += 1;
                out += 1;
            }
            while right < end {
                budget.charge(1)?;
                scratch[out] = order[right];
                right += 1;
                out += 1;
            }
            start = end;
        }
        // One bounded precharged copy; the next phase/checkpoint remains fallible.
        budget.charge(n)?;
        order[..n].copy_from_slice(&scratch[..n]);
        width = width.checked_mul(2).ok_or(Error::Limit("sort width"))?;
    }
    Ok(())
}
fn equal_payload<E, F: FnMut() -> Result<(), E>>(
    left: &[Value<'_>],
    right: &[Value<'_>],
    budget: &mut Budget<'_, F>,
) -> Result<bool, Error<E>> {
    for (&a, &b) in left.iter().zip(right) {
        budget.charge(1)?;
        let equal = match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Boolean(a), Value::Boolean(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::BigInt(a), Value::BigInt(b)) => a == b,
            (Value::String(a), Value::String(b)) => {
                let bytes = a
                    .len()
                    .checked_add(b.len())
                    .ok_or(Error::Limit("comparison bytes"))?;
                budget.charge(bytes)?;
                a == b
            }
            _ => false,
        };
        if !equal {
            return Ok(false);
        }
    }
    Ok(true)
}
fn surviving_values<E, F: FnMut() -> Result<(), E>>(
    row: &Row<'_>,
    columns: &[Column],
    budget: &mut Budget<'_, F>,
) -> Result<(), Error<E>> {
    for (value, column) in row.values.iter().zip(columns) {
        budget.charge(1)?;
        if !column.nullable && matches!(value, Value::Null) {
            return Err(Error::Invalid("null surviving value"));
        }
    }
    Ok(())
}

/// Return surviving add representatives in ascending INT32 key order. Equivalent
/// tied adds have no unique physical KV precedence. Errors leave output unchanged;
/// scratch contents are unspecified. Caller proves complete input/source admission.
/// A final precharged bounded copy follows the last cooperative checkpoint.
pub fn deduplicate<'a, 'out, E, F: FnMut() -> Result<(), E>>(
    input: Input<'a>,
    order: &mut [usize],
    sort: &mut [usize],
    output: &'out mut [usize],
    limits: Limits,
    checkpoint: &mut F,
) -> Result<Merged<'a, 'out>, Error<E>> {
    let quote = quote_inner(input.rows.len(), limits)?;
    let n = quote.index_slots;
    if order.len() < n || sort.len() < n || output.len() < n {
        return Err(Error::Limit("index slots"));
    }
    let mut budget = Budget {
        used: 0,
        limit: limits.max_work_steps,
        checkpoint,
    };
    let user = user_field(&input, limits, &mut budget)?;
    validate_rows(&input, user, limits, &mut budget)?;
    sort_indices(input.rows, order, sort, user, &mut budget)?;
    let mut stats = Stats {
        supplied_rows: n,
        ..Stats::default()
    };
    let (mut start, mut retained) = (0usize, 0usize);
    while start < n {
        budget.charge(1)?;
        let mut end = start + 1;
        while end < n {
            budget.charge(1)?;
            if input.rows[order[end]].key != input.rows[order[start]].key {
                break;
            }
            end += 1;
        }
        stats.distinct_keys += 1;
        let mut candidate = None;
        for &index in &order[start..end] {
            budget.charge(1)?;
            if input.options.ignore_delete && !is_add(input.rows[index].kind) {
                stats.ignored_retracts += 1;
            } else {
                candidate = Some(index);
            }
        }
        if let Some(index) = candidate {
            let chosen = &input.rows[index];
            if is_add(chosen.kind) {
                surviving_values(chosen, input.columns, &mut budget)?;
                for &other in &order[start..end] {
                    budget.charge(1)?;
                    if other != index
                        && is_add(input.rows[other].kind)
                        && compare(&input.rows[other], chosen, user, &mut budget)?
                            == Ordering::Equal
                    {
                        surviving_values(&input.rows[other], input.columns, &mut budget)?;
                        if !equal_payload(input.rows[other].values, chosen.values, &mut budget)? {
                            return Err(Error::Unsupported(Refusal::AmbiguousEqualSequence));
                        }
                    }
                }
                budget.charge(1)?;
                sort[retained] = index;
                retained += 1;
            } else {
                stats.winning_retracts += 1;
            }
        }
        start = end;
    }
    // No output is written until every fallible validation/comparison succeeds.
    // Nothing after this bounded copy can refuse or call a callback.
    budget.charge(retained.checked_add(1).ok_or(Error::Limit("work"))?)?;
    stats.logical_adds = retained;
    stats.charged_work_steps = budget.used;
    output[..retained].copy_from_slice(&sort[..retained]);
    Ok(Merged {
        rows: input.rows,
        indices: &output[..retained],
        stats,
    })
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
