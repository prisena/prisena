//! Caller-owned checked read implementations for the Delta provider.
//! This seam is not itself a parser, budget, source authority or executor.
use crate::kernel::DeletionVectorDescriptor;
use bytes::Bytes;
use datafusion::{
    catalog::Session,
    common::{DataFusionError, Result, config::TableParquetOptions},
    datasource::physical_plan::parquet::ParquetFileReaderFactory,
    execution::{TaskContext, object_store::ObjectStoreUrl},
    physical_plan::metrics::ExecutionPlanMetricsSet,
};
use datafusion_datasource::{PartitionedFile, TableSchema, file::FileSource};
use delta_kernel::{Engine, EvaluationHandler, JsonHandler, ParquetHandler, StorageHandler};
use futures::future::BoxFuture;
use object_store::ObjectMeta;
use parquet::{
    arrow::{arrow_reader::ArrowReaderOptions, async_reader::AsyncFileReader},
    errors::ParquetError,
    file::metadata::ParquetMetaData,
};
use std::{fmt::Debug, ops::Range, sync::Arc};
use url::Url;

/// Frozen inputs to one store's physical-file reader selection.
///
/// The exact TableSchema separates physical file columns, the synthetic file-ID
/// partition column and any physical RowNumber virtual column. Custom sources
/// must preserve these roles and field order, not merely a flattened schema.
#[derive(Debug)]
pub struct DeltaFileSourceRequest<'a> {
    /// The exact virtual store selected by the admitted Add-file closure.
    pub store_url: &'a ObjectStoreUrl,
    /// Full, unprojected physical/partition/virtual schema required by Delta.
    pub table_schema: &'a TableSchema,
    /// Exact official replay-selected whole files and compact partition IDs,
    /// borrowed before this same list moves into FileScanConfig. A checked
    /// source can bind them to its held Add closure without inventing an ID
    /// from log order or treating an untrusted file-id String as authority.
    pub files: &'a [PartitionedFile],
    /// Parquet policy resolved from this scan's actual frozen Session.
    pub parquet_options: &'a TableParquetOptions,
}

/// An explicit physical-file read path beneath the official DeltaScanExec.
///
/// A custom FileSource is never replaced by a default reader on failure.
/// Returning a factory preserves the ordinary ParquetSource implementation;
/// it does not establish checked Page/Arrow admission by itself.
pub enum DeltaFileSource {
    /// Use the stock ParquetSource with this caller-owned raw reader factory.
    ParquetReaderFactory(Arc<dyn ParquetFileReaderFactory>),
    /// Use the caller's checked FileSource, without constructing a stock factory.
    ///
    /// It must begin unprojected and unfiltered, preserve the request's complete
    /// TableSchema, and refuse byte-range repartitioning for this whole-file
    /// profile. It may decline later projection/filter/sort pushdowns; Delta
    /// retains residual predicates and safe limits outside the source.
    ///
    /// The implementation owns its constructor admission and must retain its
    /// covering context/account in all source clones, openers/morsels and streams.
    /// The enclosing Delta plan does not own independently escaping work for it.
    FileSource(Arc<dyn FileSource>),
}

impl Debug for DeltaFileSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ParquetReaderFactory(factory) => f
                .debug_tuple("ParquetReaderFactory")
                .field(factory)
                .finish(),
            Self::FileSource(source) => f
                .debug_struct("FileSource")
                .field("file_type", &source.file_type())
                .finish(),
        }
    }
}

/// One actual queued/running metadata producer. Register BEFORE scheduling;
/// its Drop runs only after that closure's iterator/engine/channel cleanup.
/// An awaiting future or engine facade is not this owner.
pub trait DeltaMetadataActivity: Debug + Send + 'static {
    /// Check the same current caller before/after a bounded replay unit.
    fn checkpoint(&self) -> Result<()>;
}

/// Chooses the existing official decoder's scheduling boundary only. This
/// value authenticates no source, input, row count, mask or payment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaDeletionVectorReadMode {
    /// Original/default kernel load during metadata planning.
    KernelPlanning,
    /// The actual checked FileOpener creates a paid mask after its original W.
    OriginalExecution,
}
/// A short borrow from the actual input-bound projection payment. The ceiling
/// limits allocation; it is not a claim that all physical rows were decoded.
/// An execution marker without this genuine receipt is always an error.
pub struct DeltaDvMaskView<'a> {
    /// Original official kernel keep mask. Omitted trailing positions are live.
    pub keep_mask: &'a [bool],
    /// Same source's checked footer/strict allocation ceiling.
    pub physical_rows_allocation_bound: u64,
}

/// Prior payment for one actual batch projection, including its first error.
/// Native callers bind the input to its original execution owner before this
/// object is built. Completion must cover every newly derived owning Arrow
/// buffer, even when no input column survives the official Delta transform.
/// The object is process-local and supplies no source or pool authority.
pub trait DeltaBatchProjectionPayment: Debug + Send + 'static {
    /// Borrow a mask bound to this actual input's original execution W and
    /// compact file identity. Default/NoDV payments supply no such authority.
    fn checked_deletion_vector(&self, _file_id: &str) -> Result<Option<DeltaDvMaskView<'_>>> {
        Ok(None)
    }
    /// Runs after the actual transform has released its local temporaries.
    /// Preserve an original typed cooperative failure; other escaping causes
    /// and successful derived values retain their original covering payment.
    fn complete(
        self: Box<Self>,
        result: Result<Vec<arrow::record_batch::RecordBatch>>,
    ) -> Result<Vec<arrow::record_batch::RecordBatch>>;
}

/// Physical input batching required by a checked format source. This is a
/// plan-shape constraint only: it authenticates no source, value or payment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaInputBatchPolicy {
    /// Preserve the ordinary provider/optimizer behavior.
    AllowRebatching,
    /// The format transform consumes original source-owned batch receipts.
    /// Rebatching may run above DeltaScanExec after that format handoff, but
    /// must not copy/merge its private physical input first. The context still
    /// validates actual child/source/Task identities and every batch token.
    PreserveOriginalBatches,
}

/// One operation's non-serializable source, memory and cooperative lifetime.
///
/// Methods receive the actual frozen Session for each scan. Implementations
/// reject unknown sources before resolving a backend and checkpoint within
/// parser/I/O units. They retain all metadata, decoded DV/mask and Arrow buffer
/// reservations for this context's complete lifetime, across overlapping scans.
///
/// The provider, actual physical plan, stream, factory, readers, metadata engine
/// and DV closures retain this context. Raw handler Arcs returned by the engine
/// are not wrapped here: derived handlers, iterators and internal tasks must
/// retain their own covering context. Implementations must not create unowned
/// runtimes/tasks. Callers drain actual producers before final source validation
/// and account release. Source-byte limits and facade checkpoints do not supply
/// parser allocation admission or producer drain.
pub trait DeltaReadContext: Debug + Send + Sync + 'static {
    /// Check cancellation, deadline and source revocation before a handoff.
    fn checkpoint(&self) -> Result<()>;
    /// Constrain only this format node's input. Existing contexts retain the
    /// ordinary topology; this is not caller source/row admission or a budget.
    fn input_batch_policy(&self) -> DeltaInputBatchPolicy {
        DeltaInputBatchPolicy::AllowRebatching
    }
    /// Optional owner for the actual metadata replay closure. Existing callers
    /// retain their behavior. Reconciled typed seeds require Some and never
    /// queue work if registration fails. Implementations prepay any Box first.
    fn metadata_activity(&self) -> Result<Option<Box<dyn DeltaMetadataActivity>>> {
        Ok(None)
    }
    /// Admit this format-owned physical-plan rebuild before it clones source
    /// strings/statistics or allocates the new Delta node/properties. Ordinary
    /// callers keep their existing no-op behavior. A conforming checked caller
    /// retains original covering payment through every derived plan/error.
    fn before_plan_rebuild(
        &self,
        _plan: &super::DeltaScanExec,
        _new_input: &Arc<dyn datafusion::physical_plan::ExecutionPlan>,
        _recompute_properties: bool,
    ) -> Result<()> {
        Ok(())
    }
    /// Validate the actual execution context before any child starts work.
    ///
    /// Sources bound to planning-time resources override this to require the
    /// same Query's Session, runtime, memory pool and relevant frozen settings.
    /// A plan collected with another TaskContext must fail before child reads
    /// or allocations, rather than charging a different planning-time pool.
    /// Existing factory callers retain their cooperative checkpoint behavior.
    fn validate_execution(&self, _context: &TaskContext) -> Result<()> {
        self.checkpoint()
    }
    /// Lend the exact actual execution Arc before a child can open a file.
    /// The enclosing Delta stream retains this Arc through lazy child opening.
    /// A custom source may retain only a Weak handoff and upgrade it inside its
    /// opener; no planning Session.task_ctx replacement is authorized here.
    /// Legacy contexts retain their existing validation and need no handoff.
    fn bind_execution_task(&self, _actual: &Arc<TaskContext>) -> Result<()> {
        Ok(())
    }
    /// Admit the format-owned stream-construction prefix before the actual
    /// child executes. Checked callers quote this exact plan and retain its
    /// original payment through derived values/errors. Legacy contexts keep
    /// their existing exact-Task handoff, without gaining budget authority.
    fn before_execution(
        &self,
        _plan: &super::DeltaScanExec,
        actual: &Arc<TaskContext>,
    ) -> Result<()> {
        self.bind_execution_task(actual)
    }
    /// Create a fresh checked metadata engine for this scan's actual Session.
    fn kernel_engine(&self, session: &dyn Session) -> Result<Arc<dyn Engine>>;
    /// Create checked range/metadata readers for this exact store identity.
    /// This hook alone does not admit Arrow decoder allocations.
    fn parquet_reader_factory(
        &self,
        session: &dyn Session,
        store_url: &ObjectStoreUrl,
    ) -> Result<Arc<dyn ParquetFileReaderFactory>>;
    /// Select one explicit physical-file reader using the actual Session.
    ///
    /// Existing factory callers keep their stock ParquetSource path. A caller
    /// selecting a custom FileSource overrides this method; the old factory
    /// method is not called on that branch, even if custom construction fails.
    fn file_source(
        &self,
        session: &dyn Session,
        request: DeltaFileSourceRequest<'_>,
    ) -> Result<DeltaFileSource> {
        self.parquet_reader_factory(session, request.store_url)
            .map(DeltaFileSource::ParquetReaderFactory)
    }

    /// Replace the separate direct DV physical-footer materializer.
    fn deletion_vector_metadata<'a>(
        &'a self,
        session: &'a dyn Session,
        store_url: &'a ObjectStoreUrl,
        object_meta: &'a ObjectMeta,
    ) -> BoxFuture<'a, Result<Arc<ParquetMetaData>>>;
    /// Admit the complete selected Add identity before URL information is lost.
    ///
    /// Check the exact original resolved URL (including query/fragment/userinfo)
    /// and declared size against this operation's finite source inventory. This
    /// runs before ObjectMeta/Path conversion, DV work, or a data read handoff.
    /// Selection/replay may visit one identity repeatedly; validation must remain
    /// idempotent while reservations cover actual overlapping owners.
    fn admit_data_file(&self, file_url: &Url, declared_size: u64) -> Result<()>;

    /// Prepay the complete actual official batch_project prefix before it
    /// allocates file runs, transforms, masks, projected arrays or its result
    /// queue. Existing contexts retain their unqualified legacy behavior.
    /// Checked callers return Some only from an original input/execution token,
    /// never from a supplied byte count, boolean or a replacement W account.
    fn before_batch_projection(
        &self,
        _input: &arrow::record_batch::RecordBatch,
        _file_id_column: &str,
        _output_schema: &arrow::datatypes::SchemaRef,
    ) -> Result<Option<Box<dyn DeltaBatchProjectionPayment>>> {
        Ok(None)
    }

    /// Legacy/default callers retain their original kernel-planning path.
    /// OriginalExecution defers only data/mask work; original descriptor and
    /// source identity still pass admit_deletion_vector in planning, and the
    /// real batch must later supply its original paid projection receipt.
    fn deletion_vector_read_mode(&self) -> DeltaDeletionVectorReadMode {
        DeltaDeletionVectorReadMode::KernelPlanning
    }

    /// Own an invariant refusal entered only by explicit OriginalExecution.
    /// A checked native caller returns its original prepaid first-error owner;
    /// default stock contexts keep the ordinary static DataFusion failure.
    /// This creates no source, decoder, payment or authority on its own.
    fn original_execution_dv_error(&self, reason: &'static str) -> DataFusionError {
        DataFusionError::Execution(reason.to_owned())
    }

    /// KernelPlanning admits exact framing, structure, cardinality and row
    /// bounds and prepays the decoder/mask before its planning-time conversion.
    /// OriginalExecution authenticates only this original descriptor/member
    /// here. Its checked physical caller must later validate the original bytes
    /// and prepay the official decoder/mask from its actual execution W before
    /// conversion, then expose only an input-bound paid projection receipt.
    fn admit_deletion_vector(
        &self,
        file_url: &Url,
        descriptor: &DeletionVectorDescriptor,
    ) -> Result<()>;
}

pub(crate) fn checkpoint(context: Option<&Arc<dyn DeltaReadContext>>) -> Result<()> {
    context.map_or(Ok(()), |context| context.checkpoint())
}

// A checked context's failure can own its original source/payment. The
// published blanket conversion stringifies general DataFusion errors; preserve
// this actual object at the two metadata consumer boundaries as well as in the
// separately owned producer. Ordinary no-context behavior remains unchanged.
struct MetadataContextFailure {
    site: &'static str,
    cause: DataFusionError,
}
impl std::fmt::Debug for MetadataContextFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetadataContextFailure")
            .field("site", &self.site)
            .field("cause", &self.cause)
            .finish()
    }
}
impl std::fmt::Display for MetadataContextFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, f)
    }
}
impl std::error::Error for MetadataContextFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
pub(crate) fn metadata_failure(
    context: Option<&Arc<dyn DeltaReadContext>>,
    error: DataFusionError,
    site: &'static str,
) -> crate::DeltaTableError {
    if context.is_some() {
        // Replace the existing one Box payload, not another wrapping Box.
        // Display stays the original cause. Debug carries a fixed diagnostic
        // callsite; runtime admission/classification never reads that text.
        crate::DeltaTableError::GenericError {
            source: Box::new(MetadataContextFailure { site, cause: error }),
        }
    } else {
        error.into()
    }
}
pub(crate) fn native_metadata_error_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<MetadataContextFailure>()
}

pub(crate) fn admit_data_file(
    context: Option<&Arc<dyn DeltaReadContext>>,
    file_url: &Url,
    declared_size: i64,
) -> Result<()> {
    if let Some(context) = context {
        context.checkpoint()?;
        let declared_size = u64::try_from(declared_size).map_err(|_| {
            DataFusionError::Plan("Negative declared Delta data-file size".to_string())
        })?;
        context.admit_data_file(file_url, declared_size)?;
        context.checkpoint()?;
    }
    Ok(())
}

pub(crate) fn scoped_engine(
    context: Arc<dyn DeltaReadContext>,
    session: &dyn Session,
) -> Result<Arc<dyn Engine>> {
    context.checkpoint()?;
    let inner = context.kernel_engine(session)?;
    context.checkpoint()?;
    Ok(Arc::new(ScopedEngine {
        inner,
        _context: context,
    }))
}

struct ScopedEngine {
    inner: Arc<dyn Engine>,
    // Covers the engine owner, not independently escaping raw handler Arcs.
    _context: Arc<dyn DeltaReadContext>,
}
impl Engine for ScopedEngine {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        self.inner.evaluation_handler()
    }
    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        self.inner.storage_handler()
    }
    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        self.inner.json_handler()
    }
    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        self.inner.parquet_handler()
    }
}

pub(crate) fn scoped_file_source(
    context: Arc<dyn DeltaReadContext>,
    session: &dyn Session,
    request: DeltaFileSourceRequest<'_>,
) -> Result<DeltaFileSource> {
    context.checkpoint()?;
    let source = context.file_source(session, request)?;
    context.checkpoint()?;
    Ok(match source {
        DeltaFileSource::ParquetReaderFactory(inner) => {
            DeltaFileSource::ParquetReaderFactory(Arc::new(ScopedFactory { inner, context }))
        }
        DeltaFileSource::FileSource(source) => DeltaFileSource::FileSource(source),
    })
}

#[derive(Debug)]
struct ScopedFactory {
    inner: Arc<dyn ParquetFileReaderFactory>,
    context: Arc<dyn DeltaReadContext>,
}
impl ParquetFileReaderFactory for ScopedFactory {
    fn create_reader(
        &self,
        partition_index: usize,
        partitioned_file: PartitionedFile,
        metadata_size_hint: Option<usize>,
        metrics: &ExecutionPlanMetricsSet,
    ) -> Result<Box<dyn AsyncFileReader + Send>> {
        self.context.checkpoint()?;
        let inner = self.inner.create_reader(
            partition_index,
            partitioned_file,
            metadata_size_hint,
            metrics,
        )?;
        self.context.checkpoint()?;
        Ok(Box::new(ScopedReader {
            inner,
            context: Arc::clone(&self.context),
        }))
    }
}

struct ScopedReader {
    inner: Box<dyn AsyncFileReader + Send>,
    context: Arc<dyn DeltaReadContext>,
}
fn parquet_checkpoint(context: &dyn DeltaReadContext) -> parquet::errors::Result<()> {
    context
        .checkpoint()
        .map_err(|error| ParquetError::External(Box::new(error)))
}
impl AsyncFileReader for ScopedReader {
    fn get_bytes(&mut self, range: Range<u64>) -> BoxFuture<'_, parquet::errors::Result<Bytes>> {
        Box::pin(async move {
            parquet_checkpoint(self.context.as_ref())?;
            let bytes = self.inner.get_bytes(range).await?;
            parquet_checkpoint(self.context.as_ref())?;
            Ok(bytes)
        })
    }
    fn get_byte_ranges(
        &mut self,
        ranges: Vec<Range<u64>>,
    ) -> BoxFuture<'_, parquet::errors::Result<Vec<Bytes>>> {
        Box::pin(async move {
            parquet_checkpoint(self.context.as_ref())?;
            let bytes = self.inner.get_byte_ranges(ranges).await?;
            parquet_checkpoint(self.context.as_ref())?;
            Ok(bytes)
        })
    }
    fn get_metadata<'a>(
        &'a mut self,
        options: Option<&'a ArrowReaderOptions>,
    ) -> BoxFuture<'a, parquet::errors::Result<Arc<ParquetMetaData>>> {
        Box::pin(async move {
            parquet_checkpoint(self.context.as_ref())?;
            let metadata = self.inner.get_metadata(options).await?;
            parquet_checkpoint(self.context.as_ref())?;
            Ok(metadata)
        })
    }
}
pub(crate) fn missing_context() -> DataFusionError {
    DataFusionError::Plan(
        "Delta scan requires its non-serializable checked read context to be rebound".to_string(),
    )
}

/// Actual private facade Layout; no engine or account is constructed.
pub(crate) fn native_scoped_engine_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<ScopedEngine>()
}
