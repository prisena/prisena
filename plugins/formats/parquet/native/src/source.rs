//! Exact source bindings used by the production Parquet adapter.
//!
//! The host delegates one path or contained object scope. This module keeps
//! paths, object-store clients, credentials and conditional range requests
//! below the adapter's private evidence schema.

use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use chrono::SecondsFormat;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::Session;
use datafusion::common::{DataFusionError, Result as DataFusionResult};
use datafusion::datasource::listing::PartitionedFile;
use datafusion::datasource::object_store::ObjectStoreUrl;
use datafusion::datasource::physical_plan::{
    FileScanConfigBuilder, ParquetFileReaderFactory, ParquetSource,
};
use datafusion::datasource::source::DataSourceExec;
use datafusion::datasource::{TableProvider, TableType};
use datafusion::logical_expr::Expr;
use datafusion::parquet::arrow::async_reader::AsyncFileReader;
use datafusion::physical_plan::ExecutionPlan;
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;
use object_store::path::Path as ObjectPath;
use object_store::{GetOptions, GetRange, ObjectMeta, ObjectStore, ObjectStoreExt};
use prisena_format_plugin_contract::grpc_wire::RemoteSelectionKind;
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterSourceAuthority, JobExecutionContext,
};
use prisena_model::{RemoteOperationBudget, RemoteReadBudgetPolicy};
use prisena_parquet::{
    ParquetRandomAccess, ParquetRangeFuture, ParquetSubject, ensure_unchanged,
    parquet_arrow_schema, random_access_async_file_reader,
};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTableGuard};
use prisena_plugin_sdk::plugin_support::source_access_failure;
use prisena_plugin_sdk::remote_store::{build_store, is_strong_etag};
use sha2::{Digest, Sha256};

const BOUND_FILE_LOCATION: &str = "prisena-bound-parquet-file.parquet";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReadPurpose {
    Open,
    LiveRead,
    Query,
}

impl ReadPurpose {
    fn limits(self, policy: &RemoteReadBudgetPolicy) -> &RemoteOperationBudget {
        match self {
            Self::Open => &policy.operations.parquet_open,
            Self::LiveRead => &policy.operations.live_read,
            Self::Query => &policy.operations.query,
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
        if deadline.is_zero() {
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
        if unchanged {
            Ok(())
        } else {
            Err(AdapterFailure::new("sourceChanged", "revision"))
        }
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

    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    pub(crate) fn source_revision(&self) -> String {
        let (kind, value) = self
            .version
            .as_ref()
            .map_or(("etag", self.etag.as_str()), |version| {
                ("version", version.as_str())
            });
        let digest = format!("{:x}", Sha256::digest(value.as_bytes()));
        format!("{kind}-{}", &digest[..24])
    }

    pub(crate) fn modified_at(&self) -> String {
        self.modified_at
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    }
}

#[derive(Clone)]
pub(crate) struct RemoteObjectBinding {
    store: Arc<dyn ObjectStore>,
    path: ObjectPath,
    relative_key: String,
    display_bucket: String,
}

impl RemoteObjectBinding {
    pub(crate) fn bind(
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
            (RemoteSelectionKind::Table, Some(member)) => {
                if !valid_relative_member(member) {
                    return Err(AdapterFailure::new("invalidSource", "member"));
                }
                if selected.is_empty() {
                    member.to_owned()
                } else {
                    format!("{selected}/{member}")
                }
            }
            _ => return Err(AdapterFailure::new("sourceKindMismatch", "source")),
        };
        let scoped_key = source
            .authorize_remote_key(&relative_key)
            .map_err(source_access_failure)?;
        let path = ObjectPath::parse(scoped_key)
            .map_err(|_| AdapterFailure::new("invalidSource", "object"))?;
        let store = build_store(wire, credential, policy)?;
        Ok(Self {
            store,
            path,
            relative_key,
            display_bucket: wire.bucket.clone().unwrap_or_default(),
        })
    }

    pub(crate) fn relative_key(&self) -> &str {
        &self.relative_key
    }

    pub(crate) fn source_name(&self) -> String {
        self.relative_key
            .rsplit('/')
            .next()
            .filter(|value| !value.is_empty())
            .unwrap_or("data.parquet")
            .to_owned()
    }

    pub(crate) fn display_path(&self) -> String {
        format!("s3://{}/{}", self.display_bucket, self.relative_key)
    }

    pub(crate) async fn observe_revision(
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
        range: Range<u64>,
        budget: &JobReadBudget,
    ) -> Result<Bytes, AdapterFailure> {
        let bytes = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if bytes == 0 || range.end > revision.size() {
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

pub(crate) struct WorkerParquetReader {
    backing: ReaderBacking,
    len: u64,
    budget: Arc<JobReadBudget>,
    last_failure: Mutex<Option<AdapterFailure>>,
}

enum ReaderBacking {
    Local {
        source: AdapterSourceAuthority,
        path: PathBuf,
        subject: ParquetSubject,
    },
    Remote {
        binding: RemoteObjectBinding,
        revision: RemoteRevision,
        subject: Option<ParquetSubject>,
    },
}

impl WorkerParquetReader {
    pub(crate) fn local(
        source: AdapterSourceAuthority,
        path: PathBuf,
        subject: ParquetSubject,
        len: u64,
        budget: Arc<JobReadBudget>,
    ) -> Arc<Self> {
        Arc::new(Self {
            backing: ReaderBacking::Local {
                source,
                path,
                subject,
            },
            len,
            budget,
            last_failure: Mutex::new(None),
        })
    }

    pub(crate) fn remote(
        binding: RemoteObjectBinding,
        revision: RemoteRevision,
        subject: Option<ParquetSubject>,
        budget: Arc<JobReadBudget>,
    ) -> Arc<Self> {
        let len = revision.size();
        Arc::new(Self {
            backing: ReaderBacking::Remote {
                binding,
                revision,
                subject,
            },
            len,
            budget,
            last_failure: Mutex::new(None),
        })
    }

    pub(crate) fn as_random_access(self: &Arc<Self>) -> Arc<dyn ParquetRandomAccess> {
        self.clone()
    }

    pub(crate) fn failure_or(&self, code: &str, subject: &str) -> AdapterFailure {
        self.last_failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
            .unwrap_or_else(|| AdapterFailure::new(code, subject))
    }

    pub(crate) async fn validate_final(&self) -> Result<(), AdapterFailure> {
        let result = match &self.backing {
            ReaderBacking::Local {
                source,
                path,
                subject,
            } => {
                self.budget.admit(0)?;
                source
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                ensure_unchanged(subject)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
                self.budget.complete()
            }
            ReaderBacking::Remote {
                binding, revision, ..
            } => binding.validate_revision(revision, &self.budget).await,
        };
        if result.is_err() {
            self.invalidate_subject();
        }
        result
    }

    async fn read_inner(&self, range: Range<u64>) -> Result<Bytes, AdapterFailure> {
        match &self.backing {
            ReaderBacking::Local {
                source,
                path,
                subject,
            } => {
                let requested = range
                    .end
                    .checked_sub(range.start)
                    .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
                if requested == 0 || range.end > self.len {
                    return Err(AdapterFailure::new("invalidReadRange", "source"));
                }
                self.budget.admit(requested)?;
                source
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                ensure_unchanged(subject)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
                let mut file = File::open(path)
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                subject
                    .ensure_open_file_unchanged(&file)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
                file.seek(SeekFrom::Start(range.start))
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                let capacity = usize::try_from(requested)
                    .map_err(|_| AdapterFailure::new("invalidReadRange", "source"))?;
                let mut bytes = vec![0_u8; capacity];
                file.read_exact(&mut bytes)
                    .map_err(|_| AdapterFailure::new("sourceReadFailed", "source"))?;
                subject
                    .ensure_open_file_unchanged(&file)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
                source
                    .authorize_local_path(path)
                    .map_err(source_access_failure)?;
                self.budget.complete()?;
                Ok(Bytes::from(bytes))
            }
            ReaderBacking::Remote {
                binding, revision, ..
            } => binding.read_range(revision, range, &self.budget).await,
        }
    }

    fn invalidate_subject(&self) {
        match &self.backing {
            ReaderBacking::Local { subject, .. } => subject.invalidate_live_reads(),
            ReaderBacking::Remote {
                subject: Some(subject),
                ..
            } => subject.invalidate_live_reads(),
            ReaderBacking::Remote { subject: None, .. } => {}
        }
    }

    fn record_failure(&self, failure: AdapterFailure) -> String {
        self.invalidate_subject();
        if let Ok(mut retained) = self.last_failure.lock() {
            *retained = Some(failure.clone());
        }
        format!("{}:{}", failure.code, failure.subject)
    }
}

/// A Query's source guard is its revision-bound reader: final validation
/// re-checks the local file or remote object Revision after the plan drained,
/// and a recorded read failure explains an engine error.
impl QueryTableGuard for WorkerParquetReader {
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(self.validate_final())
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.failure_or(code, subject)
    }
}

impl ParquetRandomAccess for WorkerParquetReader {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            self.read_inner(range)
                .await
                .map_err(|failure| self.record_failure(failure))
        })
    }
}

pub(crate) fn guarded_table_provider(
    subject: ParquetSubject,
    reader: Arc<WorkerParquetReader>,
) -> Result<Arc<dyn TableProvider>, AdapterFailure> {
    let schema = parquet_arrow_schema(&subject)
        .map_err(|_| AdapterFailure::new("providerBuildFailed", "schema"))?;
    Ok(Arc::new(GuardedParquetTable {
        schema,
        subject,
        reader,
    }))
}

struct GuardedParquetTable {
    schema: SchemaRef,
    subject: ParquetSubject,
    reader: Arc<WorkerParquetReader>,
}

impl fmt::Debug for GuardedParquetTable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GuardedParquetTable")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for GuardedParquetTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        _state: &dyn Session,
        projection: Option<&Vec<usize>>,
        filters: &[Expr],
        limit: Option<usize>,
    ) -> DataFusionResult<Arc<dyn ExecutionPlan>> {
        if !filters.is_empty() {
            return Err(DataFusionError::Internal(
                "The guarded Parquet provider does not accept pushed filters".to_owned(),
            ));
        }
        let factory = Arc::new(GuardedParquetFileReaderFactory {
            subject: self.subject.clone(),
            reader: Arc::clone(&self.reader),
        });
        let source = Arc::new(
            ParquetSource::new(Arc::clone(&self.schema)).with_parquet_file_reader_factory(factory),
        );
        let config = FileScanConfigBuilder::new(ObjectStoreUrl::local_filesystem(), source)
            .with_file(PartitionedFile::new(BOUND_FILE_LOCATION, self.reader.len()))
            .with_limit(limit)
            .with_projection_indices(projection.cloned())?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}

struct GuardedParquetFileReaderFactory {
    subject: ParquetSubject,
    reader: Arc<WorkerParquetReader>,
}

impl fmt::Debug for GuardedParquetFileReaderFactory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GuardedParquetFileReaderFactory")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

impl ParquetFileReaderFactory for GuardedParquetFileReaderFactory {
    fn create_reader(
        &self,
        _partition_index: usize,
        partitioned_file: PartitionedFile,
        _metadata_size_hint: Option<usize>,
        _metrics: &ExecutionPlanMetricsSet,
    ) -> DataFusionResult<Box<dyn AsyncFileReader + Send>> {
        if !valid_bound_scan_identity(&partitioned_file, self.reader.len()) {
            return Err(DataFusionError::Execution(
                "The guarded Parquet reader rejected an unexpected file identity".to_owned(),
            ));
        }
        Ok(random_access_async_file_reader(
            &self.subject,
            self.reader.as_random_access(),
        ))
    }
}

/// DataFusion may split one authorized Parquet file into Row Group ranges.
/// Each split still reads through the same revision-bound random-access reader;
/// the range is only a pruning coordinate, never a new source authority.
fn valid_bound_scan_identity(file: &PartitionedFile, expected_size: u64) -> bool {
    if file.object_meta.location.as_ref() != BOUND_FILE_LOCATION
        || file.object_meta.size != expected_size
    {
        return false;
    }
    file.range.as_ref().is_none_or(|range| {
        range.start >= 0
            && range.end > range.start
            && u64::try_from(range.end).is_ok_and(|end| end <= expected_size)
    })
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

pub(crate) fn local_open_path(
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

#[cfg(test)]
mod bound_scan_tests {
    use super::*;
    use datafusion::datasource::listing::FileRange;

    #[test]
    fn admits_only_splits_within_the_same_bound_parquet_file() {
        let mut file = PartitionedFile::new(BOUND_FILE_LOCATION, 4_096);
        assert!(valid_bound_scan_identity(&file, 4_096));
        file.range = Some(FileRange {
            start: 0,
            end: 1_024,
        });
        assert!(valid_bound_scan_identity(&file, 4_096));
        file.range = Some(FileRange {
            start: 1_024,
            end: 4_096,
        });
        assert!(valid_bound_scan_identity(&file, 4_096));
        for range in [
            FileRange {
                start: -1,
                end: 1_024,
            },
            FileRange {
                start: 1_024,
                end: 1_024,
            },
            FileRange {
                start: 1_024,
                end: 4_097,
            },
        ] {
            file.range = Some(range);
            assert!(!valid_bound_scan_identity(&file, 4_096));
        }
        file.range = None;
        file.object_meta.size = 4_095;
        assert!(!valid_bound_scan_identity(&file, 4_096));
        file.object_meta.size = 4_096;
        file.object_meta.location = ObjectPath::from("another.parquet");
        assert!(!valid_bound_scan_identity(&file, 4_096));
    }
}
