//! Additional prior original-W requests for actual missing Identity EQ keys.
//! Values come only from the real Task's typed partition; no schema construction,
//! evaluator, cache lookup, String clone, source, account or I/O occurs here.
use super::*;
use iceberg::spec::{NestedField, PartitionField, Transform};

pub(crate) fn key<'a>(
    task: &'a FileScanTask,
    file: &CheckedParquetFile,
    name: &str,
) -> Option<(&'a NestedField, &'a PartitionField, &'a PrimitiveLiteral)> {
    let field = name_field(task, name)?;
    if !task.deletes().iter().any(|delete| {
        delete.file_type() == DataContentType::EqualityDeletes
            && delete
                .equality_ids()
                .is_some_and(|ids| ids.contains(&field.id))
    }) || file.arrow_schema.fields().iter().any(|physical| {
        super::super::projection_source::canonical_id(
            physical
                .metadata()
                .get(datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY),
            field.id,
        )
    }) {
        return None;
    }
    let (Some(spec), Some(partition)) = (task.partition_spec(), task.partition()) else {
        return None;
    };
    spec.fields()
        .iter()
        .zip(partition.fields())
        .find_map(|(part, value)| {
            if part.source_id != field.id || part.transform != Transform::Identity {
                return None;
            }
            let Some(Literal::Primitive(value)) = value else {
                return None;
            };
            Some((field, part, value))
        })
}
fn needed(task: &FileScanTask, file: &CheckedParquetFile) -> bool {
    task.schema()
        .as_struct()
        .fields()
        .iter()
        .any(|field| key(task, file, &field.name).is_some())
}
/// Both actual Vecs coexist: PartitionSpec::partition_type owns its fields Vec,
/// then SchemaBuilder::with_fields directly extends from those Arc references.
/// All partition fields are real stable flat Identity source types here.
pub(crate) fn schema_bytes(
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    if !needed(task, file) {
        return Ok(0);
    }
    let spec = task.partition_spec().ok_or(Refusal::ScalarProfile)?;
    let partition = task.partition().ok_or(Refusal::ScalarProfile)?;
    let d = crate::official_quote::identity_partition::spec(spec, task.schema())
        .map_err(|_| Refusal::ScalarProfile)?;
    crate::official_quote::identity_partition::partition(partition, spec, task.schema())
        .map_err(|_| Refusal::ScalarProfile)?;
    let n = d.fields;
    let layout = iceberg::arrow::checked_reader_layouts();
    let mut q = sum(&[
        mul(2, vector::<Arc<NestedField>>(n)?)?,
        mul(n, arc::<NestedField>()?)?,
        mul(n, Layout::new::<Type>().size())?,
        d.names, // actual partition NestedField name clones
        arc::<iceberg::spec::Schema>()?,
        mul(n, math(m::arc(layout.accessor()))?)?,
        math(m::hash(n, layout.accessor_entry()))?,
        math(m::hash(n, Layout::new::<(i32, Arc<NestedField>)>()))?,
        math(m::hash(n, Layout::new::<(String, i32)>()))?,
        math(m::hash(mul(2, n)?, Layout::new::<(String, i32)>()))?,
        math(m::hash(n, Layout::new::<(i32, String)>()))?,
        math(m::hash(n, Layout::new::<(String, i32)>()))?,
        vector::<i32>(1)?,
        mul(2, vector::<String>(1)?)?,
    ])?;
    for part in spec.fields() {
        let name = part.name.len();
        q = math(m::add(
            q,
            sum(&[
                mul(2, name)?,                         // name visitor stack clones
                mul(2, Layout::new::<&str>().size())?, // both chain(vec![name])
                mul(8, name.max(8))?,                  // both join String request histories
                name,                                  // short map key replacement
                mul(4, mul(12, name)?.max(8))?,        // original lowercase collection/history
            ])?,
        ))?;
    }
    // Empty identifiers/aliases, flat visitor Vec<()> and empty parent result
    // map make no request. No StructType lazy lookup is called by this route.
    Ok(q)
}
fn string_bytes(value: &PrimitiveLiteral) -> Result<usize, Refusal> {
    match value {
        PrimitiveLiteral::Boolean(_) | PrimitiveLiteral::Int(_) | PrimitiveLiteral::Long(_) => {
            Ok(0)
        }
        PrimitiveLiteral::String(s) => Ok(s.len()),
        _ => Err(Refusal::ScalarProfile),
    }
}
/// Additional NEW tree/leaf requests of the original constant fold. The normal
/// old combine/final bind/program requests remain independently paid by parent.
pub(crate) fn leaf_bytes(
    predicate: &Predicate,
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    if !needed(task, file) {
        return Ok(0);
    }
    let (name, literal) = match predicate {
        Predicate::AlwaysTrue | Predicate::AlwaysFalse => return Ok(0),
        Predicate::And(expr) | Predicate::Or(expr) => {
            let [a, b] = expr.inputs();
            return sum(&[
                mul(2, Layout::new::<Predicate>().size())?,
                leaf_bytes(a, task, file)?,
                leaf_bytes(b, task, file)?,
            ]);
        }
        Predicate::Unary(expr)
            if matches!(
                expr.op(),
                PredicateOperator::IsNull | PredicateOperator::NotNull
            ) =>
        {
            (expr.term().name(), None)
        }
        Predicate::Binary(expr) if expr.op() == PredicateOperator::NotEq => {
            (expr.term().name(), Some(expr.literal().literal()))
        }
        _ => return Err(Refusal::ScalarProfile),
    };
    let literal = literal.map(string_bytes).transpose()?.unwrap_or(0);
    let Some((_, part, value)) = key(task, file, name) else {
        // The fold clones ordinary leaves into the NEW unbound output tree.
        return sum(&[name.len(), literal]);
    };
    sum(&[
        name.len(), // original logical leaf bind Reference clone
        if task.case_sensitive() {
            0
        } else {
            mul(4, mul(12, name.len())?.max(8))?
        },
        mul(2, part.name.len())?, // original Identity project + projected bind references
        mul(3, literal)?,         // first bind, Identity project, projected bind Datum clones
        string_bytes(value)?,     // original StructAccessor::get actual partition Datum clone
    ])
    // Transform::project creates Box<Identity>, a real ZST (zero request).
    // Both visitors are stack values. Bound references clone already-paid Arc
    // fields/accessors, and Datum::to moves same-type values without cloning.
}
pub(super) fn compile_bytes(
    compilation: &CheckedEqualityCompilation,
    task: &FileScanTask,
    file: &CheckedParquetFile,
) -> Result<usize, Refusal> {
    if !needed(task, file) {
        return Ok(0);
    }
    let mut q = schema_bytes(task, file)?;
    let mut files = 0usize;
    for predicate in compilation.predicates() {
        q = math(m::add(q, leaf_bytes(predicate, task, file)?))?;
        files += 1;
    }
    // Loaded files were combined by original .and before the fold; its new
    // output tree can rebuild at most one two-Box logical node per join.
    q = math(m::add(
        q,
        mul(
            mul(2, files.saturating_sub(1))?,
            Layout::new::<Predicate>().size(),
        )?,
    ))?;
    Ok(q)
}
