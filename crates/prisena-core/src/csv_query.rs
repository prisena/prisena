//! Streaming DataFusion adapter for one `csv-standard-v1` Session.

use std::fmt;
use std::sync::Arc;

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::TableProvider;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::common::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::streaming::PartitionStream;
use tokio_stream::wrappers::ReceiverStream;

use prisena_csv::CsvSubject;
use prisena_model::CommandResult;

use crate::remote_access::{BoundS3Object, RemoteReadOperation};
use crate::remote_format_io::RemoteBlockingReader;

pub(crate) fn table_provider(
    subject: CsvSubject,
    path: std::path::PathBuf,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(subject, CsvSource::Local(path))
}

pub(crate) fn remote_table_provider(
    subject: CsvSubject,
    object: BoundS3Object,
    operation: RemoteReadOperation,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(subject, CsvSource::Remote { object, operation })
}

fn provider(subject: CsvSubject, source: CsvSource) -> CommandResult<Arc<dyn TableProvider>> {
    let schema = subject.schema();
    let partition: Arc<dyn PartitionStream> = Arc::new(CsvPartition {
        schema: Arc::clone(&schema),
        subject,
        source,
    });
    StreamingTable::try_new(schema, vec![partition])
        .map(|table| Arc::new(table) as Arc<dyn TableProvider>)
        .map_err(|error| error.to_string())
}

enum CsvSource {
    Local(std::path::PathBuf),
    Remote {
        object: BoundS3Object,
        operation: RemoteReadOperation,
    },
}

struct CsvPartition {
    schema: SchemaRef,
    subject: CsvSubject,
    source: CsvSource,
}

impl fmt::Debug for CsvPartition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CsvStandardV1Partition")
            .finish_non_exhaustive()
    }
}

impl PartitionStream for CsvPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    fn execute(&self, _ctx: Arc<TaskContext>) -> SendableRecordBatchStream {
        let schema = Arc::clone(&self.schema);
        let source = match &self.source {
            CsvSource::Local(path) => CsvSource::Local(path.clone()),
            CsvSource::Remote { object, operation } => CsvSource::Remote {
                object: object.clone(),
                operation: operation.clone(),
            },
        };
        let subject = self.subject.clone();
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let (reader, final_guard) = match source {
                CsvSource::Local(path) => {
                    match prisena_csv::checked_arrow_reader(&path, &subject, 1024) {
                        Ok(reader) => (reader, None),
                        Err(error) => {
                            let _ = sender.blocking_send(Err(DataFusionError::Execution(error)));
                            return;
                        }
                    }
                }
                CsvSource::Remote { object, operation } => {
                    let offset = u64::from(subject.overview().bom == "present") * 3;
                    let input = RemoteBlockingReader::new(
                        object.clone(),
                        operation.clone(),
                        runtime.clone(),
                    )
                    .with_offset(offset);
                    match prisena_csv::checked_arrow_reader_from_read(
                        Box::new(input),
                        &subject,
                        1024,
                    ) {
                        Ok(reader) => (reader, Some((operation, object))),
                        Err(error) => {
                            let _ = sender.blocking_send(Err(DataFusionError::Execution(error)));
                            return;
                        }
                    }
                }
            };
            for batch in reader {
                if sender
                    .blocking_send(batch.map_err(DataFusionError::Execution))
                    .is_err()
                {
                    return;
                }
            }
            if let Some((operation, object)) = final_guard
                && let Err(error) = runtime.block_on(operation.validate_current_revision(&object))
            {
                let _ = sender.blocking_send(Err(DataFusionError::Execution(error.to_string())));
            }
        });
        Box::pin(RecordBatchStreamAdapter::new(
            schema,
            ReceiverStream::new(receiver),
        ))
    }
}
