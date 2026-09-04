use std::fs;
use std::path::Path;

use crate::{
    GenerationError, GenerationObserver, GenerationSpec, JavaRuntime, OrcRuntime, OutputFormat,
    WrittenTarget, writers,
};

/// Generate only inside an already-owned staging tree. Publication belongs to
/// the runtime; `published` supplies final Iceberg locations before that rename.
pub fn generate(
    spec: &GenerationSpec,
    staging: &Path,
    published: &Path,
    java: Option<&JavaRuntime>,
    orc: Option<&OrcRuntime>,
    observer: &dyn GenerationObserver,
) -> Result<Vec<WrittenTarget>, GenerationError> {
    spec.validate()?;
    observer.checkpoint()?;
    if spec.formats.contains(&OutputFormat::Hudi) && java.is_none() {
        return Err(GenerationError::new(
            "runtimeUnavailable",
            "The bundled generation runtime is unavailable.",
        ));
    }
    if spec.formats.contains(&OutputFormat::Orc) && orc.is_none() {
        return Err(GenerationError::new(
            "runtimeUnavailable",
            "The bundled ORC generation runtime is unavailable.",
        ));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(writers::error)?;
    runtime.block_on(async {
        let mut outputs = Vec::new();
        for &format in &spec.formats {
            let directory = staging.join(format.as_str());
            fs::create_dir(&directory).map_err(writers::error)?;
            for &table in &spec.tables {
                observer.checkpoint()?;
                let context = writers::Context {
                    table,
                    format,
                    scale: spec.scale_factor,
                    format_options: &spec.format_options,
                    observer,
                    completed: outputs.len() as u32,
                };
                context.progress(0);
                let filename = match format {
                    OutputFormat::Parquet
                    | OutputFormat::Orc
                    | OutputFormat::Avro
                    | OutputFormat::Csv => format!("{}.{}", table.as_str(), format.as_str()),
                    _ => table.as_str().to_owned(),
                };
                let relative = Path::new(format.as_str()).join(filename);
                let output = staging.join(&relative);
                let final_output = published.join(&relative);
                let rows = match format {
                    OutputFormat::Parquet => writers::parquet::write(&context, &output, false)?,
                    OutputFormat::Csv => writers::csv::write(&context, &output)?,
                    OutputFormat::Avro => writers::avro::write(&context, &output)?,
                    OutputFormat::Paimon => writers::paimon::write(&context, &output).await?,
                    OutputFormat::Iceberg => {
                        writers::iceberg::write(&context, &output, &final_output).await?
                    }
                    OutputFormat::Delta => writers::delta::write(&context, &output).await?,
                    OutputFormat::Orc => writers::orc::write(
                        &context,
                        &output,
                        orc.ok_or_else(|| {
                            GenerationError::new(
                                "runtimeUnavailable",
                                "The bundled ORC generation runtime is unavailable.",
                            )
                        })?,
                    )?,
                    OutputFormat::Hudi => writers::java::write(
                        &context,
                        &output,
                        java.ok_or_else(|| {
                            GenerationError::new(
                                "runtimeUnavailable",
                                "The bundled generation runtime is unavailable.",
                            )
                        })?,
                    )?,
                };
                observer.checkpoint()?;
                let open_relative = if format == OutputFormat::Iceberg {
                    relative.join("metadata/00001.metadata.json")
                } else {
                    relative.clone()
                };
                let byte_count = tree_bytes(&output)?;
                outputs.push(WrittenTarget {
                    table,
                    format,
                    relative_path: relative,
                    open_relative_path: open_relative,
                    row_count: rows,
                    byte_count,
                });
                observer.update(crate::WriterProgress {
                    table,
                    format,
                    rows_written: rows,
                    completed_outputs: outputs.len() as u32,
                });
            }
        }
        Ok(outputs)
    })
}
fn tree_bytes(path: &Path) -> Result<u64, GenerationError> {
    let meta = fs::symlink_metadata(path).map_err(writers::error)?;
    if meta.is_file() {
        return Ok(meta.len());
    }
    if !meta.is_dir() {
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
