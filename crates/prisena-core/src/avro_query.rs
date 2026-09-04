//! Streaming DataFusion adapter for one revision-bound Avro OCF Session.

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
use tokio_stream::wrappers::ReceiverStream;

use prisena_model::{AvroOpenBudget, CommandResult};

use crate::remote_access::{BoundS3Object, RemoteReadOperation};
use crate::remote_format_io::RemoteBlockingReader;

pub(crate) fn table_provider(
    schema: SchemaRef,
    path: std::path::PathBuf,
    policy: AvroOpenBudget,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(schema, AvroSource::Local(path), policy)
}

pub(crate) fn remote_table_provider(
    schema: SchemaRef,
    object: BoundS3Object,
    operation: RemoteReadOperation,
    policy: AvroOpenBudget,
) -> CommandResult<Arc<dyn TableProvider>> {
    provider(schema, AvroSource::Remote { object, operation }, policy)
}

fn provider(
    schema: SchemaRef,
    source: AvroSource,
    policy: AvroOpenBudget,
) -> CommandResult<Arc<dyn TableProvider>> {
    let partition: Arc<dyn PartitionStream> = Arc::new(CheckedAvroPartition {
        schema: Arc::clone(&schema),
        source,
        policy,
    });
    StreamingTable::try_new(schema, vec![partition])
        .map(|table| Arc::new(table) as Arc<dyn TableProvider>)
        .map_err(|error| error.to_string())
}

enum AvroSource {
    Local(std::path::PathBuf),
    Remote {
        object: BoundS3Object,
        operation: RemoteReadOperation,
    },
}

struct CheckedAvroPartition {
    schema: SchemaRef,
    source: AvroSource,
    policy: AvroOpenBudget,
}

impl fmt::Debug for CheckedAvroPartition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedAvroPartition")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

impl PartitionStream for CheckedAvroPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    fn execute(&self, _ctx: Arc<TaskContext>) -> SendableRecordBatchStream {
        let schema = Arc::clone(&self.schema);
        let expected = Arc::clone(&schema);
        let source = match &self.source {
            AvroSource::Local(path) => AvroSource::Local(path.clone()),
            AvroSource::Remote { object, operation } => AvroSource::Remote {
                object: object.clone(),
                operation: operation.clone(),
            },
        };
        let policy = self.policy.clone();
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || match source {
            AvroSource::Local(path) => match prisena_avro::checked_arrow_reader(&path, &policy) {
                Ok(reader) => {
                    let actual = reader.schema();
                    send_reader(reader, actual, expected, sender, None)
                }
                Err(error) => {
                    let _ = sender.blocking_send(Err(DataFusionError::Execution(error)));
                }
            },
            AvroSource::Remote { object, operation } => {
                let input =
                    RemoteBlockingReader::new(object.clone(), operation.clone(), runtime.clone());
                match prisena_avro::checked_arrow_reader_from_bufread(input, &policy) {
                    Ok(reader) => {
                        let actual = reader.schema();
                        send_reader(
                            reader,
                            actual,
                            expected,
                            sender,
                            Some((runtime, operation, object)),
                        )
                    }
                    Err(error) => {
                        let _ = sender.blocking_send(Err(DataFusionError::Execution(error)));
                    }
                }
            }
        });
        Box::pin(RecordBatchStreamAdapter::new(
            schema,
            ReceiverStream::new(receiver),
        ))
    }
}

fn send_reader<I>(
    mut reader: I,
    actual: SchemaRef,
    expected: SchemaRef,
    sender: tokio::sync::mpsc::Sender<Result<RecordBatch, DataFusionError>>,
    final_guard: Option<(
        tokio::runtime::Handle,
        crate::remote_access::RemoteReadOperation,
        BoundS3Object,
    )>,
) where
    I: Iterator<Item = Result<RecordBatch, datafusion::arrow::error::ArrowError>>,
{
    if actual != expected {
        let _ = sender.blocking_send(Err(DataFusionError::Execution(
            "The checked Avro query schema does not match the retained Session".to_owned(),
        )));
        return;
    }
    for batch in &mut reader {
        // A checked Avro decode error is terminal. Polling the decoder again
        // can neither recover the stream nor safely advance its block state.
        let failed = batch.is_err();
        if sender
            .blocking_send(
                batch.map_err(|error| DataFusionError::ArrowError(Box::new(error), None)),
            )
            .is_err()
            || failed
        {
            return;
        }
    }
    if let Some((runtime, operation, object)) = final_guard
        && let Err(error) = runtime.block_on(operation.validate_current_revision(&object))
    {
        let _ = sender.blocking_send(Err(DataFusionError::Execution(error.to_string())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::{datatypes::Schema, error::ArrowError};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn fatal_reader_error_is_forwarded_once_and_stops_polling() {
        let polls = AtomicUsize::new(0);
        let reader = std::iter::from_fn(|| {
            assert_eq!(
                polls.fetch_add(1, Ordering::Relaxed),
                0,
                "an Avro reader must not be polled after its fatal decode error"
            );
            Some(Err(ArrowError::ParseError(
                "invalid block sync marker".to_owned(),
            )))
        });
        let schema = Arc::new(Schema::empty());
        let (sender, mut receiver) = tokio::sync::mpsc::channel(2);
        send_reader(reader, Arc::clone(&schema), schema, sender, None);
        assert_eq!(polls.load(Ordering::Relaxed), 1);
        assert!(
            receiver
                .blocking_recv()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("invalid block sync marker")
        );
        assert!(
            receiver.blocking_recv().is_none(),
            "error forwarding must close the stream"
        );
    }
}
