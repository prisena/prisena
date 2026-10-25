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

use std::alloc::Layout;
use std::any::Any;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use datafusion::arrow::array::RecordBatch;
use datafusion::arrow::datatypes::SchemaRef as ArrowSchemaRef;
use datafusion::common::Statistics;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::datasource::source::DataSource;
use datafusion::error::Result;
use datafusion::execution::{SendableRecordBatchStream, TaskContext};
use datafusion::physical_expr::projection::ProjectionExprs;
use datafusion::physical_expr::{EquivalenceProperties, PhysicalExpr};
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::{DisplayFormatType, Partitioning};
use datafusion::prelude::Expr;
use futures::{Stream, TryStreamExt};
use iceberg::expr::Predicate;
use iceberg::table::Table;

use super::predicate::convert_filters_to_predicate;
use super::{QueryMetadataReaderFactory, QueryScanStream, QueryScanStreamFactory};
use crate::to_datafusion_error;

/// Manages the scanning process of an Iceberg [`Table`], encapsulating the
/// necessary details and computed properties required for execution planning.
#[derive(Debug, Clone)]
pub struct IcebergDataSource {
    /// A table in the catalog.
    table: Table,
    /// Snapshot of the table to scan.
    snapshot_id: Option<i64>,
    /// Schema returned by this data source after projection.
    schema: ArrowSchemaRef,
    /// Projection column names in the output schema.
    projection: Vec<String>,
    /// Filter to apply to the table scan
    predicate: Option<Predicate>,
    /// Optional limit on the number of rows to return
    fetch: Option<usize>,
    metadata_reader_factory: Option<Arc<dyn QueryMetadataReaderFactory>>,
    scan_stream: Option<Arc<dyn QueryScanStream>>,
}

impl IcebergDataSource {
    /// Starts building a source that scans `table` and returns the columns of
    /// `schema`, all of them unless [`IcebergDataSourceBuilder::with_projection`]
    /// selects some. Columns are read from Iceberg by name.
    pub fn builder(table: Table, schema: ArrowSchemaRef) -> IcebergDataSourceBuilder {
        IcebergDataSourceBuilder {
            table,
            schema,
            projection: None,
            snapshot_id: None,
            predicate: None,
            fetch: None,
            metadata_reader_factory: None,
            scan_stream_factory: None,
        }
    }

    pub fn table(&self) -> &Table {
        &self.table
    }

    pub fn snapshot_id(&self) -> Option<i64> {
        self.snapshot_id
    }

    pub fn schema(&self) -> ArrowSchemaRef {
        self.schema.clone()
    }

    pub fn projection(&self) -> &[String] {
        &self.projection
    }

    pub fn predicate(&self) -> Option<&Predicate> {
        self.predicate.as_ref()
    }

    pub fn fetch(&self) -> Option<usize> {
        self.fetch
    }
}

/// Builds an [`IcebergDataSource`]. Created by [`IcebergDataSource::builder`].
///
/// A table provider passes the table's schema and selects columns with
/// [`Self::with_projection`]. To rebuild a source, such as in another process,
/// pass its [`IcebergDataSource::schema`], which is already projected, and no
/// projection.
#[derive(Debug, Clone)]
pub struct IcebergDataSourceBuilder {
    table: Table,
    schema: ArrowSchemaRef,
    projection: Option<Vec<usize>>,
    snapshot_id: Option<i64>,
    predicate: Option<Predicate>,
    fetch: Option<usize>,
    metadata_reader_factory: Option<Arc<dyn QueryMetadataReaderFactory>>,
    scan_stream_factory: Option<Arc<dyn QueryScanStreamFactory>>,
}

impl IcebergDataSourceBuilder {
    /// Bind metadata on every actual physical open using the executing task.
    pub fn with_metadata_reader_factory(
        mut self,
        factory: Option<Arc<dyn QueryMetadataReaderFactory>>,
    ) -> Self {
        self.metadata_reader_factory = factory;
        self
    }

    /// Use an admitted stream in this original DataSourceExec on actual open.
    /// Default sources retain the stock Iceberg execution route.
    pub fn with_scan_stream_factory(
        mut self,
        factory: Option<Arc<dyn QueryScanStreamFactory>>,
    ) -> Self {
        self.scan_stream_factory = factory;
        self
    }

    /// Returns only the columns of the schema at these indices, or all of them
    /// if `None` (the default). Indices are into the schema passed to
    /// [`IcebergDataSource::builder`].
    pub fn with_projection(mut self, projection: Option<&Vec<usize>>) -> Self {
        self.projection = projection.cloned();
        self
    }

    /// Scans this snapshot, or the table's current one if `None` (the default).
    pub fn with_snapshot_id(mut self, snapshot_id: Option<i64>) -> Self {
        self.snapshot_id = snapshot_id;
        self
    }

    /// Filters the scan with `predicate`, or not at all if `None` (the default).
    pub fn with_predicate(mut self, predicate: Option<Predicate>) -> Self {
        self.predicate = predicate;
        self
    }

    /// Filters the scan with the parts of `filters` that convert to an Iceberg
    /// predicate. The rest are dropped, so the scan may return rows that
    /// `filters` reject.
    pub fn with_filters(self, filters: &[Expr]) -> Self {
        self.with_predicate(convert_filters_to_predicate(filters))
    }

    /// Stops after `fetch` rows, or reads every row if `None` (the default).
    pub fn with_fetch(mut self, fetch: Option<usize>) -> Self {
        self.fetch = fetch;
        self
    }

    /// Builds the source, which reads the columns of its projected schema by name.
    ///
    /// # Errors
    ///
    /// Returns an error if the projection is out of bounds for the schema.
    pub fn build(self) -> Result<IcebergDataSource> {
        let schema = match &self.projection {
            None => self.schema,
            Some(projection) => Arc::new(self.schema.project(projection)?),
        };
        let projection = schema
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect();
        let scan_stream = self
            .scan_stream_factory
            .map(|factory| factory.for_scan_schema(&schema))
            .transpose()?;
        Ok(IcebergDataSource {
            table: self.table,
            snapshot_id: self.snapshot_id,
            schema,
            projection,
            predicate: self.predicate,
            fetch: self.fetch,
            metadata_reader_factory: self.metadata_reader_factory,
            scan_stream,
        })
    }
}

impl DataSource for IcebergDataSource {
    fn apply_expressions(
        &self,
        _f: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }

    fn open(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> Result<SendableRecordBatchStream> {
        let metadata_reader = self
            .metadata_reader_factory
            .as_ref()
            .map(|factory| factory.for_task(&context))
            .transpose()?;
        let stream = if let Some(factory) = &self.scan_stream {
            let metrics = factory.metrics();
            futures::future::Either::Left(factory.open(
                self,
                partition,
                context,
                &metrics,
                metadata_reader,
            )?)
        } else {
            let fut = get_batch_stream(
                self.table.clone(),
                self.snapshot_id,
                Some(self.projection.clone()),
                self.predicate.clone(),
                metadata_reader,
            );
            futures::future::Either::Right(futures::stream::once(fut).try_flatten())
        };

        // Native explicit wrappers own their source stream and schema; they
        // are separately paid on original P before either actual Box. Defaults
        // retain the former native-free path and constructor semantics.
        if let Some(factory) = &self.scan_stream {
            let adapter = Layout::new::<RecordBatchStreamAdapter<OwnedOpenStream>>();
            let (limited, owner): (Pin<Box<dyn Stream<Item = Result<RecordBatch>> + Send>>, _) =
                if let Some(limit) = self.fetch {
                    let stream = limited_stream(stream, limit);
                    let owner =
                        factory.before_open_wrappers(Layout::for_value(&stream), adapter)?;
                    (Box::pin(stream), owner)
                } else {
                    let owner =
                        factory.before_open_wrappers(Layout::for_value(&stream), adapter)?;
                    (Box::pin(stream), owner)
                };
            return Ok(Box::pin(RecordBatchStreamAdapter::new(
                self.schema.clone(),
                OwnedOpenStream {
                    inner: limited,
                    _owner: owner,
                },
            )));
        }
        let limited: Pin<Box<dyn Stream<Item = Result<RecordBatch>> + Send>> =
            if let Some(limit) = self.fetch {
                Box::pin(limited_stream(stream, limit))
            } else {
                Box::pin(stream)
            };
        Ok(Box::pin(RecordBatchStreamAdapter::new(
            self.schema.clone(),
            limited,
        )))
    }

    fn metrics(&self) -> ExecutionPlanMetricsSet {
        self.scan_stream
            .as_ref()
            .map_or_else(ExecutionPlanMetricsSet::new, |factory| factory.metrics())
    }

    fn fmt_as(&self, _t: DisplayFormatType, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "format=iceberg",)?;
        write!(f, ", projection=[{}]", self.projection.join(", "))?;
        if let Some(predicate) = &self.predicate {
            write!(f, ", predicate={predicate}")?;
        }
        if let Some(fetch) = self.fetch {
            write!(f, ", fetch={fetch}")?;
        }
        Ok(())
    }

    fn output_partitioning(&self) -> Partitioning {
        Partitioning::UnknownPartitioning(1)
    }

    fn eq_properties(&self) -> EquivalenceProperties {
        EquivalenceProperties::new(self.schema.clone())
    }

    fn partition_statistics(&self, _partition: Option<usize>) -> Result<Arc<Statistics>> {
        Ok(Arc::new(Statistics::new_unknown(&self.schema)))
    }

    fn with_fetch(&self, fetch: Option<usize>) -> Option<Arc<dyn DataSource>> {
        // Native checked streams keep source-owned clones behind their prior
        // original-P scan/open callbacks. Returning None preserves semantics:
        // the engine retains its Limit operator instead of an unpaid deep
        // Table/projection clone. Default sources retain the original route.
        if self.scan_stream.is_some() {
            return None;
        }
        let mut source = self.clone();
        source.fetch = fetch;
        Some(Arc::new(source))
    }

    fn fetch(&self) -> Option<usize> {
        self.fetch
    }

    fn try_swapping_with_projection(
        &self,
        _projection: &ProjectionExprs,
    ) -> Result<Option<Arc<dyn DataSource>>> {
        Ok(None)
    }
}

// The complete native wrapper drops its real stream/schema payload before
// its returned original-P owner. It adds no task, runtime or execution plan.
struct OwnedOpenStream {
    inner: Pin<Box<dyn Stream<Item = Result<RecordBatch>> + Send>>,
    _owner: Option<Arc<dyn Any + Send + Sync>>,
}
impl Stream for OwnedOpenStream {
    type Item = Result<RecordBatch>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}
// Exactly the existing official fetch rule, shared by default and opt-in.
fn limited_stream<S: Stream<Item = Result<RecordBatch>>>(
    stream: S,
    limit: usize,
) -> impl Stream<Item = Result<RecordBatch>> {
    let mut remaining = limit;
    stream.try_filter_map(move |batch| {
        futures::future::ready(if remaining == 0 {
            Ok(None)
        } else if batch.num_rows() <= remaining {
            remaining -= batch.num_rows();
            Ok(Some(batch))
        } else {
            let limited_batch = batch.slice(0, remaining);
            remaining = 0;
            Ok(Some(limited_batch))
        })
    })
}

/// Asynchronously retrieves a stream of [`RecordBatch`] instances
/// from a given table.
///
/// This function initializes a [`TableScan`], builds it,
/// and then converts it into a stream of Arrow [`RecordBatch`]es.
async fn get_batch_stream(
    table: Table,
    snapshot_id: Option<i64>,
    column_names: Option<Vec<String>>,
    predicate: Option<Predicate>,
    metadata_reader: Option<Arc<dyn iceberg::scan::ScanMetadataReader>>,
) -> Result<Pin<Box<dyn Stream<Item = Result<RecordBatch>> + Send>>> {
    let scan_builder = match snapshot_id {
        Some(snapshot_id) => table.scan().snapshot_id(snapshot_id),
        None => table.scan(),
    };

    let mut scan_builder = match column_names {
        Some(column_names) => scan_builder.select(column_names),
        None => scan_builder.select_all(),
    };
    if let Some(predicate) = predicate {
        scan_builder = scan_builder.with_filter(predicate);
    }
    // Checked-reader failures keep their owning typed cause through DataFusion.
    // Keep the legacy error encoding exactly unchanged for the default route.
    let map_error: fn(iceberg::Error) -> datafusion::error::DataFusionError =
        if let Some(reader) = metadata_reader {
            scan_builder = scan_builder.with_metadata_reader(reader);
            |error| datafusion::error::DataFusionError::External(Box::new(error))
        } else {
            to_datafusion_error
        };
    let table_scan = scan_builder.build().map_err(map_error)?;

    let stream = table_scan
        .to_arrow()
        .await
        .map_err(map_error)?
        .map_err(map_error);
    Ok(Box::pin(stream))
}
