//! Original flat mapping identity and official read-plan/fixer handoff. No I/O,
//! replay algorithm, default reader, metadata cache or independent source exists.
use super::range_reader::{HeldRangePrepared, HeldReadMetadata, RangeError};
use super::{ConstructorError, original_input};
use delta_kernel::engine::arrow_utils::{ReorderIndex, parquet_read_plan};
use delta_kernel::schema::{DataType as KernelType, MetadataValue, SchemaRef, StructType};
use deltalake_core::arrow::datatypes::{DataType, Fields};
use deltalake_core::delta_datafusion::native_layout;
use prisena_delta::DeltaInspection;
use prisena_plugin_sdk::blocking_source::ScanCheckpoint;
use prisena_plugin_sdk::query_funding::{QueryWorkingOwner, WorkingLease};
use serde::Deserialize;
use std::{borrow::Cow, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    Name,
    Id,
}
pub(super) fn mode(i: &DeltaInspection) -> Option<Mode> {
    // Only used after the original protocol/profile check; the configuration
    // string alone grants no source, layout or reader authority.
    match i
        .metadata
        .configuration
        .get("delta.columnMapping.mode")
        .and_then(Option::as_deref)
    {
        Some("name") => Some(Mode::Name),
        Some("id") => Some(Mode::Id),
        _ => None,
    }
}
fn add(a: usize, b: usize) -> Result<usize, ConstructorError> {
    a.checked_add(b)
        .ok_or(ConstructorError::Profile("mapping arithmetic"))
}
/// Exact lowercase UTF-8 length through the allocation-free char iterator.
/// Contextual Greek sigma has the same byte width as the simple mapping.
/// Original to_lowercase allocates the initial source-length Vec, already paid
/// by schema_unit; only non-ASCII amortized growth is additional here.
fn lowercase_growth(name: &str) -> Result<usize, ConstructorError> {
    if name.is_ascii() {
        return Ok(0);
    }
    let lower = name
        .chars()
        .flat_map(char::to_lowercase)
        .try_fold(0, |n, ch| add(n, ch.len_utf8()))?;
    lower
        .max(8)
        .checked_mul(4)
        .ok_or(ConstructorError::Profile("mapping lowercase arithmetic"))
}
/// A conservative allocation-free uniqueness check. Sigma/final-sigma are
/// unified so any context-dependent official lowercase equality also rejects
/// here before a formatted kernel duplicate-name error can allocate.
pub(super) fn logical_names_overlap(a: &str, b: &str) -> bool {
    let fold = |ch| if ch == 'ς' { 'σ' } else { ch };
    a.chars()
        .flat_map(char::to_lowercase)
        .map(fold)
        .eq(b.chars().flat_map(char::to_lowercase).map(fold))
}
pub(super) fn layout(
    i: &DeltaInspection,
) -> Result<Option<native_layout::MappedInputLayout>, ConstructorError> {
    if mode(i).is_none() {
        return Ok(None);
    }
    let mut out = native_layout::MappedInputLayout::default();
    for node in i.metadata.schema.nodes.iter().skip(1) {
        out.logical_lowercase_growth =
            add(out.logical_lowercase_growth, lowercase_growth(&node.name)?)?;
        out.physical_name_bytes = add(
            out.physical_name_bytes,
            node.physical_name
                .as_deref()
                .ok_or(ConstructorError::Profile("original physical name"))?
                .len(),
        )?;
        let id = node
            .mapping_id
            .filter(|id| (1..=i32::MAX as u64).contains(id))
            .ok_or(ConstructorError::Profile("original mapping id"))?;
        out.id_digits = add(out.id_digits, id.ilog10() as usize + 1)?;
    }
    Ok(Some(out))
}
#[derive(Deserialize)]
struct Action<'a> {
    #[serde(rename = "metaData", borrow)]
    metadata: Option<Metadata<'a>>,
}
#[derive(Deserialize)]
struct Metadata<'a> {
    #[serde(borrow, default)]
    configuration: Configuration<'a>,
}
#[derive(Deserialize, Default)]
struct Configuration<'a> {
    #[serde(rename = "delta.columnMapping.mode", borrow, default)]
    mode: Option<Cow<'a, str>>,
}
fn same_mode(actual: Option<&str>, expected: Option<Mode>) -> bool {
    matches!(
        (actual, expected),
        (None | Some("none"), None)
            | (Some("name"), Some(Mode::Name))
            | (Some("id"), Some(Mode::Id))
    )
}
/// New, separately paid SliceRead pass over the existing captured JSON. Each
/// line's escape scratch minimum8/growth plus decoded mode String is bounded
/// independently; IgnoredAny never materializes schema/actions/unknown maps.
/// Sum of line extents is the original aggregate; no old tags allowance pays it.
pub(super) fn history_quote(i: &DeltaInspection) -> Result<usize, ConstructorError> {
    let bytes = i
        .captured_logs
        .iter()
        .try_fold(0, |n, log| add(n, log.bytes.len()))?;
    let lines = i
        .captured_logs
        .iter()
        .try_fold(0, |n, log| add(n, log.action_count))?;
    add(
        lines
            .checked_mul(16)
            .ok_or(ConstructorError::Profile("mapping line arithmetic"))?,
        bytes
            .checked_mul(5)
            .ok_or(ConstructorError::Profile("mapping scratch arithmetic"))?,
    )
}
pub(super) fn validate_history<'a>(
    i: &DeltaInspection,
    held: &mut impl FnMut(original_input::RecipeMember) -> deltalake_core::DeltaResult<&'a [u8]>,
) -> deltalake_core::DeltaResult<()> {
    let expected = mode(i);
    if let Some(base) = &i.recipe.base
        && !same_mode(
            base.state
                .configuration
                .get("delta.columnMapping.mode")
                .and_then(Option::as_deref),
            expected,
        )
    {
        return Err(deltalake_core::DeltaTableError::Generic(
            "original mapping mode transition is outside flat profile".into(),
        ));
    }
    for (index, log) in i.captured_logs.iter().enumerate() {
        let bytes = held(original_input::RecipeMember::Json(index))?;
        if bytes != log.bytes.as_ref() {
            return Err(deltalake_core::DeltaTableError::Generic(
                "held recipe bytes mismatch".into(),
            ));
        }
        for line in bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        {
            let action: Action<'_> = serde_json::from_slice(line)?;
            if action.metadata.as_ref().is_some_and(|metadata| {
                !same_mode(metadata.configuration.mode.as_deref(), expected)
            }) {
                return Err(deltalake_core::DeltaTableError::Generic(
                    "original mapping mode transition is outside flat profile".into(),
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn paid(cause: delta_kernel::Error, fee: WorkingLease) -> RangeError {
    RangeError::mapping(cause, fee)
}
/// Pure result owner. No HeldRangeScope, Task or engine backedge. Actual
/// metadata helper owner and original W remain until the last forwarded alias.
pub(super) struct ReadPlan {
    pub(super) requested: SchemaRef,
    pub(super) reorder: Vec<ReorderIndex>,
    _metadata: HeldReadMetadata,
    _projection: WorkingLease,
    _fee: WorkingLease,
}
fn same_type(kernel: &KernelType, arrow: &DataType) -> bool {
    matches!(
        (kernel, arrow),
        (&KernelType::BOOLEAN, DataType::Boolean)
            | (&KernelType::INTEGER, DataType::Int32)
            | (&KernelType::LONG, DataType::Int64)
            | (&KernelType::STRING, DataType::Utf8)
            | (&KernelType::BINARY, DataType::Binary)
    )
}
/// Strict profile checks use ORIGINAL file IDs/names. The later official
/// normalizer's derived target metadata is never used as physical evidence.
fn identity(
    requested: &StructType,
    metadata: &deltalake_core::parquet::arrow::arrow_reader::ArrowReaderMetadata,
    mode: Mode,
) -> Result<(), RangeError> {
    let actual = metadata.schema().fields();
    if actual.is_empty() || actual.len() > 16 || requested.fields().len() > 16 {
        return Err(RangeError::Invalid("flat mapping physical width"));
    }
    for (n, field) in actual.iter().enumerate() {
        let id = field.metadata().get("PARQUET:field_id");
        if mode == Mode::Id && id.is_none()
            || id.is_some_and(|id| id.parse::<i32>().is_err())
            || actual[..n].iter().any(|old| {
                old.name() == field.name()
                    || id.is_some() && old.metadata().get("PARQUET:field_id") == id
            })
        {
            return Err(RangeError::Invalid(
                "ambiguous original physical mapping identity",
            ));
        }
    }
    for field in requested.fields() {
        let Some(MetadataValue::Number(id)) = field.metadata().get("parquet.field.id") else {
            return Err(RangeError::Invalid("official physical field id is absent"));
        };
        let by_id = actual.iter().find(|actual| {
            actual
                .metadata()
                .get("PARQUET:field_id")
                .and_then(|id| id.parse::<i64>().ok())
                == Some(*id)
        });
        let by_name = actual.iter().find(|actual| actual.name() == field.name());
        let found = match (mode, by_id, by_name) {
            (Mode::Id, Some(actual), _) => Some(actual),
            (Mode::Id, None, Some(_)) => {
                return Err(RangeError::Invalid(
                    "Id mode requires original matching Parquet field id",
                ));
            }
            (Mode::Id, None, None) => None,
            (Mode::Name, Some(actual), _) if actual.name() == field.name() => Some(actual),
            (Mode::Name, Some(_), _) => {
                return Err(RangeError::Invalid(
                    "Name mode physical name conflicts with field id",
                ));
            }
            (Mode::Name, None, actual) => actual,
        };
        match found {
            Some(actual) if !same_type(field.data_type(), actual.data_type()) => {
                return Err(RangeError::Invalid(
                    "flat mapping type change requires separate admission",
                ));
            }
            Some(actual)
                if actual
                    .metadata()
                    .get("PARQUET:field_id")
                    .is_some_and(|actual| actual.parse::<i64>().ok() != Some(*id)) =>
            {
                return Err(RangeError::Invalid(
                    "physical field id conflicts with current mapping",
                ));
            }
            None if !field.is_nullable() => {
                return Err(RangeError::Invalid(
                    "non-null mapped field is absent from physical file",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}
pub(super) fn prepare(
    prepared: &HeldRangePrepared,
    physical: &SchemaRef,
    fields: &Fields,
    mode: Mode,
    working: &QueryWorkingOwner,
    checkpoint: &ScanCheckpoint,
    selected: &mut Vec<usize>,
) -> Result<Option<Arc<ReadPlan>>, RangeError> {
    if fields.is_empty() {
        return Ok(None);
    }
    checkpoint().map_err(RangeError::Checkpoint)?;
    // Original StructType::project is paid BEFORE its Vec/name/map/Arc clones.
    let amount = native_layout::mapped_projection_bytes(physical)
        .and_then(|n| {
            n.checked_add(native_layout::arc_bytes::<ReadPlan>()?)
                // StructType::project can fail before the plan quote. Its
                // original projection lease pays this exact owning Box too.
                .and_then(|n| n.checked_add(super::range_reader::mapping_failure_owner_bytes()))
                .ok_or(native_layout::NativeLayoutError::Arithmetic)
        })
        .map_err(|_| RangeError::Invalid("mapped projection Layout"))?;
    let projection = working.reserve(amount)?;
    let names: Vec<&str> = fields.iter().map(|field| field.name().as_str()).collect();
    if names.iter().any(|name| physical.field(name).is_none()) {
        return Err(RangeError::Invalid(
            "requested physical field is outside original schema",
        ));
    }
    let requested = match physical.project(&names) {
        Ok(schema) => schema,
        Err(cause) => return Err(paid(cause, projection)),
    };
    let metadata = prepared
        .mapping_read_metadata(checkpoint.clone())
        .map_err(|error| prepared.mapping_error(error))?;
    identity(&requested, metadata.metadata(), mode)?;
    let fee =
        working.reserve(super::mapping_quote::plan(&requested, metadata.metadata())?.total()?)?;
    let (reorder, mask) = match parquet_read_plan(&requested, metadata.metadata()) {
        Ok(plan) => plan,
        Err(cause) => return Err(paid(cause, fee)),
    };
    for index in 0..metadata.metadata().parquet_schema().num_columns() {
        if mask.as_ref().is_none_or(|mask| mask.leaf_included(index)) {
            selected.push(index);
        }
    }
    checkpoint().map_err(RangeError::Checkpoint)?;
    Ok(Some(Arc::new(ReadPlan {
        requested,
        reorder,
        _metadata: metadata,
        _projection: projection,
        _fee: fee,
    })))
}

/// New evaluator output_type metadata deep clone and the original apply_schema
/// metadata conversion. Old flat transform controls/names are separate.
pub(super) fn projection_metadata(
    output: &deltalake_core::arrow::datatypes::Schema,
) -> Result<usize, RangeError> {
    // The actual checked output schema, authenticated by the caller's original
    // Scope/receipt, determines newly allocated logical metadata. A partition-
    // only input can contain just the real row carrier and synthetic file ID;
    // no input CM field is required for the original mapped transform to run.
    if !output
        .fields()
        .iter()
        .any(|field| field.metadata().contains_key("delta.columnMapping.id"))
    {
        return Ok(0);
    }
    let mut bytes = 0usize;
    let plus = |a: usize, b: usize| {
        a.checked_add(b)
            .ok_or(RangeError::Invalid("mapped evaluator metadata arithmetic"))
    };
    for field in output.fields() {
        let metadata = field.metadata();
        if metadata.is_empty() {
            continue;
        }
        if metadata.len() != 2
            || !metadata.contains_key("delta.columnMapping.id")
            || !metadata.contains_key("delta.columnMapping.physicalName")
        {
            return Err(RangeError::Invalid(
                "mapped logical output metadata profile",
            ));
        }
        for (key, value) in metadata {
            let payload = if key == "delta.columnMapping.id" {
                if value.parse::<i32>().is_err() {
                    return Err(RangeError::Invalid("mapped logical output id"));
                }
                128 // original serde_json::to_string Number Vec request
            } else {
                value.len()
            };
            // Kernel output_type deep-clones key/value. Its numeric id does
            // not own the Arrow decimal String; apply_schema does serialize it.
            bytes = plus(
                bytes,
                plus(
                    key.len(),
                    if key == "delta.columnMapping.id" {
                        0
                    } else {
                        value.len()
                    },
                )?,
            )?;
            bytes = plus(bytes, plus(key.len(), payload)?)?;
        }
        bytes = plus(
            bytes,
            native_layout::hash_bytes(
                metadata.len(),
                std::mem::size_of::<(String, MetadataValue)>(),
                std::mem::align_of::<(String, MetadataValue)>(),
            )
            .map_err(|_| RangeError::Invalid("mapped kernel metadata Layout"))?,
        )?;
        bytes = plus(
            bytes,
            native_layout::hash_bytes(
                metadata.len(),
                std::mem::size_of::<(String, String)>(),
                std::mem::align_of::<(String, String)>(),
            )
            .map_err(|_| RangeError::Invalid("mapped Arrow metadata Layout"))?,
        )?;
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "mapping_payment_tests.rs"]
mod payment_tests;
