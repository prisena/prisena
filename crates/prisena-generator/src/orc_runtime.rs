use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::GenerationError;

const MANIFEST_NAME: &str = "manifest.json";
const WRITER_NAME: &str = "prisena-orc-writer";
const LOCK_NAME: &str = "sources.lock.json";
const NOTICE_NAME: &str = "THIRD_PARTY_NOTICES.md";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_RESOURCE_ENTRIES: usize = 128;
const MAX_RESOURCE_FILE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct OrcRuntime {
    root: PathBuf,
    writer: PathBuf,
    writer_identity: Arc<WriterIdentity>,
    input_fingerprint: String,
}

#[derive(Debug)]
struct WriterIdentity {
    device: u64,
    inode: u64,
    bytes: u64,
    mode: u32,
    sha256: [u8; 32],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResourceManifest {
    version: u32,
    protocol_version: u32,
    orc_version: String,
    architecture: String,
    input_fingerprint: String,
    files: BTreeMap<String, String>,
    directories: Vec<String>,
}

struct ResourceInventory {
    files: BTreeMap<String, String>,
    directories: Vec<String>,
}

impl OrcRuntime {
    /// Admit one complete copied ORC resource closure. The returned runtime
    /// retains the writer's exact identity and rechecks it before every launch.
    pub fn admit_resource_root(root: impl AsRef<Path>) -> Result<Self, GenerationError> {
        let root = root.as_ref();
        let root_metadata = fs::symlink_metadata(root).map_err(resource_unavailable)?;
        if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
            return Err(resource_mismatch());
        }
        let root = root.canonicalize().map_err(resource_unavailable)?;
        let manifest_path = root.join(MANIFEST_NAME);
        let manifest_metadata =
            fs::symlink_metadata(&manifest_path).map_err(resource_unavailable)?;
        if manifest_metadata.file_type().is_symlink()
            || !manifest_metadata.is_file()
            || manifest_metadata.len() == 0
            || manifest_metadata.len() > MAX_MANIFEST_BYTES
        {
            return Err(resource_mismatch());
        }
        let mut manifest_bytes = Vec::with_capacity(manifest_metadata.len() as usize);
        File::open(&manifest_path)
            .and_then(|mut file| file.read_to_end(&mut manifest_bytes))
            .map_err(resource_unavailable)?;
        let manifest: ResourceManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|_| resource_mismatch())?;
        if manifest.version != 1
            || manifest.protocol_version != 2
            || manifest.orc_version != "2.3.1"
            || manifest.architecture != resource_architecture()
            || !valid_sha256(&manifest.input_fingerprint)
            || manifest.files.len() + manifest.directories.len() > MAX_RESOURCE_ENTRIES
            || manifest
                .files
                .iter()
                .any(|(path, digest)| !valid_relative_path(path) || !valid_sha256(digest))
            || manifest
                .directories
                .iter()
                .any(|path| !valid_relative_path(path))
            || manifest.directories.iter().collect::<BTreeSet<_>>().len()
                != manifest.directories.len()
        {
            return Err(resource_mismatch());
        }
        let actual = inventory(&root)?;
        if actual.files != manifest.files
            || actual.directories != manifest.directories
            || !actual.files.contains_key(WRITER_NAME)
            || !actual.files.contains_key(LOCK_NAME)
            || !actual.files.contains_key(NOTICE_NAME)
            || !actual
                .files
                .keys()
                .any(|path| path.starts_with("licenses/"))
        {
            return Err(resource_mismatch());
        }
        let writer = root.join(WRITER_NAME);
        let writer_identity = WriterIdentity::capture(&writer)?;
        Ok(Self {
            root,
            writer,
            writer_identity: Arc::new(writer_identity),
            input_fingerprint: manifest.input_fingerprint,
        })
    }

    pub fn resource_root(&self) -> &Path {
        &self.root
    }

    pub fn is_available(&self) -> bool {
        self.writer_identity.validate(&self.writer).is_ok()
    }

    pub fn protocol_version(&self) -> u32 {
        2
    }

    pub fn orc_version(&self) -> &'static str {
        "2.3.1"
    }

    pub fn architecture(&self) -> &'static str {
        resource_architecture()
    }

    pub fn input_fingerprint(&self) -> &str {
        &self.input_fingerprint
    }

    pub(crate) fn writer_path(&self) -> Result<&Path, GenerationError> {
        self.writer_identity.validate(&self.writer)?;
        Ok(&self.writer)
    }
}

impl WriterIdentity {
    fn capture(path: &Path) -> Result<Self, GenerationError> {
        let metadata = fs::symlink_metadata(path).map_err(resource_unavailable)?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_RESOURCE_FILE_BYTES
            || metadata.permissions().mode() & 0o111 == 0
        {
            return Err(resource_mismatch());
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            bytes: metadata.len(),
            mode: metadata.permissions().mode(),
            sha256: digest_file(path)?,
        })
    }

    fn validate(&self, path: &Path) -> Result<(), GenerationError> {
        let metadata = fs::symlink_metadata(path).map_err(resource_unavailable)?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.dev() != self.device
            || metadata.ino() != self.inode
            || metadata.len() != self.bytes
            || metadata.permissions().mode() != self.mode
            || digest_file(path)? != self.sha256
        {
            return Err(resource_mismatch());
        }
        Ok(())
    }
}

fn inventory(root: &Path) -> Result<ResourceInventory, GenerationError> {
    let mut files = BTreeMap::new();
    let mut directories = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let mut entries = fs::read_dir(&directory)
            .map_err(resource_unavailable)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(resource_unavailable)?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(resource_unavailable)?;
            let relative = relative_path(root, &path)?;
            if metadata.file_type().is_symlink() {
                return Err(resource_mismatch());
            }
            if metadata.is_dir() {
                directories.push(relative);
                pending.push(path);
            } else if metadata.is_file() {
                if relative != MANIFEST_NAME {
                    files.insert(relative, hex_digest(digest_file(&path)?));
                }
            } else {
                return Err(resource_mismatch());
            }
            if files.len() + directories.len() > MAX_RESOURCE_ENTRIES {
                return Err(resource_mismatch());
            }
        }
    }
    directories.sort();
    Ok(ResourceInventory { files, directories })
}

fn relative_path(root: &Path, path: &Path) -> Result<String, GenerationError> {
    let relative = path.strip_prefix(root).map_err(|_| resource_mismatch())?;
    let components = relative
        .components()
        .map(|component| component.as_os_str().to_str().ok_or_else(resource_mismatch))
        .collect::<Result<Vec<_>, _>>()?;
    let value = components.join("/");
    if valid_relative_path(&value) {
        Ok(value)
    } else {
        Err(resource_mismatch())
    }
}

fn valid_relative_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8_192
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && !value.contains(['\\', '%', '?', '#'])
        && value
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
        && !value.chars().any(char::is_control)
}

fn resource_architecture() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        value => value,
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn digest_file(path: &Path) -> Result<[u8; 32], GenerationError> {
    let mut file = File::open(path).map_err(resource_unavailable)?;
    let mut digest = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(resource_unavailable)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or_else(resource_mismatch)?;
        if total > MAX_RESOURCE_FILE_BYTES {
            return Err(resource_mismatch());
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

fn hex_digest(digest: [u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn resource_unavailable(_error: impl std::fmt::Display) -> GenerationError {
    GenerationError::new(
        "runtimeUnavailable",
        "The bundled ORC generation runtime is unavailable.",
    )
}

fn resource_mismatch() -> GenerationError {
    GenerationError::new(
        "runtimeIdentityMismatch",
        "The bundled ORC generation resources no longer match their admitted identity.",
    )
}
