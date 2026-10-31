//! The owner-only copy directory and its unlinked copy files (ADR-0242
//! item 6).
//!
//! One directory, `prisena-captured-copies`, lives under the per-user
//! temporary directory. It is reached without following links, created or
//! reused with mode 0700, and owned by this user: only the owner (or a
//! privileged process, inside the trust model) can change its mode, so
//! `fchmod` both proves ownership and closes group and other access. Opening
//! it removes leftover copy names, which only a crash between a copy's
//! creation and its unlink can leave, and those hold no byte.
//!
//! Each copy is created exclusively (`O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`,
//! 0600). A read-only twin is opened through the same name and its identity
//! matched; the name is unlinked before any byte is written and the file must
//! then have no link at all. From then on no name holds user data: a crash
//! leaves nothing behind, and the blocks are freed at the last close. Sealing
//! closes the only writable descriptor and checks the twin's length.

use std::ffi::{CStr, CString};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;

use super::failure::{CaptureFailure, CaptureFailureCode};

/// The copy directory's name under the per-user temporary directory.
pub(crate) const STORE_DIRECTORY_NAME: &str = "prisena-captured-copies";

/// Every copy name starts with this; startup cleanup removes only such names.
const COPY_NAME_PREFIX: &str = "copy-";

/// Fresh random names tried before creation gives up.
const NAME_ATTEMPTS: usize = 8;

/// Directory entries one startup cleanup inspects (a structural bound: only
/// crashes between creation and unlink leave entries).
const MAX_CLEANUP_ENTRIES: usize = 4096;

fn storage(step: &'static str, error: impl Into<io::Error>) -> CaptureFailure {
    let error: io::Error = error.into();
    CaptureFailure::io(CaptureFailureCode::StorageUnavailable, step, error.kind())
}

fn refused(step: &'static str) -> CaptureFailure {
    CaptureFailure::transport(CaptureFailureCode::StorageUnavailable, step, None)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    fn of(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

/// The identity a name refers to without following it; `None` when absent.
fn entry_identity(directory: &File, name: impl rustix::path::Arg) -> io::Result<Option<Identity>> {
    match rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(Identity {
            device: stat.st_dev as u64,
            inode: stat.st_ino,
        })),
        Err(error) if error == Errno::NOENT => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The process's copy directory (ADR-0242 item 6). Cloning shares it.
///
/// Invariants: the directory was reached without following links, is a
/// directory of mode 0700 owned by this user, and its name referred to the
/// opened directory when it was validated.
#[derive(Clone)]
pub(crate) struct CaptureStore(Arc<StoreInner>);

struct StoreInner {
    directory: File,
    leftovers_removed: usize,
}

impl std::fmt::Debug for CaptureStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the directory's descriptor or path.
        formatter
            .debug_struct("CaptureStore")
            .field("leftovers_removed", &self.0.leftovers_removed)
            .finish_non_exhaustive()
    }
}

impl CaptureStore {
    /// The per-user temporary directory, canonical, where the copy directory
    /// lives: what the process passes to `open`, once, after the settings
    /// lifetime lock is held, so that removing leftovers can never touch
    /// another live process's names.
    pub(crate) fn default_parent() -> Result<std::path::PathBuf, CaptureFailure> {
        std::env::temp_dir()
            .canonicalize()
            .map_err(|error| storage("store.tempDirectory", error))
    }

    /// Opens (creating if needed) the copy directory under `parent`, a
    /// canonical directory path reached without following links, and removes
    /// leftover copy names.
    pub(crate) fn open(parent: &Path) -> Result<Self, CaptureFailure> {
        let parent = prisena_format_plugin_host::open_without_links(parent, true)
            .map_err(|error| storage("store.parent", error))?;
        match rustix::fs::mkdirat(&parent, STORE_DIRECTORY_NAME, Mode::RWXU) {
            Ok(()) => {}
            Err(error) if error == Errno::EXIST => {}
            Err(error) => return Err(storage("store.create", error)),
        }
        let directory = File::from(
            rustix::fs::openat(
                &parent,
                STORE_DIRECTORY_NAME,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| storage("store.open", error))?,
        );
        // Refused unless this user owns it: ownership proven, access closed.
        rustix::fs::fchmod(&directory, Mode::RWXU)
            .map_err(|error| storage("store.owner", error))?;
        let metadata = directory
            .metadata()
            .map_err(|error| storage("store.stat", error))?;
        if !metadata.is_dir() || metadata.mode() & 0o777 != 0o700 {
            return Err(refused("store.mode"));
        }
        let identity = Identity::of(&metadata);
        if entry_identity(&parent, STORE_DIRECTORY_NAME)
            .map_err(|error| storage("store.stat", error))?
            != Some(identity)
        {
            return Err(refused("store.replaced"));
        }
        let leftovers_removed = remove_leftovers(&directory)?;
        Ok(Self(Arc::new(StoreInner {
            directory,
            leftovers_removed,
        })))
    }

    /// Leftover copy names removed when the store was opened.
    pub(crate) fn leftovers_removed(&self) -> usize {
        self.0.leftovers_removed
    }

    /// The copy volume's free bytes for an unprivileged writer, now.
    pub(crate) fn available_bytes(&self) -> Result<u64, CaptureFailure> {
        let stat = rustix::fs::fstatvfs(&self.0.directory)
            .map_err(|error| storage("store.space", error))?;
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }

    /// Creates one copy file, already unlinked (ADR-0242 item 6).
    pub(crate) fn create_file(&self) -> Result<CaptureFile, CaptureFailure> {
        self.create_file_with(|_| Ok(()))
    }

    /// `create_file` with a checkpoint after each stage (tests stop a child
    /// process there to model a crash).
    pub(super) fn create_file_with(
        &self,
        mut checkpoint: impl FnMut(FileStage) -> io::Result<()>,
    ) -> Result<CaptureFile, CaptureFailure> {
        let directory = &self.0.directory;
        for _ in 0..NAME_ATTEMPTS {
            let name = random_name()?;
            let write = match rustix::fs::openat(
                directory,
                name.as_c_str(),
                OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(descriptor) => File::from(descriptor),
                Err(error) if error == Errno::EXIST => continue,
                Err(error) => return Err(storage("copy.create", error)),
            };
            let mut provisional = ProvisionalName {
                directory,
                name: name.as_c_str(),
                identity: None,
            };
            let created = write
                .metadata()
                .map_err(|error| storage("copy.stat", error))?;
            let identity = Identity::of(&created);
            provisional.identity = Some(identity);
            checkpoint(FileStage::Created).map_err(|error| storage("copy.checkpoint", error))?;
            let read = File::from(
                rustix::fs::openat(
                    directory,
                    name.as_c_str(),
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|error| storage("copy.twin", error))?,
            );
            let twin = read
                .metadata()
                .map_err(|error| storage("copy.stat", error))?;
            if Identity::of(&twin) != identity
                || !created.is_file()
                || created.len() != 0
                || created.mode() & 0o077 != 0
            {
                return Err(refused("copy.twin"));
            }
            if entry_identity(directory, name.as_c_str())
                .map_err(|error| storage("copy.stat", error))?
                != Some(identity)
            {
                return Err(refused("copy.replaced"));
            }
            rustix::fs::unlinkat(directory, name.as_c_str(), AtFlags::empty())
                .map_err(|error| storage("copy.unlink", error))?;
            provisional.identity = None;
            checkpoint(FileStage::Unlinked).map_err(|error| storage("copy.checkpoint", error))?;
            // A second name (a hard link) would keep the bytes reachable.
            let links = write
                .metadata()
                .map_err(|error| storage("copy.stat", error))?
                .nlink();
            if links != 0 {
                return Err(refused("copy.linked"));
            }
            return Ok(CaptureFile {
                write: Arc::new(write),
                read,
                identity,
            });
        }
        Err(refused("copy.names"))
    }
}

/// Where `create_file_with` stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FileStage {
    /// The name exists, nothing is written.
    Created,
    /// The name is gone; both descriptors are open.
    Unlinked,
}

/// Removes a just-created name on an early return, but only while it still
/// refers to the file this process created.
struct ProvisionalName<'a> {
    directory: &'a File,
    name: &'a CStr,
    identity: Option<Identity>,
}

impl Drop for ProvisionalName<'_> {
    fn drop(&mut self) {
        if let Some(identity) = self.identity
            && entry_identity(self.directory, self.name).ok().flatten() == Some(identity)
        {
            let _ = rustix::fs::unlinkat(self.directory, self.name, AtFlags::empty());
        }
    }
}

fn random_name() -> Result<CString, CaptureFailure> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| refused("copy.random"))?;
    CString::new(format!("{COPY_NAME_PREFIX}{}", hex::encode(random)))
        .map_err(|_| refused("copy.name"))
}

/// Removes leftover copy names without following links: a regular file or
/// a link is unlinked itself, anything else is left alone.
fn remove_leftovers(directory: &File) -> Result<usize, CaptureFailure> {
    let entries =
        rustix::fs::Dir::read_from(directory).map_err(|error| storage("store.list", error))?;
    let mut names = Vec::new();
    for entry in entries.take(MAX_CLEANUP_ENTRIES) {
        let entry = entry.map_err(|error| storage("store.list", error))?;
        if entry
            .file_name()
            .to_bytes()
            .starts_with(COPY_NAME_PREFIX.as_bytes())
        {
            names.push(entry.file_name().to_owned());
        }
    }
    let mut removed = 0;
    for name in names {
        let kind = match rustix::fs::statat(directory, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => FileType::from_raw_mode(stat.st_mode),
            Err(error) if error == Errno::NOENT => continue,
            Err(error) => return Err(storage("store.cleanup", error)),
        };
        if !kind.is_file() && !kind.is_symlink() {
            continue;
        }
        match rustix::fs::unlinkat(directory, name.as_c_str(), AtFlags::empty()) {
            Ok(()) => removed += 1,
            Err(error) if error == Errno::NOENT => {}
            Err(error) => return Err(storage("store.cleanup", error)),
        }
    }
    Ok(removed)
}

/// One unlinked copy file being written (ADR-0242 item 6): the only writable
/// descriptor and its read-only twin, of one identity, with no name.
pub(crate) struct CaptureFile {
    write: Arc<File>,
    read: File,
    identity: Identity,
}

impl std::fmt::Debug for CaptureFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the descriptors.
        formatter.write_str("CaptureFile")
    }
}

impl CaptureFile {
    /// The writable descriptor, for one queued write.
    pub(super) fn writer(&self) -> Arc<File> {
        Arc::clone(&self.write)
    }

    /// Closes the only writable descriptor, then checks the read-only twin:
    /// the same file, still unlinked, holding exactly `length` bytes.
    pub(super) fn seal(self, length: u64) -> Result<SealedCopy, CaptureFailure> {
        let Self {
            write,
            read,
            identity,
        } = self;
        let write = Arc::try_unwrap(write).map_err(|_| refused("copy.writeInUse"))?;
        drop(write);
        let metadata = read
            .metadata()
            .map_err(|error| storage("copy.stat", error))?;
        if Identity::of(&metadata) != identity || metadata.nlink() != 0 || metadata.len() != length
        {
            return Err(refused("copy.seal"));
        }
        Ok(SealedCopy { read, length })
    }
}

/// Writes `bytes` at `offset` in `pwrite`s of at most `max_write` bytes.
pub(super) fn write_all_at(
    file: &File,
    mut offset: u64,
    bytes: &[u8],
    max_write: usize,
) -> io::Result<()> {
    for chunk in bytes.chunks(max_write.max(1)) {
        file.write_all_at(chunk, offset)?;
        offset = offset.saturating_add(chunk.len() as u64);
    }
    Ok(())
}

/// A sealed copy: its read-only descriptor and length. Dropping it closes
/// the descriptor; the blocks are freed at the last close anywhere.
pub(crate) struct SealedCopy {
    read: File,
    length: u64,
}

impl SealedCopy {
    pub(crate) fn length(&self) -> u64 {
        self.length
    }

    /// The read-only descriptor, for delivery to the Worker as a Submit-owned
    /// right (ADR-0216).
    pub(crate) fn into_descriptor(self) -> OwnedFd {
        OwnedFd::from(self.read)
    }

    /// Every byte of the copy (tests only).
    #[cfg(test)]
    pub(crate) fn read_all(&self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; usize::try_from(self.length).unwrap_or(usize::MAX)];
        self.read.read_exact_at(&mut bytes, 0)?;
        Ok(bytes)
    }
}

impl std::fmt::Debug for SealedCopy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the descriptor.
        formatter
            .debug_struct("SealedCopy")
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}
