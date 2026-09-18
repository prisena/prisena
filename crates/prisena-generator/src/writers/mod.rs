#[cfg(feature = "avro-writer")]
pub(crate) mod avro;
#[cfg(any(
    feature = "all-writers",
    feature = "orc-writer",
    feature = "hudi-writer"
))]
mod child;
#[cfg(feature = "csv-writer")]
pub(crate) mod csv;
#[cfg(any(feature = "all-writers", feature = "delta-writer"))]
pub(crate) mod delta;
#[cfg(any(feature = "all-writers", feature = "iceberg-writer"))]
pub(crate) mod iceberg;
#[cfg(any(feature = "all-writers", feature = "hudi-writer"))]
pub(crate) mod java;
#[cfg(any(feature = "all-writers", feature = "orc-writer"))]
pub(crate) mod orc;
#[cfg(any(feature = "all-writers", feature = "paimon-writer"))]
pub(crate) mod paimon;
#[cfg(feature = "parquet-writer")]
pub(crate) mod parquet;

#[cfg(feature = "parquet-writer")]
use crate::ParquetOptions;
use crate::{
    FormatOptions, GenerationError, GenerationObserver, OutputFormat, ScaleFactor, TpchTable,
    WriterProgress,
};

pub(crate) struct Context<'a> {
    pub table: TpchTable,
    pub format: OutputFormat,
    pub scale: ScaleFactor,
    pub format_options: &'a FormatOptions,
    pub observer: &'a dyn GenerationObserver,
    pub completed: u32,
}
impl Context<'_> {
    #[cfg(feature = "parquet-writer")]
    pub fn parquet_options(&self) -> &ParquetOptions {
        match self.format {
            OutputFormat::Parquet => &self.format_options.parquet,
            OutputFormat::Iceberg => &self.format_options.iceberg.parquet,
            OutputFormat::Delta => &self.format_options.delta.parquet,
            _ => unreachable!("Parquet options are selected only by Parquet-backed writers"),
        }
    }
    pub fn progress(&self, rows: u64) {
        self.observer.update(WriterProgress {
            table: self.table,
            format: self.format,
            rows_written: rows,
            completed_outputs: self.completed,
        });
    }
    pub fn checkpoint(&self) -> Result<(), GenerationError> {
        self.observer.checkpoint()
    }
}
pub(crate) fn error(error: impl std::fmt::Display) -> GenerationError {
    GenerationError::new("writeFailed", error.to_string())
}
