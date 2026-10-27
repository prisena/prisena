//! Borrowed finite field-ID compatibility before the existing checked reader.
//!
//! Original and selected Schemas remain caller-owned and paid. This module
//! measures no file, selects no source, applies no values/casts and grants no
//! Arrow, native, P/W or source-to-JAR authority. Physical descriptors must still
//! be checked against the ORIGINAL Schema before translating these logical slots.
//! Missing physical fields are not MissingNull: only an absent logical ID above
//! original.highest_field_id can qualify. Data NULL user sequences still refuse
//! in native/merge, and native partition groups remain mandatory. The finite
//! field/cast choices have source and independent Java observations, not a full
//! source-to-JAR rebuild, null-order/default/history proof or native acceptance.

use crate::append::ScalarKind;
use crate::json::{LogicalType, Schema};
use crate::merge::{Column, Direction, Kind};
use std::{fmt, mem::size_of};

const COLUMNS: usize = 32;
const KEY_BASE: i32 = 1_073_741_823;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldRead {
    /// Index into original.fields, never an Arrow or target ordinal.
    Identity { file_field: u8 },
    /// Copy an admitted source INT into target BIGINT; no unchecked Arrow cast.
    IntToBigInt { file_field: u8 },
    /// New nullable identity above original.highest_field_id, not a missing
    /// physical column which the original Schema declared.
    MissingNull,
    /// Index into the stable schema.partition_keys / admitted BinaryRow tuple.
    Partition { partition_field: u8 },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_columns: usize,
    pub max_name_bytes: usize,
    pub max_type_bytes: usize,
    pub max_options: usize,
    pub max_option_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_columns: COLUMNS,
            max_name_bytes: 255,
            max_type_bytes: 1024,
            max_options: 256,
            max_option_bytes: 8192,
            max_work_steps: 16 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Version,
    LogicalType,
    PrimaryKey,
    KeyChange,
    PartitionChange,
    OptionsChanged,
    TypeChange,
    NullabilityChange,
    MissingField,
    SequenceConfiguration,
    SequenceField,
    SequenceType,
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
            Self::Interrupted(_) => f.write_str("Paimon field mapping interrupted"),
            Self::Invalid(axis) => write!(f, "Invalid Paimon field mapping: {axis}"),
            Self::Unsupported(reason) => write!(f, "Unadmitted Paimon field mapping: {reason:?}"),
            Self::Limit(axis) => write!(f, "Paimon field mapping limit exceeded: {axis}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(cause) => Some(cause),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub struct FileFields<'a> {
    selected: &'a Schema,
    original: &'a Schema,
    reads: [FieldRead; COLUMNS],
    columns: [Column; COLUMNS],
    len: usize,
    key_target: usize,
    key_file: usize,
    user_sequence: Option<(usize, Direction)>,
    charged_work_steps: u64,
}
impl<'a> FileFields<'a> {
    pub fn selected_schema(&self) -> &'a Schema {
        self.selected
    }
    pub fn original_schema(&self) -> &'a Schema {
        self.original
    }
    pub fn reads(&self) -> &[FieldRead] {
        &self.reads[..self.len]
    }
    pub fn columns(&self) -> &[Column] {
        &self.columns[..self.len]
    }
    pub fn key_target(&self) -> usize {
        self.key_target
    }
    pub fn key_file(&self) -> usize {
        self.key_file
    }
    /// A native caller constructs merge::Sequence::UserFields using a local
    /// one-element index slice. Data NULL still refuses in native/merge checks.
    pub fn user_sequence(&self) -> Option<(usize, Direction)> {
        self.user_sequence
    }
    pub fn charged_work_steps(&self) -> u64 {
        self.charged_work_steps
    }
}
#[derive(Clone, Copy, Default)]
struct Keys {
    primary: [usize; COLUMNS],
    primary_len: usize,
    partition: [usize; COLUMNS],
    partition_len: usize,
    trimmed: usize,
}
struct Workspace {
    selected: [Column; COLUMNS],
    original: [Column; COLUMNS],
    selected_keys: Keys,
    original_keys: Keys,
}
struct Budget<F> {
    used: u64,
    limit: u64,
    checkpoint: F,
}
// Complete fixed data layouts used by this preflight/result. Generic callback,
// error captures and borrowed inputs are caller-paid; this is not machine stack,
// allocator metadata, native cohort, original P/W, or RSS qualification.
struct FixedStorage<'a> {
    _workspace: Workspace,
    _result: FileFields<'a>,
    _budget: Budget<()>,
}
pub fn working_storage_bytes() -> usize {
    size_of::<FixedStorage<'_>>()
}

impl<F> Budget<F> {
    fn charge<E>(&mut self, n: usize) -> Result<(), Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(Error::Interrupted)?;
        let n = u64::try_from(n).map_err(|_| Error::Limit("work"))?;
        let used = self.used.checked_add(n).ok_or(Error::Limit("work"))?;
        if used > self.limit {
            return Err(Error::Limit("work"));
        }
        self.used = used;
        Ok(())
    }
    fn equal<E>(&mut self, a: &str, b: &str) -> Result<bool, Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        self.charge(
            a.len()
                .checked_add(b.len())
                .and_then(|n| n.checked_add(1))
                .ok_or(Error::Limit("work"))?,
        )?;
        Ok(a == b)
    }
}
fn name<E, F: FnMut() -> Result<(), E>>(
    text: &str,
    limits: Limits,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>> {
    if text.len() > limits.max_name_bytes {
        return Err(Error::Limit("name bytes"));
    }
    budget.charge(text.len().checked_add(1).ok_or(Error::Limit("work"))?)?;
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(Error::Invalid("name"));
    }
    Ok(())
}
fn scalar<E, F: FnMut() -> Result<(), E>>(
    logical: &LogicalType,
    limits: Limits,
    budget: &mut Budget<F>,
) -> Result<Column, Error<E>> {
    let LogicalType::Scalar(text) = logical else {
        return Err(Error::Unsupported(Refusal::LogicalType));
    };
    if text.len() > limits.max_type_bytes {
        return Err(Error::Limit("type bytes"));
    }
    budget.charge(text.len().checked_add(32).ok_or(Error::Limit("work"))?)?;
    let (text, nullable) = text
        .strip_suffix(" NOT NULL")
        .map_or((text.as_str(), true), |s| (s, false));
    let kind = match text {
        "BOOLEAN" => ScalarKind::Boolean,
        "INT" => ScalarKind::Int,
        "BIGINT" => ScalarKind::BigInt,
        "STRING" => ScalarKind::String,
        _ => return Err(Error::Unsupported(Refusal::LogicalType)),
    };
    let kind = match kind {
        ScalarKind::Boolean => Kind::Boolean,
        ScalarKind::Int => Kind::Int,
        ScalarKind::BigInt => Kind::BigInt,
        ScalarKind::String => Kind::String,
    };
    Ok(Column { kind, nullable })
}
fn validate_schema<E, F: FnMut() -> Result<(), E>>(
    schema: &Schema,
    columns: &mut [Column; COLUMNS],
    limits: Limits,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>> {
    budget.charge(1)?;
    if schema.fields.is_empty() || schema.fields.len() > limits.max_columns {
        return Err(Error::Limit("columns"));
    }
    if schema.primary_keys.len() > limits.max_columns
        || schema.partition_keys.len() > limits.max_columns
    {
        return Err(Error::Limit("keys"));
    }
    if schema.options.len() > limits.max_options {
        return Err(Error::Limit("options"));
    }
    if schema.version != 3 {
        return Err(Error::Unsupported(Refusal::Version));
    }
    if schema.id < 0 || schema.highest_field_id < 0 || schema.highest_field_id >= KEY_BASE {
        return Err(Error::Invalid("Schema identity"));
    }
    for (i, field) in schema.fields.iter().enumerate() {
        budget.charge(1)?;
        name(&field.name, limits, budget)?;
        if field.id < 0 || field.id > schema.highest_field_id || field.id >= KEY_BASE {
            return Err(Error::Invalid("field ID"));
        }
        for previous in &schema.fields[..i] {
            budget.charge(1)?;
            if previous.id == field.id || budget.equal(&previous.name, &field.name)? {
                return Err(Error::Invalid("duplicate field identity"));
            }
        }
        columns[i] = scalar(&field.logical_type, limits, budget)?;
    }
    for (key, value) in &schema.options {
        budget.charge(1)?;
        name(key, limits, budget)?;
        if value.len() > limits.max_option_bytes {
            return Err(Error::Limit("option bytes"));
        }
        budget.charge(value.len().checked_add(1).ok_or(Error::Limit("work"))?)?;
    }
    Ok(())
}
fn find<E, F: FnMut() -> Result<(), E>>(
    schema: &Schema,
    text: &str,
    budget: &mut Budget<F>,
) -> Result<Option<usize>, Error<E>> {
    for (i, field) in schema.fields.iter().enumerate() {
        budget.charge(1)?;
        if budget.equal(&field.name, text)? {
            return Ok(Some(i));
        }
    }
    Ok(None)
}
fn keys<E, F: FnMut() -> Result<(), E>>(
    schema: &Schema,
    columns: &[Column; COLUMNS],
    keys: &mut Keys,
    limits: Limits,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>> {
    if schema.primary_keys.is_empty() {
        return Err(Error::Unsupported(Refusal::PrimaryKey));
    }
    for (i, text) in schema.primary_keys.iter().enumerate() {
        budget.charge(1)?;
        name(text, limits, budget)?;
        let field =
            find(schema, text, budget)?.ok_or(Error::Invalid("missing primary-key field"))?;
        for previous in &keys.primary[..i] {
            budget.charge(1)?;
            if *previous == field {
                return Err(Error::Invalid("duplicate primary key"));
            }
        }
        if columns[field].nullable {
            return Err(Error::Unsupported(Refusal::PrimaryKey));
        }
        keys.primary[i] = field;
    }
    keys.primary_len = schema.primary_keys.len();
    for (i, text) in schema.partition_keys.iter().enumerate() {
        budget.charge(1)?;
        name(text, limits, budget)?;
        let field = find(schema, text, budget)?.ok_or(Error::Invalid("missing partition field"))?;
        for previous in &keys.partition[..i] {
            budget.charge(1)?;
            if *previous == field {
                return Err(Error::Invalid("duplicate partition key"));
            }
        }
        let mut primary = false;
        for &candidate in &keys.primary[..keys.primary_len] {
            budget.charge(1)?;
            primary |= candidate == field;
        }
        if !primary {
            return Err(Error::Unsupported(Refusal::PrimaryKey));
        }
        keys.partition[i] = field;
    }
    keys.partition_len = schema.partition_keys.len();
    let mut count = 0;
    for &field in &keys.primary[..keys.primary_len] {
        budget.charge(1)?;
        let mut partition = false;
        for &candidate in &keys.partition[..keys.partition_len] {
            budget.charge(1)?;
            partition |= candidate == field;
        }
        if !partition {
            if columns[field].kind != Kind::Int {
                return Err(Error::Unsupported(Refusal::PrimaryKey));
            }
            keys.trimmed = field;
            count += 1;
        }
    }
    if count != 1 {
        return Err(Error::Unsupported(Refusal::PrimaryKey));
    }
    Ok(())
}
fn stable_keys<E, F: FnMut() -> Result<(), E>>(
    selected: &Schema,
    original: &Schema,
    workspace: &Workspace,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>> {
    let a = &workspace.selected_keys;
    let b = &workspace.original_keys;
    if a.primary_len != b.primary_len {
        return Err(Error::Unsupported(Refusal::KeyChange));
    }
    if a.partition_len != b.partition_len {
        return Err(Error::Unsupported(Refusal::PartitionChange));
    }
    for (left, right, refusal) in [
        (
            &a.primary[..a.primary_len],
            &b.primary[..b.primary_len],
            Refusal::KeyChange,
        ),
        (
            &a.partition[..a.partition_len],
            &b.partition[..b.partition_len],
            Refusal::PartitionChange,
        ),
    ] {
        budget.charge(1)?;
        for (&x, &y) in left.iter().zip(right) {
            budget.charge(1)?;
            if selected.fields[x].id != original.fields[y].id
                || workspace.selected[x] != workspace.original[y]
                || !budget.equal(&selected.fields[x].name, &original.fields[y].name)?
            {
                return Err(Error::Unsupported(refusal));
            }
        }
    }
    Ok(())
}
fn stable_options<E, F: FnMut() -> Result<(), E>>(
    selected: &Schema,
    original: &Schema,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>> {
    if selected.options.len() != original.options.len() {
        return Err(Error::Unsupported(Refusal::OptionsChanged));
    }
    for ((a, x), (b, y)) in selected.options.iter().zip(&original.options) {
        budget.charge(1)?;
        if !budget.equal(a, b)? || !budget.equal(x, y)? {
            return Err(Error::Unsupported(Refusal::OptionsChanged));
        }
    }
    Ok(())
}
fn sequence<E, F: FnMut() -> Result<(), E>>(
    schema: &Schema,
    columns: &[Column; COLUMNS],
    limits: Limits,
    budget: &mut Budget<F>,
) -> Result<Option<(usize, Direction)>, Error<E>> {
    let (mut field, mut direction) = (None, None);
    for (key, value) in &schema.options {
        budget.charge(1)?;
        if budget.equal(key, "sequence.field")? {
            field = Some(value.as_str());
        }
        if budget.equal(key, "sequence.field.sort-order")? {
            direction = Some(value.as_str());
        }
    }
    let (text, direction) = match (field, direction) {
        (None, None) => return Ok(None),
        (Some(text), Some(direction)) => (text, direction),
        _ => return Err(Error::Unsupported(Refusal::SequenceConfiguration)),
    };
    if text.len() > limits.max_name_bytes {
        return Err(Error::Limit("sequence field bytes"));
    }
    budget.charge(text.len().checked_add(1).ok_or(Error::Limit("work"))?)?;
    if text.is_empty() || text.as_bytes().contains(&b',') {
        return Err(Error::Unsupported(Refusal::SequenceField));
    }
    let direction = if budget.equal(direction, "ascending")? {
        Direction::Ascending
    } else if budget.equal(direction, "descending")? {
        Direction::Descending
    } else {
        return Err(Error::Unsupported(Refusal::SequenceConfiguration));
    };
    let index = find(schema, text, budget)?.ok_or(Error::Unsupported(Refusal::SequenceField))?;
    if columns[index].kind != Kind::BigInt {
        return Err(Error::Unsupported(Refusal::SequenceType));
    }
    Ok(Some((index, direction)))
}

/// Complete allocation-free logical preflight over already-paid original bytes.
/// The caller still proves which original Schema belongs to each captured file,
/// validates physical IDs/names/types and non-null user sequence values, keeps
/// typed partition groups separate, and supplies cumulative work/P/W ownership.
/// This finite sufficient missing-ID rule does not claim a general history proof.
pub fn plan_file_fields<'a, E, F: FnMut() -> Result<(), E>>(
    selected: &'a Schema,
    original: &'a Schema,
    limits: Limits,
    checkpoint: F,
) -> Result<FileFields<'a>, Error<E>> {
    let hard = Limits::default();
    if limits.max_columns > hard.max_columns
        || limits.max_name_bytes > hard.max_name_bytes
        || limits.max_type_bytes > hard.max_type_bytes
        || limits.max_options > hard.max_options
        || limits.max_option_bytes > hard.max_option_bytes
        || limits.max_work_steps > hard.max_work_steps
    {
        return Err(Error::Invalid("limits"));
    }
    let mut budget = Budget {
        used: 0,
        limit: limits.max_work_steps,
        checkpoint,
    };
    budget.charge(1)?;
    let empty = Column {
        kind: Kind::Unsupported,
        nullable: true,
    };
    let mut workspace = Workspace {
        selected: [empty; COLUMNS],
        original: [empty; COLUMNS],
        selected_keys: Keys::default(),
        original_keys: Keys::default(),
    };
    validate_schema(selected, &mut workspace.selected, limits, &mut budget)?;
    validate_schema(original, &mut workspace.original, limits, &mut budget)?;
    if original.id > selected.id || original.highest_field_id > selected.highest_field_id {
        return Err(Error::Invalid("Schema order"));
    }
    keys(
        selected,
        &workspace.selected,
        &mut workspace.selected_keys,
        limits,
        &mut budget,
    )?;
    keys(
        original,
        &workspace.original,
        &mut workspace.original_keys,
        limits,
        &mut budget,
    )?;
    stable_keys(selected, original, &workspace, &mut budget)?;
    stable_options(selected, original, &mut budget)?;
    let user = sequence(selected, &workspace.selected, limits, &mut budget)?;
    let old_user = sequence(original, &workspace.original, limits, &mut budget)?;
    match (user, old_user) {
        (None, None) => {}
        (Some((x, a)), Some((y, b)))
            if a == b && selected.fields[x].id == original.fields[y].id => {}
        _ => return Err(Error::Unsupported(Refusal::SequenceConfiguration)),
    }
    if selected.id == original.id {
        if selected.fields.len() != original.fields.len()
            || selected.highest_field_id != original.highest_field_id
        {
            return Err(Error::Invalid("same Schema ID layout"));
        }
        for (i, (a, b)) in selected.fields.iter().zip(&original.fields).enumerate() {
            budget.charge(1)?;
            if a.id != b.id
                || workspace.selected[i] != workspace.original[i]
                || !budget.equal(&a.name, &b.name)?
            {
                return Err(Error::Invalid("same Schema ID layout"));
            }
        }
    }
    let mut result = FileFields {
        selected,
        original,
        reads: [FieldRead::MissingNull; COLUMNS],
        columns: [empty; COLUMNS],
        len: selected.fields.len(),
        key_target: workspace.selected_keys.trimmed,
        key_file: workspace.original_keys.trimmed,
        user_sequence: user,
        charged_work_steps: 0,
    };
    for (i, field) in selected.fields.iter().enumerate() {
        budget.charge(1)?;
        result.columns[i] = workspace.selected[i];
        let mut partition = None;
        for (p, &index) in workspace.selected_keys.partition
            [..workspace.selected_keys.partition_len]
            .iter()
            .enumerate()
        {
            budget.charge(1)?;
            if index == i {
                partition = Some(p);
            }
        }
        if let Some(p) = partition {
            result.reads[i] = FieldRead::Partition {
                partition_field: u8::try_from(p).map_err(|_| Error::Limit("partition index"))?,
            };
            continue;
        }
        let mut source = None;
        for (j, previous) in original.fields.iter().enumerate() {
            budget.charge(1)?;
            if field.id == previous.id {
                source = Some(j);
                break;
            }
        }
        result.reads[i] = if let Some(j) = source {
            let old = workspace.original[j];
            let new = workspace.selected[i];
            if old.nullable != new.nullable {
                return Err(Error::Unsupported(Refusal::NullabilityChange));
            }
            let file_field = u8::try_from(j).map_err(|_| Error::Limit("field index"))?;
            if old.kind == new.kind {
                FieldRead::Identity { file_field }
            } else if old.kind == Kind::Int && new.kind == Kind::BigInt {
                FieldRead::IntToBigInt { file_field }
            } else {
                return Err(Error::Unsupported(Refusal::TypeChange));
            }
        } else if field.id > original.highest_field_id && workspace.selected[i].nullable {
            FieldRead::MissingNull
        } else {
            return Err(Error::Unsupported(Refusal::MissingField));
        };
    }
    budget.charge(1)?;
    result.charged_work_steps = budget.used;
    Ok(result)
}

#[cfg(test)]
#[path = "field_mapping_tests.rs"]
mod tests;
