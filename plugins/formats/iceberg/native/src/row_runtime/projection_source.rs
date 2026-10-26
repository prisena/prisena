//! NEW W requests of the official finite flat projection/transform route.
//!
//! Pure borrowed preflight; no schema/cache/Value/decoder is constructed here.
//! The caller reserves this task bill on the SAME executing W before the
//! projection-mask/converter/builder, and keeps it through lazy transform state
//! and all output/error aliases. It is not whole W, C or native row authority.
use std::alloc::Layout;
use std::sync::Arc;

use arrow_array::ArrayRef;
use arrow_schema::{DataType, Field, Schema};
use iceberg::arrow::CheckedParquetFile;
use iceberg::scan::FileScanTask;
use iceberg::spec::{DataFileFormat, NestedField, PrimitiveType, Type};

use super::transform_quote::Refusal;
use crate::official_quote::layout_math as m;

fn math<T>(value: Result<T, m::Overflow>) -> Result<T, Refusal> {
    value.map_err(|_| Refusal::Arithmetic)
}
pub(super) fn same_scalar(ice: &Type, arrow: &DataType) -> bool {
    matches!(
        (ice, arrow),
        (Type::Primitive(PrimitiveType::Boolean), DataType::Boolean)
            | (Type::Primitive(PrimitiveType::Int), DataType::Int32)
            | (Type::Primitive(PrimitiveType::Long), DataType::Int64)
            | (Type::Primitive(PrimitiveType::Double), DataType::Float64)
            | (Type::Primitive(PrimitiveType::String), DataType::Utf8)
    )
}
pub(super) fn canonical_id(value: Option<&String>, id: i32) -> bool {
    value.is_some_and(|text| {
        id > 0
            && text.as_bytes().first().is_some_and(|b| *b != b'0')
            && text.bytes().all(|b| b.is_ascii_digit())
            && text.parse::<i32>() == Ok(id)
    })
}
/// V2 ordinary Parquet position or the finite legal equality family. The ORIGINAL planner chooses
/// which files apply to this actual task, including sequence/partition rules.
/// Exact held role/path/extent remains the concrete NativeReader's authority;
/// no path here may open another member. Position and EQ may share this actual Task;
/// their original parser/index/program/kernel payments remain separate. Puffin/DV and encryption are later.
fn selected_deletes(task: &FileScanTask) -> bool {
    super::equality_source::selected_deletes(task)
}
/// Concrete source envelope only. The original mask and transformer execute
/// ID association, nullable missing-field fill and legal Int32->Int64 promotion.
/// No field values are generated here. Physical names remain descriptor-bound;
/// logical names/type/nullability remain the captured selected schema's facts.
/// The evolving family remains unpartitioned. The separate finite Identity
/// partition profile has no spec/type evolution or deletes. Explicit defaults
/// and name mapping stay unsupported. Existing same-schema position/EQ profiles keep
/// their own prior W. Evolution combined with deletes remains required work.
fn profile(task: &FileScanTask, file: &CheckedParquetFile, expected: &Schema) -> bool {
    let fields = task.schema().as_struct().fields();
    let ids = task.project_field_ids();
    if fields.is_empty()
        || fields.len() > 16
        || ids.len() > 16
        || ids.len() != expected.fields().len()
        || expected.metadata().capacity() != 0
        || file.arrow_schema.metadata().capacity() != 0
        || file.arrow_schema.fields().is_empty()
        || file.arrow_schema.fields().len() > fields.len()
        || file.parquet_schema.num_columns() != file.arrow_schema.fields().len()
        || task.predicate().is_some()
        || !selected_deletes(task)
        || task.name_mapping().is_some()
        || task.data_file_format() != DataFileFormat::Parquet
        || task.key_metadata().is_some()
        || task.start() != 0
        || (task.length() != 0 && task.length() != task.file_size_in_bytes())
    {
        return false;
    }
    let partition = match super::partition_source::task_quote(task, file, expected) {
        Ok(value) => value,
        Err(_) => return false,
    };
    let partitioned = task
        .partition_spec()
        .is_some_and(|s| !s.fields().is_empty());
    if partitioned && fields.iter().any(|f| f.initial_default.is_some()) {
        return false;
    }
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    for (i, ice) in fields.iter().enumerate() {
        if ice.id <= 0
            || ice.name.is_empty()
            || fields[..i]
                .iter()
                .any(|before| before.id == ice.id || before.name == ice.name)
        {
            return false;
        }
    }
    let mut evolved = file.arrow_schema.fields().len() != fields.len();
    for (i, arrow) in file.arrow_schema.fields().iter().enumerate() {
        let Some(id) = arrow
            .metadata()
            .get(key)
            .and_then(|id| id.parse::<i32>().ok())
        else {
            return false;
        };
        let Some(ice) = fields.iter().find(|field| field.id == id) else {
            return false;
        };
        let leaf = file.parquet_schema.column(i);
        let basic = leaf.self_type().get_basic_info();
        let promoted = matches!(
            (ice.field_type.as_ref(), arrow.data_type()),
            (Type::Primitive(PrimitiveType::Long), DataType::Int32)
        );
        if arrow.name().is_empty()
            || file.arrow_schema.fields()[..i].iter().any(|before| {
                before.name() == arrow.name()
                    || before.metadata().get(key) == arrow.metadata().get(key)
            })
            || arrow.is_nullable() == ice.required
            || (!same_scalar(ice.field_type.as_ref(), arrow.data_type()) && !promoted)
            || !canonical_id(arrow.metadata().get(key), ice.id)
            || leaf.path().parts().len() != 1
            || leaf.path().parts()[0].as_str() != arrow.name().as_str()
            || !basic.has_id()
            || basic.id() != ice.id
        {
            return false;
        }
        if partitioned && promoted {
            return false;
        }
        evolved |= promoted;
    }
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            return false;
        }
        let Some(ice) = fields.iter().find(|field| field.id == *id) else {
            return false;
        };
        let arrow = &expected.fields()[i];
        if arrow.name() != &ice.name
            || arrow.is_nullable() == ice.required
            || !same_scalar(ice.field_type.as_ref(), arrow.data_type())
            || !canonical_id(arrow.metadata().get(key), *id)
            || arrow.metadata().get("doc").map(String::as_str) != ice.doc.as_deref()
            || arrow.metadata().len() != 1 + usize::from(ice.doc.is_some())
        {
            return false;
        }
        let present = file
            .arrow_schema
            .fields()
            .iter()
            .any(|field| canonical_id(field.metadata().get(key), *id));
        if !present
            && partitioned
            && !task
                .partition_spec()
                .is_some_and(|s| s.fields().iter().any(|p| p.source_id == *id))
        {
            return false;
        }
        if !present
            && (ice.required || ice.initial_default.is_some())
            && !partition.materializers.fills(i)
        {
            return false;
        }
    }
    // The original EQ predicate compilation precedes final projection. Its
    // cross-evolution parser/kernel invoices are not inferred from this bill.
    !evolved || task.deletes().is_empty()
}

fn fields_filter_bytes(fields: usize) -> Result<usize, Refusal> {
    math(m::sum(&[
        // Fields::try_filter_leaves first collects Result<Vec<Option<FieldRef>>>
        // then collects its selected FieldRefs into Arc<[FieldRef]>.
        math(m::vector(fields, Layout::new::<Option<Arc<Field>>>()))?,
        math(m::vector(fields, Layout::new::<Arc<Field>>()))?,
        math(m::arc(
            Layout::array::<Arc<Field>>(fields).map_err(|_| Refusal::Arithmetic)?,
        ))?,
    ]))
}
/// Every NEW conversion/index request made by ArrowSchemaConverter followed
/// by SchemaBuilder::build in get_arrow_projection_mask. All actual columns
/// are flat here, hence no recursive default, alias or nested-accessor branch.
fn converted_schema_bytes_from_arrow(
    schema: &arrow_schema::SchemaRef,
    selected: usize,
) -> Result<usize, Refusal> {
    let mut q = converted_schema_storage_bytes(selected)?;
    // All physical fields contribute to the ordinary mask conversion.
    for field in schema.fields() {
        q = math(m::add(
            q,
            conversion_name_bytes(
                field.name().len(),
                field.metadata().get("doc").map_or(0, String::len),
            )?,
        ))?;
    }
    Ok(q)
}
fn converted_schema_storage_bytes(selected: usize) -> Result<usize, Refusal> {
    let layouts = iceberg::arrow::checked_reader_layouts();
    math(m::sum(&[
        math(m::vector(selected, Layout::new::<Type>()))?,
        math(m::vector(selected, Layout::new::<Arc<NestedField>>()))?,
        math(m::mul(
            selected,
            math(m::arc(Layout::new::<NestedField>()))?,
        ))?,
        math(m::mul(selected, Layout::new::<Type>().size()))?, // Box<Type>
        math(m::mul(selected, math(m::arc(layouts.accessor()))?))?,
        math(m::hash(selected, layouts.accessor_entry()))?,
        math(m::hash(selected, Layout::new::<(i32, Arc<NestedField>)>()))?,
        math(m::hash(selected, Layout::new::<(String, i32)>()))?, // full name
        math(m::hash(
            math(m::mul(2, selected))?,
            Layout::new::<(String, i32)>(),
        ))?, // short map reserve(n) after n insertions
        math(m::hash(selected, Layout::new::<(i32, String)>()))?, // id->name
        math(m::hash(selected, Layout::new::<(String, i32)>()))?, // lowercase->id
        // Only depth one: two reused field-name stacks, initialized before
        // each field's visitor. Their String contents are counted below.
        math(m::mul(2, math(m::vector(1, Layout::new::<String>()))?))?,
    ]))
}
fn conversion_name_bytes(name: usize, doc: usize) -> Result<usize, Refusal> {
    math(m::sum(&[
        name, // NestedField name clone
        doc,
        math(m::mul(2, name))?, // visitor field-name stack copies
        math(m::mul(2, Layout::new::<&str>().size()))?,
        math(m::mul(8, name.max(8)))?, // both join String request histories
        name,                          // cloned short-map key
        math(m::mul(4, math(m::mul(12, name))?.max(8)))?, // lowercase UTF-8 + growth
    ]))
}
fn converted_parser_schema_bytes(
    table: &iceberg::spec::Schema,
    ids: &[i32],
) -> Result<usize, Refusal> {
    let mut q = converted_schema_storage_bytes(ids.len())?;
    for id in ids {
        let field = table
            .as_struct()
            .fields()
            .iter()
            .find(|field| field.id == *id)
            .ok_or(Refusal::ScalarProfile)?;
        q = math(m::add(
            q,
            conversion_name_bytes(field.name.len(), field.doc.as_ref().map_or(0, String::len))?,
        ))?;
    }
    Ok(q)
}
/// Arrow59.3 Field::hash collects its metadata keys into Vec<&String> and
/// stable-sorts them. These are NEW requests even though the original key and
/// value Strings remain borrowed. For this flat profile DataType::hash has no
/// nested Field hashes. The selected HashMap<Arc<Field>, i32> inserts and gets
/// each physical Field once. With <=16 fields and no remove/shrink/churn,
/// hashbrown0.17.1 can rehash it at most3 more times (buckets4->8->16->32;
/// prior entries3/7/14). Five is therefore a SOURCE call bound per Field.
///
/// The two complete vector histories separately cover keys.collect and sort
/// scratch. Rust1.98 stable sort uses4KiB stack when it fits; otherwise its
/// requested buffer is at most n references. Counting the full n-reference
/// history also covers both normal driftsort and optimize-for-size mergesort.
/// No metadata-cardinality restriction or unrelated numeric margin is added.
#[cfg(test)]
pub(crate) fn field_hash_bytes(file: &CheckedParquetFile) -> Result<usize, Refusal> {
    field_hash_from_arrow(&file.arrow_schema)
}
fn field_hash_from_arrow(schema: &arrow_schema::SchemaRef) -> Result<usize, Refusal> {
    let mut total = 0;
    for field in schema.fields() {
        let keys = field.metadata().len();
        let collect = math(m::vector(keys, Layout::new::<&String>()))?;
        let sort = math(m::vector(keys, Layout::new::<&String>()))?;
        total = math(m::add(
            total,
            math(m::mul(5, math(m::add(collect, sort))?))?,
        ))?;
    }
    Ok(total)
}

/// Complete positive task subtotal before official mask/schema/index/builder
/// and first-batch lazy transformer initialization. Existing startup, stream
/// Boxes, physical/helper stages, native receipts/error shells and per-batch
/// Vec/forwarding scopes remain separate original-W payments.
pub(crate) fn task_bytes(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    expected: &Schema,
) -> Result<usize, Refusal> {
    if !profile(task, file, expected) {
        return Err(Refusal::ScalarProfile);
    }
    let required =
        super::equality_source::required_field_count(task).ok_or(Refusal::ScalarProfile)?;
    source_bytes(
        task.schema(),
        task.project_field_ids().len(),
        required,
        &file.arrow_schema,
        !task.deletes().is_empty(),
        true,
        None,
    )
}
/// Same official transformer source before an actual delete evolution. The
/// independently cached parser schema conversion uses the same full converter;
/// no fake FileScanTask, plan, provider or new source is constructed to quote it.
pub(super) fn equality_evolution_bytes(
    table: &iceberg::spec::SchemaRef,
    ids: &[i32],
    schema: &arrow_schema::SchemaRef,
    descriptor: &std::sync::Arc<datafusion::parquet::schema::types::SchemaDescriptor>,
) -> Result<usize, Refusal> {
    if schema.fields().len() != descriptor.num_columns() {
        return Err(Refusal::ScalarProfile);
    }
    source_bytes(table, ids.len(), ids.len(), schema, false, false, Some(ids))
}
fn source_bytes(
    table: &iceberg::spec::Schema,
    selected: usize,
    required: usize,
    schema: &arrow_schema::SchemaRef,
    state: bool,
    mask: bool,
    parser_ids: Option<&[i32]>,
) -> Result<usize, Refusal> {
    let all = table.as_struct().fields().len();
    // An actual registered zero-column rename scan still decodes the complete
    // physical row carrier. The ORIGINAL transformer builds its empty target
    // with RecordBatchOptions(actual decoded row_count); the existing sealed
    // after_batch path keeps only result Schema P. No footer/cardinality row
    // substitution is used. selected0 skips mask/ops allocations, so retaining
    // their source-derived upper terms is conservative, not another profile.

    let layouts = iceberg::arrow::checked_reader_layouts();
    let arrow_fields = Layout::new::<(i32, (Arc<Field>, usize))>();
    let q = math(m::sum(&[
        // The checked native index must stay task-local: only the deletes
        // associated by the official sequence/partition planner may contribute.
        // This is the actual fresh DeleteFilter state, BEFORE its Arc. The
        // existing reader's initial shared empty state remains separately paid.
        if !state {
            0
        } else {
            math(m::arc(layouts.filter_state()))?
        },
        if mask {
            math(m::vector(required, Layout::new::<i32>()))?
        } else {
            0
        }, // leaf IDs
        if mask {
            math(m::hash(required, Layout::new::<i32>()))?
        } else {
            0
        }, // ID set
        if mask {
            math(m::hash(all, Layout::new::<(Arc<Field>, i32)>()))?
        } else {
            0
        },
        if mask {
            field_hash_from_arrow(schema)?
        } else {
            0
        }, // Field-key hash scratch
        if mask {
            math(m::hash(all, Layout::new::<(i32, usize)>()))?
        } else {
            0
        },
        if mask {
            math(m::mul(2, fields_filter_bytes(all)?))?
        } else {
            0
        },
        match parser_ids {
            Some(ids) => converted_parser_schema_bytes(table, ids)?,
            None => converted_schema_bytes_from_arrow(schema, required)?,
        },
        if mask {
            math(m::vector(required, Layout::new::<usize>()))?
        } else {
            0
        },
        if mask {
            math(m::vector(all, Layout::new::<bool>()))?
        } else {
            0
        }, // ProjectionMask
        math(m::mul(selected, Layout::new::<i32>().size()))?, // transformer builder .to_vec
        // Same official full schema conversion used by native bootstrap. It
        // is a NEW invocation here, paid independently on this original W.
        super::bootstrap::flat_arrow_schema_bytes(table).map_err(|_| Refusal::ScalarProfile)?,
        math(m::hash(all, arrow_fields))?, // mapped ID->(Field,index)
        math(m::vector(selected, Layout::new::<Arc<Field>>()))?,
        math(m::arc(
            Layout::array::<Arc<Field>>(selected).map_err(|_| Refusal::Arithmetic)?,
        ))?,
        math(m::arc(Layout::new::<Schema>()))?, // cached target schema
        math(m::hash(all, arrow_fields))?,      // source ID->(Field,index)
        math(m::vector(selected, layouts.column_source()))?,
        // EAGER ok_or(Error::new) exists even on success in official target
        // selection and operation generation. Preserve its default behavior:
        // String messages/format request histories are paid here. The actual
        // empty-env Worker/backtrace-disabled source cohort is REQUIRED; this
        // function cannot qualify arbitrary inherited backtrace settings.
        math(m::mul(
            selected,
            math(m::sum(&[
                "field not found".len(),
                math(m::mul(
                    4,
                    "could not find field ".len() + 11 + " in schema".len(),
                ))?,
                "Field not found in snapshot schema".len(),
            ]))?,
        ))?,
    ]))?;
    Ok(q)
}
/// Official pass-through operation collection allocates a result columns Vec
/// for each batch, even though its scalar arrays/buffers remain immutable.
/// The input clone and post-transform forwarding controls are separate terms.
pub(super) fn batch_bytes(selected: usize) -> Result<usize, Refusal> {
    math(m::vector(selected, Layout::new::<ArrayRef>()))
}
