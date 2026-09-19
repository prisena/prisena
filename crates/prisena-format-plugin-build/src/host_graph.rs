//! The engine-free host gate (ADR-0144). It resolves the normal and build
//! dependency edges of the host module and the final Tauri package for both
//! supported macOS targets through Cargo's own resolver, walks the resulting
//! edges, and rejects any engine, format, Worker-runtime or helper package.
//! The same classifier inspects the compiler units a real host build reports.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::executor::{command_argv, read_bounded_utf8_line};
use crate::model::{
    BuildCommandReportV2, BuildFailure, BuildFailureCode, CargoUnitReportV2,
    HOST_GRAPH_REPORT_SCHEMA_V2,
};

/// The host roots with their exact (pre-cutover) feature topologies: the host
/// module, the development host and the application host with embedded assets.
pub const HOST_GRAPH_ROOTS: [(&str, &[&str]); 3] = [
    ("prisena-core", &["selected-worker"]),
    ("prisena", &["selected-worker"]),
    ("prisena", &["selected-worker", "tauri/custom-protocol"]),
];
pub const HOST_GRAPH_TARGETS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

const MAX_TREE_LINES: usize = 200_000;
const MAX_TREE_LINE_BYTES: usize = 4096;
const MAX_TREE_DEPTH: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ForbiddenDependencyKind {
    Engine,
    Format,
    WorkerRuntime,
    Helper,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostGraphViolation {
    pub root_package: String,
    pub target_triple: String,
    pub kind: ForbiddenDependencyKind,
    pub package: String,
    /// The dependency path from the root to the forbidden package.
    pub path: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostGraphResolutionV2 {
    pub root_package: String,
    pub cargo_features: Vec<String>,
    pub target_triple: String,
    pub edges: String,
    pub packages: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostGraphReport {
    pub schema_version: String,
    pub resolutions: Vec<HostGraphResolutionV2>,
    pub violations: Vec<HostGraphViolation>,
    pub commands: Vec<BuildCommandReportV2>,
}

/// Classify one package name. Names are compared with `_` folded to `-`.
pub fn classify_dependency(package_name: &str) -> Option<ForbiddenDependencyKind> {
    let name = package_name.replace('_', "-");
    let name = name.as_str();
    let engine_exact = [
        "datafusion",
        "arrow",
        "parquet",
        "deltalake",
        "hudi-core",
        "hudi-datafusion",
        "iceberg-datafusion",
        "paimon-datafusion",
    ];
    let engine_prefixes = ["datafusion-", "arrow-", "deltalake-"];
    if engine_exact.contains(&name)
        || engine_prefixes
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return Some(ForbiddenDependencyKind::Engine);
    }
    let formats = [
        "prisena-avro",
        "prisena-csv",
        "prisena-delta",
        "prisena-hudi",
        "prisena-iceberg",
        "prisena-orc",
        "prisena-paimon",
        "prisena-parquet",
    ];
    if formats.contains(&name) {
        return Some(ForbiddenDependencyKind::Format);
    }
    if matches!(
        name,
        "prisena-default-worker" | "prisena-format-worker-runtime" | "prisena-query"
    ) {
        return Some(ForbiddenDependencyKind::WorkerRuntime);
    }
    if matches!(name, "prisena-generator" | "prisena-capture") {
        return Some(ForbiddenDependencyKind::Helper);
    }
    None
}

/// Walk one `cargo tree --prefix depth --format {p}` resolution. Every line is
/// one edge from the nearest shallower line; the classifier sees every node.
pub fn classify_host_graph(
    root_package: &str,
    cargo_features: &[String],
    target_triple: &str,
    tree: &str,
) -> Result<(HostGraphResolutionV2, Vec<HostGraphViolation>), BuildFailure> {
    let mut stack: Vec<String> = Vec::new();
    let mut packages = BTreeSet::new();
    let mut violations = Vec::new();
    let mut edges = 0u64;
    let mut lines = 0usize;
    for line in tree.lines() {
        lines += 1;
        if lines > MAX_TREE_LINES || line.len() > MAX_TREE_LINE_BYTES {
            return Err(BuildFailure::new(
                BuildFailureCode::HostGraphViolation,
                "tree-bounds",
            ));
        }
        if line.trim().is_empty() {
            continue;
        }
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let depth = line[..digits]
            .parse::<usize>()
            .map_err(|_| BuildFailure::new(BuildFailureCode::HostGraphViolation, "tree-depth"))?;
        let identity = line[digits..]
            .trim()
            .trim_end_matches("(*)")
            .trim()
            .to_owned();
        let name = identity
            .split(' ')
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::HostGraphViolation, "tree-line"))?
            .to_owned();
        if depth > stack.len() || depth > MAX_TREE_DEPTH {
            return Err(BuildFailure::new(
                BuildFailureCode::HostGraphViolation,
                "tree-structure",
            ));
        }
        if depth == 0 && name != root_package {
            return Err(BuildFailure::new(
                BuildFailureCode::HostGraphViolation,
                "tree-root",
            ));
        }
        stack.truncate(depth);
        stack.push(name.clone());
        if depth > 0 {
            edges += 1;
        }
        packages.insert(identity);
        if let Some(kind) = classify_dependency(&name) {
            violations.push(HostGraphViolation {
                root_package: root_package.into(),
                target_triple: target_triple.into(),
                kind,
                package: name,
                path: stack.clone(),
            });
        }
    }
    if stack.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::HostGraphViolation,
            "tree-empty",
        ));
    }
    Ok((
        HostGraphResolutionV2 {
            root_package: root_package.into(),
            cargo_features: cargo_features.to_vec(),
            target_triple: target_triple.into(),
            edges: edges.to_string(),
            packages: packages.into_iter().collect(),
        },
        violations,
    ))
}

/// Classify the compiler units one real host build reported. A unit is a
/// package Cargo actually scheduled, so a forbidden unit proves an edge that
/// the tree resolution must never have allowed.
pub(crate) fn classify_cargo_units(units: &[CargoUnitReportV2]) -> Vec<HostGraphViolation> {
    let mut violations = Vec::new();
    for unit in units {
        let name = unit_package_name(&unit.package_id);
        if let Some(kind) = classify_dependency(name) {
            violations.push(HostGraphViolation {
                root_package: unit.role.clone(),
                target_triple: "native".into(),
                kind,
                package: name.to_owned(),
                path: vec![unit.package_id.clone()],
            });
        }
    }
    violations
}

/// Package name from a Cargo package id (`source#name@version`,
/// `source#version` for path packages, or the older `name version (source)`).
pub(crate) fn unit_package_name(package_id: &str) -> &str {
    if let Some((source, rest)) = package_id.rsplit_once('#') {
        if let Some((name, _)) = rest.split_once('@') {
            return name;
        }
        // A path package whose name equals its directory name.
        return source
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(rest);
    }
    package_id.split(' ').next().unwrap_or(package_id)
}

/// Resolve every host root for both supported targets and report violations.
pub fn check_host_graph(repository_root: &Path) -> Result<HostGraphReport, BuildFailure> {
    let mut report = HostGraphReport {
        schema_version: HOST_GRAPH_REPORT_SCHEMA_V2.into(),
        resolutions: Vec::new(),
        violations: Vec::new(),
        commands: Vec::new(),
    };
    for (root_package, features) in HOST_GRAPH_ROOTS {
        let features = features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect::<Vec<_>>();
        for target in HOST_GRAPH_TARGETS {
            let mut command = Command::new("cargo");
            command.current_dir(repository_root).args([
                "tree",
                "--locked",
                "-p",
                root_package,
                "--no-default-features",
            ]);
            if !features.is_empty() {
                command.arg("--features").arg(features.join(","));
            }
            command.args([
                "--edges",
                "normal,build",
                "--target",
                target,
                "--prefix",
                "depth",
                "--format",
                "{p}",
            ]);
            let argv = command_argv(&command)?;
            let started = Instant::now();
            let tree = run_tree_command(command)?;
            report.commands.push(BuildCommandReportV2 {
                role: format!("host-graph:{root_package}:{target}"),
                argv,
                wall_milliseconds: started.elapsed().as_millis().to_string(),
            });
            let (resolution, violations) =
                classify_host_graph(root_package, &features, target, &tree)?;
            report.resolutions.push(resolution);
            report.violations.extend(violations);
        }
    }
    Ok(report)
}

fn run_tree_command(mut command: Command) -> Result<String, BuildFailure> {
    use std::io::BufReader;
    use std::process::Stdio;
    command.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-tree"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-tree"))?;
    let mut reader = BufReader::new(stdout);
    let mut text = String::new();
    let mut lines = 0usize;
    let collected = (|| {
        while let Some(line) = read_bounded_utf8_line(&mut reader, MAX_TREE_LINE_BYTES)? {
            lines += 1;
            if lines > MAX_TREE_LINES {
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "cargo-tree-bounds",
                ));
            }
            text.push_str(&line);
            text.push('\n');
        }
        Ok(())
    })();
    if let Err(error) = collected {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let status = child
        .wait()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-tree"))?;
    if !status.success() {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-tree",
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN: &str = "0prisena v0.1.0 (/repo/src-tauri)\n1prisena-core v0.1.0 (/repo/crates/prisena-core)\n2prisena-format-plugin-host v0.1.0 (/repo/crates/prisena-format-plugin-host)\n3prisena-format-plugin-contract v0.1.0 (/repo/crates/prisena-format-plugin-contract)\n4prost v0.14.1\n1tauri v2.9.0\n2tauri-build v2.4.0\n3serde_json v1.0.145\n2serde_json v1.0.145 (*)\n";

    fn features() -> Vec<String> {
        vec!["selected-worker".into()]
    }

    #[test]
    fn a_clean_host_resolution_reports_edges_and_packages_without_violations() {
        let (resolution, violations) =
            classify_host_graph("prisena", &features(), "aarch64-apple-darwin", CLEAN).unwrap();
        assert!(violations.is_empty());
        assert_eq!(resolution.edges, "8");
        assert_eq!(resolution.packages.len(), 8);
        assert!(
            resolution
                .packages
                .contains(&"serde_json v1.0.145".to_owned())
        );
    }

    #[test]
    fn injected_engine_format_runtime_and_helper_edges_are_rejected_with_paths() {
        let cases = [
            (
                "2datafusion v54.1.0\n",
                ForbiddenDependencyKind::Engine,
                "datafusion",
            ),
            (
                "3arrow-array v58.4.0\n",
                ForbiddenDependencyKind::Engine,
                "arrow-array",
            ),
            (
                "2parquet v58.4.0\n",
                ForbiddenDependencyKind::Engine,
                "parquet",
            ),
            (
                "2prisena-orc v0.1.0 (/repo/crates/prisena-orc)\n",
                ForbiddenDependencyKind::Format,
                "prisena-orc",
            ),
            (
                "2prisena-format-worker-runtime v0.1.0 (/repo/crates/x)\n",
                ForbiddenDependencyKind::WorkerRuntime,
                "prisena-format-worker-runtime",
            ),
            (
                "1prisena-default-worker v0.1.0 (/repo/x)\n",
                ForbiddenDependencyKind::WorkerRuntime,
                "prisena-default-worker",
            ),
            (
                "2prisena-generator v0.1.0 (/repo/x)\n",
                ForbiddenDependencyKind::Helper,
                "prisena-generator",
            ),
            (
                "3prisena_capture v0.1.0 (/repo/x)\n",
                ForbiddenDependencyKind::Helper,
                "prisena_capture",
            ),
        ];
        for (injected, kind, package) in cases {
            // Inject below prisena-core (depth 1) as a normal or build edge:
            // the depth walk treats both identically, exactly as the gate must.
            let tree = format!("{}{injected}", &CLEAN[..CLEAN.find("1tauri").unwrap()]);
            let (_, violations) =
                classify_host_graph("prisena", &features(), "x86_64-apple-darwin", &tree).unwrap();
            assert_eq!(violations.len(), 1, "{package}");
            assert_eq!(violations[0].kind, kind, "{package}");
            assert_eq!(violations[0].package, package);
            assert_eq!(violations[0].path[0], "prisena");
            assert_eq!(violations[0].path.last().unwrap(), package);
            assert_eq!(violations[0].target_triple, "x86_64-apple-darwin");
        }
    }

    #[test]
    fn malformed_or_wrong_rooted_trees_fail_closed() {
        assert!(classify_host_graph("prisena", &features(), "aarch64-apple-darwin", "").is_err());
        assert!(
            classify_host_graph(
                "prisena",
                &features(),
                "aarch64-apple-darwin",
                "0prisena-core v0.1.0\n"
            )
            .is_err()
        );
        assert!(
            classify_host_graph(
                "prisena",
                &features(),
                "aarch64-apple-darwin",
                "0prisena v0.1.0\n3orphan v1.0.0\n"
            )
            .is_err()
        );
    }

    #[test]
    fn compiler_units_are_classified_by_package_identity() {
        let units = vec![
            CargoUnitReportV2 {
                role: "host".into(),
                package_id: "path+file:///repo/crates/prisena-core#0.1.0".into(),
                target_name: "prisena_core".into(),
                target_kinds: vec!["lib".into()],
                fresh: true,
            },
            CargoUnitReportV2 {
                role: "host".into(),
                package_id:
                    "registry+https://github.com/rust-lang/crates.io-index#datafusion@54.1.0".into(),
                target_name: "datafusion".into(),
                target_kinds: vec!["lib".into()],
                fresh: false,
            },
            CargoUnitReportV2 {
                role: "host".into(),
                package_id: "prisena-query 0.1.0 (path+file:///repo/crates/prisena-query)".into(),
                target_name: "prisena_query".into(),
                target_kinds: vec!["lib".into()],
                fresh: false,
            },
        ];
        let violations = classify_cargo_units(&units);
        assert_eq!(violations.len(), 2);
        assert_eq!(violations[0].kind, ForbiddenDependencyKind::Engine);
        assert_eq!(violations[1].kind, ForbiddenDependencyKind::WorkerRuntime);
        assert_eq!(
            unit_package_name("path+file:///repo/crates/prisena-core#0.1.0"),
            "prisena-core"
        );
        assert!(classify_dependency("prisena-model").is_none());
        assert!(classify_dependency("prisena-format-plugin-host").is_none());
        assert!(classify_dependency("tauri").is_none());
    }
}
