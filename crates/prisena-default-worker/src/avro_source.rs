//! Exact local and remote source bindings for the production Avro adapter.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use chrono::SecondsFormat;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::TableProvider;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::common::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::SendableRecordBatchStream;
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::streaming::PartitionStream;
use http::HeaderMap;
use http::header::{ACCEPT_ENCODING, HeaderValue};
use object_store::aws::{AmazonS3Builder, AwsCredential, AwsCredentialProvider};
use object_store::client::{HttpClient, HttpConnector};
use object_store::path::Path as ObjectPath;
use object_store::{
    ClientOptions, GetOptions, GetRange, ObjectMeta, ObjectStore, ObjectStoreExt, RetryConfig,
    StaticCredentialProvider,
};
use prisena_avro::{AvroInput, AvroSubject, checked_arrow_reader_from_bufread};
use prisena_capture::CaptureRuntime;
use prisena_format_plugin_contract::grpc_wire::{
    RemoteAddressing, RemoteSelectionKind, RemoteTransportSecurity, remote_endpoint,
    remote_region_binding,
};
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterSourceAccessError, AdapterSourceAuthority,
    JobExecutionContext,
};
use prisena_model::{
    AvroOpenBudget, FileStamp, RemoteOperationBudget, RemoteReadBudgetPolicy, file_stamp,
    source_revision,
};
use tokio_stream::wrappers::ReceiverStream;
use url::Url;

const REMOTE_READER_CHUNK_BYTES: u64 = 1024 * 1024;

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
            Self::Open => &policy.operations.parquet_open,
            Self::LiveRead => &policy.operations.live_read,
            Self::Query => &policy.operations.query,
            Self::PhysicalDetail => &policy.operations.physical_detail,
        }
    }
}

pub(crate) struct JobReadBudget {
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
    pub(crate) fn new(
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
        let deadline = deadline_cap.map_or(configured, |cap| configured.min(cap));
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
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |requests| {
                requests
                    .checked_add(1)
                    .filter(|next| *next <= self.maximum_requests)
            })
            .map_err(|_| AdapterFailure::new("readRequestLimit", "source"))?;
        self.source_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |total| {
                total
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
pub(crate) struct RemoteRevision {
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

    fn validate(&self, meta: &ObjectMeta) -> Result<(), AdapterFailure> {
        let unchanged = meta.e_tag.as_ref() == Some(&self.etag)
            && meta.size == self.size
            && meta.last_modified == self.modified_at
            && self
                .version
                .as_ref()
                .is_none_or(|version| meta.version.as_ref() == Some(version));
        unchanged
            .then_some(())
            .ok_or_else(|| AdapterFailure::new("sourceChanged", "revision"))
    }

    fn options(&self, range: Option<std::ops::Range<u64>>, head: bool) -> GetOptions {
        GetOptions {
            if_match: Some(self.etag.clone()),
            version: self.version.clone(),
            range: range.map(GetRange::Bounded),
            head,
            ..GetOptions::default()
        }
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn source_revision(&self) -> String {
        use sha2::{Digest, Sha256};
        let (kind, value) = self
            .version
            .as_ref()
            .map_or(("etag", self.etag.as_str()), |version| {
                ("version", version.as_str())
            });
        let digest = format!("{:x}", Sha256::digest(value.as_bytes()));
        format!("{kind}-{}", &digest[..24])
    }

    fn modified_at(&self) -> String {
        self.modified_at
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    }
}

fn is_strong_etag(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1_024
        && !value.starts_with("W/")
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

#[derive(Clone)]
struct RemoteObjectBinding {
    store: Arc<dyn ObjectStore>,
    path: ObjectPath,
    relative_key: String,
    display_bucket: String,
}

impl RemoteObjectBinding {
    fn bind(
        source: &AdapterSourceAuthority,
        credential: AdapterCredential,
        table_member: Option<&str>,
        policy: &RemoteReadBudgetPolicy,
    ) -> Result<Self, AdapterFailure> {
        let wire = source
            .remote_binding()
            .ok_or_else(|| AdapterFailure::new("sourceKindMismatch", "source"))?;
        let selection = RemoteSelectionKind::try_from(wire.selection_kind)
            .ok()
            .filter(|kind| *kind != RemoteSelectionKind::Unspecified)
            .ok_or_else(|| AdapterFailure::new("invalidSource", "selection"))?;
        let selected = wire.selected_key.as_deref().unwrap_or_default();
        let relative_key = match (selection, table_member) {
            (RemoteSelectionKind::Object, None) => selected.to_owned(),
            (RemoteSelectionKind::Table, Some(member)) if valid_relative_member(member) => {
                if selected.is_empty() {
                    member.to_owned()
                } else {
                    format!("{selected}/{member}")
                }
            }
            (RemoteSelectionKind::Table, Some(_)) => {
                return Err(AdapterFailure::new("invalidSource", "member"));
            }
            _ => return Err(AdapterFailure::new("sourceKindMismatch", "source")),
        };
        let scoped_key = source
            .authorize_remote_key(&relative_key)
            .map_err(source_access_failure)?;
        let path = ObjectPath::parse(scoped_key)
            .map_err(|_| AdapterFailure::new("invalidSource", "object"))?;
        Ok(Self {
            store: build_store(wire, credential, policy)?,
            path,
            relative_key,
            display_bucket: wire.bucket.clone().unwrap_or_default(),
        })
    }

    fn relative_key(&self) -> &str {
        &self.relative_key
    }

    fn source_name(&self) -> String {
        self.relative_key
            .rsplit('/')
            .next()
            .filter(|value| !value.is_empty())
            .unwrap_or("data.avro")
            .to_owned()
    }

    fn display_path(&self) -> String {
        format!("s3://{}/{}", self.display_bucket, self.relative_key)
    }

    async fn observe_revision(
        &self,
        budget: &JobReadBudget,
    ) -> Result<RemoteRevision, AdapterFailure> {
        let timeout = budget.admit(0)?;
        let meta = tokio::time::timeout(timeout, self.store.head(&self.path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        budget.complete()?;
        RemoteRevision::observe(&meta)
    }

    async fn read_range(
        &self,
        revision: &RemoteRevision,
        range: std::ops::Range<u64>,
        budget: &JobReadBudget,
    ) -> Result<Bytes, AdapterFailure> {
        let bytes = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if bytes == 0 {
            return Ok(Bytes::new());
        }
        if range.end > revision.size() {
            return Err(AdapterFailure::new("invalidReadRange", "source"));
        }
        let timeout = budget.admit(bytes)?;
        let attempt_started = Instant::now();
        let result = tokio::time::timeout(
            timeout,
            self.store
                .get_opts(&self.path, revision.options(Some(range.clone()), false)),
        )
        .await
        .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
        .map_err(object_store_failure)?;
        revision.validate(&result.meta)?;
        if result.range != range {
            return Err(AdapterFailure::new("shortRead", "source"));
        }
        let remaining = timeout
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| AdapterFailure::new("readAttemptTimeout", "source"))?;
        let payload = tokio::time::timeout(remaining, result.bytes())
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        if payload.len() as u64 != bytes {
            return Err(AdapterFailure::new("shortRead", "source"));
        }
        budget.complete()?;
        Ok(payload)
    }

    async fn validate_revision(
        &self,
        revision: &RemoteRevision,
        budget: &JobReadBudget,
    ) -> Result<(), AdapterFailure> {
        let timeout = budget.admit(0)?;
        let result = tokio::time::timeout(
            timeout,
            self.store
                .get_opts(&self.path, revision.options(None, true)),
        )
        .await
        .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
        .map_err(object_store_failure)?;
        revision.validate(&result.meta)?;
        budget.complete()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LocalRevision {
    stamp: FileStamp,
    device: u64,
    inode: u64,
}

impl LocalRevision {
    fn observe(path: &Path, file: &File) -> Result<Self, AdapterFailure> {
        let metadata = file
            .metadata()
            .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
        if !metadata.is_file() {
            return Err(AdapterFailure::new("invalidSource", "file"));
        }
        let path_metadata = std::fs::symlink_metadata(path)
            .map_err(|_| AdapterFailure::new("sourceUnavailable", "source"))?;
        if path_metadata.file_type().is_symlink() || !path_metadata.is_file() {
            return Err(AdapterFailure::new("invalidSource", "file"));
        }
        let revision = Self {
            stamp: file_stamp(&metadata)
                .map_err(|_| AdapterFailure::new("sourceRevisionUnavailable", "source"))?,
            device: metadata.dev(),
            inode: metadata.ino(),
        };
        revision.validate_metadata(&path_metadata)?;
        Ok(revision)
    }

    fn validate_metadata(&self, metadata: &std::fs::Metadata) -> Result<(), AdapterFailure> {
        let stamp = file_stamp(metadata)
            .map_err(|_| AdapterFailure::new("sourceRevisionUnavailable", "source"))?;
        if metadata.is_file()
            && metadata.dev() == self.device
            && metadata.ino() == self.inode
            && stamp == self.stamp
        {
            Ok(())
        } else {
            Err(AdapterFailure::new("sourceChanged", "revision"))
        }
    }

    fn source_revision(&self, path: &Path) -> String {
        source_revision(path, self.stamp)
    }

    fn modified_at(&self) -> Result<String, AdapterFailure> {
        let nanos = u64::try_from(self.stamp.modified_nanos)
            .map_err(|_| AdapterFailure::new("sourceRevisionUnavailable", "source"))?;
        let time = std::time::UNIX_EPOCH + Duration::from_nanos(nanos);
        Ok(
            chrono::DateTime::<chrono::Utc>::from(time)
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        )
    }
}

#[derive(Clone)]
pub(crate) enum AvroSessionSource {
    Local {
        path: PathBuf,
        revision: LocalRevision,
    },
    Remote {
        table_member: Option<String>,
        relative_key: String,
        revision: RemoteRevision,
    },
}

pub(crate) struct CapturedAvroSource {
    pub(crate) subject: AvroSubject,
    pub(crate) schema: SchemaRef,
    pub(crate) source_name: String,
    pub(crate) source_path: String,
    pub(crate) source_revision: String,
    pub(crate) modified_at: String,
    pub(crate) source: AvroSessionSource,
}

pub(crate) struct CaptureRequest<'a> {
    pub(crate) table_member: Option<&'a str>,
    pub(crate) context: JobExecutionContext,
    pub(crate) policy: &'a AvroOpenBudget,
    pub(crate) runtime: &'a CaptureRuntime,
    pub(crate) started: Instant,
    pub(crate) deadline: Duration,
    pub(crate) arena_id: &'a str,
}

#[derive(Clone)]
pub(crate) struct PreparedAvroRead {
    source: PreparedSource,
}

#[derive(Clone)]
enum PreparedSource {
    Local {
        authority: AdapterSourceAuthority,
        path: PathBuf,
        revision: LocalRevision,
        context: JobExecutionContext,
        deadline: Option<(Instant, Duration)>,
    },
    Remote {
        binding: RemoteObjectBinding,
        revision: RemoteRevision,
        budget: Arc<JobReadBudget>,
    },
}

impl PreparedAvroRead {
    pub(crate) fn checked_reader(
        &self,
        policy: &AvroOpenBudget,
        runtime: tokio::runtime::Handle,
    ) -> Result<prisena_avro::CheckedAvroReader<Box<dyn BufRead + Send>>, AdapterFailure> {
        self.source.checked_reader(policy, runtime)
    }

    pub(crate) fn input(&self) -> Result<WorkerAvroInput, AdapterFailure> {
        self.source.input()
    }

    pub(crate) async fn validate_final(&self) -> Result<(), AdapterFailure> {
        self.source.validate_final().await
    }

    fn source(&self) -> PreparedSource {
        self.source.clone()
    }
}

impl PreparedSource {
    fn checked_reader(
        &self,
        policy: &AvroOpenBudget,
        runtime: tokio::runtime::Handle,
    ) -> Result<prisena_avro::CheckedAvroReader<Box<dyn BufRead + Send>>, AdapterFailure> {
        checked_arrow_reader_from_bufread(self.reader(runtime)?, policy)
            .map_err(|_| AdapterFailure::new("avroDecodeFailed", "reader"))
    }

    fn reader(
        &self,
        runtime: tokio::runtime::Handle,
    ) -> Result<Box<dyn BufRead + Send>, AdapterFailure> {
        match self {
            Self::Local {
                authority,
                path,
                revision,
                context,
                deadline,
            } => {
                context.authorize_read_attempt()?;
                authority
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(path)
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                revision.validate_metadata(
                    &file
                        .metadata()
                        .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?,
                )?;
                context.admit_read_completion()?;
                Ok(Box::new(std::io::BufReader::new(GuardedLocalReader {
                    file,
                    context: context.clone(),
                    deadline: *deadline,
                })))
            }
            Self::Remote {
                binding,
                revision,
                budget,
            } => Ok(Box::new(RemoteBlockingReader::new(
                binding.clone(),
                revision.clone(),
                Arc::clone(budget),
                runtime,
            ))),
        }
    }

    fn input(&self) -> Result<WorkerAvroInput, AdapterFailure> {
        match self {
            Self::Local {
                authority,
                path,
                revision,
                context,
                deadline,
            } => {
                context.authorize_read_attempt()?;
                authority
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(path)
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                let metadata = file
                    .metadata()
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                revision.validate_metadata(&metadata)?;
                context.admit_read_completion()?;
                Ok(WorkerAvroInput::Local(LocalRangeInput {
                    file: tokio::fs::File::from_std(file),
                    length: metadata.len(),
                    context: context.clone(),
                    deadline: *deadline,
                }))
            }
            Self::Remote {
                binding,
                revision,
                budget,
            } => Ok(WorkerAvroInput::Remote(RemoteRangeInput {
                binding: binding.clone(),
                revision: revision.clone(),
                budget: Arc::clone(budget),
            })),
        }
    }

    async fn validate_final(&self) -> Result<(), AdapterFailure> {
        match self {
            Self::Local {
                authority,
                path,
                revision,
                context,
                ..
            } => {
                context.authorize_read_attempt()?;
                authority
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                validate_local_path(path, revision)?;
                context.admit_read_completion()
            }
            Self::Remote {
                binding,
                revision,
                budget,
            } => binding.validate_revision(revision, budget).await,
        }
    }
}

pub(crate) async fn capture_local(
    authority: &AdapterSourceAuthority,
    request: CaptureRequest<'_>,
) -> Result<CapturedAvroSource, AdapterFailure> {
    let path = local_open_path(authority, request.table_member)?;
    request.context.authorize_read_attempt()?;
    authority
        .authorize_local_path(&path)
        .map_err(source_access_failure)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
    let revision = LocalRevision::observe(&path, &file)?;
    request.context.admit_read_completion()?;
    let prepared = PreparedSource::Local {
        authority: authority.clone(),
        path: path.clone(),
        revision: revision.clone(),
        context: request.context,
        deadline: Some((request.started, request.deadline)),
    };
    let staged = prisena_avro::stage_avro_open(
        prepared.input()?,
        request.arena_id,
        request.policy,
        request.runtime,
    )
    .await
    .map_err(|_| AdapterFailure::new("avroCaptureFailed", "open"))?;
    let schema = prepared
        .checked_reader(request.policy, tokio::runtime::Handle::current())?
        .schema();
    prepared.validate_final().await?;
    Ok(CapturedAvroSource {
        subject: staged.subject,
        schema,
        source_name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data.avro".to_owned()),
        source_path: path.display().to_string(),
        source_revision: revision.source_revision(&path),
        modified_at: revision.modified_at()?,
        source: AvroSessionSource::Local { path, revision },
    })
}

pub(crate) async fn capture_remote(
    authority: &AdapterSourceAuthority,
    credential: AdapterCredential,
    read_policy: &RemoteReadBudgetPolicy,
    request: CaptureRequest<'_>,
) -> Result<CapturedAvroSource, AdapterFailure> {
    let binding =
        RemoteObjectBinding::bind(authority, credential, request.table_member, read_policy)?;
    let budget = JobReadBudget::new(
        request.context,
        ReadPurpose::Open,
        read_policy,
        Some(request.deadline),
    )?;
    let revision = binding.observe_revision(&budget).await?;
    let prepared = PreparedSource::Remote {
        binding: binding.clone(),
        revision: revision.clone(),
        budget,
    };
    let staged = prisena_avro::stage_avro_open(
        prepared.input()?,
        request.arena_id,
        request.policy,
        request.runtime,
    )
    .await
    .map_err(|_| AdapterFailure::new("avroCaptureFailed", "open"))?;
    let schema_source = prepared.clone();
    let schema_policy = request.policy.clone();
    let schema_runtime = tokio::runtime::Handle::current();
    let schema = tokio::task::spawn_blocking(move || {
        schema_source
            .checked_reader(&schema_policy, schema_runtime)
            .map(|reader| reader.schema())
    })
    .await
    .map_err(|_| AdapterFailure::new("avroDecodeFailed", "reader"))??;
    prepared.validate_final().await?;
    Ok(CapturedAvroSource {
        subject: staged.subject,
        schema,
        source_name: binding.source_name(),
        source_path: binding.display_path(),
        source_revision: revision.source_revision(),
        modified_at: revision.modified_at(),
        source: AvroSessionSource::Remote {
            table_member: request.table_member.map(str::to_owned),
            relative_key: binding.relative_key().to_owned(),
            revision,
        },
    })
}

pub(crate) fn prepare_read(
    authority: AdapterSourceAuthority,
    credential: Option<AdapterCredential>,
    session_source: &AvroSessionSource,
    context: JobExecutionContext,
    purpose: ReadPurpose,
    policy: &RemoteReadBudgetPolicy,
) -> Result<PreparedAvroRead, AdapterFailure> {
    let source = match session_source {
        AvroSessionSource::Local { path, revision } => PreparedSource::Local {
            authority,
            path: path.clone(),
            revision: revision.clone(),
            context,
            deadline: None,
        },
        AvroSessionSource::Remote {
            table_member,
            relative_key,
            revision,
        } => {
            let credential = credential
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            let binding =
                RemoteObjectBinding::bind(&authority, credential, table_member.as_deref(), policy)?;
            if binding.relative_key() != relative_key {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            let budget = JobReadBudget::new(context, purpose, policy, None)?;
            let runtime = current_thread_runtime("source")?;
            let observed = runtime.block_on(binding.observe_revision(&budget))?;
            if &observed != revision {
                return Err(AdapterFailure::new("sourceChanged", "revision"));
            }
            PreparedSource::Remote {
                binding,
                revision: revision.clone(),
                budget,
            }
        }
    };
    Ok(PreparedAvroRead { source })
}

pub(crate) fn guarded_table_provider(
    schema: SchemaRef,
    policy: AvroOpenBudget,
    prepared: &PreparedAvroRead,
) -> Result<Arc<dyn TableProvider>, AdapterFailure> {
    let partition: Arc<dyn PartitionStream> = Arc::new(AvroPartition {
        schema: Arc::clone(&schema),
        policy,
        source: prepared.source(),
    });
    StreamingTable::try_new(schema, vec![partition])
        .map(|table| Arc::new(table) as Arc<dyn TableProvider>)
        .map_err(|_| AdapterFailure::new("providerBuildFailed", "avro"))
}

struct AvroPartition {
    schema: SchemaRef,
    policy: AvroOpenBudget,
    source: PreparedSource,
}

impl fmt::Debug for AvroPartition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedAvroPartition")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

impl PartitionStream for AvroPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    fn execute(&self, _ctx: Arc<TaskContext>) -> SendableRecordBatchStream {
        let schema = Arc::clone(&self.schema);
        let expected = Arc::clone(&schema);
        let policy = self.policy.clone();
        let source = self.source.clone();
        let runtime = tokio::runtime::Handle::current();
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        tokio::task::spawn_blocking(move || match source.checked_reader(&policy, runtime) {
            Ok(reader) => {
                let actual = reader.schema();
                send_reader(reader, actual, expected, sender)
            }
            Err(error) => {
                let _ = sender.blocking_send(Err(DataFusionError::Execution(format!(
                    "{}:{}",
                    error.code, error.subject
                ))));
            }
        });
        Box::pin(RecordBatchStreamAdapter::new(
            schema,
            ReceiverStream::new(receiver),
        ))
    }
}

fn send_reader<I>(
    mut reader: I,
    actual: SchemaRef,
    expected: SchemaRef,
    sender: tokio::sync::mpsc::Sender<Result<RecordBatch, DataFusionError>>,
) where
    I: Iterator<Item = Result<RecordBatch, datafusion::arrow::error::ArrowError>>,
{
    if actual != expected {
        let _ = sender.blocking_send(Err(DataFusionError::Execution(
            "The checked Avro query schema does not match the retained Session".to_owned(),
        )));
        return;
    }
    for batch in &mut reader {
        // A checked OCF error is terminal. Polling the decoder again can neither
        // recover the stream nor safely advance its current Block state.
        let failed = batch.is_err();
        if sender
            .blocking_send(
                batch.map_err(|error| DataFusionError::ArrowError(Box::new(error), None)),
            )
            .is_err()
            || failed
        {
            return;
        }
    }
}

pub(crate) enum WorkerAvroInput {
    Local(LocalRangeInput),
    Remote(RemoteRangeInput),
}

#[async_trait]
impl AvroInput for WorkerAvroInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        match self {
            Self::Local(input) => input.len().await,
            Self::Remote(input) => input.len().await,
        }
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        match self {
            Self::Local(input) => input.read_exact(offset, length).await,
            Self::Remote(input) => input.read_exact(offset, length).await,
        }
    }
}

pub(crate) struct LocalRangeInput {
    file: tokio::fs::File,
    length: u64,
    context: JobExecutionContext,
    deadline: Option<(Instant, Duration)>,
}

#[async_trait]
impl AvroInput for LocalRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.length)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        if length == 0 {
            return Ok(Bytes::new());
        }
        check_local_read(&self.context, self.deadline)?;
        let end = offset
            .checked_add(u64::try_from(length).map_err(|_| std::io::ErrorKind::InvalidInput)?)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        if end > self.length {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.file.seek(std::io::SeekFrom::Start(offset)).await?;
        let mut bytes = vec![0; length];
        self.file.read_exact(&mut bytes).await?;
        self.context
            .admit_read_completion()
            .map_err(adapter_io_error)?;
        Ok(bytes.into())
    }
}

pub(crate) struct RemoteRangeInput {
    binding: RemoteObjectBinding,
    revision: RemoteRevision,
    budget: Arc<JobReadBudget>,
}

#[async_trait]
impl AvroInput for RemoteRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.revision.size())
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        if length == 0 {
            return Ok(Bytes::new());
        }
        let end = offset
            .checked_add(u64::try_from(length).map_err(|_| std::io::ErrorKind::InvalidInput)?)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        self.binding
            .read_range(&self.revision, offset..end, &self.budget)
            .await
            .map_err(adapter_io_error)
    }
}

struct GuardedLocalReader {
    file: File,
    context: JobExecutionContext,
    deadline: Option<(Instant, Duration)>,
}

impl Read for GuardedLocalReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        check_local_read(&self.context, self.deadline)?;
        let read = self.file.read(output)?;
        self.context
            .admit_read_completion()
            .map_err(adapter_io_error)?;
        Ok(read)
    }
}

struct RemoteBlockingReader {
    binding: RemoteObjectBinding,
    revision: RemoteRevision,
    budget: Arc<JobReadBudget>,
    runtime: tokio::runtime::Handle,
    offset: u64,
    buffer: Bytes,
    position: usize,
    chunk_bytes: u64,
}

impl RemoteBlockingReader {
    fn new(
        binding: RemoteObjectBinding,
        revision: RemoteRevision,
        budget: Arc<JobReadBudget>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            binding,
            revision,
            budget,
            runtime,
            offset: 0,
            buffer: Bytes::new(),
            position: 0,
            chunk_bytes: REMOTE_READER_CHUNK_BYTES,
        }
    }

    fn refill(&mut self) -> std::io::Result<()> {
        if self.offset >= self.revision.size() {
            self.buffer = Bytes::new();
            self.position = 0;
            return Ok(());
        }
        let end = self
            .offset
            .saturating_add(self.chunk_bytes.min(self.budget.maximum_range_bytes))
            .min(self.revision.size());
        self.buffer = self
            .runtime
            .block_on(
                self.binding
                    .read_range(&self.revision, self.offset..end, &self.budget),
            )
            .map_err(adapter_io_error)?;
        self.position = 0;
        Ok(())
    }
}

impl BufRead for RemoteBlockingReader {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.position == self.buffer.len() {
            self.refill()?;
        }
        Ok(&self.buffer[self.position..])
    }

    fn consume(&mut self, amount: usize) {
        let consumed = amount.min(self.buffer.len().saturating_sub(self.position));
        self.position += consumed;
        self.offset = self
            .offset
            .saturating_add(u64::try_from(consumed).unwrap_or(u64::MAX));
    }
}

impl Read for RemoteBlockingReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        let available = self.fill_buf()?;
        let length = available.len().min(output.len());
        output[..length].copy_from_slice(&available[..length]);
        self.consume(length);
        Ok(length)
    }
}

fn check_local_read(
    context: &JobExecutionContext,
    deadline: Option<(Instant, Duration)>,
) -> std::io::Result<()> {
    context.authorize_read_attempt().map_err(adapter_io_error)?;
    if deadline.is_some_and(|(started, limit)| started.elapsed() >= limit) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "Avro Open deadline exceeded",
        ));
    }
    Ok(())
}

fn adapter_io_error(error: AdapterFailure) -> std::io::Error {
    let kind = if error.code == "canceled" {
        std::io::ErrorKind::Interrupted
    } else if error.code.contains("Deadline") || error.code.contains("Timeout") {
        std::io::ErrorKind::TimedOut
    } else {
        std::io::ErrorKind::Other
    };
    std::io::Error::new(kind, format!("{}:{}", error.code, error.subject))
}

fn validate_local_path(path: &Path, revision: &LocalRevision) -> Result<(), AdapterFailure> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| AdapterFailure::new("sourceUnavailable", "source"))?;
    if metadata.file_type().is_symlink() {
        return Err(AdapterFailure::new("sourceChanged", "revision"));
    }
    revision.validate_metadata(&metadata)
}

fn valid_relative_member(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8_192
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains("//")
        && !value.contains(['\\', '%', '?', '#'])
        && value
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
        && !value.chars().any(char::is_control)
}

fn local_open_path(
    source: &AdapterSourceAuthority,
    table_member: Option<&str>,
) -> Result<PathBuf, AdapterFailure> {
    match table_member {
        None => source
            .local_standalone_file()
            .map_err(source_access_failure),
        Some(member) if valid_relative_member(member) => source
            .authorize_local_table_member(Path::new(member))
            .map_err(source_access_failure),
        Some(_) => Err(AdapterFailure::new("invalidSource", "member")),
    }
}

fn current_thread_runtime(subject: &str) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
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

#[derive(Clone)]
struct FixedHttpConnector {
    client: HttpClient,
}

impl fmt::Debug for FixedHttpConnector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FixedHttpConnector([REDACTED])")
    }
}

impl HttpConnector for FixedHttpConnector {
    fn connect(&self, _options: &ClientOptions) -> object_store::Result<HttpClient> {
        Ok(self.client.clone())
    }
}

fn build_store(
    wire: &prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority,
    credential: AdapterCredential,
    policy: &RemoteReadBudgetPolicy,
) -> Result<Arc<dyn ObjectStore>, AdapterFailure> {
    let transport = RemoteTransportSecurity::try_from(wire.transport)
        .ok()
        .filter(|value| *value != RemoteTransportSecurity::Unspecified)
        .ok_or_else(|| AdapterFailure::new("invalidSource", "transport"))?;
    let addressing = RemoteAddressing::try_from(wire.addressing)
        .ok()
        .filter(|value| *value != RemoteAddressing::Unspecified)
        .ok_or_else(|| AdapterFailure::new("invalidSource", "addressing"))?;
    let allow_http = transport == RemoteTransportSecurity::HttpCleartext;
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let reqwest_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_millis(policy.connect_timeout_millis))
        .timeout(Duration::from_millis(policy.range_attempt_timeout_millis))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .http1_only()
        .https_only(!allow_http)
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .default_headers(headers.clone())
        .build()
        .map_err(|_| AdapterFailure::new("endpointUnavailable", "source"))?;
    let client_options = ClientOptions::new()
        .with_allow_http(allow_http)
        .with_allow_invalid_certificates(false)
        .with_connect_timeout(Duration::from_millis(policy.connect_timeout_millis))
        .with_timeout(Duration::from_millis(policy.range_attempt_timeout_millis))
        .with_pool_idle_timeout(Duration::from_secs(90))
        .with_pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .with_http1_only()
        .with_default_headers(headers);
    let bucket = wire
        .bucket
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("invalidSource", "bucket"))?;
    let (region, endpoint) = endpoint_configuration(wire, bucket, addressing, transport)?;
    let (credentials, sign_requests) = credential_provider(credential)?;
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(bucket)
        .with_region(region)
        .with_allow_http(allow_http)
        .with_virtual_hosted_style_request(addressing == RemoteAddressing::VirtualHostedStyle)
        .with_client_options(client_options)
        .with_http_connector(FixedHttpConnector {
            client: HttpClient::new(reqwest_client),
        })
        .with_retry(RetryConfig {
            max_retries: 0,
            retry_timeout: Duration::from_millis(policy.retry_window_millis),
            ..RetryConfig::default()
        })
        .with_credentials(credentials);
    if let Some(endpoint) = endpoint {
        builder = builder.with_endpoint(endpoint);
    }
    if !sign_requests {
        builder = builder.with_skip_signature(true);
    }
    builder
        .build()
        .map(|store| Arc::new(store) as Arc<dyn ObjectStore>)
        .map_err(|_| AdapterFailure::new("endpointUnavailable", "source"))
}

fn credential_provider(
    credential: AdapterCredential,
) -> Result<(AwsCredentialProvider, bool), AdapterFailure> {
    match credential {
        AdapterCredential::Anonymous { .. } => Ok((
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: "anonymous".to_owned(),
                secret_key: "anonymous".to_owned(),
                token: None,
            })),
            false,
        )),
        AdapterCredential::AwsStatic {
            access_key_id,
            secret_access_key,
            session_token,
            ..
        } => {
            let key_id = String::from_utf8(access_key_id.to_vec())
                .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?;
            let secret_key = String::from_utf8(secret_access_key.to_vec())
                .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?;
            let token = if session_token.is_empty() {
                None
            } else {
                Some(
                    String::from_utf8(session_token.to_vec())
                        .map_err(|_| AdapterFailure::new("invalidCredential", "credential"))?,
                )
            };
            Ok((
                Arc::new(StaticCredentialProvider::new(AwsCredential {
                    key_id,
                    secret_key,
                    token,
                })),
                true,
            ))
        }
    }
}

fn endpoint_configuration(
    wire: &prisena_format_plugin_contract::grpc_wire::RemoteSourceAuthority,
    bucket: &str,
    addressing: RemoteAddressing,
    transport: RemoteTransportSecurity,
) -> Result<(String, Option<String>), AdapterFailure> {
    let endpoint = wire
        .endpoint
        .as_ref()
        .and_then(|endpoint| endpoint.kind.as_ref())
        .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
    match endpoint {
        remote_endpoint::Kind::AwsRegional(endpoint) => {
            let default_region = endpoint
                .region
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?;
            let region = match wire
                .region_binding
                .as_ref()
                .and_then(|binding| binding.kind.as_ref())
            {
                Some(remote_region_binding::Kind::Fixed(fixed)) => fixed
                    .region
                    .clone()
                    .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?,
                Some(remote_region_binding::Kind::ConnectionDefault(_)) => {
                    default_region.to_owned()
                }
                None => return Err(AdapterFailure::new("invalidSource", "region")),
            };
            Ok((region, None))
        }
        remote_endpoint::Kind::Custom(endpoint) => {
            let base_url = endpoint
                .base_url
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
            let signing_region = endpoint
                .signing_region
                .clone()
                .ok_or_else(|| AdapterFailure::new("invalidSource", "region"))?;
            let mut url = Url::parse(base_url)
                .map_err(|_| AdapterFailure::new("invalidSource", "endpoint"))?;
            let expected_scheme = if transport == RemoteTransportSecurity::HttpCleartext {
                "http"
            } else {
                "https"
            };
            if url.scheme() != expected_scheme
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(AdapterFailure::new("invalidSource", "endpoint"));
            }
            if addressing == RemoteAddressing::VirtualHostedStyle {
                let host = url
                    .host_str()
                    .ok_or_else(|| AdapterFailure::new("invalidSource", "endpoint"))?;
                if host.parse::<std::net::IpAddr>().is_ok() {
                    return Err(AdapterFailure::new("invalidSource", "endpoint"));
                }
                url.set_host(Some(&format!("{bucket}.{host}")))
                    .map_err(|_| AdapterFailure::new("invalidSource", "endpoint"))?;
            }
            Ok((
                signing_region,
                Some(url.to_string().trim_end_matches('/').to_owned()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::{datatypes::Schema, error::ArrowError};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn fatal_reader_error_is_forwarded_once_and_stops_polling() {
        let polls = AtomicUsize::new(0);
        let reader = std::iter::from_fn(|| {
            assert_eq!(
                polls.fetch_add(1, Ordering::Relaxed),
                0,
                "an Avro reader must not be polled after its fatal decode error"
            );
            Some(Err(ArrowError::ParseError(
                "invalid block sync marker".to_owned(),
            )))
        });
        let schema = Arc::new(Schema::empty());
        let (sender, mut receiver) = tokio::sync::mpsc::channel(2);
        send_reader(reader, Arc::clone(&schema), schema, sender);
        assert_eq!(polls.load(Ordering::Relaxed), 1);
        assert!(
            receiver
                .blocking_recv()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("invalid block sync marker")
        );
        assert!(receiver.blocking_recv().is_none());
    }
}
