//! Streaming DataFusion adapter for one revision-bound ORC Session.

use std::fmt;
use std::sync::Arc;

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::TableProvider;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::common::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::streaming::PartitionStream;
use futures_util::stream::BoxStream;
use futures_util::{StreamExt, TryStreamExt};

use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_model::CommandResult;
use prisena_orc::{LocalOrcInput, OrcSubject, checked_arrow_reader};

use crate::remote_access::{BoundS3Object, RemoteReadOperation};
use crate::remote_format_io::RemoteRangeInput;

pub(crate) fn table_provider(
    schema: SchemaRef,
    subject: OrcSubject,
    path: std::path::PathBuf,
    limits: CaptureLimits,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(schema, subject, OrcPartitionSource::Local(path), limits)
}

pub(crate) fn remote_table_provider(
    schema: SchemaRef,
    subject: OrcSubject,
    object: BoundS3Object,
    operation: RemoteReadOperation,
    limits: CaptureLimits,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(
        schema,
        subject,
        OrcPartitionSource::Remote { object, operation },
        limits,
    )
}

fn provider(
    schema: SchemaRef,
    subject: OrcSubject,
    source: OrcPartitionSource,
    limits: CaptureLimits,
) -> CommandResult<Arc<dyn TableProvider>> {
    let partition: Arc<dyn PartitionStream> = Arc::new(CheckedOrcPartition {
        schema: Arc::clone(&schema),
        subject,
        source,
        limits,
    });
    StreamingTable::try_new(schema, vec![partition])
        .map(|table| Arc::new(table) as Arc<dyn TableProvider>)
        .map_err(|error| error.to_string())
}

enum OrcPartitionSource {
    Local(std::path::PathBuf),
    Remote {
        object: BoundS3Object,
        operation: RemoteReadOperation,
    },
}

struct CheckedOrcPartition {
    schema: SchemaRef,
    subject: OrcSubject,
    source: OrcPartitionSource,
    limits: CaptureLimits,
}

impl fmt::Debug for CheckedOrcPartition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedOrcPartition")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

impl PartitionStream for CheckedOrcPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    fn execute(&self, _ctx: Arc<TaskContext>) -> SendableRecordBatchStream {
        let schema = Arc::clone(&self.schema);
        let expected_schema = Arc::clone(&schema);
        let subject = self.subject.clone();
        let limits = self.limits.clone();
        let source = match &self.source {
            OrcPartitionSource::Local(path) => OrcPartitionSource::Local(path.clone()),
            OrcPartitionSource::Remote { object, operation } => OrcPartitionSource::Remote {
                object: object.clone(),
                operation: operation.clone(),
            },
        };
        let initialized = futures_util::stream::once(async move {
            let runtime = CaptureRuntime::new("orc-query-v1", limits).map_err(|error| {
                DataFusionError::Execution(format!("Could not start ORC query budget: {error}"))
            })?;
            let stream: BoxStream<'static, Result<RecordBatch, DataFusionError>> = match source {
                OrcPartitionSource::Local(path) => {
                    let file = tokio::fs::File::open(path).await.map_err(|error| {
                        DataFusionError::Execution(format!(
                            "Could not open bound ORC source: {error}"
                        ))
                    })?;
                    let reader = checked_arrow_reader(&subject, LocalOrcInput::new(file), runtime)
                        .await
                        .map_err(DataFusionError::Execution)?;
                    if reader.schema() != expected_schema {
                        return Err(DataFusionError::Execution(
                            "The checked ORC query schema does not match the retained Session"
                                .to_owned(),
                        ));
                    }
                    Box::pin(reader.map(|batch| {
                        batch.map_err(|error| DataFusionError::External(Box::new(error)))
                    }))
                }
                OrcPartitionSource::Remote { object, operation } => {
                    let mut reader = checked_arrow_reader(
                        &subject,
                        RemoteRangeInput::new(object.clone(), operation.clone()),
                        runtime,
                    )
                    .await
                    .map_err(DataFusionError::Execution)?;
                    if reader.schema() != expected_schema {
                        return Err(DataFusionError::Execution(
                            "The checked ORC query schema does not match the retained Session"
                                .to_owned(),
                        ));
                    }
                    Box::pin(async_stream::try_stream! {
                        while let Some(batch) = reader.next().await {
                            yield batch.map_err(|error| {
                                DataFusionError::External(Box::new(error))
                            })?;
                        }
                        operation
                            .validate_current_revision(&object)
                            .await
                            .map_err(|error| DataFusionError::Execution(error.to_string()))?;
                    })
                }
            };
            Ok::<_, DataFusionError>(stream)
        });
        Box::pin(RecordBatchStreamAdapter::new(
            schema,
            initialized.try_flatten(),
        ))
    }
}
