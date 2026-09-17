use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OutputFormat, WrittenTarget, writers,
};

/// Generate only standalone Avro OCF targets inside an already-owned staging
/// tree. This entry point keeps the isolated Avro Worker free of every helper
/// and writer owned by the other seven formats.
pub fn generate_avro(
    spec: &GenerationSpec,
    staging: &Path,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_avro()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Avro.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let mut outputs = Vec::with_capacity(spec.tables.len());
    for &table in &spec.tables {
        observer.checkpoint()?;
        let context = writers::Context {
            table,
            format: OutputFormat::Avro,
            scale: spec.scale_factor,
            format_options: &spec.format_options,
            observer,
            completed: outputs.len() as u32,
        };
        context.progress(0);
        let relative =
            Path::new(OutputFormat::Avro.as_str()).join(format!("{}.avro", table.as_str()));
        let output = staging.join(&relative);
        let row_count = writers::avro::write(&context, &output)?;
        observer.checkpoint()?;
        let byte_count = fs::symlink_metadata(&output).map_err(writers::error)?.len();
        outputs.push(WrittenTarget {
            table,
            format: OutputFormat::Avro,
            relative_path: relative.clone(),
            open_relative_path: relative,
            row_count,
            byte_count,
        });
        observer.update(crate::WriterProgress {
            table,
            format: OutputFormat::Avro,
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
    fn avro_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.orc.compression = OrcCompression::Zlib;
        format_options.orc.stripe_mib = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Avro],
            format_options,
        };

        assert!(spec.validate_avro().is_ok());
        assert!(spec.validate().is_err());
    }
}
