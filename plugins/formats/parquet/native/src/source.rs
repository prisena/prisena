//! Revision-bound reads for the Parquet adapter.

use std::fmt;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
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
use prisena_format_plugin_contract::range_channel::MAX_RANGE_BYTES;
#[cfg(feature = "remote-sources")]
use prisena_format_plugin_contract::range_channel::MAX_UNANSWERED_READS;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterSourceAuthority, CapturedCopyProvenance, CapturedCopyTimePrecision,
    JobExecutionContext, LocalSourceFile,
};
use prisena_model::{RemoteOperationBudget, RemoteReadBudgetPolicy};
use prisena_parquet::{
    ParquetOverview, ParquetRandomAccess, ParquetRangeFuture, ParquetSubject, ensure_unchanged,
    parquet_arrow_schema, random_access_async_file_reader,
};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTableGuard};
use prisena_plugin_sdk::plugin_support::source_access_failure;
#[cfg(feature = "remote-sources")]
use prisena_plugin_sdk::range_source::RangeSource;

use crate::support::failure_with_local_detail;

const BOUND_FILE_LOCATION: &str = "prisena-bound-parquet-file.parquet";

/// The descriptor witness remains on the retained subject. These facts
/// describe the remote observation and the content of the received copy.
pub(crate) fn apply_copy_provenance(
    overview: &mut ParquetOverview,
    copy: &CapturedCopyProvenance,
) -> Result<(), AdapterFailure> {
    if overview.file_size != copy.size {
        return Err(AdapterFailure::new("sourceChanged", "copy-size"));
    }
    let modified = datafusion::arrow::temporal_conversions::timestamp_s_to_datetime(
        copy.server_modified.unix_seconds,
    )
    .ok_or_else(|| AdapterFailure::new("invalidSource", "server-modified"))?;
    let base = modified.format("%Y-%m-%dT%H:%M:%S");
    let nanos = copy.server_modified.nanoseconds;
    overview.modified_at = match copy.server_modified.precision {
        CapturedCopyTimePrecision::Seconds => format!("{base}Z"),
        CapturedCopyTimePrecision::Milliseconds => format!("{base}.{:03}Z", nanos / 1_000_000),
        CapturedCopyTimePrecision::Nanoseconds => format!("{base}.{nanos:09}Z"),
    };
    overview.source_name = copy
        .path_display
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("Captured copy")
        .to_owned();
    overview.source_path = copy.path_display.clone();
    overview.source_revision = copy.content_revision();
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReadPurpose {
    #[cfg(feature = "remote-sources")]
    Open,
    LiveRead,
    Query,
}

impl ReadPurpose {
    fn limits(self, policy: &RemoteReadBudgetPolicy) -> &RemoteOperationBudget {
        match self {
            #[cfg(feature = "remote-sources")]
            Self::Open => &policy.operations.parquet_open,
            Self::LiveRead => &policy.operations.live_read,
            Self::Query => &policy.operations.query,
        }
    }
}

pub(crate) struct JobReadBudget {
    context: JobExecutionContext,
    deadline: Instant,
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
        deadline_cap: Option<Instant>,
    ) -> Result<Arc<Self>, AdapterFailure> {
        policy
            .validate()
            .map_err(|_| AdapterFailure::new("invalidReadPolicy", "source"))?;
        let limits = purpose.limits(policy);
        let now = Instant::now();
        let configured = now
            .checked_add(Duration::from_millis(limits.deadline_millis))
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let deadline = deadline_cap.map_or(configured, |cap| configured.min(cap));
        if deadline <= now {
            return Err(AdapterFailure::new("readDeadlineExceeded", "source"));
        }
        Ok(Arc::new(Self {
            context,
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
            .checked_duration_since(Instant::now())
            .ok_or_else(|| AdapterFailure::new("readDeadlineExceeded", "source"))?;
        Ok(remaining.min(self.attempt_timeout))
    }

    fn complete(&self) -> Result<(), AdapterFailure> {
        if Instant::now() >= self.deadline {
            return Err(AdapterFailure::new("readDeadlineExceeded", "source"));
        }
        self.context.admit_read_completion()
    }
}

pub(crate) struct WorkerParquetReader {
    backing: ReaderBacking,
    len: u64,
    budget: Arc<JobReadBudget>,
    last_failure: Mutex<Option<AdapterFailure>>,
}

enum ReaderBacking {
    Local(ParquetSubject),
    #[cfg(feature = "remote-sources")]
    Range(RangeSource),
}

impl WorkerParquetReader {
    pub(crate) fn local(
        subject: ParquetSubject,
        len: u64,
        budget: Arc<JobReadBudget>,
    ) -> Arc<Self> {
        Arc::new(Self {
            backing: ReaderBacking::Local(subject),
            len,
            budget,
            last_failure: Mutex::new(None),
        })
    }

    #[cfg(feature = "remote-sources")]
    pub(crate) fn range(source: RangeSource, budget: Arc<JobReadBudget>) -> Arc<Self> {
        Arc::new(Self {
            len: source.length(),
            backing: ReaderBacking::Range(source),
            budget,
            last_failure: Mutex::new(None),
        })
    }

    pub(crate) fn as_random_access(self: &Arc<Self>) -> Arc<dyn ParquetRandomAccess> {
        self.clone()
    }

    fn recorded_failure(&self) -> Option<AdapterFailure> {
        self.last_failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
    }

    #[track_caller]
    pub(crate) fn failure_or(&self, code: &str, subject: &str) -> AdapterFailure {
        if let Some(failure) = self.recorded_failure() {
            return failure;
        }
        AdapterFailure::new(code, subject)
    }

    pub(crate) async fn validate_final(&self) -> Result<(), AdapterFailure> {
        self.budget.admit(0)?;
        match &self.backing {
            ReaderBacking::Local(subject) => ensure_unchanged(subject)
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?,
            #[cfg(feature = "remote-sources")]
            ReaderBacking::Range(_) => {}
        }
        self.budget.complete()
    }

    async fn read_inner(&self, range: Range<u64>) -> Result<Bytes, AdapterFailure> {
        let requested = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if requested == 0 || range.end > self.len {
            return Err(AdapterFailure::new("invalidReadRange", "source"));
        }
        let _attempt = self.budget.admit(requested)?;
        let bytes = match &self.backing {
            ReaderBacking::Local(subject) => subject.read_local_range(range).map_err(|_| {
                if subject.ensure_live_reads_available().is_err() {
                    AdapterFailure::new("sourceChanged", "revision")
                } else {
                    AdapterFailure::new("sourceReadFailed", "source")
                }
            })?,
            #[cfg(feature = "remote-sources")]
            ReaderBacking::Range(source) => {
                let length = usize::try_from(requested)
                    .map_err(|_| AdapterFailure::new("invalidReadRange", "source"))?;
                tokio::time::timeout(_attempt, source.read_range(range.start, length))
                    .await
                    .map_err(|_| AdapterFailure::new("readDeadlineExceeded", "source"))??
                    .into()
            }
        };
        self.budget.complete()?;
        Ok(bytes)
    }

    /// Keep a failed read's reason for the Job. Only a source that changed
    /// or went away closes the Session's later live reads: a canceled Job,
    /// a spent budget, a timeout or a failed attempt says nothing about the
    /// source, so the next read may still succeed.
    fn record_failure(&self, failure: AdapterFailure) -> String {
        if source_is_gone(&failure) {
            match &self.backing {
                ReaderBacking::Local(subject) => subject.invalidate_live_reads(),
                #[cfg(feature = "remote-sources")]
                ReaderBacking::Range(_) => {}
            }
        }
        if let Ok(mut retained) = self.last_failure.lock() {
            *retained = Some(failure.clone());
        }
        format!("{}:{}", failure.code, failure.subject)
    }
}

/// A Query's source guard is its revision-bound reader: final validation
/// re-checks the file Revision after the plan drained,
/// and a recorded read failure explains an engine error.
impl QueryTableGuard for WorkerParquetReader {
    fn developer_detail_storage(&self) -> prisena_format_worker_runtime::DeveloperDetailStorage {
        prisena_format_worker_runtime::DeveloperDetailStorage::Owned
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(self.validate_final())
    }

    fn source_failure(&self) -> Option<AdapterFailure> {
        self.recorded_failure()
    }
}

impl ParquetRandomAccess for WorkerParquetReader {
    fn len(&self) -> u64 {
        self.len
    }

    fn adjacent_range_limit(&self) -> u64 {
        self.budget
            .maximum_range_bytes
            .min(u64::from(MAX_RANGE_BYTES))
    }

    /// A Range Channel answers up to `MAX_UNANSWERED_READS` reads at once, so
    /// a remote Open overlaps that many Column Chunks' Page-header reads. A
    /// local descriptor reads synchronously and gains nothing from overlap.
    fn concurrent_reads(&self) -> usize {
        match &self.backing {
            ReaderBacking::Local(_) => 1,
            #[cfg(feature = "remote-sources")]
            ReaderBacking::Range(_) => MAX_UNANSWERED_READS,
        }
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
    let schema = parquet_arrow_schema(&subject).map_err(|reason| {
        failure_with_local_detail(
            "providerBuildFailed",
            "schema",
            &reader.budget.context,
            &reason,
        )
    })?;
    Ok(Arc::new(GuardedParquetTable {
        schema,
        subject,
        reader,
        location: BOUND_FILE_LOCATION,
    }))
}

struct GuardedParquetTable {
    schema: SchemaRef,
    subject: ParquetSubject,
    reader: Arc<WorkerParquetReader>,
    /// A fixed, path-free name in Run plans, never a source locator.
    location: &'static str,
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
        projection: Option<&[usize]>,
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
            location: self.location,
        });
        let source = Arc::new(
            ParquetSource::new(Arc::clone(&self.schema)).with_parquet_file_reader_factory(factory),
        );
        let config = FileScanConfigBuilder::new(ObjectStoreUrl::local_filesystem(), source)
            .with_file(PartitionedFile::new(self.location, self.reader.len()))
            .with_limit(limit)
            .with_projection_indices(projection.map(<[usize]>::to_vec))?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}

struct GuardedParquetFileReaderFactory {
    subject: ParquetSubject,
    reader: Arc<WorkerParquetReader>,
    location: &'static str,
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
        if !valid_bound_scan_identity(&partitioned_file, self.reader.len(), self.location) {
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
fn valid_bound_scan_identity(file: &PartitionedFile, expected_size: u64, location: &str) -> bool {
    if file.object_meta.location.as_ref() != location || file.object_meta.size != expected_size {
        return false;
    }
    file.range.as_ref().is_none_or(|range| {
        range.start >= 0
            && range.end > range.start
            && u64::try_from(range.end).is_ok_and(|end| end <= expected_size)
    })
}

/// Whether a failed read established that the bound source is no longer the
/// Revision the Session opened: it changed in place, or the object is gone.
fn source_is_gone(failure: &AdapterFailure) -> bool {
    matches!(failure.code.as_str(), "sourceChanged" | "objectUnavailable")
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

pub(crate) fn local_open_file(
    source: &AdapterSourceAuthority,
    table_member: Option<&str>,
) -> Result<LocalSourceFile, AdapterFailure> {
    match table_member {
        None => source
            .local_standalone_file()
            .map_err(source_access_failure),
        Some(member) if valid_relative_member(member) => source
            .open_local_table_member(Path::new(member))
            .map_err(source_access_failure),
        Some(_) => Err(AdapterFailure::new("invalidSource", "member")),
    }
}

#[cfg(test)]
mod bound_scan_tests {
    use super::*;
    use datafusion::datasource::listing::FileRange;
    use object_store::path::Path as ObjectPath;

    #[test]
    fn admits_only_splits_within_the_same_bound_parquet_file() {
        let mut file = PartitionedFile::new(BOUND_FILE_LOCATION, 4_096);
        assert!(valid_bound_scan_identity(&file, 4_096, BOUND_FILE_LOCATION));
        file.range = Some(FileRange {
            start: 0,
            end: 1_024,
        });
        assert!(valid_bound_scan_identity(&file, 4_096, BOUND_FILE_LOCATION));
        file.range = Some(FileRange {
            start: 1_024,
            end: 4_096,
        });
        assert!(valid_bound_scan_identity(&file, 4_096, BOUND_FILE_LOCATION));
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
            assert!(!valid_bound_scan_identity(
                &file,
                4_096,
                BOUND_FILE_LOCATION
            ));
        }
        file.range = None;
        file.object_meta.size = 4_095;
        assert!(!valid_bound_scan_identity(
            &file,
            4_096,
            BOUND_FILE_LOCATION
        ));
        file.object_meta.size = 4_096;
        file.object_meta.location = ObjectPath::from("another.parquet");
        assert!(!valid_bound_scan_identity(
            &file,
            4_096,
            BOUND_FILE_LOCATION
        ));
        for location in [
            "prisena-captured-copy-sftp.parquet",
            "prisena-captured-copy-ftps.parquet",
        ] {
            file.object_meta.location = ObjectPath::from(location);
            assert!(valid_bound_scan_identity(&file, 4_096, location));
            assert!(!valid_bound_scan_identity(
                &file,
                4_096,
                BOUND_FILE_LOCATION
            ));
        }
    }
}
