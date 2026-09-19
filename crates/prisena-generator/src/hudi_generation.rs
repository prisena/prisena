use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, HudiRuntime, OutputFormat, WrittenTarget,
    writers,
};

/// Generate only Hudi COPY_ON_WRITE tables inside an already-owned staging
/// tree through the exact admitted bundled JVM helper, one direct one-shot
/// child per table. The helper commits table-relative member paths, so the
/// caller may atomically rename the complete staging root.
pub fn generate_hudi(
    spec: &GenerationSpec,
    staging: &Path,
    runtime: &HudiRuntime,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_hudi()?;
    observer.checkpoint()?;
    let directory = staging.join(OutputFormat::Hudi.as_str());
    fs::create_dir(&directory).map_err(writers::error)?;
    let mut outputs = Vec::with_capacity(spec.tables.len());
    for &table in &spec.tables {
        observer.checkpoint()?;
        let context = writers::Context {
            table,
            format: OutputFormat::Hudi,
            scale: spec.scale_factor,
            format_options: &spec.format_options,
            observer,
            completed: outputs.len() as u32,
        };
        context.progress(0);
        let relative = Path::new(OutputFormat::Hudi.as_str()).join(table.as_str());
        let output = staging.join(&relative);
        // The launcher and JAR identities are rechecked immediately before
        // every child start, never once per batch.
        let java = runtime.java_runtime()?;
        let row_count = writers::java::write(&context, &output, &java)?;
        observer.checkpoint()?;
        let byte_count = tree_bytes(&output)?;
        outputs.push(WrittenTarget {
            table,
            format: OutputFormat::Hudi,
            relative_path: relative.clone(),
            open_relative_path: relative,
            row_count,
            byte_count,
        });
        observer.update(crate::WriterProgress {
            table,
            format: OutputFormat::Hudi,
            rows_written: row_count,
            completed_outputs: outputs.len() as u32,
        });
    }
    Ok(outputs)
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
    fn hudi_validation_ignores_options_owned_by_absent_writers() {
        let mut format_options = FormatOptions::default();
        format_options.orc.stripe_mib = 0;
        format_options.avro.block_kib = 0;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Hudi],
            format_options,
        };

        assert!(spec.validate_hudi().is_ok());
        assert!(spec.validate().is_err());
    }

    #[test]
    fn hudi_validation_rejects_other_output_formats_and_invalid_layout() {
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Parquet],
            format_options: FormatOptions::default(),
        };
        assert!(spec.validate_hudi().is_err());

        let mut format_options = FormatOptions::default();
        format_options.hudi.row_group_mib = 64;
        format_options.hudi.max_file_mib = 1;
        let spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Hudi],
            format_options,
        };
        assert_eq!(spec.validate_hudi().unwrap_err().code, "invalidRequest");
    }
}
