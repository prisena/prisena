// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

//! Checked physical injection before any stock Parquet materializer/decoder.
use std::alloc::Layout;
use std::any::Any;
use std::fmt::Debug;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use arrow_array::{BooleanArray, RecordBatch};
use arrow_schema::SchemaRef;
use arrow_select::filter::filter_record_batch;
use futures::stream::BoxStream;
use futures::{Stream, TryStreamExt};
use parquet::arrow::PARQUET_FIELD_ID_META_KEY;
use parquet::schema::types::SchemaDescriptor;

use super::{
    ArrowReader, add_fallback_field_ids_to_arrow_schema, apply_name_mapping_to_arrow_schema,
};
use crate::arrow::ScanMetrics;
use crate::arrow::caching_delete_file_loader::CachingDeleteFileLoader;
use crate::arrow::record_batch_transformer::{
    RecordBatchTransformer, RecordBatchTransformerBuilder,
};
use crate::expr::Bind;
use crate::metadata_columns::is_metadata_field;
use crate::scan::{ArrowRecordBatchStream, FileScanTask};
use crate::spec::{DataContentType, DataFileFormat};
use crate::{Error, Result};

/// An explicit checked-route refusal; no unknown case selects a stock fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckedReadRefusal {
    /// The checked subset does not cover this split or virtual-column request.
    TaskProfile,
    /// The checked subset does not cover this physical shape/schema.
    SchemaProfile,
    /// A delete is malformed or outside the checked Parquet subset.
    DeleteProfile,
    /// Physical row ordinals cannot be represented safely.
    RowPosition,
    /// An existing shared delete-state lock is unavailable.
    DeleteState,
}
/// One already-admitted raw physical batch and its original file row ordinal.
/// The injected reader must attach covering owners to every raw Arrow alias;
/// this value does not create or recover a lost P/W/decoder/source reservation.
pub struct CheckedPhysicalBatch {
    /// Unfiltered physical columns in the declared file schema.
    pub batch: RecordBatch,
    /// Ordinal before any predicate or positional/equality delete filtering.
    pub first_physical_row: u64,
}
/// An admitted all-column file stream and schema, without a raw metadata handle.
/// Callers prepay original owners, returned schema/stream and every alias/error.
pub struct CheckedParquetFile {
    /// Schema descriptor from the admitted preparation, not a raw materializer.
    pub parquet_schema: Arc<SchemaDescriptor>,
    /// Exact schema of the returned physical batches.
    pub arrow_schema: SchemaRef,
    /// Checked batch stream whose values already retain original owners.
    pub batches: BoxStream<'static, Result<CheckedPhysicalBatch>>,
    /// Original paid schema/descriptor owner. The closed stream drops every
    /// internal file Schema/Field alias before this owner; it is not emitted.
    pub schema_owner: Arc<dyn Any + Send + Sync>,
}
impl CheckedParquetFile {
    /// Actual Box request for this concrete iterator stream, plus the closed
    /// schema stream's Box. Callers acquire the original P before either one.
    /// Decoder, parser, predicate, transformation and alias storage are extra.
    pub fn iterator_control_bytes<I>() -> usize {
        size_of::<futures::stream::Iter<I>>() + size_of::<SchemaOwnedStream>()
    }
    /// Consume already-paid immutable schema/owner and a synchronous checked
    /// iterator; no new executor/runtime or physical plan is created.
    pub fn from_iterator<I>(
        parquet_schema: Arc<SchemaDescriptor>,
        arrow_schema: SchemaRef,
        schema_owner: Arc<dyn Any + Send + Sync>,
        batches: I,
    ) -> Self
    where
        I: Iterator<Item = Result<CheckedPhysicalBatch>> + Send + 'static,
    {
        Self {
            parquet_schema,
            arrow_schema,
            schema_owner,
            batches: Box::pin(futures::stream::iter(batches)),
        }
    }
}

/// Actual source-owned layouts for allocations that precede the first task.
/// Values are reflection only, never source/caller/native row authority.
#[derive(Clone, Copy, Debug)]
pub struct CheckedReaderLayouts {
    filter_state: Layout,
    counter: Layout,
    column_source: Layout,
    identity_constant_entry: Layout,
    accessor: Layout,
    accessor_entry: Layout,
    transformer: Layout,
}
impl CheckedReaderLayouts {
    /// One real Arc payload, including its actual private optional index field.
    pub fn filter_state(self) -> Layout {
        self.filter_state
    }
    /// Real ScanMetrics counter payload. Build/new and read create two counters.
    pub fn counter(self) -> Layout {
        self.counter
    }
    /// Actual official transformer operation element; no private enum mirror.
    pub fn column_source(self) -> Layout {
        self.column_source
    }
    /// Actual HashMap entry used by the existing Identity constant builder.
    /// Deep Datum/literal payload and each map growth are separate obligations.
    pub fn identity_constant_entry(self) -> Layout {
        self.identity_constant_entry
    }
    /// Actual flat schema builder accessor Arc payload. Deep storage is extra.
    pub fn accessor(self) -> Layout {
        self.accessor
    }
    /// Actual schema id-to-accessor HashMap element from the official type.
    pub fn accessor_entry(self) -> Layout {
        self.accessor_entry
    }
    /// Actual official transformer that the row filter's predicate closure
    /// captures beside its boxed predicate. Its lazy state is a separate cost.
    pub fn transformer(self) -> Layout {
        self.transformer
    }
}
/// Pure typed reflection; no constructor, cache lookup or allocation occurs.
pub fn checked_reader_layouts() -> CheckedReaderLayouts {
    CheckedReaderLayouts {
        filter_state: crate::arrow::delete_filter::DeleteFilter::checked_state_layout(),
        counter: Layout::new::<std::sync::atomic::AtomicU64>(),
        column_source: Layout::new::<crate::arrow::record_batch_transformer::ColumnSource>(),
        identity_constant_entry: Layout::new::<(
            i32,
            crate::arrow::record_batch_transformer::ColumnConstant,
        )>(),
        accessor: Layout::new::<crate::expr::accessor::StructAccessor>(),
        accessor_entry: Layout::new::<(i32, Arc<crate::expr::accessor::StructAccessor>)>(),
        transformer: Layout::new::<RecordBatchTransformer>(),
    }
}
/// Exact intermediate positive family. This is allocation-free qualification,
/// not source/row authority: the native caller must still bind its actual paid
/// expected schema to this task's original TableMetadata and held physical file.
/// For these full identical fields the existing official compare_schemas returns
/// Equivalent, hence BatchTransform::PassThrough. No schema/map rebuild is
/// needed to rediscover that result. Nonidentity paths keep the original route.
pub fn checked_identity_profile(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    expected: &SchemaRef,
) -> bool {
    use crate::spec::{PrimitiveType, Type};
    use arrow_schema::DataType;
    let fields = task.schema().as_struct().fields();
    let row_only = task.project_field_ids().is_empty() && expected.fields().is_empty();
    let physical = if row_only {
        &file.arrow_schema
    } else {
        expected
    };
    if fields.is_empty()
        || fields.len() > 16
        || task.predicate().is_some()
        || !task.deletes().is_empty()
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
        || (!row_only && task.project_field_ids().len() != fields.len())
        || file.arrow_schema != *physical
        || physical.fields().len() != fields.len()
        || file.parquet_schema.num_columns() != fields.len()
    {
        return false;
    }
    for (i, field) in fields.iter().enumerate() {
        let arrow = &physical.fields()[i];
        if (!row_only && task.project_field_ids()[i] != field.id)
            || arrow.name() != &field.name
            || arrow.is_nullable() == field.required
            || arrow
                .metadata()
                .get(PARQUET_FIELD_ID_META_KEY)
                .and_then(|id| id.parse::<i32>().ok())
                != Some(field.id)
        {
            return false;
        }
        if !matches!(
            (field.field_type.as_ref(), arrow.data_type()),
            (Type::Primitive(PrimitiveType::Boolean), DataType::Boolean)
                | (Type::Primitive(PrimitiveType::Int), DataType::Int32)
                | (Type::Primitive(PrimitiveType::Long), DataType::Int64)
                | (Type::Primitive(PrimitiveType::Double), DataType::Float64)
                | (Type::Primitive(PrimitiveType::String), DataType::Utf8)
        ) {
            return false;
        }
        let column = file.parquet_schema.column(i);
        let basic = column.self_type().get_basic_info();
        if column.path().parts().len() != 1
            || column.path().parts()[0] != field.name
            || !basic.has_id()
            || basic.id() != field.id
        {
            return false;
        }
    }
    true
}

/// Before-constructor controls on one actual checked callback's ORIGINAL W.
/// These callbacks create no budget/source authority. A production adapter must
/// reject until every actual constructor/kernel/error/alias scope is qualified.
/// Returned owners never point at their reader; they keep concrete original
/// execution, bootstrap P, helper schema and actual issued WorkingLeases.
pub trait CheckedProcessingControl: Send + Sync {
    /// Current native intermediate slice may select only the exact identity
    /// profile. Other source-only callers retain the general official route.
    fn identity_only(&self) -> bool {
        false
    }
    /// Separate opt-in to the ORIGINAL official projection/transform path
    /// when the exact identity witness does not hold. The before_task callback
    /// must reject until it has validated and paid every actual source stage;
    /// this flag itself supplies no native P/W/source or semantic authority.
    fn flat_projection_only(&self) -> bool {
        false
    }
    /// Before builder/build/read create their state and two counter Arcs.
    /// Returned owner contains their ORIGINAL W and no Reader/metrics back-edge.
    fn before_reader(&self, layouts: CheckedReaderLayouts) -> Result<CheckedWorkOwner>;
    /// Actual stack stream type and concrete wrapper Layout, BEFORE either Box.
    /// Returned owner retains the prior owner plus these original-W payments.
    fn before_stream(
        &self,
        owner: &CheckedWorkOwner,
        inner: Layout,
        wrapper: Layout,
    ) -> Result<CheckedWorkOwner>;
    /// Called after the paid physical file open, before official projection,
    /// delete/predicate or transformer construction. No input clone precedes it.
    fn before_task(
        &self,
        task: &FileScanTask,
        file: &CheckedParquetFile,
    ) -> Result<CheckedWorkOwner>;
    /// Publish the real original compilation into a NEW task receipt before
    /// any data batch. Output/error owners retain it; no active Task is cloned.
    fn retain_equality(
        &self,
        task_owner: &CheckedWorkOwner,
        compilation: Arc<CheckedEqualityCompilation>,
    ) -> Result<CheckedWorkOwner>;
    /// Before any per-data-batch official kernel/transform. The actual native
    /// scope prepays a retained clone of input's columns Vec before cloning it.
    /// Owner includes this task owner, input/helper aliases and actual batch W.
    fn before_batch(
        &self,
        task_owner: &CheckedWorkOwner,
        input: &RecordBatch,
        first_physical_row: u64,
    ) -> Result<CheckedWorkOwner>;
    /// After ALL transforms and expected-schema rebind. Prepay forwarding
    /// controls, then attach this owner to every buffer/NULL/empty alias.
    fn after_batch(
        &self,
        output: RecordBatch,
        batch_owner: CheckedWorkOwner,
    ) -> Result<RecordBatch>;
    /// One original typed failure, moved into the shell PREPAID by the task or
    /// batch callback. Never format, box anew or substitute an unrelated cause.
    fn own_error(&self, cause: Error, owner: CheckedWorkOwner) -> Error;
}

/// One actual execution's checked data/delete reader, with no FileIO fallback.
///
/// Implementations bind the original held member/role/extent, same P and actual
/// callback W, prior decoder/official-processing/error payments, current Job,
/// source activity and all output aliases. Unknown profiles must return their
/// original typed refusal. Purpose, this trait and a stock Arrow batch grant
/// no native physical authority. Both data and delete openings are routed here
/// before stock metadata/materializer construction when explicitly selected.
pub trait CheckedParquetReader: Debug + Send + Sync {
    /// Open one exact data or delete declaration with its real scan metrics.
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: DataContentType,
        key_metadata: Option<&[u8]>,
        metrics: &ScanMetrics,
    ) -> Result<CheckedParquetFile>;
    /// Before the checked delete loader boxes its actual map combinator. The
    /// default preserves trusted source callers. A native implementation must
    /// reserve the actual Box plus its owning shell on original P FIRST, and
    /// return an owner retaining this exact private file schema to last use.
    /// The enclosing SchemaOwnedStream drops the inner Box before this owner.
    fn before_delete_stream(
        &self,
        _inner: Layout,
        schema_owner: CheckedWorkOwner,
    ) -> Result<CheckedWorkOwner> {
        Ok(schema_owner)
    }
    /// Optional original-account processing callbacks. None retains the source
    /// fixture API only; it cannot qualify native row/working authority.
    fn processing_control(&self) -> Option<Arc<dyn CheckedProcessingControl>> {
        None
    }
    /// Optional original-account checked position representation. None keeps
    /// the existing source-only Roaring route, and is no native W admission.
    fn position_control(&self) -> Option<Arc<dyn CheckedPositionControl>> {
        None
    }
    /// Optional paid equality route. None retains trusted source-only stock
    /// behavior; it does not authorize native equality parsing or working.
    fn equality_control(&self) -> Option<Arc<dyn CheckedEqualityControl>> {
        None
    }
    /// Same-root projected output schema, with its original P owner retained
    /// through all relevant aliases. File/transform schema is never published.
    fn expected_schema(&self) -> &SchemaRef;
    /// Preserve an original already-paid typed refusal without late formatting.
    fn refusal(&self, reason: CheckedReadRefusal) -> Error;
}

/// One task's ORIGINAL official equality programs and preceding P/W owners.
/// Mutable only while its private constructor has the sole Arc. No cache or
/// control/reader/Task back-reference exists. Values drop before their fees.
pub struct CheckedEqualityCompilation {
    bound: Option<crate::expr::BoundPredicate>,
    loaded: Vec<(crate::expr::Predicate, CheckedWorkOwner)>,
    work: Option<CheckedWorkOwner>,
    prefix: CheckedWorkOwner,
}
impl Debug for CheckedEqualityCompilation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckedEqualityCompilation")
            .finish_non_exhaustive()
    }
}
impl CheckedEqualityCompilation {
    /// Borrow actual parsed official expressions, without a clone or key map.
    pub fn predicates(&self) -> impl Iterator<Item = &crate::expr::Predicate> {
        self.loaded.iter().map(|(predicate, _)| predicate)
    }
    /// Original before-constructor owner for this actual carrier/error shell.
    pub fn prefix_owner(&self) -> &CheckedWorkOwner {
        &self.prefix
    }
    /// Original source-derived compiler payment, installed before compiling.
    pub fn work_owner(&self) -> Option<&CheckedWorkOwner> {
        self.work.as_ref()
    }
    pub(crate) fn predicate(&self) -> Option<&crate::expr::BoundPredicate> {
        self.bound.as_ref()
    }
    /// Whether this value currently contains no bound filter. A caller must
    /// separately verify the installed compiler owner before interpreting this
    /// state. This borrowed observation grants no source/payment authority.
    pub fn predicate_is_empty(&self) -> bool {
        self.bound.is_none()
    }
    pub(crate) fn prepare(
        control: &dyn CheckedEqualityControl,
        task_owner: &CheckedWorkOwner,
        count: usize,
    ) -> Result<Arc<Self>> {
        let slots = Layout::array::<(crate::expr::Predicate, CheckedWorkOwner)>(count)
            .map_err(|_| control.equality_refusal())?;
        let prefix = control.before_compilation(task_owner, Layout::new::<Self>(), slots)?;
        Ok(Arc::new(Self {
            bound: None,
            loaded: Vec::with_capacity(count),
            work: None,
            prefix,
        }))
    }
    pub(crate) fn push(
        this: &mut Arc<Self>,
        predicate: crate::expr::Predicate,
        owner: CheckedWorkOwner,
    ) {
        let unique =
            Arc::get_mut(this).expect("unpublished equality constructor owns its sole Arc");
        assert!(
            unique.loaded.len() < unique.loaded.capacity(),
            "prepaid exact equality slots"
        );
        unique.loaded.push((predicate, owner));
    }
    pub(crate) fn compile(
        this: &mut Arc<Self>,
        control: &dyn CheckedEqualityControl,
        task_owner: &CheckedWorkOwner,
        task: &FileScanTask,
        file: &CheckedParquetFile,
    ) -> Result<()> {
        let work = control.before_compile(task_owner, this, task, file)?;
        Arc::get_mut(this)
            .expect("unpublished equality compilation")
            .work = Some(work);
        let mut combined = crate::expr::Predicate::AlwaysTrue;
        for predicate in this.predicates() {
            combined = combined.and(predicate.clone());
        }
        // A real absent Identity key is constant for this actual Task, but it
        // is not NULL merely because its physical column is absent. Fold only
        // those leaves through the original project/bind/evaluator chain.
        // Physical columns (including their NULLs) never enter this branch.
        let combined = equality_identity_constants(task, file, control, combined)?;
        // Native before_compile has already paid this exact temporary view's
        // fields/indexes/accessors. Keep the logical names/IDs but bind legal
        // Long keys against actual physical Int32 domains. The original binder
        // then applies Datum::to and AboveMax/BelowMin constant folding; no
        // safe-cast-to-NULL comparison or new expression semantics is used.
        let bound = if combined == crate::expr::Predicate::AlwaysTrue {
            None
        } else {
            let schema = equality_binding_schema(task, file, control)?;
            Some(combined.bind(schema, task.case_sensitive())?)
        };
        Arc::get_mut(this)
            .expect("unpublished equality compilation")
            .bound = bound;
        Ok(())
    }
}
// This private checked-consumer view is created only after before_compile
// returns and its original working owner is installed on the compilation.
// Unchanged fields are original Arcs. Changed fields retain their logical ID,
// name, requiredness and doc; only the actual physical Int32 domain changes.
// It is not a selected-schema replacement and never leaves the compiler.
fn equality_binding_schema(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    control: &dyn CheckedEqualityControl,
) -> Result<crate::spec::SchemaRef> {
    use crate::spec::{NestedField, PrimitiveType, Schema, Type};
    use arrow_schema::DataType;
    let affected = |field: &NestedField| {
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
                && physical
                    .metadata()
                    .get(PARQUET_FIELD_ID_META_KEY)
                    .is_some_and(|id| id.parse::<i32>() == Ok(field.id))
        })
    };
    if !task
        .schema()
        .as_struct()
        .fields()
        .iter()
        .any(|f| affected(f))
    {
        return Ok(task.schema_ref());
    }
    // No deep default clone/conversion is silently introduced by this finite
    // domain view. Native quote checks the same precondition before payment.
    if task.schema().as_struct().fields().iter().any(|field| {
        affected(field) && (field.initial_default.is_some() || field.write_default.is_some())
    }) {
        return Err(control.equality_refusal());
    }
    let fields = task.schema().as_struct().fields().iter().map(|field| {
        if affected(field) {
            Arc::new(NestedField {
                id: field.id,
                name: field.name.clone(),
                required: field.required,
                field_type: Box::new(Type::Primitive(PrimitiveType::Int)),
                doc: field.doc.clone(),
                initial_default: None,
                write_default: None,
            })
        } else {
            field.clone()
        }
    });
    Ok(Arc::new(
        Schema::builder()
            .with_schema_id(task.schema().schema_id())
            .with_identifier_field_ids(task.schema().identifier_field_ids())
            .with_fields(fields)
            .build()?,
    ))
}
// Borrow only the actual selected key/source spec/typed partition. No path,
// placeholder DataFile, new grant, metadata clone or physical value is inferred.
fn equality_identity_part<'a>(
    task: &'a FileScanTask,
    file: &CheckedParquetFile,
    name: &str,
) -> Option<&'a crate::spec::PartitionField> {
    let field = task.schema().as_struct().fields().iter().find(|field| {
        if task.case_sensitive() {
            field.name == name
        } else {
            field
                .name
                .chars()
                .flat_map(char::to_lowercase)
                .eq(name.chars().flat_map(char::to_lowercase))
        }
    })?;
    if !task.deletes().iter().any(|delete| {
        delete.file_type() == DataContentType::EqualityDeletes
            && delete
                .equality_ids()
                .is_some_and(|ids| ids.contains(&field.id))
    }) || file.arrow_schema.fields().iter().any(|physical| {
        physical
            .metadata()
            .get(PARQUET_FIELD_ID_META_KEY)
            .is_some_and(|id| id.parse::<i32>() == Ok(field.id))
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
            (part.source_id == field.id
                && part.transform == crate::spec::Transform::Identity
                && matches!(value, Some(crate::spec::Literal::Primitive(_))))
            .then_some(part)
        })
}
fn fold_equality_identity_leaf(
    predicate: &crate::expr::Predicate,
    task: &FileScanTask,
    file: &CheckedParquetFile,
    schema: &crate::spec::SchemaRef,
    control: &dyn CheckedEqualityControl,
) -> Result<crate::expr::Predicate> {
    use crate::expr::{BoundPredicate, Predicate};
    let name = match predicate {
        Predicate::And(expr) => {
            let [left, right] = expr.inputs();
            return Ok(
                fold_equality_identity_leaf(left, task, file, schema, control)?.and(
                    fold_equality_identity_leaf(right, task, file, schema, control)?,
                ),
            );
        }
        Predicate::Or(expr) => {
            let [left, right] = expr.inputs();
            return Ok(
                fold_equality_identity_leaf(left, task, file, schema, control)?.or(
                    fold_equality_identity_leaf(right, task, file, schema, control)?,
                ),
            );
        }
        Predicate::AlwaysTrue | Predicate::AlwaysFalse => return Ok(predicate.clone()),
        Predicate::Unary(expr) => expr.term().name(),
        Predicate::Binary(expr) => expr.term().name(),
        _ => return Err(control.equality_refusal()),
    };
    let Some(part) = equality_identity_part(task, file, name) else {
        return Ok(predicate.clone());
    };
    let bound = predicate.bind(task.schema_ref(), task.case_sensitive())?;
    match bound {
        BoundPredicate::AlwaysTrue => return Ok(Predicate::AlwaysTrue),
        BoundPredicate::AlwaysFalse => return Ok(Predicate::AlwaysFalse),
        _ => (),
    }
    let projected = part
        .transform
        .project(&part.name, &bound)?
        .ok_or_else(|| control.equality_refusal())?;
    let bound = projected.bind(schema.clone(), true)?;
    let partition = task.partition().ok_or_else(|| control.equality_refusal())?;
    let value = crate::expr::visitors::expression_evaluator::ExpressionEvaluator::new(bound)
        .eval_partition(partition)?;
    Ok(if value {
        Predicate::AlwaysTrue
    } else {
        Predicate::AlwaysFalse
    })
}
fn equality_identity_constants(
    task: &FileScanTask,
    file: &CheckedParquetFile,
    control: &dyn CheckedEqualityControl,
    predicate: crate::expr::Predicate,
) -> Result<crate::expr::Predicate> {
    let required = task
        .schema()
        .as_struct()
        .fields()
        .iter()
        .any(|field| equality_identity_part(task, file, &field.name).is_some());
    if !required {
        return Ok(predicate);
    }
    let spec = task
        .partition_spec()
        .ok_or_else(|| control.equality_refusal())?;
    let fields = spec.partition_type(task.schema())?;
    let schema = Arc::new(
        crate::spec::Schema::builder()
            .with_fields(fields.fields().iter().cloned())
            .build()?,
    );
    fold_equality_identity_leaf(&predicate, task, file, &schema, control)
}
/// Same-account prior payments for the actual official equality loader/parser/
/// binder/Arrow program. No source, profile or native authority is supplied.
pub trait CheckedEqualityControl: Send + Sync {
    /// Before buffering <=16 real decoded rows. File's actual private Schema P
    /// must be retained by the returned owner, including on a typed refusal.
    fn before_file(
        &self,
        task_owner: &CheckedWorkOwner,
        delete: &crate::scan::FileScanTaskDeleteFile,
        file: &CheckedParquetFile,
        table: &crate::spec::SchemaRef,
        buffer: Layout,
    ) -> Result<CheckedWorkOwner>;
    /// Before any official evolution/literal/parser constructor. Original raw
    /// arrays supply rows and String bytes; manifest Stats are not an oracle.
    fn before_parse(
        &self,
        owner: &CheckedWorkOwner,
        delete: &crate::scan::FileScanTaskDeleteFile,
        batches: &[RecordBatch],
        table: &crate::spec::SchemaRef,
    ) -> Result<CheckedWorkOwner>;
    /// Actual carrier Arc and exact fixed Vec backing, before either request.
    fn before_compilation(
        &self,
        task_owner: &CheckedWorkOwner,
        carrier: Layout,
        slots: Layout,
    ) -> Result<CheckedWorkOwner>;
    /// Actual task-local parsed predicates; called outside every state lock,
    /// before clone/combine/bind/rewrite/row-filter constructor requests.
    fn before_compile(
        &self,
        task_owner: &CheckedWorkOwner,
        compilation: &CheckedEqualityCompilation,
        task: &FileScanTask,
        file: &CheckedParquetFile,
    ) -> Result<CheckedWorkOwner>;
    /// Original cause goes into its prepaid first-error shell. Retain all
    /// original raw schema/working owners to the last actual error alias.
    fn own_equality_error(&self, cause: Error, owner: CheckedWorkOwner) -> Error;
    /// Already-paid typed refusal, never a stock fallback or fake empty result.
    fn equality_refusal(&self) -> Error;
}
fn required_field_ids(
    task: &FileScanTask,
    reader: &dyn CheckedParquetReader,
) -> Result<([i32; 16], usize)> {
    let mut required = [0; 16];
    let mut len = 0;
    for id in task.project_field_ids().iter().chain(
        task.deletes()
            .iter()
            .filter(|delete| delete.file_type() == DataContentType::EqualityDeletes)
            .flat_map(|delete| delete.equality_ids().into_iter().flatten()),
    ) {
        if !required[..len].contains(id) {
            let target = required
                .get_mut(len)
                .ok_or_else(|| reader.refusal(CheckedReadRefusal::TaskProfile))?;
            *target = *id;
            len += 1;
        }
    }
    Ok((required, len))
}

pub(super) async fn process(
    task: FileScanTask,
    reader: Arc<dyn CheckedParquetReader>,
    deletes: CachingDeleteFileLoader,
    metrics: ScanMetrics,
    selected_processing: Option<Arc<dyn CheckedProcessingControl>>,
) -> Result<ArrowRecordBatchStream> {
    if task.data_file_format() != DataFileFormat::Parquet
        || task.key_metadata().is_some()
        || (task.start() != 0 || (task.length() != 0 && task.length() != task.file_size_in_bytes()))
        || task
            .project_field_ids()
            .iter()
            .any(|id| is_metadata_field(*id))
    {
        return Err(reader.refusal(CheckedReadRefusal::TaskProfile));
    }
    for delete in task.deletes() {
        if !matches!(
            delete.file_type(),
            DataContentType::PositionDeletes | DataContentType::EqualityDeletes
        ) || delete.file_format() != DataFileFormat::Parquet
            || delete.key_metadata().is_some()
            || (delete.file_type() == DataContentType::EqualityDeletes
                && delete.equality_ids().is_none_or(|ids| ids.is_empty()))
        {
            return Err(reader.refusal(CheckedReadRefusal::DeleteProfile));
        }
    }
    // Freeze this source-selected original-account control once per task.
    let position_control = reader.position_control();
    let processing_control = selected_processing.or_else(|| reader.processing_control());
    let equality_control = reader.equality_control();
    if (position_control.is_some() || equality_control.is_some()) && processing_control.is_none() {
        return Err(reader.refusal(CheckedReadRefusal::TaskProfile));
    }
    let mut file = reader.open(
        task.data_file_path(),
        task.file_size_in_bytes(),
        DataContentType::Data,
        task.key_metadata(),
        &metrics,
    )?;
    let requested_identity = processing_control
        .as_ref()
        .is_some_and(|control| control.identity_only());
    let identity =
        requested_identity && checked_identity_profile(&task, &file, reader.expected_schema());
    // This is only a semantic witness. Native after_batch additionally requires
    // its sealed current-Query RegisteredExpected proof before a zero-column
    // value may leave without an impossible buffer-attached working owner.
    let row_only = identity
        && task.project_field_ids().is_empty()
        && reader.expected_schema().fields().is_empty();
    if requested_identity
        && !identity
        && !processing_control
            .as_ref()
            .is_some_and(|control| control.flat_projection_only())
    {
        return Err(reader.refusal(CheckedReadRefusal::TaskProfile));
    }
    let mut task_owner = match &processing_control {
        Some(control) => Some(control.before_task(&task, &file)?),
        None => None,
    };
    let result = async {
        // This first checked profile applies the existing flat Arrow predicate
        // visitor. Nested predicate/projection mapping needs its own qualification.
        if file
            .arrow_schema
            .fields()
            .iter()
            .any(|field| field.data_type().is_nested())
            || file.arrow_schema.fields().len() != file.parquet_schema.num_columns()
        {
            return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
        }
        let (schema, mut predicates, positions, checked_positions, mut transform) = if identity {
            (file.arrow_schema.clone(), Vec::new(), None, None, None)
        } else {
            let missing_ids = file
                .arrow_schema
                .fields()
                .iter()
                .next()
                .is_some_and(|field| !field.metadata().contains_key(PARQUET_FIELD_ID_META_KEY));
            let position_fallback = missing_ids && task.name_mapping().is_none();
            let schema = if missing_ids {
                match task.name_mapping() {
                    Some(mapping) => {
                        apply_name_mapping_to_arrow_schema(file.arrow_schema.clone(), mapping)?
                    }
                    None => add_fallback_field_ids_to_arrow_schema(&file.arrow_schema),
                }
            } else {
                file.arrow_schema.clone()
            };
            // Reuse official field-ID/projection/type-promotion validation. The checked
            // decoder has already selected all physical columns; no second decoder runs.
            let (required, required_len) = if equality_control.is_some() {
                required_field_ids(&task, reader.as_ref())?
            } else {
                ([0; 16], 0)
            };
            ArrowReader::get_arrow_projection_mask(
                if equality_control.is_some() {
                    &required[..required_len]
                } else {
                    task.project_field_ids()
                },
                task.schema(),
                &file.parquet_schema,
                &schema,
                position_fallback,
            )?;
            let (delete_filter, equality_compilation) = deletes
                .load_deletes_inline_paid(
                    &task,
                    &mut file,
                    position_control.as_deref(),
                    equality_control.as_deref(),
                    task_owner.as_ref(),
                )
                .await?;
            if let Some(compilation) = equality_compilation.as_ref() {
                let control = processing_control
                    .as_ref()
                    .ok_or_else(|| reader.refusal(CheckedReadRefusal::TaskProfile))?;
                let previous = task_owner
                    .as_ref()
                    .ok_or_else(|| reader.refusal(CheckedReadRefusal::TaskProfile))?;
                task_owner = Some(control.retain_equality(previous, compilation.clone())?);
            }
            // Native EQ is the fixed NoPredicate family. Preserve stock
            // mixed-predicate behavior only when no native EQ control is selected.
            if equality_compilation.is_some() && task.predicate().is_some() {
                return Err(reader.refusal(CheckedReadRefusal::TaskProfile));
            }
            let equality = if equality_compilation.is_none() {
                delete_filter.build_equality_delete_predicate(&task).await?
            } else {
                None
            };
            let predicate = match (task.predicate(), equality) {
                (None, None) => None,
                (Some(value), None) => Some(value.clone()),
                (None, Some(value)) => Some(value),
                (Some(value), Some(delete)) => Some(value.clone().and(delete)),
            };
            let borrowed = equality_compilation
                .as_ref()
                .and_then(|value| value.predicate())
                .or(predicate.as_ref());
            let predicates = if let Some(predicate) = borrowed {
                let (ids, map) = ArrowReader::build_field_id_set_and_map(
                    &file.parquet_schema,
                    &schema,
                    predicate,
                    position_fallback,
                )?;
                // The stock reader's residual for fields missing from this file. A
                // predicate on present fields only is borrowed unchanged, uncloned.
                let residual;
                let predicate = if ids.iter().all(|id| map.contains_key(id)) {
                    predicate
                } else {
                    residual = super::predicate_visitor::residual_for_missing_fields(
                        predicate.clone(),
                        &ids,
                        &map,
                        task.schema(),
                        task.partition_spec().map(Arc::as_ref),
                        task.partition(),
                    )?;
                    &residual
                };
                ArrowReader::get_row_filter(
                    predicate,
                    &file.parquet_schema,
                    &ids,
                    &map,
                    task.schema(),
                )?
                .into_predicates()
            } else {
                Vec::new()
            };
            let checked_positions = if let Some(control) = &position_control {
                delete_filter
                    .checked_position_index(control.as_ref())?
                    .and_then(|index| index.get(task.data_file_path()))
            } else {
                None
            };
            let positions = if position_control.is_some() {
                None
            } else {
                delete_filter.get_delete_vector(&task)
            };
            let mut transform =
                RecordBatchTransformerBuilder::new(task.schema_ref(), task.project_field_ids());
            if let (Some(spec), Some(partition)) = (task.partition_spec(), task.partition()) {
                transform = transform.with_partition(spec.clone(), partition.clone())?;
            }
            let transform = transform.build();
            (
                schema,
                predicates,
                positions,
                checked_positions,
                Some(transform),
            )
        };
        let source_schema = file.arrow_schema;
        let schema_owner = file.schema_owner.clone();
        let batch_control = processing_control.clone();
        let batch_task_owner = task_owner.clone();
        let stream = file.batches.and_then(move |physical| {
            let batch_owner = match (&batch_control, &batch_task_owner) {
                (Some(control), Some(owner)) => {
                    match control.before_batch(owner, &physical.batch, physical.first_physical_row)
                    {
                        Ok(owner) => Some(owner),
                        Err(cause) => {
                            return futures::future::ready(Err(
                                control.own_error(cause, owner.clone())
                            ));
                        }
                    }
                }
                _ => None,
            };
            let result = (|| {
                if physical.batch.schema() != source_schema {
                    return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
                }
                let mut batch = physical.batch.with_schema(schema.clone())?;
                if let Some(positions) = &positions {
                    let end = physical
                        .first_physical_row
                        .checked_add(batch.num_rows() as u64)
                        .ok_or_else(|| reader.refusal(CheckedReadRefusal::RowPosition))?;
                    let positions = positions
                        .lock()
                        .map_err(|_| reader.refusal(CheckedReadRefusal::DeleteState))?;
                    let selected = BooleanArray::from_iter(
                        (physical.first_physical_row..end)
                            .map(|position| !positions.contains(position)),
                    );
                    batch = filter_record_batch(&batch, &selected)?;
                }
                if let (Some(positions), Some(control)) = (&checked_positions, &position_control) {
                    // Callback uses the official Arrow filter, reserving original W
                    // before mask/kernel and forwarding EVERY resulting buffer.
                    batch = control.filter_positions(
                        batch,
                        physical.first_physical_row,
                        positions.clone(),
                        schema_owner.clone(),
                    )?;
                }
                // Positions are applied before row filtering: a filtered row rank
                // must never be mistaken for its original physical file ordinal.
                for predicate in &mut predicates {
                    let columns = (0..schema.fields().len())
                        .filter(|index| predicate.projection().leaf_included(*index))
                        .collect::<Vec<_>>();
                    let selected = predicate.evaluate(batch.project(&columns)?)?;
                    batch = filter_record_batch(&batch, &selected)?;
                }
                let batch = match &mut transform {
                    Some(transform) => transform.process_record_batch(batch)?,
                    None => batch, // Same proved official BatchTransform::PassThrough.
                };
                let expected = reader.expected_schema();
                if row_only {
                    // Full physical input was ACTUALLY decoded. Do not synthesize
                    // rows from footer/manifest counts or use an empty decoder.
                    let options = arrow_array::RecordBatchOptions::new()
                        .with_row_count(Some(batch.num_rows()));
                    RecordBatch::try_new_with_options(expected.clone(), Vec::new(), &options)
                        .map_err(Into::into)
                } else {
                    if !expected.contains(batch.schema_ref()) {
                        return Err(reader.refusal(CheckedReadRefusal::SchemaProfile));
                    }
                    // Only the same-root paid expected schema leaves here.
                    batch.with_schema(expected.clone()).map_err(Into::into)
                }
            })();
            let result = match (&batch_control, batch_owner, result) {
                (Some(control), Some(owner), Ok(batch)) => control.after_batch(batch, owner),
                (Some(control), Some(owner), Err(cause)) => Err(control.own_error(cause, owner)),
                (_, _, result) => result,
            };
            futures::future::ready(result)
        });
        // Complete combinator/decoder/official private aliases drop BEFORE this
        // original task owner. Output/error owners separately retain their leases.
        let stream_owner = match (&processing_control, &task_owner) {
            (Some(control), Some(owner)) => control.before_stream(
                owner,
                Layout::for_value(&stream),
                Layout::new::<SchemaOwnedStream>(),
            )?,
            _ => file.schema_owner,
        };
        Ok(retain_schema(Box::pin(stream), stream_owner))
    }
    .await;
    match (result, &processing_control, task_owner) {
        (Err(cause), Some(control), Some(owner)) => Err(control.own_error(cause, owner)),
        (result, _, _) => result,
    }
}

// Drop order is intentional: the whole combinator/decoder closure (including
// every private file/transform SchemaRef and descriptor) dies before its permit.
pub(super) struct SchemaOwnedStream {
    inner: ArrowRecordBatchStream,
    _owner: Arc<dyn Any + Send + Sync>,
    stopped: bool,
}
impl Stream for SchemaOwnedStream {
    type Item = Result<RecordBatch>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.stopped {
            return Poll::Ready(None);
        }
        let next = this.inner.as_mut().poll_next(cx);
        if matches!(&next, Poll::Ready(None | Some(Err(_)))) {
            this.stopped = true;
        }
        next
    }
}
pub(crate) fn retain_schema(
    inner: ArrowRecordBatchStream,
    owner: Arc<dyn Any + Send + Sync>,
) -> ArrowRecordBatchStream {
    Box::pin(SchemaOwnedStream {
        inner,
        _owner: owner,
        stopped: false,
    })
}

mod positions {
    use std::alloc::Layout;
    use std::any::Any;
    use std::sync::Arc;

    use crate::Result;

    /// Original caller receipt: it must retain the same executing W/P and source.
    pub type CheckedWorkOwner = Arc<dyn Any + Send + Sync>;

    /// Typed checked-only sorted positions, no private roaring allocation.
    /// Values can include i64::MAX (and the public u64 API imposes no truncation).
    pub struct CheckedPositions {
        values: Vec<u64>,
        _owner: CheckedWorkOwner,
    }
    impl CheckedPositions {
        /// Membership of the ORIGINAL physical row, never filtered row rank.
        pub fn contains(&self, position: u64) -> bool {
            self.values.binary_search(&position).is_ok()
        }
        /// Number of distinct deleted positions.
        pub fn len(&self) -> usize {
            self.values.len()
        }
        /// Whether no position is deleted.
        pub fn is_empty(&self) -> bool {
            self.values.is_empty()
        }
        /// Borrow immutable actual dimensions; creates no copy/cache/allocation.
        pub fn values(&self) -> &[u64] {
            &self.values
        }
    }

    /// Immutable index snapshots permit a prior quote before each allocation and
    /// allow any old map/value alias to retain its own original receipt. A snapshot
    /// never points at its reader or at the next snapshot (no ownership cycle).
    pub struct CheckedPositionIndex {
        entries: Vec<(String, Arc<CheckedPositions>)>,
        _owner: CheckedWorkOwner,
    }
    impl std::fmt::Debug for CheckedPositionIndex {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("CheckedPositionIndex")
                .field("paths", &self.entries.len())
                .finish_non_exhaustive()
        }
    }

    /// Before-constructor request; the quote is from these borrowed actual values.
    /// No stored/compressed file size is used to guess a decoded dimension.
    #[derive(Clone, Copy)]
    pub enum CheckedPositionRequest<'a> {
        /// First empty index Arc. Caller also pays its receipt Arc before creation.
        Empty,
        /// Immutable snapshot plus sorted/dedup merged vector, before either.
        Merge {
            /// Existing already-paid index.
            before: &'a CheckedPositionIndex,
            /// Exact string received from the official positional parser.
            path: &'a str,
            /// A validated contiguous run from one actual physical batch.
            positions: &'a [u64],
        },
    }
    fn add(a: usize, b: usize) -> Option<usize> {
        a.checked_add(b).filter(|n| *n <= isize::MAX as usize)
    }
    fn mul(a: usize, b: usize) -> Option<usize> {
        a.checked_mul(b).filter(|n| *n <= isize::MAX as usize)
    }
    fn arc(t: Layout) -> Option<usize> {
        Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(t)
            .ok()
            .map(|(l, _)| l.pad_to_align().size())
    }
    impl CheckedPositionRequest<'_> {
        /// Exact typed collection-request envelope, no private Layout surrogate.
        /// Vec::with_capacity and str::to_owned use exact requested n * size; this
        /// quote sums all allocations NEW to this immutable snapshot, while prior
        /// snapshots/aliases retain their own payments. Unstable sort/dedup do not
        /// allocate. Receipt shell and an owning first error are caller additions.
        pub fn storage_bytes(self) -> Option<usize> {
            let index = arc(Layout::new::<CheckedPositionIndex>())?;
            match self {
                Self::Empty => Some(index),
                Self::Merge {
                    before,
                    path,
                    positions,
                } => {
                    let existing = before.entries.binary_search_by(|e| e.0.as_str().cmp(path));
                    let old = existing
                        .ok()
                        .map_or(0, |i| before.entries[i].1.values.len());
                    let count = add(before.entries.len(), usize::from(existing.is_err()))?;
                    let mut n = add(index, arc(Layout::new::<CheckedPositions>())?)?;
                    n = add(
                        n,
                        mul(
                            count,
                            Layout::new::<(String, Arc<CheckedPositions>)>().size(),
                        )?,
                    )?;
                    n = add(
                        n,
                        mul(add(old, positions.len())?, Layout::new::<u64>().size())?,
                    )?;
                    for (key, _) in &before.entries {
                        n = add(n, key.len())?;
                    }
                    if existing.is_err() {
                        n = add(n, path.len())?;
                    }
                    Some(n)
                }
            }
        }
    }
    /// This is a callback into the SAME existing original working account, not a
    /// new budget system, executor or source grant. Each owning failure is covered
    /// by caller first-error payment. Unsupported/mixed provenance must refuse.
    pub trait CheckedPositionControl: Send + Sync {
        /// Reserve source quote + actual native receipt/error shell first.
        fn before_positions(&self, request: CheckedPositionRequest<'_>)
        -> Result<CheckedWorkOwner>;
        /// Before the per-batch run Vec, parser error, or caller input-batch clone.
        fn before_position_batch(
            &self,
            batch: &arrow_array::RecordBatch,
        ) -> Result<CheckedWorkOwner>;
        /// A closed checked reader additionally supplies the actual file-schema
        /// owner. Native error receipts must retain it beside any cloned raw
        /// batch; a naked batch or decoder-buffer lease cannot cover schema P.
        /// Existing trusted controls retain their original callback by default.
        fn before_position_batch_with_schema(
            &self,
            batch: &arrow_array::RecordBatch,
            _schema_owner: &CheckedWorkOwner,
        ) -> Result<CheckedWorkOwner> {
            self.before_position_batch(batch)
        }
        /// Reuse the official Arrow position filter with prior original W and
        /// complete output-buffer forwarding. Every new value/NULL/empty alias
        /// must retain its covering receipt, not merely this reader or index.
        fn filter_positions(
            &self,
            input: arrow_array::RecordBatch,
            first_physical_row: u64,
            positions: Arc<CheckedPositions>,
            schema_owner: CheckedWorkOwner,
        ) -> Result<arrow_array::RecordBatch>;
        /// Consume the batch's prepaid one-error shell, preserving the actual cause.
        fn own_position_error(&self, cause: crate::Error, owner: CheckedWorkOwner) -> crate::Error;
        /// Original already-paid typed arithmetic/provenance refusal, no formatting.
        fn position_refusal(&self) -> crate::Error;
    }
    impl CheckedPositionIndex {
        /// Prepay the initial empty typed control before its Arc allocation.
        pub fn empty(control: &dyn CheckedPositionControl) -> Result<Arc<Self>> {
            let owner = control.before_positions(CheckedPositionRequest::Empty)?;
            Ok(Arc::new(Self {
                entries: Vec::new(),
                _owner: owner,
            }))
        }
        /// Borrow the current paid membership Arc; no new vector/cache/allocation.
        pub fn get(&self, path: &str) -> Option<Arc<CheckedPositions>> {
            self.entries
                .binary_search_by(|entry| entry.0.as_str().cmp(path))
                .ok()
                .map(|i| self.entries[i].1.clone())
        }
        /// Merge exact parsed values. There is NO Roaring conversion/error/tracing
        /// fallback, no restriction on legal physical ordinal, and no semantic
        /// interpretation of path or sequence here.
        pub fn merge(
            &self,
            path: &str,
            positions: &[u64],
            control: &dyn CheckedPositionControl,
        ) -> Result<Arc<Self>> {
            let request = CheckedPositionRequest::Merge {
                before: self,
                path,
                positions,
            };
            if request.storage_bytes().is_none() {
                return Err(control.position_refusal());
            }
            let owner = control.before_positions(request)?;
            let found = self.entries.binary_search_by(|e| e.0.as_str().cmp(path));
            let old = found.ok().map(|i| &self.entries[i].1.values);
            // Overflow is rejected by storage_bytes in the caller BEFORE receipt
            // creation. Defensive checked path returns the same typed refusal via
            // the callback if no quote can exist; no unchecked integer truncation.
            let Some(capacity) = old.map_or(0, Vec::len).checked_add(positions.len()) else {
                return Err(control.position_refusal());
            };
            let mut values = Vec::with_capacity(capacity);
            if let Some(old) = old {
                values.extend_from_slice(old);
            }
            values.extend_from_slice(positions);
            values.sort_unstable();
            values.dedup();
            let value = Arc::new(CheckedPositions {
                values,
                _owner: owner.clone(),
            });
            let mut entries = Vec::with_capacity(self.entries.len() + usize::from(found.is_err()));
            for (i, (key, prior)) in self.entries.iter().enumerate() {
                if found == Ok(i) {
                    entries.push((key.clone(), value.clone()));
                } else {
                    entries.push((key.clone(), prior.clone()));
                }
            }
            if let Err(i) = found {
                entries.insert(i, (path.to_owned(), value));
            }
            Ok(Arc::new(Self {
                entries,
                _owner: owner,
            }))
        }
    }
}
pub use positions::{
    CheckedPositionControl, CheckedPositionIndex, CheckedPositionRequest, CheckedPositions,
    CheckedWorkOwner,
};
