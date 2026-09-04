//! Compose generated-output authority with the ordinary exact-revision Open.

pub use prisena_generator::runtime::{
    GenerationDestination, GenerationDirectory, GenerationPhase, GenerationSnapshot,
    GeneratorRuntime, OutputDirectoryAuthorization, StartGenerationRequest,
};
pub use prisena_generator::{
    GenerationError, GenerationSpec, JavaRuntime, OrcRuntime, OutputFormat,
};

use crate::{CommandResult, FileOverview, Workbench};

pub async fn authorize_workspace_output(
    workbench: &Workbench,
    root_id: &str,
) -> Result<OutputDirectoryAuthorization, GenerationError> {
    crate::workspace_root::authorize_generation_output(&workbench.workspace_roots, root_id).await
}

/// The shell supplies its trusted invoking Window label. Neither a path nor a
/// requested format comes from the renderer; both are retained writer results.
pub async fn open_generated_target(
    workbench: &Workbench,
    generator: &GeneratorRuntime,
    owner: &str,
    job_id: &str,
    output_id: &str,
    open_request_id: String,
) -> CommandResult<FileOverview> {
    let target = generator
        .target(owner, job_id, output_id)
        .map_err(|error| error.to_string())?;
    match target.format {
        OutputFormat::Parquet => {
            crate::open_parquet_file_with_request(workbench, target.path, open_request_id).await
        }
        OutputFormat::Orc => {
            crate::open_orc_file_with_request(workbench, target.path, open_request_id).await
        }
        OutputFormat::Avro => {
            crate::open_avro_file_with_request(workbench, target.path, open_request_id).await
        }
        OutputFormat::Csv => {
            crate::open_csv_file_with_request(workbench, target.path, open_request_id).await
        }
        OutputFormat::Paimon => {
            crate::open_paimon_table_directory_with_request(workbench, target.path, open_request_id)
                .await
        }
        OutputFormat::Iceberg => {
            crate::open_iceberg_metadata_json_with_request(
                workbench,
                target.output_root,
                target.path,
                open_request_id,
            )
            .await
        }
        OutputFormat::Delta => {
            crate::open_delta_table_directory_with_request(workbench, target.path, open_request_id)
                .await
        }
        OutputFormat::Hudi => {
            crate::open_hudi_table_directory_with_request(workbench, target.path, open_request_id)
                .await
        }
    }
}
