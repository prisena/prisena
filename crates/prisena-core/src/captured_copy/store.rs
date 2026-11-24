//! The private copy directory and its unlinked copy files (ADR-0242 item 6).
//!
//! One directory, `prisena-captured-copies`, lives under the process's
//! `$TMPDIR`. It is reached without following links. Ownership is proven by
//! uid, never by `fchmod`: the parent must belong to the effective user and
//! have no group or other mode bits, and the store directory must belong to
//! the effective user and is kept at mode 0700. A shared `$TMPDIR` (such as
//! `/tmp`) therefore fails closed, and a directory another user created first
//! is refused whatever ACL it carries. (Such an ACL can grant this user
//! `writesecurity`, which lets `fchmod` succeed without ownership, so a
//! successful `fchmod` proves nothing.) ACLs are not parsed: on a directory
//! this user owns, only this user or root can set one (or a process one of
//! them granted `writesecurity`), so an entry there, including an inheritable
//! one that new copies would carry, is inside the trust model.
//!
//! Every open of the store holds a shared `flock` on the store directory for
//! its life. Only an open that takes the exclusive lock, so that no other
//! store of this user is open anywhere, removes leftover copy names. Only a
//! crash between a copy's creation and its unlink leaves one, and it holds no
//! byte. A leftover that cannot be removed is skipped and counted; it never
//! makes the store unavailable.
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
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{AtFlags, FileType, FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use prisena_storage_access::capture::CopyRefusal;

/// The copy directory's name under the per-user temporary directory.
pub(crate) const STORE_DIRECTORY_NAME: &str = "prisena-captured-copies";

/// Every copy name starts with this; startup cleanup removes only such names.
const COPY_NAME_PREFIX: &str = "copy-";

// The structural bounds below are D8 proposals, adopted under the owner's
// 2026-10-31 delegation (ADR-0242); WP-P measurement may revise them.

/// Fresh random names tried before creation gives up.
const NAME_ATTEMPTS: usize = 8;

/// Directory entries one startup cleanup inspects: only crashes between a
/// copy's creation and its unlink leave entries.
const MAX_CLEANUP_ENTRIES: usize = 4096;

/// Non-blocking tries for the store's shared lock while another open holds
/// it exclusively for its bounded cleanup, `LOCK_RETRY` apart (2 s at most).
const LOCK_ATTEMPTS: u32 = 200;
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(10);

fn storage_error(_: impl Into<io::Error>) -> CopyRefusal {
    CopyRefusal::StorageUnavailable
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

/// The effective user, whom the store directory and its parent must belong
/// to.
fn effective_owner() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// The process's copy directory (ADR-0242 item 6). Cloning shares it.
///
/// Invariants: the directory and its parent were reached without following
/// links; the parent belongs to the effective user with no group or other
/// mode bits; the directory belongs to the effective user with mode 0700 and
/// its name referred to the opened directory when it was validated; this
/// store holds a shared `flock` on it for its whole life.
#[derive(Clone)]
pub(crate) struct CaptureStore(Arc<StoreInner>);

struct StoreInner {
    directory: File,
    cleanup: Cleanup,
}

/// What one startup cleanup did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Cleanup {
    removed: usize,
    skipped: usize,
}

impl std::fmt::Debug for CaptureStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the directory's descriptor or path.
        formatter
            .debug_struct("CaptureStore")
            .field("leftovers_removed", &self.0.cleanup.removed)
            .field("leftovers_skipped", &self.0.cleanup.skipped)
            .finish_non_exhaustive()
    }
}

impl CaptureStore {
    /// The process's `$TMPDIR`, canonical, where the copy directory lives:
    /// what the process passes to `open`. `open` refuses it unless it is this
    /// user's private directory.
    pub(crate) fn default_parent() -> Result<std::path::PathBuf, CopyRefusal> {
        std::env::temp_dir().canonicalize().map_err(storage_error)
    }

    /// Opens (creating if needed) the copy directory under `parent`, a
    /// canonical path to a directory of this user with no group or other mode
    /// bits, reached without following links, and removes leftover copy names
    /// unless another store of this user is open. Synchronous file-system
    /// work: call it from a blocking context.
    pub(crate) fn open(parent: &Path) -> Result<Self, CopyRefusal> {
        let owner = effective_owner();
        let parent = private_parent(parent, owner)?;
        let directory = store_directory(&parent, owner)?;
        let cleanup = lock_and_clean(&directory)?;
        Ok(Self(Arc::new(StoreInner { directory, cleanup })))
    }

    /// The copy volume's free bytes for an unprivileged writer, now.
    pub(crate) fn available_bytes(&self) -> Result<u64, CopyRefusal> {
        let stat = rustix::fs::fstatvfs(&self.0.directory).map_err(storage_error)?;
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }

    /// Creates one copy file, already unlinked (ADR-0242 item 6).
    pub(crate) fn create_file(&self) -> Result<CaptureFile, CopyRefusal> {
        self.create_file_with(|_| Ok(()))
    }

    /// `create_file` with a checkpoint after each stage (tests stop a child
    /// process there to model a crash).
    pub(super) fn create_file_with(
        &self,
        mut checkpoint: impl FnMut(FileStage) -> io::Result<()>,
    ) -> Result<CaptureFile, CopyRefusal> {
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
                Err(error) => return Err(storage_error(error)),
            };
            let mut provisional = ProvisionalName {
                directory,
                name: name.as_c_str(),
                identity: None,
            };
            let created = match checkpoint(FileStage::Opened).and_then(|()| write.metadata()) {
                Ok(created) => created,
                Err(error) => {
                    // The descriptor's identity is unknown, but the exclusive
                    // create made this name an instant ago: it is removed if
                    // it still refers to the entry seen now (a same-user swap
                    // in between is inside the trust model).
                    provisional.identity =
                        entry_identity(directory, name.as_c_str()).ok().flatten();
                    return Err(storage_error(error));
                }
            };
            let identity = Identity::of(&created);
            provisional.identity = Some(identity);
            checkpoint(FileStage::Created).map_err(storage_error)?;
            // Non-blocking: a name swapped for a FIFO cannot hold a capture
            // runtime thread; the identity check below then refuses it.
            let open_twin = || {
                rustix::fs::openat(
                    directory,
                    name.as_c_str(),
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map(File::from)
                .map_err(storage_error)
            };
            let read = open_twin()?;
            let release_witness = open_twin()?;
            let twin = read.metadata().map_err(storage_error)?;
            if Identity::of(&twin) != identity
                || Identity::of(&release_witness.metadata().map_err(storage_error)?) != identity
                || !created.is_file()
                || created.len() != 0
                || created.mode() & 0o077 != 0
            {
                return Err(CopyRefusal::StorageUnavailable);
            }
            if entry_identity(directory, name.as_c_str()).map_err(storage_error)? != Some(identity)
            {
                return Err(CopyRefusal::StorageUnavailable);
            }
            rustix::fs::unlinkat(directory, name.as_c_str(), AtFlags::empty())
                .map_err(storage_error)?;
            provisional.identity = None;
            checkpoint(FileStage::Unlinked).map_err(storage_error)?;
            // A second name (a hard link) would keep the bytes reachable.
            let links = write.metadata().map_err(storage_error)?.nlink();
            if links != 0 {
                return Err(CopyRefusal::StorageUnavailable);
            }
            // SCM_RIGHTS preserves the open-file description and this
            // shared flock. A separately opened witness can acquire an
            // exclusive flock after the final alias of the delivered twin
            // closes. The writer is closed before either part leaves seal.
            rustix::fs::flock(&read, FlockOperation::NonBlockingLockShared)
                .map_err(storage_error)?;
            return Ok(CaptureFile {
                write: Arc::new(write),
                read,
                release_witness,
                identity,
            });
        }
        Err(CopyRefusal::StorageUnavailable)
    }
}

/// Where `create_file_with` stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FileStage {
    /// The exclusive create returned; the descriptor is not checked yet (a
    /// failure here takes the path of a failed `fstat`).
    Opened,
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

fn random_name() -> Result<CString, CopyRefusal> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| CopyRefusal::StorageUnavailable)?;
    CString::new(format!("{COPY_NAME_PREFIX}{}", hex::encode(random)))
        .map_err(|_| CopyRefusal::StorageUnavailable)
}

/// Opens `path` without following links and checks that it is a directory
/// of `owner` with no group or other mode bits.
fn private_parent(path: &Path, owner: u32) -> Result<File, CopyRefusal> {
    let parent =
        prisena_format_plugin_host::open_without_links(path, true).map_err(storage_error)?;
    let metadata = parent.metadata().map_err(storage_error)?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o077 != 0 {
        return Err(CopyRefusal::StorageUnavailable);
    }
    Ok(parent)
}

/// Creates or reuses the store directory in `parent`: a directory of `owner`
/// with mode 0700, opened without following links, whose name still refers
/// to it. Ownership is checked before the directory is changed or opened.
pub(super) fn store_directory(parent: &File, owner: u32) -> Result<File, CopyRefusal> {
    match rustix::fs::mkdirat(parent, STORE_DIRECTORY_NAME, Mode::RWXU) {
        Ok(()) => {}
        Err(error) if error == Errno::EXIST => {}
        Err(error) => return Err(storage_error(error)),
    }
    let entry = rustix::fs::statat(parent, STORE_DIRECTORY_NAME, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(storage_error)?;
    if !FileType::from_raw_mode(entry.st_mode).is_dir() || entry.st_uid != owner {
        return Err(CopyRefusal::StorageUnavailable);
    }
    let seen = Identity {
        device: entry.st_dev as u64,
        inode: entry.st_ino,
    };
    // A restrictive umask may have created it without the owner's bits.
    if u32::from(entry.st_mode) & 0o700 != 0o700 {
        rustix::fs::chmodat(
            parent,
            STORE_DIRECTORY_NAME,
            Mode::RWXU,
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(storage_error)?;
    }
    let directory = File::from(
        rustix::fs::openat(
            parent,
            STORE_DIRECTORY_NAME,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(storage_error)?,
    );
    // The owner's own directory: this closes group and other access.
    rustix::fs::fchmod(&directory, Mode::RWXU).map_err(storage_error)?;
    let metadata = directory.metadata().map_err(storage_error)?;
    let identity = Identity::of(&metadata);
    if !metadata.is_dir()
        || metadata.uid() != owner
        || metadata.mode() & 0o777 != 0o700
        || identity != seen
    {
        return Err(CopyRefusal::StorageUnavailable);
    }
    if entry_identity(parent, STORE_DIRECTORY_NAME).map_err(storage_error)? != Some(identity) {
        return Err(CopyRefusal::StorageUnavailable);
    }
    Ok(directory)
}

/// Takes the store's lock: exclusively, then removing leftovers, when no
/// other store of this user is open; shared in every case afterwards.
fn lock_and_clean(directory: &File) -> Result<Cleanup, CopyRefusal> {
    let cleanup = match rustix::fs::flock(directory, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => remove_leftovers(directory),
        Err(error) if error == Errno::WOULDBLOCK => Cleanup::default(),
        Err(error) => return Err(storage_error(error)),
    };
    // From exclusive (not atomic on Darwin) or from none. Another open's
    // exclusive hold lasts one bounded cleanup.
    for _ in 0..LOCK_ATTEMPTS {
        match rustix::fs::flock(directory, FlockOperation::NonBlockingLockShared) {
            Ok(()) => return Ok(cleanup),
            Err(error) if error == Errno::WOULDBLOCK || error == Errno::INTR => {
                std::thread::sleep(LOCK_RETRY);
            }
            Err(error) => return Err(storage_error(error)),
        }
    }
    Err(CopyRefusal::StorageUnavailable)
}

/// Removes leftover copy names without following links: a regular file or
/// a link is unlinked itself, anything else is left alone. A name (or the
/// listing) that cannot be handled is skipped and counted.
fn remove_leftovers(directory: &File) -> Cleanup {
    let mut cleanup = Cleanup::default();
    let Ok(entries) = rustix::fs::Dir::read_from(directory) else {
        cleanup.skipped += 1;
        return cleanup;
    };
    let mut names = Vec::new();
    for entry in entries.take(MAX_CLEANUP_ENTRIES) {
        let Ok(entry) = entry else {
            cleanup.skipped += 1;
            break;
        };
        if entry
            .file_name()
            .to_bytes()
            .starts_with(COPY_NAME_PREFIX.as_bytes())
        {
            names.push(entry.file_name().to_owned());
        }
    }
    for name in names {
        let kind = match rustix::fs::statat(directory, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => FileType::from_raw_mode(stat.st_mode),
            Err(error) if error == Errno::NOENT => continue,
            Err(_) => {
                cleanup.skipped += 1;
                continue;
            }
        };
        if !kind.is_file() && !kind.is_symlink() {
            continue;
        }
        match rustix::fs::unlinkat(directory, name.as_c_str(), AtFlags::empty()) {
            Ok(()) => cleanup.removed += 1,
            Err(error) if error == Errno::NOENT => {}
            Err(_) => cleanup.skipped += 1,
        }
    }
    cleanup
}

/// One unlinked copy file being written (ADR-0242 item 6): the only writable
/// descriptor and its read-only twin, of one identity, with no name.
pub(crate) struct CaptureFile {
    write: Arc<File>,
    read: File,
    release_witness: File,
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
    pub(super) fn seal(self, length: u64) -> Result<SealedCopy, CopyRefusal> {
        let Self {
            write,
            read,
            release_witness,
            identity,
        } = self;
        let write = Arc::try_unwrap(write).map_err(|_| CopyRefusal::StorageUnavailable)?;
        drop(write);
        let metadata = read.metadata().map_err(storage_error)?;
        if Identity::of(&metadata) != identity || metadata.nlink() != 0 || metadata.len() != length
        {
            return Err(CopyRefusal::StorageUnavailable);
        }
        Ok(SealedCopy {
            read,
            release_witness,
            length,
        })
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
    release_witness: File,
    length: u64,
}

impl SealedCopy {
    /// The read-only descriptor, for delivery to the Worker as a Submit-owned
    /// right (ADR-0216).
    pub(super) fn into_parts(self) -> (File, File) {
        (self.read, self.release_witness)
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
