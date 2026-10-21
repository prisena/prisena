//! A complete, no-follow, bounded input check shared by every fixture loader.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Return the exact verified payload bytes, keyed below `fixtures/`. The
/// inventory and license are control files; every other file must be listed.
pub fn verified_official_fixtures() -> Result<BTreeMap<String, Vec<u8>>, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let inventory: Value = serde_json::from_str(include_str!("../fixtures/inventory.json"))
        .map_err(|error| error.to_string())?;
    let entries = inventory["files"]
        .as_array()
        .ok_or("missing inventory files")?;
    if entries.len() != 66 {
        return Err("unexpected official fixture inventory size".into());
    }
    let mut expected = BTreeMap::new();
    for entry in entries {
        let path = entry["path"]
            .as_str()
            .and_then(|path| path.strip_prefix("fixtures/"))
            .ok_or("invalid inventory path")?;
        if path.len() > 1024
            || !Path::new(path)
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err("inventory path is not a bounded relative member".into());
        }
        if expected.insert(path.to_owned(), entry).is_some() {
            return Err("duplicate official fixture inventory path".into());
        }
    }
    let mut actual = BTreeSet::new();
    let mut visited = 0;
    walk(&root, &root, &mut actual, &mut visited)?;
    if actual != expected.keys().cloned().collect() {
        return Err("official fixture tree differs from the complete inventory".into());
    }
    let mut result = BTreeMap::new();
    let mut total = 0_u64;
    for (path, entry) in expected {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(root.join(&path))
            .map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("official fixture descriptor is not a regular file".into());
        }
        let length = metadata.len();
        total = total.checked_add(length).ok_or("fixture byte overflow")?;
        if length > 128 * 1024 || total > 256 * 1024 || Some(length) != entry["bytes"].as_u64() {
            return Err(format!("official fixture byte bound differs: {path}"));
        }
        let mut bytes = Vec::new();
        file.take(length + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 != length
            || entry["sha256"].as_str() != Some(format!("{:x}", Sha256::digest(&bytes)).as_str())
        {
            return Err(format!("official fixture digest differs: {path}"));
        }
        result.insert(path, bytes);
    }
    Ok(result)
}

fn walk(
    root: &Path,
    directory: &Path,
    actual: &mut BTreeSet<String>,
    visited: &mut usize,
) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(directory).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("fixture directory is not a real directory".into());
    }
    for entry in std::fs::read_dir(directory).map_err(|error| error.to_string())? {
        *visited += 1;
        if *visited > 128 {
            return Err("fixture tree entry bound exceeded".into());
        }
        let path = entry.map_err(|error| error.to_string())?.path();
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() {
            return Err("symbolic links are not official fixtures".into());
        }
        if metadata.is_dir() {
            walk(root, &path, actual, visited)?;
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_str()
                .ok_or("fixture path is not UTF-8")?
                .to_owned();
            if !matches!(relative.as_str(), "inventory.json" | "LICENSE.txt") {
                actual.insert(relative);
            }
        } else {
            return Err("official fixture is not a regular file".into());
        }
    }
    Ok(())
}
