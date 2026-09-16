use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

use prisena_format_plugin_contract::{DirectoryMarkerKind, Sha256Digest};
use sha2::{Digest, Sha256};

use crate::validation::hex_digest;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FsErrorKind {
    InvalidRoot,
    Unavailable,
    Symlink,
    TooLarge,
    WrongType,
    Changed,
    Io,
}

#[derive(Debug)]
pub(crate) struct FsError {
    pub kind: FsErrorKind,
}

impl FsError {
    fn io(error: std::io::Error) -> Self {
        let kind = match error.raw_os_error() {
            Some(libc::ELOOP) => FsErrorKind::Symlink,
            Some(libc::ENOENT) | Some(libc::ENOTDIR) => FsErrorKind::Unavailable,
            _ => FsErrorKind::Io,
        };
        Self { kind }
    }
}

#[derive(Debug)]
pub(crate) struct SecureDirectory {
    descriptor: File,
    canonical_path: std::path::PathBuf,
}

#[derive(Debug)]
pub(crate) struct VerifiedFile {
    pub descriptor: File,
    pub stamp: ObjectStamp,
    pub bytes: u64,
    pub unix_mode: u32,
    pub sha256: Sha256Digest,
}

pub(crate) struct ExaminedDirectoryEntries {
    pub entries: Vec<(String, DirectoryMarkerKind)>,
    pub examined: usize,
}

impl VerifiedFile {
    #[allow(dead_code)]
    pub(crate) fn verify_unchanged(&self) -> Result<(), FsError> {
        if object_stamp(&self.descriptor)? == self.stamp {
            Ok(())
        } else {
            Err(FsError {
                kind: FsErrorKind::Changed,
            })
        }
    }

    #[allow(dead_code)]
    pub(crate) fn prepare_verified_clone(&self) -> Result<File, FsError> {
        self.verify_unchanged()?;
        let descriptor = self.descriptor.try_clone().map_err(FsError::io)?;
        if object_stamp(&descriptor)? != self.stamp {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        Ok(descriptor)
    }

    pub(crate) fn read_verified_bytes(&self, maximum: u64) -> Result<Vec<u8>, FsError> {
        self.verify_unchanged()?;
        if self.bytes > maximum {
            return Err(FsError {
                kind: FsErrorKind::TooLarge,
            });
        }
        let capacity = usize::try_from(self.bytes).map_err(|_| FsError {
            kind: FsErrorKind::TooLarge,
        })?;
        let mut bytes = vec![0_u8; capacity];
        let mut offset = 0usize;
        while offset < bytes.len() {
            let read = std::os::unix::fs::FileExt::read_at(
                &self.descriptor,
                &mut bytes[offset..],
                offset as u64,
            )
            .map_err(FsError::io)?;
            if read == 0 {
                return Err(FsError {
                    kind: FsErrorKind::Changed,
                });
            }
            offset += read;
        }
        self.verify_unchanged()?;
        Ok(bytes)
    }
}

struct DirectoryStream(*mut libc::DIR);

impl Drop for DirectoryStream {
    fn drop(&mut self) {
        unsafe { libc::closedir(self.0) };
    }
}

pub(crate) enum OpenedCandidate {
    File {
        descriptor: File,
        bytes: u64,
        before: ObjectStamp,
    },
    Directory {
        directory: SecureDirectory,
        before: ObjectStamp,
    },
}

impl OpenedCandidate {
    pub(crate) fn verify_unchanged(&self) -> Result<(), FsError> {
        let (descriptor, before) = match self {
            Self::File {
                descriptor, before, ..
            } => (descriptor, before),
            Self::Directory { directory, before } => (&directory.descriptor, before),
        };
        if object_stamp(descriptor)? == *before {
            Ok(())
        } else {
            Err(FsError {
                kind: FsErrorKind::Changed,
            })
        }
    }
}

impl SecureDirectory {
    pub(crate) fn try_clone(&self) -> Result<Self, FsError> {
        Ok(Self {
            descriptor: self.descriptor.try_clone().map_err(FsError::io)?,
            canonical_path: self.canonical_path.clone(),
        })
    }

    pub(crate) fn open_root(path: &Path) -> Result<Self, FsError> {
        if !path.is_absolute() {
            return Err(FsError {
                kind: FsErrorKind::InvalidRoot,
            });
        }
        let initial = std::fs::symlink_metadata(path).map_err(FsError::io)?;
        if initial.file_type().is_symlink() {
            return Err(FsError {
                kind: FsErrorKind::Symlink,
            });
        }
        if !initial.is_dir() {
            return Err(FsError {
                kind: FsErrorKind::WrongType,
            });
        }
        let canonical = std::fs::canonicalize(path).map_err(FsError::io)?;
        let root = CString::new("/").expect("the root path has no NUL");
        let descriptor = unsafe {
            libc::open(
                root.as_ptr(),
                libc::O_RDONLY
                    | libc::O_CLOEXEC
                    | libc::O_DIRECTORY
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK,
            )
        };
        if descriptor < 0 {
            return Err(FsError::io(std::io::Error::last_os_error()));
        }
        let mut current = unsafe { File::from_raw_fd(descriptor) };
        for component in canonical.components() {
            let Component::Normal(component) = component else {
                if matches!(component, Component::RootDir) {
                    continue;
                }
                return Err(FsError {
                    kind: FsErrorKind::InvalidRoot,
                });
            };
            let component = cstring(component).ok_or(FsError {
                kind: FsErrorKind::InvalidRoot,
            })?;
            if component_is_symlink(current.as_raw_fd(), &component)? {
                return Err(FsError {
                    kind: FsErrorKind::Symlink,
                });
            }
            let descriptor = unsafe {
                libc::openat(
                    current.as_raw_fd(),
                    component.as_ptr(),
                    libc::O_RDONLY
                        | libc::O_CLOEXEC
                        | libc::O_DIRECTORY
                        | libc::O_NOFOLLOW
                        | libc::O_NONBLOCK,
                )
            };
            if descriptor < 0 {
                return Err(FsError::io(std::io::Error::last_os_error()));
            }
            current = unsafe { File::from_raw_fd(descriptor) };
        }
        let opened = current.metadata().map_err(FsError::io)?;
        if opened.dev() != initial.dev() || opened.ino() != initial.ino() {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        Ok(Self {
            descriptor: current,
            canonical_path: canonical,
        })
    }

    pub(crate) fn open_candidate_relative(
        &self,
        relative_path: &Path,
    ) -> Result<OpenedCandidate, FsError> {
        if relative_path.is_absolute()
            || relative_path.components().count() == 0
            || relative_path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FsError {
                kind: FsErrorKind::InvalidRoot,
            });
        }
        let descriptor = self.open_relative_path(relative_path, false)?;
        let metadata = descriptor.metadata().map_err(FsError::io)?;
        let before = object_stamp(&descriptor)?;
        if metadata.is_file() {
            Ok(OpenedCandidate::File {
                descriptor,
                bytes: metadata.len(),
                before,
            })
        } else if metadata.is_dir() {
            Ok(OpenedCandidate::Directory {
                directory: Self {
                    descriptor,
                    canonical_path: self.canonical_path.join(relative_path),
                },
                before,
            })
        } else {
            Err(FsError {
                kind: FsErrorKind::WrongType,
            })
        }
    }

    pub(crate) fn read_file_bounded(
        &self,
        relative_path: &str,
        maximum: u64,
    ) -> Result<Vec<u8>, FsError> {
        let mut file = self.open_relative(relative_path, false)?;
        let before = stamp(&file)?;
        if before.bytes > maximum {
            return Err(FsError {
                kind: FsErrorKind::TooLarge,
            });
        }
        let capacity = usize::try_from(before.bytes).map_err(|_| FsError {
            kind: FsErrorKind::TooLarge,
        })?;
        let mut value = Vec::with_capacity(capacity);
        file.by_ref()
            .take(maximum.saturating_add(1))
            .read_to_end(&mut value)
            .map_err(FsError::io)?;
        if value.len() as u64 > maximum {
            return Err(FsError {
                kind: FsErrorKind::TooLarge,
            });
        }
        if stamp(&file)? != before || value.len() as u64 != before.bytes {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        Ok(value)
    }

    pub(crate) fn executable_path_if_unchanged(
        &self,
        relative_path: &str,
        expected: ObjectStamp,
    ) -> Result<std::path::PathBuf, FsError> {
        let rebound = Self::open_root(&self.canonical_path)?;
        if object_stamp(&rebound.descriptor)? != object_stamp(&self.descriptor)? {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        let descriptor = rebound.open_relative(relative_path, false)?;
        let current = stamp(&descriptor)?;
        if current != expected || current.mode & 0o100 == 0 {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        Ok(rebound.canonical_path.join(relative_path))
    }

    pub(crate) fn verify_file_bounded(
        &self,
        relative_path: &str,
        maximum: u64,
    ) -> Result<VerifiedFile, FsError> {
        let mut file = self.open_relative(relative_path, false)?;
        let before = stamp(&file)?;
        if before.bytes > maximum {
            return Err(FsError {
                kind: FsErrorKind::TooLarge,
            });
        }
        let mut digest = Sha256::new();
        let mut total = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(FsError::io)?;
            if read == 0 {
                break;
            }
            total = total.checked_add(read as u64).ok_or(FsError {
                kind: FsErrorKind::TooLarge,
            })?;
            if total > maximum {
                return Err(FsError {
                    kind: FsErrorKind::TooLarge,
                });
            }
            digest.update(&buffer[..read]);
        }
        if stamp(&file)? != before || total != before.bytes {
            return Err(FsError {
                kind: FsErrorKind::Changed,
            });
        }
        Ok(VerifiedFile {
            descriptor: file,
            stamp: before,
            bytes: total,
            unix_mode: before.mode & 0o7777,
            sha256: hex_digest(&digest.finalize()),
        })
    }

    pub(crate) fn marker_exists(
        &self,
        relative_path: &str,
        expected_kind: DirectoryMarkerKind,
    ) -> Result<bool, FsError> {
        let file = match self.open_relative(relative_path, false) {
            Ok(file) => file,
            Err(FsError {
                kind: FsErrorKind::Unavailable,
            }) => return Ok(false),
            Err(error) => return Err(error),
        };
        let metadata = file.metadata().map_err(FsError::io)?;
        Ok(match expected_kind {
            DirectoryMarkerKind::File => metadata.is_file(),
            DirectoryMarkerKind::Directory => metadata.is_dir(),
        })
    }

    pub(crate) fn directory_entry_names(
        &self,
        relative_directory: &str,
        maximum_entries: usize,
    ) -> Result<ExaminedDirectoryEntries, FsError> {
        let directory = self.open_relative(relative_directory, true)?;
        let duplicate = unsafe { libc::dup(directory.as_raw_fd()) };
        if duplicate < 0 {
            return Err(FsError::io(std::io::Error::last_os_error()));
        }
        let stream = unsafe { libc::fdopendir(duplicate) };
        if stream.is_null() {
            unsafe { libc::close(duplicate) };
            return Err(FsError::io(std::io::Error::last_os_error()));
        }
        let stream = DirectoryStream(stream);
        let mut entries = Vec::new();
        let mut examined = 0usize;
        loop {
            clear_errno();
            let entry = unsafe { libc::readdir(stream.0) };
            if entry.is_null() {
                let error = current_errno();
                if error != 0 {
                    return Err(FsError::io(std::io::Error::from_raw_os_error(error)));
                }
                break;
            }
            let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
            let bytes = name.to_bytes();
            if bytes == b"." || bytes == b".." {
                continue;
            }
            examined += 1;
            if examined > maximum_entries {
                return Err(FsError {
                    kind: FsErrorKind::TooLarge,
                });
            }
            if std::str::from_utf8(bytes).is_err() {
                continue;
            }
            let Some(name) = CString::new(bytes).ok() else {
                continue;
            };
            let descriptor = unsafe {
                libc::openat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                )
            };
            if descriptor < 0 {
                return Err(FsError::io(std::io::Error::last_os_error()));
            }
            let child = unsafe { File::from_raw_fd(descriptor) };
            let metadata = child.metadata().map_err(FsError::io)?;
            let kind = if metadata.is_file() {
                Some(DirectoryMarkerKind::File)
            } else if metadata.is_dir() {
                Some(DirectoryMarkerKind::Directory)
            } else {
                None
            };
            if let Some(kind) = kind {
                entries.push((name.to_string_lossy().into_owned(), kind));
            }
        }
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(ExaminedDirectoryEntries { entries, examined })
    }

    fn open_relative(&self, relative_path: &str, directory: bool) -> Result<File, FsError> {
        self.open_relative_path(Path::new(relative_path), directory)
    }

    fn open_relative_path(&self, relative_path: &Path, directory: bool) -> Result<File, FsError> {
        let components = relative_path.components().collect::<Vec<_>>();
        if components.is_empty()
            || components
                .iter()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FsError {
                kind: FsErrorKind::Unavailable,
            });
        }
        let mut current: Option<File> = None;
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(component) = component else {
                unreachable!("components were checked above");
            };
            let component = cstring(component).ok_or(FsError {
                kind: FsErrorKind::Unavailable,
            })?;
            let final_component = index + 1 == components.len();
            let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
            if !final_component || directory {
                flags |= libc::O_DIRECTORY;
            }
            let parent = current
                .as_ref()
                .map_or(self.descriptor.as_raw_fd(), AsRawFd::as_raw_fd);
            if component_is_symlink(parent, &component)? {
                return Err(FsError {
                    kind: FsErrorKind::Symlink,
                });
            }
            let descriptor = unsafe { libc::openat(parent, component.as_ptr(), flags) };
            if descriptor < 0 {
                return Err(FsError::io(std::io::Error::last_os_error()));
            }
            current = Some(unsafe { File::from_raw_fd(descriptor) });
        }
        current.ok_or(FsError {
            kind: FsErrorKind::Unavailable,
        })
    }
}

pub(crate) fn read_at(file: &File, offset: u64, expected: &[u8]) -> Result<bool, FsError> {
    use std::os::unix::fs::FileExt;
    let mut actual = vec![0; expected.len()];
    let mut delivered = 0usize;
    while delivered < actual.len() {
        let read = file
            .read_at(&mut actual[delivered..], offset + delivered as u64)
            .map_err(FsError::io)?;
        if read == 0 {
            return Ok(false);
        }
        delivered += read;
    }
    Ok(actual == expected)
}

pub(crate) fn verify_open_file_stamp(file: &File, expected: ObjectStamp) -> Result<(), FsError> {
    if object_stamp(file)? == expected {
        Ok(())
    } else {
        Err(FsError {
            kind: FsErrorKind::Changed,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObjectStamp {
    device: u64,
    inode: u64,
    mode: u32,
    bytes: u64,
    modified_seconds: i64,
    modified_nanos: i64,
    changed_seconds: i64,
    changed_nanos: i64,
}

fn stamp(file: &File) -> Result<ObjectStamp, FsError> {
    let metadata = file.metadata().map_err(FsError::io)?;
    if !metadata.is_file() {
        return Err(FsError {
            kind: FsErrorKind::WrongType,
        });
    }
    Ok(stamp_from_metadata(&metadata))
}

fn object_stamp(file: &File) -> Result<ObjectStamp, FsError> {
    let metadata = file.metadata().map_err(FsError::io)?;
    Ok(stamp_from_metadata(&metadata))
}

fn stamp_from_metadata(metadata: &std::fs::Metadata) -> ObjectStamp {
    ObjectStamp {
        device: metadata.dev(),
        inode: metadata.ino(),
        mode: metadata.mode(),
        bytes: metadata.len(),
        modified_seconds: metadata.mtime(),
        modified_nanos: metadata.mtime_nsec(),
        changed_seconds: metadata.ctime(),
        changed_nanos: metadata.ctime_nsec(),
    }
}

fn cstring(value: &OsStr) -> Option<CString> {
    CString::new(value.as_bytes()).ok()
}

fn component_is_symlink(parent: std::os::fd::RawFd, component: &CStr) -> Result<bool, FsError> {
    let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
    let result = unsafe {
        libc::fstatat(
            parent,
            component.as_ptr(),
            metadata.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result < 0 {
        return Err(FsError::io(std::io::Error::last_os_error()));
    }
    let metadata = unsafe { metadata.assume_init() };
    Ok(metadata.st_mode & libc::S_IFMT as libc::mode_t == libc::S_IFLNK as libc::mode_t)
}

#[cfg(target_os = "macos")]
fn clear_errno() {
    unsafe { *libc::__error() = 0 };
}

#[cfg(target_os = "macos")]
fn current_errno() -> i32 {
    unsafe { *libc::__error() }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn clear_errno() {
    unsafe { *libc::__errno_location() = 0 };
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn current_errno() -> i32 {
    unsafe { *libc::__errno_location() }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn temp_root(label: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "prisena-secure-fs-{}-{label}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn candidate_stamp_detects_file_and_directory_change() {
        use std::os::unix::fs::PermissionsExt;

        let root_path = temp_root("changed");
        std::fs::write(root_path.join("data.parquet"), b"PAR1PAR1").unwrap();
        std::fs::create_dir(root_path.join("table")).unwrap();
        std::fs::set_permissions(
            root_path.join("table"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        let root = SecureDirectory::open_root(&root_path).unwrap();

        let file = root
            .open_candidate_relative(Path::new("data.parquet"))
            .unwrap();
        std::fs::write(root_path.join("data.parquet"), b"PAR1changedPAR1").unwrap();
        assert_eq!(
            file.verify_unchanged().unwrap_err().kind,
            FsErrorKind::Changed
        );

        let directory = root.open_candidate_relative(Path::new("table")).unwrap();
        std::fs::set_permissions(
            root_path.join("table"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert_eq!(
            directory.verify_unchanged().unwrap_err().kind,
            FsErrorKind::Changed
        );
        std::fs::remove_dir_all(root_path).unwrap();
    }

    #[test]
    fn directory_examined_count_includes_special_entries() {
        let root_path = temp_root("examined");
        std::fs::create_dir(root_path.join("schema")).unwrap();
        std::fs::write(root_path.join("schema/schema-1"), b"schema").unwrap();
        let fifo = root_path.join("schema/special");
        let fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let root = SecureDirectory::open_root(&root_path).unwrap();
        let examined = root
            .directory_entry_names(
                "schema",
                prisena_format_plugin_contract::MAX_DIRECTORY_ENTRIES_PER_CANDIDATE,
            )
            .unwrap();
        assert_eq!(examined.examined, 2);
        assert_eq!(examined.entries.len(), 1);
        std::fs::remove_dir_all(root_path).unwrap();
    }

    #[test]
    fn root_binding_canonicalizes_intermediate_links_but_rejects_final_link() {
        use std::os::unix::fs::symlink;

        let base = temp_root("canonical-root");
        std::fs::create_dir_all(base.join("real/resources")).unwrap();
        std::fs::write(base.join("real/resources/inventory.json"), b"inventory").unwrap();
        symlink(base.join("real"), base.join("alias-parent")).unwrap();
        let through_intermediate = SecureDirectory::open_root(&base.join("alias-parent/resources"))
            .expect("canonical target should bind by descriptor");
        assert_eq!(
            through_intermediate
                .read_file_bounded("inventory.json", 64)
                .unwrap(),
            b"inventory"
        );

        symlink(base.join("real/resources"), base.join("alias-root")).unwrap();
        assert_eq!(
            SecureDirectory::open_root(&base.join("alias-root"))
                .unwrap_err()
                .kind,
            FsErrorKind::Symlink
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn executable_rebind_rejects_renamed_root_and_replacement_tree() {
        use std::os::unix::fs::PermissionsExt;

        let base = temp_root("root-replacement");
        std::fs::create_dir(base.join("active")).unwrap();
        std::fs::write(base.join("active/worker"), b"verified").unwrap();
        std::fs::set_permissions(
            base.join("active/worker"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        let root = SecureDirectory::open_root(&base.join("active")).unwrap();
        let verified = root.verify_file_bounded("worker", 64).unwrap();

        std::fs::rename(base.join("active"), base.join("retained-old")).unwrap();
        std::fs::create_dir(base.join("active")).unwrap();
        std::fs::write(base.join("active/worker"), b"replacement").unwrap();
        std::fs::set_permissions(
            base.join("active/worker"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        assert_eq!(
            root.executable_path_if_unchanged("worker", verified.stamp)
                .unwrap_err()
                .kind,
            FsErrorKind::Changed
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
