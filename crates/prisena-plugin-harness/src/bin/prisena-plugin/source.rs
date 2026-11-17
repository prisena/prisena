use std::path::Path;

use prisena_core::LocalSourceSelection;
use prisena_format_plugin_contract::{
    FormatCapabilityDirectoryV1, InspectionTargetShapeV1, OperationClassV1, SourceMode,
    plugin_provider_id,
};
use prisena_format_plugin_host::{
    FormatCapabilitySupervisor, RecognitionOutcome, RecognitionRoot, ValidatedOperationSelection,
};

use super::{CliError, arguments::Arguments};

pub fn select<'a>(
    options: &'a Arguments,
    supervisor: &FormatCapabilitySupervisor,
    directory: &FormatCapabilityDirectoryV1,
) -> Result<(LocalSourceSelection<'a>, ValidatedOperationSelection), CliError> {
    let metadata = std::fs::symlink_metadata(&options.path).map_err(|error| {
        CliError::message("sourceUnavailable", "local-source", error.to_string())
    })?;
    let (source, shape) = if metadata.is_file() && options.metadata.is_none() {
        (
            LocalSourceSelection::StandaloneFile(&options.path),
            InspectionTargetShapeV1::File,
        )
    } else if metadata.is_dir() {
        let source = match &options.metadata {
            Some(metadata) => LocalSourceSelection::TableRootWithMetadata {
                root: &options.path,
                metadata,
            },
            None => LocalSourceSelection::TableRoot(&options.path),
        };
        (source, InspectionTargetShapeV1::Directory)
    } else {
        return Err(CliError::message(
            "invalidAuthority",
            "local-source",
            "Open requires a regular file or table directory. A selected metadata file requires a table directory.",
        ));
    };
    let local_error = |error: std::io::Error| {
        CliError::message("sourceUnavailable", "local-source", error.to_string())
    };
    let absolute = std::path::absolute(&options.path).map_err(local_error)?;
    // Normal leaves reach the recognition root without following their last
    // component. An explicit "." or ".." names a directory itself.
    let candidate = if absolute.file_name().is_some() {
        absolute
    } else {
        absolute.canonicalize().map_err(local_error)?
    };
    let parent = candidate
        .parent()
        .ok_or_else(|| CliError::code("invalidAuthority", "recognition-root"))?
        .canonicalize()
        .map_err(local_error)?;
    let name = candidate
        .file_name()
        .ok_or_else(|| CliError::code("invalidAuthority", "recognition-name"))?;
    let root = RecognitionRoot::open_authorized(&parent).map_err(|error| {
        CliError::message(
            "recognitionFailed",
            "recognition-root",
            format!("{:?}", error.code),
        )
    })?;
    let outcome = supervisor
        .recognition_catalog()
        .recognize_relative(&root, Path::new(name));
    let openers = supervisor.plugin_openers();
    let candidates = recognized_formats(outcome)?;
    let plugin = match options.plugin.as_deref() {
        Some(id) => {
            let opener = openers
                .iter()
                .find(|opener| opener.plugin_id == id)
                .ok_or_else(|| CliError::code("selectionMismatch", "plugin"))?;
            if !candidates.is_empty() && !candidates.contains(&opener.format_id) {
                return Err(CliError::code("selectionMismatch", "recognized-format"));
            }
            id.to_owned()
        }
        None => {
            let mut choices = openers
                .iter()
                .filter(|opener| candidates.contains(&opener.format_id))
                .filter(|opener| {
                    directory.workers.iter().any(|entry| {
                        entry.plugin_id == opener.plugin_id
                            && entry.verified_worker_group_id.is_some()
                    })
                });
            let opener = choices.next().ok_or_else(|| {
                CliError::message(
                    "unrecognizedSource",
                    "local-source",
                    "Choose an admitted plugin explicitly with --plugin",
                )
            })?;
            if choices.next().is_some() || candidates.len() > 1 {
                return Err(CliError::message(
                    "ambiguousSource",
                    "local-source",
                    "Choose an admitted plugin explicitly with --plugin",
                ));
            }
            opener.plugin_id.clone()
        }
    };

    let provider = plugin_provider_id(&plugin);
    let implementation = directory
        .implementations
        .iter()
        .find(|implementation| {
            implementation.worker_group_id == provider
                && implementation.class == OperationClassV1::Open
        })
        .ok_or_else(|| {
            directory
                .workers
                .iter()
                .find(|entry| entry.plugin_id == plugin)
                .and_then(|entry| entry.diagnostics.first())
                .map(CliError::from_startup)
                .unwrap_or_else(|| CliError::code("selectionMismatch", "open"))
        })?;
    let selection = supervisor
        .resolve_operation_for_provider(&provider, &implementation.operation_key)
        .map_err(|error| CliError::message("selectionMismatch", "open", format!("{error:?}")))?;
    supervisor
        .validate_local_source_shape(&selection, shape)
        .map_err(|error| {
            CliError::message("selectionMismatch", "source-shape", format!("{error:?}"))
        })?;
    Ok((source, selection))
}

fn recognized_formats(outcome: RecognitionOutcome) -> Result<Vec<String>, CliError> {
    match outcome {
        RecognitionOutcome::Recognized {
            format_id,
            source_modes,
        } if source_modes.contains(&SourceMode::LocalFd) => Ok(vec![format_id]),
        RecognitionOutcome::Recognized { .. } => {
            Err(CliError::code("invalidAuthority", "local-source"))
        }
        RecognitionOutcome::Ambiguous { format_ids } => Ok(format_ids),
        RecognitionOutcome::NotRecognized => Ok(Vec::new()),
        RecognitionOutcome::Rejected(rejection) => Err(CliError::message(
            "recognitionFailed",
            "local-source",
            format!("{:?}", rejection.code),
        )),
    }
}
