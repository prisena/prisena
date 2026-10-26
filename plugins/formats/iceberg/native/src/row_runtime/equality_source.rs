//! Finite original-account equality-delete source family; NOT row authority.
//! The official parser/binder/Arrow visitor executes semantics. This module
//! only validates the real field-ID family and derives prior request payments.
use iceberg::scan::FileScanTask;
use iceberg::spec::{DataContentType, DataFileFormat, PrimitiveType, Type};

pub(super) const MAX_EQUALITY_ROWS: usize = 16;
pub(super) const MAX_EQUALITY_FILES: usize = 16;
pub(super) const MAX_FIELDS: usize = 16;

// Equality columns inherit identifier restrictions except optional fields and
// optional parents. The present flat family has no parents. Float/double are
// illegal KEY types even though they remain legitimate physical data columns.
fn legal_key(field_type: &Type) -> bool {
    matches!(
        field_type,
        Type::Primitive(
            PrimitiveType::Boolean
                | PrimitiveType::Int
                | PrimitiveType::Long
                | PrimitiveType::String
        )
    )
}
/// Borrow only the actual official Task/schema. No key/predicate, ID Vec,
/// Schema, mask, path, source, account or decoder is constructed here.
pub(super) fn selected_deletes(task: &FileScanTask) -> bool {
    let fields = task.schema().as_struct().fields();
    if fields.is_empty()
        || fields.len() > MAX_FIELDS
        || task
            .deletes()
            .iter()
            .filter(|delete| delete.file_type() == DataContentType::EqualityDeletes)
            .count()
            > MAX_EQUALITY_FILES
    {
        return false;
    }
    let has_equality = task
        .deletes()
        .iter()
        .any(|delete| delete.file_type() == DataContentType::EqualityDeletes);
    // Composition does not double the finite per-Task delete-file envelope.
    // Preserve position-only admission; mixed/EQ Tasks have at most16 total.
    if has_equality && task.deletes().len() > MAX_EQUALITY_FILES {
        return false;
    }
    if has_equality && !task.case_sensitive() {
        // Official predicate binding resolves names after ID-based evolution.
        // Reject case-fold collisions without allocating a temporary name/map.
        for (index, field) in fields.iter().enumerate() {
            if fields[..index].iter().any(|before| {
                before
                    .name
                    .chars()
                    .flat_map(char::to_lowercase)
                    .eq(field.name.chars().flat_map(char::to_lowercase))
            }) {
                return false;
            }
        }
    }
    for delete in task.deletes() {
        if delete.file_format() != DataFileFormat::Parquet
            || delete.file_path().is_empty()
            || delete.file_size_in_bytes() == 0
            || delete.key_metadata().is_some()
            || delete.referenced_data_file().is_some()
            || delete.content_offset().is_some()
            || delete.content_size_in_bytes().is_some()
        {
            return false;
        }
        match delete.file_type() {
            DataContentType::PositionDeletes if delete.equality_ids().is_none() => (),
            DataContentType::EqualityDeletes => {
                let Some(ids) = delete.equality_ids() else {
                    return false;
                };
                if ids.is_empty() || ids.len() > MAX_FIELDS {
                    return false;
                }
                for (index, id) in ids.iter().enumerate() {
                    if ids[..index].contains(id) {
                        return false;
                    }
                    let Some(field) = fields.iter().find(|field| field.id == *id) else {
                        return false;
                    };
                    if !legal_key(field.field_type.as_ref()) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}
/// Actual data key profile, including keys not selected for output. Missing
/// optional non-Identity keys retain original visitor NULL semantics. A real
/// nonNULL Identity constant is supplied only by the later final transformer;
/// refuse that exact branch until its original constant-aware EQ seam exists.
pub(super) fn data_profile(task: &FileScanTask, file: &iceberg::arrow::CheckedParquetFile) -> bool {
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    for id in task
        .deletes()
        .iter()
        .filter(|d| d.file_type() == DataContentType::EqualityDeletes)
        .flat_map(|d| d.equality_ids().into_iter().flatten())
    {
        let Some(field) = task
            .schema()
            .as_struct()
            .fields()
            .iter()
            .find(|f| f.id == *id)
        else {
            return false;
        };
        if !crate::official_quote::identity_partition::data_id(*id) {
            return false;
        }
        let physical = file
            .arrow_schema
            .fields()
            .iter()
            .find(|f| super::projection_source::canonical_id(f.metadata().get(key), *id));
        if physical.is_none() {
            if field.required || field.initial_default.is_some() {
                return false;
            }
            if let (Some(spec), Some(partition)) = (task.partition_spec(), task.partition())
                && spec.fields().iter().enumerate().any(|(i, p)| {
                    p.source_id == *id && partition.fields().get(i).is_some_and(Option::is_some)
                })
            {
                return false;
            }
        }
    }
    true
}
/// Required physical projection-validation IDs: real output IDs UNION actual
/// selected EQ key IDs. The native reader still decodes full physical columns;
/// the official transformer continues to publish only original output IDs.
pub(super) fn required_field_count(task: &FileScanTask) -> Option<usize> {
    if !selected_deletes(task) {
        return None;
    }
    let mut ids = [0i32; MAX_FIELDS];
    let mut len = 0;
    for id in task.project_field_ids().iter().chain(
        task.deletes()
            .iter()
            .filter(|delete| delete.file_type() == DataContentType::EqualityDeletes)
            .flat_map(|delete| delete.equality_ids().into_iter().flatten()),
    ) {
        if !ids[..len].contains(id) {
            *ids.get_mut(len)? = *id;
            len += 1;
        }
    }
    Some(len)
}

use super::transform_quote::Refusal;
use crate::official_quote::layout_math as m;
use datafusion::arrow::array::{
    Array, ArrayRef, BooleanArray, Int32Array, Int64Array, RecordBatch, Scalar, StringArray,
    StructArray,
};
use datafusion::arrow::datatypes::{DataType, Schema as ArrowSchema, SchemaRef as ArrowSchemaRef};
use iceberg::arrow::{
    CheckedEqualityCompilation, CheckedEqualityControl, CheckedParquetFile, CheckedWorkOwner,
};
use iceberg::expr::{BoundPredicate, Predicate, PredicateOperator};
use iceberg::scan::FileScanTaskDeleteFile;
use iceberg::spec::{Literal, PrimitiveLiteral, SchemaRef, Type as IceType};
use prisena_plugin_sdk::query_funding::{FundingError, QueryWorkingOwner, WorkingLease};
use std::alloc::Layout;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn math<T>(value: Result<T, m::Overflow>) -> Result<T, Refusal> {
    value.map_err(|_| Refusal::Arithmetic)
}
fn sum(values: &[usize]) -> Result<usize, Refusal> {
    math(m::sum(values))
}
fn mul(a: usize, b: usize) -> Result<usize, Refusal> {
    math(m::mul(a, b))
}
fn arc<T>() -> Result<usize, Refusal> {
    math(m::arc(Layout::new::<T>()))
}
fn vector<T>(n: usize) -> Result<usize, Refusal> {
    math(m::vector(n, Layout::new::<T>()))
}
fn exact<T>(n: usize) -> Result<usize, Refusal> {
    Layout::array::<T>(n)
        .map(|layout| layout.size())
        .map_err(|_| Refusal::Arithmetic)
}
fn bytes(n: usize) -> Result<usize, Refusal> {
    math(m::align(n, 64))
}
fn field_upper(fields: &[Layout]) -> Result<Layout, Refusal> {
    let alignment = fields.iter().map(Layout::align).max().unwrap_or(1);
    let size = fields.iter().try_fold(0, |n, field| {
        math(m::add(n, math(m::align(field.size(), alignment))?))
    })?;
    Layout::from_size_align(size, alignment).map_err(|_| Refusal::Arithmetic)
}
#[derive(Clone, Copy, Default)]
struct Facts {
    nodes: usize,
    logical: usize,
    unary: usize,
    binary: usize,
    names: usize,
    values: usize,
    scalars: usize,
    scalar_casts: usize,
}
impl Facts {
    fn plus(self, other: Self) -> Result<Self, Refusal> {
        Ok(Self {
            nodes: math(m::add(self.nodes, other.nodes))?,
            logical: math(m::add(self.logical, other.logical))?,
            unary: math(m::add(self.unary, other.unary))?,
            binary: math(m::add(self.binary, other.binary))?,
            names: math(m::add(self.names, other.names))?,
            values: math(m::add(self.values, other.values))?,
            scalars: math(m::add(self.scalars, other.scalars))?,
            scalar_casts: math(m::add(self.scalar_casts, other.scalar_casts))?,
        })
    }
}
fn predicate_facts(predicate: &Predicate) -> Result<Facts, Refusal> {
    let mut value = Facts {
        nodes: 1,
        ..Facts::default()
    };
    match predicate {
        Predicate::AlwaysTrue | Predicate::AlwaysFalse => (),
        Predicate::And(expression) | Predicate::Or(expression) => {
            value.logical = 1;
            for child in expression.inputs() {
                value = value.plus(predicate_facts(child)?)?;
            }
        }
        Predicate::Unary(expression)
            if matches!(
                expression.op(),
                PredicateOperator::IsNull | PredicateOperator::NotNull
            ) =>
        {
            value.unary = 1;
            value.names = expression.term().name().len();
        }
        Predicate::Binary(expression) if expression.op() == PredicateOperator::NotEq => {
            value.binary = 1;
            value.names = expression.term().name().len();
            value.scalars = scalar_bytes(expression.literal().literal())?;
            value.values = match expression.literal().literal() {
                PrimitiveLiteral::Boolean(_)
                | PrimitiveLiteral::Int(_)
                | PrimitiveLiteral::Long(_) => 0,
                PrimitiveLiteral::String(value) => value.len(),
                _ => return Err(Refusal::ScalarProfile),
            };
        }
        _ => return Err(Refusal::ScalarProfile),
    }
    Ok(value)
}
struct FileShape {
    schema: ArrowSchemaRef,
    descriptor: Arc<datafusion::parquet::schema::types::SchemaDescriptor>,
    table: SchemaRef,
    ids: [i32; MAX_FIELDS],
    keys: usize,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    File,
    Parse,
    Prefix,
    Compiled,
}
struct Payment<H> {
    _input: Option<Vec<RecordBatch>>,
    file: Option<FileShape>,
    _schema: Option<CheckedWorkOwner>,
    _parent: CheckedWorkOwner,
    hold: Arc<H>,
    stage: Stage,
    facts: Facts,
    error_used: AtomicBool,
    _payment: WorkingLease,
}
struct Failure {
    cause: iceberg::Error,
    _owner: CheckedWorkOwner,
}
impl std::fmt::Debug for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
fn payment_bytes<H>(error: bool) -> Result<usize, Refusal> {
    sum(&[
        arc::<Payment<H>>()?,
        if error { arc::<Failure>()? } else { 0 },
    ])
}
fn file_profile(
    delete: &FileScanTaskDeleteFile,
    file: &CheckedParquetFile,
    table: &SchemaRef,
) -> bool {
    let Some(ids) = delete.equality_ids() else {
        return false;
    };
    if ids.is_empty()
        || ids.len() > MAX_FIELDS
        || file.arrow_schema.fields().len() != ids.len()
        || file.parquet_schema.num_columns() != ids.len()
        || file.arrow_schema.metadata().capacity() != 0
    {
        return false;
    }
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    for (index, field) in file.arrow_schema.fields().iter().enumerate() {
        let leaf = file.parquet_schema.column(index);
        let info = leaf.self_type().get_basic_info();
        let Some(id) = field
            .metadata()
            .get(key)
            .and_then(|value| value.parse::<i32>().ok())
        else {
            return false;
        };
        let Some(target) = table
            .as_struct()
            .fields()
            .iter()
            .find(|target| target.id == id)
        else {
            return false;
        };
        if field.name().is_empty()
            || file.arrow_schema.fields()[..index]
                .iter()
                .any(|before| before.name() == field.name())
            || !ids.contains(&id)
            || ids.iter().filter(|value| **value == id).count() != 1
            || !super::projection_source::canonical_id(field.metadata().get(key), id)
            || file.arrow_schema.fields()[..index]
                .iter()
                .any(|before| before.metadata().get(key) == field.metadata().get(key))
            || !legal_key(target.field_type.as_ref())
            || (!super::projection_source::same_scalar(
                target.field_type.as_ref(),
                field.data_type(),
            ) && !matches!(
                (target.field_type.as_ref(), field.data_type()),
                (Type::Primitive(PrimitiveType::Long), DataType::Int32)
            ))
            || field.is_nullable() == target.required
            || leaf.path().parts().len() != 1
            || leaf.path().parts()[0] != *field.name()
            || !info.has_id()
            || info.id() != id
        {
            return false;
        }
    }
    true
}
fn parse_bytes<H>(file: &FileShape, batches: &[RecordBatch]) -> Result<usize, Refusal> {
    let rows = batches
        .iter()
        .try_fold(0, |n, batch| math(m::add(n, batch.num_rows())))?;
    if rows > MAX_EQUALITY_ROWS || batches.len() > MAX_EQUALITY_ROWS {
        return Err(Refusal::ScalarProfile);
    }
    let keys = file.keys;
    let mut names = 0;
    let mut values = 0;
    for id in &file.ids[..keys] {
        let field = file
            .table
            .as_struct()
            .fields()
            .iter()
            .find(|field| field.id == *id)
            .ok_or(Refusal::ScalarProfile)?;
        names = math(m::add(names, field.name.len()))?;
    }
    for batch in batches {
        if batch.schema_ref() != &file.schema {
            return Err(Refusal::ScalarProfile);
        }
        for column in batch.columns() {
            match column.data_type() {
                DataType::Boolean if column.as_any().is::<BooleanArray>() => (),
                DataType::Int32 if column.as_any().is::<Int32Array>() => (),
                DataType::Int64 if column.as_any().is::<Int64Array>() => (),
                DataType::Utf8 => {
                    let column = column
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .ok_or(Refusal::ScalarProfile)?;
                    for value in column.iter().flatten() {
                        values = math(m::add(values, value.len()))?;
                    }
                }
                _ => return Err(Refusal::ScalarProfile),
            }
        }
    }
    let cells = mul(rows, keys)?;
    // Literal Vec->primitive clone->Datum clone are three independent String
    // copies. Every non-NULL cell has two Reference Strings and four or fewer
    // Predicate Boxes after cell/row ORs and the balanced row AND tree.
    let iterator = field_upper(&[
        Layout::new::<std::vec::IntoIter<Option<Literal>>>(),
        Layout::new::<PrimitiveType>(),
    ])?;
    let mut q = sum(&[
        payment_bytes::<H>(true)?,
        exact::<RecordBatch>(batches.len())?,
        mul(batches.len(), exact::<ArrayRef>(keys)?)?,
        mul(batches.len(), arc::<StructArray>()?)?,
        mul(batches.len(), exact::<(ArrayRef, String, IceType)>(keys)?)?,
        mul(
            batches.len(),
            vector::<(
                Box<dyn ExactSizeIterator<Item = iceberg::Result<Option<iceberg::spec::Datum>>>>,
                String,
            )>(keys)?,
        )?,
        mul(cells, Layout::new::<Option<Literal>>().size())?,
        mul(mul(batches.len(), keys)?, iterator.size())?,
        mul(3, values)?,
        mul(math(m::add(mul(2, rows)?, batches.len()))?, names)?,
        vector::<Predicate>(rows)?,
        mul(mul(2, rows)?, Layout::new::<Predicate>().size())?,
        mul(mul(4, cells)?, Layout::new::<Predicate>().size())?,
        math(m::hash(keys, Layout::new::<i32>()))?,
        // Real official evolution/Arrow schema conversion; source independent
        // of literals, fixed metadata cache, input/raw/helper and parser owners.
        super::projection_source::equality_evolution_bytes(
            &file.table,
            &file.ids[..keys],
            &file.schema,
            &file.descriptor,
        )?,
    ])?;
    q = math(m::add(
        q,
        mul(batches.len(), super::projection_source::batch_bytes(keys)?)?,
    ))?;
    // Before the SAME original delete-side transformer/parser. These NEW
    // promotion buffers do not borrow raw/helper/schema/parser/control fees.
    for batch in batches {
        q = math(m::add(
            q,
            delete_evolution_batch_bytes(&file.table, &file.ids[..file.keys], batch)?,
        ))?;
    }

    Ok(q)
}
pub(crate) fn delete_evolution_batch_bytes(
    table: &SchemaRef,
    ids: &[i32],
    batch: &RecordBatch,
) -> Result<usize, Refusal> {
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let mut q = 0;
    for id in ids {
        let target = table
            .as_struct()
            .fields()
            .iter()
            .find(|f| f.id == *id)
            .ok_or(Refusal::ScalarProfile)?;
        let index = batch
            .schema_ref()
            .fields()
            .iter()
            .position(|f| super::projection_source::canonical_id(f.metadata().get(key), *id))
            .ok_or(Refusal::ScalarProfile)?;
        let ty = batch.column(index).data_type();
        let extra = if super::projection_source::same_scalar(&target.field_type, ty) {
            0
        } else if matches!(
            (target.field_type.as_ref(), ty),
            (Type::Primitive(PrimitiveType::Long), DataType::Int32)
        ) {
            super::evolution_source::promote_int32_bytes(batch.num_rows())?
        } else {
            return Err(Refusal::ScalarProfile);
        };
        q = math(m::add(q, extra))?;
    }
    Ok(q)
}
/// Original try_cast_literal casts one logical Long scalar to physical Int32
/// per applicable predicate/batch. Default-safe numeric unary creates values
/// and validity round64 buffers/Bytes, typed array Arc, then Scalar<ArrayRef> Arc.
pub(crate) fn scalar_cast_bytes() -> Result<usize, Refusal> {
    sum(&[
        arc::<Int32Array>()?,
        arc::<Scalar<ArrayRef>>()?,
        mul(2, bytes(1)?)?,
        mul(2, super::transform_quote::buffer_control_bytes()?)?,
    ])
}
fn name_field<'a>(task: &'a FileScanTask, name: &str) -> Option<&'a iceberg::spec::NestedField> {
    task.schema()
        .as_struct()
        .fields()
        .iter()
        .find(|f| {
            if task.case_sensitive() {
                f.name == name
            } else {
                f.name
                    .chars()
                    .flat_map(char::to_lowercase)
                    .eq(name.chars().flat_map(char::to_lowercase))
            }
        })
        .map(AsRef::as_ref)
}
/// Pure actual parsed tree/file guard. The checked compiler's paid temporary
/// view binds affected logical Long keys to physical Int32. The original binder
/// normalizes in-range values to Int and folds out-of-range NotEq to true;
/// therefore this path makes no per-batch safe scalar cast requests.
pub(crate) fn scalar_cast_count(
    predicate: &Predicate,
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    match predicate {
        Predicate::AlwaysTrue | Predicate::AlwaysFalse => Ok(0),
        Predicate::And(v) | Predicate::Or(v) => v
            .inputs()
            .iter()
            .try_fold(0, |n, p| math(m::add(n, scalar_cast_count(p, task, file)?))),
        Predicate::Unary(_) => Ok(0),
        Predicate::Binary(v) if v.op() == PredicateOperator::NotEq => {
            let target = name_field(task, v.term().name()).ok_or(Refusal::ScalarProfile)?;
            let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
            let physical =
                file.arrow_schema.fields().iter().find(|f| {
                    super::projection_source::canonical_id(f.metadata().get(key), target.id)
                });
            if matches!(
                (target.field_type.as_ref(), physical.map(|f| f.data_type())),
                (Type::Primitive(PrimitiveType::Long), Some(DataType::Int32))
            ) {
                if !matches!(v.literal().literal(), PrimitiveLiteral::Long(_)) {
                    return Err(Refusal::ScalarProfile);
                }
                Ok(0) // Every i64 is normalized by the original binder.
            } else {
                Ok(0)
            }
        }
        _ => Err(Refusal::ScalarProfile),
    }
}
fn physical_binding_field(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    field: &iceberg::spec::NestedField,
) -> bool {
    matches!(
        field.field_type.as_ref(),
        Type::Primitive(PrimitiveType::Long)
    ) && task.deletes().iter().any(|delete| {
        delete.file_type() == DataContentType::EqualityDeletes
            && delete
                .equality_ids()
                .is_some_and(|ids| ids.contains(&field.id))
    }) && file.arrow_schema.fields().iter().any(|physical| {
        physical.data_type() == &DataType::Int32
            && super::projection_source::canonical_id(
                physical
                    .metadata()
                    .get(datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY),
                field.id,
            )
    })
}
/// Actual NEW temporary SchemaBuilder requests before original predicate bind.
/// No schema/field/cache/accessor is built or warmed by this borrowed quote.
pub(crate) fn binding_schema_bytes(
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    let fields = task.schema().as_struct().fields();
    if !fields.iter().any(|f| physical_binding_field(task, file, f)) {
        return Ok(0);
    }
    let n = fields.len();
    let layouts = iceberg::arrow::checked_reader_layouts();
    let mut q = sum(&[
        // with_fields extends directly from the exact-size Map iterator: one
        // builder Vec, no separately collected caller Vec or field-type Vec.
        vector::<Arc<iceberg::spec::NestedField>>(n)?,
        arc::<iceberg::spec::Schema>()?,
        math(m::hash(
            task.schema().identifier_field_ids().len(),
            Layout::new::<i32>(),
        ))?,
        mul(n, math(m::arc(layouts.accessor()))?)?,
        math(m::hash(n, layouts.accessor_entry()))?,
        math(m::hash(
            n,
            Layout::new::<(i32, Arc<iceberg::spec::NestedField>)>(),
        ))?,
        math(m::hash(n, Layout::new::<(String, i32)>()))?, // full name
        math(m::hash(mul(2, n)?, Layout::new::<(String, i32)>()))?, // short reserve(n)
        math(m::hash(n, Layout::new::<(i32, String)>()))?, // into_iter collects reversed map
        math(m::hash(n, Layout::new::<(String, i32)>()))?, // lowercase map
        vector::<i32>(1)?, // flat index_parents push/pop; its result map stays empty
        mul(2, vector::<String>(1)?)?, // flat name visitor's two reused stacks
    ])?;
    for field in fields {
        if !matches!(field.field_type.as_ref(), Type::Primitive(_)) {
            return Err(Refusal::ScalarProfile);
        }
        let name = field.name.len();
        q = math(m::add(
            q,
            sum(&[
                mul(2, name)?,                         // before_struct_field's two String copies
                mul(2, Layout::new::<&str>().size())?, // chain(vec![name]) twice
                mul(8, name.max(8))?, // both join String allocation/growth histories
                name,                 // indexes() short-map key clone
                // Locked str::to_lowercase can expand Unicode;12x source bytes
                // plus geometric String requests covers the exact flat name path.
                mul(4, mul(12, name)?.max(8))?,
            ])?,
        ))?;
        if physical_binding_field(task, file, field) {
            if field.initial_default.is_some() || field.write_default.is_some() {
                return Err(Refusal::ScalarProfile);
            }
            q = math(m::add(
                q,
                sum(&[
                    arc::<iceberg::spec::NestedField>()?,
                    Layout::new::<Type>().size(), // actual new Box<Type::Primitive(Int)>
                    name,
                    field.doc.as_ref().map_or(0, String::len),
                ])?,
            ))?;
        }
    }
    Ok(q)
}
fn compiler_bytes<H>(
    facts: Facts,
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    let fields = file.parquet_schema.num_columns();
    let leaves = math(m::add(facts.unary, facts.binary))?;
    let required = required_field_count(task).ok_or(Refusal::ScalarProfile)?;
    let functions = field_upper(&[
        Layout::new::<usize>(),
        Layout::new::<Arc<dyn datafusion::arrow::array::Datum + Send + Sync>>(),
    ])?;
    type PredFn = dyn FnMut(RecordBatch) -> Result<BooleanArray, datafusion::arrow::error::ArrowError>
        + Send
        + 'static;
    let mut q = sum(&[
        payment_bytes::<H>(false)?,
        binding_schema_bytes(task, file)?,
        // Clone original unbound tree, combine files, then bind its real
        // logical nodes. No rewrite_not constructor runs on this source path.
        mul(mul(2, facts.logical)?, Layout::new::<Predicate>().size())?,
        mul(
            mul(2, facts.logical)?,
            Layout::new::<BoundPredicate>().size(),
        )?,
        mul(2, facts.names)?,
        mul(2, facts.values)?,
        if task.case_sensitive() {
            0
        } else {
            mul(48, facts.names.max(leaves))?
        },
        mul(facts.logical, 2 * Layout::new::<Box<PredFn>>().size())?,
        mul(facts.unary, Layout::new::<usize>().size())?,
        mul(facts.binary, functions.size())?,
        Layout::new::<datafusion::parquet::arrow::arrow_reader::ArrowPredicateFn<Box<PredFn>>>()
            .size(),
        exact::<Box<dyn datafusion::parquet::arrow::arrow_reader::ArrowPredicate>>(1)?,
        vector::<usize>(required)?,
        exact::<usize>(required)?,
        vector::<bool>(fields)?,
        math(m::hash(required, Layout::new::<i32>()))?,
        math(m::hash(fields, Layout::new::<(i32, usize)>()))?,
        // bound_reference uses eager ok_or(invalid_data!(format!..)) even on
        // success. These real message histories are not an error-only margin.
        mul(
            4,
            math(m::add(
                mul(
                    leaves,
                    "Leaf column `` in predicates cannot be found in the required column indices."
                        .len(),
                )?,
                facts.names,
            ))?,
        )?,
    ])?;
    q = math(m::add(q, facts.scalars)?)?;
    Ok(q)
}
fn scalar_bytes(literal: &PrimitiveLiteral) -> Result<usize, Refusal> {
    let owner = super::transform_quote::buffer_control_bytes()?;
    match literal {
        PrimitiveLiteral::Boolean(_) => sum(&[arc::<Scalar<BooleanArray>>()?, bytes(1)?, owner]),
        PrimitiveLiteral::Int(_) => sum(&[arc::<Scalar<Int32Array>>()?, 4, owner]),
        PrimitiveLiteral::Long(_) => sum(&[arc::<Scalar<Int64Array>>()?, 8, owner]),
        PrimitiveLiteral::String(value) => sum(&[
            arc::<Scalar<StringArray>>()?,
            bytes(8)?,
            bytes(value.len())?,
            mul(2, owner)?,
        ]),
        _ => Err(Refusal::ScalarProfile),
    }
}
/// NEW data-stage requests of the real bound equality program. Existing raw
/// input/helper and final forwarding are distinct already-paid owner scopes.
pub(super) fn batch_bytes<H: Send + Sync + 'static>(
    owner: &CheckedWorkOwner,
    input: &RecordBatch,
) -> Result<usize, Refusal> {
    let compilation = owner
        .downcast_ref::<CheckedEqualityCompilation>()
        .ok_or(Refusal::ScalarProfile)?;
    let work = compilation.work_owner().ok_or(Refusal::ScalarProfile)?;
    let payment = work
        .downcast_ref::<Payment<H>>()
        .ok_or(Refusal::ScalarProfile)?;
    if payment.stage != Stage::Compiled {
        return Err(Refusal::ScalarProfile);
    }
    if compilation.predicate_is_empty() {
        return Ok(0);
    }
    let facts = payment.facts;
    let width = input.num_columns();
    let rows = input.num_rows();
    let owner = super::transform_quote::buffer_control_bytes()?;
    let bitmap = bytes(rows.div_ceil(8))?;
    // This prior bill uses the original physical batch. In a mixed Task the
    // separate paid position kernel runs first and can only remove rows/value
    // bytes; its resulting width/types are unchanged. Every EQ request below
    // is therefore bounded by this same raw geometry, without borrowing the
    // independently paid position mask/kernel/forwarding scope.
    // AND/OR evaluation makes one columns Vec clone per actual logical node.
    // Every compare/unary/boolean node has <=3 new bitmap/Bytes requests,
    // including the nullable Kleene intermediate branches.
    sum(&[
        mul(facts.logical, exact::<ArrayRef>(width)?)?,
        mul(facts.scalar_casts, scalar_cast_bytes()?)?,
        mul(mul(3, facts.nodes)?, math(m::add(bitmap, owner))?)?,
        vector::<usize>(width)?,
        exact::<ArrayRef>(width)?,
        exact::<Arc<datafusion::arrow::datatypes::Field>>(width)?,
        math(m::arc(
            Layout::array::<Arc<datafusion::arrow::datatypes::Field>>(width)
                .map_err(|_| Refusal::Arithmetic)?,
        ))?,
        arc::<ArrowSchema>()?,
        // Actual Arrow filter result/copy/kernel history; includes the single
        // selected mask envelope, not another raw decoder/helper allowance.
        super::transform_quote::position_kernel_bytes(input)?,
    ])
}
/// Actual carrier Arc/header, exact slot Vec and native receipt/first-error
/// shell. Pure reflection only, separate from file/parser/compiler/kernel fees.
pub(crate) fn compilation_bytes<H>(carrier: Layout, slots: Layout) -> Result<usize, Refusal> {
    sum(&[
        payment_bytes::<H>(true)?,
        math(m::arc(carrier))?,
        slots.size(),
    ])
}
pub(crate) struct EqualityControl<H, R> {
    original: QueryWorkingOwner,
    hold: Arc<H>,
    refuse: R,
}
impl<H, R> EqualityControl<H, R> {
    pub(crate) fn new(original: QueryWorkingOwner, hold: Arc<H>, refuse: R) -> Self {
        Self {
            original,
            hold,
            refuse,
        }
    }
}
impl<H: Send + Sync + 'static, R: Fn(FundingError) -> iceberg::Error + Send + Sync>
    EqualityControl<H, R>
{
    fn issue(&self, q: Result<usize, Refusal>) -> iceberg::Result<WorkingLease> {
        let q = q.map_err(|reason| {
            (self.refuse)(if reason == Refusal::Arithmetic {
                FundingError::Arithmetic
            } else {
                FundingError::ResourceContext
            })
        })?;
        self.original.reserve(q).map_err(&self.refuse)
    }
    pub(super) fn same_task(
        &self,
        compilation: &CheckedEqualityCompilation,
        task: &CheckedWorkOwner,
    ) -> bool {
        self.matched(compilation.prefix_owner())
            .is_some_and(|owner| owner.stage == Stage::Prefix && Arc::ptr_eq(&owner._parent, task))
            && compilation
                .work_owner()
                .and_then(|owner| self.matched(owner))
                .is_some_and(|owner| owner.stage == Stage::Compiled)
    }
    fn matched<'a>(&self, owner: &'a CheckedWorkOwner) -> Option<&'a Payment<H>> {
        let payment = owner.downcast_ref::<Payment<H>>()?;
        Arc::ptr_eq(&payment.hold, &self.hold).then_some(payment)
    }
}
impl<H: Send + Sync + 'static, R: Fn(FundingError) -> iceberg::Error + Send + Sync>
    CheckedEqualityControl for EqualityControl<H, R>
{
    fn before_file(
        &self,
        task_owner: &CheckedWorkOwner,
        delete: &FileScanTaskDeleteFile,
        file: &CheckedParquetFile,
        table: &SchemaRef,
        buffer: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if Layout::array::<RecordBatch>(MAX_EQUALITY_ROWS).ok() != Some(buffer) {
            return Err(self.equality_refusal());
        }
        let payment =
            self.issue(payment_bytes::<H>(true).and_then(|q| sum(&[q, buffer.size()])))?;
        let mut ids = [0; MAX_FIELDS];
        let given = delete.equality_ids().unwrap_or_default();
        let keys = given.len().min(MAX_FIELDS);
        ids[..keys].copy_from_slice(&given[..keys]);
        let owner: CheckedWorkOwner = Arc::new(Payment {
            _input: None,
            file: Some(FileShape {
                schema: file.arrow_schema.clone(),
                descriptor: file.parquet_schema.clone(),
                table: table.clone(),
                ids,
                keys,
            }),
            _schema: Some(file.schema_owner.clone()),
            _parent: task_owner.clone(),
            hold: self.hold.clone(),
            stage: Stage::File,
            facts: Facts::default(),
            error_used: AtomicBool::new(false),
            _payment: payment,
        });
        if !file_profile(delete, file, table) {
            return Err(self.own_equality_error(self.equality_refusal(), owner));
        }
        Ok(owner)
    }
    fn before_parse(
        &self,
        parent: &CheckedWorkOwner,
        delete: &FileScanTaskDeleteFile,
        batches: &[RecordBatch],
        table: &SchemaRef,
    ) -> iceberg::Result<CheckedWorkOwner> {
        let before = self
            .matched(parent)
            .filter(|owner| owner.stage == Stage::File)
            .ok_or_else(|| self.equality_refusal())?;
        let file = before
            .file
            .as_ref()
            .ok_or_else(|| self.equality_refusal())?;
        if !Arc::ptr_eq(table, &file.table) || delete.equality_ids() != Some(&file.ids[..file.keys])
        {
            return Err(self.own_equality_error(self.equality_refusal(), parent.clone()));
        }
        let payment = match self.issue(parse_bytes::<H>(file, batches)) {
            Ok(value) => value,
            Err(cause) => return Err(self.own_equality_error(cause, parent.clone())),
        };
        let input = batches.to_vec();
        Ok(Arc::new(Payment {
            _input: Some(input),
            file: None,
            _schema: None,
            _parent: parent.clone(),
            hold: self.hold.clone(),
            stage: Stage::Parse,
            facts: Facts::default(),
            error_used: AtomicBool::new(false),
            _payment: payment,
        }))
    }
    fn before_compilation(
        &self,
        parent: &CheckedWorkOwner,
        carrier: Layout,
        slots: Layout,
    ) -> iceberg::Result<CheckedWorkOwner> {
        let entry = Layout::new::<(Predicate, CheckedWorkOwner)>();
        let count = slots.size() / entry.size();
        if carrier != Layout::new::<CheckedEqualityCompilation>()
            || !(1..=MAX_EQUALITY_FILES).contains(&count)
            || Layout::array::<(Predicate, CheckedWorkOwner)>(count).ok() != Some(slots)
        {
            return Err(self.equality_refusal());
        }
        let payment = self.issue(compilation_bytes::<H>(carrier, slots))?;
        Ok(Arc::new(Payment {
            _input: None,
            file: None,
            _schema: None,
            _parent: parent.clone(),
            hold: self.hold.clone(),
            stage: Stage::Prefix,
            facts: Facts::default(),
            error_used: AtomicBool::new(false),
            _payment: payment,
        }))
    }
    fn before_compile(
        &self,
        parent: &CheckedWorkOwner,
        compilation: &CheckedEqualityCompilation,
        task: &FileScanTask,
        file: &CheckedParquetFile,
    ) -> iceberg::Result<CheckedWorkOwner> {
        if !self
            .matched(compilation.prefix_owner())
            .is_some_and(|before| {
                before.stage == Stage::Prefix && Arc::ptr_eq(&before._parent, parent)
            })
        {
            return Err(self.equality_refusal());
        }
        let mut facts = Facts::default();
        let mut count = 0usize;
        for predicate in compilation.predicates() {
            facts = facts
                .plus(predicate_facts(predicate).map_err(|_| self.equality_refusal())?)
                .map_err(|_| self.equality_refusal())?;
            facts.scalar_casts = math(m::add(
                facts.scalar_casts,
                scalar_cast_count(predicate, task, file).map_err(|_| self.equality_refusal())?,
            ))
            .map_err(|_| self.equality_refusal())?;
            count += 1;
        }
        facts.logical = facts
            .logical
            .checked_add(count.saturating_sub(1))
            .ok_or_else(|| self.equality_refusal())?;
        facts.nodes = facts
            .nodes
            .checked_add(count.saturating_sub(1))
            .ok_or_else(|| self.equality_refusal())?;
        let payment = self.issue(compiler_bytes::<H>(facts, task, file))?;
        Ok(Arc::new(Payment {
            _input: None,
            file: None,
            _schema: None,
            _parent: parent.clone(),
            hold: self.hold.clone(),
            stage: Stage::Compiled,
            facts,
            error_used: AtomicBool::new(false),
            _payment: payment,
        }))
    }
    fn own_equality_error(&self, cause: iceberg::Error, owner: CheckedWorkOwner) -> iceberg::Error {
        let payment = self.matched(&owner).or_else(|| {
            owner
                .downcast_ref::<CheckedEqualityCompilation>()
                .and_then(|value| self.matched(value.prefix_owner()))
        });
        let Some(payment) = payment else {
            return self.equality_refusal();
        };
        if payment.error_used.swap(true, Ordering::AcqRel) {
            return self.equality_refusal();
        }
        let kind = cause.kind();
        let retryable = cause.retryable();
        iceberg::Error::from_shared_source(
            kind,
            Arc::new(Failure {
                cause,
                _owner: owner,
            }),
        )
        .with_retryable(retryable)
    }
    fn equality_refusal(&self) -> iceberg::Error {
        (self.refuse)(FundingError::ResourceContext)
    }
}

/// Borrow-only test view of an actual native equality first-error receipt.
#[cfg(feature = "test-support")]
pub(super) struct NativeEqualityErrorView<'a> {
    pub(super) original: &'a iceberg::Error,
    pub(super) payment: &'a CheckedWorkOwner,
    pub(super) schema: &'a CheckedWorkOwner,
    pub(super) raw_schema: &'a ArrowSchemaRef,
}
#[cfg(feature = "test-support")]
pub(super) fn native_error_view<'a, H: Send + Sync + 'static>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<NativeEqualityErrorView<'a>> {
    let mut cause = Some(error);
    for _ in 0..32 {
        let current = cause?;
        if let Some(failure) = current.downcast_ref::<Failure>() {
            let payment = failure._owner.downcast_ref::<Payment<H>>()?;
            if payment.stage != Stage::File {
                return None;
            }
            let file = payment.file.as_ref()?;
            return Some(NativeEqualityErrorView {
                original: &failure.cause,
                payment: &failure._owner,
                schema: payment._schema.as_ref()?,
                raw_schema: &file.schema,
            });
        }
        cause = current.source();
    }
    None
}
