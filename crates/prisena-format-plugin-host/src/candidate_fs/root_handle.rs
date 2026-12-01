//! Descriptor-relative directory authority shared by browser, recognition and
//! Open. Display paths never supply candidate authority (ADR-0239).

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::macos::fs::MetadataExt;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};

macro_rules! count_browser_io {
    ($op:ident) => {
        #[cfg(feature = "storage-browser-measurements")]
        crate::storage_browser_measurements::record(
            crate::storage_browser_measurements::Operation::$op,
        );
    };
}

#[cfg(test)]
thread_local! {
    static DIRECTORY_OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static NAME_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static ACTUAL_FD_PEAK: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn actual_fd_count() -> usize {
    // The observer's own directory FD is present in both baseline and samples.
    std::fs::read_dir("/dev/fd")
        .expect("own descriptor inventory")
        .count()
}

#[cfg(test)]
pub(crate) fn record_test_fd_peak() {
    ACTUAL_FD_PEAK.with(|state| {
        if let Some((baseline, peak)) = state.get() {
            state.set(Some((baseline, peak.max(actual_fd_count()))));
        }
    });
}

#[cfg(test)]
fn start_fd_peak() {
    let baseline = actual_fd_count();
    ACTUAL_FD_PEAK.set(Some((baseline, baseline)));
}

#[cfg(test)]
fn finish_fd_peak() -> usize {
    let (baseline, peak) = ACTUAL_FD_PEAK.take().expect("descriptor sampling enabled");
    assert_eq!(
        actual_fd_count(),
        baseline,
        "recognition's actual descriptors returned to baseline"
    );
    peak.saturating_sub(baseline)
}

pub const BULK_BUFFER_BYTES: usize = 32 * 1024;
pub const MAX_LOCAL_NAME_BYTES: usize = 3 * 255;
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const O_RESOLVE_BENEATH: i32 = 0x1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryIdentity {
    pub device: u64,
    pub inode: u64,
    pub birth_seconds: i64,
    pub birth_nanos: u32,
}

impl DirectoryIdentity {
    fn read(file: &File) -> io::Result<Self> {
        count_browser_io!(Stat);
        let m = file.metadata()?;
        Ok(Self::from_metadata(&m))
    }

    fn from_metadata(m: &std::fs::Metadata) -> Self {
        Self {
            device: m.st_dev(),
            inode: m.st_ino(),
            birth_seconds: m.st_birthtime(),
            birth_nanos: m.st_birthtime_nsec() as u32,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VolumeFacts {
    pub device: u64,
    pub local: bool,
    pub case_sensitive: Option<bool>,
    pub kind: VolumeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VolumeKind {
    Apfs,
    HfsPlus,
    Other([u8; 16]),
}

impl VolumeKind {
    fn from_name(name: [u8; 16]) -> Self {
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        match &name[..end] {
            b"apfs" => Self::Apfs,
            b"hfs" => Self::HfsPlus,
            _ => Self::Other(name),
        }
    }
}

pub fn is_local_mount(flags: u32) -> bool {
    flags & libc::MNT_LOCAL as u32 != 0
}

pub struct RootHandle {
    descriptor: File,
    path: PathBuf,
    identity: DirectoryIdentity,
    // Native callers can attach their original resource account without making
    // this engine-free Host depend on the browser's accounting implementation.
    // Declared last: the descriptor closes before its original account drops.
    owner: OnceLock<Arc<dyn Send + Sync>>,
}

impl std::fmt::Debug for RootHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RootHandle")
            .field("identity", &self.identity)
            .finish_non_exhaustive()
    }
}

impl RootHandle {
    /// Requires an absolute, native-selected path with no symlink components.
    /// Canonicalizing user input is a separate selection policy, never a
    /// fallback after a no-follow failure.
    pub fn open(path: &Path) -> io::Result<Arc<Self>> {
        Self::open_inner(path, None)
    }

    /// The account follows every RootHandle/DirectoryHandle alias, including
    /// future recognition/Open callers after the Browser Driver is released.
    pub fn open_owned(path: &Path, owner: Arc<dyn Send + Sync>) -> io::Result<Arc<Self>> {
        Self::open_inner(path, Some(owner))
    }

    fn open_inner(path: &Path, owner: Option<Arc<dyn Send + Sync>>) -> io::Result<Arc<Self>> {
        let descriptor = walk_absolute(path)?;
        let identity = DirectoryIdentity::read(&descriptor)?;
        let root = Arc::new(Self {
            descriptor,
            path: path.to_owned(),
            identity,
            owner: owner.map_or_else(OnceLock::new, OnceLock::from),
        });
        root.validate()?;
        Ok(root)
    }

    pub fn has_owner(&self) -> bool {
        self.owner.get().is_some()
    }

    /// Adopt one original account when native selection hands the descriptor
    /// to the Browser. Reloads share it; losing attempts release their payment.
    pub fn retain_owner(&self, owner: Arc<dyn Send + Sync>) {
        let _ = self.owner.set(owner);
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn identity(&self) -> DirectoryIdentity {
        self.identity
    }

    pub fn validate(&self) -> io::Result<()> {
        if DirectoryIdentity::read(&walk_absolute(&self.path)?)? != self.identity {
            return Err(changed());
        }
        Ok(())
    }

    /// Bounded descriptor-relative candidate selection. The caller carries
    /// the observation witness; no path is re-resolved to grant authority.
    pub fn candidate(
        self: &Arc<Self>,
        relative: &Path,
        expected: CandidateWitness,
    ) -> io::Result<HeldCandidate> {
        let names = candidate_components(relative)?;
        if names.is_empty() {
            return Err(changed());
        }
        let parent = self.open_directory(relative.parent().ok_or_else(changed)?)?;
        let candidate = HeldCandidate {
            root: self.clone(),
            directory: parent.witness(),
            name: names.last().ok_or_else(changed)?.clone(),
            expected,
            recognition: None,
        };
        candidate.open()?;
        Ok(candidate)
    }

    pub fn observed_candidate(
        self: &Arc<Self>,
        observed: &DirectoryWitness,
        relative: &Path,
        expected: CandidateWitness,
    ) -> io::Result<HeldCandidate> {
        let names = candidate_components(relative)?;
        if names.is_empty()
            || relative.parent() != Some(observed.relative.as_path())
            || self.identity != observed.root
        {
            return Err(changed());
        }
        let parent = self.open_directory(&observed.relative)?;
        if parent.identity != observed.identity || parent.ancestors != observed.ancestors {
            return Err(changed());
        }
        let candidate = HeldCandidate {
            root: self.clone(),
            directory: parent.witness(),
            name: names.last().ok_or_else(changed)?.clone(),
            expected,
            recognition: None,
        };
        candidate.open()?;
        Ok(candidate)
    }

    /// Quote the temporary ancestry retained by one offline recognition batch.
    /// Callers reserve this on the original observation account before opening.
    /// No new descriptor limit: the existing scheduler decides whether it fits.
    pub fn recognition_parent_resources(
        &self,
        observed: &DirectoryWitness,
    ) -> io::Result<(u32, u64)> {
        if self.identity != observed.root {
            return Err(changed());
        }
        let count = observed.ancestors.len();
        let bytes = std::mem::size_of::<RecognitionParent>()
            .saturating_add(observed.retained_bytes())
            .saturating_add(count.saturating_mul(std::mem::size_of::<RecognitionAncestor>()))
            .saturating_add(observed.relative.as_os_str().len())
            .saturating_add(count)
            .saturating_add(2 * std::mem::size_of::<usize>());
        Ok((u32::try_from(count).map_err(|_| changed())?, bytes as u64))
    }

    /// Retain only the no-follow ancestry below the already held Root. Root
    /// selection/name validation stays with RootHandle, as in the walking path.
    /// The owner must fund these FDs from the original recognition quote.
    pub fn recognition_parent(
        self: &Arc<Self>,
        observed: &DirectoryWitness,
        owner: Arc<dyn Send + Sync>,
    ) -> io::Result<Arc<RecognitionParent>> {
        let (count, _) = self.recognition_parent_resources(observed)?;
        self.validate()?;
        let names = relative_components(&observed.relative)?;
        if names.len() != observed.ancestors.len() {
            return Err(changed());
        }
        let mut ancestors: Vec<RecognitionAncestor> = Vec::with_capacity(count as usize);
        for (name, expected) in names.into_iter().zip(&observed.ancestors) {
            let parent = ancestors
                .last()
                .map_or(self.descriptor.as_raw_fd(), |a| a.descriptor.as_raw_fd());
            let descriptor = open_at(parent, &name)?;
            let identity = DirectoryIdentity::read(&descriptor)?;
            if identity != *expected {
                return Err(changed());
            }
            ancestors.push(RecognitionAncestor {
                descriptor,
                name,
                identity,
            });
        }
        if ancestors.last().map_or(self.identity, |a| a.identity) != observed.identity {
            return Err(changed());
        }
        let parent = Arc::new(RecognitionParent {
            ancestors,
            walking: None,
            observed: observed.clone(),
            root: self.clone(),
            _owner: owner,
        });
        parent.validate()?;
        Ok(parent)
    }

    /// Preserve the original bounded descriptor walk when retaining all
    /// below-Root ancestors cannot fit the recognition operation's own quote.
    pub fn walking_recognition_parent(
        self: &Arc<Self>,
        observed: &DirectoryWitness,
        owner: Arc<dyn Send + Sync>,
    ) -> io::Result<Arc<RecognitionParent>> {
        if self.identity != observed.root {
            return Err(changed());
        }
        let directory = self.open_directory(&observed.relative)?;
        if directory.witness() != *observed {
            return Err(changed());
        }
        Ok(Arc::new(RecognitionParent {
            ancestors: Vec::new(),
            walking: Some(directory),
            observed: observed.clone(),
            root: self.clone(),
            _owner: owner,
        }))
    }

    pub(crate) fn recognition_directory(&self) -> io::Result<super::SecureDirectory> {
        // Legacy recognition follows the selected descriptor across rename.
        // Browser recognition uses HeldCandidate's strict ancestry validation.
        Ok(super::SecureDirectory {
            descriptor: self.descriptor.try_clone()?,
        })
    }

    pub fn open_directory(self: &Arc<Self>, relative: &Path) -> io::Result<DirectoryHandle> {
        self.validate()?;
        let names = relative_components(relative)?;
        let mut current = open_at(self.descriptor.as_raw_fd(), c".")?;
        let mut ancestors = Vec::with_capacity(names.len());
        for name in &names {
            current = open_at(current.as_raw_fd(), name)?;
            ancestors.push(DirectoryIdentity::read(&current)?);
        }
        let identity = DirectoryIdentity::read(&current)?;
        let mut fs = std::mem::MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: current is live and fs is writable for exactly statfs.
        count_browser_io!(VolumeQuery);
        if unsafe { libc::fstatfs(current.as_raw_fd(), fs.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fstatfs succeeded and initialized fs.
        let fs = unsafe { fs.assume_init() };
        // SAFETY: fpathconf only observes a live descriptor; -1 stays unknown.
        count_browser_io!(VolumeQuery);
        let case_sensitive =
            match unsafe { libc::fpathconf(current.as_raw_fd(), libc::_PC_CASE_SENSITIVE) } {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            };
        let directory = DirectoryHandle {
            root: Arc::clone(self),
            descriptor: current,
            relative: relative.to_owned(),
            ancestors,
            identity,
            volume: VolumeFacts {
                device: identity.device,
                local: is_local_mount(fs.f_flags),
                case_sensitive,
                kind: VolumeKind::from_name(fs.f_fstypename.map(|byte| byte as u8)),
            },
        };
        directory.validate()?;
        Ok(directory)
    }
}

/// Bounded native ancestry proof captured by enumeration, not a display path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectoryWitness {
    root: DirectoryIdentity,
    relative: PathBuf,
    ancestors: Vec<DirectoryIdentity>,
    identity: DirectoryIdentity,
}

impl DirectoryWitness {
    pub fn retained_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.relative.capacity()
            + self.ancestors.capacity() * std::mem::size_of::<DirectoryIdentity>()
    }
}

#[derive(Debug)]
pub struct DirectoryHandle {
    root: Arc<RootHandle>,
    descriptor: File,
    relative: PathBuf,
    ancestors: Vec<DirectoryIdentity>,
    identity: DirectoryIdentity,
    volume: VolumeFacts,
}

impl DirectoryHandle {
    pub fn witness(&self) -> DirectoryWitness {
        DirectoryWitness {
            root: self.root.identity,
            relative: self.relative.clone(),
            ancestors: self.ancestors.clone(),
            identity: self.identity,
        }
    }
    pub fn same_binding(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
            && self.relative == other.relative
            && self.ancestors == other.ancestors
            && self.identity == other.identity
            && self.volume == other.volume
    }

    pub fn identity(&self) -> DirectoryIdentity {
        self.identity
    }
    pub fn volume(&self) -> VolumeFacts {
        self.volume
    }
    pub fn path(&self) -> PathBuf {
        if self.relative.as_os_str().is_empty() {
            self.root.path.clone()
        } else {
            self.root.path.join(&self.relative)
        }
    }

    /// All intermediate identities participate. Replacing an ancestor and
    /// moving the same leaf into it must still invalidate the old binding.
    pub fn validate(&self) -> io::Result<()> {
        self.root.validate()?;
        let mut current = open_at(self.root.descriptor.as_raw_fd(), c".")?;
        for (name, expected) in relative_components(&self.relative)?
            .iter()
            .zip(&self.ancestors)
        {
            current = open_at(current.as_raw_fd(), name)?;
            if DirectoryIdentity::read(&current)? != *expected {
                return Err(changed());
            }
        }
        if DirectoryIdentity::read(&current)? != self.identity {
            return Err(changed());
        }
        Ok(())
    }

    pub fn stream(&self) -> io::Result<DirectoryStream> {
        self.stream_between(|| {})
    }

    fn stream_between(&self, between: impl FnOnce()) -> io::Result<DirectoryStream> {
        self.validate()?;
        between();
        // Open '.', not the display path; dup would share the enumeration offset.
        let descriptor = open_at(self.descriptor.as_raw_fd(), c".")?;
        if DirectoryIdentity::read(&descriptor)? != self.identity {
            return Err(changed());
        }
        self.validate()?;
        Ok(DirectoryStream {
            descriptor,
            buffer: Box::new([0; BULK_BUFFER_BYTES / 8]),
            position: 0,
            remaining: 0,
            ended: false,
        })
    }
}

/// Identity and optional metadata actually observed by the namespace Driver.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CandidateWitness {
    pub identity: DirectoryIdentity,
    pub directory: bool,
    pub size: Option<u64>,
    pub modified: Option<(i64, u32)>,
}

struct RecognitionAncestor {
    descriptor: File,
    name: CString,
    identity: DirectoryIdentity,
}

/// Batch-scoped parent authority. The original payment outlives all FDs and
/// candidate aliases; it is never installed in a Session or used to enumerate.
pub struct RecognitionParent {
    ancestors: Vec<RecognitionAncestor>,
    walking: Option<DirectoryHandle>,
    observed: DirectoryWitness,
    root: Arc<RootHandle>,
    _owner: Arc<dyn Send + Sync>,
}

impl std::fmt::Debug for RecognitionParent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecognitionParent")
            .finish_non_exhaustive()
    }
}

impl RecognitionParent {
    pub fn is_cached(&self) -> bool {
        self.walking.is_none()
    }

    fn parent_fd(&self) -> RawFd {
        if let Some(directory) = &self.walking {
            return directory.descriptor.as_raw_fd();
        }
        self.ancestors
            .last()
            .map_or(self.root.descriptor.as_raw_fd(), |a| {
                a.descriptor.as_raw_fd()
            })
    }

    pub fn validate(&self) -> io::Result<()> {
        if let Some(directory) = &self.walking {
            return directory.validate();
        }
        self.root.validate()?;
        let mut parent = self.root.descriptor.as_raw_fd();
        for ancestor in &self.ancestors {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            count_browser_io!(Stat);
            #[cfg(test)]
            NAME_LOOKUPS.with(|count| count.set(count.get() + 1));
            // SAFETY: both descriptors are live; the single name and output
            // buffer have their stated sizes. No symlink is followed.
            if unsafe {
                libc::fstatat(
                    parent,
                    ancestor.name.as_ptr(),
                    stat.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            } != 0
            {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: successful fstatat initialized stat.
            let stat = unsafe { stat.assume_init() };
            let identity = DirectoryIdentity {
                device: stat.st_dev as u64,
                inode: stat.st_ino,
                birth_seconds: stat.st_birthtime,
                birth_nanos: stat.st_birthtime_nsec as u32,
            };
            if stat.st_mode & libc::S_IFMT != libc::S_IFDIR || identity != ancestor.identity {
                return Err(changed());
            }
            parent = ancestor.descriptor.as_raw_fd();
        }
        Ok(())
    }

    pub fn observed_candidate(
        self: &Arc<Self>,
        observed: &DirectoryWitness,
        relative: &Path,
        expected: CandidateWitness,
    ) -> io::Result<HeldCandidate> {
        self.observed_candidate_between(observed, relative, expected, || {})
    }

    fn observed_candidate_between(
        self: &Arc<Self>,
        observed: &DirectoryWitness,
        relative: &Path,
        expected: CandidateWitness,
        between: impl FnOnce(),
    ) -> io::Result<HeldCandidate> {
        let names = candidate_components(relative)?;
        if self.observed != *observed || relative.parent() != Some(observed.relative.as_path()) {
            return Err(changed());
        }
        self.validate()?;
        between();
        let mut candidate = HeldCandidate {
            root: self.root.clone(),
            directory: observed.clone(),
            name: names.last().ok_or_else(changed)?.clone(),
            expected,
            recognition: None,
        };
        let descriptor = candidate.open_at_parent(self.parent_fd())?;
        candidate.recognition = Some(RecognitionFile {
            descriptor,
            parent: self.clone(),
        });
        Ok(candidate)
    }
}

struct RecognitionFile {
    descriptor: File,
    parent: Arc<RecognitionParent>,
}
impl std::fmt::Debug for RecognitionFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecognitionFile")
            .finish_non_exhaustive()
    }
}

/// The original Root descriptor and observed ancestry, retained through Open.
/// Child descriptors are short-lived; accepted Sessions share the Root FD.
#[derive(Debug)]
pub struct HeldCandidate {
    root: Arc<RootHandle>,
    directory: DirectoryWitness,
    name: CString,
    expected: CandidateWitness,
    recognition: Option<RecognitionFile>,
}
impl HeldCandidate {
    pub fn display_path(&self) -> PathBuf {
        self.root
            .path
            .join(&self.directory.relative)
            .join(std::ffi::OsStr::from_bytes(self.name.to_bytes()))
    }
    pub fn is_directory(&self) -> bool {
        self.expected.directory
    }
    pub fn open(&self) -> io::Result<File> {
        self.open_between(|| {})
    }
    fn open_between(&self, between: impl FnOnce()) -> io::Result<File> {
        if let Some(recognition) = &self.recognition {
            // The application owns one pre/post fence around the entire
            // recognition. Reopen only the checked single name, so callers
            // retain independent file offsets (dup/try_clone would share one).
            between();
            return self.open_at_parent(recognition.parent.parent_fd());
        }
        let parent = self.open_parent()?;
        between();
        let file = self.open_at_parent(parent.descriptor.as_raw_fd())?;
        parent.validate()?;
        Ok(file)
    }
    pub fn is_recognition_only(&self) -> bool {
        self.recognition.is_some()
    }

    /// One final fence after all magic/marker reads. No source authority or
    /// Session may retain this candidate, even after this fence succeeds.
    pub fn finish_recognition(&self) -> io::Result<()> {
        let Some(recognition) = &self.recognition else {
            return Err(changed());
        };
        self.check_file(&recognition.descriptor)?;
        // Recheck the current name before the ancestry post-fence, matching
        // ordinary open's ordering. Drop its temporary FD before Root's walk.
        self.open_at_parent(recognition.parent.parent_fd())?;
        recognition.parent.validate()?;
        Ok(())
    }

    fn open_at_parent(&self, parent: RawFd) -> io::Result<File> {
        #[cfg(test)]
        NAME_LOOKUPS.with(|count| count.set(count.get() + 1));
        // SAFETY: the held parent and checked single component remain live.
        let raw = unsafe {
            libc::openat(
                parent,
                self.name.as_ptr(),
                libc::O_RDONLY
                    | libc::O_CLOEXEC
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK
                    | if self.expected.directory {
                        libc::O_DIRECTORY
                    } else {
                        0
                    },
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned one newly owned descriptor.
        let file = unsafe { File::from_raw_fd(raw) };
        #[cfg(test)]
        record_test_fd_peak();
        self.check_file(&file)?;
        Ok(file)
    }
    fn open_parent(&self) -> io::Result<DirectoryHandle> {
        let parent = self.root.open_directory(&self.directory.relative)?;
        if parent.identity != self.directory.identity
            || parent.ancestors != self.directory.ancestors
        {
            return Err(changed());
        }
        Ok(parent)
    }
    fn check_file(&self, file: &File) -> io::Result<()> {
        count_browser_io!(Stat);
        let m = file.metadata()?;
        if DirectoryIdentity::from_metadata(&m) != self.expected.identity
            || m.is_dir() != self.expected.directory
            || !(m.is_dir() || m.is_file())
            || self
                .expected
                .size
                .is_some_and(|size| !m.is_dir() && size != m.len())
            || self
                .expected
                .modified
                .is_some_and(|time| time != (m.st_mtime(), m.st_mtime_nsec() as u32))
        {
            return Err(changed());
        }
        Ok(())
    }
    pub(crate) fn recognition_candidate(&self) -> Result<super::OpenedCandidate, super::FsError> {
        let file = self.open().map_err(super::FsError::io)?;
        let before = super::object_stamp(&file)?;
        if self.expected.directory {
            Ok(super::OpenedCandidate::Directory {
                directory: super::SecureDirectory { descriptor: file },
                before,
            })
        } else {
            let bytes = file.metadata().map_err(super::FsError::io)?.len();
            Ok(super::OpenedCandidate::File {
                descriptor: file,
                bytes,
                before,
            })
        }
    }

    pub fn file_read_lease(
        &self,
        policy: &crate::FileReadLeasePolicy,
        deadline: std::time::Instant,
    ) -> Result<crate::FileReadLease, crate::FileReadLeaseError> {
        if self.is_recognition_only() {
            return Err(crate::FileReadLeaseError::source_changed());
        }
        let map = |_: io::Error| crate::FileReadLeaseError::source_changed();
        self.open().map_err(map)?;
        let parent = self.open_parent().map_err(map)?;
        let lease = crate::FileReadLease::open_relative(
            &self.display_path(),
            parent.descriptor.try_clone().map_err(map)?,
            self.name.clone(),
            policy,
            deadline,
        )?;
        self.check_file(lease.held_file()).map_err(map)?;
        parent.validate().map_err(map)?;
        Ok(lease)
    }
}

fn changed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "directory binding changed")
}

fn candidate_components(path: &Path) -> io::Result<Vec<CString>> {
    use prisena_format_plugin_contract::{
        MAX_PATH_COMPONENT_BYTES, MAX_PATH_COMPONENTS, MAX_RELATIVE_PATH_BYTES,
    };
    if path.as_os_str().len() > MAX_RELATIVE_PATH_BYTES
        || path.components().count() > MAX_PATH_COMPONENTS
        || path
            .as_os_str()
            .as_bytes()
            .split(|b| *b == b'/')
            .any(|p| p == b"." || p == b".." || p.len() > MAX_PATH_COMPONENT_BYTES)
    {
        return Err(changed());
    }
    relative_components(path)
}

fn relative_components(path: &Path) -> io::Result<Vec<CString>> {
    path.components()
        .map(|part| match part {
            Component::Normal(name) => CString::new(name.as_bytes()).map_err(|_| changed()),
            _ => Err(changed()),
        })
        .collect()
}

fn walk_absolute(path: &Path) -> io::Result<File> {
    if !path.is_absolute() {
        return Err(changed());
    }
    let mut current = open_at(libc::AT_FDCWD, c"/")?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => {
                current = open_at(
                    current.as_raw_fd(),
                    &CString::new(name.as_bytes()).map_err(|_| changed())?,
                )?;
            }
            _ => return Err(changed()),
        }
    }
    Ok(current)
}

fn extra_flags() -> i32 {
    static FLAGS: OnceLock<i32> = OnceLock::new();
    *FLAGS.get_or_init(|| {
        let mut value = [0u8; 64];
        let mut size = value.len();
        // SAFETY: both output buffers have their stated sizes, input is a C literal.
        let ok = unsafe {
            libc::sysctlbyname(
                c"kern.osrelease".as_ptr(),
                value.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        let major = ok
            .then(|| value.split(|b| *b == b'.' || *b == 0).next())
            .flatten()
            .and_then(|v| std::str::from_utf8(v).ok())
            .and_then(|v| v.parse::<u32>().ok());
        // Conservative gate: Darwin 25/macOS 26 SDK includes both flags.
        // Older systems keep the same component-at-a-time no-follow algorithm.
        if major.is_some_and(|v| v >= 25) {
            O_RESOLVE_BENEATH | libc::O_NOFOLLOW_ANY
        } else {
            0
        }
    })
}

fn open_at(parent: RawFd, name: &CStr) -> io::Result<File> {
    count_browser_io!(DirectoryOpen);
    #[cfg(test)]
    DIRECTORY_OPENS.with(|count| count.set(count.get() + 1));
    #[cfg(test)]
    NAME_LOOKUPS.with(|count| count.set(count.get() + 1));
    let extra = if name.to_bytes() == b"/" {
        0
    } else {
        extra_flags()
    };
    // Darwin rejects O_NOFOLLOW | O_NOFOLLOW_ANY with EINVAL. The gated
    // stronger flag replaces that bit, never the component-at-a-time walk.
    let nofollow = if extra & libc::O_NOFOLLOW_ANY == 0 {
        libc::O_NOFOLLOW
    } else {
        0
    };
    // SAFETY: parent is live (or AT_FDCWD), name is NUL terminated. No creation.
    let fd = unsafe {
        libc::openat(
            parent,
            name.as_ptr(),
            libc::O_RDONLY
                | libc::O_CLOEXEC
                | libc::O_DIRECTORY
                | nofollow
                | libc::O_NONBLOCK
                | extra,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned one newly owned descriptor.
    let file = unsafe { File::from_raw_fd(fd) };
    #[cfg(test)]
    record_test_fd_peak();
    Ok(file)
}

#[derive(Debug)]
pub struct LocalEntry {
    pub name: Vec<u8>,
    /// Darwin vnode type: VREG=1, VDIR=2, VLNK=5; unknown remains None.
    pub kind: Option<u32>,
    pub identity: Option<DirectoryIdentity>,
    pub size: Option<u64>,
    pub modified: Option<(i64, u32)>,
}

/// A bounded record can be unusable without invalidating its parent binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalOmission {
    Unrepresentable,
    Attributes,
}

#[derive(Debug)]
pub enum LocalRecord {
    Entry(LocalEntry),
    Omitted(LocalOmission),
}

pub struct DirectoryStream {
    descriptor: File,
    // Eight-byte aligned, fixed capacity; no libc DIR hidden read-ahead buffer.
    buffer: Box<[u64; BULK_BUFFER_BYTES / 8]>,
    position: usize,
    remaining: usize,
    ended: bool,
}

impl DirectoryStream {
    pub fn ended(&self) -> bool {
        self.ended
    }
    pub fn buffered(&self) -> bool {
        self.remaining != 0
    }

    /// One syscall; caller reserves and admits each refill separately. Report
    /// all returned records as source bytes even when demand consumes only one.
    pub fn refill(&mut self) -> io::Result<usize> {
        if self.buffered() || self.ended {
            return Ok(0);
        }
        let mut attrs = libc::attrlist {
            bitmapcount: libc::ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: libc::ATTR_CMN_RETURNED_ATTRS
                | ATTR_CMN_ERROR
                | libc::ATTR_CMN_NAME
                | libc::ATTR_CMN_DEVID
                | libc::ATTR_CMN_OBJTYPE
                | libc::ATTR_CMN_CRTIME
                | libc::ATTR_CMN_MODTIME
                | libc::ATTR_CMN_FILEID,
            volattr: 0,
            dirattr: 0,
            fileattr: libc::ATTR_FILE_DATALENGTH,
            forkattr: 0,
        };
        // SAFETY: fd is an independent directory stream, attrs and the fixed
        // aligned buffer are writable for the exact lengths passed to Darwin.
        count_browser_io!(ReadCall);
        let count = unsafe {
            libc::getattrlistbulk(
                self.descriptor.as_raw_fd(),
                (&mut attrs as *mut libc::attrlist).cast(),
                self.buffer.as_mut_ptr().cast(),
                BULK_BUFFER_BYTES,
                libc::FSOPT_PACK_INVAL_ATTRS as u64,
            )
        };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        self.accept_refill(count as usize)
    }

    fn accept_refill(&mut self, count: usize) -> io::Result<usize> {
        let mut bytes = 0usize;
        for _ in 0..count {
            let length = u32_at(self.bytes(), bytes)? as usize;
            // RETURNED_ATTRS + ERROR are enough to report a failed item.
            if length < 28 || !length.is_multiple_of(8) {
                return Err(changed());
            }
            bytes = bytes
                .checked_add(length)
                .filter(|v| *v <= BULK_BUFFER_BYTES)
                .ok_or_else(changed)?;
        }
        self.ended = count == 0;
        self.position = 0;
        self.remaining = count;
        Ok(bytes)
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: every initialized u64 byte is readable; allocation stays live.
        unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast(), BULK_BUFFER_BYTES) }
    }

    pub fn pop(&mut self) -> io::Result<Option<LocalRecord>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        count_browser_io!(Entry);
        let length = u32_at(self.bytes(), self.position)? as usize;
        let end = self.position.checked_add(length).ok_or_else(changed)?;
        let record = self.bytes().get(self.position..end).ok_or_else(changed)?;
        let entry = if u32_at(record, 24)? != 0 {
            LocalRecord::Omitted(LocalOmission::Attributes)
        } else {
            match parse_record(record) {
                Ok(entry) => LocalRecord::Entry(entry),
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    LocalRecord::Omitted(LocalOmission::Unrepresentable)
                }
                Err(_) => LocalRecord::Omitted(LocalOmission::Attributes),
            }
        };
        self.position = end;
        self.remaining -= 1;
        Ok(Some(entry))
    }
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(
        bytes
            .get(at..at + 4)
            .ok_or_else(changed)?
            .try_into()
            .map_err(|_| changed())?,
    ))
}
fn u64_at(bytes: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from_ne_bytes(
        bytes
            .get(at..at + 8)
            .ok_or_else(changed)?
            .try_into()
            .map_err(|_| changed())?,
    ))
}

fn parse_record(record: &[u8]) -> io::Result<LocalEntry> {
    // ATTR_CMN_RETURNED_ATTRS, then ERROR (special ordering), then requested
    // attributes in bitmap order. PACK_INVAL_ATTRS reserves missing fields too.
    let common = u32_at(record, 4)?;
    let file = u32_at(record, 16)?;
    let error = u32_at(record, 24)?;
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    if common & libc::ATTR_CMN_NAME == 0 {
        return Err(changed());
    }
    let offset = u32_at(record, 28)? as i32;
    let length = u32_at(record, 32)? as usize;
    let start = 28i64
        .checked_add(i64::from(offset))
        .filter(|v| {
            *v >= if file & libc::ATTR_FILE_DATALENGTH != 0 {
                92
            } else {
                84
            }
        })
        .ok_or_else(changed)? as usize;
    let name = record
        .get(start..start.checked_add(length).ok_or_else(changed)?)
        .ok_or_else(changed)?;
    if !(2..=MAX_LOCAL_NAME_BYTES + 1).contains(&length)
        || name.last() != Some(&0)
        || name[..length - 1].contains(&0)
        || name.contains(&b'/')
    {
        return Err(changed());
    }
    let nanos = |at| -> io::Result<u32> {
        u32::try_from(u64_at(record, at)?)
            .ok()
            .filter(|n| *n <= 999_999_999)
            .ok_or_else(changed)
    };
    let identity_bits = libc::ATTR_CMN_DEVID | libc::ATTR_CMN_FILEID | libc::ATTR_CMN_CRTIME;
    Ok(LocalEntry {
        name: name[..length - 1].to_vec(),
        kind: (common & libc::ATTR_CMN_OBJTYPE != 0)
            .then(|| u32_at(record, 40))
            .transpose()?,
        identity: if common & identity_bits == identity_bits {
            Some(DirectoryIdentity {
                device: u32_at(record, 36)? as i32 as u64,
                inode: u64_at(record, 76)?,
                birth_seconds: u64_at(record, 44)? as i64,
                birth_nanos: nanos(52)?,
            })
        } else {
            None
        },
        modified: if common & libc::ATTR_CMN_MODTIME != 0 {
            Some((u64_at(record, 60)? as i64, nanos(68)?))
        } else {
            None
        },
        size: if file & libc::ATTR_FILE_DATALENGTH != 0 {
            Some(u64_at(record, 84)?)
        } else {
            None
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps_c_actual_fd_peaks_fit_original_file_and_compiled_marker_quotes() {
        // Process isolation excludes unrelated parallel tests' actual FDs.
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "candidate_fs::root_handle::tests::ps_c_actual_fd_peak_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PRISENA_PSC_FD_CHILD", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        print!("{}", String::from_utf8_lossy(&output.stdout));
    }

    #[test]
    #[ignore = "isolated descriptor measurement child, invoked by ps_c_actual_fd_peaks_fit_original_file_and_compiled_marker_quotes"]
    fn ps_c_actual_fd_peak_child() {
        use crate::recognition::{
            RecognitionCatalog, RecognitionOutcome, compile_plugin_recognition,
        };
        use prisena_format_plugin_contract::{
            InspectionTargetShapeV1, PluginRecognitionV1, RecognitionMarkerKindV1, SourceMode,
        };
        if std::env::var_os("PRISENA_PSC_FD_CHILD").is_none() {
            return;
        }
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/formats");
        let mut declarations = Vec::new();
        // Delta is paused under plugins/paused (ADR-0301); add it back with it.
        for id in ["iceberg", "hudi", "paimon"] {
            let source: serde_json::Value =
                serde_json::from_slice(&std::fs::read(base.join(id).join("plugin.json")).unwrap())
                    .unwrap();
            let rule: PluginRecognitionV1 =
                serde_json::from_value(source["recognition"].clone()).unwrap();
            let markers = &rule.directory.as_ref().unwrap().markers;
            assert_eq!(markers.len(), 1);
            assert_eq!(Path::new(&markers[0].path).components().count(), 1);
            declarations.push((id.to_owned(), rule));
        }
        // A future bounded rule cohort exercises the full four-marker/depth-4
        // shape too; its quote must change with the compiled rules.
        let nested: PluginRecognitionV1 = serde_json::from_value(serde_json::json!({
            "directory":{"markers":(0..4).map(|n|serde_json::json!({"path":format!("m{n}/a/b/c"),"kind":"directory"})).collect::<Vec<_>>()}
        })).unwrap();
        declarations.push(("nested".into(), nested));
        for case in 0..=declarations.len() {
            let tree = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
            let relative_parent = Path::new("a/b/c");
            let parent_path = tree.path().join(relative_parent);
            std::fs::create_dir_all(&parent_path).unwrap();
            let file_case = case == declarations.len();
            let name = if file_case { "item.parquet" } else { "table" };
            let path = parent_path.join(name);
            let declaration = if file_case {
                std::fs::write(&path, b"PAR1PAR1").unwrap();
                serde_json::from_value(serde_json::json!({"extensions":[".parquet"],"magicStartHex":"50415231","magicEndHex":"50415231"})).unwrap()
            } else {
                std::fs::create_dir(&path).unwrap();
                let rule = &declarations[case].1;
                for marker in &rule.directory.as_ref().unwrap().markers {
                    match marker.kind {
                        RecognitionMarkerKindV1::Directory => {
                            std::fs::create_dir_all(path.join(&marker.path)).unwrap()
                        }
                        RecognitionMarkerKindV1::File => {
                            let target = path.join(&marker.path);
                            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                            std::fs::write(target, []).unwrap();
                        }
                    }
                }
                rule.clone()
            };
            let id = if file_case {
                "file"
            } else {
                declarations[case].0.as_str()
            };
            let shape = if file_case {
                InspectionTargetShapeV1::File
            } else {
                InspectionTargetShapeV1::Directory
            };
            let catalog = RecognitionCatalog::new(vec![
                compile_plugin_recognition(id, vec![SourceMode::LocalFd], &declaration, shape)
                    .unwrap(),
            ]);
            let marker_fds = catalog.max_marker_fds();
            assert_eq!(
                marker_fds,
                if file_case {
                    0
                } else if id == "nested" {
                    16
                } else {
                    1
                }
            );
            let root = RootHandle::open(tree.path()).unwrap();
            let observed = root.open_directory(relative_parent).unwrap().witness();
            let file = File::open(&path).unwrap();
            let metadata = file.metadata().unwrap();
            let expected = CandidateWitness {
                identity: DirectoryIdentity::read(&file).unwrap(),
                directory: !file_case,
                size: Some(metadata.len()),
                modified: Some((metadata.st_mtime(), metadata.st_mtime_nsec() as u32)),
            };
            drop(file);
            start_fd_peak();
            {
                let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
                let candidate = parent
                    .observed_candidate(&observed, &relative_parent.join(name), expected)
                    .unwrap();
                assert!(matches!(
                    catalog.recognize_held(&candidate),
                    RecognitionOutcome::Recognized { .. }
                ));
                candidate.finish_recognition().unwrap();
            }
            let peak = finish_fd_peak();
            let quote = 6 + marker_fds as usize;
            assert!(peak <= quote, "{id}: measured={peak}, quote={quote}");
            if file_case {
                assert_eq!(peak, 6, "D=3 must exercise the transient Root-walk peak");
            }
            println!("PSC_FD_PEAK format={id} depth=3 actual={peak} quote={quote}");
        }
    }

    fn recognition_fixture() -> (
        tempfile::TempDir,
        Arc<RootHandle>,
        DirectoryWitness,
        CandidateWitness,
    ) {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ps-c-checks");
        std::fs::create_dir_all(&base).unwrap();
        let tree = tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap();
        std::fs::create_dir_all(tree.path().join("root/parent/child")).unwrap();
        std::fs::write(tree.path().join("root/parent/child/file"), b"source").unwrap();
        let root = RootHandle::open(&tree.path().join("root")).unwrap();
        let directory = root.open_directory(Path::new("parent/child")).unwrap();
        let mut stream = directory.stream().unwrap();
        stream.refill().unwrap();
        let LocalRecord::Entry(entry) = stream.pop().unwrap().unwrap() else {
            panic!("entry");
        };
        let expected = CandidateWitness {
            identity: entry.identity.unwrap(),
            directory: false,
            size: entry.size,
            modified: entry.modified,
        };
        (tree, root, directory.witness(), expected)
    }

    #[test]
    fn ps_c_parent_quote_counts_only_directories_below_root() {
        let (_tree, root, observed, _) = recognition_fixture();
        assert_eq!(root.recognition_parent_resources(&observed).unwrap().0, 2);
    }

    #[test]
    fn ps_c_replacement_between_precheck_and_open_cannot_pass_the_post_fence() {
        for walking in [false, true] {
            for replacement in ["entry", "entry-symlink", "ancestor", "ancestor-symlink"] {
                let (tree, root, observed, expected) = recognition_fixture();
                let parent = if walking {
                    root.walking_recognition_parent(&observed, Arc::new(()))
                        .unwrap()
                } else {
                    root.recognition_parent(&observed, Arc::new(())).unwrap()
                };
                let result = parent
                    .observed_candidate_between(
                        &observed,
                        Path::new("parent/child/file"),
                        expected,
                        || {
                            let path = tree.path().join(if replacement.starts_with("entry") {
                                "root/parent/child/file"
                            } else {
                                "root/parent"
                            });
                            let old = tree.path().join("old");
                            std::fs::rename(&path, &old).unwrap();
                            if replacement.ends_with("symlink") {
                                std::os::unix::fs::symlink(&old, &path).unwrap();
                            } else if replacement == "entry" {
                                std::fs::write(&path, b"source").unwrap();
                            } else {
                                std::fs::create_dir(&path).unwrap();
                                std::fs::rename(old.join("child"), path.join("child")).unwrap();
                            }
                        },
                    )
                    .and_then(|candidate| candidate.finish_recognition());
                assert!(result.is_err(), "walking={walking}, {replacement}");
            }
        }
    }

    #[test]
    fn ps_c_ordinary_open_postcheck_catches_same_leaf_under_replaced_parent() {
        let (tree, root, observed, expected) = recognition_fixture();
        let candidate = root
            .observed_candidate(&observed, Path::new("parent/child/file"), expected)
            .unwrap();
        let result = candidate.open_between(|| {
            std::fs::rename(tree.path().join("root/parent"), tree.path().join("old")).unwrap();
            std::fs::create_dir(tree.path().join("root/parent")).unwrap();
            std::fs::rename(
                tree.path().join("old/child"),
                tree.path().join("root/parent/child"),
            )
            .unwrap();
        });
        assert!(
            result.is_err(),
            "opening the original file must still reject the replaced ancestry"
        );
    }

    #[test]
    fn ps_c_above_root_ancestry_is_owned_by_root_handle_validation() {
        let (tree, root, observed, expected) = recognition_fixture();
        let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
        let old = tree.path().with_extension("old");
        std::fs::rename(tree.path(), &old).unwrap();
        std::fs::create_dir(tree.path()).unwrap();
        std::fs::rename(old.join("root"), tree.path().join("root")).unwrap();
        root.validate().unwrap();
        parent
            .observed_candidate(&observed, Path::new("parent/child/file"), expected)
            .unwrap()
            .finish_recognition()
            .unwrap();
        std::fs::remove_dir(old).unwrap();
    }

    #[test]
    fn ps_c_recognition_candidate_cannot_issue_a_file_read_lease() {
        let (_tree, root, observed, expected) = recognition_fixture();
        let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
        let candidate = parent
            .observed_candidate(&observed, Path::new("parent/child/file"), expected)
            .unwrap();
        candidate.finish_recognition().unwrap();
        let policy = crate::FileReadLeasePolicy::new(
            crate::FileReadLeaseMode::SharedOfdWholeFile,
            1024,
            &[],
        )
        .unwrap();
        assert!(candidate.is_recognition_only());
        assert!(
            candidate
                .file_read_lease(
                    &policy,
                    std::time::Instant::now() + std::time::Duration::from_secs(1)
                )
                .is_err()
        );
    }

    #[test]
    fn ps_c_batch_opens_ancestry_once_and_preserves_candidate_reads() {
        use std::io::Read;
        let (_tree, root, observed, expected) = recognition_fixture();
        let relative = Path::new("parent/child/file");
        DIRECTORY_OPENS.set(0);
        for _ in 0..4 {
            root.observed_candidate(&observed, relative, expected)
                .unwrap()
                .open()
                .unwrap();
        }
        let original_opens = DIRECTORY_OPENS.get();
        DIRECTORY_OPENS.set(0);
        let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
        let ancestry_opens = DIRECTORY_OPENS.get();
        let root_lookups = root.path().components().count();
        assert_eq!(ancestry_opens, 2 * root_lookups + 2);
        assert!(original_opens > ancestry_opens * 4);
        for _ in 0..50 {
            NAME_LOOKUPS.set(0);
            let candidate = parent
                .observed_candidate(&observed, relative, expected)
                .unwrap();
            assert_eq!(NAME_LOOKUPS.get(), root_lookups + 2 + 1);
            let before_aliases = NAME_LOOKUPS.get();
            for _ in 0..3 {
                let mut bytes = Vec::new();
                candidate.open().unwrap().read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, b"source");
            }
            assert_eq!(
                NAME_LOOKUPS.get(),
                before_aliases + 3,
                "catalog reopens only the single candidate name, never ancestry"
            );
            candidate.finish_recognition().unwrap();
            assert_eq!(NAME_LOOKUPS.get(), 2 * (root_lookups + 2 + 1) + 3);
        }
        assert_eq!(
            DIRECTORY_OPENS.get(),
            ancestry_opens + 50 * 2 * root_lookups,
            "only RootHandle validation reopens; below-Root ancestors stay held"
        );
    }

    #[test]
    fn ps_c_batch_rejects_same_leaf_moved_under_a_replaced_ancestor() {
        let (tree, root, observed, expected) = recognition_fixture();
        let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
        let relative = Path::new("parent/child/file");
        let candidate = parent
            .observed_candidate(&observed, relative, expected)
            .unwrap();
        std::fs::rename(tree.path().join("root/parent"), tree.path().join("old")).unwrap();
        std::fs::create_dir(tree.path().join("root/parent")).unwrap();
        std::fs::rename(
            tree.path().join("old/child"),
            tree.path().join("root/parent/child"),
        )
        .unwrap();
        assert!(parent.validate().is_err());
        assert!(candidate.finish_recognition().is_err());
        assert!(root.recognition_parent(&observed, Arc::new(())).is_err());
    }

    #[test]
    fn ps_c_batch_rejects_replaced_entries_types_metadata_and_symlinks() {
        for replacement in ["file", "directory", "symlink", "modified"] {
            let (tree, root, observed, expected) = recognition_fixture();
            let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
            let relative = Path::new("parent/child/file");
            let candidate = parent
                .observed_candidate(&observed, relative, expected)
                .unwrap();
            let path = tree.path().join("root/parent/child/file");
            if replacement == "modified" {
                std::fs::write(&path, b"changed source").unwrap();
            } else {
                std::fs::rename(&path, tree.path().join("original")).unwrap();
                match replacement {
                    "file" => std::fs::write(&path, b"source").unwrap(),
                    "directory" => std::fs::create_dir(&path).unwrap(),
                    "symlink" => {
                        std::os::unix::fs::symlink(tree.path().join("original"), &path).unwrap()
                    }
                    _ => unreachable!(),
                }
            }
            assert!(candidate.finish_recognition().is_err(), "{replacement}");
            assert!(
                parent
                    .observed_candidate(&observed, relative, expected)
                    .is_err()
            );
        }
    }

    #[test]
    fn ps_c_batch_rejects_parent_and_root_replacement_or_symlink() {
        for replaced in ["root", "root/parent", "root/parent/child"] {
            for symlink in [false, true] {
                let (tree, root, observed, expected) = recognition_fixture();
                let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
                let relative = Path::new("parent/child/file");
                let candidate = parent
                    .observed_candidate(&observed, relative, expected)
                    .unwrap();
                let old = tree.path().join("old");
                let path = tree.path().join(replaced);
                std::fs::rename(&path, &old).unwrap();
                if symlink {
                    std::os::unix::fs::symlink(&old, &path).unwrap();
                } else {
                    std::fs::create_dir(&path).unwrap();
                }
                assert!(parent.validate().is_err(), "{replaced}, symlink={symlink}");
                assert!(candidate.finish_recognition().is_err());
                assert!(root.recognition_parent(&observed, Arc::new(())).is_err());
            }
        }
    }

    #[test]
    fn ps_c_batch_parent_cannot_authorize_another_directory_or_root() {
        let (tree, root, observed, expected) = recognition_fixture();
        let parent = root.recognition_parent(&observed, Arc::new(())).unwrap();
        let other = RootHandle::open(tree.path()).unwrap();
        let other_observed = other
            .open_directory(Path::new("root/parent/child"))
            .unwrap()
            .witness();
        assert!(
            parent
                .observed_candidate(
                    &other_observed,
                    Path::new("root/parent/child/file"),
                    expected
                )
                .is_err()
        );
        for relative in [
            "../file",
            "parent/file",
            "/parent/child/file",
            "parent/child/./file",
        ] {
            assert!(
                parent
                    .observed_candidate(&observed, Path::new(relative), expected)
                    .is_err()
            );
        }
    }

    #[test]
    fn ps_c_batch_parent_payment_outlives_all_candidate_aliases() {
        struct Payment(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for Payment {
            fn drop(&mut self) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let (_tree, root, observed, expected) = recognition_fixture();
        let releases = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let parent = root
            .recognition_parent(&observed, Arc::new(Payment(releases.clone())))
            .unwrap();
        let weak = Arc::downgrade(&parent);
        let candidate = parent
            .observed_candidate(&observed, Path::new("parent/child/file"), expected)
            .unwrap();
        drop(parent);
        assert_eq!(releases.load(std::sync::atomic::Ordering::SeqCst), 0);
        candidate.open().unwrap();
        drop(candidate);
        assert!(weak.upgrade().is_none());
        assert_eq!(releases.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn cr2_original_payment_follows_last_shared_handle_without_reload_duplication() {
        struct Payment(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for Payment {
            fn drop(&mut self) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        std::fs::create_dir_all(&base).unwrap();
        let tree = tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap();
        let root = RootHandle::open(tree.path()).unwrap();
        let releases = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        root.retain_owner(Arc::new(Payment(releases.clone())));
        assert!(root.has_owner());
        let directory = root.open_directory(Path::new("")).unwrap();
        root.retain_owner(Arc::new(Payment(releases.clone())));
        assert_eq!(releases.load(std::sync::atomic::Ordering::SeqCst), 1);
        drop(root);
        assert_eq!(releases.load(std::sync::atomic::Ordering::SeqCst), 1);
        directory.validate().unwrap();
        drop(directory);
        assert_eq!(releases.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn cr2_observed_ancestry_rejects_moving_the_same_directory_under_replacement() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp7-checks");
        std::fs::create_dir_all(&base).unwrap();
        let tree = tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap();
        std::fs::create_dir_all(tree.path().join("parent/child")).unwrap();
        std::fs::write(tree.path().join("parent/child/file"), b"source").unwrap();
        let root = RootHandle::open(tree.path()).unwrap();
        let directory = root.open_directory(Path::new("parent/child")).unwrap();
        let witness = directory.witness();
        let mut stream = directory.stream().unwrap();
        stream.refill().unwrap();
        let LocalRecord::Entry(entry) = stream.pop().unwrap().unwrap() else {
            panic!("entry");
        };
        let expected = CandidateWitness {
            identity: entry.identity.unwrap(),
            directory: false,
            size: entry.size,
            modified: entry.modified,
        };
        let relative = Path::new("parent/child/file");
        root.observed_candidate(&witness, relative, expected)
            .unwrap();
        std::fs::rename(tree.path().join("parent"), tree.path().join("old")).unwrap();
        std::fs::create_dir(tree.path().join("parent")).unwrap();
        std::fs::rename(
            tree.path().join("old/child"),
            tree.path().join("parent/child"),
        )
        .unwrap();
        assert!(
            root.observed_candidate(&witness, relative, expected)
                .is_err()
        );
        assert!(directory.validate().is_err());
    }

    #[test]
    fn per_item_attribute_errors_leave_the_next_record_and_parent_available() {
        for error in [libc::ENOENT, libc::EACCES, libc::ENOTDIR, libc::ELOOP] {
            let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
            for name in ["a", "b"] {
                std::fs::write(temp.path().join(name), []).unwrap();
            }
            let root = RootHandle::open(temp.path()).unwrap();
            let directory = root.open_directory(Path::new("")).unwrap();
            let mut stream = directory.stream().unwrap();
            stream.refill().unwrap();
            let mut word = stream.buffer[3].to_ne_bytes();
            word[..4].copy_from_slice(&(error as u32).to_ne_bytes());
            stream.buffer[3] = u64::from_ne_bytes(word);
            assert!(matches!(
                stream.pop().unwrap(),
                Some(LocalRecord::Omitted(LocalOmission::Attributes))
            ));
            assert!(matches!(stream.pop().unwrap(), Some(LocalRecord::Entry(_))));
            directory.validate().unwrap();
        }
    }

    #[test]
    fn malformed_refill_never_commits_buffered_state() {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let root = RootHandle::open(temp.path()).unwrap();
        let mut stream = root
            .open_directory(Path::new(""))
            .unwrap()
            .stream()
            .unwrap();
        let mut word = [0; 8];
        word[..4].copy_from_slice(&32u32.to_ne_bytes());
        stream.buffer[0] = u64::from_ne_bytes(word); // first record fits, second is malformed
        assert!(stream.accept_refill(2).is_err());
        assert!(!stream.buffered());
        assert!(!stream.ended());
        assert!(stream.pop().unwrap().is_none());
    }

    #[test]
    fn invalid_entry_timestamp_is_an_omission_not_a_directory_failure() {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        for name in ["a", "b"] {
            std::fs::write(temp.path().join(name), []).unwrap();
        }
        let root = RootHandle::open(temp.path()).unwrap();
        let mut stream = root
            .open_directory(Path::new(""))
            .unwrap()
            .stream()
            .unwrap();
        stream.refill().unwrap();
        // Birth nanoseconds occupy bytes 52..60 (unaligned to the u64 buffer).
        let invalid = 1_000_000_000u64.to_ne_bytes();
        let mut left = stream.buffer[6].to_ne_bytes();
        left[4..].copy_from_slice(&invalid[..4]);
        let mut right = stream.buffer[7].to_ne_bytes();
        right[..4].copy_from_slice(&invalid[4..]);
        stream.buffer[6] = u64::from_ne_bytes(left);
        stream.buffer[7] = u64::from_ne_bytes(right);
        assert!(matches!(
            stream.pop().unwrap(),
            Some(LocalRecord::Omitted(LocalOmission::Unrepresentable))
        ));
        assert!(matches!(stream.pop().unwrap(), Some(LocalRecord::Entry(_))));
    }

    #[test]
    fn replacement_between_validate_and_stream_never_lists_replacement() {
        replacement_checks(&std::env::temp_dir().canonicalize().unwrap());
    }

    fn replacement_checks(parent: &Path) {
        for symlink in [false, true] {
            let temp = tempfile::tempdir_in(parent).unwrap();
            let base = temp.path().canonicalize().unwrap();
            std::fs::create_dir(base.join("child")).unwrap();
            std::fs::create_dir(base.join("outside")).unwrap();
            std::fs::write(base.join("outside/secret"), b"x").unwrap();
            let root = RootHandle::open(&base).unwrap();
            let dir = root.open_directory(Path::new("child")).unwrap();
            let result = dir.stream_between(|| {
                std::fs::rename(base.join("child"), base.join("old")).unwrap();
                if symlink {
                    std::os::unix::fs::symlink(base.join("outside"), base.join("child")).unwrap();
                } else {
                    std::fs::rename(base.join("outside"), base.join("child")).unwrap();
                }
            });
            assert!(result.is_err(), "no replacement stream escapes validation");
        }
    }

    #[test]
    #[ignore = "requires hdiutil; validate/open replacement on both APFS modes"]
    fn apfs_volume_matrix() {
        for format in ["APFS", "Case-sensitive APFS"] {
            let temp = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
            let image = temp.path().join("volume.dmg");
            let mount = temp.path().join("mount");
            std::fs::create_dir(&mount).unwrap();
            let create = std::process::Command::new("hdiutil")
                .args([
                    "create",
                    "-size",
                    "128m",
                    "-fs",
                    format,
                    "-volname",
                    "PrisenaWP4",
                ])
                .arg(&image)
                .output()
                .unwrap();
            assert!(
                create.status.success(),
                "hdiutil create: {}",
                String::from_utf8_lossy(&create.stderr)
            );
            let attach = std::process::Command::new("hdiutil")
                .arg("attach")
                .arg(&image)
                .arg("-mountpoint")
                .arg(&mount)
                .arg("-nobrowse")
                .output()
                .unwrap();
            assert!(
                attach.status.success(),
                "hdiutil attach: {}",
                String::from_utf8_lossy(&attach.stderr)
            );
            struct Mounted(std::path::PathBuf);
            impl Drop for Mounted {
                fn drop(&mut self) {
                    let detached = std::process::Command::new("hdiutil")
                        .arg("detach")
                        .arg(&self.0)
                        .status()
                        .is_ok_and(|s| s.success());
                    if !detached {
                        let _ = std::process::Command::new("hdiutil")
                            .args(["detach", "-force"])
                            .arg(&self.0)
                            .status();
                    }
                }
            }
            let mounted = Mounted(mount.clone());
            replacement_checks(&mount);
            drop(mounted);
        }
    }

    #[test]
    fn child_activity_preserves_identity_and_network_mounts_disable_hints() {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let root = RootHandle::open(&temp.path().canonicalize().unwrap()).unwrap();
        let dir = root.open_directory(Path::new("")).unwrap();
        std::fs::write(temp.path().join("new"), b"x").unwrap();
        dir.validate().unwrap();
        assert!(!is_local_mount(0));
        assert!(is_local_mount(libc::MNT_LOCAL as u32));
        let mut stream = dir.stream().unwrap();
        assert!(stream.refill().unwrap() > 0);
        let LocalRecord::Entry(entry) = stream.pop().unwrap().unwrap() else {
            panic!("entry");
        };
        assert_eq!(entry.name, b"new");
        assert_eq!(entry.kind, Some(1));
        assert_eq!(entry.size, Some(1));
        assert!(entry.identity.is_some());
    }
}
