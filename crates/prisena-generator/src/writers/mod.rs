#[cfg(feature = "all-writers")]
pub(crate) mod avro;
#[cfg(feature = "all-writers")]
mod child;
#[cfg(feature = "all-writers")]
pub(crate) mod csv;
#[cfg(feature = "all-writers")]
pub(crate) mod delta;
#[cfg(feature = "all-writers")]
pub(crate) mod iceberg;
#[cfg(feature = "all-writers")]
pub(crate) mod java;
#[cfg(feature = "all-writers")]
pub(crate) mod orc;
#[cfg(feature = "all-writers")]
pub(crate) mod paimon;
#[cfg(feature = "parquet-writer")]
pub(crate) mod parquet;

use crate::{
    FormatOptions, GenerationError, GenerationObserver, OutputFormat, ParquetOptions, ScaleFactor,
    TpchTable, WriterProgress,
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
