//! NEW W requests of the existing official flat, no-delete projection route.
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
use iceberg::spec::{DataContentType, DataFileFormat, NestedField, PrimitiveType, Type};

use super::transform_quote::Refusal;
use crate::official_quote::layout_math as m;

fn math<T>(value: Result<T, m::Overflow>) -> Result<T, Refusal> {
    value.map_err(|_| Refusal::Arithmetic)
}
fn same_scalar(ice: &Type, arrow: &DataType) -> bool {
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
/// V2 ordinary Parquet position deletes only. The ORIGINAL planner chooses
/// which files apply to this actual task, including sequence/partition rules.
/// Exact held role/path/extent remains the concrete NativeReader's authority;
/// no path here may open another member. Puffin/DV, encryption and EQ are later.
fn position_deletes(task: &FileScanTask) -> bool {
    task.deletes().iter().all(|delete| {
        delete.file_type() == DataContentType::PositionDeletes
            && delete.file_format() == DataFileFormat::Parquet
            && !delete.file_path().is_empty()
            && delete.file_size_in_bytes() != 0
            && delete.key_metadata().is_none()
            && delete.equality_ids().is_none()
            && delete.referenced_data_file().is_none()
            && delete.content_offset().is_none()
            && delete.content_size_in_bytes().is_none()
    })
}
/// Concrete source envelope only. The existing official projection and
/// RecordBatchTransformer execute the actual semantics; this preflight limits
/// the source families to same-ID, same-type fields already physically present.
/// Field-ID rename is covered: physical Arrow names stay bound to their exact
/// Parquet descriptor; logical names come from the captured selected schema.
/// Existing checked position parsing/filtering has its own prior W receipts.
/// Casts/defaults/partitions/EQ deletes/name mapping require later bills.
fn profile(task: &FileScanTask, file: &CheckedParquetFile, expected: &Schema) -> bool {
    let fields = task.schema().as_struct().fields();
    let ids = task.project_field_ids();
    if fields.is_empty()
        || fields.len() > 16
        || ids.len() > 16
        || ids.len() != expected.fields().len()
        || expected.metadata().capacity() != 0
        || file.arrow_schema.metadata().capacity() != 0
        || file.arrow_schema.fields().len() != fields.len()
        || file.parquet_schema.num_columns() != fields.len()
        || task.predicate().is_some()
        || !position_deletes(task)
        || task.name_mapping().is_some()
        || task.data_file_format() != DataFileFormat::Parquet
        || task.key_metadata().is_some()
        || task.start() != 0
        || (task.length() != 0 && task.length() != task.file_size_in_bytes())
        || task
            .partition_spec()
            .is_some_and(|spec| !spec.fields().is_empty())
        || task
            .partition()
            .is_some_and(|partition| !partition.fields().is_empty())
    {
        return false;
    }
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    for (i, ice) in fields.iter().enumerate() {
        if ice.name.is_empty()
            || fields[..i]
                .iter()
                .any(|before| before.id == ice.id || before.name == ice.name)
        {
            return false;
        }
        let arrow = &file.arrow_schema.fields()[i];
        let leaf = file.parquet_schema.column(i);
        let basic = leaf.self_type().get_basic_info();
        // Renaming changes ONLY the selected logical name. Continue binding
        // the admitted physical Arrow schema to its ORIGINAL descriptor and
        // exact field ID/type/nullability. Physical names must independently
        // remain nonempty/unique, excluding unquoted converter error branches.
        if arrow.name().is_empty()
            || file.arrow_schema.fields()[..i]
                .iter()
                .any(|before| before.name() == arrow.name())
            || arrow.is_nullable() == ice.required
            || !same_scalar(ice.field_type.as_ref(), arrow.data_type())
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
        // The expected root is the separately-paid actual SourceBuilder schema.
        // Exact doc/ID metadata guarantees the final with_schema is infallible
        // after the official transformer rebuilt these same canonical values.
        if arrow.name() != &ice.name
            || arrow.is_nullable() == ice.required
            || !same_scalar(ice.field_type.as_ref(), arrow.data_type())
            || !canonical_id(arrow.metadata().get(key), *id)
            || arrow.metadata().get("doc").map(String::as_str) != ice.doc.as_deref()
            || arrow.metadata().len() != 1 + usize::from(ice.doc.is_some())
        {
            return false;
        }
    }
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
fn converted_schema_bytes(file: &CheckedParquetFile, selected: usize) -> Result<usize, Refusal> {
    let layouts = iceberg::arrow::checked_reader_layouts();
    let mut q = math(m::sum(&[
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
    ]))?;
    // Sum over ALL physical fields rather than predicting selection or map
    // iteration order. Selected fields form a subset; names/docs are borrowed
    // actual UTF-8 bytes, never compressed/file-length allowances.
    for field in file.arrow_schema.fields() {
        let name = field.name().len();
        q = math(m::add(
            q,
            math(m::sum(&[
                name, // NestedField name clone
                field.metadata().get("doc").map_or(0, String::len),
                math(m::mul(2, name))?, // before/after visitor field-name stack copies
                math(m::mul(2, Layout::new::<&str>().size()))?, // chain(vec![name]) twice
                math(m::mul(8, name.max(8)))?, // both join String request histories
                name,                   // indexes() cloned key before replacing short-map entry
                // str::to_lowercase expands each source scalar to at most THREE
                // Unicode scalars in this locked Rust source. 12 bytes per input
                // byte covers all UTF-8 expansion;4 covers its full geometric
                // String request history, including the zero/minimum request.
                math(m::mul(4, math(m::mul(12, name))?.max(8)))?,
            ]))?,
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
pub(crate) fn field_hash_bytes(file: &CheckedParquetFile) -> Result<usize, Refusal> {
    let mut total = 0;
    for field in file.arrow_schema.fields() {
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
    let all = task.schema().as_struct().fields().len();
    let selected = task.project_field_ids().len();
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
        if task.deletes().is_empty() {
            0
        } else {
            math(m::arc(layouts.filter_state()))?
        },
        math(m::vector(selected, Layout::new::<i32>()))?, // leaf_field_ids push
        math(m::hash(selected, Layout::new::<i32>()))?,   // selected-ID set
        math(m::hash(all, Layout::new::<(Arc<Field>, i32)>()))?,
        field_hash_bytes(file)?, // Field-key hash scratch at insert/get/rehash
        math(m::hash(all, Layout::new::<(i32, usize)>()))?,
        math(m::mul(2, fields_filter_bytes(all)?))?,
        converted_schema_bytes(file, selected)?,
        math(m::vector(selected, Layout::new::<usize>()))?,
        math(m::vector(all, Layout::new::<bool>()))?, // ProjectionMask::leaves
        math(m::mul(selected, Layout::new::<i32>().size()))?, // transformer builder .to_vec
        // Same official full schema conversion used by native bootstrap. It
        // is a NEW invocation here, paid independently on this original W.
        super::bootstrap::flat_arrow_schema_bytes(task.schema())
            .map_err(|_| Refusal::ScalarProfile)?,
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
