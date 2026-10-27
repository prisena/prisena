//! Private pre-Arrow mapping for the finite original-to-selected PK profile.
//!
//! This checks the materialized schema, not raw Thrift logical-type presence.
//! The caller MUST subsequently use reader_with_flat_signed_int8; that checked
//! public seam separately refuses legacy-only annotations before any Arrow read.

use parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use parquet::schema::types::SchemaDescriptor;
use prisena_paimon::{field_mapping, json, merge};

use super::pk_cache::{self, Mapping, Work};

const COLUMNS: usize = 32;
const PHYSICAL: usize = 35;
const KEY_BASE: i32 = 1_073_741_823;
const SEQUENCE_ID: i32 = 2_147_483_646;
const KIND_ID: i32 = 2_147_483_645;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error<E> {
    Schema,
    Limit,
    Work,
    Interrupted(E),
}
#[derive(Clone, Copy)]
pub(super) struct Bound {
    pub mapping: Mapping,
    pub selected: [usize; PHYSICAL],
    pub columns: [merge::Column; COLUMNS],
    pub user_sequence: Option<(usize, merge::Direction)>,
    #[cfg(test)]
    pub column_count: usize,
    #[cfg(test)]
    pub key_column: usize,
}
// Every bounded walk/checkpoint and dynamic byte comparison uses the SAME
// execution Work as input copying, pure merge and output. No per-file reset.
fn charge<E, F: FnMut() -> Result<(), E>>(
    work: &mut Work,
    checkpoint: &mut F,
    steps: usize,
) -> Result<(), Error<E>> {
    work.charge(steps, checkpoint).map_err(|error| match error {
        pk_cache::Error::Interrupted(cause) => Error::Interrupted(cause),
        // Work::charge can otherwise only refuse the cumulative work limit.
        _ => Error::Work,
    })
}
fn equal<E, F: FnMut() -> Result<(), E>>(
    a: &str,
    b: &str,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<bool, Error<E>> {
    charge(work, checkpoint, 1 + a.len() + b.len())?;
    Ok(a == b)
}
fn scalar<E, F: FnMut() -> Result<(), E>>(
    field: &json::SchemaField,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<merge::Column, Error<E>> {
    let json::LogicalType::Scalar(text) = &field.logical_type else {
        return Err(Error::Schema);
    };
    if text.len() > 16 {
        return Err(Error::Schema);
    }
    // One suffix scan and at most four closed scalar-name comparisons.
    charge(work, checkpoint, 1 + 5 * text.len() + " NOT NULL".len())?;
    let (text, nullable) = text
        .strip_suffix(" NOT NULL")
        .map_or((text.as_str(), true), |t| (t, false));
    let kind = match text {
        "BOOLEAN" => merge::Kind::Boolean,
        "INT" => merge::Kind::Int,
        "BIGINT" => merge::Kind::BigInt,
        "STRING" => merge::Kind::String,
        _ => return Err(Error::Schema),
    };
    Ok(merge::Column { kind, nullable })
}
/// No containers are allocated. Complete typed field extents are bounded before
/// source-controlled names or primitive/logical descriptors are inspected.
#[cfg(test)]
pub(super) fn bind<E, F: FnMut() -> Result<(), E>>(
    physical: &SchemaDescriptor,
    logical: &json::Schema,
    key_column: usize,
    stored_key_id: i32,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<Bound, Error<E>> {
    bind_file(
        physical,
        logical,
        logical,
        key_column,
        stored_key_id,
        work,
        checkpoint,
    )
}
/// The borrowed pure plan retains ORIGINAL logical ordinals. Physical positions
/// are resolved in a separate source_values array; no ordinal is overwritten.
pub(super) fn bind_file<E, F: FnMut() -> Result<(), E>>(
    physical: &SchemaDescriptor,
    selected: &json::Schema,
    logical: &json::Schema,
    key_column: usize,
    stored_key_id: i32,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<Bound, Error<E>> {
    charge(work, checkpoint, 1)?;
    let plan = field_mapping::plan_file_fields(
        selected,
        logical,
        field_mapping::Limits {
            max_work_steps: work
                .remaining()
                .min(field_mapping::Limits::default().max_work_steps),
            ..Default::default()
        },
        &mut *checkpoint,
    )
    .map_err(|e| match e {
        field_mapping::Error::Interrupted(cause) => Error::Interrupted(cause),
        field_mapping::Error::Limit("work") => Error::Work,
        _ => Error::Schema,
    })?;
    charge(
        work,
        checkpoint,
        usize::try_from(plan.charged_work_steps()).map_err(|_| Error::Work)?,
    )?;
    if plan.key_target() != key_column {
        return Err(Error::Schema);
    }
    let file_key = plan.key_file();
    if logical.fields.is_empty()
        || logical.fields.len() > COLUMNS
        || file_key >= logical.fields.len()
        || selected.fields.len() > COLUMNS
    {
        return Err(Error::Schema);
    }
    let root = physical.root_schema();
    if root.is_primitive() {
        return Err(Error::Schema);
    }
    let fields = root.get_fields();
    if fields.len() > PHYSICAL {
        return Err(Error::Limit);
    }
    if fields.len() != logical.fields.len() + 3 || physical.num_columns() != fields.len() {
        return Err(Error::Schema);
    }
    let key = &logical.fields[file_key];
    if key.name.len() > 255
        || key.id < 0
        || key.id >= KEY_BASE
        || key.id.checked_add(KEY_BASE) != Some(stored_key_id)
        || stored_key_id >= i32::MAX - 5
    {
        return Err(Error::Schema);
    }
    let mut bound = Bound {
        mapping: Mapping {
            key: usize::MAX,
            sequence: usize::MAX,
            kind: usize::MAX,
            values: [usize::MAX; COLUMNS],
            source_columns: [merge::Column {
                kind: merge::Kind::Unsupported,
                nullable: true,
            }; COLUMNS],
            source_count: logical.fields.len(),
            target_reads: [field_mapping::FieldRead::MissingNull; COLUMNS],
            target_count: selected.fields.len(),
            selected_count: fields.len(),
        },
        selected: [0; PHYSICAL],
        user_sequence: plan.user_sequence(),
        columns: [merge::Column {
            kind: merge::Kind::Unsupported,
            nullable: true,
        }; COLUMNS],
        #[cfg(test)]
        column_count: selected.fields.len(),
        #[cfg(test)]
        key_column,
    };
    charge(
        work,
        checkpoint,
        selected.fields.len().checked_mul(2).ok_or(Error::Work)?,
    )?;
    bound.columns[..selected.fields.len()].copy_from_slice(plan.columns());
    bound.mapping.target_reads[..selected.fields.len()].copy_from_slice(plan.reads());
    for (index, declared) in logical.fields.iter().enumerate() {
        charge(work, checkpoint, 1)?;
        if declared.name.is_empty()
            || declared.name.len() > 255
            || declared.id < 0
            || declared.id >= KEY_BASE
        {
            return Err(Error::Schema);
        }
        for previous in &logical.fields[..index] {
            charge(work, checkpoint, 1)?;
            if previous.id == declared.id
                || equal(&previous.name, &declared.name, work, checkpoint)?
            {
                return Err(Error::Schema);
            }
        }
        bound.mapping.source_columns[index] = scalar(declared, work, checkpoint)?;
    }
    charge(work, checkpoint, 1)?;
    if bound.mapping.source_columns[file_key]
        != (merge::Column {
            kind: merge::Kind::Int,
            nullable: false,
        })
    {
        return Err(Error::Schema);
    }
    for (position, field) in fields.iter().enumerate() {
        charge(work, checkpoint, 1)?;
        let info = field.get_basic_info();
        if !field.is_primitive()
            || !info.has_id()
            || !info.has_repetition()
            || info.name().len() > 260
            || info.repetition() == Repetition::REPEATED
        {
            return Err(Error::Schema);
        }
        for previous in &fields[..position] {
            charge(work, checkpoint, 1)?;
            if previous.get_basic_info().id() == info.id() {
                return Err(Error::Schema);
            }
        }
        bound.selected[position] = position;
        if info.id() == stored_key_id {
            // Prefix comparison plus complete remaining-key equality are prepaid.
            charge(
                work,
                checkpoint,
                1 + "_KEY_".len() + info.name().len() + key.name.len(),
            )?;
            if info.repetition() != Repetition::REQUIRED
                || field.get_physical_type() != PhysicalType::INT32
                || info.logical_type_ref().is_some()
                || info.converted_type() != ConvertedType::NONE
                || info.name().strip_prefix("_KEY_") != Some(key.name.as_str())
            {
                return Err(Error::Schema);
            }
            bound.mapping.key = position;
        } else if info.id() == SEQUENCE_ID {
            if !equal(info.name(), "_SEQUENCE_NUMBER", work, checkpoint)?
                || info.repetition() != Repetition::REQUIRED
                || field.get_physical_type() != PhysicalType::INT64
                || info.logical_type_ref().is_some()
                || info.converted_type() != ConvertedType::NONE
            {
                return Err(Error::Schema);
            }
            bound.mapping.sequence = position;
        } else if info.id() == KIND_ID {
            if !equal(info.name(), "_VALUE_KIND", work, checkpoint)?
                || info.repetition() != Repetition::REQUIRED
                || field.get_physical_type() != PhysicalType::INT32
                || !matches!(
                    info.logical_type_ref(),
                    Some(LogicalType::Integer(value)) if value.bit_width == 8 && value.is_signed
                )
                || info.converted_type() != ConvertedType::INT_8
            {
                return Err(Error::Schema);
            }
            bound.mapping.kind = position;
        } else {
            let mut index = None;
            for (ordinal, declared) in logical.fields.iter().enumerate() {
                charge(work, checkpoint, 1)?;
                if declared.id == info.id() {
                    index = Some(ordinal);
                    break;
                }
            }
            let index = index.ok_or(Error::Schema)?;
            let declared = &logical.fields[index];
            if !equal(info.name(), &declared.name, work, checkpoint)? {
                return Err(Error::Schema);
            }
            let kind = bound.mapping.source_columns[index].kind;
            let expected = match kind {
                merge::Kind::Boolean => PhysicalType::BOOLEAN,
                merge::Kind::Int => PhysicalType::INT32,
                merge::Kind::BigInt => PhysicalType::INT64,
                merge::Kind::String => PhysicalType::BYTE_ARRAY,
                merge::Kind::Unsupported => return Err(Error::Schema),
            };
            charge(work, checkpoint, 1)?;
            let expected_repetition = if bound.mapping.source_columns[index].nullable {
                Repetition::OPTIONAL
            } else {
                Repetition::REQUIRED
            };
            if field.get_physical_type() != expected || info.repetition() != expected_repetition {
                return Err(Error::Schema);
            }
            match kind {
                merge::Kind::String
                    if !matches!(info.logical_type_ref(), Some(LogicalType::String))
                        || info.converted_type() != ConvertedType::UTF8 =>
                {
                    return Err(Error::Schema);
                }
                merge::Kind::String => {}
                _ if info.logical_type_ref().is_some()
                    || info.converted_type() != ConvertedType::NONE =>
                {
                    return Err(Error::Schema);
                }
                _ => {}
            }
            // This finite physical profile matches ORIGINAL repetition exactly.
            // Target surviving-add nullability remains the separate merge rule.
            bound.mapping.values[index] = position;
        }
    }
    charge(work, checkpoint, 3 + logical.fields.len())?;
    if [
        bound.mapping.key,
        bound.mapping.sequence,
        bound.mapping.kind,
    ]
    .into_iter()
    .any(|i| i == usize::MAX)
    {
        return Err(Error::Schema);
    }
    // The fourteen observed files all store complete original fields plus
    // three hidden fields. Formal reader mapping injects manifest constants,
    // but this finite physical gate does not qualify omitted stored partitions.
    for index in 0..logical.fields.len() {
        charge(work, checkpoint, 1)?;
        if bound.mapping.values[index] == usize::MAX {
            return Err(Error::Schema);
        }
    }
    Ok(bound)
}

#[cfg(test)]
#[path = "pk_mapping_tests.rs"]
mod tests;
