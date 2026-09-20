//! Contained local and S3-compatible source binding for the Iceberg adapter.
//!
//! One binding has no list, catalog, default credential, or mutation surface.
//! Iceberg supplies complete positive/negative closure capture; this module
//! supplies conditional observations and bounded byte ranges for that closure.

use std::fmt;
use std::io::{self, Read};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use object_store::path::Path as ObjectPath;
use object_store::{GetOptions, GetRange, ObjectMeta, ObjectStore, ObjectStoreExt};
use prisena_format_plugin_contract::grpc_wire::RemoteSelectionKind;
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterSourceAccessError, AdapterSourceAuthority,
    JobExecutionContext,
};
use prisena_iceberg::{
    IcebergRemoteObject, IcebergRemoteObservation, IcebergRemoteRead, IcebergRemoteStore,
    IcebergRemoteStoreError,
};
use prisena_model::{RemoteOperationBudget, RemoteReadBudgetPolicy};
use sha2::{Digest, Sha256};
use url::Url;

use crate::remote_store::{build_store, is_strong_etag};

const MAX_REMOTE_PATH_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReadPurpose {
    Open,
    LiveRead,
    Query,
    PhysicalDetail,
}

impl ReadPurpose {
    fn limits(self, policy: &RemoteReadBudgetPolicy) -> &RemoteOperationBudget {
        match self {
            Self::Open => &policy.operations.iceberg_open,
            Self::LiveRead => &policy.operations.live_read,
            Self::Query => &policy.operations.query,
            Self::PhysicalDetail => &policy.operations.physical_detail,
        }
    }
}

struct JobReadBudget {
    context: JobExecutionContext,
    started: Instant,
    deadline: Duration,
    attempt_timeout: Duration,
    maximum_range_bytes: u64,
    maximum_requests: u64,
    maximum_source_bytes: u64,
    requests: AtomicU64,
    source_bytes: AtomicU64,
}

impl JobReadBudget {
    fn new(
        context: JobExecutionContext,
        purpose: ReadPurpose,
        policy: &RemoteReadBudgetPolicy,
        deadline_cap: Option<Duration>,
    ) -> Result<Arc<Self>, AdapterFailure> {
        policy
            .validate()
            .map_err(|_| AdapterFailure::new("invalidReadPolicy", "source"))?;
        let limits = purpose.limits(policy);
        let configured = Duration::from_millis(limits.deadline_millis);
        let deadline = deadline_cap.map_or(configured, |cap| cap.min(configured));
        if deadline.is_zero() || policy.maximum_range_bytes == 0 {
            return Err(AdapterFailure::new("invalidReadPolicy", "deadline"));
        }
        Ok(Arc::new(Self {
            context,
            started: Instant::now(),
            deadline,
            attempt_timeout: Duration::from_millis(policy.range_attempt_timeout_millis),
            maximum_range_bytes: policy.maximum_range_bytes,
            maximum_requests: limits.logical_requests.min(limits.http_attempts),
            maximum_source_bytes: limits.source_bytes.min(limits.wire_body_bytes),
            requests: AtomicU64::new(0),
            source_bytes: AtomicU64::new(0),
        }))
    }

    fn admit(&self, bytes: u64) -> Result<Duration, AdapterFailure> {
        self.context.authorize_read_attempt()?;
        if bytes > self.maximum_range_bytes {
            return Err(AdapterFailure::new("readRangeLimit", "source"));
        }
        self.requests
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(1)
                    .filter(|next| *next <= self.maximum_requests)
            })
            .map_err(|_| AdapterFailure::new("readRequestLimit", "source"))?;
        self.source_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(bytes)
                    .filter(|next| *next <= self.maximum_source_bytes)
            })
            .map_err(|_| AdapterFailure::new("readByteLimit", "source"))?;
        let remaining = self
            .deadline
            .checked_sub(self.started.elapsed())
            .ok_or_else(|| AdapterFailure::new("readDeadlineExceeded", "source"))?;
        Ok(remaining.min(self.attempt_timeout))
    }

    fn complete(&self) -> Result<(), AdapterFailure> {
        if self.started.elapsed() >= self.deadline {
            return Err(AdapterFailure::new("readDeadlineExceeded", "source"));
        }
        self.context.admit_read_completion()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RemoteRevision {
    etag: String,
    version: Option<String>,
    size: u64,
    modified_at: chrono::DateTime<chrono::Utc>,
}

impl RemoteRevision {
    fn observe(meta: &ObjectMeta) -> Result<Self, AdapterFailure> {
        let etag = meta
            .e_tag
            .as_deref()
            .filter(|value| is_strong_etag(value))
            .ok_or_else(|| AdapterFailure::new("revisionGuardUnavailable", "source"))?
            .to_owned();
        if meta.last_modified.timestamp() == 0 && meta.last_modified.timestamp_subsec_nanos() == 0 {
            return Err(AdapterFailure::new("revisionGuardUnavailable", "source"));
        }
        Ok(Self {
            etag,
            version: meta
                .version
                .as_deref()
                .filter(|value| !value.is_empty() && *value != "null")
                .map(str::to_owned),
            size: meta.size,
            modified_at: meta.last_modified,
        })
    }

    fn identity(&self) -> String {
        let mut digest = Sha256::new();
        for value in [
            self.etag.as_bytes(),
            self.version.as_deref().unwrap_or("").as_bytes(),
            self.size.to_string().as_bytes(),
            self.modified_at
                .timestamp_nanos_opt()
                .unwrap_or_default()
                .to_string()
                .as_bytes(),
        ] {
            digest.update((value.len() as u64).to_le_bytes());
            digest.update(value);
        }
        format!("s3v1-{:x}", digest.finalize())
    }

    fn options(&self, range: Option<Range<u64>>, head: bool) -> GetOptions {
        GetOptions {
            if_match: Some(self.etag.clone()),
            version: self.version.clone(),
            range: range.map(GetRange::Bounded),
            head,
            ..GetOptions::default()
        }
    }
}

struct RemoteBinding {
    authority: AdapterSourceAuthority,
    store: Arc<dyn ObjectStore>,
    bucket: String,
    mount_prefix: String,
    table_root: String,
    authorized_uri: String,
    budget: Arc<JobReadBudget>,
    last_failure: Mutex<Option<AdapterFailure>>,
}

impl fmt::Debug for RemoteBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RemoteIcebergBinding([REVISION-BOUND])")
    }
}

#[derive(Clone)]
pub(crate) struct IcebergSource {
    binding: Arc<RemoteBinding>,
}

impl IcebergSource {
    pub(crate) fn bind(
        authority: AdapterSourceAuthority,
        credential: AdapterCredential,
        purpose: ReadPurpose,
        policy: &RemoteReadBudgetPolicy,
        context: JobExecutionContext,
        deadline_cap: Option<Duration>,
    ) -> Result<Self, AdapterFailure> {
        let wire = authority
            .remote_binding()
            .ok_or_else(|| AdapterFailure::new("sourceKindMismatch", "source"))?
            .clone();
        if RemoteSelectionKind::try_from(wire.selection_kind).ok()
            != Some(RemoteSelectionKind::Table)
        {
            return Err(AdapterFailure::new("sourceKindMismatch", "source"));
        }
        let table_root = wire.selected_key.clone().unwrap_or_default();
        if !table_root.is_empty() {
            validate_relative_path(&table_root)?;
        }
        let mount_prefix = wire.authorized_prefix.clone().unwrap_or_default();
        if !mount_prefix.is_empty() {
            validate_relative_path(&mount_prefix)?;
        }
        let bucket = wire
            .bucket
            .clone()
            .ok_or_else(|| AdapterFailure::new("invalidSource", "bucket"))?;
        let full_root = join_key(&mount_prefix, &table_root);
        let authorized_uri = if full_root.is_empty() {
            format!("s3://{bucket}")
        } else {
            format!("s3://{bucket}/{full_root}")
        };
        let store = build_store(&wire, credential, policy)?;
        Ok(Self {
            binding: Arc::new(RemoteBinding {
                authority,
                store,
                bucket,
                mount_prefix,
                table_root,
                authorized_uri,
                budget: JobReadBudget::new(context, purpose, policy, deadline_cap)?,
                last_failure: Mutex::new(None),
            }),
        })
    }

    pub(crate) fn authorized_prefix(&self) -> &str {
        &self.binding.authorized_uri
    }

    pub(crate) fn metadata_location(
        &self,
        metadata_relative_path: &str,
    ) -> Result<String, AdapterFailure> {
        validate_relative_path(metadata_relative_path)?;
        Ok(format!(
            "{}/{}",
            self.binding.authorized_uri.trim_end_matches('/'),
            metadata_relative_path
        ))
    }

    pub(crate) async fn object(
        &self,
        location: &str,
    ) -> Result<IcebergRemoteObject, AdapterFailure> {
        match self.observe_inner(location).await? {
            IcebergRemoteObservation::Present { revision, size } => Ok(IcebergRemoteObject {
                location: location.to_owned(),
                revision,
                size,
            }),
            IcebergRemoteObservation::Missing { .. } => {
                Err(AdapterFailure::new("objectUnavailable", "source"))
            }
        }
    }

    pub(crate) async fn read_object(
        &self,
        object: &IcebergRemoteObject,
    ) -> Result<Bytes, AdapterFailure> {
        self.read_inner(object, 0..object.size)
            .await
            .map(|read| read.bytes)
    }

    pub(crate) fn reader(&self, object: IcebergRemoteObject) -> TableObjectReader {
        TableObjectReader {
            binding: Arc::clone(&self.binding),
            object,
        }
    }

    pub(crate) async fn modified_at(
        &self,
        object: &IcebergRemoteObject,
    ) -> Result<String, AdapterFailure> {
        let path = self.binding.object_path(&object.location)?;
        let timeout = self.binding.budget.admit(0)?;
        let meta = tokio::time::timeout(timeout, self.binding.store.head(&path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        let revision = RemoteRevision::observe(&meta)?;
        if revision.identity() != object.revision || revision.size != object.size {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        self.binding.budget.complete()?;
        Ok(revision.modified_at.to_rfc3339())
    }

    pub(crate) fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        self.binding.failure_or(code, subject)
    }

    async fn observe_inner(
        &self,
        location: &str,
    ) -> Result<IcebergRemoteObservation, AdapterFailure> {
        let path = self.binding.object_path(location)?;
        let timeout = self.binding.budget.admit(0)?;
        let result = tokio::time::timeout(timeout, self.binding.store.head(&path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?;
        let observation = match result {
            Ok(meta) => {
                let revision = RemoteRevision::observe(&meta)?;
                IcebergRemoteObservation::Present {
                    revision: revision.identity(),
                    size: revision.size,
                }
            }
            Err(object_store::Error::NotFound { .. }) => IcebergRemoteObservation::Missing {
                observation: self.binding.absence_identity(location),
            },
            Err(error) => return Err(object_store_failure(error)),
        };
        self.binding.budget.complete()?;
        Ok(observation)
    }

    async fn read_inner(
        &self,
        object: &IcebergRemoteObject,
        range: Range<u64>,
    ) -> Result<IcebergRemoteRead, AdapterFailure> {
        let bytes = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if range.end > object.size {
            return Err(AdapterFailure::new("invalidReadRange", "source"));
        }
        let path = self.binding.object_path(&object.location)?;
        let head_timeout = self.binding.budget.admit(0)?;
        let head = tokio::time::timeout(head_timeout, self.binding.store.head(&path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        let revision = RemoteRevision::observe(&head)?;
        if revision.identity() != object.revision || revision.size != object.size {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        self.binding.budget.complete()?;
        if bytes == 0 {
            return Ok(IcebergRemoteRead {
                bytes: Bytes::new(),
                revision: object.revision.clone(),
                size: object.size,
            });
        }
        let timeout = self.binding.budget.admit(bytes)?;
        let started = Instant::now();
        let response = tokio::time::timeout(
            timeout,
            self.binding
                .store
                .get_opts(&path, revision.options(Some(range.clone()), false)),
        )
        .await
        .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
        .map_err(object_store_failure)?;
        let response_revision = RemoteRevision::observe(&response.meta)?;
        if response_revision.identity() != object.revision || response.range != range {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        let remaining = timeout
            .checked_sub(started.elapsed())
            .filter(|value| !value.is_zero())
            .ok_or_else(|| AdapterFailure::new("readAttemptTimeout", "source"))?;
        let payload = tokio::time::timeout(remaining, response.bytes())
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        if payload.len() as u64 != bytes {
            return Err(AdapterFailure::new("shortRead", "source"));
        }
        self.binding.budget.complete()?;
        Ok(IcebergRemoteRead {
            bytes: payload,
            revision: object.revision.clone(),
            size: object.size,
        })
    }
}

#[async_trait]
impl IcebergRemoteStore for IcebergSource {
    async fn observe(
        &self,
        location: &str,
    ) -> Result<IcebergRemoteObservation, IcebergRemoteStoreError> {
        self.observe_inner(location).await.map_err(|failure| {
            self.binding.record_failure(failure.clone());
            IcebergRemoteStoreError::new(failure.code)
        })
    }

    async fn read_range(
        &self,
        object: &IcebergRemoteObject,
        range: Range<u64>,
    ) -> Result<IcebergRemoteRead, IcebergRemoteStoreError> {
        self.read_inner(object, range).await.map_err(|failure| {
            self.binding.record_failure(failure.clone());
            IcebergRemoteStoreError::new(failure.code)
        })
    }
}

impl RemoteBinding {
    fn object_path(&self, location: &str) -> Result<ObjectPath, AdapterFailure> {
        let url =
            Url::parse(location).map_err(|_| AdapterFailure::new("invalidSource", "object"))?;
        if url.scheme() != "s3"
            || url.host_str() != Some(self.bucket.as_str())
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || location.contains('%')
        {
            return Err(AdapterFailure::new("sourceOutsideScope", "object"));
        }
        let full_key = url.path().trim_start_matches('/');
        validate_relative_path(full_key)?;
        let mount_relative = strip_prefix(full_key, &self.mount_prefix)
            .ok_or_else(|| AdapterFailure::new("sourceOutsideScope", "object"))?;
        if !self.table_root.is_empty() && strip_prefix(mount_relative, &self.table_root).is_none() {
            return Err(AdapterFailure::new("sourceOutsideScope", "object"));
        }
        let scoped = self
            .authority
            .authorize_remote_key(mount_relative)
            .map_err(source_access_failure)?;
        ObjectPath::parse(scoped).map_err(|_| AdapterFailure::new("invalidSource", "object"))
    }

    fn absence_identity(&self, location: &str) -> String {
        let mut digest = Sha256::new();
        digest.update(b"iceberg-absence-v1\0");
        digest.update(self.authority.source_reference().as_bytes());
        digest.update([0]);
        digest.update(
            self.authority
                .connection_revision()
                .unwrap_or("local")
                .as_bytes(),
        );
        digest.update([0]);
        digest.update(location.as_bytes());
        format!("absence-{:x}", digest.finalize())
    }

    fn record_failure(&self, failure: AdapterFailure) -> AdapterFailure {
        if let Ok(mut retained) = self.last_failure.lock() {
            *retained = Some(failure.clone());
        }
        failure
    }

    fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        self.last_failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
            .unwrap_or_else(|| AdapterFailure::new(code, subject))
    }
}

#[derive(Clone)]
pub(crate) struct TableObjectReader {
    binding: Arc<RemoteBinding>,
    object: IcebergRemoteObject,
}

impl TableObjectReader {
    pub(crate) async fn length(&self) -> Result<u64, AdapterFailure> {
        Ok(self.object.size)
    }

    pub(crate) async fn read(&self, offset: u64, length: usize) -> Result<Bytes, AdapterFailure> {
        let end = offset
            .checked_add(
                u64::try_from(length)
                    .map_err(|_| AdapterFailure::new("invalidReadRange", "source"))?,
            )
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        IcebergSource {
            binding: Arc::clone(&self.binding),
        }
        .read_inner(&self.object, offset..end)
        .await
        .map(|read| read.bytes)
        .map_err(|failure| self.binding.record_failure(failure))
    }

    pub(crate) fn blocking(self, handle: tokio::runtime::Handle) -> BlockingReader {
        BlockingReader {
            length: self.object.size,
            reader: self,
            handle,
            offset: 0,
        }
    }
}

#[async_trait]
impl prisena_orc::OrcInput for TableObjectReader {
    async fn len(&mut self) -> io::Result<u64> {
        self.length().await.map_err(adapter_io_error)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        self.read(offset, length).await.map_err(adapter_io_error)
    }
}

#[async_trait]
impl prisena_avro::AvroInput for TableObjectReader {
    async fn len(&mut self) -> io::Result<u64> {
        self.length().await.map_err(adapter_io_error)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        self.read(offset, length).await.map_err(adapter_io_error)
    }
}

impl prisena_parquet::ParquetRandomAccess for TableObjectReader {
    fn len(&self) -> u64 {
        self.object.size
    }

    fn read_range(&self, range: Range<u64>) -> prisena_parquet::ParquetRangeFuture<'_> {
        Box::pin(async move {
            let length = usize::try_from(range.end.saturating_sub(range.start))
                .map_err(|_| "Remote Iceberg child range exceeds this platform".to_owned())?;
            self.read(range.start, length)
                .await
                .map_err(|failure| format!("{}:{}", failure.code, failure.subject))
        })
    }
}

pub(crate) struct BlockingReader {
    reader: TableObjectReader,
    handle: tokio::runtime::Handle,
    length: u64,
    offset: u64,
}

impl Read for BlockingReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset >= self.length || buffer.is_empty() {
            return Ok(0);
        }
        let remaining = usize::try_from(self.length.saturating_sub(self.offset))
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let bytes = self
            .handle
            .block_on(self.reader.read(self.offset, remaining))
            .map_err(adapter_io_error)?;
        buffer[..bytes.len()].copy_from_slice(&bytes);
        self.offset = self.offset.saturating_add(bytes.len() as u64);
        Ok(bytes.len())
    }
}

fn adapter_io_error(failure: AdapterFailure) -> io::Error {
    let kind = if failure.code == "canceled" {
        io::ErrorKind::Interrupted
    } else if failure.code.contains("Deadline") || failure.code.contains("Timeout") {
        io::ErrorKind::TimedOut
    } else {
        io::ErrorKind::Other
    };
    io::Error::new(kind, format!("{}:{}", failure.code, failure.subject))
}

fn join_key(left: &str, right: &str) -> String {
    match (left.is_empty(), right.is_empty()) {
        (true, true) => String::new(),
        (true, false) => right.to_owned(),
        (false, true) => left.to_owned(),
        (false, false) => format!("{left}/{right}"),
    }
}

fn strip_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix.is_empty() {
        Some(value)
    } else if value == prefix {
        Some("")
    } else {
        value.strip_prefix(prefix)?.strip_prefix('/')
    }
}

fn validate_relative_path(value: &str) -> Result<(), AdapterFailure> {
    if value.is_empty()
        || value.len() > MAX_REMOTE_PATH_BYTES
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains("//")
        || value.contains("://")
        || value.contains(['\\', '%', '?', '#'])
        || value
            .split('/')
            .any(|component| component.is_empty() || matches!(component, "." | ".."))
        || value.chars().any(char::is_control)
    {
        return Err(AdapterFailure::new("invalidSource", "object"));
    }
    Ok(())
}

fn source_access_failure(error: AdapterSourceAccessError) -> AdapterFailure {
    match error {
        AdapterSourceAccessError::Revoked => {
            AdapterFailure::new("connectionRevisionRevoked", "source")
        }
        AdapterSourceAccessError::Released => AdapterFailure::new("sourceReleased", "source"),
        AdapterSourceAccessError::OutsideScope => {
            AdapterFailure::new("sourceOutsideScope", "source")
        }
        AdapterSourceAccessError::SourceChanged => AdapterFailure::new("sourceChanged", "source"),
    }
}

fn object_store_failure(error: object_store::Error) -> AdapterFailure {
    match error {
        object_store::Error::NotFound { .. } => AdapterFailure::new("objectUnavailable", "source"),
        object_store::Error::Precondition { .. } | object_store::Error::NotModified { .. } => {
            AdapterFailure::new("sourceChanged", "revision")
        }
        _ => AdapterFailure::new("sourceReadFailed", "source"),
    }
}
