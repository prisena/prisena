//! Private spike adapter, following core's guarded native Parquet provider.
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::Session;
use datafusion::common::{DataFusionError, Result};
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
use prisena_parquet::{
    ParquetRandomAccess, ParquetSubject, parquet_arrow_schema, random_access_async_file_reader,
};

use crate::source::{InputSource, Source};
const LOCATION: &str = "bound-source.parquet";

#[derive(Clone)]
pub enum Target {
    Parquet(ParquetSubject),
    Csv(prisena_csv::CsvSubject),
    Paimon(Arc<crate::paimon_target::PaimonTarget>),
}
impl Target {
    pub async fn provider(
        self,
        source: InputSource,
    ) -> format_worker_protocol::Result<Arc<dyn TableProvider>> {
        match (self, source) {
            (Self::Parquet(subject), InputSource::File(source)) => {
                Ok(Arc::new(BoundTable::new(subject, source)?))
            }
            (Self::Csv(subject), InputSource::File(source)) => {
                crate::csv_target::table_provider(subject, source)
            }
            (Self::Paimon(subject), InputSource::Table(source)) => {
                let table = subject
                    .session
                    .queryable_with_operator(source.operator())
                    .await?;
                Ok(Arc::new(paimon_datafusion::PaimonTableProvider::try_new(
                    table,
                )?))
            }
            _ => Err("target/source capability mismatch".into()),
        }
    }
}

pub struct BoundTable {
    subject: ParquetSubject,
    source: Source,
    schema: SchemaRef,
}
impl BoundTable {
    pub fn new(subject: ParquetSubject, source: Source) -> std::result::Result<Self, String> {
        let schema = parquet_arrow_schema(&subject)?;
        Ok(Self {
            subject,
            source,
            schema,
        })
    }
}
impl fmt::Debug for BoundTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoundParquetPrototype")
    }
}
#[async_trait]
impl TableProvider for BoundTable {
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
    ) -> Result<Arc<dyn ExecutionPlan>> {
        if !filters.is_empty() {
            return Err(DataFusionError::Internal("unexpected pushed filter".into()));
        }
        let factory = Arc::new(Factory {
            subject: self.subject.clone(),
            source: self.source.clone(),
        });
        let source = Arc::new(
            ParquetSource::new(Arc::clone(&self.schema)).with_parquet_file_reader_factory(factory),
        );
        // This URL satisfies DataFusion's config lookup; the reader factory
        // below owns all actual I/O and only accepts one opaque sentinel.
        let config = FileScanConfigBuilder::new(ObjectStoreUrl::local_filesystem(), source)
            .with_file(PartitionedFile::new(LOCATION, self.source.len()))
            .with_limit(limit)
            .with_projection_indices(projection.cloned())?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}
struct Factory {
    subject: ParquetSubject,
    source: Source,
}
impl fmt::Debug for Factory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoundReaderFactory")
    }
}
impl ParquetFileReaderFactory for Factory {
    fn create_reader(
        &self,
        _partition_index: usize,
        file: PartitionedFile,
        _hint: Option<usize>,
        _metrics: &ExecutionPlanMetricsSet,
    ) -> Result<Box<dyn AsyncFileReader + Send>> {
        if file.object_meta.location.as_ref() != LOCATION
            || file.object_meta.size != self.source.len()
            || file
                .range
                .as_ref()
                .is_some_and(|range| !valid_scan_range(range.start, range.end, self.source.len()))
        {
            return Err(DataFusionError::Execution("unknown source identity".into()));
        }
        Ok(random_access_async_file_reader(
            &self.subject,
            Arc::new(self.source.clone()),
        ))
    }
}

// DataFusion may divide a large file into native scan ranges. These are
// scheduling hints for the same bound file, not new source capabilities;
// parquet-rs still obtains all actual bytes through the bounded Source.
fn valid_scan_range(start: i64, end: i64, bytes: u64) -> bool {
    start >= 0 && end > start && end as u64 <= bytes
}

#[cfg(test)]
mod tests {
    use super::valid_scan_range;

    #[test]
    fn admits_only_scan_ranges_inside_the_same_source() {
        assert!(valid_scan_range(0, 100, 100));
        assert!(valid_scan_range(40, 70, 100));
        assert!(!valid_scan_range(-1, 10, 100));
        assert!(!valid_scan_range(100, 101, 100));
        assert!(!valid_scan_range(5, 5, 100));
        assert!(!valid_scan_range(10, 5, 100));
    }
}
