//! Native-only, bounded reads beneath one delivered table directory.

use std::ffi::CString;
use std::fs::{File, Metadata};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{Dir, Mode, OFlags, openat};

use crate::{AdapterFailure, AdapterSourceAccessError, AdapterSourceAuthority};

const MAX_ENTRIES: usize = 16_384;
const MAX_RETAINED_BYTES: usize = 4 * 1024 * 1024;
const MAX_NAME_BYTES: usize = 255;
const MAX_DEPTH: usize = 32;
const MAX_PATH_BYTES: usize = 4_096;

/// Accounted scratch policy for one directory walk/listing, additional to its
/// retained entries. The 64 KiB native DIR allowance is a conservative policy,
/// not a proved libc allocation/RSS bound. Darwin's temporary dirent name may
/// be 1024 bytes before the adapter's narrower 255-byte admission rejects it.
/// Components additionally own their Vec/CStrings before a directory opens.
pub const LOCAL_TABLE_LISTING_SCRATCH_BYTES: usize = 64 * 1024
    + MAX_PATH_BYTES
    + MAX_DEPTH * (std::mem::size_of::<CString>() + 1)
    + 1025
    + std::mem::size_of::<rustix::fs::DirEntry>()
    + std::mem::size_of::<Dir>()
    + std::mem::size_of::<File>()
    + 2 * std::mem::size_of::<usize>();

/// Explicitly select the delivered root, or one normal relative directory.
#[derive(Clone, Copy, Debug)]
pub enum LocalSourceDirectory<'a> {
    Root,
    Descendant(&'a Path),
}

/// Adapters may narrow these hard ceilings. Raw work includes `.` and `..`;
/// retained bytes count entry capacity and filename capacity, not process RSS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalSourceTreeLimits {
    pub raw_entries: usize,
    pub retained_bytes: usize,
    pub name_bytes: usize,
    pub depth: usize,
}

impl Default for LocalSourceTreeLimits {
    fn default() -> Self {
        Self {
            raw_entries: MAX_ENTRIES,
            retained_bytes: MAX_RETAINED_BYTES,
            name_bytes: MAX_NAME_BYTES,
            depth: MAX_DEPTH,
        }
    }
}

impl LocalSourceTreeLimits {
    fn validate(self) -> Result<(), AdapterFailure> {
        if self.raw_entries == 0
            || self.raw_entries > MAX_ENTRIES
            || self.retained_bytes == 0
            || self.retained_bytes > MAX_RETAINED_BYTES
            || self.name_bytes == 0
            || self.name_bytes > MAX_NAME_BYTES
            || self.depth == 0
            || self.depth > MAX_DEPTH
        {
            Err(failure("sourceTreeInvalidPolicy"))
        } else {
            Ok(())
        }
    }
}

/// An observation of one descriptor, not a content hash or table Revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalSourceWitness {
    pub device: u64,
    pub inode: u64,
    pub length: u64,
    pub modified_seconds: i64,
    pub modified_nanoseconds: i64,
    pub changed_seconds: i64,
    pub changed_nanoseconds: i64,
}

impl LocalSourceWitness {
    fn capture(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            length: metadata.len(),
            modified_seconds: metadata.mtime(),
            modified_nanoseconds: metadata.mtime_nsec(),
            changed_seconds: metadata.ctime(),
            changed_nanoseconds: metadata.ctime_nsec(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalSourceEntryKind {
    File,
    Directory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalSourceDirectoryEntry {
    pub name: String,
    pub kind: LocalSourceEntryKind,
    pub witness: LocalSourceWitness,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalSourceDirectoryListing {
    pub witness: LocalSourceWitness,
    pub entries: Vec<LocalSourceDirectoryEntry>,
    pub raw_entries: usize,
    pub retained_bytes: usize,
}

fn failure(code: &str) -> AdapterFailure {
    AdapterFailure::new(code, "source")
}

pub(crate) fn access_failure(error: AdapterSourceAccessError) -> AdapterFailure {
    failure(match error {
        AdapterSourceAccessError::Revoked => "connectionRevisionRevoked",
        AdapterSourceAccessError::Released => "sourceReleased",
        AdapterSourceAccessError::OutsideScope => "sourceOutsideScope",
        AdapterSourceAccessError::SourceChanged => "sourceChanged",
    })
}

pub(crate) fn access_error(error: AdapterFailure) -> AdapterSourceAccessError {
    match error.code.as_str() {
        "connectionRevisionRevoked" => AdapterSourceAccessError::Revoked,
        "sourceReleased" => AdapterSourceAccessError::Released,
        "sourceOutsideScope"
        | "sourceTreeNameLimit"
        | "sourceTreeDepthLimit"
        | "sourceTreePathLimit" => AdapterSourceAccessError::OutsideScope,
        _ => AdapterSourceAccessError::SourceChanged,
    }
}

fn live(source: &AdapterSourceAuthority) -> Result<(), AdapterFailure> {
    source.authorize_live().map_err(access_failure)
}

fn checkpoint(
    source: &AdapterSourceAuthority,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    live(source)?;
    check()?;
    live(source)
}

fn io_failure(error: std::io::Error) -> AdapterFailure {
    failure(match error.raw_os_error() {
        Some(libc::ENOENT) => "sourceTreeNotFound",
        Some(libc::ELOOP | libc::ENOTDIR) => "sourceChanged",
        _ => "sourceUnavailable",
    })
}

fn components(
    relative: &Path,
    limits: LocalSourceTreeLimits,
) -> Result<Vec<CString>, AdapterFailure> {
    let bytes = relative.as_os_str().as_bytes();
    if bytes.len() > MAX_PATH_BYTES {
        return Err(failure("sourceTreePathLimit"));
    }
    let text = relative
        .to_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| failure("sourceOutsideScope"))?;
    if bytes.contains(&0) || text.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(failure("sourceOutsideScope"));
    }
    let depth = text.split('/').count();
    if depth > limits.depth {
        return Err(failure("sourceTreeDepthLimit"));
    }
    let mut result = Vec::with_capacity(depth);
    for part in text.split('/') {
        if part.len() > limits.name_bytes {
            return Err(failure("sourceTreeNameLimit"));
        }
        result.push(CString::new(part).map_err(|_| failure("sourceOutsideScope"))?);
    }
    Ok(result)
}

pub(crate) fn validate_relative(relative: &Path) -> Result<(), AdapterFailure> {
    components(relative, LocalSourceTreeLimits::default()).map(|_| ())
}

fn open_child(
    source: &AdapterSourceAuthority,
    parent: &File,
    name: &std::ffi::CStr,
    directory: bool,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Arc<File>, AdapterFailure> {
    checkpoint(source, check)?;
    let flags = OFlags::RDONLY
        | OFlags::CLOEXEC
        | OFlags::NOFOLLOW
        | OFlags::NONBLOCK
        | if directory {
            OFlags::DIRECTORY
        } else {
            OFlags::empty()
        };
    let opened = openat(parent, name, flags, Mode::empty());
    live(source)?;
    let opened = Arc::new(File::from(
        opened.map_err(|error| io_failure(error.into()))?,
    ));
    let metadata = metadata(source, &opened, check)?;
    if !(metadata.is_file() || metadata.is_dir()) || directory && !metadata.is_dir() {
        return Err(failure("sourceChanged"));
    }
    checkpoint(source, check)?;
    Ok(opened)
}

fn metadata(
    source: &AdapterSourceAuthority,
    file: &File,
    check: &mut impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Metadata, AdapterFailure> {
    checkpoint(source, check)?;
    let metadata = file.metadata();
    live(source)?;
    metadata.map_err(io_failure)
}

pub(crate) fn open_member(
    source: &AdapterSourceAuthority,
    root: &Arc<File>,
    relative: &Path,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<Arc<File>, AdapterFailure> {
    let components = components(relative, LocalSourceTreeLimits::default())?;
    let mut parent = root.clone();
    for (index, name) in components.iter().enumerate() {
        parent = open_child(
            source,
            &parent,
            name,
            index + 1 != components.len(),
            &mut check,
        )?;
    }
    if !metadata(source, &parent, &mut check)?.is_file() {
        return Err(failure("sourceChanged"));
    }
    checkpoint(source, &mut check)?;
    Ok(parent)
}

pub(crate) fn list_directory(
    source: &AdapterSourceAuthority,
    root: &Arc<File>,
    directory: LocalSourceDirectory<'_>,
    limits: LocalSourceTreeLimits,
    mut check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<LocalSourceDirectoryListing, AdapterFailure> {
    limits.validate()?;
    checkpoint(source, &mut check)?;
    let mut parent = root.clone();
    let mut directory_depth = 0;
    let mut directory_path_bytes = 0;
    if let LocalSourceDirectory::Descendant(relative) = directory {
        let components = components(relative, limits)?;
        directory_depth = components.len();
        directory_path_bytes = relative.as_os_str().as_bytes().len();
        for name in components {
            parent = open_child(source, &parent, &name, true, &mut check)?;
        }
    }
    let before = LocalSourceWitness::capture(&metadata(source, &parent, &mut check)?);
    checkpoint(source, &mut check)?;
    // read_from reopens "." and therefore does not share directory offsets.
    let reader = Dir::read_from(parent.as_ref());
    live(source)?;
    let mut reader = reader.map_err(|error| io_failure(error.into()))?;
    let mut entries: Vec<LocalSourceDirectoryEntry> = Vec::new();
    let mut raw_entries = 0_usize;
    let mut names_capacity = 0_usize;
    loop {
        checkpoint(source, &mut check)?;
        let entry = reader.read();
        live(source)?;
        let Some(entry) = entry else {
            break;
        };
        raw_entries += 1;
        if raw_entries > limits.raw_entries {
            return Err(failure("sourceTreeEntryLimit"));
        }
        let entry = entry.map_err(|error| io_failure(error.into()))?;
        let name = entry.file_name();
        let bytes = name.to_bytes();
        if matches!(bytes, b"." | b"..") {
            continue;
        }
        if bytes.len() > limits.name_bytes {
            return Err(failure("sourceTreeNameLimit"));
        }
        if directory_depth >= limits.depth {
            return Err(failure("sourceTreeDepthLimit"));
        }
        if directory_path_bytes + usize::from(directory_path_bytes > 0) + bytes.len()
            > MAX_PATH_BYTES
        {
            return Err(failure("sourceTreePathLimit"));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| failure("sourceOutsideScope"))?;
        let new_capacity = if entries.len() == entries.capacity() {
            entries
                .capacity()
                .max(1)
                .saturating_mul(2)
                .min(limits.raw_entries)
        } else {
            entries.capacity()
        };
        let retained = new_capacity
            .checked_mul(std::mem::size_of::<LocalSourceDirectoryEntry>())
            .and_then(|bytes| bytes.checked_add(names_capacity))
            .and_then(|bytes| bytes.checked_add(text.len()))
            .ok_or_else(|| failure("sourceTreeByteLimit"))?;
        if retained > limits.retained_bytes {
            return Err(failure("sourceTreeByteLimit"));
        }
        checkpoint(source, &mut check)?;
        let file = open_child(source, &parent, name, false, &mut check)?;
        let observed = metadata(source, &file, &mut check)?;
        if new_capacity > entries.capacity() {
            entries
                .try_reserve_exact(new_capacity - entries.len())
                .map_err(|_| failure("sourceTreeByteLimit"))?;
        }
        let name = text.to_owned();
        names_capacity = names_capacity
            .checked_add(name.capacity())
            .ok_or_else(|| failure("sourceTreeByteLimit"))?;
        if entries
            .capacity()
            .saturating_mul(std::mem::size_of::<LocalSourceDirectoryEntry>())
            .saturating_add(names_capacity)
            > limits.retained_bytes
        {
            return Err(failure("sourceTreeByteLimit"));
        }
        entries.push(LocalSourceDirectoryEntry {
            name,
            kind: if observed.is_dir() {
                LocalSourceEntryKind::Directory
            } else {
                LocalSourceEntryKind::File
            },
            witness: LocalSourceWitness::capture(&observed),
        });
    }
    let after = LocalSourceWitness::capture(&metadata(source, &parent, &mut check)?);
    if before != after {
        return Err(failure("sourceChanged"));
    }
    entries.sort_unstable_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    checkpoint(source, &mut check)?;
    let retained_bytes =
        entries.capacity() * std::mem::size_of::<LocalSourceDirectoryEntry>() + names_capacity;
    Ok(LocalSourceDirectoryListing {
        witness: before,
        entries,
        raw_entries,
        retained_bytes,
    })
}
