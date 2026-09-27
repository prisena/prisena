//! `prisena-schemas write|check`: export the WebView boundary's JSON Schemas
//! to `schemas/`, or fail when the checked-in files differ from the Rust
//! types. `bun run wire:write` and `bun run wire:check` call this before the
//! TypeScript generator.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn schemas_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas")
}

fn main() -> ExitCode {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode != "write" && mode != "check" {
        eprintln!("usage: prisena-schemas write|check");
        return ExitCode::from(2);
    }
    let rendered = match prisena_schemas::render() {
        Ok(rendered) => rendered,
        Err(error) => {
            eprintln!("prisena-schemas: {error}");
            return ExitCode::FAILURE;
        }
    };
    let directory = schemas_directory();
    let expected: BTreeSet<String> = rendered
        .iter()
        .map(|schema| schema.file_name.clone())
        .collect();
    let present: BTreeSet<String> = std::fs::read_dir(&directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".schema.json"))
                .collect()
        })
        .unwrap_or_default();
    if mode == "write" {
        if let Err(error) = std::fs::create_dir_all(&directory) {
            eprintln!("prisena-schemas: cannot create schemas/: {error}");
            return ExitCode::FAILURE;
        }
        for stale in present.difference(&expected) {
            if let Err(error) = std::fs::remove_file(directory.join(stale)) {
                eprintln!("prisena-schemas: cannot remove schemas/{stale}: {error}");
                return ExitCode::FAILURE;
            }
        }
        for schema in &rendered {
            let path = directory.join(&schema.file_name);
            if std::fs::read_to_string(&path).ok().as_deref() == Some(schema.contents.as_str()) {
                continue;
            }
            if let Err(error) = std::fs::write(&path, &schema.contents) {
                eprintln!(
                    "prisena-schemas: cannot write schemas/{}: {error}",
                    schema.file_name
                );
                return ExitCode::FAILURE;
            }
        }
        println!("prisena-schemas: {} schemas in schemas/", rendered.len());
        return ExitCode::SUCCESS;
    }
    let mut drift = Vec::new();
    drift.extend(
        present
            .difference(&expected)
            .map(|name| format!("stale {name}")),
    );
    for schema in &rendered {
        match std::fs::read_to_string(directory.join(&schema.file_name)) {
            Ok(current) if current == schema.contents => {}
            Ok(_) => drift.push(format!("changed {}", schema.file_name)),
            Err(_) => drift.push(format!("missing {}", schema.file_name)),
        }
    }
    if drift.is_empty() {
        println!("prisena-schemas: {} schemas are current", rendered.len());
        ExitCode::SUCCESS
    } else {
        for item in &drift {
            eprintln!("prisena-schemas: {item}");
        }
        eprintln!("prisena-schemas: schemas/ is out of date; run `bun run wire:write`");
        ExitCode::FAILURE
    }
}
