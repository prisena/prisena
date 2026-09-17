use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OutputFormat, WrittenTarget, writers,
};

/// Generate only standalone CSV targets inside an already-owned staging tree.
/// The fixed comma delimiter and required Header remain part of
/// `csv-standard-v1`; the request controls only its admitted newline and quote
/// options.
pub fn generate_csv(
    spec: &GenerationSpec,
    staging: &Path,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_csv()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Csv.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let mut outputs = Vec::with_capacity(spec.tables.len());
    for &table in &spec.tables {
        observer.checkpoint()?;
        let context = writers::Context {
            table,
            format: OutputFormat::Csv,
            scale: spec.scale_factor,
            format_options: &spec.format_options,
            observer,
            completed: outputs.len() as u32,
        };
        context.progress(0);
        let relative =
            Path::new(OutputFormat::Csv.as_str()).join(format!("{}.csv", table.as_str()));
        let output = staging.join(&relative);
        let row_count = writers::csv::write(&context, &output)?;
        observer.checkpoint()?;
        let byte_count = fs::symlink_metadata(&output).map_err(writers::error)?.len();
        outputs.push(WrittenTarget {
            table,
            format: OutputFormat::Csv,
            relative_path: relative.clone(),
            open_relative_path: relative,
            row_count,
            byte_count,
        });
        observer.update(crate::WriterProgress {
            table,
            format: OutputFormat::Csv,
            rows_written: row_count,
            completed_outputs: outputs.len() as u32,
        });
    }
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use crate::{
        FormatOptions, GenerationSpec, OrcCompression, OutputFormat, ScaleFactor, TpchTable,
    };

    #[test]
    fn csv_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.orc.compression = OrcCompression::Zlib;
        format_options.orc.stripe_mib = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Csv],
            format_options,
        };

        assert!(spec.validate_csv().is_ok());
        assert!(spec.validate().is_err());
    }
}
