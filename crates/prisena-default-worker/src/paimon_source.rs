//! Contained local and S3-compatible source bindings for the Paimon adapter.
//!
//! The OpenDAL service exposes only stat and bounded reads. Open records every
//! positive revision and negative absence observation; later jobs receive a
//! fresh credential and can address only that frozen closure.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Read};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use http::HeaderMap;
use http::header::{ACCEPT_ENCODING, HeaderValue};
use object_store::aws::{AmazonS3Builder, AwsCredential, AwsCredentialProvider};
use object_store::client::{HttpClient, HttpConnector};
use object_store::path::Path as ObjectPath;
use object_store::{
    ClientOptions, GetOptions, GetRange, ObjectMeta, ObjectStore, ObjectStoreExt, RetryConfig,
    StaticCredentialProvider,
};
use opendal::raw::{
    OpCopier, OpCopy, OpCreateDir, OpList, OpPresign, OpRead, OpRename, OpStat, OpWrite,
    RpCreateDir, RpPresign, RpRead, RpRename, RpStat, Service, ServiceInfo, Servicer, Timestamp,
    oio,
};
use opendal::{
    Buffer, BytesRange, Capability, EntryMode, Error as OpendalError,
    ErrorKind as OpendalErrorKind, Metadata, OperationContext, Operator, Result as OpendalResult,
};
use prisena_format_plugin_contract::grpc_wire::{
    RemoteAddressing, RemoteSelectionKind, RemoteTransportSecurity, remote_endpoint,
    remote_region_binding,
};
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterSourceAccessError, AdapterSourceAuthority,
    JobExecutionContext,
};
use prisena_model::{PaimonRemoteClosureBudget, RemoteOperationBudget, RemoteReadBudgetPolicy};
use url::Url;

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
            Self::Open => &policy.operations.paimon_open,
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

#[derive(Clone)]
enum Observation {
    Present(RemoteRevision),
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClosureAudit {
    pub(crate) positive_object_revisions: u64,
    pub(crate) negative_observations: u64,
    pub(crate) members: u64,
    pub(crate) retained_bytes: u64,
}

#[derive(Clone)]
pub(crate) struct FrozenClosure {
    records: Arc<BTreeMap<String, Observation>>,
    audit: ClosureAudit,
}

impl FrozenClosure {
    pub(crate) fn audit(&self) -> ClosureAudit {
        self.audit
    }
}

struct RemoteBinding {
    authority: AdapterSourceAuthority,
    store: Arc<dyn ObjectStore>,
    table_prefix: String,
    source_name: String,
    source_path: String,
    budget: Arc<JobReadBudget>,
    mode: RemoteMode,
    last_failure: Mutex<Option<AdapterFailure>>,
}

enum RemoteMode {
    Capture {
        observations: Mutex<BTreeMap<String, Observation>>,
        limits: PaimonRemoteClosureBudget,
    },
    Frozen(FrozenClosure),
}

impl fmt::Debug for RemoteBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RemotePaimonBinding([REVISION-BOUND])")
    }
}

#[derive(Clone)]
pub(crate) struct CaptureSource {
    binding: Arc<RemoteBinding>,
}

impl CaptureSource {
    pub(crate) fn bind(
        authority: AdapterSourceAuthority,
        credential: AdapterCredential,
        policy: &RemoteReadBudgetPolicy,
        closure_limits: PaimonRemoteClosureBudget,
        context: JobExecutionContext,
        deadline_cap: Duration,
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
        let table_prefix = wire.selected_key.clone().unwrap_or_default();
        if !table_prefix.is_empty() {
            validate_relative_path(&table_prefix)?;
        }
        let bucket = wire
            .bucket
            .clone()
            .ok_or_else(|| AdapterFailure::new("invalidSource", "bucket"))?;
        let source_name = table_prefix
            .rsplit('/')
            .find(|value| !value.is_empty())
            .unwrap_or(&bucket)
            .to_owned();
        let source_path = if table_prefix.is_empty() {
            format!("s3://{bucket}")
        } else {
            format!("s3://{bucket}/{table_prefix}")
        };
        let store = build_store(&wire, credential, policy)?;
        Ok(Self {
            binding: Arc::new(RemoteBinding {
                authority,
                store,
                table_prefix,
                source_name,
                source_path,
                budget: JobReadBudget::new(context, ReadPurpose::Open, policy, Some(deadline_cap))?,
                mode: RemoteMode::Capture {
                    observations: Mutex::new(BTreeMap::new()),
                    limits: closure_limits,
                },
                last_failure: Mutex::new(None),
            }),
        })
    }

    pub(crate) fn operator(&self) -> Operator {
        operator(Arc::clone(&self.binding))
    }

    pub(crate) fn source_name(&self) -> &str {
        &self.binding.source_name
    }

    pub(crate) fn source_path(&self) -> &str {
        &self.binding.source_path
    }

    pub(crate) fn reader(&self, relative_path: &str) -> Result<TableObjectReader, AdapterFailure> {
        validate_relative_path(relative_path)?;
        Ok(TableObjectReader {
            binding: Arc::clone(&self.binding),
            relative_path: relative_path.to_owned(),
        })
    }

    pub(crate) async fn freeze(&self) -> Result<FrozenClosure, AdapterFailure> {
        let (captured, limits) = match &self.binding.mode {
            RemoteMode::Capture {
                observations,
                limits,
            } => (
                observations
                    .lock()
                    .map_err(|_| AdapterFailure::new("adapterState", "closure"))?
                    .clone(),
                limits,
            ),
            RemoteMode::Frozen(_) => {
                return Err(AdapterFailure::new("invalidSourceState", "closure"));
            }
        };
        if captured.is_empty() {
            return Err(AdapterFailure::new("revisionGuardUnavailable", "closure"));
        }
        let audit = measure_closure(&captured)?;
        validate_closure_audit(audit, limits)?;
        self.binding.validate_observations(&captured).await?;
        Ok(FrozenClosure {
            records: Arc::new(captured),
            audit,
        })
    }

    pub(crate) fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        self.binding.failure_or(code, subject)
    }
}

#[derive(Clone)]
pub(crate) struct PreparedSource {
    binding: Arc<RemoteBinding>,
}

impl PreparedSource {
    pub(crate) fn bind(
        authority: AdapterSourceAuthority,
        credential: AdapterCredential,
        closure: FrozenClosure,
        purpose: ReadPurpose,
        policy: &RemoteReadBudgetPolicy,
        context: JobExecutionContext,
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
        let table_prefix = wire.selected_key.clone().unwrap_or_default();
        if !table_prefix.is_empty() {
            validate_relative_path(&table_prefix)?;
        }
        Ok(Self {
            binding: Arc::new(RemoteBinding {
                authority,
                store: build_store(&wire, credential, policy)?,
                table_prefix,
                source_name: String::new(),
                source_path: String::new(),
                budget: JobReadBudget::new(context, purpose, policy, None)?,
                mode: RemoteMode::Frozen(closure),
                last_failure: Mutex::new(None),
            }),
        })
    }

    pub(crate) fn operator(&self) -> Operator {
        operator(Arc::clone(&self.binding))
    }

    pub(crate) fn reader(&self, relative_path: &str) -> Result<TableObjectReader, AdapterFailure> {
        validate_relative_path(relative_path)?;
        if !matches!(
            &self.binding.mode,
            RemoteMode::Frozen(FrozenClosure { records, .. }) if records.contains_key(relative_path)
        ) {
            return Err(AdapterFailure::new("sourceOutsideClosure", "child"));
        }
        Ok(TableObjectReader {
            binding: Arc::clone(&self.binding),
            relative_path: relative_path.to_owned(),
        })
    }

    pub(crate) async fn validate_all(&self) -> Result<(), AdapterFailure> {
        let RemoteMode::Frozen(closure) = &self.binding.mode else {
            return Err(AdapterFailure::new("invalidSourceState", "closure"));
        };
        self.binding.validate_observations(&closure.records).await
    }

    pub(crate) fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        self.binding.failure_or(code, subject)
    }
}

impl RemoteBinding {
    fn object_path(&self, relative_path: &str) -> Result<ObjectPath, AdapterFailure> {
        validate_relative_path(relative_path)?;
        let relative_key = if self.table_prefix.is_empty() {
            relative_path.to_owned()
        } else {
            format!("{}/{relative_path}", self.table_prefix)
        };
        let scoped = self
            .authority
            .authorize_remote_key(&relative_key)
            .map_err(source_access_failure)?;
        ObjectPath::parse(scoped).map_err(|_| AdapterFailure::new("invalidSource", "object"))
    }

    async fn resolve(&self, relative_path: &str) -> Result<RemoteRevision, AdapterFailure> {
        validate_relative_path(relative_path)?;
        match &self.mode {
            RemoteMode::Capture { observations, .. } => {
                if let Some(observed) = observations
                    .lock()
                    .map_err(|_| AdapterFailure::new("adapterState", "closure"))?
                    .get(relative_path)
                    .cloned()
                {
                    return match observed {
                        Observation::Present(revision) => Ok(revision),
                        Observation::Missing => {
                            Err(AdapterFailure::new("objectUnavailable", "source"))
                        }
                    };
                }
                let observed = self.observe(relative_path).await;
                let observation = match &observed {
                    Ok(revision) => Observation::Present(revision.clone()),
                    Err(failure) if failure.code == "objectUnavailable" => Observation::Missing,
                    Err(_) => return observed,
                };
                let mut retained = observations
                    .lock()
                    .map_err(|_| AdapterFailure::new("adapterState", "closure"))?;
                if let Some(existing) = retained.get(relative_path) {
                    if !observations_match(existing, &observation) {
                        return Err(AdapterFailure::new("sourceChanged", "closure"));
                    }
                } else {
                    retained.insert(relative_path.to_owned(), observation);
                }
                observed
            }
            RemoteMode::Frozen(closure) => match closure.records.get(relative_path) {
                Some(Observation::Present(revision)) => Ok(revision.clone()),
                Some(Observation::Missing) => match self.observe(relative_path).await {
                    Err(failure) if failure.code == "objectUnavailable" => {
                        Err(AdapterFailure::new("objectUnavailable", "source"))
                    }
                    Ok(_) => Err(AdapterFailure::new("sourceChanged", "closure")),
                    Err(failure) => Err(failure),
                },
                None => Err(AdapterFailure::new("sourceOutsideClosure", "source")),
            },
        }
    }

    async fn observe(&self, relative_path: &str) -> Result<RemoteRevision, AdapterFailure> {
        let path = self.object_path(relative_path)?;
        let timeout = self.budget.admit(0)?;
        let meta = tokio::time::timeout(timeout, self.store.head(&path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
        self.budget.complete()?;
        RemoteRevision::observe(&meta)
    }

    async fn validate_observations(
        &self,
        observations: &BTreeMap<String, Observation>,
    ) -> Result<(), AdapterFailure> {
        for (relative_path, observation) in observations {
            match observation {
                Observation::Present(revision) => {
                    let path = self.object_path(relative_path)?;
                    let timeout = self.budget.admit(0)?;
                    let response = tokio::time::timeout(
                        timeout,
                        self.store.get_opts(&path, revision.options(None, true)),
                    )
                    .await
                    .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
                    .map_err(object_store_failure)?;
                    revision.validate(&response.meta)?;
                    self.budget.complete()?;
                }
                Observation::Missing => match self.observe(relative_path).await {
                    Err(failure) if failure.code == "objectUnavailable" => {}
                    Ok(_) => return Err(AdapterFailure::new("sourceChanged", "closure")),
                    Err(failure) => return Err(failure),
                },
            }
        }
        Ok(())
    }

    async fn read_range(
        &self,
        relative_path: &str,
        revision: &RemoteRevision,
        range: Range<u64>,
    ) -> Result<Bytes, AdapterFailure> {
        let bytes = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if range.end > revision.size {
            return Err(AdapterFailure::new("invalidReadRange", "source"));
        }
        if bytes == 0 {
            return Ok(Bytes::new());
        }
        let path = self.object_path(relative_path)?;
        let timeout = self.budget.admit(bytes)?;
        let started = Instant::now();
        let response = tokio::time::timeout(
            timeout,
            self.store
                .get_opts(&path, revision.options(Some(range.clone()), false)),
        )
        .await
        .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
        .map_err(object_store_failure)?;
        revision.validate(&response.meta)?;
        if response.range != range {
            return Err(AdapterFailure::new("shortRead", "source"));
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
        self.budget.complete()?;
        Ok(payload)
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

fn observations_match(left: &Observation, right: &Observation) -> bool {
    match (left, right) {
        (Observation::Missing, Observation::Missing) => true,
        (Observation::Present(left), Observation::Present(right)) => left == right,
        _ => false,
    }
}

fn measure_closure(
    observations: &BTreeMap<String, Observation>,
) -> Result<ClosureAudit, AdapterFailure> {
    let retained_structural_bytes = std::mem::size_of::<(String, Observation)>()
        .checked_mul(observations.len())
        .and_then(|value| value.checked_add(std::mem::size_of::<FrozenClosure>()))
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
    let mut retained_bytes = u64::try_from(retained_structural_bytes)
        .map_err(|_| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
    let mut positive_object_revisions = 0_u64;
    let mut negative_observations = 0_u64;
    for (path, observation) in observations {
        retained_bytes = retained_bytes
            .checked_add(path.capacity() as u64)
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
        match observation {
            Observation::Present(revision) => {
                positive_object_revisions = positive_object_revisions
                    .checked_add(1)
                    .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
                retained_bytes = retained_bytes
                    .checked_add(revision.etag.capacity() as u64)
                    .and_then(|value| {
                        value.checked_add(
                            revision
                                .version
                                .as_ref()
                                .map_or(0, |version| version.capacity())
                                as u64,
                        )
                    })
                    .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
            }
            Observation::Missing => {
                negative_observations = negative_observations
                    .checked_add(1)
                    .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
            }
        }
    }
    let members = positive_object_revisions
        .checked_add(negative_observations)
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "closure"))?;
    Ok(ClosureAudit {
        positive_object_revisions,
        negative_observations,
        members,
        retained_bytes,
    })
}

fn validate_closure_audit(
    audit: ClosureAudit,
    limits: &PaimonRemoteClosureBudget,
) -> Result<(), AdapterFailure> {
    if audit.positive_object_revisions > limits.positive_object_revisions
        || audit.negative_observations > limits.negative_observations
        || audit.members > limits.closure_members
        || audit.retained_bytes > limits.retained_bytes
    {
        return Err(AdapterFailure::new("remoteClosureLimit", "closure"));
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct TableObjectReader {
    binding: Arc<RemoteBinding>,
    relative_path: String,
}

impl TableObjectReader {
    pub(crate) async fn length(&self) -> Result<u64, AdapterFailure> {
        self.binding
            .resolve(&self.relative_path)
            .await
            .map(|revision| revision.size)
            .map_err(|failure| self.binding.record_failure(failure))
    }

    pub(crate) async fn read(&self, offset: u64, length: usize) -> Result<Bytes, AdapterFailure> {
        let revision = self
            .binding
            .resolve(&self.relative_path)
            .await
            .map_err(|failure| self.binding.record_failure(failure))?;
        let end = offset
            .checked_add(
                u64::try_from(length)
                    .map_err(|_| AdapterFailure::new("invalidReadRange", "source"))?,
            )
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        self.binding
            .read_range(&self.relative_path, &revision, offset..end)
            .await
            .map_err(|failure| self.binding.record_failure(failure))
    }

    pub(crate) fn blocking(self, handle: tokio::runtime::Handle, length: u64) -> BlockingReader {
        BlockingReader {
            reader: self,
            handle,
            length,
            offset: 0,
        }
    }
}

#[async_trait::async_trait]
impl prisena_orc::OrcInput for TableObjectReader {
    async fn len(&mut self) -> io::Result<u64> {
        self.length().await.map_err(adapter_io_error)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> io::Result<Bytes> {
        self.read(offset, length).await.map_err(adapter_io_error)
    }
}

#[async_trait::async_trait]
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
        match &self.binding.mode {
            RemoteMode::Frozen(closure) => closure
                .records
                .get(&self.relative_path)
                .and_then(|observation| match observation {
                    Observation::Present(revision) => Some(revision.size),
                    Observation::Missing => None,
                })
                .unwrap_or(0),
            RemoteMode::Capture { observations, .. } => observations
                .lock()
                .ok()
                .and_then(|observations| {
                    observations.get(&self.relative_path).and_then(
                        |observation| match observation {
                            Observation::Present(revision) => Some(revision.size),
                            Observation::Missing => None,
                        },
                    )
                })
                .unwrap_or(0),
        }
    }

    fn read_range(&self, range: Range<u64>) -> prisena_parquet::ParquetRangeFuture<'_> {
        Box::pin(async move {
            let length = usize::try_from(range.end.saturating_sub(range.start))
                .map_err(|_| "Remote Paimon Parquet range exceeds this platform".to_owned())?;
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

struct PaimonService {
    binding: Arc<RemoteBinding>,
}

impl fmt::Debug for PaimonService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaimonService([READ-ONLY])")
    }
}

struct PaimonReader {
    binding: Arc<RemoteBinding>,
    relative_path: String,
}

fn operator(binding: Arc<RemoteBinding>) -> Operator {
    let service = Arc::new(PaimonService { binding }) as Servicer;
    Operator::from_parts(OperationContext::default(), service)
}

impl Service for PaimonService {
    type Reader = PaimonReader;
    type Writer = ();
    type Lister = ();
    type Deleter = ();
    type Copier = ();

    fn info(&self) -> ServiceInfo {
        ServiceInfo::new("prisena-paimon-worker", "/", "contained-table")
    }

    fn capability(&self) -> Capability {
        Capability {
            stat: true,
            read: true,
            read_with_suffix: true,
            ..Capability::default()
        }
    }

    async fn create_dir(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpCreateDir,
    ) -> OpendalResult<RpCreateDir> {
        Err(read_only("create_dir"))
    }

    async fn stat(&self, _: &OperationContext, path: &str, _: OpStat) -> OpendalResult<RpStat> {
        let revision = self
            .binding
            .resolve(path)
            .await
            .map_err(|failure| opendal_failure(self.binding.record_failure(failure)))?;
        Ok(RpStat::new(metadata(&revision)))
    }

    fn read(&self, _: &OperationContext, path: &str, _: OpRead) -> OpendalResult<Self::Reader> {
        validate_relative_path(path).map_err(opendal_failure)?;
        Ok(PaimonReader {
            binding: Arc::clone(&self.binding),
            relative_path: path.to_owned(),
        })
    }

    fn write(&self, _: &OperationContext, _: &str, _: OpWrite) -> OpendalResult<Self::Writer> {
        Err(read_only("write"))
    }

    fn delete(&self, _: &OperationContext) -> OpendalResult<Self::Deleter> {
        Err(read_only("delete"))
    }

    fn list(&self, _: &OperationContext, _: &str, _: OpList) -> OpendalResult<Self::Lister> {
        Err(read_only("list"))
    }

    fn copy(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpCopy,
        _: OpCopier,
    ) -> OpendalResult<Self::Copier> {
        Err(read_only("copy"))
    }

    async fn rename(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpRename,
    ) -> OpendalResult<RpRename> {
        Err(read_only("rename"))
    }

    async fn presign(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpPresign,
    ) -> OpendalResult<RpPresign> {
        Err(read_only("presign"))
    }
}

impl oio::Read for PaimonReader {
    async fn open(
        &self,
        range: BytesRange,
    ) -> OpendalResult<(RpRead, Box<dyn oio::ReadStreamDyn>)> {
        let (reply, buffer) = self.read(range).await?;
        Ok((reply, Box::new(buffer)))
    }

    async fn read(&self, range: BytesRange) -> OpendalResult<(RpRead, Buffer)> {
        let revision = self
            .binding
            .resolve(&self.relative_path)
            .await
            .map_err(|failure| opendal_failure(self.binding.record_failure(failure)))?;
        let length = usize::try_from(revision.size).map_err(|_| {
            OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "remote object length exceeds this platform",
            )
        })?;
        let selected = range.to_content_range(length)?;
        if selected.is_empty() {
            return Ok((RpRead::new(metadata(&revision)), Buffer::new()));
        }
        let mut cursor = selected.start as u64;
        let end = selected.end as u64;
        let mut assembled = BytesMut::with_capacity(selected.len());
        while cursor < end {
            let chunk_end = cursor
                .saturating_add(self.binding.budget.maximum_range_bytes)
                .min(end);
            let bytes = self
                .binding
                .read_range(&self.relative_path, &revision, cursor..chunk_end)
                .await
                .map_err(|failure| opendal_failure(self.binding.record_failure(failure)))?;
            assembled.extend_from_slice(&bytes);
            cursor = chunk_end;
        }
        if assembled.len() != selected.len() {
            return Err(OpendalError::new(
                OpendalErrorKind::Unexpected,
                "bounded Paimon input assembly length mismatch",
            ));
        }
        Ok((
            RpRead::new(metadata(&revision)),
            Buffer::from(assembled.freeze()),
        ))
    }
}

fn metadata(revision: &RemoteRevision) -> Metadata {
    let mut metadata = Metadata::new(EntryMode::FILE).with_content_length(revision.size);
    if let Ok(timestamp) = Timestamp::new(
        revision.modified_at.timestamp(),
        i32::try_from(revision.modified_at.timestamp_subsec_nanos()).unwrap_or(i32::MAX),
    ) {
        metadata = metadata.with_last_modified(timestamp);
    }
    metadata
}

fn read_only(operation: &'static str) -> OpendalError {
    OpendalError::new(
        OpendalErrorKind::Unsupported,
        "the Paimon source capability is read-only",
    )
    .with_operation(operation)
    .set_permanent()
}

fn opendal_failure(failure: AdapterFailure) -> OpendalError {
    let kind = match failure.code.as_str() {
        "objectUnavailable" => OpendalErrorKind::NotFound,
        "sourceChanged" | "revisionGuardUnavailable" => OpendalErrorKind::ConditionNotMatch,
        "invalidReadRange" | "readRangeLimit" => OpendalErrorKind::RangeNotSatisfied,
        "readRequestLimit" | "readByteLimit" => OpendalErrorKind::RateLimited,
        "credentialUnavailable" | "invalidCredential" => OpendalErrorKind::PermissionDenied,
        _ => OpendalErrorKind::Unexpected,
    };
    OpendalError::new(
        kind,
        format!("contained Paimon read failed ({})", failure.code),
    )
    .with_operation("prisena_paimon_read")
    .set_permanent()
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

fn is_strong_etag(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1_024
        && !value.starts_with("W/")
        && value.trim() == value
        && !value.chars().any(char::is_control)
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
