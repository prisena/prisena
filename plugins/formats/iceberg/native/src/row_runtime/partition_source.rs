//! NEW original-W stores and repeated-array requests of actual Identity tasks.
//! Only invoice dimensions are copied into the prior-paid receipt. The original
//! official transformer reads the actual Manifest constants and performs values.
use std::alloc::Layout;

use arrow_array::{BooleanArray, Float64Array, Int32Array, Int64Array, StringArray};
use arrow_schema::{DataType, Schema};
use iceberg::{
    arrow::CheckedParquetFile,
    scan::FileScanTask,
    spec::{Datum, Literal, PrimitiveLiteral, Type},
};

use super::transform_quote::{Refusal, buffer_control_bytes};
use crate::official_quote::{identity_partition as facts, layout_math as m};
fn math<T>(v: Result<T, m::Overflow>) -> Result<T, Refusal> {
    v.map_err(|_| Refusal::Arithmetic)
}
fn add(a: usize, b: usize) -> Result<usize, Refusal> {
    math(m::add(a, b))
}
fn mul(a: usize, b: usize) -> Result<usize, Refusal> {
    math(m::mul(a, b))
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Materializer {
    #[default]
    None,
    Boolean,
    Int32,
    Int64,
    Float64,
    Utf8(usize),
}
/// No literal values, owner, Schema, source, Task or heap store. Each slot is a
/// selected target's real absent/nonNULL Identity materializer and byte length.
/// These inline fields are charged by actual IdentityReceipt Layout BEFORE use.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Materializers {
    slots: [Materializer; 16],
}
impl Materializers {
    pub(crate) fn fills(&self, index: usize) -> bool {
        self.slots
            .get(index)
            .is_some_and(|v| *v != Materializer::None)
    }
    pub(super) fn batch_bytes(&self, rows: usize) -> Result<usize, Refusal> {
        let mut q = 0;
        for slot in self.slots {
            q = add(q, repeated_bytes(slot, rows)?)?;
        }
        Ok(q)
    }
}
fn materializer(ty: &Type, value: &PrimitiveLiteral) -> Result<Materializer, Refusal> {
    if !facts::literal(ty, value) {
        return Err(Refusal::ScalarProfile);
    }
    Ok(match value {
        PrimitiveLiteral::Boolean(_) => Materializer::Boolean,
        PrimitiveLiteral::Int(_) => Materializer::Int32,
        PrimitiveLiteral::Long(_) => Materializer::Int64,
        PrimitiveLiteral::Double(_) => Materializer::Float64,
        PrimitiveLiteral::String(s) => Materializer::Utf8(s.len()),
        _ => return Err(Refusal::ScalarProfile),
    })
}
pub(crate) struct TaskQuote {
    pub total: usize,
    pub materializers: Materializers,
}
/// Borrow real Task + captured source descriptor. It never parses/builds or
/// compares fabricated values, calls a lazy getter, clones a literal, or opens.
pub(crate) fn task_quote(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    expected: &Schema,
) -> Result<TaskQuote, Refusal> {
    if expected.fields().len() != task.project_field_ids().len() || expected.fields().len() > 16 {
        return Err(Refusal::ScalarProfile);
    }
    let (Some(spec), Some(partition)) = (task.partition_spec(), task.partition()) else {
        if task
            .partition_spec()
            .is_some_and(|s| !s.fields().is_empty())
            || task.partition().is_some_and(|p| !p.fields().is_empty())
        {
            return Err(Refusal::ScalarProfile);
        }
        return Ok(TaskQuote {
            total: 0,
            materializers: Materializers::default(),
        });
    };
    let d = facts::spec(spec, task.schema()).map_err(|_| Refusal::ScalarProfile)?;
    let clone =
        facts::partition(partition, spec, task.schema()).map_err(|_| Refusal::ScalarProfile)?;
    if d.fields == 0 {
        return Ok(TaskQuote {
            total: 0,
            materializers: Materializers::default(),
        });
    }
    if !task.deletes().is_empty() {
        return Err(Refusal::ScalarProfile);
    }
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let mut count = 0;
    let mut strings = 0;
    let mut probed = 0;
    let mut absent = 0;
    let mut out = Materializers::default();
    for (p, value) in spec.fields().iter().zip(partition.fields()) {
        let source = task
            .schema()
            .as_struct()
            .fields()
            .iter()
            .find(|f| f.id == p.source_id)
            .ok_or(Refusal::ScalarProfile)?;
        let physical =
            file.arrow_schema.fields().iter().find(|f| {
                super::projection_source::canonical_id(f.metadata().get(key), p.source_id)
            });
        // Identity source-type evolution has a different Datum/partition-key
        // proof; do not infer it from the separately supported Int32->Int64 path.
        if physical.is_some_and(|f| {
            !super::projection_source::same_scalar(&source.field_type, f.data_type())
        }) {
            return Err(Refusal::ScalarProfile);
        }
        let Some(Literal::Primitive(value)) = value else {
            continue;
        };
        count += 1;
        if let PrimitiveLiteral::String(s) = value {
            strings = add(strings, s.len())?;
        }
        if let Some(index) = task
            .project_field_ids()
            .iter()
            .position(|id| *id == p.source_id)
        {
            // The lazy Modify branch probes get_metadata_field at most twice
            // per selected real constant, even if its physical column exists. Each rejected ordinary data
            // ID produces a NEW format String, not a retained Error Box.
            probed += 1;
            if physical.is_none() {
                absent += 1;
                out.slots[index] = materializer(&source.field_type, value)?;
            }
        }
    }
    let entry = iceberg::arrow::checked_reader_layouts().identity_constant_entry();
    let errors = math(m::sum(&[
        mul(
            mul(2, probed)?,
            math(m::vector(
                "Field ID ".len() + 11 + " is not a metadata field".len(),
                Layout::new::<u8>(),
            ))?,
        )?,
        // The absent-constant source-map lookup eagerly constructs this static
        // ok_or Error, including on success; it is an ADDITIONAL callsite.
        mul(absent, "could not find field in schema".len())?,
    ]))?;
    let total = math(m::sum(&[
        clone,
        strings,
        math(m::hash(count, Layout::new::<(i32, Datum)>()))?,
        math(m::hash(count, entry))?,
        errors,
    ]))?;
    Ok(TaskQuote {
        total,
        materializers: out,
    })
}
fn buffer(payload: usize) -> Result<usize, Refusal> {
    add(payload, buffer_control_bytes()?)
}
/// Exact pinned create_primitive_array_repeated branches. Numeric vec![value;n]
/// is moved without copying into MutableBuffer/Bytes. Bool true uses rounded64
/// BooleanBufferBuilder; false uses exact new_null bytes (rounded upper covers
/// both). NonNULL arrays have NO validity allocation. String uses exact-sized
/// rounded offsets and MutableBuffer::new(0) values grown by reserve's
/// max(round64(required),2*old). Sum of its geometric requests <=4*round64(total).
/// Both buffers (including zero values) finish into distinct Bytes Arcs.
fn repeated_bytes(kind: Materializer, rows: usize) -> Result<usize, Refusal> {
    let (ty, length) = match kind {
        Materializer::None => return Ok(0),
        Materializer::Boolean => (DataType::Boolean, 0),
        Materializer::Int32 => (DataType::Int32, 0),
        Materializer::Int64 => (DataType::Int64, 0),
        Materializer::Float64 => (DataType::Float64, 0),
        Materializer::Utf8(length) => (DataType::Utf8, length),
    };
    repeated_scalar_bytes(&ty, length, rows)
}
pub(crate) fn repeated_scalar_bytes(
    ty: &DataType,
    string_bytes: usize,
    rows: usize,
) -> Result<usize, Refusal> {
    let (array, payload, second) = match ty {
        DataType::Boolean => (
            Layout::new::<BooleanArray>(),
            math(m::align(add(rows, 7)? / 8, 64))?,
            None,
        ),
        DataType::Int32 => (Layout::new::<Int32Array>(), mul(rows, 4)?, None),
        DataType::Int64 => (Layout::new::<Int64Array>(), mul(rows, 8)?, None),
        DataType::Float64 => (Layout::new::<Float64Array>(), mul(rows, 8)?, None),
        DataType::Utf8 => {
            let bytes = mul(rows, string_bytes)?;
            if bytes > i32::MAX as usize {
                return Err(Refusal::Arithmetic);
            }
            let values = if bytes == 0 {
                0
            } else {
                mul(4, math(m::align(bytes, 64))?)?
            };
            (
                Layout::new::<StringArray>(),
                math(m::align(mul(add(rows, 1)?, 4)?, 64))?,
                Some(values),
            )
        }
        _ => return Err(Refusal::ScalarProfile),
    };
    let mut q = add(math(m::arc(array))?, buffer(payload)?)?;
    if let Some(values) = second {
        q = add(q, buffer(values)?)?;
    }
    Ok(q)
}
