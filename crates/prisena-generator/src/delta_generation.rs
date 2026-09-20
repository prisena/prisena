use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OutputFormat, WrittenTarget, writers,
};

/// Generate only Delta tables inside an already-owned staging tree. Every
/// commit records table-relative data paths, so the caller may atomically
/// rename the complete staging root without rewriting the log.
pub fn generate_delta(
    spec: &GenerationSpec,
    staging: &Path,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_delta()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Delta.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(writers::error)?;
    runtime.block_on(async {
        let mut outputs = Vec::with_capacity(spec.tables.len());
        for &table in &spec.tables {
            observer.checkpoint()?;
            let context = writers::Context {
                table,
                format: OutputFormat::Delta,
                scale: spec.scale_factor,
                format_options: &spec.format_options,
                observer,
                completed: outputs.len() as u32,
            };
            context.progress(0);
            let relative = Path::new(OutputFormat::Delta.as_str()).join(table.as_str());
            let output = staging.join(&relative);
            let row_count = writers::delta::write(&context, &output).await?;
            observer.checkpoint()?;
            let byte_count = tree_bytes(&output)?;
            outputs.push(WrittenTarget {
                table,
                format: OutputFormat::Delta,
                relative_path: relative.clone(),
                open_relative_path: relative,
                row_count,
                byte_count,
            });
            observer.update(crate::WriterProgress {
                table,
                format: OutputFormat::Delta,
                rows_written: row_count,
                completed_outputs: outputs.len() as u32,
            });
        }
        Ok(outputs)
    })
}

fn tree_bytes(path: &Path) -> Result<u64, GenerationError> {
    let metadata = fs::symlink_metadata(path).map_err(writers::error)?;
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    if !metadata.is_dir() {
        return Err(GenerationError::new(
            "writeFailed",
            "A writer produced an unsupported output member.",
        ));
    }
    fs::read_dir(path)
        .map_err(writers::error)?
        .try_fold(0_u64, |total, entry| {
            let size = tree_bytes(&entry.map_err(writers::error)?.path())?;
            total.checked_add(size).ok_or_else(|| {
                GenerationError::new(
                    "writeFailed",
                    "The output size exceeds the supported bound.",
                )
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatOptions, ScaleFactor, TpchTable};

    #[test]
    fn delta_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.iceberg.data_file_rows = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Delta],
            format_options,
        };

        assert!(spec.validate_delta().is_ok());
        assert!(spec.validate().is_err());
    }

    #[test]
    fn delta_validation_rejects_other_output_formats() {
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Parquet],
            format_options: FormatOptions::default(),
        };
        assert!(spec.validate_delta().is_err());
    }
}
