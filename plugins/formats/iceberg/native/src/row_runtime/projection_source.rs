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
/// The finite nullable/Int32->Long family composes with original position/EQ
/// filters. Stable Identity spec/source types may coexist; the actual data key
/// profile separately refuses missing nonNULL Identity EQ keys until the
/// original constant-aware compiler route is qualified. Defaults/name mapping,
/// wider casts/spec evolution remain required. Each family pays its own W.
fn profile(task: &FileScanTask, file: &CheckedParquetFile, expected: &Schema) -> bool {
    let fields = task.schema().as_struct().fields();
    let ids = task.project_field_ids();
    if fields.is_empty()
        || fields.len() > 16
        || ids.len() > 16
        || ids.len() != expected.fields().len()
        || !expected.metadata().is_empty()
        || !file.arrow_schema.metadata().is_empty()
        || file.arrow_schema.fields().is_empty()
        || file.arrow_schema.fields().len() > fields.len()
        || file.parquet_schema.num_columns() != file.arrow_schema.fields().len()
        || task.predicate().is_some()
        || !selected_deletes(task)
        || !super::equality_source::data_profile(task, file)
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
            && (ice.required || ice.initial_default.is_some())
            && !partition.materializers.fills(i)
        {
            return false;
        }
    }
    // Final materializers use original raw geometry, which dominates rows
    // after independent paid original position and equality filters.
    true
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
        // lowercase->id, entry-inserted per name (spec/schema/mod.rs 156-162)
        math(m::hash(selected, Layout::new::<(String, Option<i32>)>()))?,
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
/// Schema::builder().with_fields(flat fields).build() over existing field Arcs
/// (spec/schema/mod.rs 137-194, index.rs): the builder Vec, one accessor Arc
/// and entry per field, the id, full-name, short-name, id-to-name and
/// lowercase maps, the depth-one parent and name stacks, and each name's
/// copies. No field, Type or default is built, and no StructType lookup cache
/// is initialized. The caller adds any Arc<Schema>.
pub(super) fn flat_schema_build_bytes<'a>(
    fields: impl Iterator<Item = &'a NestedField>,
) -> Result<usize, Refusal> {
    let layouts = iceberg::arrow::checked_reader_layouts();
    let mut count = 0usize;
    let mut names = 0usize;
    for field in fields {
        if !matches!(field.field_type.as_ref(), Type::Primitive(_)) {
            return Err(Refusal::ScalarProfile);
        }
        count = math(m::add(count, 1))?;
        let name = field.name.len();
        names = math(m::sum(&[
            names,
            math(m::mul(2, name))?, // before_struct_field's two String copies
            math(m::mul(2, Layout::new::<&str>().size()))?, // chain(vec![name]) twice
            math(m::mul(8, name.max(8)))?, // both join String request histories
            name,                   // indexes() short-map key clone
            math(m::mul(4, math(m::mul(12, name))?.max(8)))?, // lowercase UTF-8 + growth
        ]))?;
    }
    math(m::sum(&[
        math(m::vector(count, Layout::new::<Arc<NestedField>>()))?,
        math(m::mul(count, math(m::arc(layouts.accessor()))?))?,
        math(m::hash(count, layouts.accessor_entry()))?,
        math(m::hash(count, Layout::new::<(i32, Arc<NestedField>)>()))?,
        math(m::hash(count, Layout::new::<(String, i32)>()))?, // full name
        math(m::hash(
            math(m::mul(2, count))?,
            Layout::new::<(String, i32)>(),
        ))?, // short reserve(n)
        math(m::hash(count, Layout::new::<(i32, String)>()))?, // id->name
        math(m::hash(count, Layout::new::<(String, Option<i32>)>()))?, // lowercase
        math(m::vector(1, Layout::new::<i32>()))?,             // index_parents push/pop
        math(m::mul(2, math(m::vector(1, Layout::new::<String>()))?))?, // name stacks
        names,
    ]))
}
/// equality_delete_batches (arrow/delete_file_loader.rs 276-311) before its
/// transformer: prune_columns (spec/schema/prune_columns.rs 28-46, 103-169)
/// visits the whole table schema, then the key IDs are collected, the pruned
/// fields copied into a Schema behind an Arc, and the first batch builds the
/// EqualityColumnNesting top-level ID set (delete_file_loader.rs 339-358); a
/// flat file moves no column. When every table field is a key, pruning clones
/// the table StructType with both of its warmed lookup maps (spec/datatypes.rs
/// 474-484, 553-578).
fn equality_prune_bytes(table: &iceberg::spec::Schema, ids: &[i32]) -> Result<usize, Refusal> {
    let fields = table.as_struct().fields();
    let all = fields.len();
    let keys = ids.len();
    let pruned = || fields.iter().filter(|field| ids.contains(&field.id));
    if pruned().count() != keys {
        return Err(Refusal::ScalarProfile);
    }
    let mut q = math(m::sum(&[
        math(m::hash(keys, Layout::new::<i32>()))?, // selected ID set
        math(m::mul(all, Layout::new::<Option<Type>>().size()))?, // visit results
        math(m::mul(all, Layout::new::<Arc<NestedField>>().size()))?, // selected fields
        math(m::mul(keys, Layout::new::<i32>().size()))?, // projection
        math(m::mul(keys, Layout::new::<Arc<NestedField>>().size()))?, // fields().to_vec()
        flat_schema_build_bytes(pruned().map(AsRef::as_ref))?,
        math(m::arc(Layout::new::<iceberg::spec::Schema>()))?,
        math(m::hash(keys, Layout::new::<i32>()))?, // nesting top-level IDs
    ]))?;
    if keys == all {
        let names = fields
            .iter()
            .try_fold(0, |n, field| math(m::add(n, field.name.len())))?;
        q = math(m::sum(&[
            q,
            math(m::mul(all, Layout::new::<Arc<NestedField>>().size()))?,
            math(m::hash(all, Layout::new::<(i32, usize)>()))?,
            math(m::hash(all, Layout::new::<(String, usize)>()))?,
            names,
        ]))?;
    }
    Ok(q)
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
/// Same official transformer source before an actual delete evolution, plus
/// its pruning. The transformer now converts only the pruned key fields; the
/// whole-table transformer terms below still bound that subset. The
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
    math(m::add(
        source_bytes(table, ids.len(), ids.len(), schema, false, false, Some(ids))?,
        equality_prune_bytes(table, ids)?,
    ))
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
        // get_arrow_projection_mask_with_field_ids (reader/projection.rs
        // 146-272): ProjectedFields leaf IDs (594-631), their ID set, and a
        // column_map holding one single-index Vec per matched projected leaf.
        // A flat file has no struct or variant, so presence and variant leaf
        // maps stay empty and the second filter pass hashes no Field.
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
            math(m::add(
                math(m::hash(required, Layout::new::<(i32, Vec<usize>)>()))?,
                math(m::mul(
                    required,
                    math(m::vector(1, Layout::new::<usize>()))?,
                ))?,
            ))?
        } else {
            0
        }, // column_map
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
