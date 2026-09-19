//! Bounded tree walking, copying, measuring and atomic replacement shared by
//! staging, application assembly and verification. Every walk rejects
//! symlinks (except the contained helper symlinks it materializes), special
//! files and empty directories; every write creates a new file and re-measures
//! it so a race during copy cannot leave a mismeasured artifact behind.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use prisena_format_plugin_contract::{
    MAX_ARTIFACT_FILE_BYTES, MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY,
};
use sha2::{Digest, Sha256};

use crate::identity::hex_digest;
use crate::model::{
    BuildFailure, BuildFailureCode, PreparedFile, PreparedFileContent, PreparedTree,
};

pub(crate) const MAX_STAGED_FILES: usize = 4_096;
pub(crate) const MAX_STAGED_BYTES: u64 = MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FileMeasurement {
    pub bytes: u64,
    pub unix_mode: u32,
    pub sha256: prisena_format_plugin_contract::Sha256Digest,
}

pub(crate) struct TreeSource {
    pub relative_path: PathBuf,
    pub source_path: PathBuf,
    pub measurement: FileMeasurement,
}

pub(crate) fn replace_active_tree(staging: &Path, active: &Path) -> Result<(), BuildFailure> {
    if fs::symlink_metadata(active).is_ok() {
        swap_directories(staging, active)?;
        remove_path_without_following(staging)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "old-active"))?;
    } else {
        fs::rename(staging, active)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "active-rename"))?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn swap_directories(left: &Path, right: &Path) -> Result<(), BuildFailure> {
    let left = CString::new(left.as_os_str().as_bytes())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "stage-path"))?;
    let right = CString::new(right.as_os_str().as_bytes())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "active-path"))?;
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            left.as_ptr(),
            libc::AT_FDCWD,
            right.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "active-swap",
        ))
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn swap_directories(_left: &Path, _right: &Path) -> Result<(), BuildFailure> {
    Err(BuildFailure::new(
        BuildFailureCode::UnsupportedPlatform,
        "atomic-swap",
    ))
}

pub(crate) fn ensure_workspace_directory(
    repository_root: &Path,
    relative_path: &Path,
) -> Result<(), BuildFailure> {
    validate_relative_path(relative_path)?;
    let mut current = repository_root.to_path_buf();
    for component in relative_path.components() {
        let Component::Normal(component) = component else {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "cache-path",
            ));
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::StagingFailed,
                        "cache-path",
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => {
                return Err(BuildFailure::new(
                    BuildFailureCode::StagingFailed,
                    "cache-path",
                ));
            }
        }
    }
    let absolute = repository_root.join(relative_path);
    fs::create_dir_all(&absolute)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
    let canonical = absolute
        .canonicalize()
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
    if !canonical.starts_with(repository_root) {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "cache-boundary",
        ));
    }
    Ok(())
}

pub(crate) fn collect_tree_sources(root: &Path) -> Result<Vec<TreeSource>, BuildFailure> {
    collect_tree_sources_with_options(root, false)
}

pub(crate) fn collect_tree_sources_with_options(
    root: &Path,
    materialize_file_symlinks: bool,
) -> Result<Vec<TreeSource>, BuildFailure> {
    fn visit(
        root: &Path,
        boundary: &Path,
        directory: &Path,
        materialize_file_symlinks: bool,
        files: &mut Vec<TreeSource>,
        total: &mut u64,
    ) -> Result<bool, BuildFailure> {
        let metadata = fs::symlink_metadata(directory)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                "tree",
            ));
        }
        let mut entries = fs::read_dir(directory)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
        entries.sort_by_key(|entry| entry.file_name());
        let mut nonempty = false;
        for entry in entries {
            nonempty = true;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                if !visit(
                    root,
                    boundary,
                    &path,
                    materialize_file_symlinks,
                    files,
                    total,
                )? {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "empty-directory",
                    ));
                }
            } else if metadata.is_file() && !metadata.file_type().is_symlink() {
                if files.len() >= MAX_STAGED_FILES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "file-count",
                    ));
                }
                let measurement = measure_regular_file(&path, MAX_ARTIFACT_FILE_BYTES)?;
                *total = total.checked_add(measurement.bytes).ok_or_else(|| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-bytes")
                })?;
                if *total > MAX_STAGED_BYTES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-bytes",
                    ));
                }
                let relative = path.strip_prefix(root).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-path")
                })?;
                validate_relative_path(relative)?;
                files.push(TreeSource {
                    relative_path: relative.to_path_buf(),
                    source_path: path,
                    measurement,
                });
            } else if metadata.file_type().is_symlink() && materialize_file_symlinks {
                let target = fs::read_link(&path).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-symlink")
                })?;
                if target.is_absolute() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-symlink",
                    ));
                }
                let source_path = path.canonicalize().map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-symlink")
                })?;
                if !source_path.starts_with(boundary) {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-symlink-boundary",
                    ));
                }
                let measurement = measure_regular_file(&source_path, MAX_ARTIFACT_FILE_BYTES)?;
                *total = total.checked_add(measurement.bytes).ok_or_else(|| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-bytes")
                })?;
                if files.len() >= MAX_STAGED_FILES || *total > MAX_STAGED_BYTES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-bound",
                    ));
                }
                let relative = path.strip_prefix(root).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-path")
                })?;
                validate_relative_path(relative)?;
                files.push(TreeSource {
                    relative_path: relative.to_path_buf(),
                    source_path,
                    measurement,
                });
            } else {
                return Err(BuildFailure::new(
                    BuildFailureCode::ActiveTreeMismatch,
                    "special-file",
                ));
            }
        }
        Ok(nonempty)
    }

    let boundary = root
        .canonicalize()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
    let mut files = Vec::new();
    let mut total = 0;
    if !visit(
        root,
        &boundary,
        root,
        materialize_file_symlinks,
        &mut files,
        &mut total,
    )? {
        return Err(BuildFailure::new(
            BuildFailureCode::ActiveTreeMismatch,
            "empty-tree",
        ));
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

pub(crate) fn validate_prepared_tree(tree: &PreparedTree) -> Result<(), BuildFailure> {
    if tree.files.is_empty() || tree.files.len() > MAX_STAGED_FILES {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "prepared-file-count",
        ));
    }
    let mut paths = BTreeSet::new();
    let mut folded = BTreeSet::new();
    let mut total = 0u64;
    for file in &tree.files {
        validate_relative_path(&file.relative_path)?;
        let path = file.relative_path.to_string_lossy().into_owned();
        if !paths.insert(path.clone()) || !folded.insert(path.to_ascii_lowercase()) {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "duplicate-artifact",
            ));
        }
        let bytes = match &file.content {
            PreparedFileContent::Bytes(bytes) => bytes.len() as u64,
            PreparedFileContent::Copy(path) => {
                measure_regular_file(path, MAX_ARTIFACT_FILE_BYTES)?.bytes
            }
        };
        total = total
            .checked_add(bytes)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "prepared-bytes"))?;
        if total > MAX_STAGED_BYTES || file.unix_mode & !0o7777 != 0 || file.unix_mode & 0o600 == 0
        {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "prepared-artifact",
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_relative_path(path: &Path) -> Result<(), BuildFailure> {
    let text = path.to_str();
    if path.as_os_str().as_bytes().len() > 4_096
        || text.is_none_or(|text| text.contains(['\n', '\r', '\0']))
        || path.is_absolute()
        || path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "artifact-path",
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn write_prepared_file(
    path: &Path,
    prepared: &PreparedFile,
) -> Result<(), BuildFailure> {
    match &prepared.content {
        PreparedFileContent::Bytes(bytes) => write_new_file(path, bytes, prepared.unix_mode),
        PreparedFileContent::Copy(source) => copy_new_file(source, path, prepared.unix_mode),
    }
}

pub(crate) fn copy_new_file(
    source: &Path,
    destination: &Path,
    unix_mode: u32,
) -> Result<(), BuildFailure> {
    let before_identity = path_file_identity(source)?;
    let before = measure_regular_file(source, MAX_ARTIFACT_FILE_BYTES)?;
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(source)
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?;
    let opened_identity = object_identity(
        &input
            .metadata()
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?,
    );
    if opened_identity != before_identity {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "copy-source",
        ));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(unix_mode)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(destination)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    }
    output
        .sync_all()
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    fs::set_permissions(destination, fs::Permissions::from_mode(unix_mode))
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-mode"))?;
    let after_identity = object_identity(
        &input
            .metadata()
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?,
    );
    if after_identity != opened_identity {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "copy-source",
        ));
    }
    let copied = measure_regular_file(destination, MAX_ARTIFACT_FILE_BYTES)?;
    if copied.bytes != before.bytes || copied.sha256 != before.sha256 {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "copy-verification",
        ));
    }
    Ok(())
}

pub(crate) fn write_new_file(
    path: &Path,
    bytes: &[u8],
    unix_mode: u32,
) -> Result<(), BuildFailure> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(unix_mode)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-artifact"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-artifact"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(unix_mode))
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-mode"))
}

pub(crate) fn write_or_verify(path: &Path, bytes: &[u8]) -> Result<(), BuildFailure> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(mut file) => file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-report")),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let actual = read_small_regular_file(path, 64 * 1024 * 1024)?;
            if actual == bytes {
                Ok(())
            } else {
                Err(BuildFailure::new(
                    BuildFailureCode::ReceiptMismatch,
                    "existing-report",
                ))
            }
        }
        Err(_) => Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "write-report",
        )),
    }
}

pub(crate) fn read_small_regular_file(path: &Path, maximum: u64) -> Result<Vec<u8>, BuildFailure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "file"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > maximum {
        return Err(BuildFailure::new(
            BuildFailureCode::ReceiptMismatch,
            "file-type",
        ));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "file"))?;
    let opened = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    let capacity = usize::try_from(opened.len())
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file-size"))?;
    let mut bytes = Vec::with_capacity(capacity);
    file.read_to_end(&mut bytes)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    let after = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    if opened.dev() != after.dev()
        || opened.ino() != after.ino()
        || opened.len() != after.len()
        || opened.mtime() != after.mtime()
        || opened.mtime_nsec() != after.mtime_nsec()
        || bytes.len() as u64 != opened.len()
    {
        return Err(BuildFailure::new(BuildFailureCode::SourceChanged, "file"));
    }
    Ok(bytes)
}

pub(crate) fn measure_regular_file(
    path: &Path,
    maximum: u64,
) -> Result<FileMeasurement, BuildFailure> {
    let before = path_file_identity(path)?;
    if before.2 > maximum {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "artifact-size",
        ));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "artifact"))?;
    let opened_metadata = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
    if object_identity(&opened_metadata) != before {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "artifact",
        ));
    }
    let mut digest = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
        if read == 0 {
            break;
        }
        bytes = bytes
            .checked_add(read as u64)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact-size"))?;
        if bytes > maximum {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "artifact-size",
            ));
        }
        digest.update(&buffer[..read]);
    }
    let after_metadata = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
    if object_identity(&after_metadata) != before || bytes != before.2 {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "artifact",
        ));
    }
    Ok(FileMeasurement {
        bytes,
        unix_mode: after_metadata.permissions().mode(),
        sha256: hex_digest(&digest.finalize()),
    })
}

pub(crate) type ObjectIdentity = (u64, u64, u64, i64, i64, i64, i64);

pub(crate) fn path_file_identity(path: &Path) -> Result<ObjectIdentity, BuildFailure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "artifact"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(BuildFailure::new(
            BuildFailureCode::ReceiptMismatch,
            "artifact-type",
        ));
    }
    Ok(object_identity(&metadata))
}

pub(crate) fn object_identity(metadata: &fs::Metadata) -> ObjectIdentity {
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

pub(crate) fn remove_path_without_following(path: &Path) -> Result<(), std::io::Error> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Atomically replace one small file (a receipt) through a sibling temporary
/// and rename, so a reader never observes a partial document.
pub(crate) fn replace_file(path: &Path, bytes: &[u8], unix_mode: u32) -> Result<(), BuildFailure> {
    let parent = path
        .parent()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "file-parent"))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "file-name"))?;
    let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    if fs::symlink_metadata(&temporary).is_ok() {
        remove_path_without_following(&temporary)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "file-temporary"))?;
    }
    write_new_file(&temporary, bytes, unix_mode)?;
    if fs::rename(&temporary, path).is_err() {
        let _ = remove_path_without_following(&temporary);
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "file-replace",
        ));
    }
    Ok(())
}

/// A file with a measured identity, relative to the tree it was collected in.
pub(crate) struct MeasuredFile {
    pub relative_path: PathBuf,
    pub measurement: FileMeasurement,
}

/// Every regular file below `root` (no links, specials or empty directories).
pub(crate) fn measure_tree(root: &Path) -> Result<Vec<MeasuredFile>, BuildFailure> {
    Ok(collect_tree_sources(root)?
        .into_iter()
        .map(|source| MeasuredFile {
            relative_path: source.relative_path,
            measurement: source.measurement,
        })
        .collect())
}

/// Reject any executable whose Mach-O header does not name the planned
/// architecture, including fat binaries and foreign objects. The orchestrator
/// never lets a thin application carry the other slice (ADR-0144).
pub(crate) fn verify_macho_architecture(
    path: &Path,
    platform: &prisena_format_plugin_contract::PlatformIdentity,
) -> Result<(), BuildFailure> {
    const MH_MAGIC_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];
    const CPU_TYPE_X86_64: [u8; 4] = [0x07, 0x00, 0x00, 0x01];
    const CPU_TYPE_ARM64: [u8; 4] = [0x0c, 0x00, 0x00, 0x01];
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "executable"))?;
    let mut header = [0_u8; 8];
    file.read_exact(&mut header)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "executable-header"))?;
    let expected = match (
        platform.operating_system.as_str(),
        platform.architecture.as_str(),
    ) {
        ("macos", "aarch64") => CPU_TYPE_ARM64,
        ("macos", "x86_64") => CPU_TYPE_X86_64,
        _ => {
            return Err(BuildFailure::new(
                BuildFailureCode::UnsupportedPlatform,
                "executable-platform",
            ));
        }
    };
    if header[..4] != MH_MAGIC_64 || header[4..] != expected {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "executable-architecture",
        ));
    }
    Ok(())
}

/// The eight header bytes of a thin 64-bit Mach-O object for the platform.
#[cfg(test)]
pub(crate) fn macho_header(platform: &prisena_format_plugin_contract::PlatformIdentity) -> [u8; 8] {
    let cpu: [u8; 4] = if platform.architecture == "x86_64" {
        [0x07, 0x00, 0x00, 0x01]
    } else {
        [0x0c, 0x00, 0x00, 0x01]
    };
    let mut header = [0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0];
    header[4..].copy_from_slice(&cpu);
    header
}
