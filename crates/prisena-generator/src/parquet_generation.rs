use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OutputFormat, WrittenTarget, writers,
};

/// Generate only standalone Parquet targets inside an already-owned staging
/// tree. This entry point keeps the isolated Parquet Worker free of every
/// unrelated table/file writer dependency.
pub fn generate_parquet(
    spec: &GenerationSpec,
    staging: &Path,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_parquet()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Parquet.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let mut outputs = Vec::with_capacity(spec.tables.len());
    for &table in &spec.tables {
        observer.checkpoint()?;
        let context = writers::Context {
            table,
            format: OutputFormat::Parquet,
            scale: spec.scale_factor,
            format_options: &spec.format_options,
            observer,
            completed: outputs.len() as u32,
        };
        context.progress(0);
        let relative =
            Path::new(OutputFormat::Parquet.as_str()).join(format!("{}.parquet", table.as_str()));
        let output = staging.join(&relative);
        let row_count = writers::parquet::write(&context, &output, false)?;
        observer.checkpoint()?;
        let byte_count = fs::symlink_metadata(&output).map_err(writers::error)?.len();
        outputs.push(WrittenTarget {
            table,
            format: OutputFormat::Parquet,
            relative_path: relative.clone(),
            open_relative_path: relative,
            row_count,
            byte_count,
        });
        observer.update(crate::WriterProgress {
            table,
            format: OutputFormat::Parquet,
            rows_written: row_count,
            completed_outputs: outputs.len() as u32,
        });
    }
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatOptions, OrcCompression, ScaleFactor, TpchTable};

    #[test]
    fn parquet_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.orc.compression = OrcCompression::Zlib;
        format_options.orc.stripe_mib = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Parquet],
            format_options,
        };

        assert!(spec.validate_parquet().is_ok());
        assert!(spec.validate().is_err());
    }
}
