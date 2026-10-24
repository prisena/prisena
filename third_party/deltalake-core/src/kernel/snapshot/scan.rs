use std::cell::RefCell;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use arrow_array::RecordBatch;
use delta_kernel::engine::arrow_data::ArrowEngineData;
use delta_kernel::scan::{Scan as KernelScan, ScanBuilder as KernelScanBuilder, ScanMetadata};
use delta_kernel::schema::SchemaRef;
use delta_kernel::snapshot::Snapshot as KernelSnapshot;
use delta_kernel::{Engine, EngineData, PredicateRef, SnapshotRef, Version};
use futures::Stream;
use futures::future::ready;
use futures::stream::once;
use url::Url;

#[cfg(feature = "datafusion")]
use super::MaterializedFiles;
use super::stats_projection::{FileStatsMaterialization, StatsProjection, StatsSourcePolicy};
use crate::kernel::{ReceiverStreamBuilder, scan_row_in_eval};
use crate::{DeltaResult, DeltaTableError};

#[cfg(feature = "datafusion")]
fn owned_metadata_failure(error: datafusion::error::DataFusionError) -> DeltaTableError {
    // The existing general From<DataFusionError> stringifies non-storage
    // failures. A new activity may own original P/W/error payloads: preserve the
    // concrete source and its last-Drop credit instead of formatting it away.
    // The conforming caller prepays this one error box before invoking the hook.
    DeltaTableError::GenericError {
        source: Box::new(error),
    }
}

struct SeededReplayWork<T> {
    inner: Arc<KernelScan>,
    engine: Arc<dyn Engine>,
    existing_version: Version,
    existing_data: Box<T>,
    existing_predicate: Option<PredicateRef>,
    evaluator: Arc<dyn delta_kernel::ExpressionEvaluator>,
    tx: tokio::sync::mpsc::Sender<DeltaResult<ScanMetadata>>,
    #[cfg(feature = "datafusion")]
    activity: Option<Box<dyn crate::delta_datafusion::DeltaMetadataActivity>>,
}
impl<T: Iterator<Item = RecordBatch> + Send + 'static> SeededReplayWork<T> {
    fn run(self) -> DeltaResult<()> {
        let Self {
            inner,
            engine,
            existing_version,
            existing_data,
            existing_predicate,
            evaluator,
            tx,
            #[cfg(feature = "datafusion")]
            activity,
        } = self;
        #[cfg(feature = "datafusion")]
        let activity_ref = activity.as_deref();
        // Consume all replay captures inside this FnOnce before dropping
        // the activity. Queued/running reader/iterator/sender/engine cleanup
        // therefore precedes the caller's actual activity decrement.
        let replay = move || {
            #[cfg(feature = "datafusion")]
            if let Some(activity) = activity_ref {
                activity.checkpoint().map_err(owned_metadata_failure)?;
            }
            let evaluation_error = metadata_evaluation_error_slot();
            let error_slot = Rc::clone(&evaluation_error);
            let scan_row_data = seeded_scan_rows(existing_data, evaluator, error_slot);

            for res in inner.scan_metadata_from(
                engine.as_ref(),
                existing_version,
                Box::new(scan_row_data),
                existing_predicate,
            )? {
                #[cfg(feature = "datafusion")]
                if let Some(activity) = activity_ref {
                    activity.checkpoint().map_err(owned_metadata_failure)?;
                }
                if let Some(err) = evaluation_error.borrow_mut().take() {
                    return Err(err);
                }
                if tx.blocking_send(Ok(res?)).is_err() {
                    break;
                }
            }
            if let Some(err) = evaluation_error.borrow_mut().take() {
                return Err(err);
            }
            Ok(())
        };
        let result = replay();
        #[cfg(feature = "datafusion")]
        drop(activity);
        result
    }
}
// These names preserve the existing constructors and make their concrete
// payloads reflectable without constructing a stream, Rc or error.
fn metadata_evaluation_error_slot() -> Rc<RefCell<Option<DeltaTableError>>> {
    Rc::new(RefCell::new(None))
}
fn metadata_refusal_stream(
    error: DeltaTableError,
) -> impl Stream<Item = DeltaResult<ScanMetadata>> {
    once(ready(Err(error)))
}
#[cfg(feature = "datafusion")]
pub(crate) fn native_seeded_error_layouts() -> [std::alloc::Layout; 3] {
    fn output<F>(_: fn(DeltaTableError) -> F) -> std::alloc::Layout {
        std::alloc::Layout::new::<F>()
    }
    [
        output(metadata_refusal_stream),
        std::alloc::Layout::new::<datafusion::error::DataFusionError>(),
        // Rc's allocation header is applied by the selected std-layout helper.
        std::alloc::Layout::new::<RefCell<Option<DeltaTableError>>>(),
    ]
}

// Keep this exact official evaluation chain named so its erased Box payload
// can be reflected before constructing any iterator. The returned semantics are
// unchanged; neither this getter nor its caller invokes the iterator factory.
fn seeded_scan_rows<T: Iterator<Item = RecordBatch>>(
    existing_data: Box<T>,
    evaluator: Arc<dyn delta_kernel::ExpressionEvaluator>,
    error_slot: Rc<RefCell<Option<DeltaTableError>>>,
) -> impl Iterator<Item = Box<dyn EngineData>> {
    existing_data
        .map(|batch| Box::new(ArrowEngineData::new(batch)) as Box<dyn EngineData>)
        .map_while(move |batch| match evaluator.evaluate(batch.as_ref()) {
            Ok(data) => Some(data),
            Err(err) => {
                *error_slot.borrow_mut() = Some(err.into());
                None
            }
        })
        .fuse()
}
fn seeded_runner<T: Iterator<Item = RecordBatch> + Send + 'static>(
    work: SeededReplayWork<T>,
) -> impl FnOnce() -> DeltaResult<()> + Send {
    move || work.run()
}
#[cfg(feature = "datafusion")]
pub(crate) fn native_seeded_work_layouts() -> [std::alloc::Layout; 5] {
    // The required private owned-seed path uses this actual shared slice
    // iterator, rather than a Vec iterator from the public compatibility API.
    type I = super::SharedRecordBatchIter;
    fn output<A, R, F: FnOnce(A) -> R>(_: F) -> std::alloc::Layout {
        std::alloc::Layout::new::<R>()
    }
    fn rows_output<T, F>(_: F) -> std::alloc::Layout
    where
        F: FnOnce(
            Box<I>,
            Arc<dyn delta_kernel::ExpressionEvaluator>,
            Rc<RefCell<Option<DeltaTableError>>>,
        ) -> T,
    {
        std::alloc::Layout::new::<T>()
    }
    [
        std::alloc::Layout::new::<SeededReplayWork<I>>(),
        std::alloc::Layout::new::<I>(),
        output(seeded_runner::<I>),
        ReceiverStreamBuilder::<ScanMetadata>::native_dispatched_layout(seeded_runner::<I>),
        rows_output(seeded_scan_rows::<I>),
    ]
}

/// A boxed, `Send`able stream of [`ScanMetadata`] results produced while scanning a snapshot.
pub type SendableScanMetadataStream = Pin<Box<dyn Stream<Item = DeltaResult<ScanMetadata>> + Send>>;

/// Builder to scan a snapshot of a table.
#[derive(Debug)]
pub struct ScanBuilder {
    snapshot: Arc<KernelSnapshot>,
    schema: Option<SchemaRef>,
    predicate: Option<PredicateRef>,
    stats_materialization: Option<FileStatsMaterialization>,
    process_only: bool,
}

impl ScanBuilder {
    /// Create a new [`ScanBuilder`] instance.
    pub fn new(snapshot: impl Into<Arc<KernelSnapshot>>) -> Self {
        Self {
            snapshot: snapshot.into(),
            schema: None,
            predicate: None,
            stats_materialization: None,
            process_only: false,
        }
    }

    pub(crate) fn with_reconciled_profile(mut self, process_only: bool) -> Self {
        self.process_only = process_only;
        if process_only {
            self.stats_materialization = Some(FileStatsMaterialization::without_stats());
        }
        self
    }

    /// Provide [`Schema`] for columns to select from the [`Snapshot`].
    ///
    /// A table with columns `[a, b, c]` could have a scan which reads only the first
    /// two columns by using the schema `[a, b]`.
    ///
    /// [`Schema`]: crate::schema::Schema
    /// [`Snapshot`]: crate::snapshot::Snapshot
    pub fn with_schema(mut self, schema: SchemaRef) -> Self {
        self.schema = Some(schema);
        self
    }

    /// Optionally provide a [`SchemaRef`] for columns to select from the [`Snapshot`]. See
    /// [`ScanBuilder::with_schema`] for details. If `schema_opt` is `None` this is a no-op.
    ///
    /// [`Snapshot`]: crate::Snapshot
    pub fn with_schema_opt(mut self, schema_opt: Option<SchemaRef>) -> Self {
        if let Some(schema) = schema_opt {
            self.schema = Some(schema);
        }
        self
    }

    /// Optionally provide an expression to filter rows. For example, using the predicate `x <
    /// 4` to return a subset of the rows in the scan which satisfy the filter. If `predicate_opt`
    /// is `None`, this is a no-op.
    ///
    /// NOTE: The filtering is best-effort and can produce false positives (rows that should should
    /// have been filtered out but were kept).
    pub fn with_predicate(mut self, predicate: impl Into<Option<PredicateRef>>) -> Self {
        self.predicate = predicate.into();
        self
    }

    /// Skip file statistics during kernel log replay.
    ///
    /// Set `true` to make the kernel skip minimum and maximum values plus null counts.
    /// The kernel disables predicate pruning, including partition pruning. Scan metadata keeps
    /// each active file for predicates that depend on file data. Readers must apply the predicate.
    /// Set `false` to remove a prior override. The builder infers statistics materialization and
    /// enables kernel pruning.
    pub fn with_skip_stats(mut self, skip_stats: bool) -> Self {
        if self.process_only || skip_stats {
            self.stats_materialization = Some(FileStatsMaterialization::without_stats());
        } else {
            self.stats_materialization = None;
        }
        self
    }

    /// Override the file statistics emitted from scan metadata.
    ///
    /// The policy controls parsed stats projection, parsed stats source, and raw JSON retention.
    pub(crate) fn with_stats_materialization(
        mut self,
        stats_materialization: FileStatsMaterialization,
    ) -> Self {
        self.stats_materialization = Some(if self.process_only {
            FileStatsMaterialization::without_stats()
        } else {
            stats_materialization
        });
        self
    }

    /// Finalize the builder into a [`Scan`], validating the configured schema and predicate.
    pub fn build(self) -> DeltaResult<Scan> {
        let Self {
            snapshot,
            schema,
            predicate,
            stats_materialization,
            process_only,
        } = self;

        let stats_materialization = match stats_materialization {
            Some(stats_materialization) => stats_materialization,
            None => FileStatsMaterialization::query(StatsProjection::for_scan_inputs(
                snapshot.as_ref(),
                schema.as_ref(),
                predicate.as_ref(),
            )?),
        };

        let inner = build_kernel_scan(snapshot, schema, predicate, Some(&stats_materialization))?;

        Ok(Scan::new(
            Arc::new(inner),
            stats_materialization,
            process_only,
        ))
    }

    /// Experimental: Use kernel's all_struct statistics mode (AFFECTS ULP).
    /// This is a preview of the modernization - use for experimentation.
    pub fn with_kernel_all_struct_stats(mut self) -> Self {
        // Conceptually: self.kernel_stats = StatsOptions::all_struct();
        // Placeholder implementation - sets appropriate legacy materialization
        self.stats_materialization = Some(if self.process_only {
            FileStatsMaterialization::without_stats()
        } else {
            FileStatsMaterialization::query(StatsProjection::Full)
        });
        self
    }
}

fn build_kernel_scan(
    snapshot: Arc<KernelSnapshot>,
    schema: Option<SchemaRef>,
    predicate: Option<PredicateRef>,
    stats_materialization: Option<&FileStatsMaterialization>,
) -> DeltaResult<KernelScan> {
    let mut builder = KernelScanBuilder::new(snapshot)
        .with_schema_opt(schema)
        .with_predicate(predicate);

    if let Some(stats_materialization) = stats_materialization {
        builder = with_kernel_stats_output(builder, stats_materialization);
    }

    Ok(builder.build()?)
}

fn with_kernel_stats_output(
    builder: KernelScanBuilder,
    materialization: &FileStatsMaterialization,
) -> KernelScanBuilder {
    let stats_opts = match materialization.stats_source_policy() {
        StatsSourcePolicy::None => delta_kernel::scan::StatsOptions::none(),
        StatsSourcePolicy::ParsedWithJsonFallback => match materialization.stats_projection() {
            StatsProjection::None => delta_kernel::scan::StatsOptions::json_only(),
            StatsProjection::Full | StatsProjection::PredicateColumns(_) => {
                // Cached replay requires JSON stats in Kernel's base scan schema.
                if materialization.preserves_raw_stats() {
                    delta_kernel::scan::StatsOptions::all()
                } else {
                    // TODO: Pass selected columns to `StatsOptions::struct_columns`.
                    delta_kernel::scan::StatsOptions::all_struct()
                }
            }
            StatsProjection::NumRecordsOnly => delta_kernel::scan::StatsOptions::json_only(),
        },
    };

    builder.with_stats(stats_opts)
}

#[cfg(test)]
mod tests {
    use delta_kernel::expressions::{ColumnName, Scalar};
    use delta_kernel::schema::{DataType, StructField, StructType};
    use delta_kernel::{Expression, PredicateRef};
    use futures::TryStreamExt;

    use super::super::stats_projection::{
        FileStatsMaterialization, StatsProjection, StatsSourcePolicy,
    };
    use super::*;
    use crate::kernel::Action;
    use crate::test_utils::make_test_add;
    use crate::{DeltaTable, kernel::snapshot::Snapshot};

    async fn synthetic_snapshot() -> DeltaResult<super::super::Snapshot> {
        let nested = StructType::try_new([
            StructField::nullable("leaf", DataType::INTEGER),
            StructField::nullable("other_leaf", DataType::STRING),
        ])?;
        let table = DeltaTable::new_in_memory()
            .create()
            .with_columns([
                StructField::nullable("value", DataType::INTEGER),
                StructField::nullable("unreferenced_col", DataType::STRING),
                StructField::nullable("part", DataType::STRING),
                StructField::nullable("nested", DataType::Struct(Box::new(nested))),
            ])
            .with_partition_columns(["part"])
            .await?;
        super::super::Snapshot::try_new(table.log_store().as_ref(), None).await
    }

    #[tokio::test]
    async fn scan_builder_infers_num_records_only_for_default_query_scan() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let scan = snapshot.scan_builder().build()?;

        assert_eq!(
            scan.stats_materialization().stats_projection(),
            &StatsProjection::NumRecordsOnly
        );
        assert!(!scan.stats_materialization().preserves_raw_stats());
        assert_eq!(
            scan.stats_materialization().stats_source_policy(),
            StatsSourcePolicy::ParsedWithJsonFallback
        );

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_infers_predicate_columns_for_data_predicate() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let predicate: PredicateRef =
            Arc::new(Expression::column(["value"]).gt(Scalar::Integer(10)));
        let scan = snapshot.scan_builder().with_predicate(predicate).build()?;

        assert_eq!(
            scan.stats_materialization().stats_projection(),
            &StatsProjection::PredicateColumns([ColumnName::new(["value"])].into())
        );

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_rejects_predicate_on_unknown_column() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let predicate: PredicateRef =
            Arc::new(Expression::column(["missing"]).gt(Scalar::Integer(10)));

        let err = snapshot
            .scan_builder()
            .with_predicate(predicate)
            .build()
            .expect_err("predicate on an unknown column should fail scan planning");

        assert!(
            err.to_string().to_lowercase().contains("missing")
                || err.to_string().to_lowercase().contains("unknown"),
            "unexpected error: {err}"
        );

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_preserves_explicit_compatibility_materialization() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let materialization = FileStatsMaterialization::compatibility(StatsProjection::full());
        let scan = snapshot
            .scan_builder()
            .with_stats_materialization(materialization.clone())
            .build()?;

        assert_eq!(scan.stats_materialization(), &materialization);
        assert!(scan.stats_materialization().preserves_raw_stats());

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_preserves_explicit_without_stats_materialization() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let scan = snapshot
            .scan_builder()
            .with_stats_materialization(FileStatsMaterialization::without_stats())
            .build()?;

        assert_eq!(
            scan.stats_materialization().stats_projection(),
            &StatsProjection::none()
        );
        assert_eq!(
            scan.stats_materialization().stats_source_policy(),
            StatsSourcePolicy::None
        );

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_with_skip_stats_false_clears_prior_skip_stats() -> DeltaResult<()> {
        let snapshot = synthetic_snapshot().await?;
        let scan = snapshot
            .scan_builder()
            .with_stats_materialization(FileStatsMaterialization::without_stats())
            .with_skip_stats(false)
            .build()?;

        assert_eq!(
            scan.stats_materialization().stats_projection(),
            &StatsProjection::NumRecordsOnly
        );
        assert_eq!(
            scan.stats_materialization().stats_source_policy(),
            StatsSourcePolicy::ParsedWithJsonFallback
        );
        assert!(!scan.stats_materialization().preserves_raw_stats());

        Ok(())
    }

    #[tokio::test]
    async fn scan_builder_skip_stats_disables_partition_pruning() -> DeltaResult<()> {
        let table = DeltaTable::new_in_memory()
            .create()
            .with_columns([
                StructField::nullable("value", DataType::INTEGER),
                StructField::nullable("part", DataType::STRING),
            ])
            .with_partition_columns(["part"])
            .with_actions([
                Action::Add(make_test_add("part=a/part-a.parquet", &[("part", "a")], 0)),
                Action::Add(make_test_add("part=b/part-b.parquet", &[("part", "b")], 0)),
            ])
            .await?;
        let log_store = table.log_store();
        let snapshot = Snapshot::try_new(log_store.as_ref(), None).await?;
        let predicate: PredicateRef =
            Arc::new(Expression::column(["part"]).eq(Scalar::String("a".to_string())));
        let scan = snapshot
            .scan_builder()
            .with_predicate(predicate)
            .with_skip_stats(true)
            .build()?;

        let mut paths = Vec::new();
        let mut metadata = scan.scan_metadata(log_store.engine(None));
        while let Some(batch) = metadata.try_next().await? {
            paths = batch.visit_scan_files(paths, |paths, file| paths.push(file.path))?;
        }
        paths.sort();

        assert_eq!(paths, ["part=a/part-a.parquet", "part=b/part-b.parquet"]);

        Ok(())
    }

    #[tokio::test]
    async fn scan_metadata_from_returns_error_for_malformed_cache() -> DeltaResult<()> {
        let table = DeltaTable::new_in_memory()
            .create()
            .with_columns([StructField::nullable("value", DataType::INTEGER)])
            .await?;
        let log_store = table.log_store();
        let snapshot = Snapshot::try_new(log_store.as_ref(), None).await?;
        let scan = snapshot.scan_builder().build()?;
        let malformed = RecordBatch::new_empty(Arc::new(arrow_schema::Schema::empty()));

        assert!(
            scan.scan_metadata_from(
                log_store.engine(None),
                snapshot.version(),
                Box::new(std::iter::once(malformed)),
                None,
            )
            .try_collect::<Vec<_>>()
            .await
            .is_err(),
            "malformed cached data must return an error"
        );
        Ok(())
    }
}

/// A configured, executable scan over a table snapshot.
///
/// Produced by [`ScanBuilder::build`]; drives log replay to enumerate the data files (and the
/// statistics materialization strategy) that satisfy the scan's schema and predicate.
#[derive(Debug)]
pub struct Scan {
    inner: Arc<KernelScan>,
    stats_materialization: FileStatsMaterialization,
    process_only: bool,
}

impl From<KernelScan> for Scan {
    fn from(inner: KernelScan) -> Self {
        Self::new(
            Arc::new(inner),
            FileStatsMaterialization::compatibility(StatsProjection::full()),
            false,
        )
    }
}

impl From<Arc<KernelScan>> for Scan {
    fn from(inner: Arc<KernelScan>) -> Self {
        Self::new(
            inner,
            FileStatsMaterialization::compatibility(StatsProjection::full()),
            false,
        )
    }
}

impl Scan {
    fn new(
        inner: Arc<KernelScan>,
        stats_materialization: FileStatsMaterialization,
        process_only: bool,
    ) -> Self {
        Self {
            inner,
            stats_materialization,
            process_only,
        }
    }

    /// Get a shared reference to the inner [`KernelScan`].
    #[cfg(feature = "datafusion")]
    pub(crate) fn inner(&self) -> &Arc<KernelScan> {
        &self.inner
    }

    /// Get the stats materialization policy attached to this scan.
    ///
    /// The policy is used when converting kernel scan rows into output rows.
    pub(crate) fn stats_materialization(&self) -> &FileStatsMaterialization {
        &self.stats_materialization
    }

    #[cfg(feature = "datafusion")]
    pub(crate) fn skips_stats(&self) -> bool {
        matches!(
            self.stats_materialization.stats_source_policy(),
            StatsSourcePolicy::None
        )
    }

    /// The table's root URL. Any relative paths returned from `scan_data` (or in a callback from
    /// [`ScanMetadata::visit_scan_files`]) must be resolved against this root to get the actual path to
    /// the file.
    ///
    /// [`ScanMetadata::visit_scan_files`]: crate::scan::ScanMetadata::visit_scan_files
    // NOTE: this is obviously included in the snapshot, just re-exposed here for convenience.
    pub fn table_root(&self) -> &Url {
        self.inner.table_root()
    }

    /// Get a shared reference to the [`Snapshot`] of this scan.
    ///
    /// [`Snapshot`]: crate::Snapshot
    pub fn snapshot(&self) -> &SnapshotRef {
        self.inner.snapshot()
    }

    /// Get a shared reference to the logical [`Schema`] of the scan (i.e. the output schema of the
    /// scan). Note that the logical schema can differ from the physical schema due to e.g.
    /// partition columns which are present in the logical schema but not in the physical schema.
    ///
    /// [`Schema`]: crate::schema::Schema
    pub fn logical_schema(&self) -> &SchemaRef {
        self.inner.logical_schema()
    }

    /// Get a shared reference to the physical [`Schema`] of the scan. This represents the schema
    /// of the underlying data files which must be read from storage.
    ///
    /// [`Schema`]: crate::schema::Schema
    pub fn physical_schema(&self) -> &SchemaRef {
        self.inner.physical_schema()
    }

    /// Get the predicate [`PredicateRef`] of the scan.
    /// Returns the predicate pushed down to the physical scan, if any was derived.
    pub fn physical_predicate(&self) -> Option<PredicateRef> {
        self.inner.physical_predicate()
    }

    /// Stream the per-file [`ScanMetadata`] for this scan, driving log replay on `engine`.
    pub fn scan_metadata(&self, engine: Arc<dyn Engine>) -> SendableScanMetadataStream {
        if self.process_only {
            return Box::pin(metadata_refusal_stream(DeltaTableError::Generic(
                "A reconciled scan requires its complete checked owned-seed route".into(),
            )));
        }
        // TODO: which capacity to choose?
        let mut builder = ReceiverStreamBuilder::<ScanMetadata>::new(100);
        let tx = builder.tx();

        let inner = self.inner.clone();
        let blocking_iter = move || {
            for res in inner.scan_metadata(engine.as_ref())? {
                if tx.blocking_send(Ok(res?)).is_err() {
                    break;
                }
            }
            Ok(())
        };

        builder.spawn_blocking(blocking_iter);
        builder.build()
    }

    #[cfg(feature = "datafusion")]
    pub(crate) fn scan_metadata_seeded_owned(
        &self,
        engine: Arc<dyn Engine>,
        materialized_files: Option<&Arc<MaterializedFiles>>,
        context: Option<Arc<dyn crate::delta_datafusion::DeltaReadContext>>,
        required: bool,
    ) -> SendableScanMetadataStream {
        let required = required || self.process_only;
        let seed = materialized_files.and_then(|files| files.full_table_seed());
        let Some(seed) = seed else {
            if required {
                return Box::pin(metadata_refusal_stream(DeltaTableError::Generic(
                    "Required reconciled seed missing; metadata replay fallback forbidden".into(),
                )));
            }
            return self.scan_metadata(engine);
        };
        // Registration precedes evaluator/channel construction and scheduling.
        // Default contexts retain their existing behavior; the process-only
        // typed route cannot queue even a single task without a real owner.
        let activity = match context.as_ref().map(|c| c.metadata_activity()).transpose() {
            Ok(activity) => activity.flatten(),
            Err(error) => return Box::pin(metadata_refusal_stream(owned_metadata_failure(error))),
        };
        if required && activity.is_none() {
            return Box::pin(metadata_refusal_stream(DeltaTableError::Generic(
                "Reconciled seed requires an owned metadata activity".into(),
            )));
        }
        let (version, data, predicate) = seed.into_parts();
        self.scan_metadata_from_inner(engine, version, Box::new(data), predicate, activity)
    }

    /// Stream [`ScanMetadata`] incrementally starting from a previously observed state.
    ///
    /// Given the data already known at `existing_version` (and the predicate used to produce it),
    /// only the log changes since that version are replayed, avoiding a full scan when refreshing
    /// an already-loaded snapshot.
    pub fn scan_metadata_from<T: Iterator<Item = RecordBatch> + Send + 'static>(
        &self,
        engine: Arc<dyn Engine>,
        existing_version: Version,
        existing_data: Box<T>,
        existing_predicate: Option<PredicateRef>,
    ) -> SendableScanMetadataStream {
        if self.process_only {
            return Box::pin(metadata_refusal_stream(DeltaTableError::Generic(
                "A reconciled scan cannot bypass its original metadata activity".into(),
            )));
        }
        self.scan_metadata_from_inner(
            engine,
            existing_version,
            existing_data,
            existing_predicate,
            #[cfg(feature = "datafusion")]
            None,
        )
    }

    fn scan_metadata_from_inner<T: Iterator<Item = RecordBatch> + Send + 'static>(
        &self,
        engine: Arc<dyn Engine>,
        existing_version: Version,
        existing_data: Box<T>,
        existing_predicate: Option<PredicateRef>,
        #[cfg(feature = "datafusion")] activity: Option<
            Box<dyn crate::delta_datafusion::DeltaMetadataActivity>,
        >,
    ) -> SendableScanMetadataStream {
        let inner = self.inner.clone();
        let snapshot = self.inner.snapshot().clone();

        // process our stored / cached data to conform to the expected input for log replay
        let evaluator = match scan_row_in_eval(&snapshot) {
            Ok(scan_row_in_eval) => scan_row_in_eval,
            Err(err) => return Box::pin(metadata_refusal_stream(err)),
        };
        // TODO: which capacity to choose?
        let mut builder = ReceiverStreamBuilder::<ScanMetadata>::new(100);
        let tx = builder.tx();
        let work = SeededReplayWork {
            inner,
            engine,
            existing_version,
            existing_data,
            existing_predicate,
            evaluator,
            tx,
            #[cfg(feature = "datafusion")]
            activity,
        };
        let scan_inner = seeded_runner(work);

        builder.spawn_blocking(scan_inner);
        builder.build()
    }
}
