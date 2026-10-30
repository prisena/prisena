//! Host-only admission of a locked standalone file and exact absent siblings.
//!
//! This module is format-neutral and engine-free. Its parent descriptor never
//! leaves the Host. Declared delivery retains the full lease through every
//! retry checkpoint, preserving the original open file description and lock across
//! descriptor-lane transfer. These advisory locks coordinate cooperating
//! writers; the ordinary descriptor witness is not a content hash.
//! Typed declared Open preparation uses this primitive; all current repository
//! plugins leave the opt-in policy absent. Deadlines are checked between and
//! after filesystem calls;
//! they are not a kernel syscall timeout. The source stays locked until the
//! last owner of its original open file description closes.

use std::ffi::{CStr, CString};
use std::fmt;
use std::fs::{File, Metadata};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

pub use prisena_format_plugin_contract::LocalFileReadLeaseModeV1 as FileReadLeaseMode;
use prisena_format_plugin_contract::{
    LocalFileReadLeasePolicyV1, MAX_LOCAL_FILE_LEASE_SUFFIX_BYTES as MAX_SUFFIX_BYTES,
    MAX_LOCAL_FILE_LEASE_SUFFIXES as MAX_SUFFIXES, MAX_SOURCE_PATH_BYTES as MAX_PATH_BYTES,
};

/// A validated, bounded copy of the operation's frozen lease policy. This is
/// an owned Host value, not a duplicate serialization or WebView contract.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileReadLeasePolicy {
    mode: FileReadLeaseMode,
    maximum_source_bytes: u64,
    absent_suffixes: Vec<String>,
}

impl FileReadLeasePolicy {
    pub fn from_declaration(
        policy: &LocalFileReadLeasePolicyV1,
    ) -> Result<Self, FileReadLeaseError> {
        Self::new(
            policy.mode,
            policy.maximum_source_bytes,
            &policy.absent_suffixes,
        )
    }
    pub fn new(
        mode: FileReadLeaseMode,
        maximum_source_bytes: u64,
        absent_suffixes: &[String],
    ) -> Result<Self, FileReadLeaseError> {
        if maximum_source_bytes > i64::MAX as u64
            || absent_suffixes.len() > MAX_SUFFIXES
            || absent_suffixes.iter().any(|suffix| {
                suffix.is_empty()
                    || suffix.len() > MAX_SUFFIX_BYTES
                    || suffix.bytes().any(|byte| matches!(byte, 0 | b'/' | b'\\'))
            })
            || absent_suffixes.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(FileReadLeaseError::kind(
                FileReadLeaseErrorKind::InvalidPolicy,
            ));
        }
        // Copy just the bounded content, not arbitrary capacity supplied by a
        // caller's String or Vec. Every retained name is at most 32 bytes.
        Ok(Self {
            mode,
            maximum_source_bytes,
            absent_suffixes: absent_suffixes
                .iter()
                .map(|suffix| suffix.as_str().to_owned())
                .collect(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileReadLeaseErrorKind {
    InvalidPolicy,
    InvalidPath,
    WrongType,
    UnsupportedMultiLink,
    SourceTooLarge,
    DeadlineExceeded,
    SourceChanged,
    RequiredSiblingPresent,
    UnsupportedLock,
    LockUnavailable,
    Io,
}

impl FileReadLeaseErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidPolicy => "invalidFileReadLeasePolicy",
            Self::InvalidPath => "invalidFileReadLeasePath",
            Self::WrongType => "fileReadLeaseWrongType",
            Self::UnsupportedMultiLink => "unsupportedMultiLink",
            Self::SourceTooLarge => "fileReadLeaseSourceTooLarge",
            Self::DeadlineExceeded => "fileReadLeaseDeadlineExceeded",
            Self::SourceChanged => "fileReadLeaseSourceChanged",
            Self::RequiredSiblingPresent => "fileReadLeaseRequiredSiblingPresent",
            Self::UnsupportedLock => "fileReadLeaseUnsupportedLock",
            Self::LockUnavailable => "fileReadLeaseLockUnavailable",
            Self::Io => "fileReadLeaseIo",
        }
    }
}

#[derive(Debug)]
pub struct FileReadLeaseError {
    pub kind: FileReadLeaseErrorKind,
    os_error: Option<i32>,
}

impl FileReadLeaseError {
    fn kind(kind: FileReadLeaseErrorKind) -> Self {
        Self {
            kind,
            os_error: None,
        }
    }

    pub(crate) fn source_changed() -> Self {
        Self::kind(FileReadLeaseErrorKind::SourceChanged)
    }

    fn io(error: io::Error) -> Self {
        Self {
            kind: FileReadLeaseErrorKind::Io,
            os_error: error.raw_os_error(),
        }
    }
}

impl fmt::Display for FileReadLeaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.kind.code())?;
        if let Some(code) = self.os_error {
            write!(formatter, " (OS error {code})")?;
        }
        Ok(())
    }
}

impl std::error::Error for FileReadLeaseError {}

/// Comparison state only. Callers receive the original standard Metadata and
/// can derive their existing wire witness without a dependency on an engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ObjectStamp {
    device: u64,
    inode: u64,
    bytes: u64,
    modified_seconds: i64,
    modified_nanoseconds: i64,
    links: u64,
}

impl ObjectStamp {
    fn metadata(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            bytes: metadata.len(),
            modified_seconds: metadata.mtime(),
            modified_nanoseconds: metadata.mtime_nsec(),
            links: metadata.nlink(),
        }
    }

    fn stat(metadata: &libc::stat) -> Result<Self, FileReadLeaseError> {
        if metadata.st_mode & libc::S_IFMT as libc::mode_t != libc::S_IFREG as libc::mode_t
            || metadata.st_size < 0
        {
            return Err(FileReadLeaseError::kind(
                FileReadLeaseErrorKind::SourceChanged,
            ));
        }
        Ok(Self {
            device: metadata.st_dev as u64,
            inode: metadata.st_ino,
            bytes: metadata.st_size as u64,
            modified_seconds: metadata.st_mtime,
            modified_nanoseconds: metadata.st_mtime_nsec,
            links: u64::from(metadata.st_nlink),
        })
    }
}

/// Source and negative-observation authority retained by the Host only. There
/// is no Clone implementation and no parent-descriptor getter.
pub struct FileReadLease {
    path: PathBuf,
    source: File,
    parent: File,
    basename: CString,
    absent_names: Vec<CString>,
    metadata: Metadata,
    stamp: ObjectStamp,
    policy: FileReadLeasePolicy,
    deadline: Instant,
}

impl FileReadLease {
    pub fn open(
        path: &Path,
        policy: &FileReadLeasePolicy,
        deadline: Instant,
    ) -> Result<Self, FileReadLeaseError> {
        Self::open_observing(path, policy, deadline, || {})
    }

    fn open_observing(
        path: &Path,
        policy: &FileReadLeasePolicy,
        deadline: Instant,
        after_open: impl FnOnce(),
    ) -> Result<Self, FileReadLeaseError> {
        check_deadline(deadline)?;
        let (parent, basename) = open_parent(path, deadline)?;
        Self::open_parent_observing(path, parent, basename, policy, deadline, after_open)
    }

    pub(crate) fn open_relative(
        path: &Path,
        parent: File,
        basename: CString,
        policy: &FileReadLeasePolicy,
        deadline: Instant,
    ) -> Result<Self, FileReadLeaseError> {
        Self::open_parent_observing(path, parent, basename, policy, deadline, || {})
    }

    pub(crate) fn held_file(&self) -> &File {
        &self.source
    }

    fn open_parent_observing(
        path: &Path,
        parent: File,
        basename: CString,
        policy: &FileReadLeasePolicy,
        deadline: Instant,
        after_open: impl FnOnce(),
    ) -> Result<Self, FileReadLeaseError> {
        check_deadline(deadline)?;
        let absent_names = bounded_absent_names(&parent, &basename, &policy.absent_suffixes)?;
        check_deadline(deadline)?;
        let raw = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                basename.as_ptr(),
                libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if raw < 0 {
            return Err(FileReadLeaseError::io(io::Error::last_os_error()));
        }
        // Ownership starts immediately, so every later refusal closes the FD
        // and any successfully acquired lock without a separate cleanup path.
        let source = unsafe { File::from_raw_fd(raw) };
        check_deadline(deadline)?;
        let metadata = checked_metadata(&source, policy.maximum_source_bytes)?;
        let stamp = ObjectStamp::metadata(&metadata);
        after_open();
        check_deadline(deadline)?;
        match policy.mode {
            FileReadLeaseMode::SharedOfdWholeFile => acquire_shared_ofd(&source)?,
        }
        let lease = Self {
            path: path.to_owned(),
            source,
            parent,
            basename,
            absent_names,
            metadata,
            stamp,
            policy: policy.clone(),
            deadline,
        };
        lease.verify_before_delivery(deadline)?;
        Ok(lease)
    }

    #[cfg(test)]
    fn source_file(&self) -> &File {
        &self.source
    }

    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    pub(crate) fn matches_declaration(&self, policy: &LocalFileReadLeasePolicyV1) -> bool {
        FileReadLeasePolicy::from_declaration(policy).is_ok_and(|expected| self.policy == expected)
    }

    pub(crate) fn matches_selected_path(&self, path: &[u8]) -> bool {
        self.path.as_os_str().as_bytes() == path
    }

    /// Recheck the exact original object and no-follow leaf around the fixed
    /// sibling probes. Only ENOENT qualifies absence; every present type and
    /// every other error refuses. The caller runs this immediately before
    /// descriptor delivery/publication, under its own Job/source checkpoints.
    pub(super) fn verify_before_delivery(
        &self,
        deadline: Instant,
    ) -> Result<(), FileReadLeaseError> {
        let deadline = deadline.min(self.deadline);
        self.verify_object_and_leaf(deadline)?;
        for name in &self.absent_names {
            check_deadline(deadline)?;
            match stat_at(&self.parent, name) {
                Ok(_) => {
                    return Err(FileReadLeaseError::kind(
                        FileReadLeaseErrorKind::RequiredSiblingPresent,
                    ));
                }
                Err(error) if error.raw_os_error() == Some(libc::ENOENT) => {}
                Err(error) => return Err(FileReadLeaseError::io(error)),
            }
            check_deadline(deadline)?;
        }
        self.verify_object_and_leaf(deadline)
    }

    /// Only the Host delivery loop borrows this owner. Its checkpoint must
    /// revalidate the retained proof before each attempted send, including retries.
    pub(super) fn delivery_descriptor(&self) -> BorrowedFd<'_> {
        self.source.as_fd()
    }

    fn verify_object_and_leaf(&self, deadline: Instant) -> Result<(), FileReadLeaseError> {
        check_deadline(deadline)?;
        let metadata = checked_metadata(&self.source, self.policy.maximum_source_bytes)?;
        let leaf = stat_at(&self.parent, &self.basename).map_err(|error| {
            if error.raw_os_error() == Some(libc::ENOENT) {
                FileReadLeaseError::kind(FileReadLeaseErrorKind::SourceChanged)
            } else {
                FileReadLeaseError::io(error)
            }
        })?;
        check_deadline(deadline)?;
        if ObjectStamp::metadata(&metadata) != self.stamp || ObjectStamp::stat(&leaf)? != self.stamp
        {
            return Err(FileReadLeaseError::kind(
                FileReadLeaseErrorKind::SourceChanged,
            ));
        }
        let after = checked_metadata(&self.source, self.policy.maximum_source_bytes)?;
        check_deadline(deadline)?;
        if ObjectStamp::metadata(&after) != self.stamp {
            return Err(FileReadLeaseError::kind(
                FileReadLeaseErrorKind::SourceChanged,
            ));
        }
        Ok(())
    }

    /// Move, never reopen or duplicate. Dropping the Host-only fields closes
    /// parent authority while this exact locked OFD remains on the source FD.
    /// This standalone conversion cannot satisfy a declared prepared Open;
    /// that path retains the full lease through the checked send loop instead.
    /// No explicit F_UNLCK is issued: a queued/delivered SCM_RIGHTS reference
    /// must keep the lock until its own last close.
    pub fn into_file(self, deadline: Instant) -> Result<File, FileReadLeaseError> {
        self.verify_before_delivery(deadline)?;
        Ok(self.source)
    }
}

fn check_deadline(deadline: Instant) -> Result<(), FileReadLeaseError> {
    if Instant::now() >= deadline {
        Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::DeadlineExceeded,
        ))
    } else {
        Ok(())
    }
}

fn checked_metadata(file: &File, maximum_bytes: u64) -> Result<Metadata, FileReadLeaseError> {
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    let descriptor_flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFD) };
    if flags < 0 || descriptor_flags < 0 {
        return Err(FileReadLeaseError::io(io::Error::last_os_error()));
    }
    if flags & libc::O_ACCMODE != libc::O_RDONLY || descriptor_flags & libc::FD_CLOEXEC == 0 {
        return Err(FileReadLeaseError::kind(FileReadLeaseErrorKind::WrongType));
    }
    let metadata = file.metadata().map_err(FileReadLeaseError::io)?;
    if !metadata.is_file() {
        return Err(FileReadLeaseError::kind(FileReadLeaseErrorKind::WrongType));
    }
    // A second hard-link name can have a different unobserved WAL basename.
    // This restriction belongs only to this opt-in policy, not legacy opens.
    if metadata.nlink() == 0 {
        return Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::SourceChanged,
        ));
    }
    if metadata.nlink() > 1 {
        return Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::UnsupportedMultiLink,
        ));
    }
    if metadata.len() > maximum_bytes || metadata.len() > i64::MAX as u64 {
        return Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::SourceTooLarge,
        ));
    }
    Ok(metadata)
}

fn open_parent(path: &Path, deadline: Instant) -> Result<(File, CString), FileReadLeaseError> {
    let raw_path = path.as_os_str().as_bytes();
    // Path::components normalizes interior '.', so inspect raw components too.
    if raw_path.len() > MAX_PATH_BYTES
        || !path.is_absolute()
        || raw_path.contains(&0)
        || raw_path
            .split(|byte| *byte == b'/')
            .skip(1)
            .any(|part| part.is_empty() || part == b"." || part == b"..")
    {
        return Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::InvalidPath,
        ));
    }
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => names.push(
                CString::new(name.as_bytes())
                    .map_err(|_| FileReadLeaseError::kind(FileReadLeaseErrorKind::InvalidPath))?,
            ),
            Component::RootDir => {}
            _ => {
                return Err(FileReadLeaseError::kind(
                    FileReadLeaseErrorKind::InvalidPath,
                ));
            }
        }
    }
    let basename = names
        .pop()
        .ok_or_else(|| FileReadLeaseError::kind(FileReadLeaseErrorKind::InvalidPath))?;
    let root = c"/";
    let raw = unsafe {
        libc::open(
            root.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if raw < 0 {
        return Err(FileReadLeaseError::io(io::Error::last_os_error()));
    }
    let mut current = unsafe { File::from_raw_fd(raw) };
    for name in names {
        check_deadline(deadline)?;
        let raw = unsafe {
            libc::openat(
                current.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY
                    | libc::O_DIRECTORY
                    | libc::O_CLOEXEC
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK,
            )
        };
        if raw < 0 {
            return Err(FileReadLeaseError::io(io::Error::last_os_error()));
        }
        current = unsafe { File::from_raw_fd(raw) };
    }
    check_deadline(deadline)?;
    Ok((current, basename))
}

fn bounded_absent_names(
    parent: &File,
    basename: &CStr,
    suffixes: &[String],
) -> Result<Vec<CString>, FileReadLeaseError> {
    let maximum_name = unsafe { libc::fpathconf(parent.as_raw_fd(), libc::_PC_NAME_MAX) };
    // An indeterminate/unavailable bound cannot qualify a finite name probe.
    if maximum_name <= 0 {
        return Err(FileReadLeaseError::kind(
            FileReadLeaseErrorKind::InvalidPath,
        ));
    }
    let maximum_name = maximum_name as usize;
    suffixes
        .iter()
        .map(|suffix| {
            let length = basename
                .to_bytes()
                .len()
                .checked_add(suffix.len())
                .filter(|length| *length <= maximum_name)
                .ok_or_else(|| FileReadLeaseError::kind(FileReadLeaseErrorKind::InvalidPath))?;
            let mut bytes = Vec::with_capacity(length);
            bytes.extend_from_slice(basename.to_bytes());
            bytes.extend_from_slice(suffix.as_bytes());
            CString::new(bytes)
                .map_err(|_| FileReadLeaseError::kind(FileReadLeaseErrorKind::InvalidPath))
        })
        .collect()
}

fn stat_at(parent: &File, name: &CStr) -> io::Result<libc::stat> {
    let mut metadata = MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            metadata.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { metadata.assume_init() })
}

#[cfg(target_os = "macos")]
fn acquire_shared_ofd(file: &File) -> Result<(), FileReadLeaseError> {
    let mut region = unsafe { std::mem::zeroed::<libc::flock>() };
    region.l_type = libc::F_RDLCK;
    region.l_whence = libc::SEEK_SET as i16;
    region.l_start = 0;
    region.l_len = 0;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &region) } >= 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let kind = match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP | libc::ENOTTY) => {
            FileReadLeaseErrorKind::UnsupportedLock
        }
        Some(libc::EACCES | libc::EAGAIN) => FileReadLeaseErrorKind::LockUnavailable,
        _ => FileReadLeaseErrorKind::Io,
    };
    Err(FileReadLeaseError {
        kind,
        os_error: error.raw_os_error(),
    })
}

#[cfg(not(target_os = "macos"))]
fn acquire_shared_ofd(_file: &File) -> Result<(), FileReadLeaseError> {
    Err(FileReadLeaseError::kind(
        FileReadLeaseErrorKind::UnsupportedLock,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::{BufRead, BufReader, IoSliceMut, Read, Write};
    use std::os::fd::AsFd;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixDatagram;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::Duration;

    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    fn open(
        path: &Path,
        policy: &FileReadLeasePolicy,
    ) -> Result<FileReadLease, FileReadLeaseError> {
        FileReadLease::open(path, policy, deadline())
    }

    fn policy(maximum: u64) -> FileReadLeasePolicy {
        FileReadLeasePolicy::new(
            FileReadLeaseMode::SharedOfdWholeFile,
            maximum,
            &[
                ".wal".to_owned(),
                ".wal.checkpoint".to_owned(),
                ".wal.recovery".to_owned(),
            ],
        )
        .unwrap()
    }

    fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().canonicalize().unwrap().join("source.db");
        fs::write(&source, b"bounded source").unwrap();
        (temporary, source)
    }

    #[test]
    fn policy_is_bounded_sorted_and_unambiguous() {
        let valid = [".a".to_owned(), ".β".to_owned()];
        assert!(FileReadLeasePolicy::new(FileReadLeaseMode::SharedOfdWholeFile, 0, &valid).is_ok());
        for suffixes in [
            vec!["".to_owned()],
            vec![".a".to_owned(), ".a".to_owned()],
            vec![".b".to_owned(), ".a".to_owned()],
            vec!["a/".to_owned()],
            vec!["a\\".to_owned()],
            vec!["a\0".to_owned()],
            vec!["x".repeat(33)],
            vec!["β".repeat(17)],
            vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()],
        ] {
            assert_eq!(
                FileReadLeasePolicy::new(FileReadLeaseMode::SharedOfdWholeFile, 1, &suffixes)
                    .unwrap_err()
                    .kind,
                FileReadLeaseErrorKind::InvalidPolicy
            );
        }
        assert!(
            FileReadLeasePolicy::new(FileReadLeaseMode::SharedOfdWholeFile, u64::MAX, &[]).is_err()
        );
        assert!(
            FileReadLeasePolicy::new(
                FileReadLeaseMode::SharedOfdWholeFile,
                i64::MAX as u64,
                &[
                    "a".repeat(MAX_SUFFIX_BYTES),
                    "b".into(),
                    "c".into(),
                    "d".into()
                ],
            )
            .is_ok()
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn source_kind_links_size_and_every_symlink_component_refuse() {
        let (temporary, source) = fixture();
        let root = source.parent().unwrap();
        symlink(&source, root.join("leaf-link")).unwrap();
        symlink(root, root.join("parent-link")).unwrap();
        fs::create_dir(root.join("directory")).unwrap();
        for path in [
            root.join("leaf-link"),
            root.join("parent-link/source.db"),
            root.join("directory"),
            root.join("./source.db"),
            root.join("../source.db"),
        ] {
            assert!(open(&path, &policy(1024)).is_err());
        }
        assert_eq!(
            open(&source, &policy(1)).err().unwrap().kind,
            FileReadLeaseErrorKind::SourceTooLarge
        );
        let alias = root.join("alias.db");
        fs::hard_link(&source, &alias).unwrap();
        assert_eq!(
            open(&source, &policy(1024)).err().unwrap().kind,
            FileReadLeaseErrorKind::UnsupportedMultiLink
        );
        fs::remove_file(alias).unwrap();
        let fifo = CString::new(root.join("fifo").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(open(&root.join("fifo"), &policy(1024)).is_err());
        drop(temporary);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn read_only_cloexec_flags_and_frozen_metadata_are_required() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        assert_eq!(lease.metadata().len(), b"bounded source".len() as u64);
        assert_eq!(
            lease.source_file().metadata().unwrap().ino(),
            lease.metadata().ino()
        );
        let writable = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&source)
            .unwrap();
        assert_eq!(
            checked_metadata(&writable, 1024).unwrap_err().kind,
            FileReadLeaseErrorKind::WrongType
        );
        let readonly = File::open(&source).unwrap();
        assert_eq!(
            unsafe { libc::fcntl(readonly.as_raw_fd(), libc::F_SETFD, 0) },
            0
        );
        assert_eq!(
            checked_metadata(&readonly, 1024).unwrap_err().kind,
            FileReadLeaseErrorKind::WrongType
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn sibling_observation_access_failure_is_not_absence() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        let parent = source.parent().unwrap();
        fs::set_permissions(parent, fs::Permissions::from_mode(0o0)).unwrap();
        let result = lease.verify_before_delivery(deadline());
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(result.unwrap_err().kind, FileReadLeaseErrorKind::Io);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn every_present_exact_sibling_type_refuses_and_failure_releases_the_lock() {
        let (_temporary, source) = fixture();
        for suffix in [".wal", ".wal.checkpoint", ".wal.recovery"] {
            let sibling = source.with_file_name(format!("source.db{suffix}"));
            for kind in ["file", "directory", "dangling-link", "fifo"] {
                match kind {
                    "file" => fs::write(&sibling, []).unwrap(),
                    "directory" => fs::create_dir(&sibling).unwrap(),
                    "fifo" => {
                        let name = CString::new(sibling.as_os_str().as_bytes()).unwrap();
                        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
                    }
                    _ => symlink("missing-target", &sibling).unwrap(),
                }
                assert_eq!(
                    open(&source, &policy(1024)).err().unwrap().kind,
                    FileReadLeaseErrorKind::RequiredSiblingPresent
                );
                assert_writer(&source, true);
                if kind == "directory" {
                    fs::remove_dir(&sibling).unwrap();
                } else {
                    fs::remove_file(&sibling).unwrap();
                }
            }
        }
        fs::write(source.with_file_name("unrelated.wal"), []).unwrap();
        assert!(open(&source, &policy(1024)).is_ok());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn name_overflow_and_before_admission_replacement_refuse() {
        let (_temporary, source) = fixture();
        let root = source.parent().unwrap();
        let long = root.join("x".repeat(250));
        fs::write(&long, b"a").unwrap();
        assert_eq!(
            open(&long, &policy(1024)).err().unwrap().kind,
            FileReadLeaseErrorKind::InvalidPath
        );
        let result = FileReadLease::open_observing(&source, &policy(1024), deadline(), || {
            fs::rename(&source, root.join("previous.db")).unwrap();
            fs::write(&source, b"replacement").unwrap();
        });
        assert_eq!(
            result.err().unwrap().kind,
            FileReadLeaseErrorKind::SourceChanged
        );
        assert_writer(&root.join("previous.db"), true);
        assert_writer(&source, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn post_admission_in_place_change_and_new_sibling_refuse_revalidation() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        fs::write(&source, b"noncooperating in-place writer").unwrap();
        assert_eq!(
            lease.verify_before_delivery(deadline()).unwrap_err().kind,
            FileReadLeaseErrorKind::SourceChanged
        );
        drop(lease);
        let lease = open(&source, &policy(1024)).unwrap();
        fs::write(source.with_file_name("source.db.wal"), []).unwrap();
        assert_eq!(
            lease.verify_before_delivery(deadline()).unwrap_err().kind,
            FileReadLeaseErrorKind::RequiredSiblingPresent
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn exact_source_limit_and_expired_delivery_refuse_without_leaking_a_lock() {
        let (_temporary, source) = fixture();
        let length = fs::metadata(&source).unwrap().len();
        let lease = open(&source, &policy(length)).unwrap();
        assert_eq!(lease.metadata().len(), length);
        assert_writer(&source, false);
        assert_eq!(
            lease.into_file(Instant::now()).unwrap_err().kind,
            FileReadLeaseErrorKind::DeadlineExceeded
        );
        assert_writer(&source, true);
        assert_eq!(
            FileReadLease::open(&source, &policy(length), Instant::now())
                .err()
                .unwrap()
                .kind,
            FileReadLeaseErrorKind::DeadlineExceeded
        );
        assert_eq!(
            open(&source, &policy(length - 1)).err().unwrap().kind,
            FileReadLeaseErrorKind::SourceTooLarge
        );
        assert_writer(&source, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn final_delivery_revalidates_siblings_and_releases_on_failure() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        fs::write(source.with_file_name("source.db.wal"), []).unwrap();
        assert_eq!(
            lease.into_file(deadline()).unwrap_err().kind,
            FileReadLeaseErrorKind::RequiredSiblingPresent
        );
        assert_writer(&source, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn duplicate_and_delivered_original_survive_other_closes_and_path_replacement() {
        use std::os::unix::fs::FileExt;

        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        let duplicate = lease.source_file().try_clone().unwrap();
        let delivered = lease.into_file(deadline()).unwrap();
        drop(delivered);
        drop(File::open(&source).unwrap());
        assert_writer(&source, false);
        let previous = source.with_file_name("previous.db");
        fs::rename(&source, &previous).unwrap();
        fs::write(&source, b"replacement").unwrap();
        let mut content = [0_u8; 14];
        duplicate.read_exact_at(&mut content, 0).unwrap();
        assert_eq!(&content, b"bounded source");
        assert_writer(&source, true);
        assert_writer(&previous, false);
        drop(duplicate);
        assert_writer(&previous, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_new_hard_link_between_preparation_and_delivery_is_rejected() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        fs::hard_link(&source, source.with_file_name("alias.db")).unwrap();
        assert_eq!(
            lease.into_file(deadline()).unwrap_err().kind,
            FileReadLeaseErrorKind::UnsupportedMultiLink
        );
        assert_writer(&source, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn unlinking_before_delivery_is_a_source_change() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        fs::remove_file(&source).unwrap();
        assert_eq!(
            lease.into_file(deadline()).unwrap_err().kind,
            FileReadLeaseErrorKind::SourceChanged
        );
    }

    fn peer(mode: &str, path: &Path) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "file_read_lease::tests::lock_peer_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PRISENA_FILE_READ_LEASE_TEST_MODE", mode)
            .env("PRISENA_FILE_READ_LEASE_TEST_PATH", path);
        command
    }

    fn assert_writer(path: &Path, available: bool) {
        let status = peer("writer", path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(if available { 0 } else { 73 }));
    }

    struct HeldPeer {
        child: Child,
        stdin: Option<ChildStdin>,
        stdout: BufReader<ChildStdout>,
    }

    impl HeldPeer {
        fn start(mode: &str, path: &Path, message: &str) -> Self {
            let mut child = peer(mode, path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut held = Self {
                stdin: child.stdin.take(),
                stdout: BufReader::new(child.stdout.take().unwrap()),
                child,
            };
            held.observe(message);
            held
        }

        fn observe(&mut self, expected: &str) {
            for _ in 0..16 {
                let mut line = String::new();
                assert!(
                    self.stdout.read_line(&mut line).unwrap() != 0,
                    "peer closed before {expected}"
                );
                if line.trim() == expected {
                    return;
                }
            }
            panic!("peer did not report {expected}");
        }

        fn signal(&mut self) {
            self.stdin.as_mut().unwrap().write_all(b"x").unwrap();
        }

        fn finish(mut self) {
            self.stdin.take();
            assert!(self.child.wait().unwrap().success());
        }
    }

    impl Drop for HeldPeer {
        fn drop(&mut self) {
            self.stdin.take();
            // No peer process remains detached if a test assertion unwinds.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn posix_writer_and_ofd_reader_conflict_in_both_directions() {
        let (_temporary, source) = fixture();
        let lease = open(&source, &policy(1024)).unwrap();
        assert_writer(&source, false);
        drop(File::open(&source).unwrap()); // Unrelated close must not lose OFD lock.
        assert_writer(&source, false);
        let descriptor = lease.into_file(deadline()).unwrap();
        assert_writer(&source, false);
        drop(descriptor);
        assert_writer(&source, true);
        let held = HeldPeer::start("holding-writer", &source, "lease-test:locked");
        assert_eq!(
            open(&source, &policy(1024)).err().unwrap().kind,
            FileReadLeaseErrorKind::LockUnavailable
        );
        held.finish();
        assert!(open(&source, &policy(1024)).is_ok());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn queued_and_received_scm_rights_keep_the_same_ofd_until_last_close() {
        let (temporary, source) = fixture();
        let socket = temporary
            .path()
            .canonicalize()
            .unwrap()
            .join("receiver.sock");
        let mut receiver = HeldPeer::start("receiver", &socket, "lease-test:ready");
        let lease = open(&source, &policy(1024)).unwrap();
        let descriptor = lease.into_file(deadline()).unwrap();
        let sender = UnixDatagram::unbound().unwrap();
        sender.connect(&socket).unwrap();
        crate::descriptor_lane::send(
            &sender,
            "0123456789abcdef0123456789abcdef",
            descriptor.as_fd(),
        )
        .unwrap();
        drop(descriptor);
        // The receiver has not called recvmsg yet: only the queued kernel
        // right retains the lock after every sending-process source FD closes.
        assert_writer(&source, false);
        receiver.signal();
        receiver.observe("lease-test:held");
        assert_writer(&source, false);
        receiver.signal();
        receiver.finish();
        assert_writer(&source, true);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn discarding_an_unclaimed_queued_right_releases_its_ofd_lock() {
        let (temporary, source) = fixture();
        let socket = temporary
            .path()
            .canonicalize()
            .unwrap()
            .join("discard.sock");
        let receiver = HeldPeer::start("receiver", &socket, "lease-test:ready");
        let descriptor = open(&source, &policy(1024))
            .unwrap()
            .into_file(deadline())
            .unwrap();
        let sender = UnixDatagram::unbound().unwrap();
        sender.connect(&socket).unwrap();
        crate::descriptor_lane::send(
            &sender,
            "0123456789abcdef0123456789abcdef",
            descriptor.as_fd(),
        )
        .unwrap();
        drop(descriptor);
        assert_writer(&source, false);
        receiver.finish(); // EOF before recvmsg closes the kernel's queued right.
        assert_writer(&source, true);
    }

    #[test]
    #[ignore = "subprocess peer; parent tests select one mode explicitly"]
    fn lock_peer_child() {
        let mode = std::env::var("PRISENA_FILE_READ_LEASE_TEST_MODE").unwrap();
        let path = std::env::var_os("PRISENA_FILE_READ_LEASE_TEST_PATH").unwrap();
        if mode == "receiver" {
            let socket = UnixDatagram::bind(Path::new(&path)).unwrap();
            println!("lease-test:ready");
            io::stdout().flush().unwrap();
            if io::stdin().read(&mut [0_u8]).unwrap() == 0 {
                return;
            }
            let mut payload = [0_u8; 64];
            let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let result = recvmsg(
                &socket,
                &mut [IoSliceMut::new(&mut payload)],
                &mut control,
                RecvFlags::empty(),
            )
            .unwrap();
            assert_eq!(result.bytes, 32);
            let rights = control
                .drain()
                .flat_map(|message| match message {
                    RecvAncillaryMessage::ScmRights(rights) => rights.collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            assert_eq!(rights.len(), 1);
            let retained = File::from(rights.into_iter().next().unwrap());
            println!("lease-test:held");
            io::stdout().flush().unwrap();
            io::stdin().read_exact(&mut [0_u8]).unwrap();
            drop(retained);
            return;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(Path::new(&path))
            .unwrap();
        let mut region = unsafe { std::mem::zeroed::<libc::flock>() };
        region.l_type = libc::F_WRLCK;
        region.l_whence = libc::SEEK_SET as i16;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &region) } < 0 {
            let error = io::Error::last_os_error();
            std::process::exit(
                if matches!(error.raw_os_error(), Some(libc::EACCES | libc::EAGAIN)) {
                    73
                } else {
                    74
                },
            );
        }
        if mode == "holding-writer" {
            println!("lease-test:locked");
            io::stdout().flush().unwrap();
            let _ = io::stdin().read(&mut [0_u8]).unwrap();
        }
    }
}
