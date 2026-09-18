use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{GenerationError, JavaRuntime};

const MANIFEST_NAME: &str = "manifest.json";
const JAVA_NAME: &str = "runtime/bin/java";
const MODULES_NAME: &str = "runtime/lib/modules";
const JAR_NAME: &str = "generator-writers.jar";
const LOCK_NAME: &str = "dependencies.lock.json";
const NOTICE_NAME: &str = "THIRD_PARTY_NOTICES.md";
const JAVA_VERSION: &str = "17.0.20.1+1";
const MAVEN_VERSION: &str = "3.9.11";
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_RESOURCE_ENTRIES: usize = 10_000;
const MAX_RESOURCE_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_LINK_TARGET_BYTES: usize = 1024;

/// The exact admitted bundled JVM helper closure for Hudi generation.
///
/// Admission verifies the complete prepared resource inventory against its
/// manifest; every launch rechecks the retained identity of the Java launcher
/// and the helper JAR before the child starts.
#[derive(Clone, Debug)]
pub struct HudiRuntime {
    root: PathBuf,
    java: PathBuf,
    helper_jar: PathBuf,
    java_identity: Arc<FileIdentity>,
    jar_identity: Arc<FileIdentity>,
    input_fingerprint: String,
}

#[derive(Debug)]
struct FileIdentity {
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
    architecture: String,
    input_fingerprint: String,
    java_version: String,
    java_source: String,
    java_source_sha256: String,
    maven_version: String,
    maven_source_sha512: String,
    runtime_modules: Vec<String>,
    files: Vec<ManifestFile>,
    directories: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManifestFile {
    path: String,
    kind: ManifestFileKind,
    sha256: String,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
enum ManifestFileKind {
    File,
    Symlink,
}

struct ResourceInventory {
    files: Vec<ManifestFile>,
    directories: Vec<String>,
}

impl HudiRuntime {
    /// Admit one complete copied JVM helper resource closure. The returned
    /// runtime retains the launcher and JAR identities and rechecks them
    /// before every launch.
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
        validate_manifest(&manifest)?;
        let actual = inventory(&root)?;
        let mut expected_files = manifest.files.clone();
        expected_files.sort_by(|left, right| left.path.cmp(&right.path));
        let mut expected_directories = manifest.directories.clone();
        expected_directories.sort();
        if actual.files != expected_files || actual.directories != expected_directories {
            return Err(resource_mismatch());
        }
        let java = root.join(JAVA_NAME);
        let helper_jar = root.join(JAR_NAME);
        let java_identity = FileIdentity::capture(&java, true)?;
        let jar_identity = FileIdentity::capture(&helper_jar, false)?;
        Ok(Self {
            root,
            java,
            helper_jar,
            java_identity: Arc::new(java_identity),
            jar_identity: Arc::new(jar_identity),
            input_fingerprint: manifest.input_fingerprint,
        })
    }

    pub fn resource_root(&self) -> &Path {
        &self.root
    }

    pub fn is_available(&self) -> bool {
        self.java_identity.validate(&self.java).is_ok()
            && self.jar_identity.validate(&self.helper_jar).is_ok()
    }

    pub fn protocol_version(&self) -> u32 {
        2
    }

    pub fn java_version(&self) -> &'static str {
        JAVA_VERSION
    }

    pub fn architecture(&self) -> &'static str {
        resource_architecture()
    }

    pub fn input_fingerprint(&self) -> &str {
        &self.input_fingerprint
    }

    /// Rechecks both launch files against their admitted identity and returns
    /// the exact paths one child may be started from.
    pub(crate) fn java_runtime(&self) -> Result<JavaRuntime, GenerationError> {
        self.java_identity.validate(&self.java)?;
        self.jar_identity.validate(&self.helper_jar)?;
        Ok(JavaRuntime {
            java: self.java.clone(),
            helper_jar: self.helper_jar.clone(),
        })
    }
}

fn validate_manifest(manifest: &ResourceManifest) -> Result<(), GenerationError> {
    if manifest.version != 2
        || manifest.protocol_version != 2
        || manifest.architecture != resource_architecture()
        || !valid_sha256(&manifest.input_fingerprint)
        || manifest.java_version != JAVA_VERSION
        || manifest.java_source.is_empty()
        || manifest.java_source.len() > MAX_LINK_TARGET_BYTES
        || !valid_sha256(&manifest.java_source_sha256)
        || manifest.maven_version != MAVEN_VERSION
        || !valid_sha512(&manifest.maven_source_sha512)
        || manifest.runtime_modules.is_empty()
        || manifest
            .runtime_modules
            .iter()
            .any(|module| module.is_empty() || !valid_relative_path(module))
        || manifest.files.is_empty()
        || manifest.directories.is_empty()
        || manifest.files.len() + manifest.directories.len() > MAX_RESOURCE_ENTRIES
    {
        return Err(resource_mismatch());
    }
    let mut seen = BTreeSet::new();
    for file in &manifest.files {
        if !valid_relative_path(&file.path)
            || file.path == MANIFEST_NAME
            || !valid_sha256(&file.sha256)
            || !seen.insert(file.path.as_str())
        {
            return Err(resource_mismatch());
        }
        match (file.kind, file.target.as_deref()) {
            (ManifestFileKind::File, None) => {}
            (ManifestFileKind::Symlink, Some(target))
                if !target.is_empty() && target.len() <= MAX_LINK_TARGET_BYTES => {}
            _ => return Err(resource_mismatch()),
        }
    }
    for directory in &manifest.directories {
        if !valid_relative_path(directory) || !seen.insert(directory.as_str()) {
            return Err(resource_mismatch());
        }
    }
    let regular_files = manifest
        .files
        .iter()
        .filter(|file| file.kind == ManifestFileKind::File)
        .map(|file| file.path.as_str())
        .collect::<BTreeSet<_>>();
    if ![JAVA_NAME, MODULES_NAME, JAR_NAME, LOCK_NAME, NOTICE_NAME]
        .iter()
        .all(|required| regular_files.contains(required))
    {
        return Err(resource_mismatch());
    }
    Ok(())
}

impl FileIdentity {
    fn capture(path: &Path, executable: bool) -> Result<Self, GenerationError> {
        let metadata = fs::symlink_metadata(path).map_err(resource_unavailable)?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_RESOURCE_FILE_BYTES
            || (executable && metadata.permissions().mode() & 0o111 == 0)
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

/// Inventories the copied resource tree without following directory links.
/// A file link must resolve to a regular file inside the tree; its digest is
/// the resolved content, matching the preparation script.
fn inventory(root: &Path) -> Result<ResourceInventory, GenerationError> {
    let mut files = Vec::new();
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
                let target = fs::read_link(&path).map_err(resource_unavailable)?;
                let target = target.to_str().ok_or_else(resource_mismatch)?.to_owned();
                if target.is_empty() || target.len() > MAX_LINK_TARGET_BYTES {
                    return Err(resource_mismatch());
                }
                let resolved = path.canonicalize().map_err(|_| resource_mismatch())?;
                if !resolved.starts_with(root)
                    || !fs::symlink_metadata(&resolved)
                        .map_err(resource_unavailable)?
                        .is_file()
                {
                    return Err(resource_mismatch());
                }
                files.push(ManifestFile {
                    path: relative,
                    kind: ManifestFileKind::Symlink,
                    sha256: hex_digest(digest_file(&resolved)?),
                    target: Some(target),
                });
            } else if metadata.is_dir() {
                directories.push(relative);
                pending.push(path);
            } else if metadata.is_file() {
                if relative != MANIFEST_NAME {
                    files.push(ManifestFile {
                        path: relative,
                        kind: ManifestFileKind::File,
                        sha256: hex_digest(digest_file(&path)?),
                        target: None,
                    });
                }
            } else {
                return Err(resource_mismatch());
            }
            if files.len() + directories.len() > MAX_RESOURCE_ENTRIES {
                return Err(resource_mismatch());
            }
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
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
        && value.len() <= 1024
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && !value.contains(['\\', '\0'])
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

fn valid_sha512(value: &str) -> bool {
    value.len() == 128 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        "The bundled Hudi generation runtime is unavailable.",
    )
}

fn resource_mismatch() -> GenerationError {
    GenerationError::new(
        "runtimeIdentityMismatch",
        "The bundled Hudi generation resources no longer match their admitted identity.",
    )
}
