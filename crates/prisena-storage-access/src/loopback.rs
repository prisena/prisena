//! Read-only loopback backend for tests and explicit development builds.

use std::fs::{File, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{Dir, FileType, Mode, OFlags, openat};
use rustix::io::Errno;

use crate::{
    Backend, BackendFuture, DirectoryBatch, EntryKind, EntryObservation, EntryStat, IoContext,
    LimitAxis, ListContinuation, ListRequest, MAX_DIRECTORY_ENTRIES, ReadRangeRequest,
    RemoteLocator, RevisionWitness, StatKind, StatRequest, StorageFailure, UnsupportedSource,
};

const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

pub struct LoopbackBackend {
    directory: Arc<File>,
    #[cfg(test)]
    before_io: Option<Box<dyn Fn() -> BackendFuture<'static, ()> + Send + Sync>>,
}

impl LoopbackBackend {
    /// The caller supplies the already authorized directory descriptor.
    pub fn new(directory: File) -> Self {
        Self {
            directory: Arc::new(directory),
            #[cfg(test)]
            before_io: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_fault(
        mut self,
        before_io: impl Fn() -> BackendFuture<'static, ()> + Send + Sync + 'static,
    ) -> Self {
        self.before_io = Some(Box::new(before_io));
        self
    }

    fn perform<T: Send + 'static>(
        &self,
        io: IoContext,
        request: impl FnOnce(&File, IoContext) -> Result<T, StorageFailure> + Send + 'static,
    ) -> BackendFuture<'_, T> {
        let root = self.directory.clone();
        Box::pin(async move {
            #[cfg(test)]
            if let Some(before_io) = self.before_io.as_ref() {
                before_io().await?;
            }
            io.run_blocking(move |io| {
                io.request()?;
                io.attempt()?;
                request(&root, io)
            })
            .await
        })
    }
}

impl Backend for LoopbackBackend {
    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        self.perform(io, move |root, io| list(root, &request, &io))
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        self.perform(io, move |root, io| {
            let file = open(root, &request.locator, false, &io)?;
            let metadata = file.metadata().map_err(map_io)?;
            let kind = if metadata.is_file() {
                EntryKind::File
            } else if metadata.is_dir() {
                EntryKind::Directory
            } else {
                EntryKind::Other
            };
            let witness = match request.kind {
                StatKind::Entry => None,
                StatKind::FileWitness if kind == EntryKind::File => Some(witness(&metadata)),
                StatKind::FileWitness => return Err(StorageFailure::PermissionDenied),
            };
            Ok(EntryStat {
                kind,
                witness,
                hdfs: None,
                attributes: None,
            })
        })
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        self.perform(io, move |root, io| {
            let mut allowance = io.source_io(u64::from(request.length))?;
            let file = open(root, &request.file.locator, false, &io)?;
            check_witness(&file, &request.file.witness)?;
            let mut bytes = vec![0_u8; request.length as usize].into_boxed_slice();
            let mut filled = 0;
            while filled < bytes.len() {
                io.checkpoint()?;
                match file.read_at(&mut bytes[filled..], request.offset + filled as u64) {
                    Ok(0) => return Err(StorageFailure::SourceChanged),
                    Ok(read) => {
                        allowance.consumed(read as u64)?;
                        filled += read;
                    }
                    Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                    Err(error) => return Err(map_io(error)),
                }
            }
            check_witness(&file, &request.file.witness)?;
            Ok(bytes)
        })
    }
}

fn open(
    root: &File,
    locator: &RemoteLocator,
    directory: bool,
    io: &IoContext,
) -> Result<File, StorageFailure> {
    let path = locator.as_path().ok_or(StorageFailure::PermissionDenied)?;
    let mut current = open_child(root, Path::new("."), true)?;
    let mut parts = path.iter().peekable();
    while let Some(part) = parts.next() {
        io.checkpoint()?;
        current = open_child(
            &current,
            Path::new(part),
            directory || parts.peek().is_some(),
        )?;
    }
    Ok(current)
}

fn open_child(parent: &File, path: &Path, directory: bool) -> Result<File, StorageFailure> {
    let mut flags = READ_FLAGS;
    if directory {
        flags |= OFlags::DIRECTORY;
    }
    openat(parent, path, flags, Mode::empty())
        .map(File::from)
        .map_err(|error| match error {
            Errno::LOOP => StorageFailure::UnsupportedSource(UnsupportedSource::Symlink),
            Errno::NOTDIR => StorageFailure::PermissionDenied,
            otherwise => map_io(otherwise.into()),
        })
}

fn list(
    root: &File,
    request: &ListRequest,
    io: &IoContext,
) -> Result<DirectoryBatch, StorageFailure> {
    let start = request
        .continuation
        .as_ref()
        .map(|cursor| {
            cursor
                .cursor()
                .try_into()
                .map(u32::from_be_bytes)
                .map_err(|_| StorageFailure::Protocol)
        })
        .transpose()?
        .unwrap_or(0);
    if start >= MAX_DIRECTORY_ENTRIES {
        return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
    }

    let directory = open(root, &request.directory, true, io)?;
    let mut entries = Vec::new();
    let mut position = 0_u32;
    let capacity = request.max_entries.min(MAX_DIRECTORY_ENTRIES - start) as usize;
    let mut continuation = None;
    for entry in Dir::read_from(&directory).map_err(|error| map_io(error.into()))? {
        io.checkpoint()?;
        let entry = entry.map_err(|error| map_io(error.into()))?;
        let name = entry.file_name().to_bytes();
        if matches!(name, b"." | b"..") {
            continue;
        }
        if position < start {
            position += 1;
            continue;
        }
        if entries.len() == capacity {
            continuation = Some(ListContinuation::for_request(
                request,
                Box::new(position.to_be_bytes()),
            )?);
            break;
        }
        let kind = match entry.file_type() {
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Directory,
            FileType::Symlink => EntryKind::Symlink,
            _ => EntryKind::Other,
        };
        entries.push(EntryObservation {
            name: std::ffi::OsStr::from_bytes(name).to_owned(),
            kind,
            hdfs: None,
            attributes: None,
            #[cfg(feature = "s3")]
            s3: None,
        });
        position += 1;
    }
    Ok(DirectoryBatch {
        inspected_entries: entries.len() as u32,
        #[cfg(feature = "ftps")]
        ftps: None,
        unrepresentable_entries: 0,
        entries,
        continuation,
        partial_limit: None,
    })
}

fn witness(metadata: &Metadata) -> RevisionWitness {
    RevisionWitness::Loopback {
        device: metadata.dev(),
        inode: metadata.ino(),
        len: metadata.len(),
        mtime_seconds: metadata.mtime(),
        mtime_nanoseconds: metadata.mtime_nsec(),
        ctime_seconds: metadata.ctime(),
        ctime_nanoseconds: metadata.ctime_nsec(),
    }
}

fn check_witness(file: &File, expected: &RevisionWitness) -> Result<(), StorageFailure> {
    let metadata = file.metadata().map_err(map_io)?;
    if !metadata.is_file() || witness(&metadata) != *expected {
        return Err(StorageFailure::SourceChanged);
    }
    Ok(())
}

fn map_io(error: io::Error) -> StorageFailure {
    match error.kind() {
        ErrorKind::NotFound => StorageFailure::NotFound,
        ErrorKind::PermissionDenied => StorageFailure::PermissionDenied,
        _ => StorageFailure::EndpointUnavailable,
    }
}
