//! DataFusion registration for one revision-bound remote Parquet Session.
//!
//! This adapter deliberately exposes neither the S3 object store nor its
//! credential provider to DataFusion. The engine sees one opaque virtual file,
//! and every reader it creates is validated against that identity before being
//! backed by the Session's shared, purpose-budgeted random-read operation.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::Session;
use datafusion::common::{DataFusionError, Result as DataFusionResult};
use datafusion::datasource::listing::PartitionedFile;
use datafusion::datasource::object_store::ObjectStoreUrl;
use datafusion::datasource::physical_plan::{
    FileScanConfigBuilder, ParquetFileReaderFactory, ParquetSource,
};
use datafusion::datasource::source::DataSourceExec;
use datafusion::datasource::{TableProvider, TableType};
use datafusion::logical_expr::Expr;
use datafusion::parquet::arrow::async_reader::AsyncFileReader;
use datafusion::physical_plan::ExecutionPlan;
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;

use prisena_model::CommandResult;
use prisena_parquet::{ParquetSubject, parquet_arrow_schema, random_access_async_file_reader};

use crate::remote_access::{BoundS3Object, RemoteReadOperation};

const BOUND_FILE_LOCATION: &str = "prisena-bound-remote.parquet";

pub(crate) fn table_provider(
    subject: ParquetSubject,
    object: BoundS3Object,
    operation: RemoteReadOperation,
) -> CommandResult<Arc<dyn TableProvider>> {
    let schema = parquet_arrow_schema(&subject)?;
    Ok(Arc::new(GuardedRemoteParquetTable {
        schema,
        subject,
        object,
        operation,
    }))
}

struct GuardedRemoteParquetTable {
    schema: SchemaRef,
    subject: ParquetSubject,
    object: BoundS3Object,
    operation: RemoteReadOperation,
}

impl fmt::Debug for GuardedRemoteParquetTable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GuardedRemoteParquetTable")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for GuardedRemoteParquetTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        _state: &dyn Session,
        projection: Option<&Vec<usize>>,
        filters: &[Expr],
        limit: Option<usize>,
    ) -> DataFusionResult<Arc<dyn ExecutionPlan>> {
        if !filters.is_empty() {
            return Err(DataFusionError::Internal(
                "Prisena's guarded remote Parquet provider does not accept pushed filters"
                    .to_owned(),
            ));
        }

        let factory = Arc::new(GuardedParquetFileReaderFactory {
            subject: self.subject.clone(),
            object: self.object.clone(),
            operation: self.operation.clone(),
        });
        let source = Arc::new(
            ParquetSource::new(Arc::clone(&self.schema)).with_parquet_file_reader_factory(factory),
        );
        // The local-filesystem URL only satisfies DataFusion's generic
        // FileScanConfig lookup. The factory below owns every actual read and
        // rejects any file identity except this opaque sentinel.
        let config = FileScanConfigBuilder::new(ObjectStoreUrl::local_filesystem(), source)
            .with_file(PartitionedFile::new(BOUND_FILE_LOCATION, self.object.len()))
            .with_limit(limit)
            .with_projection_indices(projection.cloned())?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}

struct GuardedParquetFileReaderFactory {
    subject: ParquetSubject,
    object: BoundS3Object,
    operation: RemoteReadOperation,
}

impl fmt::Debug for GuardedParquetFileReaderFactory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GuardedParquetFileReaderFactory")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

impl ParquetFileReaderFactory for GuardedParquetFileReaderFactory {
    fn create_reader(
        &self,
        _partition_index: usize,
        partitioned_file: PartitionedFile,
        _metadata_size_hint: Option<usize>,
        _metrics: &ExecutionPlanMetricsSet,
    ) -> DataFusionResult<Box<dyn AsyncFileReader + Send>> {
        let meta = &partitioned_file.object_meta;
        if meta.location.as_ref() != BOUND_FILE_LOCATION
            || meta.size != self.object.len()
            || partitioned_file.range.is_some()
        {
            return Err(DataFusionError::Execution(
                "Guarded remote Parquet reader rejected an unexpected file identity".to_owned(),
            ));
        }
        let reader = self
            .operation
            .parquet_reader(&self.object)
            .map_err(|error| DataFusionError::Execution(error.to_string()))?;
        Ok(random_access_async_file_reader(
            &self.subject,
            Arc::new(reader),
        ))
    }
}
