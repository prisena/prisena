use std::fs::File;
use std::path::Path;

use rustix::fs::{Mode, OFlags};

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, OutputFormat, WrittenTarget, writers,
};

/// Generate only standalone Parquet targets inside an already-owned staging
/// tree, given as its open directory: every directory and file is created
/// relative to it, exclusively and never through a link.
pub fn generate_parquet(
    spec: &GenerationSpec,
    staging: &File,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate_parquet()?;
    observer.checkpoint()?;
    let format = OutputFormat::Parquet.as_str();
    rustix::fs::mkdirat(staging, format, Mode::from_raw_mode(0o777)).map_err(writers::error)?;
    let directory = File::from(
        rustix::fs::openat(
            staging,
            format,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(writers::error)?,
    );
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
        let name = format!("{}.parquet", table.as_str());
        let relative = Path::new(format).join(&name);
        let output = File::from(
            rustix::fs::openat(
                &directory,
                name.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o666),
            )
            .map_err(writers::error)?,
        );
        // The writer owns `output`; this handle measures what it wrote.
        let written = output.try_clone().map_err(writers::error)?;
        let row_count = writers::parquet::write(&context, output)?;
        observer.checkpoint()?;
        let byte_count = written.metadata().map_err(writers::error)?.len();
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
    use crate::{FormatOptions, ScaleFactor, TpchTable};

    #[test]
    fn parquet_validation_rejects_invalid_parquet_options() {
        let mut spec = GenerationSpec {
            scale_factor: ScaleFactor::Tiny,
            tables: vec![TpchTable::Region],
            formats: vec![OutputFormat::Parquet],
            format_options: FormatOptions::default(),
        };
        assert!(spec.validate_parquet().is_ok());
        assert!(spec.validate().is_ok());

        spec.format_options.parquet.row_group_rows = 0;
        assert!(spec.validate_parquet().is_err());
        assert!(spec.validate().is_err());
    }

    #[test]
    fn format_options_accept_only_the_parquet_writer_controls() {
        let options: FormatOptions = serde_json::from_str(r#"{"parquet":{"rowGroupRows":1024}}"#)
            .expect("Parquet writer options decode");
        assert_eq!(options.parquet.row_group_rows, 1024);
        assert!(serde_json::from_str::<FormatOptions>(r#"{"otherWriter":{}}"#).is_err());
    }
}
