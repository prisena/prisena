use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OrcRuntime, OutputFormat, WrittenTarget,
    writers,
};

/// Generate only standalone ORC targets inside an already-owned staging tree.
/// The exact admitted one-shot native helper is supplied by the owning Worker;
/// no JVM or unrelated writer enters this closure.
pub fn generate_orc(
    spec: &GenerationSpec,
    staging: &Path,
    runtime: &OrcRuntime,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_orc()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Orc.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let mut outputs = Vec::with_capacity(spec.tables.len());
    for &table in &spec.tables {
        observer.checkpoint()?;
        let context = writers::Context {
            table,
            format: OutputFormat::Orc,
            scale: spec.scale_factor,
            format_options: &spec.format_options,
            observer,
            completed: outputs.len() as u32,
        };
        context.progress(0);
        let relative =
            Path::new(OutputFormat::Orc.as_str()).join(format!("{}.orc", table.as_str()));
        let output = staging.join(&relative);
        let row_count = writers::orc::write(&context, &output, runtime)?;
        observer.checkpoint()?;
        let byte_count = fs::symlink_metadata(&output).map_err(writers::error)?.len();
        outputs.push(WrittenTarget {
            table,
            format: OutputFormat::Orc,
            relative_path: relative.clone(),
            open_relative_path: relative,
            row_count,
            byte_count,
        });
        observer.update(crate::WriterProgress {
            table,
            format: OutputFormat::Orc,
            rows_written: row_count,
            completed_outputs: outputs.len() as u32,
        });
    }
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatOptions, ScaleFactor, TpchTable};

    #[test]
    fn orc_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.avro.block_kib = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Orc],
            format_options,
        };

        assert!(spec.validate_orc().is_ok());
        assert!(spec.validate().is_err());
    }
}
