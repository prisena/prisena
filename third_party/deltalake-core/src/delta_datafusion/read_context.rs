//! Caller-owned checked read implementations for the Delta provider.
//! This seam is not itself a parser, budget, source authority or executor.
use crate::kernel::DeletionVectorDescriptor;
use bytes::Bytes;
use datafusion::{
    catalog::Session,
    common::{DataFusionError, Result},
    datasource::physical_plan::parquet::ParquetFileReaderFactory,
    execution::object_store::ObjectStoreUrl,
    physical_plan::metrics::ExecutionPlanMetricsSet,
};
use datafusion_datasource::PartitionedFile;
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
    /// Create a fresh checked metadata engine for this scan's actual Session.
    fn kernel_engine(&self, session: &dyn Session) -> Result<Arc<dyn Engine>>;
    /// Create checked range/metadata readers for this exact store identity.
    /// This hook alone does not admit Arrow decoder allocations.
    fn parquet_reader_factory(
        &self,
        session: &dyn Session,
        store_url: &ObjectStoreUrl,
    ) -> Result<Arc<dyn ParquetFileReaderFactory>>;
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

    /// Admit exact inline/external framing, Roaring structure, cardinality,
    /// highest index and physical row bound before kernel conversion. Prepay
    /// overlapping decoder/mask/padding costs and retain them in this context.
    fn admit_deletion_vector(
        &self,
        file_url: &Url,
        descriptor: &DeletionVectorDescriptor,
    ) -> Result<()>;
}

pub(crate) fn checkpoint(context: Option<&Arc<dyn DeltaReadContext>>) -> Result<()> {
    context.map_or(Ok(()), |context| context.checkpoint())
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

pub(crate) fn scoped_factory(
    context: Arc<dyn DeltaReadContext>,
    session: &dyn Session,
    store_url: &ObjectStoreUrl,
) -> Result<Arc<dyn ParquetFileReaderFactory>> {
    context.checkpoint()?;
    let inner = context.parquet_reader_factory(session, store_url)?;
    context.checkpoint()?;
    Ok(Arc::new(ScopedFactory { inner, context }))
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
