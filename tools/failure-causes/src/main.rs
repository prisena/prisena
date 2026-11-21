use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use syn::{Attribute, Expr, Item, Lit, Meta};

mod legacy_limits;
mod scan;
use legacy_limits::LegacyCounts;
use scan::{Finding, Source, production};

const BASELINE: &str = "tools/failure-causes/baseline.tsv";
const CLASSES: &[&str] = &["legacy", "classification", "cancellation", "funded-static"];

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    let command = command.as_deref();
    let tool = if matches!(command, Some("codes-check" | "codes-write")) {
        "failure-codes"
    } else {
        "failure-causes"
    };
    match run(command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{tool}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Option<&str>) -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if let Some(command @ ("codes-check" | "codes-write")) = command {
        let sources = sources(&root, true)?;
        return scan::failure_codes::generate(&root, &sources, command == "codes-write");
    }
    let sources = sources(&root, false)?;
    let findings = scan::findings(&sources);
    match command {
        Some("inspect") => {
            for finding in findings.discarded_causes {
                println!(
                    "{}\t{}\t{}\t{}",
                    finding.key, finding.line, finding.input, finding.mapping
                );
            }
            Ok(())
        }
        Some("check") => {
            for site in &findings.missing_track_caller {
                let problem = if site.deferred_body {
                    "forwards AdapterFailure labels from a closure or async body. Construct the failure directly in a #[track_caller] function"
                } else {
                    "forwards AdapterFailure labels without #[track_caller]"
                };
                eprintln!("{}:{}: {} {problem}", site.path, site.line, site.symbol,);
            }
            let baseline = read(&root, Path::new(BASELINE))?;
            let legacy_counts = check(&findings.discarded_causes, &baseline)?;
            legacy_limits::check(&root, &legacy_counts)?;
            if findings.missing_track_caller.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "{} failure label forwarding sites need #[track_caller]",
                    findings.missing_track_caller.len()
                ))
            }
        }
        _ => Err("expected check, inspect, codes-check or codes-write".into()),
    }
}

struct ExceptionLedger<'a> {
    sites: BTreeSet<String>,
    legacy_counts: LegacyCounts<'a>,
}

fn parse_baseline(baseline: &str) -> Result<ExceptionLedger<'_>, String> {
    let mut sites = BTreeSet::new();
    let mut legacy_counts = LegacyCounts::new();
    for (index, line) in baseline.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        let [path, symbol, site, class, reason] = fields.as_slice() else {
            return Err(format!("{BASELINE}:{} expected five fields", index + 1));
        };
        if path.is_empty()
            || symbol.is_empty()
            || site.is_empty()
            || reason.trim().is_empty()
            || !CLASSES.contains(class)
        {
            return Err(format!("{BASELINE}:{} invalid exception", index + 1));
        }
        if !sites.insert(format!("{path}\t{symbol}\t{site}")) {
            return Err(format!("{BASELINE}:{} duplicate exception", index + 1));
        }
        if *class == "legacy" {
            let region = legacy_limits::region_of(path)
                .ok_or_else(|| format!("{BASELINE}:{} unknown legacy source region", index + 1))?;
            *legacy_counts.entry(region).or_default() += 1;
        }
    }
    Ok(ExceptionLedger {
        sites,
        legacy_counts,
    })
}

fn check<'a>(findings: &[Finding], baseline: &'a str) -> Result<LegacyCounts<'a>, String> {
    let ExceptionLedger {
        mut sites,
        legacy_counts,
    } = parse_baseline(baseline)?;
    let mut unreviewed = 0;
    for finding in findings {
        if !sites.remove(&finding.key) {
            eprintln!(
                "new discarded cause at {}:{} in {}\n  {} → {}\n  {}",
                finding.path(),
                finding.line,
                finding.symbol(),
                finding.input,
                finding.mapping,
                finding.key,
            );
            unreviewed += 1;
        }
    }
    for key in &sites {
        eprintln!("stale exception: {key}");
    }
    if unreviewed != 0 || !sites.is_empty() {
        return Err(format!(
            "{unreviewed} unreviewed and {} stale sites. Preserve the cause or review the exact site in {BASELINE}.",
            sites.len()
        ));
    }
    println!(
        "failure-causes: {} discarded-cause sites match reviewed exceptions",
        findings.len()
    );
    Ok(legacy_counts)
}

fn sources(root: &Path, include_application: bool) -> Result<Vec<Source>, String> {
    let mut roots: Vec<_> = [
        "crates/prisena-format-plugin-host",
        "crates/prisena-format-worker-runtime",
        "crates/prisena-default-worker",
        "crates/prisena-plugin-sdk",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    if include_application {
        roots.extend(
            [
                "crates/prisena-core",
                "crates/prisena-format-plugin-contract",
                "crates/prisena-generator",
                "src-tauri",
            ]
            .map(PathBuf::from),
        );
    }
    let plugins = fs::read_dir(root.join("plugins/formats")).map_err(|error| error.to_string())?;
    for entry in plugins {
        let entry = entry.map_err(|error| error.to_string())?;
        let plugin = Path::new("plugins/formats").join(entry.file_name());
        if root.join(&plugin).join("plugin.json").is_file() {
            roots.push(plugin.join("native"));
        }
    }
    roots.sort();
    let mut sources = Vec::new();
    let mut visited = BTreeSet::new();
    for package in roots {
        let package_key = package.to_string_lossy().into_owned();
        for entry in ["lib.rs", "main.rs"] {
            let src = package.join("src");
            let relative = src.join(entry);
            if root.join(&relative).is_file() {
                walk(
                    root,
                    ModuleFile {
                        path: relative,
                        directory: src,
                        module: vec![package_key.clone()],
                        attributes: Vec::new(),
                    },
                    &mut visited,
                    &mut sources,
                )?;
            }
        }
    }
    Ok(sources)
}

fn read(root: &Path, relative: &Path) -> Result<String, String> {
    fs::read_to_string(root.join(relative))
        .map_err(|error| format!("{}: {error}", relative.display()))
}

struct ModuleFile {
    path: PathBuf,
    directory: PathBuf,
    module: Vec<String>,
    attributes: Vec<Attribute>,
}

fn walk(
    root: &Path,
    file: ModuleFile,
    visited: &mut BTreeSet<PathBuf>,
    output: &mut Vec<Source>,
) -> Result<(), String> {
    let ModuleFile {
        path,
        directory,
        module,
        mut attributes,
    } = file;
    if path.to_string_lossy().ends_with(".generated.rs") || !visited.insert(path.clone()) {
        return Ok(());
    }
    let source = syn::parse_file(&read(root, &path)?)
        .map_err(|error| format!("{}:{}: {error}", path.display(), error.span().start().line))?;
    if production(&source.attrs) {
        attributes.extend(source.attrs);
        let mut children = Vec::new();
        external_modules(
            root,
            path.parent().unwrap(),
            &directory,
            &module,
            &attributes,
            &source.items,
            &mut children,
        );
        output.push(Source {
            path: path.display().to_string(),
            module,
            attributes,
            items: source.items,
        });
        for child in children {
            walk(root, child, visited, output)?;
        }
    }
    Ok(())
}

/// Rust's unannotated child lookup uses the module directory. An explicit
/// path is relative to its containing source file or inline module.
fn external_modules(
    root: &Path,
    path_attr_dir: &Path,
    module_dir: &Path,
    module: &[String],
    attributes: &[Attribute],
    items: &[Item],
    output: &mut Vec<ModuleFile>,
) {
    for item in items {
        let Item::Mod(child) = item else { continue };
        if !production(&child.attrs) {
            continue;
        }
        let name = child.ident.to_string();
        let subdirectory = module_dir.join(&name);
        let mut child_module = module.to_vec();
        child_module.push(name.clone());
        let mut child_attributes = attributes.to_vec();
        child_attributes.extend(child.attrs.iter().cloned());
        if let Some((_, items)) = &child.content {
            external_modules(
                root,
                &subdirectory,
                &subdirectory,
                &child_module,
                &child_attributes,
                items,
                output,
            );
        } else if let Some(file) = child
            .attrs
            .iter()
            .find_map(|attribute| match &attribute.meta {
                Meta::NameValue(path) if path.path.is_ident("path") => match &path.value {
                    Expr::Lit(literal) => match &literal.lit {
                        Lit::Str(value) => Some(path_attr_dir.join(value.value())),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            })
        {
            output.push(ModuleFile {
                directory: file.parent().unwrap().to_owned(),
                path: file,
                module: child_module,
                attributes: child_attributes,
            });
        } else {
            for file in [
                module_dir.join(format!("{name}.rs")),
                subdirectory.join("mod.rs"),
            ] {
                if root.join(&file).is_file() {
                    output.push(ModuleFile {
                        path: file,
                        directory: subdirectory,
                        module: child_module,
                        attributes: child_attributes,
                    });
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
