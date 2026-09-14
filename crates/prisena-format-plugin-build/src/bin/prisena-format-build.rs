use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use prisena_format_plugin_build::cli::{CliCommandKind, parse_arguments};
use prisena_format_plugin_build::{
    BuildFailure, BuildFailureCode, BuildPlanV1, BuildSelection, FormatBuildWorkspace,
};

fn main() {
    if let Err(error) = run() {
        let value = serde_json::to_string(&error)
            .unwrap_or_else(|_| r#"{"code":"commandFailed","subject":"format-build"}"#.into());
        eprintln!("{value}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), prisena_format_plugin_build::BuildFailure> {
    let invocation = parse_arguments(std::env::args_os().skip(1).collect::<Vec<OsString>>())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "root"))?;
    let workspace = FormatBuildWorkspace::open(root)?;
    let compatibility = matches!(
        &invocation.request.selection,
        BuildSelection::CompatibilityAll
    );
    match invocation.command {
        CliCommandKind::Plan => print_json(&workspace.plan(invocation.request)?),
        CliCommandKind::Prepare => print_json(&workspace.prepare(invocation.request)?),
        CliCommandKind::Verify => print_json(&workspace.verify(invocation.request)?),
        CliCommandKind::Dev | CliCommandKind::Build => {
            print_normalized_selection(&workspace.plan(invocation.request.clone())?)?;
            let receipt = workspace.prepare(invocation.request)?;
            print_json(&receipt)?;
            if compatibility {
                run_compatibility(root, invocation.command, &invocation.passthrough)?;
            }
            Ok(())
        }
    }
}

fn print_normalized_selection(plan: &BuildPlanV1) -> Result<(), BuildFailure> {
    let selection = serde_json::json!({
        "mode": plan.mode,
        "profile": plan.profile,
        "requestedFormats": &plan.requested_formats,
        "resolvedGroups": &plan.resolved_groups,
        "selectedFunctions": &plan.selected_functions,
        "helpers": &plan.helpers,
        "unmigratedFormats": &plan.unmigrated_formats,
    });
    let output = serde_json::to_string(&selection)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "selection-output"))?;
    eprintln!("format-build-selection {output}");
    Ok(())
}

fn run_compatibility(
    repository_root: &Path,
    command: CliCommandKind,
    passthrough: &[OsString],
) -> Result<(), BuildFailure> {
    let subcommand = match command {
        CliCommandKind::Dev => "dev",
        CliCommandKind::Build => "build",
        _ => {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidArguments,
                "compatibility-command",
            ));
        }
    };
    let status = Command::new("bun")
        .current_dir(repository_root)
        .args(["run", "tauri", subcommand])
        .args(passthrough)
        .status()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "tauri"))?;
    if status.success() {
        Ok(())
    } else {
        Err(BuildFailure::new(BuildFailureCode::CommandFailed, "tauri"))
    }
}

fn print_json(value: &impl serde::Serialize) -> Result<(), BuildFailure> {
    let output = serde_json::to_string_pretty(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "output"))?;
    println!("{output}");
    Ok(())
}
