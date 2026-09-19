use std::ffi::OsString;
use std::path::Path;

use prisena_format_plugin_build::cli::{CliCommandKind, parse_arguments};
use prisena_format_plugin_build::{
    BuildFailure, BuildFailureCode, FormatBuildWorkspace, check_host_graph,
};

fn main() {
    if let Err(error) = run() {
        let value = serde_json::to_string(&error)
            .unwrap_or_else(|_| r#"{"code":"commandFailed","subject":"format-build"}"#.into());
        eprintln!("{value}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), BuildFailure> {
    let invocation = parse_arguments(std::env::args_os().skip(1).collect::<Vec<OsString>>())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "root"))?;
    if invocation.command == CliCommandKind::HostGraph {
        let report = check_host_graph(root)?;
        print_json(&report)?;
        for violation in &report.violations {
            eprintln!(
                "host-graph violation ({:?}, {}): {}",
                violation.kind,
                violation.target_triple,
                violation.path.join(" -> ")
            );
        }
        return match report.violations.first() {
            None => Ok(()),
            Some(violation) => Err(BuildFailure::new(
                BuildFailureCode::HostGraphViolation,
                format!("{}:{}", violation.root_package, violation.package),
            )),
        };
    }
    let workspace = FormatBuildWorkspace::open(root)?;
    match invocation.command {
        CliCommandKind::Plan => print_json(&workspace.plan(invocation.request)?),
        CliCommandKind::Prepare => print_json(&workspace.prepare(invocation.request)?),
        CliCommandKind::Verify => print_json(&workspace.verify(invocation.request)?),
        CliCommandKind::Dev => {
            let launch = workspace.develop(invocation.request)?;
            print_json(&launch.receipt)?;
            workspace.run_development(launch, &invocation.passthrough)
        }
        CliCommandKind::Build => print_json(&workspace.build(invocation.request)?),
        CliCommandKind::HostGraph => unreachable!("handled before opening the workspace"),
    }
}

fn print_json(value: &impl serde::Serialize) -> Result<(), BuildFailure> {
    let output = serde_json::to_string_pretty(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "output"))?;
    println!("{output}");
    Ok(())
}
