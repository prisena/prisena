use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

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
            let plan = workspace.plan(invocation.request.clone())?;
            print_normalized_selection(&plan)?;
            if !compatibility
                && invocation.command == CliCommandKind::Build
                && !invocation.passthrough.is_empty()
            {
                return Err(BuildFailure::new(
                    BuildFailureCode::InvalidArguments,
                    "selected-build-passthrough",
                ));
            }
            let receipt = workspace.prepare(invocation.request)?;
            print_json(&receipt)?;
            if compatibility {
                run_compatibility(root, invocation.command, &invocation.passthrough)?;
            } else {
                run_selected_host(root, invocation.command, &plan, &invocation.passthrough)?;
            }
            Ok(())
        }
    }
}

fn run_selected_host(
    repository_root: &Path,
    command: CliCommandKind,
    plan: &BuildPlanV1,
    passthrough: &[OsString],
) -> Result<(), BuildFailure> {
    if plan.host_cargo_features != ["selected-worker"] {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "selected-host-features",
        ));
    }
    let mut frontend = None;
    if command == CliCommandKind::Build {
        let status = Command::new("bun")
            .current_dir(repository_root)
            .args(["run", "build"])
            .status()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "frontend"))?;
        if !status.success() {
            return Err(BuildFailure::new(
                BuildFailureCode::CommandFailed,
                "frontend",
            ));
        }
    } else {
        frontend = Some(
            Command::new("bun")
                .current_dir(repository_root)
                .args(["run", "dev", "--strictPort"])
                .spawn()
                .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "frontend"))?,
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if frontend
                .as_mut()
                .is_some_and(|child| child.try_wait().ok().flatten().is_some())
            {
                if let Some(mut child) = frontend {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "frontend",
                ));
            }
            if TcpStream::connect_timeout(
                &SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1420).into(),
                Duration::from_millis(100),
            )
            .is_ok()
            {
                // A stale listener can win the connect just before the new
                // strict-port Vite child reports EADDRINUSE.
                thread::sleep(Duration::from_millis(50));
                if frontend
                    .as_mut()
                    .is_some_and(|child| child.try_wait().ok().flatten().is_some())
                {
                    if let Some(mut child) = frontend {
                        let _ = child.wait();
                    }
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "frontend",
                    ));
                }
                break;
            }
            if Instant::now() >= deadline {
                if let Some(mut child) = frontend {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "frontend",
                ));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    let mut cargo = Command::new("cargo");
    let host_features = plan.host_cargo_features.join(",");
    cargo
        .current_dir(repository_root)
        .arg(if command == CliCommandKind::Dev {
            "run"
        } else {
            "build"
        })
        .args([
            "--locked",
            "-p",
            "prisena",
            "--bin",
            "prisena",
            "--no-default-features",
            "--features",
            &host_features,
            "--target-dir",
        ])
        .arg(repository_root.join(&plan.cache.host_target));
    if plan.profile == prisena_format_plugin_build::BuildProfileV1::Release {
        cargo.arg("--release");
    }
    if command == CliCommandKind::Dev && !passthrough.is_empty() {
        cargo.arg("--").args(passthrough);
    }
    let status = cargo
        .status()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "selected-host"));
    if let Some(mut child) = frontend {
        let _ = child.kill();
        let _ = child.wait();
    }
    if status?.success() {
        Ok(())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "selected-host",
        ))
    }
}

fn print_normalized_selection(plan: &BuildPlanV1) -> Result<(), BuildFailure> {
    let selection = serde_json::json!({
        "mode": plan.mode,
        "profile": plan.profile,
        "hostCargoFeatures": &plan.host_cargo_features,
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
