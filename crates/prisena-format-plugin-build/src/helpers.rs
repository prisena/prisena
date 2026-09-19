//! The two private helper closures (ORC native writer, Hudi JVM runtime) that
//! every application build prepares, stages beside the package tree and copies
//! into the application. Their scripts remain the closure authority; this
//! module only drives them and copies the exact prepared trees.

use std::path::Path;

use crate::executor::{BuildExecutor, BuildTrace, HelperRequest};
use crate::model::{
    ApplicationBuildPlanV2, BuildArtifactRoleV2, BuildFailure, BuildFailureCode, PreparedFile,
    PreparedFileContent,
};
use crate::tree::collect_tree_sources_with_options;

pub(crate) fn prepare_helpers(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
    executor: &dyn BuildExecutor,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    for helper in &plan.helpers {
        executor.helper(
            repository_root,
            &HelperRequest {
                helper_id: helper.helper_id.clone(),
                script: helper.script.clone(),
                verify_copy: None,
                phase: "prepare".into(),
            },
            trace,
        )?;
    }
    Ok(())
}

/// The complete prepared helper trees as copies below their staging roots.
pub(crate) fn render_helper_trees(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
) -> Result<Vec<PreparedFile>, BuildFailure> {
    let mut prepared = Vec::new();
    for helper in &plan.helpers {
        let source_root = repository_root.join(&helper.source_root);
        let sources =
            collect_tree_sources_with_options(&source_root, helper.materialize_file_symlinks)
                .map_err(|failure| {
                    BuildFailure::new(
                        failure.code,
                        format!("{}:{}", helper.helper_id, failure.subject),
                    )
                })?;
        if sources.is_empty() {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                helper.helper_id.as_str(),
            ));
        }
        prepared.extend(sources.into_iter().map(|source| PreparedFile {
            relative_path: Path::new(&helper.staging_root).join(source.relative_path),
            role: BuildArtifactRoleV2::Helper,
            content: PreparedFileContent::Copy(source.source_path),
            unix_mode: source.measurement.unix_mode & 0o7777,
        }));
    }
    Ok(prepared)
}

/// Ask each helper script to verify its exact copied tree below `copied_root`.
pub(crate) fn verify_helper_copies(
    repository_root: &Path,
    copied_root: &Path,
    plan: &ApplicationBuildPlanV2,
    phase: &str,
    executor: &dyn BuildExecutor,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    for helper in &plan.helpers {
        let copied = copied_root.join(&helper.staging_root);
        let metadata = std::fs::symlink_metadata(&copied).map_err(|_| {
            BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                helper.staging_root.as_str(),
            )
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                helper.staging_root.as_str(),
            ));
        }
        executor.helper(
            repository_root,
            &HelperRequest {
                helper_id: helper.helper_id.clone(),
                script: helper.script.clone(),
                verify_copy: Some(copied),
                phase: phase.into(),
            },
            trace,
        )?;
    }
    Ok(())
}
