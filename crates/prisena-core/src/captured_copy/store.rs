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

use std::alloc::Layout;
use std::ffi::CStr;
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{AtFlags, FileType, FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use super::failure::{CaptureFailure, CaptureFailureCode};

/// The copy directory's name under the per-user temporary directory.
pub(crate) const STORE_DIRECTORY_NAME: &str = "prisena-captured-copies";

/// Every copy name starts with this; startup cleanup removes only such names.
const COPY_NAME_PREFIX: &str = "copy-";
const COPY_NAME_BYTES: usize = COPY_NAME_PREFIX.len() + 32 + 1;
struct CopyName([u8; COPY_NAME_BYTES]);
impl CopyName {
    fn as_c_str(&self) -> &CStr {
        CStr::from_bytes_with_nul(&self.0).expect("fixed hex native filename")
    }
}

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
    /// Actual finite Rust storage used while sealing an existing store's
    /// metadata input. File/kernel/platform costs and the caller's registered
    /// closure/control are separate; this report grants no startup authority.
    pub(crate) fn metadata_seal_layouts() -> Result<[Layout; 8], CaptureFailure> {
        let file_arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<File>())
            .map_err(|_| refused("metadata.layout"))?
            .0
            .pad_to_align();
        Ok([
            Layout::new::<CaptureFile>(),
            file_arc,
            Layout::new::<CopyName>(),
            Layout::new::<[u8; 16]>(),
            Layout::new::<ProvisionalName<'static>>(),
            Layout::new::<Metadata>(),
            Layout::new::<File>(),
            Layout::new::<[u64; 2]>(),
        ])
    }
    /// The process's `$TMPDIR`, canonical, where the copy directory lives:
    /// what the process passes to `open`. `open` refuses it unless it is this
    /// user's private directory.
    pub(crate) fn default_parent() -> Result<std::path::PathBuf, CaptureFailure> {
        std::env::temp_dir()
            .canonicalize()
            .map_err(|error| storage("store.tempDirectory", error))
    }

    /// Opens (creating if needed) the copy directory under `parent`, a
    /// canonical path to a directory of this user with no group or other mode
    /// bits, reached without following links, and removes leftover copy names
    /// unless another store of this user is open. Synchronous file-system
    /// work: call it from a blocking context.
    pub(crate) fn open(parent: &Path) -> Result<Self, CaptureFailure> {
        let owner = effective_owner();
        let parent = private_parent(parent, owner)?;
        let directory = store_directory(&parent, owner)?;
        let cleanup = lock_and_clean(&directory)?;
        Ok(Self(Arc::new(StoreInner { directory, cleanup })))
    }

    /// Leftover copy names removed when the store was opened.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn leftovers_removed(&self) -> usize {
        self.0.cleanup.removed
    }

    /// Leftover copy names (or a listing) that opening the store could not
    /// remove and skipped.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Native capture seam inspection; retained for independent transport and ownership validation"
        )
    )]
    pub(crate) fn leftovers_skipped(&self) -> usize {
        self.0.cleanup.skipped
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

    /// Only the private unlinked-file primitive, with no copy/source authority
    /// or runtime. The native metadata caller must prepay its File/Arc and FD
    /// overlap, then call this on its actual registered owned blocking worker.
    pub(crate) fn seal_metadata_input(
        &self,
        bytes: &[u8],
        checkpoint: impl FnMut() -> Result<(), CaptureFailure>,
    ) -> Result<File, CaptureFailure> {
        self.seal_metadata_segments(&[bytes], checkpoint)
    }

    /// Header and witness are separate original-paid encoded buffers. Write
    /// them into the same one-use FD without allocating a combined copy. The
    /// existing whole-input ceiling applies to their checked total extent.
    pub(crate) fn seal_metadata_segments(
        &self,
        segments: &[&[u8]],
        mut checkpoint: impl FnMut() -> Result<(), CaptureFailure>,
    ) -> Result<File, CaptureFailure> {
        let length = segments
            .iter()
            .try_fold(0usize, |total, segment| total.checked_add(segment.len()))
            .filter(|total| {
                *total != 0
                    && *total
                        <= prisena_format_plugin_contract::hdfs_source_metadata::MAX_METADATA_BYTES
            })
            .ok_or_else(|| refused("metadata.extent"))?;
        checkpoint()?;
        let input = self.create_file()?;
        {
            let writer = input.writer();
            let mut offset = 0u64;
            for segment in segments {
                for chunk in segment.chunks(64 * 1024) {
                    checkpoint()?;
                    writer
                        .write_all_at(chunk, offset)
                        .map_err(|error| storage("metadata.write", error))?;
                    offset = offset
                        .checked_add(chunk.len() as u64)
                        .ok_or_else(|| refused("metadata.offset"))?;
                }
            }
        }
        checkpoint()?;
        // The temporary writer alias retired above; seal closes the sole
        // writable FD and verifies the read-only twin's exact unlinked extent.
        let sealed = input.seal(length as u64)?;
        checkpoint()?;
        Ok(File::from(sealed.into_descriptor()))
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
            let created = match checkpoint(FileStage::Opened).and_then(|()| write.metadata()) {
                Ok(created) => created,
                Err(error) => {
                    // The descriptor's identity is unknown, but the exclusive
                    // create made this name an instant ago: it is removed if
                    // it still refers to the entry seen now (a same-user swap
                    // in between is inside the trust model).
                    provisional.identity =
                        entry_identity(directory, name.as_c_str()).ok().flatten();
                    return Err(storage("copy.stat", error));
                }
            };
            let identity = Identity::of(&created);
            provisional.identity = Some(identity);
            checkpoint(FileStage::Created).map_err(|error| storage("copy.checkpoint", error))?;
            // Non-blocking: a name swapped for a FIFO cannot hold a capture
            // runtime thread; the identity check below then refuses it.
            let read = File::from(
                rustix::fs::openat(
                    directory,
                    name.as_c_str(),
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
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

fn random_name() -> Result<CopyName, CaptureFailure> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| refused("copy.random"))?;
    let mut name = [0; COPY_NAME_BYTES];
    name[..COPY_NAME_PREFIX.len()].copy_from_slice(COPY_NAME_PREFIX.as_bytes());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for (ordinal, byte) in random.into_iter().enumerate() {
        name[COPY_NAME_PREFIX.len() + 2 * ordinal] = HEX[usize::from(byte >> 4)];
        name[COPY_NAME_PREFIX.len() + 2 * ordinal + 1] = HEX[usize::from(byte & 15)];
    }
    Ok(CopyName(name))
}

/// Opens `path` without following links and checks that it is a directory
/// of `owner` with no group or other mode bits.
fn private_parent(path: &Path, owner: u32) -> Result<File, CaptureFailure> {
    let parent = prisena_format_plugin_host::open_without_links(path, true)
        .map_err(|error| storage("store.parent", error))?;
    let metadata = parent
        .metadata()
        .map_err(|error| storage("store.parent", error))?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o077 != 0 {
        return Err(refused("store.parentShared"));
    }
    Ok(parent)
}

/// Creates or reuses the store directory in `parent`: a directory of `owner`
/// with mode 0700, opened without following links, whose name still refers
/// to it. Ownership is checked before the directory is changed or opened.
pub(super) fn store_directory(parent: &File, owner: u32) -> Result<File, CaptureFailure> {
    match rustix::fs::mkdirat(parent, super::STORE_DIRECTORY_NAME, Mode::RWXU) {
        Ok(()) => {}
        Err(error) if error == Errno::EXIST => {}
        Err(error) => return Err(storage("store.create", error)),
    }
    let entry = rustix::fs::statat(
        parent,
        super::STORE_DIRECTORY_NAME,
        AtFlags::SYMLINK_NOFOLLOW,
    )
    .map_err(|error| storage("store.stat", error))?;
    if !FileType::from_raw_mode(entry.st_mode).is_dir() || entry.st_uid != owner {
        return Err(refused("store.owner"));
    }
    let seen = Identity {
        device: entry.st_dev as u64,
        inode: entry.st_ino,
    };
    // A restrictive umask may have created it without the owner's bits.
    if u32::from(entry.st_mode) & 0o700 != 0o700 {
        rustix::fs::chmodat(
            parent,
            super::STORE_DIRECTORY_NAME,
            Mode::RWXU,
            AtFlags::SYMLINK_NOFOLLOW,
        )
        .map_err(|error| storage("store.owner", error))?;
    }
    let directory = File::from(
        rustix::fs::openat(
            parent,
            super::STORE_DIRECTORY_NAME,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| storage("store.open", error))?,
    );
    // The owner's own directory: this closes group and other access.
    rustix::fs::fchmod(&directory, Mode::RWXU).map_err(|error| storage("store.owner", error))?;
    let metadata = directory
        .metadata()
        .map_err(|error| storage("store.stat", error))?;
    let identity = Identity::of(&metadata);
    if !metadata.is_dir()
        || metadata.uid() != owner
        || metadata.mode() & 0o777 != 0o700
        || identity != seen
    {
        return Err(refused("store.mode"));
    }
    if entry_identity(parent, super::STORE_DIRECTORY_NAME)
        .map_err(|error| storage("store.stat", error))?
        != Some(identity)
    {
        return Err(refused("store.replaced"));
    }
    Ok(directory)
}

/// Takes the store's lock: exclusively, then removing leftovers, when no
/// other store of this user is open; shared in every case afterwards.
fn lock_and_clean(directory: &File) -> Result<Cleanup, CaptureFailure> {
    let cleanup = match rustix::fs::flock(directory, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => remove_leftovers(directory),
        Err(error) if error == Errno::WOULDBLOCK => Cleanup::default(),
        Err(error) => return Err(storage("store.lock", error)),
    };
    // From exclusive (not atomic on Darwin) or from none. Another open's
    // exclusive hold lasts one bounded cleanup.
    for _ in 0..LOCK_ATTEMPTS {
        match rustix::fs::flock(directory, FlockOperation::NonBlockingLockShared) {
            Ok(()) => return Ok(cleanup),
            Err(error) if error == Errno::WOULDBLOCK || error == Errno::INTR => {
                std::thread::sleep(LOCK_RETRY);
            }
            Err(error) => return Err(storage("store.lock", error)),
        }
    }
    Err(refused("store.lock"))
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
