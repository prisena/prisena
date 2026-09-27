//! No-follow descriptor access for offline recognition candidates.
//!
//! Recognition reads at most a few magic bytes below an authorized Workspace
//! root. Every component is opened relative to a retained descriptor with
//! `O_NOFOLLOW`, and a candidate's identity is checked again after its rules
//! ran.

use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FsErrorKind {
    InvalidRoot,
    Unavailable,
    Symlink,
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

    fn kind(kind: FsErrorKind) -> Self {
        Self { kind }
    }
}

#[derive(Debug)]
pub(crate) struct SecureDirectory {
    descriptor: File,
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
            Err(FsError::kind(FsErrorKind::Changed))
        }
    }
}

impl SecureDirectory {
    pub(crate) fn open_root(path: &Path) -> Result<Self, FsError> {
        if !path.is_absolute() {
            return Err(FsError::kind(FsErrorKind::InvalidRoot));
        }
        let initial = std::fs::symlink_metadata(path).map_err(FsError::io)?;
        if initial.file_type().is_symlink() {
            return Err(FsError::kind(FsErrorKind::Symlink));
        }
        if !initial.is_dir() {
            return Err(FsError::kind(FsErrorKind::WrongType));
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
                return Err(FsError::kind(FsErrorKind::InvalidRoot));
            };
            let component = cstring(component).ok_or(FsError::kind(FsErrorKind::InvalidRoot))?;
            if component_is_symlink(current.as_raw_fd(), &component)? {
                return Err(FsError::kind(FsErrorKind::Symlink));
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
            return Err(FsError::kind(FsErrorKind::Changed));
        }
        Ok(Self {
            descriptor: current,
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
            return Err(FsError::kind(FsErrorKind::InvalidRoot));
        }
        let descriptor = self.open_relative_path(relative_path)?;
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
                directory: Self { descriptor },
                before,
            })
        } else {
            Err(FsError::kind(FsErrorKind::WrongType))
        }
    }

    fn open_relative_path(&self, relative_path: &Path) -> Result<File, FsError> {
        let components = relative_path.components().collect::<Vec<_>>();
        if components.is_empty()
            || components
                .iter()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FsError::kind(FsErrorKind::Unavailable));
        }
        let mut current: Option<File> = None;
        for (index, component) in components.iter().enumerate() {
            let Component::Normal(component) = component else {
                unreachable!("components were checked above");
            };
            let component = cstring(component).ok_or(FsError::kind(FsErrorKind::Unavailable))?;
            let final_component = index + 1 == components.len();
            let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK;
            if !final_component {
                flags |= libc::O_DIRECTORY;
            }
            let parent = current
                .as_ref()
                .map_or(self.descriptor.as_raw_fd(), AsRawFd::as_raw_fd);
            if component_is_symlink(parent, &component)? {
                return Err(FsError::kind(FsErrorKind::Symlink));
            }
            let descriptor = unsafe { libc::openat(parent, component.as_ptr(), flags) };
            if descriptor < 0 {
                return Err(FsError::io(std::io::Error::last_os_error()));
            }
            current = Some(unsafe { File::from_raw_fd(descriptor) });
        }
        current.ok_or(FsError::kind(FsErrorKind::Unavailable))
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

fn object_stamp(file: &File) -> Result<ObjectStamp, FsError> {
    let metadata = file.metadata().map_err(FsError::io)?;
    Ok(ObjectStamp {
        device: metadata.dev(),
        inode: metadata.ino(),
        mode: metadata.mode(),
        bytes: metadata.len(),
        modified_seconds: metadata.mtime(),
        modified_nanos: metadata.mtime_nsec(),
        changed_seconds: metadata.ctime(),
        changed_nanos: metadata.ctime_nsec(),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_stamp_detects_file_and_directory_change() {
        use std::os::unix::fs::PermissionsExt;

        let tree = tempfile::tempdir().unwrap();
        let root_path = tree.path();
        std::fs::write(root_path.join("data.parquet"), b"PAR1PAR1").unwrap();
        std::fs::create_dir(root_path.join("table")).unwrap();
        std::fs::set_permissions(
            root_path.join("table"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        let root = SecureDirectory::open_root(root_path).unwrap();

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
    }

    #[test]
    fn root_binding_canonicalizes_intermediate_links_but_rejects_final_link() {
        use std::os::unix::fs::symlink;

        let tree = tempfile::tempdir().unwrap();
        let base = tree.path();
        std::fs::create_dir_all(base.join("real/resources")).unwrap();
        std::fs::write(base.join("real/resources/data.parquet"), b"PAR1PAR1").unwrap();
        symlink(base.join("real"), base.join("alias-parent")).unwrap();
        let through_intermediate = SecureDirectory::open_root(&base.join("alias-parent/resources"))
            .expect("canonical target should bind by descriptor");
        assert!(matches!(
            through_intermediate
                .open_candidate_relative(Path::new("data.parquet"))
                .unwrap(),
            OpenedCandidate::File { bytes: 8, .. }
        ));

        symlink(base.join("real/resources"), base.join("alias-root")).unwrap();
        assert_eq!(
            SecureDirectory::open_root(&base.join("alias-root"))
                .unwrap_err()
                .kind,
            FsErrorKind::Symlink
        );
    }
}
