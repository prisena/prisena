use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path};
use std::process::Command;

use prisena_format_plugin_contract::Sha256Digest;
use sha2::{Digest, Sha256};

use crate::identity::sha256;
use crate::model::BuildSelection;
use crate::model::{
    APPLICATION_BUILD_SOURCE_SCHEMA_V2, BuildFailure, BuildFailureCode, SourceEntryV2,
    SourceManifestV2,
};
use crate::plan::{
    ApplicationIdentityInputs, FRONTEND_PACKAGE_MANAGER_KEY, HOST_TAURI_CONFIG, PlanInputs,
    PluginBuildSource,
};
use crate::tree::read_small_regular_file;

const MAX_SOURCE_FILES: usize = 100_000;
const MAX_SOURCE_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 8 * 1024 * 1024 * 1024;

pub(crate) fn plan_inputs(
    repository_root: &Path,
    config_path: &str,
) -> Result<PlanInputs, BuildFailure> {
    validate_build_config_path(config_path)?;
    reject_symlink_ancestors(repository_root, Path::new(config_path))?;
    let config_bytes =
        read_small_regular_file(&repository_root.join(config_path), MAX_TRACKED_JSON_BYTES)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, "build-config"))?;
    validate_selection_document(&config_bytes)?;
    let sources =
        prisena_format_plugin_host::plugin_source::read_plugin_source_catalog(repository_root)
            .map_err(|_| {
                BuildFailure::new(
                    BuildFailureCode::SourceInputInvalid,
                    "plugin-source-catalog",
                )
            })?;
    let plugins = sources
        .iter()
        .filter(|source| source.is_complete_plugin())
        .map(|source| {
            let provider_id = source.native.worker_group_id.clone().ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::SourceInputInvalid, "plugin-provider")
            })?;
            Ok((
                source.id.clone(),
                PluginBuildSource {
                    plugin_id: source.id.clone(),
                    provider_id,
                    format_id: source.format_id().into(),
                    functions: source.functions.clone(),
                    inspection_feature: source.native.inspection_feature.clone(),
                    query_feature: source.native.query_feature.clone(),
                    generate_feature: source.native.generate_feature.clone(),
                },
            ))
        })
        .collect::<Result<_, BuildFailure>>()?;
    Ok(PlanInputs {
        plugins,
        source_functions: sources
            .into_iter()
            .filter(|plugin| plugin.id == plugin.format_id())
            .map(|plugin| (plugin.id, plugin.functions))
            .collect(),
        cargo_lock_sha256: read_required_digest(repository_root, "Cargo.lock")?,
        rust_toolchain_sha256: read_required_digest(repository_root, "rust-toolchain.toml")?,
        bun_lock_sha256: read_required_digest(repository_root, "bun.lock")?,
        package_json_sha256: read_required_digest(repository_root, "package.json")?,
        build_config_sha256: sha256(&config_bytes),
        selection: serde_json::from_slice::<BuildSelection>(&config_bytes)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, "build-config"))?,
        package_manager: declared_package_manager(repository_root)?,
        application: application_identity(repository_root)?,
    })
}

/// V1 and V2 have distinct closed authoring shapes; the resolved plan's
/// in-memory selection retains defaults only after this source boundary.
fn validate_selection_document(bytes: &[u8]) -> Result<(), BuildFailure> {
    let invalid = || BuildFailure::new(BuildFailureCode::SourceInputInvalid, "build-config-schema");
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let object = value.as_object().ok_or_else(invalid)?;
    let expected = match object
        .get("schemaVersion")
        .and_then(serde_json::Value::as_str)
    {
        Some(crate::model::BUILD_SELECTION_SCHEMA_V1) => {
            vec!["formats", "generate", "query", "schemaVersion"]
        }
        Some(crate::model::BUILD_SELECTION_SCHEMA_V2) => {
            vec!["formats", "generate", "plugins", "query", "schemaVersion"]
        }
        _ => return Err(invalid()),
    };
    if object.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected.into_iter().collect()
    {
        return Err(invalid());
    }
    Ok(())
}

/// Keep the only build selector in the repository's closed source tree. A
/// single simple filename also makes the exact selected file a manifest root.
pub(crate) fn validate_build_config_path(path: &str) -> Result<(), BuildFailure> {
    let Some(name) = path
        .strip_prefix("build-configs/")
        .and_then(|name| name.strip_suffix(".json"))
    else {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-path",
        ));
    };
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-path",
        ));
    }
    Ok(())
}

const MAX_TRACKED_JSON_BYTES: u64 = 1024 * 1024;

fn read_tracked_json(
    repository_root: &Path,
    relative: &str,
) -> Result<serde_json::Value, BuildFailure> {
    validate_relative_path(relative)?;
    reject_symlink_ancestors(repository_root, Path::new(relative))?;
    let path = repository_root.join(relative);
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative))?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > MAX_TRACKED_JSON_BYTES
    {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceInputInvalid,
            relative,
        ));
    }
    serde_json::from_slice(
        &std::fs::read(&path)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative))?,
    )
    .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative))
}

/// The exact `packageManager` pin of the root package manifest; the frontend
/// cache cohort and plan record it verbatim.
fn declared_package_manager(repository_root: &Path) -> Result<String, BuildFailure> {
    let value = read_tracked_json(repository_root, "package.json")?;
    let manager = value
        .get(FRONTEND_PACKAGE_MANAGER_KEY)
        .and_then(serde_json::Value::as_str)
        .filter(|manager| {
            manager.len() <= 64
                && manager
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'@' | b'.' | b'-'))
        })
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::SourceInputInvalid, "packageManager"))?;
    Ok(manager.to_owned())
}

/// Bundle identity from the tracked Tauri configuration. Only these four
/// fields reach the plan; the orchestrator never lets the configuration choose
/// resources or targets (ADR-0144).
fn application_identity(repository_root: &Path) -> Result<ApplicationIdentityInputs, BuildFailure> {
    let value = read_tracked_json(repository_root, HOST_TAURI_CONFIG)?;
    let text = |pointer: &str, subject: &'static str, valid: fn(&str) -> bool| {
        value
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .filter(|text| !text.is_empty() && text.len() <= 64 && valid(text))
            .map(str::to_owned)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::SourceInputInvalid, subject))
    };
    Ok(ApplicationIdentityInputs {
        product_name: text("/productName", "productName", |text| {
            text.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-' | b'_'))
        })?,
        bundle_identifier: text("/identifier", "identifier", |text| {
            text.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
            })
        })?,
        version: text("/version", "version", dotted_number)?,
        minimum_system_version: text(
            "/bundle/macOS/minimumSystemVersion",
            "minimumSystemVersion",
            dotted_number,
        )?,
    })
}

fn dotted_number(text: &str) -> bool {
    !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
}

pub(crate) fn collect_source_manifest(
    repository_root: &Path,
    roots: &[String],
) -> Result<SourceManifestV2, BuildFailure> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repository_root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .args(roots);
    let output = command
        .output()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "git-ls-files"))?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "git-ls-files",
        ));
    }

    // The source closure is the current working tree, including intentional
    // unstaged deletions. A tracked path that disappears after this observation
    // still fails when opened; a change between build phases changes the
    // re-collected manifest and prevents activation.
    let deleted_output = Command::new("git")
        .arg("-C")
        .arg(repository_root)
        .args(["ls-files", "-z", "--deleted", "--"])
        .args(roots)
        .output()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "git-ls-files"))?;
    if !deleted_output.status.success() || !deleted_output.stderr.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "git-ls-files",
        ));
    }
    let mut deleted = BTreeSet::new();
    for raw in deleted_output.stdout.split(|byte| *byte == 0) {
        if raw.is_empty() {
            continue;
        }
        let path = std::str::from_utf8(raw)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, "utf8-path"))?;
        validate_relative_path(path)?;
        deleted.insert(path.to_owned());
    }

    let mut paths = BTreeSet::new();
    for raw in output.stdout.split(|byte| *byte == 0) {
        if raw.is_empty() {
            continue;
        }
        let path = std::str::from_utf8(raw)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, "utf8-path"))?;
        validate_relative_path(path)?;
        if deleted.contains(path) {
            continue;
        }
        paths.insert(path.to_owned());
        if paths.len() > MAX_SOURCE_FILES {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                "source-file-count",
            ));
        }
    }
    if paths.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceInputInvalid,
            "empty-source-manifest",
        ));
    }

    let mut entries = Vec::with_capacity(paths.len());
    let mut total_bytes = 0u64;
    for path in paths {
        reject_symlink_ancestors(repository_root, Path::new(&path))?;
        let (bytes, mode, digest) = read_source_file(repository_root, &path)?;
        total_bytes = total_bytes.checked_add(bytes).ok_or_else(|| {
            BuildFailure::new(BuildFailureCode::SourceInputInvalid, "source-bytes")
        })?;
        if total_bytes > MAX_SOURCE_BYTES {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                "source-bytes",
            ));
        }
        entries.push(SourceEntryV2 {
            path,
            bytes: bytes.to_string(),
            unix_mode: format!("{:04o}", mode & 0o7777),
            sha256: digest,
        });
    }

    let content_sha256 = source_manifest_identity(&entries);
    Ok(SourceManifestV2 {
        schema_version: APPLICATION_BUILD_SOURCE_SCHEMA_V2.into(),
        entries,
        content_sha256,
    })
}

fn read_required_digest(
    repository_root: &Path,
    relative_path: &str,
) -> Result<Sha256Digest, BuildFailure> {
    validate_relative_path(relative_path)?;
    reject_symlink_ancestors(repository_root, Path::new(relative_path))?;
    let (_, _, digest) = read_source_file(repository_root, relative_path)?;
    Ok(digest)
}

fn read_source_file(
    repository_root: &Path,
    relative_path: &str,
) -> Result<(u64, u32, Sha256Digest), BuildFailure> {
    let path = repository_root.join(relative_path);
    let before = std::fs::symlink_metadata(&path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative_path))?;
    if !before.is_file() || before.file_type().is_symlink() {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceInputInvalid,
            relative_path,
        ));
    }
    let mut file = open_no_follow(&path, relative_path)?;
    let opened = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative_path))?;
    if object_identity(&before) != object_identity(&opened) {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            relative_path,
        ));
    }
    if opened.len() > MAX_SOURCE_FILE_BYTES {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceInputInvalid,
            "source-file-bytes",
        ));
    }
    let mut digest = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative_path))?;
        if read == 0 {
            break;
        }
        bytes = bytes.checked_add(read as u64).ok_or_else(|| {
            BuildFailure::new(BuildFailureCode::SourceInputInvalid, "source-file-bytes")
        })?;
        if bytes > MAX_SOURCE_FILE_BYTES {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                "source-file-bytes",
            ));
        }
        digest.update(&buffer[..read]);
    }
    let after = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, relative_path))?;
    if object_identity(&opened) != object_identity(&after) || bytes != opened.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            relative_path,
        ));
    }
    Ok((
        opened.len(),
        opened.permissions().mode(),
        hex_digest(&digest.finalize()),
    ))
}

fn open_no_follow(path: &Path, subject: &str) -> Result<File, BuildFailure> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceInputInvalid, subject))
}

fn reject_symlink_ancestors(root: &Path, relative_path: &Path) -> Result<(), BuildFailure> {
    let mut current = root.to_path_buf();
    let component_count = relative_path.components().count();
    for (index, component) in relative_path.components().enumerate() {
        let Component::Normal(component) = component else {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                "source-path",
            ));
        };
        current.push(component);
        let metadata = std::fs::symlink_metadata(&current).map_err(|_| {
            BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                relative_path.display().to_string(),
            )
        })?;
        if metadata.file_type().is_symlink() || (index + 1 < component_count && !metadata.is_dir())
        {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceInputInvalid,
                relative_path.display().to_string(),
            ));
        }
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> Result<(), BuildFailure> {
    let parsed = Path::new(path);
    if path.len() > 4_096
        || path.contains(['\n', '\r', '\0'])
        || parsed.is_absolute()
        || parsed.as_os_str().is_empty()
        || parsed
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        Err(BuildFailure::new(
            BuildFailureCode::SourceInputInvalid,
            "source-path",
        ))
    } else {
        Ok(())
    }
}

fn object_identity(metadata: &std::fs::Metadata) -> (u64, u64, u64, i64, i64, i64, i64) {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

fn source_manifest_identity(entries: &[SourceEntryV2]) -> Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-application-build-source-v2\0");
    material.update((entries.len() as u64).to_be_bytes());
    for entry in entries {
        update_length_prefixed(&mut material, entry.path.as_bytes());
        update_length_prefixed(&mut material, entry.unix_mode.as_bytes());
        update_length_prefixed(&mut material, entry.bytes.as_bytes());
        update_length_prefixed(&mut material, entry.sha256.0.as_bytes());
    }
    hex_digest(&material.finalize())
}

fn hex_digest(bytes: &[u8]) -> Sha256Digest {
    let mut text = String::with_capacity(bytes.len() * 2);
    use std::fmt::Write as _;
    for byte in bytes {
        write!(&mut text, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Sha256Digest(text)
}

fn update_length_prefixed(material: &mut Sha256, value: &[u8]) {
    material.update((value.len() as u64).to_be_bytes());
    material.update(value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn selection_versions_require_their_exact_authoring_fields() {
        assert!(validate_selection_document(br#"{"schemaVersion":"prisena-build-selection-v1","formats":["parquet"],"query":true,"generate":[]}"#).is_ok());
        assert!(validate_selection_document(br#"{"schemaVersion":"prisena-build-selection-v2","plugins":["parquet"],"formats":[],"query":true,"generate":[]}"#).is_ok());
        assert!(validate_selection_document(br#"{"schemaVersion":"prisena-build-selection-v1","plugins":[],"formats":["parquet"],"query":true,"generate":[]}"#).is_err());
        assert!(validate_selection_document(br#"{"schemaVersion":"prisena-build-selection-v2","formats":["orc"],"query":true,"generate":[]}"#).is_err());
    }

    fn git(root: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn tracked_and_untracked_nonignored_files_are_hashed_in_path_order() {
        let temp = tempfile::tempdir().unwrap();
        git(temp.path(), &["init", "--quiet"]);
        std::fs::create_dir(temp.path().join("src")).unwrap();
        std::fs::write(temp.path().join("src/b.rs"), b"b").unwrap();
        std::fs::write(temp.path().join("src/a.rs"), b"a").unwrap();
        std::fs::write(temp.path().join(".gitignore"), b"src/ignored\n").unwrap();
        std::fs::write(temp.path().join("src/ignored"), b"x").unwrap();
        git(temp.path(), &["add", "src/a.rs"]);

        let manifest = collect_source_manifest(temp.path(), &["src".into()]).unwrap();
        assert_eq!(
            manifest
                .entries
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["src/a.rs", "src/b.rs"]
        );
        let repeated = collect_source_manifest(temp.path(), &["src".into()]).unwrap();
        assert_eq!(manifest.content_sha256, repeated.content_sha256);

        std::fs::remove_file(temp.path().join("src/a.rs")).unwrap();
        let removed = collect_source_manifest(temp.path(), &["src".into()]).unwrap();
        assert_eq!(removed.entries.len(), 1);
        assert_eq!(removed.entries[0].path, "src/b.rs");
        assert_ne!(manifest.content_sha256, removed.content_sha256);
        git(temp.path(), &["add", "-u"]);
        let staged = collect_source_manifest(temp.path(), &["src".into()]).unwrap();
        assert_eq!(removed.content_sha256, staged.content_sha256);
    }

    #[test]
    fn source_symlinks_are_rejected_instead_of_hashed() {
        let temp = tempfile::tempdir().unwrap();
        git(temp.path(), &["init", "--quiet"]);
        std::fs::create_dir(temp.path().join("src")).unwrap();
        std::fs::write(temp.path().join("outside"), b"x").unwrap();
        symlink("../outside", temp.path().join("src/link")).unwrap();
        let failure = collect_source_manifest(temp.path(), &["src".into()]).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::SourceInputInvalid);
    }

    #[test]
    fn oversized_source_file_is_rejected_before_allocation() {
        let temp = tempfile::tempdir().unwrap();
        git(temp.path(), &["init", "--quiet"]);
        std::fs::create_dir(temp.path().join("src")).unwrap();
        let file = File::create(temp.path().join("src/large.bin")).unwrap();
        file.set_len(MAX_SOURCE_FILE_BYTES + 1).unwrap();
        let failure = collect_source_manifest(temp.path(), &["src".into()]).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::SourceInputInvalid);
        assert_eq!(failure.subject, "source-file-bytes");
    }
}
