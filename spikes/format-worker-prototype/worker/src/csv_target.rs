//! The second format in the same worker, using Prisena's fixed CSV contract.
use std::fmt;
use std::io::Read;
use std::sync::Arc;

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::TableProvider;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::common::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::stream::RecordBatchReceiverStream;
use datafusion::physical_plan::streaming::PartitionStream;
use format_worker_protocol::{ExperimentLimits, Result};
use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
use prisena_csv::CsvSubject;
use prisena_model::OpenBudgetPolicy;
use prisena_parquet::ParquetRandomAccess;

use crate::source::Source;

pub fn open(source: &Source, limits: ExperimentLimits) -> Result<CsvSubject> {
    let mut policy = OpenBudgetPolicy::default().csv;
    policy.header_fields = 256;
    // The multi-GB preset applies to the Parquet experiment only. CSV keeps
    // its existing 24 MiB complete-scan admission and all-Utf8 interpretation.
    let capture = CaptureRuntime::new(
        "prototype-csv-standard-v1",
        CaptureLimits {
            retained_bytes: policy.subject_retained_bytes,
            accounted_high_water_bytes: policy.subject_retained_bytes * 2,
            metadata_source_read_bytes: policy.source_bytes,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: limits.operation_timeout_secs * 1000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )?;
    let mut prefix_reader = source.blocking_reader(0);
    let mut prefix = [0u8; 4];
    let count = prefix_reader.read(&mut prefix)?;
    let (offset, bom) = prisena_csv::csv_bom(&prefix[..count])?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let staged = runtime.block_on(prisena_csv::stage_csv_reader(
        source.blocking_reader(offset),
        source.len(),
        bom,
        &policy,
        &capture,
    ))?;
    drop(runtime);
    capture
        .reserve(
            ResourceDelta::default()
                .retained_bytes(staged.retained_audit.retained_bytes)
                .witnessed_subjects(1),
        )?
        .commit()?;
    capture.seal(staged.retained_audit)?;
    source.validate_file()?;
    Ok(staged.subject)
}

pub fn table_provider(subject: CsvSubject, source: Source) -> Result<Arc<dyn TableProvider>> {
    let schema = subject.schema();
    let partition: Arc<dyn PartitionStream> = Arc::new(CsvPartition {
        schema: Arc::clone(&schema),
        subject,
        source,
    });
    Ok(Arc::new(StreamingTable::try_new(schema, vec![partition])?))
}
struct CsvPartition {
    schema: SchemaRef,
    subject: CsvSubject,
    source: Source,
}
impl fmt::Debug for CsvPartition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoundCsvStandardV1")
    }
}
impl PartitionStream for CsvPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }
    fn execute(&self, _: Arc<TaskContext>) -> SendableRecordBatchStream {
        let source = self.source.clone();
        let subject = self.subject.clone();
        let mut stream = RecordBatchReceiverStream::builder(Arc::clone(&self.schema), 2);
        let sender = stream.tx();
        stream.spawn_blocking(move || {
            let offset = u64::from(subject.overview().bom == "present") * 3;
            let reader = prisena_csv::checked_arrow_reader_from_read(
                Box::new(source.blocking_reader(offset)),
                &subject,
                1024,
            )
            .map_err(DataFusionError::Execution)?;
            for batch in reader {
                if sender
                    .blocking_send(batch.map_err(DataFusionError::Execution))
                    .is_err()
                {
                    return Ok(());
                }
            }
            source
                .validate_file()
                .map_err(|error| DataFusionError::Execution(error.to_string()))?;
            Ok(())
        });
        stream.build()
    }
}
