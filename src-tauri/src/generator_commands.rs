//! Native pickers and command adapters for the offline generator.

use super::window_runtime::{CallerWorkbench, NativeWindowDirectory};
use prisena_core::generator::{
    GenerationDestination, GenerationDirectory, GenerationError, GenerationSnapshot,
    GenerationSpec, JavaRuntime, OrcRuntime, OutputFormat, StartGenerationRequest,
};
use prisena_core::{CommandResult, OpenFileResponse};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub(crate) fn get_generation_state<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
) -> Option<GenerationSnapshot> {
    state.generator().state(owner_window.label())
}

#[tauri::command]
pub(crate) async fn pick_generation_directory<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
) -> Result<Option<GenerationDirectory>, GenerationError> {
    let app = owner_window.app_handle().clone();
    let picker_owner = owner_window.clone();
    let picked = super::pick_path(
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_owner)
                .set_title("Choose a local output directory")
                .blocking_pick_folder()
        },
        "Generator output directory picker",
        "Select a local output directory",
    )
    .await
    .map_err(|error| GenerationError::new("directoryUnavailable", error))?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let generator = state.generator().clone();
    let owner = owner_window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || generator.select_directory(&owner, path))
        .await
        .map_err(worker_error)?
        .map(Some)
}

#[tauri::command]
pub(crate) async fn start_generation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    format_plugins: State<'_, super::format_plugin_runtime::FormatPluginRuntime>,
    caller: CallerWorkbench,
    request: StartGenerationRequest,
) -> Result<GenerationSnapshot, GenerationError> {
    for format in &request.formats {
        let function_id = match format {
            OutputFormat::Parquet => Some("parquet.generate"),
            OutputFormat::Paimon => Some("paimon.generate"),
            _ => None,
        };
        if function_id.is_some_and(|id| !format_plugins.is_function_available(id)) {
            return Err(GenerationError::new(
                super::format_plugin_runtime::FUNCTION_UNAVAILABLE_CODE,
                "The selected format was not admitted at application startup.",
            ));
        }
    }
    let generator = state.generator().clone();
    if let Some(java) = bundled_java(owner_window.app_handle()) {
        generator.configure_java(java);
    }
    if let Some(orc) = bundled_orc(owner_window.app_handle()) {
        generator.configure_orc(orc);
    }
    let owner = owner_window.label().to_owned();
    let directory = match &request.destination {
        GenerationDestination::Workspace { root_id } => {
            prisena_core::generator::authorize_workspace_output(caller.inner(), root_id).await?
        }
        GenerationDestination::Selected { directory_id } => {
            generator.selected_directory(&owner, directory_id)?
        }
    };
    let spec = GenerationSpec {
        scale_factor: request.scale_factor,
        tables: request.tables,
        formats: request.formats,
        format_options: request.format_options,
    };
    tauri::async_runtime::spawn_blocking(move || {
        generator.start(&owner, spec, request.directory_name, directory)
    })
    .await
    .map_err(worker_error)?
}

#[tauri::command]
pub(crate) fn cancel_generation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    job_id: String,
) -> Result<GenerationSnapshot, GenerationError> {
    state.generator().cancel(owner_window.label(), &job_id)
}

#[tauri::command]
pub(crate) async fn open_generated_target<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    format_plugins: State<'_, super::format_plugin_runtime::FormatPluginRuntime>,
    caller: CallerWorkbench,
    job_id: String,
    output_id: String,
    open_request_id: String,
) -> CommandResult<OpenFileResponse> {
    let target = state
        .generator()
        .target(owner_window.label(), &job_id, &output_id)
        .map_err(|error| error.to_string())?;
    let function_id = match target.format {
        OutputFormat::Parquet => Some("parquet.open"),
        OutputFormat::Paimon => Some("paimon.open"),
        _ => None,
    };
    if function_id.is_some_and(|id| !format_plugins.is_function_available(id)) {
        return Err(super::format_plugin_runtime::FUNCTION_UNAVAILABLE_CODE.into());
    }
    let overview = prisena_core::generator::open_generated_target(
        caller.inner(),
        state.generator(),
        owner_window.label(),
        &job_id,
        &output_id,
        open_request_id,
    )
    .await?;
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
pub(crate) async fn reveal_generation_directory<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    job_id: String,
) -> Result<(), GenerationError> {
    let path = state
        .generator()
        .published_directory(owner_window.label(), &job_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|error| {
                GenerationError::new(
                    "directoryUnavailable",
                    format!("Could not reveal the generated directory: {error}"),
                )
            })?;
        if !status.success() {
            return Err(GenerationError::new(
                "directoryUnavailable",
                "Finder could not reveal the generated directory.",
            ));
        }
        Ok(())
    })
    .await
    .map_err(worker_error)?
}

fn worker_error(error: impl std::fmt::Display) -> GenerationError {
    GenerationError::new(
        "writeFailed",
        format!("The native generation worker stopped: {error}"),
    )
}

/// Bundled applications never fall back to the developer's source tree or
/// installed Java. Only an unbundled debug executable may use build resources.
fn bundled_java<R: Runtime>(app: &AppHandle<R>) -> Option<JavaRuntime> {
    let resource_root = app.path().resource_dir().ok()?.join("generator-runtime");
    let mut candidates = vec![resource_root];
    if cfg!(debug_assertions) && !executable_is_in_app_bundle() {
        candidates
            .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/generator-runtime"));
    }
    candidates.into_iter().find_map(|root| {
        let java = root.join("runtime/bin/java");
        let helper_jar = root.join("generator-writers.jar");
        (java.is_file() && helper_jar.is_file()).then_some(JavaRuntime { java, helper_jar })
    })
}

fn executable_is_in_app_bundle() -> bool {
    std::env::current_exe().ok().is_some_and(|path| {
        path.parent().is_some_and(|parent| {
            parent.file_name().is_some_and(|name| name == "MacOS")
                && parent.parent().is_some_and(|contents| {
                    contents.file_name().is_some_and(|name| name == "Contents")
                })
        })
    })
}

fn bundled_orc<R: Runtime>(app: &AppHandle<R>) -> Option<OrcRuntime> {
    let root = app.path().resource_dir().ok()?.join("orc-generator");
    let mut candidates = vec![root];
    if cfg!(debug_assertions) && !executable_is_in_app_bundle() {
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/orc-generator"));
    }
    candidates.into_iter().find_map(|root| {
        let writer = root.join("prisena-orc-writer");
        writer.is_file().then_some(OrcRuntime { writer })
    })
}
