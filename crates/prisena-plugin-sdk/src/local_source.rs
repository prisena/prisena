//! A local source as a plugin reads it (ADR-0165).
//!
//! The Host opens a local source itself and delivers the descriptor; an Open
//! receives it as a [`LocalSourceFile`]. A [`LocalSource`] is that descriptor
//! beside the [`FileWitness`] its `fstat` stated when the Open observed it.
//! Every read is at an explicit position, so the Jobs of one Session share
//! the descriptor without moving each other's offset, and every read is
//! checked against the witness: a Session reads exactly the object it
//! opened. Replacing the file at its path leaves the Session on that object;
//! changing the object in place fails the next read with `sourceChanged`,
//! and Open Latest Revision opens the path again.
//!
//! - [`LocalSource::capture`]: an Open's read of the whole file, in bounded
//!   chunks with the Job's cancellation and deadline checked between them;
//! - [`LocalSource::read_range`]: one range, between two revision checks;
//! - [`LocalSource::reader`]: a sequential reader with its own offset, for a
//!   decoder that wants `Read + Seek`;
//! - [`LocalSource::register_scan`]: the file as the single object of a
//!   read-only object store in one Query's runtime, for a DataFusion scan.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use bytes::Bytes;
use datafusion::catalog::Session;
use datafusion::common::Result as DataFusionResult;
use datafusion::datasource::listing::PartitionedFile;
use datafusion::datasource::object_store::ObjectStoreUrl;
use futures_util::stream::{self, BoxStream, StreamExt as _};
use object_store::path::Path as ObjectPath;
use object_store::{
    Attributes, CopyOptions, GetOptions, GetResult, GetResultPayload, ListResult, MultipartUpload,
    ObjectMeta, ObjectStore, PutMultipartOptions, PutOptions, PutPayload, PutResult,
};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext, LocalSourceFile};
use prisena_model::{FileStamp, FileWitness, file_witness, source_revision};

/// Bytes an Open's capture reads between two cancellation and deadline checks.
const CAPTURE_CHUNK_BYTES: usize = 256 * 1024;
/// Bytes a scan store hands its reader at a time.
const SCAN_CHUNK_BYTES: u64 = 1024 * 1024;
/// The one object a scan store serves.
const SCAN_LOCATION: &str = "source";
const SCAN_STORE: &str = "LocalSourceScanStore";

/// Names each source's scan store apart within one Query's runtime.
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);

/// One local file a Session reads: the descriptor the Host opened and the
/// witness of the object it opened. Cloning shares the descriptor.
#[derive(Clone)]
pub struct LocalSource {
    file: Arc<File>,
    path: PathBuf,
    witness: FileWitness,
    id: u64,
}

impl LocalSource {
    /// Observe a delivered file: what its `fstat` states now is the witness
    /// every later read is checked against.
    pub fn observe(file: &LocalSourceFile) -> Result<Self, AdapterFailure> {
        Self::observe_descriptor(Arc::clone(file.descriptor()), file.path().to_owned())
    }

    fn observe_descriptor(file: Arc<File>, path: PathBuf) -> Result<Self, AdapterFailure> {
        let metadata = file
            .metadata()
            .map_err(|error| descriptor_io_failure(&error))?;
        if !metadata.is_file() {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        let witness = file_witness(&metadata).map_err(|_| {
            AdapterFailure::new("sourceUnavailable", "mtime")
                .with_static_developer_detail("The held source's modification time is unavailable")
        })?;
        Ok(Self {
            file,
            path,
            witness,
            id: NEXT_SOURCE.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// The canonical path the Host opened, for display only: nothing here
    /// opens, stats or resolves it.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Conservative storage charged for one retained source hold: the inline
    /// value, path capacity and a full descriptor Arc allocation. Sharing the
    /// descriptor may overcount that allocation; kernel resources and process
    /// RSS are outside Session retained-byte accounting. An enclosing struct
    /// that counts its own inline size subtracts `size_of::<LocalSource>()`.
    pub fn retained_bytes(&self) -> u64 {
        (std::mem::size_of::<Self>()
            + self.path.capacity()
            + std::mem::size_of::<File>()
            + 2 * std::mem::size_of::<usize>()) as u64
    }

    pub(crate) fn descriptor(&self) -> &File {
        &self.file
    }

    pub fn witness(&self) -> FileWitness {
        self.witness
    }

    /// The observed size and modification time.
    pub fn stamp(&self) -> FileStamp {
        self.witness.stamp
    }

    pub fn modified(&self) -> SystemTime {
        const NANOS_PER_SECOND: u128 = 1_000_000_000;
        let nanos = self.witness.stamp.modified_nanos;
        let seconds = u64::try_from(nanos / NANOS_PER_SECOND).unwrap_or(u64::MAX);
        let subsec = u32::try_from(nanos % NANOS_PER_SECOND).unwrap_or_default();
        UNIX_EPOCH + Duration::new(seconds, subsec)
    }

    /// The observed modification time as an Inspection Document timestamp.
    pub fn modified_timestamp(&self) -> String {
        chrono::DateTime::<chrono::Utc>::from(self.modified())
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    /// The Session Revision of this object at its path.
    pub fn source_revision(&self) -> String {
        source_revision(&self.path, self.witness.stamp)
    }

    /// Fail with `sourceChanged` unless the descriptor's `fstat` still
    /// states the observed witness.
    pub fn ensure_unchanged(&self) -> Result<(), AdapterFailure> {
        let metadata = self
            .file
            .metadata()
            .map_err(|error| descriptor_io_failure(&error))?;
        match file_witness(&metadata) {
            Ok(witness) if witness == self.witness => Ok(()),
            _ => Err(AdapterFailure::new("sourceChanged", "revision")),
        }
    }

    /// An Open's read of the whole observed file under the Job's read
    /// gates. Between bounded chunks it checks cancellation and fails with
    /// `openDeadlineExceeded` at `deadline`; the bytes are returned only if
    /// the object did not change while they were read.
    pub fn capture(
        &self,
        context: &JobExecutionContext,
        deadline: crate::operation_scope::OpenDeadline,
    ) -> Result<Vec<u8>, AdapterFailure> {
        context.authorize_read_attempt()?;
        let bytes = self.read_whole(&mut || deadline.check(context))?;
        context.admit_read_completion()?;
        Ok(bytes)
    }

    fn read_whole(
        &self,
        checkpoint: &mut dyn FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<Vec<u8>, AdapterFailure> {
        let length = usize::try_from(self.witness.stamp.bytes)
            .map_err(|_| AdapterFailure::new("openSourceByteLimit", "source"))?;
        let mut bytes = vec![0; length];
        for (index, chunk) in bytes.chunks_mut(CAPTURE_CHUNK_BYTES).enumerate() {
            checkpoint()?;
            let offset = (index * CAPTURE_CHUNK_BYTES) as u64;
            self.file
                .read_exact_at(chunk, offset)
                .map_err(|error| self.read_failure(&error))?;
        }
        self.ensure_unchanged()?;
        Ok(bytes)
    }

    /// Exactly `range` of the observed file, read at its position between
    /// two revision checks.
    pub fn read_range(&self, range: Range<u64>) -> Result<Bytes, AdapterFailure> {
        let length = range
            .end
            .checked_sub(range.start)
            .filter(|_| range.end <= self.witness.stamp.bytes)
            .and_then(|length| usize::try_from(length).ok())
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        self.ensure_unchanged()?;
        let mut bytes = vec![0; length];
        self.file
            .read_exact_at(&mut bytes, range.start)
            .map_err(|error| self.read_failure(&error))?;
        self.ensure_unchanged()?;
        Ok(Bytes::from(bytes))
    }

    /// A sequential reader of the observed bytes with its own offset; it
    /// reads the shared descriptor only at explicit positions and ends at
    /// the observed size. Callers check the revision around what they read.
    pub fn reader(&self) -> LocalSourceReader {
        LocalSourceReader {
            file: Arc::clone(&self.file),
            length: self.witness.stamp.bytes,
            offset: 0,
        }
    }

    /// Register this file as the single object of a read-only object store
    /// in the runtime of the Query that `state` plans, and return the
    /// store's URL and the object to scan. That runtime belongs to one
    /// Query, so the store and the descriptor it holds go when it does.
    /// Every chunk the store serves is a [`Self::read_range`].
    pub fn register_scan(
        &self,
        state: &dyn Session,
    ) -> DataFusionResult<(ObjectStoreUrl, PartitionedFile)> {
        let url = ObjectStoreUrl::parse(format!("prisena-local-source://source-{}", self.id))?;
        state.runtime_env().register_object_store(
            url.as_ref(),
            Arc::new(ScanStore {
                source: self.clone(),
            }),
        );
        Ok((
            url,
            PartitionedFile::new(SCAN_LOCATION, self.witness.stamp.bytes),
        ))
    }

    /// A failed read is `sourceChanged` when the object changed under it.
    #[track_caller]
    fn read_failure(&self, error: &io::Error) -> AdapterFailure {
        match self.ensure_unchanged() {
            Err(failure) => failure,
            Ok(()) => descriptor_io_failure(error),
        }
    }
}

#[track_caller]
fn descriptor_io_failure(error: &io::Error) -> AdapterFailure {
    AdapterFailure::new("sourceReadFailed", "source")
        .with_static_developer_detail(local_source_io_detail(error))
}

pub(crate) fn local_source_io_detail(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => "The held local source ended before the read finished",
        io::ErrorKind::PermissionDenied => {
            "The operating system denied access to the held local source"
        }
        _ => "An I/O operation on the held local source failed",
    }
}

impl fmt::Debug for LocalSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LocalSource([REDACTED])")
    }
}

#[cfg(any(test, feature = "test-support"))]
impl LocalSource {
    /// A source over `file` as though a grant had delivered it at `path`,
    /// for a plugin's own tests.
    pub fn for_tests(file: File, path: impl Into<PathBuf>) -> Self {
        Self::observe_descriptor(Arc::new(file), path.into())
            .expect("a test source is an open regular file")
    }
}

/// One sequential reader of a [`LocalSource`]: its own offset over the
/// shared descriptor, ending at the observed size.
pub struct LocalSourceReader {
    file: Arc<File>,
    length: u64,
    offset: u64,
}

impl Read for LocalSourceReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining =
            usize::try_from(self.length.saturating_sub(self.offset)).unwrap_or(usize::MAX);
        let window = buffer.len().min(remaining);
        if window == 0 {
            return Ok(0);
        }
        let read = self.file.read_at(&mut buffer[..window], self.offset)?;
        self.offset += read as u64;
        Ok(read)
    }
}

impl Seek for LocalSourceReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let next = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.offset.checked_add_signed(delta),
            SeekFrom::End(delta) => self.length.checked_add_signed(delta),
        };
        self.offset = next.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before the start of the source",
            )
        })?;
        Ok(self.offset)
    }
}

/// The read-only store [`LocalSource::register_scan`] registers.
#[derive(Debug)]
struct ScanStore {
    source: LocalSource,
}

impl fmt::Display for ScanStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(SCAN_STORE)
    }
}

impl ScanStore {
    fn meta(&self) -> ObjectMeta {
        ObjectMeta {
            location: ObjectPath::from(SCAN_LOCATION),
            last_modified: self.source.modified().into(),
            size: self.source.witness.stamp.bytes,
            e_tag: None,
            version: None,
        }
    }

    fn located(&self, location: &ObjectPath) -> object_store::Result<ObjectMeta> {
        if location.as_ref() == SCAN_LOCATION {
            Ok(self.meta())
        } else {
            Err(object_store::Error::NotFound {
                path: location.to_string(),
                source: "a local source's scan store serves one object".into(),
            })
        }
    }
}

fn read_only(operation: &str) -> object_store::Error {
    object_store::Error::NotImplemented {
        operation: operation.to_owned(),
        implementer: SCAN_STORE.to_owned(),
    }
}

fn scan_failure(failure: AdapterFailure) -> object_store::Error {
    object_store::Error::Generic {
        store: SCAN_STORE,
        source: format!("{}:{}", failure.code, failure.subject).into(),
    }
}

/// `range` of the source in bounded chunks, each a checked
/// [`LocalSource::read_range`]; the stream ends at its first failure.
fn chunks(
    source: LocalSource,
    range: Range<u64>,
) -> BoxStream<'static, object_store::Result<Bytes>> {
    let end = range.end;
    stream::unfold(Some(range.start), move |start| {
        let source = source.clone();
        async move {
            let start = start.filter(|start| *start < end)?;
            let next = start.saturating_add(SCAN_CHUNK_BYTES).min(end);
            let chunk = source.read_range(start..next).map_err(scan_failure);
            let state = chunk.is_ok().then_some(next);
            Some((chunk, state))
        }
    })
    .boxed()
}

#[async_trait]
impl ObjectStore for ScanStore {
    async fn put_opts(
        &self,
        _location: &ObjectPath,
        _payload: PutPayload,
        _opts: PutOptions,
    ) -> object_store::Result<PutResult> {
        Err(read_only("put"))
    }

    async fn put_multipart_opts(
        &self,
        _location: &ObjectPath,
        _opts: PutMultipartOptions,
    ) -> object_store::Result<Box<dyn MultipartUpload>> {
        Err(read_only("put_multipart"))
    }

    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: GetOptions,
    ) -> object_store::Result<GetResult> {
        let meta = self.located(location)?;
        options.check_preconditions(&meta)?;
        let range = match &options.range {
            Some(range) => {
                range
                    .as_range(meta.size)
                    .map_err(|error| object_store::Error::Generic {
                        store: SCAN_STORE,
                        source: Box::new(error),
                    })?
            }
            None => 0..meta.size,
        };
        self.source.ensure_unchanged().map_err(scan_failure)?;
        let payload = if options.head {
            stream::empty().boxed()
        } else {
            chunks(self.source.clone(), range.clone())
        };
        Ok(GetResult {
            payload: GetResultPayload::Stream(payload),
            meta,
            range,
            attributes: Attributes::default(),
            // A local descriptor carries no transport response to extend.
            extensions: Default::default(),
        })
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> BoxStream<'static, object_store::Result<ObjectPath>> {
        locations.map(|_| Err(read_only("delete"))).boxed()
    }

    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> BoxStream<'static, object_store::Result<ObjectMeta>> {
        let meta = self.meta();
        let listed = prefix.is_none_or(|prefix| meta.location.prefix_matches(prefix));
        stream::iter(listed.then_some(Ok(meta))).boxed()
    }

    async fn list_with_delimiter(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> object_store::Result<ListResult> {
        let objects = if prefix.is_none_or(|prefix| prefix.as_ref().is_empty()) {
            vec![self.meta()]
        } else {
            Vec::new()
        };
        Ok(ListResult {
            common_prefixes: Vec::new(),
            objects,
            extensions: Default::default(),
        })
    }

    async fn copy_opts(
        &self,
        _from: &ObjectPath,
        _to: &ObjectPath,
        _options: CopyOptions,
    ) -> object_store::Result<()> {
        Err(read_only("copy"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write as _;

    use super::*;

    pub(crate) fn scratch(name: &str, contents: &[u8]) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "prisena-local-source-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("source.csv");
        std::fs::write(&path, contents).unwrap();
        path
    }

    pub(crate) fn observed(path: &Path) -> LocalSource {
        LocalSource::observe_descriptor(Arc::new(File::open(path).unwrap()), path.to_owned())
            .unwrap()
    }

    fn whole(source: &LocalSource) -> Result<Vec<u8>, AdapterFailure> {
        source.read_whole(&mut || Ok(()))
    }

    fn code(failure: AdapterFailure) -> String {
        format!("{}:{}", failure.code, failure.subject)
    }

    #[test]
    fn a_source_reads_the_object_it_observed_whatever_its_path_now_names() {
        let path = scratch("replaced", b"id,name\n1,Ada\n");
        let source = observed(&path);
        assert_eq!(source.stamp().bytes, 14);
        assert_eq!(
            source.source_revision(),
            source_revision(&path, source.stamp())
        );
        // A new file renamed over the path is another object: the source
        // still reads the one it observed, and its revision holds.
        let replacement = path.with_file_name("replacement.csv");
        std::fs::write(&replacement, b"id,name\n2,Grace and more\n").unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        assert_eq!(whole(&source).unwrap(), b"id,name\n1,Ada\n");
        assert_eq!(&source.read_range(8..13).unwrap()[..], b"1,Ada");
        source.ensure_unchanged().unwrap();
    }

    #[test]
    fn an_object_changed_in_place_fails_every_later_read() {
        let path = scratch("in-place", b"id\n1\n");
        let source = observed(&path);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b"2\n").unwrap();
        file.sync_all().unwrap();
        for failure in [
            source.ensure_unchanged().unwrap_err(),
            whole(&source).unwrap_err(),
            source.read_range(0..2).unwrap_err(),
        ] {
            assert_eq!(code(failure), "sourceChanged:revision");
        }
    }

    #[test]
    fn a_short_read_during_capture_keeps_the_revision_failure() {
        let path = scratch("truncate-during-read", b"id\n1\n");
        let source = observed(&path);
        let writer = File::options().write(true).open(&path).unwrap();
        let failure = source
            .read_whole(&mut || {
                writer.set_len(0).unwrap();
                Ok(())
            })
            .unwrap_err();
        assert_eq!(code(failure), "sourceChanged:revision");
    }

    #[test]
    fn a_capture_stops_at_its_checkpoint_and_a_range_stays_inside_the_object() {
        let path = scratch("bounds", &vec![b'x'; CAPTURE_CHUNK_BYTES * 2 + 1]);
        let source = observed(&path);
        let mut checks = 0;
        let stopped = source
            .read_whole(&mut || {
                checks += 1;
                if checks == 2 {
                    Err(AdapterFailure::new("openDeadlineExceeded", "open"))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert_eq!(code(stopped), "openDeadlineExceeded:open");
        assert_eq!(whole(&source).unwrap().len(), CAPTURE_CHUNK_BYTES * 2 + 1);
        let end = source.stamp().bytes;
        // Past the observed end, and backwards.
        for range in [end..end + 1, Range { start: 4, end: 2 }] {
            assert_eq!(
                code(source.read_range(range).unwrap_err()),
                "invalidReadRange:source"
            );
        }
    }

    #[test]
    fn readers_keep_their_own_offsets_and_end_at_the_observed_size() {
        let path = scratch("readers", b"0123456789");
        let source = observed(&path);
        let (mut first, mut second) = (source.reader(), source.reader());
        let mut buffer = [0; 4];
        first.read_exact(&mut buffer).unwrap();
        assert_eq!(&buffer, b"0123");
        second.seek(SeekFrom::End(-3)).unwrap();
        let mut tail = Vec::new();
        second.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, b"789");
        first.read_exact(&mut buffer).unwrap();
        assert_eq!(&buffer, b"4567");
        // Growth after the observation is not part of the observed object.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"abc")
            .unwrap();
        let mut rest = Vec::new();
        first.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"89");
        assert!(second.seek(SeekFrom::Current(-11)).is_err());
    }

    #[tokio::test]
    async fn the_scan_store_serves_one_object_in_checked_chunks_and_writes_nothing() {
        let contents = (0..(SCAN_CHUNK_BYTES * 2 + 5))
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        let path = scratch("store", &contents);
        let store = ScanStore {
            source: observed(&path),
        };
        let location = ObjectPath::from(SCAN_LOCATION);
        let read = |options: GetOptions| {
            let store = &store;
            let location = &location;
            async move {
                let result = store.get_opts(location, options).await?;
                let GetResultPayload::Stream(chunks) = result.payload else {
                    unreachable!("the scan store streams");
                };
                let chunks = chunks.collect::<Vec<_>>().await;
                chunks
                    .into_iter()
                    .collect::<object_store::Result<Vec<_>>>()
                    .map(|chunks| (result.range, chunks))
            }
        };
        let (range, chunks) = read(GetOptions::default()).await.unwrap();
        assert_eq!(range, 0..contents.len() as u64);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks.concat(), contents);
        let (range, chunks) = read(GetOptions {
            range: Some((10..20).into()),
            ..GetOptions::default()
        })
        .await
        .unwrap();
        assert_eq!(range, 10..20);
        assert_eq!(chunks.concat(), contents[10..20]);
        assert!(matches!(
            store
                .get_opts(&ObjectPath::from("elsewhere"), GetOptions::default())
                .await,
            Err(object_store::Error::NotFound { .. })
        ));
        assert!(matches!(
            store
                .put_opts(&location, PutPayload::default(), PutOptions::default())
                .await,
            Err(object_store::Error::NotImplemented { .. })
        ));
        let listed = store.list(None).collect::<Vec<_>>().await;
        assert_eq!(listed.len(), 1);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"!")
            .unwrap();
        let changed = read(GetOptions::default()).await.unwrap_err();
        assert!(changed.to_string().contains("sourceChanged:revision"));
    }
}
