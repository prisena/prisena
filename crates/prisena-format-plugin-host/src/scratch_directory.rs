//! Host-owned scratch for one Worker. The directory is created before spawn,
//! passed as an exact descriptor/path pair, and removed only after reaping.
//! Cleanup traverses retained descriptors, never links or a Worker-supplied path.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::time::{Duration, Instant};

const MAX_CLEANUP_ENTRIES: usize = 16_384;
const MAX_CLEANUP_DEPTH: usize = 32;
const CLEANUP_BUDGET: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_dir() {
            return Err(io::Error::other("scratch is not a directory"));
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

pub(crate) struct ScratchDirectory {
    parent: File,
    directory: File,
    name: CString,
    path: PathBuf,
    identity: Identity,
    cleanup_permitted: bool,
    removed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CreationStage {
    AfterMkdir,
    AfterOpen,
}

/// Owns the newly created name before open/validation can fail. Its parent
/// descriptor is cloned before mkdir, so creating this guard cannot itself
/// fail after the directory has appeared. Only the initially observed empty
/// directory may be unlinked; an unproved or replaced identity is left alone.
struct ProvisionalScratch {
    parent: File,
    name: CString,
    identity: Option<Identity>,
    armed: bool,
}

impl Drop for ProvisionalScratch {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let cleanup = || {
            let expected = self
                .identity
                .ok_or_else(|| io::Error::other("new scratch identity is unproved"))?;
            if entry_identity(&self.parent, &self.name)? != Some(expected) {
                return Err(io::Error::other("new scratch root moved or was replaced"));
            }
            // No Worker has used it. Refuse a nonempty directory instead of
            // recursively adopting content introduced during failed creation.
            unlink(&self.parent, &self.name, libc::AT_REMOVEDIR)
        };
        if let Err(error) = cleanup() {
            eprintln!("prisena format worker: provisional scratch cleanup incomplete ({error})");
        }
    }
}

impl ScratchDirectory {
    pub(crate) fn create() -> io::Result<Self> {
        Self::create_in(&std::env::temp_dir().canonicalize()?)
    }

    fn create_in(parent_path: &Path) -> io::Result<Self> {
        Self::create_in_with_hook(parent_path, |_, _| Ok(()))
    }

    fn create_in_with_hook(
        parent_path: &Path,
        mut checkpoint: impl FnMut(CreationStage, &Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        let parent = crate::descriptor_lane::open_without_links(parent_path, true)?;
        for _ in 0..8 {
            let mut random = [0_u8; 16];
            getrandom::fill(&mut random).map_err(|_| io::Error::other("scratch randomness"))?;
            let suffix = random
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let basename = format!("prisena-worker-{suffix}");
            let name =
                CString::new(basename.as_bytes()).map_err(|_| io::Error::other("scratch name"))?;
            let cleanup_parent = parent.try_clone()?;
            if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } < 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::EEXIST) {
                    continue;
                }
                return Err(error);
            }
            let mut provisional = ProvisionalScratch {
                parent: cleanup_parent,
                name: name.clone(),
                identity: None,
                armed: true,
            };
            // fstatat needs no permission within the new directory, including
            // when a restrictive inherited umask removed its owner bits.
            provisional.identity = entry_identity(&parent, &name)?;
            let path = parent_path.join(basename);
            checkpoint(CreationStage::AfterMkdir, &path)?;
            let directory = open_directory(&parent, &name)?;
            checkpoint(CreationStage::AfterOpen, &path)?;
            let metadata = directory.metadata()?;
            if metadata.mode() & 0o777 != 0o700 || metadata.uid() != unsafe { libc::geteuid() } {
                return Err(io::Error::other("scratch is not private"));
            }
            let identity = Identity::of(&directory)?;
            if provisional.identity != Some(identity)
                || entry_identity(&parent, &name)? != Some(identity)
            {
                return Err(io::Error::other("scratch changed during creation"));
            }
            let scratch = Self {
                parent,
                directory,
                name,
                path,
                identity,
                cleanup_permitted: true,
                removed: false,
            };
            provisional.armed = false;
            return Ok(scratch);
        }
        Err(io::Error::other("scratch name collisions"))
    }

    pub(crate) fn descriptor(&self) -> &File {
        &self.directory
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Successful spawn transfers deletion permission to the process reaper.
    pub(crate) fn defer_until_reaped(&mut self) {
        self.cleanup_permitted = false;
    }

    pub(crate) fn permit_after_reap(&mut self) {
        self.cleanup_permitted = true;
    }

    pub(crate) fn cleanup(&mut self) -> io::Result<()> {
        if self.removed {
            return Ok(());
        }
        if !self.cleanup_permitted {
            return Err(io::Error::other("scratch process has not been reaped"));
        }
        match entry_identity(&self.parent, &self.name)? {
            None => {
                if self.directory.metadata()?.nlink() == 0 {
                    self.removed = true;
                    return Ok(());
                }
                return Err(io::Error::other("scratch root moved out of its owned name"));
            }
            Some(identity) if identity == self.identity => {}
            Some(_) => return Err(io::Error::other("scratch root was replaced")),
        }
        let mut budget = CleanupBudget {
            entries: 0,
            deadline: Instant::now() + CLEANUP_BUDGET,
        };
        remove_children(&self.directory, 0, &mut budget)?;
        budget.check()?;
        if entry_identity(&self.parent, &self.name)? != Some(self.identity) {
            return Err(io::Error::other("scratch root changed during cleanup"));
        }
        unlink(&self.parent, &self.name, libc::AT_REMOVEDIR)?;
        self.removed = true;
        Ok(())
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        if self.removed {
            return;
        }
        if let Err(error) = self.cleanup() {
            // A bounded failure leaves the exact directory in place. No
            // directory-name sweep or Host-crash orphan recovery is implied.
            eprintln!("prisena format worker: scratch cleanup incomplete ({error})");
        }
    }
}

fn open_directory(parent: &File, name: &CStr) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// An absent entry is distinct from a link/wrong kind, which is never a root.
fn entry_identity(parent: &File, name: &CStr) -> io::Result<Option<Identity>> {
    let metadata = entry_metadata(parent, name)?;
    metadata
        .map(|metadata| {
            if metadata.st_mode & libc::S_IFMT != libc::S_IFDIR {
                return Err(io::Error::other("scratch entry is not a directory"));
            }
            Ok(Identity {
                device: metadata.st_dev as u64,
                inode: metadata.st_ino,
            })
        })
        .transpose()
}

fn entry_metadata(parent: &File, name: &CStr) -> io::Result<Option<libc::stat>> {
    let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            metadata.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } < 0
    {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ENOENT) {
            Ok(None)
        } else {
            Err(error)
        };
    }
    Ok(Some(unsafe { metadata.assume_init() }))
}

fn unlink(parent: &File, name: &CStr, flags: libc::c_int) -> io::Result<()> {
    if unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), flags) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct CleanupBudget {
    entries: usize,
    deadline: Instant,
}

impl CleanupBudget {
    fn check(&mut self) -> io::Result<()> {
        if self.entries >= MAX_CLEANUP_ENTRIES || Instant::now() >= self.deadline {
            return Err(io::Error::other("scratch cleanup work limit"));
        }
        self.entries += 1;
        Ok(())
    }
}

struct DirectoryEntries(NonNull<libc::DIR>);

impl DirectoryEntries {
    fn open(directory: &File) -> io::Result<Self> {
        let duplicate = directory.try_clone()?;
        // A retained descriptor may have been listed by an earlier bounded
        // attempt. Directory offsets are shared by dup, so restart explicitly.
        let fd = std::os::fd::IntoRawFd::into_raw_fd(duplicate);
        let stream = unsafe { libc::fdopendir(fd) };
        let Some(stream) = NonNull::new(stream) else {
            let error = io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(error);
        };
        unsafe { libc::rewinddir(stream.as_ptr()) };
        Ok(Self(stream))
    }

    fn next(&mut self) -> Option<CString> {
        loop {
            let entry = unsafe { libc::readdir(self.0.as_ptr()) };
            if entry.is_null() {
                // A read error cannot produce successful cleanup: unlinkat
                // still requires the directory to be empty.
                return None;
            }
            let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
            if name.to_bytes() != b"." && name.to_bytes() != b".." {
                return Some(name.to_owned());
            }
        }
    }
}

impl Drop for DirectoryEntries {
    fn drop(&mut self) {
        unsafe { libc::closedir(self.0.as_ptr()) };
    }
}

fn remove_children(directory: &File, depth: usize, budget: &mut CleanupBudget) -> io::Result<()> {
    if depth > MAX_CLEANUP_DEPTH {
        return Err(io::Error::other("scratch cleanup depth limit"));
    }
    let directory_identity = Identity::of(directory)?;
    let mut entries = DirectoryEntries::open(directory)?;
    loop {
        budget.check()?;
        let Some(name) = entries.next() else {
            return Ok(());
        };
        let Some(metadata) = entry_metadata(directory, &name)? else {
            continue;
        };
        if metadata.st_mode & libc::S_IFMT == libc::S_IFDIR {
            let expected = Identity {
                device: metadata.st_dev as u64,
                inode: metadata.st_ino,
            };
            if expected.device != directory_identity.device {
                return Err(io::Error::other(
                    "scratch cleanup refuses another filesystem",
                ));
            }
            let child = open_directory(directory, &name)?;
            if Identity::of(&child)? != expected {
                return Err(io::Error::other("scratch child changed before cleanup"));
            }
            remove_children(&child, depth + 1, budget)?;
            if entry_identity(directory, &name)? != Some(expected) {
                return Err(io::Error::other("scratch child changed during cleanup"));
            }
            budget.check()?;
            unlink(directory, &name, libc::AT_REMOVEDIR)?;
        } else {
            // This unlinks symlinks themselves, including links out of scratch.
            unlink(directory, &name, 0)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn failed_creation_after_mkdir_or_open_removes_only_its_owned_empty_root() {
        for failure_stage in [CreationStage::AfterMkdir, CreationStage::AfterOpen] {
            let base = tempfile::tempdir().unwrap();
            let parent = base.path().canonicalize().unwrap();
            let mut created = None;
            let result = ScratchDirectory::create_in_with_hook(&parent, |stage, path| {
                created = Some(path.to_owned());
                if stage == failure_stage {
                    return Err(io::Error::other("injected scratch creation failure"));
                }
                Ok(())
            });
            assert!(result.is_err());
            assert!(!created.unwrap().exists());
            assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        }
    }

    #[test]
    fn failed_creation_cleans_a_root_with_removed_owner_permissions() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let mut created = None;
        let result = ScratchDirectory::create_in_with_hook(&parent, |stage, path| {
            created = Some(path.to_owned());
            if stage == CreationStage::AfterMkdir {
                // Models restrictive inherited umask without mutating the
                // process-global umask of concurrently running unit tests.
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o0))?;
            }
            Ok(())
        });
        assert!(result.is_err());
        assert!(!created.unwrap().exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
    }

    #[test]
    fn provisional_cleanup_preserves_a_replacement_root() {
        for failure_stage in [CreationStage::AfterMkdir, CreationStage::AfterOpen] {
            let base = tempfile::tempdir().unwrap();
            let parent = base.path().canonicalize().unwrap();
            let moved = parent.join("moved-original");
            let mut created = None;
            let result = ScratchDirectory::create_in_with_hook(&parent, |stage, path| {
                created = Some(path.to_owned());
                if stage == failure_stage {
                    std::fs::rename(path, &moved)?;
                    std::fs::create_dir(path)?;
                    std::fs::write(path.join("keep"), b"replacement")?;
                    return Err(io::Error::other("injected failure after replacement"));
                }
                Ok(())
            });
            assert!(result.is_err());
            let replacement = created.unwrap();
            assert_eq!(
                std::fs::read(replacement.join("keep")).unwrap(),
                b"replacement"
            );
            assert!(moved.is_dir());
        }
    }

    #[test]
    fn private_scratch_cleans_nested_files_without_following_links() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let outside = parent.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("keep"), b"untouched").unwrap();
        let path = {
            let mut scratch = ScratchDirectory::create_in(&parent).unwrap();
            assert_eq!(scratch.directory.metadata().unwrap().mode() & 0o777, 0o700);
            let path = scratch.path().to_owned();
            std::fs::create_dir(path.join("nested")).unwrap();
            std::fs::write(path.join("nested/data"), b"scratch").unwrap();
            symlink(&outside, path.join("outside-link")).unwrap();
            scratch.cleanup().unwrap();
            path
        };
        assert!(!path.exists());
        assert_eq!(std::fs::read(outside.join("keep")).unwrap(), b"untouched");
    }

    #[test]
    fn replacement_root_is_preserved_and_cleanup_keeps_its_owner() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let mut scratch = ScratchDirectory::create_in(&parent).unwrap();
        let moved = parent.join("moved-original");
        std::fs::rename(scratch.path(), &moved).unwrap();
        std::fs::create_dir(scratch.path()).unwrap();
        std::fs::write(scratch.path().join("keep"), b"replacement").unwrap();
        assert!(scratch.cleanup().is_err());
        assert_eq!(Identity::of(&scratch.directory).unwrap(), scratch.identity);
        assert_eq!(
            std::fs::read(scratch.path().join("keep")).unwrap(),
            b"replacement"
        );
        std::fs::remove_dir_all(scratch.path()).unwrap();
        std::fs::rename(&moved, scratch.path()).unwrap();
        scratch.cleanup().unwrap();
    }

    #[test]
    fn moved_root_is_not_reported_as_removed() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let mut scratch = ScratchDirectory::create_in(&parent).unwrap();
        std::fs::write(scratch.path().join("keep"), b"original").unwrap();
        let moved = parent.join("moved-original");
        std::fs::rename(scratch.path(), &moved).unwrap();
        assert!(scratch.cleanup().is_err());
        assert!(!scratch.removed);
        assert_eq!(std::fs::read(moved.join("keep")).unwrap(), b"original");
        std::fs::rename(&moved, scratch.path()).unwrap();
        scratch.cleanup().unwrap();
    }

    #[test]
    fn exhausted_cleanup_work_or_time_does_not_delete_another_entry() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let scratch = ScratchDirectory::create_in(&parent).unwrap();
        let keep = scratch.path().join("keep");
        std::fs::write(&keep, b"still owned").unwrap();
        for mut budget in [
            CleanupBudget {
                entries: MAX_CLEANUP_ENTRIES,
                deadline: Instant::now() + CLEANUP_BUDGET,
            },
            CleanupBudget {
                entries: 0,
                deadline: Instant::now() - Duration::from_secs(1),
            },
        ] {
            assert!(remove_children(&scratch.directory, 0, &mut budget).is_err());
            assert_eq!(std::fs::read(&keep).unwrap(), b"still owned");
        }
    }

    #[test]
    fn cleanup_waits_for_reaping_and_depth_limit_leaves_root_owned() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().canonicalize().unwrap();
        let mut scratch = ScratchDirectory::create_in(&parent).unwrap();
        scratch.defer_until_reaped();
        assert!(scratch.cleanup().is_err());
        assert!(scratch.path().exists());
        scratch.permit_after_reap();
        let mut nested = scratch.path().to_owned();
        for _ in 0..=MAX_CLEANUP_DEPTH {
            nested.push("d");
            std::fs::create_dir(&nested).unwrap();
        }
        assert!(scratch.cleanup().is_err());
        assert_eq!(Identity::of(&scratch.directory).unwrap(), scratch.identity);
        std::fs::remove_dir(&nested).unwrap();
        scratch.cleanup().unwrap();
    }
}
