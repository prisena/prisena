//! Lease-bound, read-only S3 access.
//!
//! `object_store` is deliberately contained inside this module. Callers can
//! obtain only a committed Mounted Root scope, observe an object Revision, and
//! issue bounded reads through a purpose-bound operation budget. No raw store,
//! signer, endpoint, bucket, key, credential, or conditional header escapes.

use crate::application_settings::{
    Addressing, ConnectionEndpoint, RegionBinding, TransportSecurity, is_valid_bucket,
    is_valid_region,
};
use crate::connection_registry::{
    AccessLease, AccessLeaseError, ConnectionDiscoveryLease, RemoteCredentialMaterial,
    RemoteDiscoveryMaterial, RemoteLeaseMaterial, SessionAccessIntent,
};
use bytes::{Bytes, BytesMut};
use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::StreamExt;
use http::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, HeaderValue, IF_MATCH,
    LAST_MODIFIED, RANGE,
};
use http::{HeaderMap, Method, StatusCode};
use object_store::aws::{
    AmazonS3, AmazonS3Builder, AwsAuthorizer, AwsCredential, AwsCredentialProvider,
};
use object_store::client::{
    HttpClient, HttpConnector, HttpError, HttpErrorKind, HttpRequest, HttpRequestBody,
};
use object_store::path::Path as ObjectPath;
use object_store::{ClientOptions, ObjectMeta, RetryConfig, StaticCredentialProvider};
use opendal::raw::{
    OpCopier, OpCopy, OpCreateDir, OpList, OpPresign, OpRead, OpRename, OpStat, OpWrite,
    RpCreateDir, RpPresign, RpRead, RpRename, RpStat, Service as OpendalService,
    ServiceInfo as OpendalServiceInfo, Servicer as OpendalServicer, Timestamp as OpendalTimestamp,
    oio,
};
use opendal::{
    Buffer as OpendalBuffer, BytesRange as OpendalBytesRange, Capability as OpendalCapability,
    EntryMode as OpendalEntryMode, Error as OpendalError, ErrorKind as OpendalErrorKind,
    Metadata as OpendalMetadata, OperationContext as OpendalOperationContext,
    Operator as OpendalOperator, Result as OpendalResult,
};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant as TokioInstant, sleep, timeout};
use url::Url;

use prisena_capture::{CaptureFailure, CaptureReservation, CaptureRuntime, ResourceDelta};
use prisena_iceberg::{
    IcebergRemoteObject, IcebergRemoteObservation, IcebergRemoteRead, IcebergRemoteStore,
    IcebergRemoteStoreError,
};
pub use prisena_model::RemoteReadBudgetPolicy;
use prisena_model::{
    PaimonRemoteClosureBudget, ParquetOpenBudget, RemoteOperationBudget, RemoteTransportBudget,
    make_scoped_id,
};
use prisena_parquet::{
    ParquetOverview, ParquetRandomAccess, ParquetRangeFuture, ParquetSubject,
    RemoteParquetOverviewProvenance, inspect_parquet_file_from_random_access,
    inspect_parquet_overview_from_random_access,
};

#[cfg(test)]
const MAX_RANGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PAIMON_INPUT_READ_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(test)]
const CLIENT_ACTIVE_ATTEMPTS: usize = 8;
#[cfg(test)]
const CLIENT_BUFFER_BYTES: usize = 64 * 1024 * 1024;
#[cfg(test)]
const CACHE_BLOCK_BYTES: u64 = 1024 * 1024;
#[cfg(test)]
const PROCESS_CACHE_BYTES: u64 = 128 * 1024 * 1024;
#[cfg(test)]
const PROCESS_CACHE_ENTRIES: usize = 4_096;
#[cfg(test)]
const REVISION_CACHE_BYTES: u64 = 32 * 1024 * 1024;
#[cfg(test)]
const REVISION_CACHE_ENTRIES: usize = 1_024;
const MAX_BUCKET_DISCOVERY_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_BUCKET_DISCOVERY_PAGE_WIRE_BYTES: u64 = 24 * 1024 * 1024;
#[cfg(test)]
const MAX_SANITIZED_ERROR_BODY_BYTES: usize = 64 * 1024;
const MAX_BUCKET_DISCOVERY_ITEMS: usize = 10_000;
const MAX_BUCKET_DISCOVERY_PAGE_SIZE: usize = 500;
const MAX_BUCKET_DISCOVERY_FIELD_BYTES: usize = 1_024;
const MAX_BUCKET_CANDIDATE_NAME_BYTES: usize = 255;
const MAX_BUCKET_DISCOVERY_TOKEN_BYTES: usize = 1_024;
const MAX_BUCKET_DISCOVERY_XML_TEXT_NODE_BYTES: usize = 4 * 1024;
const MAX_BUCKET_DISCOVERY_XML_EVENTS: usize = 200_000;
const MAX_BUCKET_DISCOVERY_XML_DEPTH: usize = 32;
const MAX_OBJECT_LIST_TOKEN_BYTES: usize = 4 * 1024;
const MAX_BUCKET_DISCOVERY_SERVICE_PAGES: u64 = 20;
const MAX_BUCKET_DISCOVERY_ATTEMPTS: u64 = 60;
const BUCKET_DISCOVERY_PAGE_LIFETIME: Duration = Duration::from_secs(30);
const MAX_LEGACY_SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;
const MAX_LEGACY_SNAPSHOTS_PER_REVISION: usize = 2;
const MAX_PROCESS_LEGACY_SNAPSHOTS: usize = 8;
const PROCESS_LEGACY_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MAX_OBJECT_LIST_SERVICE_PAGES: u64 = 64;
const MAX_OBJECT_LIST_ATTEMPTS: u64 = 192;
const REMOTE_DIRECTORY_TASK_LIFETIME: Duration = Duration::from_secs(60);
const MOUNTED_ROOT_CHECK_LIFETIME: Duration = Duration::from_secs(30);
const MAX_MOUNTED_ROOT_CHECK_ATTEMPTS: u64 = 3;
const MAX_MOUNTED_ROOT_CHECK_ERROR_BODY_BYTES: usize = 64 * 1024;
const MAX_MOUNTED_ROOT_CHECK_WIRE_BYTES: u64 = 192 * 1024;
const BUCKET_REGION_RESOLUTION_LIFETIME: Duration = Duration::from_secs(30);
const MAX_BUCKET_REGION_RESOLUTION_ATTEMPTS: u64 = 3;
const MAX_BUCKET_REGION_RESOLUTION_ERROR_BODY_BYTES: usize = 64 * 1024;
const MAX_BUCKET_REGION_RESOLUTION_WIRE_BYTES: u64 = 192 * 1024;
const MAX_DIRECTORY_LIST_ITEMS: usize = 10_000;
const MAX_S3_KEY_BYTES: usize = 1_024;

static PROCESS_ACTIVE: OnceLock<Arc<Semaphore>> = OnceLock::new();
static PROCESS_PENDING: OnceLock<Arc<Semaphore>> = OnceLock::new();
static PROCESS_BUFFER: OnceLock<Arc<Semaphore>> = OnceLock::new();
static PROCESS_RANGE_CACHE: OnceLock<Mutex<RangeCache>> = OnceLock::new();
static CACHE_REVISION_LIFETIMES: OnceLock<
    Mutex<HashMap<ConnectionRevisionCacheKey, CacheRevisionLifetimeRegistration>>,
> = OnceLock::new();
static CACHE_REVISION_LIFETIME_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static CONNECTION_ADMISSIONS: OnceLock<Mutex<HashMap<String, Weak<ConnectionAdmission>>>> =
    OnceLock::new();
static PROCESS_LEGACY_SNAPSHOT_POOL: OnceLock<Arc<LegacySnapshotPool>> = OnceLock::new();
static PROCESS_FINAL_FREEZE_RESERVATIONS: AtomicU64 = AtomicU64::new(0);
static PROCESS_TRANSPORT_POLICY: OnceLock<RemoteTransportBudget> = OnceLock::new();

type RemoteSleepFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// One private execution seam for monotonic time, full jitter, and waits.
/// Production uses the system implementation below; deterministic tests inject
/// a literal runtime without teaching callers about transport internals.
trait RemoteExecutionRuntime: Send + Sync {
    fn now(&self) -> Duration;
    fn wall_now(&self) -> SystemTime;
    fn full_jitter(&self, ceiling: Duration) -> Duration;
    fn sleep(&self, duration: Duration) -> RemoteSleepFuture;

    fn elapsed_since(&self, started: Duration) -> Duration {
        self.now().saturating_sub(started)
    }
}

struct SystemRemoteExecutionRuntime {
    origin: Instant,
}

impl SystemRemoteExecutionRuntime {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl RemoteExecutionRuntime for SystemRemoteExecutionRuntime {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn wall_now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn full_jitter(&self, ceiling: Duration) -> Duration {
        let ceiling_millis = u64::try_from(ceiling.as_millis()).unwrap_or(u64::MAX);
        let mut random = [0_u8; 8];
        let jitter_millis = if getrandom::fill(&mut random).is_ok() {
            u64::from_be_bytes(random) % ceiling_millis.saturating_add(1)
        } else {
            ceiling_millis / 2
        };
        Duration::from_millis(jitter_millis)
    }

    fn sleep(&self, duration: Duration) -> RemoteSleepFuture {
        Box::pin(sleep(duration))
    }
}

fn system_remote_runtime() -> Arc<dyn RemoteExecutionRuntime> {
    Arc::new(SystemRemoteExecutionRuntime::new())
}

fn policy_is_valid(policy: &RemoteReadBudgetPolicy) -> bool {
    if policy.validate().is_err() || u8::try_from(policy.attempts_per_request).is_err() {
        return false;
    }
    let defaults = RemoteReadBudgetPolicy::default();
    if policy == &defaults {
        return true;
    }
    #[cfg(test)]
    {
        let mut control_override = defaults.clone();
        control_override.control_attempt_timeout_millis = policy.control_attempt_timeout_millis;
        control_override.retry_window_millis = policy.retry_window_millis;
        control_override.attempts_per_request = policy.attempts_per_request;
        if policy == &control_override
            && policy.attempts_per_request == 1
            && policy.control_attempt_timeout_millis <= 15_000
            && policy.control_attempt_timeout_millis > 0
            && policy.retry_window_millis == policy.control_attempt_timeout_millis
        {
            return true;
        }

        let mut range_override = defaults.clone();
        range_override.range_attempt_timeout_millis = policy.range_attempt_timeout_millis;
        range_override.retry_window_millis = policy.retry_window_millis;
        range_override.attempts_per_request = policy.attempts_per_request;
        if policy == &range_override
            && policy.attempts_per_request == 1
            && policy.range_attempt_timeout_millis <= 30_000
            && policy.range_attempt_timeout_millis > 0
            && policy.retry_window_millis == policy.range_attempt_timeout_millis
        {
            return true;
        }

        let mut live_read_override = defaults.clone();
        live_read_override.operations.live_read = policy.operations.live_read.clone();
        if policy == &live_read_override
            && operation_limits(policy, RemoteReadPurpose::LiveRead).is_positive_and_no_larger_than(
                operation_limits(&defaults, RemoteReadPurpose::LiveRead),
            )
        {
            return true;
        }

        let mut query_override = defaults.clone();
        query_override.operations.query = policy.operations.query.clone();
        query_override.sanitized_error_body_bytes = policy.sanitized_error_body_bytes;
        policy == &query_override
            && operation_limits(policy, RemoteReadPurpose::Query).is_positive_and_no_larger_than(
                operation_limits(&defaults, RemoteReadPurpose::Query),
            )
    }
    #[cfg(not(test))]
    false
}

fn policy_duration(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn policy_attempts_per_request(policy: &RemoteReadBudgetPolicy) -> u8 {
    u8::try_from(policy.attempts_per_request)
        .expect("validated Remote Read attempts per request fit u8")
}

#[cfg(test)]
fn policy_for_control_attempt_timeout_test(timeout: Duration) -> RemoteReadBudgetPolicy {
    let mut policy = RemoteReadBudgetPolicy::default();
    let millis = u64::try_from(timeout.as_millis()).expect("test timeout fits u64");
    policy.control_attempt_timeout_millis = millis;
    policy.retry_window_millis = millis;
    policy.attempts_per_request = 1;
    policy
}

#[cfg(test)]
fn policy_for_range_attempt_timeout_test(timeout: Duration) -> RemoteReadBudgetPolicy {
    let mut policy = RemoteReadBudgetPolicy::default();
    let millis = u64::try_from(timeout.as_millis()).expect("test timeout fits u64");
    policy.range_attempt_timeout_millis = millis;
    policy.retry_window_millis = millis;
    policy.attempts_per_request = 1;
    policy
}

#[cfg(test)]
fn policy_for_query_limits_test(query: OperationLimits) -> RemoteReadBudgetPolicy {
    let mut policy = RemoteReadBudgetPolicy::default();
    policy.operations.query = RemoteOperationBudget {
        deadline_millis: u64::try_from(query.duration.as_millis())
            .expect("test query deadline fits u64"),
        logical_requests: query.logical_requests,
        http_attempts: query.attempts,
        source_bytes: query.source_bytes.min(query.wire_bytes),
        wire_body_bytes: query.wire_bytes,
        unique_objects: query.unique_objects,
        list_pages: query.list_pages,
        list_items: query.list_items,
    };
    policy.sanitized_error_body_bytes = policy.sanitized_error_body_bytes.min(query.wire_bytes);
    policy
}

/// Selects the aggregate budget for a logically independent operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadPurpose {
    ParquetOpen,
    FileOpen,
    PaimonOpen,
    IcebergOpen,
    DeltaOpen,
    HudiOpen,
    LiveRead,
    Query,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadSummaryOperation {
    ParquetOpen,
    FileOpen,
    PaimonOpen,
    IcebergOpen,
    DeltaOpen,
    HudiOpen,
    LiveRead,
    Query,
    MountedRootCheck,
    BucketDiscovery,
    BucketRegionResolution,
}

impl From<RemoteReadPurpose> for RemoteReadSummaryOperation {
    fn from(purpose: RemoteReadPurpose) -> Self {
        match purpose {
            RemoteReadPurpose::ParquetOpen => Self::ParquetOpen,
            RemoteReadPurpose::FileOpen => Self::FileOpen,
            RemoteReadPurpose::PaimonOpen => Self::PaimonOpen,
            RemoteReadPurpose::IcebergOpen => Self::IcebergOpen,
            RemoteReadPurpose::DeltaOpen => Self::DeltaOpen,
            RemoteReadPurpose::HudiOpen => Self::HudiOpen,
            RemoteReadPurpose::LiveRead => Self::LiveRead,
            RemoteReadPurpose::Query => Self::Query,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RetryKind {
    Transient,
    Throttled,
}

enum GuardedRangeAttemptError {
    Http(HttpError),
    Retryable(RemoteAccessErrorCode, RetryKind),
    Terminal(RemoteAccessErrorCode),
}

/// The strongest condition Prisena can enforce for every later range.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectRevisionGuarantee {
    VersionQualified,
    EtagConditioned,
}

/// Stable, secret-free remote failure vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RemoteAccessErrorCode {
    InvalidPolicy,
    InvalidObjectKey,
    InvalidRange,
    RangeTooLarge,
    OperationExpired,
    LogicalRequestLimit,
    AttemptLimit,
    SourceByteLimit,
    WireByteLimit,
    UniqueObjectLimit,
    RetainedClosureLimit,
    ConcurrencyLimit,
    Canceled,
    CredentialExpired,
    Revoked,
    RevisionGuardUnavailable,
    RevisionGuardUnsupported,
    ObjectChanged,
    ObjectNotFound,
    ObjectVersionUnavailable,
    PermissionDenied,
    AuthenticationFailed,
    RangeUnsupported,
    RedirectRejected,
    EndpointUnavailable,
    ProtocolViolation,
}

/// Stable, secret-free failure vocabulary for optional Bucket Discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum BucketDiscoveryErrorCode {
    InvalidRequest,
    InvalidContinuation,
    CursorLimit,
    StaleConnectionRevision,
    OperationExpired,
    LogicalRequestLimit,
    AttemptLimit,
    CredentialUnavailable,
    CredentialExpired,
    AuthenticationFailed,
    PermissionDenied,
    Unsupported,
    EndpointUnavailable,
    TlsRejected,
    Timeout,
    RedirectRejected,
    InvalidResponse,
    ResponseTooLarge,
    Revoked,
}

/// A bounded error that retains no URL, raw XML, token, credential, or
/// third-party source chain.
pub struct BucketDiscoveryError {
    code: BucketDiscoveryErrorCode,
    limiting_axis: Option<RemoteReadLimitingAxis>,
    byte_limited: bool,
    list_items_observed: Option<u64>,
    remote_read_summary: Option<Box<RemoteReadSummary>>,
}

impl BucketDiscoveryError {
    fn new(code: BucketDiscoveryErrorCode) -> Self {
        Self {
            code,
            limiting_axis: None,
            byte_limited: false,
            list_items_observed: None,
            remote_read_summary: None,
        }
    }

    pub fn code(&self) -> BucketDiscoveryErrorCode {
        self.code
    }

    pub fn retryable(&self) -> bool {
        matches!(
            self.code,
            BucketDiscoveryErrorCode::EndpointUnavailable | BucketDiscoveryErrorCode::Timeout
        )
    }

    pub fn remote_read_summary(&self) -> Option<&RemoteReadSummary> {
        self.remote_read_summary.as_deref()
    }

    fn with_remote_read_summary(mut self, summary: RemoteReadSummary) -> Self {
        self.remote_read_summary = Some(Box::new(summary));
        self
    }

    fn limited_by(mut self, axis: RemoteReadLimitingAxis, byte_limited: bool) -> Self {
        self.limiting_axis = Some(axis);
        self.byte_limited = byte_limited;
        self
    }

    fn with_list_items_observed(mut self, count: u64) -> Self {
        self.list_items_observed = Some(count);
        self
    }
}

impl fmt::Debug for BucketDiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BucketDiscoveryError")
            .field("code", &self.code)
            .finish()
    }
}

impl fmt::Display for BucketDiscoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "bucket discovery failed ({:?})", self.code)
    }
}

impl std::error::Error for BucketDiscoveryError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BucketCandidate {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BucketPagingSemantics {
    ServiceContinuation,
    BoundedSnapshot,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BucketDiscoveryPage {
    pub connection_revision: String,
    pub buckets: Vec<BucketCandidate>,
    pub paging: BucketPagingSemantics,
    pub has_more: bool,
}

/// One native result plus a non-serializable continuation. A shell maps the
/// continuation to a process-local opaque cursor; it never serializes it.
pub struct BucketDiscoveryResult {
    pub page: BucketDiscoveryPage,
    pub continuation: Option<BucketDiscoveryContinuation>,
    pub remote_read_summary: RemoteReadSummary,
}

/// One safe, exact-Connection-Revision AWS bucket-region observation. It is
/// not a bucket-readability or authorization proof, and callers may persist
/// only the returned fixed region in a Mounted Root Specification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BucketRegionResolution {
    pub connection_revision: String,
    pub region: String,
    pub remote_read_summary: RemoteReadSummary,
}

/// The account-level discovery client. It owns one exact Connection Revision
/// lease but has no bucket-bound object-store capability.
#[derive(Clone)]
pub struct S3BucketDiscoveryClient {
    inner: Arc<DiscoveryBoundS3>,
}

/// Single-use native continuation. Service tokens and bounded legacy
/// snapshots stay behind this type and are redacted from Debug.
pub struct BucketDiscoveryContinuation {
    task: Arc<BucketDiscoveryTask>,
    next: BucketDiscoveryNext,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteDirectoryEntryKind {
    Directory,
    File,
    PaimonTableCandidate,
    ParquetCandidate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteDirectoryEntry {
    pub relative_path: String,
    pub name: String,
    pub kind: RemoteDirectoryEntryKind,
}

pub struct RemoteDirectoryPage {
    pub entries: Vec<RemoteDirectoryEntry>,
    pub truncated: bool,
    pub continuation: Option<RemoteDirectoryContinuation>,
}

/// Single-use service/local-snapshot continuation for one directory listing.
/// Raw S3 continuation tokens remain redacted and native-only.
#[derive(Clone)]
pub struct RemoteDirectoryContinuation {
    task: Arc<RemoteDirectoryTask>,
    next: RemoteDirectoryNext,
}

/// Safe failure vocabulary for the Overview-only remote Parquet tracer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteParquetOverviewErrorCode {
    InvalidOperationPurpose,
    InvalidObjectBinding,
    Remote(RemoteAccessErrorCode),
    InvalidParquet,
}

pub struct RemoteParquetOverviewError {
    code: RemoteParquetOverviewErrorCode,
}

impl RemoteParquetOverviewError {
    fn new(code: RemoteParquetOverviewErrorCode) -> Self {
        Self { code }
    }

    pub fn code(&self) -> RemoteParquetOverviewErrorCode {
        self.code
    }
}

impl fmt::Debug for RemoteParquetOverviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteParquetOverviewError")
            .field("code", &self.code)
            .finish()
    }
}

impl fmt::Display for RemoteParquetOverviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "remote Parquet Overview failed ({:?})",
            self.code
        )
    }
}

impl std::error::Error for RemoteParquetOverviewError {}

/// A bounded error that intentionally retains no URL, object key, credential,
/// provider text, service response body, or third-party source chain.
pub struct RemoteAccessError {
    code: RemoteAccessErrorCode,
    remote_read_summary: Option<Box<RemoteReadSummary>>,
    optional_capacity: Option<PaimonOptionalCapacityFailure>,
}

impl RemoteAccessError {
    fn new(code: RemoteAccessErrorCode) -> Self {
        Self {
            code,
            remote_read_summary: None,
            optional_capacity: None,
        }
    }

    pub fn code(&self) -> RemoteAccessErrorCode {
        self.code
    }

    pub(crate) fn retryable(&self) -> bool {
        self.code == RemoteAccessErrorCode::EndpointUnavailable
    }

    pub fn remote_read_summary(&self) -> Option<&RemoteReadSummary> {
        self.remote_read_summary.as_deref()
    }

    pub(crate) fn optional_capacity(&self) -> Option<PaimonOptionalCapacityFailure> {
        self.optional_capacity
    }

    fn with_optional_capacity(mut self, capacity: PaimonOptionalCapacityFailure) -> Self {
        self.optional_capacity = Some(capacity);
        self
    }

    fn with_remote_read_summary(mut self, summary: RemoteReadSummary) -> Self {
        self.remote_read_summary = Some(Box::new(summary));
        self
    }
}

impl fmt::Debug for RemoteAccessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteAccessError")
            .field("code", &self.code)
            .finish()
    }
}

impl fmt::Display for RemoteAccessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "remote access failed ({:?})", self.code)
    }
}

impl std::error::Error for RemoteAccessError {}

/// Safe counters for deterministic admission tests and diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoteReadBudgetSnapshot {
    pub purpose: RemoteReadPurpose,
    pub logical_requests: u64,
    pub attempts: u64,
    pub source_bytes: u64,
    pub wire_bytes: u64,
    pub unique_objects: u64,
    pub cache_hit_requests: u64,
    pub cache_hit_bytes: u64,
    pub cache_miss_requests: u64,
    pub cache_joins: u64,
    pub cache_insertions: u64,
    pub cache_evictions: u64,
    pub cache_bypasses: u64,
}

/// One current counter paired with its frozen operation limit. A missing
/// limit means the operation has no truthful total for that axis.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReadProgressCounter {
    pub completed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// Constant-size, secret-free progress from one exact remote operation.
/// It is a current projection, never an event history or per-object trace.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReadProgress {
    pub policy_version: u32,
    pub operation: RemoteReadSummaryOperation,
    pub logical_requests: RemoteReadProgressCounter,
    pub http_attempts: RemoteReadProgressCounter,
    pub admitted_source_bytes: RemoteReadProgressCounter,
    pub wire_body_bytes: RemoteReadProgressCounter,
    pub objects_observed: RemoteReadProgressCounter,
    pub list_pages: RemoteReadProgressCounter,
    pub list_items: RemoteReadProgressCounter,
    pub retries: u64,
    pub cache_hit_requests: u64,
    pub cache_hit_bytes: u64,
    pub elapsed_millis: u64,
    pub deadline_millis: u64,
}

/// A progress-only handle. Unlike `RemoteReadOperation`, it retains no
/// Connection scope or Access Lease and therefore cannot prolong authority.
#[derive(Clone)]
pub struct RemoteReadProgressHandle {
    policy_version: u32,
    budget: Arc<OperationBudget>,
}

impl RemoteReadProgressHandle {
    pub fn snapshot(&self) -> RemoteReadProgress {
        self.budget.progress(self.policy_version)
    }
}

/// Safe source binding retained by a remote Session and copied into an
/// immutable Run. It deliberately excludes endpoint, bucket/key details beyond
/// the already-existing source label, credential source, and raw object
/// revision values.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSourceAccessProjection {
    pub connection_id: String,
    pub connection_name: String,
    pub connection_revision: String,
    pub transport: TransportSecurity,
    pub guard_strength: ObjectRevisionGuarantee,
    pub revision_fingerprint: String,
    pub http_warning: bool,
    pub target_revision_id: String,
}

/// Terminal state for one immutable operation summary. A failed summary is
/// returned only with the bounded typed error for that attempt; it is never
/// attached to older successfully committed evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadOutcome {
    Succeeded,
    Failed,
}

/// The finite policy axis that prevented a remote operation from completing.
/// It deliberately names only bounded resource dimensions and never carries a
/// provider error, locator, or protocol value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadLimitingAxis {
    OperationDeadline,
    LogicalRequests,
    HttpAttempts,
    AdmittedSourceBytes,
    WireBodyBytes,
    UniqueObjects,
    ListPages,
    ListItems,
    Concurrency,
    RangeBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PaimonOptionalFailureSource {
    RetainedClosure,
    RemoteLedger,
    HistorySubdeadline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PaimonOptionalCapacityAxis {
    PositiveObjectRevisions,
    NegativeAbsenceObservations,
    ClosureMembers,
    ClosureRetainedBytes,
    LogicalRequests,
    HttpAttempts,
    AdmittedSourceBytes,
    WireBodyBytes,
    UniqueObjects,
    HistorySubdeadlineMillis,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PaimonOptionalCapacityFailure {
    pub(crate) source: PaimonOptionalFailureSource,
    pub(crate) axis: PaimonOptionalCapacityAxis,
    pub(crate) attempted: u64,
    pub(crate) limit: u64,
}

#[derive(Clone, Copy)]
struct RemoteCapacityCharge {
    code: RemoteAccessErrorCode,
    axis: PaimonOptionalCapacityAxis,
}

/// Bounded evidence from the one operation-owned request ledger. This is not
/// a request log and contains no locator, range, revision witness, header,
/// credential, provider error, or timing trace.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReadSummary {
    pub policy_version: u32,
    pub operation: RemoteReadSummaryOperation,
    pub outcome: RemoteReadOutcome,
    pub logical_requests: u64,
    pub http_attempts: u64,
    pub retries: u64,
    pub throttling_retries: u64,
    pub admitted_source_bytes: u64,
    pub wire_body_bytes: u64,
    pub coalescing_overread_bytes: u64,
    pub discarded_late_body_bytes: u64,
    pub list_pages: u64,
    pub list_items: u64,
    pub unique_objects: u64,
    pub cache_hit_requests: u64,
    pub cache_hit_bytes: u64,
    pub cache_miss_requests: u64,
    pub cache_joins: u64,
    pub cache_insertions: u64,
    pub cache_evictions: u64,
    pub cache_bypasses: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limiting_axis: Option<RemoteReadLimitingAxis>,
    pub byte_limited: bool,
    pub warnings: Vec<String>,
    pub omitted_warning_count: u64,
}

/// Process-local cancellation shared by one remote Open or one published
/// remote Session. It carries no source identity and is never serialized.
#[derive(Clone)]
pub struct RemoteReadCancellation {
    inner: Arc<RemoteReadCancellationInner>,
}

struct RemoteReadCancellationInner {
    canceled: AtomicBool,
    changed: Notify,
}

impl Default for RemoteReadCancellation {
    fn default() -> Self {
        Self {
            inner: Arc::new(RemoteReadCancellationInner {
                canceled: AtomicBool::new(false),
                changed: Notify::new(),
            }),
        }
    }
}

impl RemoteReadCancellation {
    pub fn cancel(&self) -> bool {
        let first = !self.inner.canceled.swap(true, Ordering::AcqRel);
        self.inner.changed.notify_waiters();
        first
    }

    pub fn is_canceled(&self) -> bool {
        self.inner.canceled.load(Ordering::Acquire)
    }

    async fn canceled(&self) {
        loop {
            let changed = self.inner.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.is_canceled() {
                return;
            }
            changed.await;
        }
    }
}

/// The only constructor for a transport client. It consumes one exact native
/// capability and can project only that capability's committed Mounted Root.
#[derive(Clone)]
pub struct S3ConnectionClient {
    inner: Arc<LeaseBoundS3>,
}

/// A prefix-contained projection of one committed Mounted Root Specification.
#[derive(Clone)]
pub struct S3ObjectScope {
    inner: Arc<LeaseBoundS3>,
}

/// One operation with a frozen purpose-specific aggregate budget. Clones
/// share the same ledger so DataFusion cannot obtain a fresh allowance for
/// every reader it asks the factory to create.
#[derive(Clone)]
pub struct RemoteReadOperation {
    scope: Arc<LeaseBoundS3>,
    budget: Arc<OperationBudget>,
    /// A shared cache flight outlives the caller that first created it while
    /// another admitted waiter remains. The waiters still honor their own
    /// cancellation; only the internal physical fetch temporarily disables
    /// the leader's caller-local signal.
    honor_caller_cancellation: bool,
    admission_class: RemoteReadAdmissionClass,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RemoteReadAdmissionClass {
    Ordinary,
    Optional,
    RequiredFreeze,
}

/// An opaque object identity qualified once and guarded on every later read.
#[derive(Clone)]
pub struct BoundS3Object {
    owner: Arc<LeaseBoundS3>,
    path: ObjectPath,
    revision: ObjectRevision,
}

/// An owned, purpose-budgeted Parquet random reader for one already-bound
/// object. Its only public behavior is the format-owned random-read trait.
pub struct BoundS3ParquetReader {
    operation: RemoteReadOperation,
    object: BoundS3Object,
}

impl BoundS3ParquetReader {
    pub async fn validate_current_revision(&self) -> Result<(), RemoteAccessError> {
        self.operation.validate_current_revision(&self.object).await
    }

    pub fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        self.operation.last_error_code()
    }

    pub fn successful_summary(&self) -> RemoteReadSummary {
        self.operation.successful_summary()
    }

    pub fn failed_summary(&self) -> RemoteReadSummary {
        self.operation.failed_summary()
    }
}

/// One Open-only, table-rooted Paimon object capture. The format module sees
/// only the returned OpenDAL Operator; bucket, endpoint, credentials, object
/// revisions, and operation ledgers stay inside this module.
#[derive(Clone)]
pub(crate) struct PaimonTableCapture {
    objects: Arc<PaimonTableObjectSet>,
    operation: RemoteReadOperation,
}

/// One transactional optional expansion of the Open-time object closure. It
/// shares the parent operation ledger, so discarded requests remain charged;
/// dropping the stage removes only observations introduced by that stage.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PaimonOptionalClosureStage {
    capture: PaimonTableCapture,
    stage_id: u64,
    resolved: bool,
}

/// A drained, validated optional closure stage that still owns rollback. Its
/// commit only moves already-retained path identities between native sets and
/// has no transport, policy, deadline, or allocation failure point.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PreparedPaimonOptionalClosureStage {
    capture: PaimonTableCapture,
    stage_id: u64,
    resolved: bool,
}

/// The exact object revisions admitted by one successful remote Paimon Open.
/// Unknown paths fail closed after `freeze`; later operations may only choose a
/// fresh purpose budget over these already-bound objects.
#[derive(Clone)]
pub(crate) struct PaimonTableClosure {
    objects: Arc<PaimonTableObjectSet>,
    optional_discarded: Option<RemoteAccessErrorCode>,
}

#[derive(Clone)]
pub(crate) struct HudiTableCapture {
    inner: PaimonTableCapture,
    store: Arc<HudiRemoteObjectStore>,
    listed_paths: Arc<[String]>,
    table_prefix: String,
    max_entries: usize,
}

#[derive(Clone)]
pub(crate) struct DeltaTableCapture {
    inner: PaimonTableCapture,
    store: Arc<DeltaRemoteObjectStore>,
    listed_paths: Arc<[String]>,
    table_prefix: String,
    max_entries: usize,
}

#[derive(Clone)]
pub(crate) struct IcebergTableCapture {
    inner: PaimonTableCapture,
    store: Arc<IcebergRemoteS3Store>,
    metadata_object: IcebergRemoteObject,
    metadata_bytes: Bytes,
    authorized_prefix: String,
}

#[derive(Clone)]
pub(crate) struct IcebergTableClosure {
    inner: PaimonTableClosure,
}

#[derive(Clone)]
pub(crate) struct DeltaTableClosure {
    inner: PaimonTableClosure,
    listed_paths: Arc<[String]>,
    table_prefix: String,
    max_entries: usize,
}

#[derive(Clone)]
enum DeltaRemoteStoreMode {
    Capture(PaimonTableCapture),
    Frozen {
        closure: PaimonTableClosure,
        operation: RemoteReadOperation,
    },
}

struct DeltaRemoteObjectStore {
    root: ObjectPath,
    listed: Arc<BTreeMap<ObjectPath, ObjectMeta>>,
    mode: Mutex<DeltaRemoteStoreMode>,
}

#[derive(Clone)]
enum IcebergRemoteStoreMode {
    Capture(PaimonTableCapture),
    Frozen {
        closure: PaimonTableClosure,
        operation: RemoteReadOperation,
    },
}

struct IcebergRemoteS3Store {
    scope: S3ObjectScope,
    mode: Mutex<IcebergRemoteStoreMode>,
}

#[derive(Clone)]
pub(crate) struct HudiTableClosure {
    scope: S3ObjectScope,
    table_prefix: String,
    source_name: String,
    source_path: String,
    records: Arc<[HudiFrozenRecord]>,
    listed_paths: Arc<[String]>,
    audit: PaimonClosureRetainedAudit,
    max_entries: usize,
}

#[derive(Clone)]
struct HudiFrozenRecord {
    relative_path: String,
    observation: HudiFrozenObservation,
}

#[derive(Clone)]
enum HudiFrozenObservation {
    Present {
        path: ObjectPath,
        revision: ObjectRevision,
    },
    Missing,
}

#[derive(Clone)]
enum HudiRemoteStoreMode {
    Capture(PaimonTableCapture),
    Frozen {
        records: Arc<[HudiFrozenRecord]>,
        operation: RemoteReadOperation,
    },
}

struct HudiRemoteObjectStore {
    root: ObjectPath,
    listed: Arc<BTreeMap<ObjectPath, ObjectMeta>>,
    mode: Mutex<HudiRemoteStoreMode>,
}

impl fmt::Debug for HudiTableCapture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HudiTableCapture([contained remote table])")
    }
}

impl fmt::Debug for DeltaTableCapture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeltaTableCapture([contained remote table])")
    }
}

impl fmt::Debug for IcebergTableCapture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("IcebergTableCapture([contained remote table])")
    }
}

impl fmt::Debug for IcebergTableClosure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("IcebergTableClosure([contained object revisions])")
    }
}

impl fmt::Debug for DeltaTableClosure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeltaTableClosure([contained object revisions])")
    }
}

impl fmt::Debug for DeltaRemoteObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeltaRemoteObjectStore([contained read-only])")
    }
}

impl fmt::Display for DeltaRemoteObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("prisena-delta-remote")
    }
}

impl fmt::Debug for IcebergRemoteS3Store {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("IcebergRemoteS3Store([contained read-only])")
    }
}

impl fmt::Debug for HudiTableClosure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HudiTableClosure([contained object revisions])")
    }
}

impl fmt::Debug for HudiRemoteObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HudiRemoteObjectStore([contained read-only])")
    }
}

impl fmt::Display for HudiRemoteObjectStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("prisena-hudi-remote")
    }
}

struct PaimonTableObjectSet {
    scope: Arc<LeaseBoundS3>,
    table_prefix: String,
    source_name: String,
    source_path: String,
    closure_budget: PaimonRemoteClosureBudget,
    optional_capture_deadline: Duration,
    final_validation_reserve: Duration,
    state: Mutex<PaimonTableObjectState>,
    #[cfg_attr(not(test), allow(dead_code))]
    next_optional_stage: AtomicU64,
    optional_stages: Mutex<BTreeMap<u64, PaimonOptionalStageState>>,
    optional_committed_paths: Mutex<BTreeSet<String>>,
    optional_stage_changed: Notify,
}

enum PaimonTableObjectState {
    Capturing(BTreeMap<String, PaimonCapturedObject>),
    Frozen(Arc<PaimonFrozenClosure>),
}

#[derive(Clone)]
enum PaimonCapturedObject {
    Present(BoundS3Object),
    Missing,
}

/// Exact, secret-free retained-resource vector for one frozen Paimon object
/// closure. Positive and negative observations are deliberately separate: an
/// absence is revision evidence and consumes retained representation even
/// though it can never become a readable object handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PaimonClosureRetainedAudit {
    pub(crate) positive_object_revisions: u64,
    pub(crate) negative_absence_observations: u64,
    pub(crate) members: u64,
    pub(crate) retained_bytes: u64,
}

/// The immutable lookup representation installed at freeze. Capture may use a
/// mutable map, but a published closure owns one sorted boxed record slice so
/// its fixed records and owned payloads can be remeasured without estimating
/// allocator-specific tree nodes.
struct PaimonFrozenClosure {
    records: Box<[PaimonFrozenClosureRecord]>,
    audit: PaimonClosureRetainedAudit,
}

struct PaimonFrozenClosureRecord {
    relative_path: Box<str>,
    observation: PaimonCapturedObject,
}

struct PaimonOptionalStageState {
    paths: BTreeSet<String>,
    in_flight: u64,
    accepting: bool,
    rollback_pending: bool,
    started: Duration,
    deadline_millis: u64,
    failure: Option<PaimonOptionalStageFailure>,
}

#[derive(Clone, Copy)]
struct PaimonOptionalStageFailure {
    code: RemoteAccessErrorCode,
    capacity: Option<PaimonOptionalCapacityFailure>,
}

impl PaimonOptionalStageFailure {
    fn into_error(self) -> RemoteAccessError {
        let error = RemoteAccessError::new(self.code);
        match self.capacity {
            Some(capacity) => error.with_optional_capacity(capacity),
            None => error,
        }
    }
}

struct PaimonOptionalReadGuard {
    objects: Arc<PaimonTableObjectSet>,
    stage_id: u64,
}

#[derive(Clone)]
enum PaimonOpendalMode {
    Capture {
        capture: PaimonTableCapture,
        operation: RemoteReadOperation,
        optional_stage: Option<u64>,
    },
    Frozen {
        closure: PaimonTableClosure,
        operation: RemoteReadOperation,
    },
}

struct PaimonOpendalService {
    mode: PaimonOpendalMode,
}

struct PaimonOpendalReader {
    mode: PaimonOpendalMode,
    relative_path: String,
}

impl fmt::Debug for PaimonTableCapture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaimonTableCapture([contained remote table])")
    }
}

impl fmt::Debug for PaimonTableClosure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaimonTableClosure([contained object revisions])")
    }
}

impl fmt::Debug for PaimonOpendalService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaimonOpendalService([read-only])")
    }
}

impl PaimonFrozenClosure {
    fn from_captured(
        captured: BTreeMap<String, PaimonCapturedObject>,
        owner: &PaimonTableObjectSet,
        budget: &PaimonRemoteClosureBudget,
    ) -> Result<Self, RemoteAccessError> {
        let mut records = Vec::with_capacity(captured.len());
        for (relative_path, observation) in captured {
            records.push(PaimonFrozenClosureRecord {
                relative_path: relative_path.into_boxed_str(),
                observation,
            });
        }
        let records = records.into_boxed_slice();
        let audit = Self::measure_records(owner, &records)?;
        validate_closure_audit(audit, budget)?;
        Ok(Self { records, audit })
    }

    fn remeasure(
        &self,
        owner: &PaimonTableObjectSet,
    ) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        Self::measure_records(owner, &self.records)
    }

    fn measure_records(
        owner: &PaimonTableObjectSet,
        records: &[PaimonFrozenClosureRecord],
    ) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        Self::measure_observations(
            owner,
            records.len(),
            records
                .iter()
                .map(|record| (record.relative_path.as_ref(), &record.observation)),
        )
    }

    fn measure_captured(
        owner: &PaimonTableObjectSet,
        captured: &BTreeMap<String, PaimonCapturedObject>,
    ) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        Self::measure_observations(
            owner,
            captured.len(),
            captured
                .iter()
                .map(|(relative_path, observation)| (relative_path.as_str(), observation)),
        )
    }

    fn measure_observations<'a>(
        owner: &PaimonTableObjectSet,
        member_count: usize,
        observations: impl Iterator<Item = (&'a str, &'a PaimonCapturedObject)>,
    ) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        let mut retained_bytes = u64::try_from(
            std::mem::size_of::<Self>()
                .checked_add(std::mem::size_of::<PaimonTableClosure>())
                .and_then(|value| value.checked_add(std::mem::size_of::<PaimonTableObjectSet>()))
                .and_then(|value| {
                    value.checked_add(
                        std::mem::size_of::<PaimonFrozenClosureRecord>()
                            .checked_mul(member_count)?,
                    )
                })
                .ok_or_else(|| {
                    RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit)
                })?,
        )
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?;
        retained_bytes = checked_closure_bytes(retained_bytes, owner.table_prefix.capacity())?;
        retained_bytes = checked_closure_bytes(retained_bytes, owner.source_name.capacity())?;
        retained_bytes = checked_closure_bytes(retained_bytes, owner.source_path.capacity())?;
        retained_bytes = retained_bytes
            .checked_add(owner.scope.lease.retained_binding_bytes())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?;

        let mut positive_object_revisions = 0_u64;
        let mut negative_absence_observations = 0_u64;
        for (relative_path, observation) in observations {
            retained_bytes = checked_closure_bytes(retained_bytes, relative_path.len())?;
            match observation {
                PaimonCapturedObject::Present(object) => {
                    positive_object_revisions =
                        positive_object_revisions.checked_add(1).ok_or_else(|| {
                            RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit)
                        })?;
                    retained_bytes = checked_closure_bytes(
                        retained_bytes,
                        object_retained_payload_bytes(object)?,
                    )?;
                }
                PaimonCapturedObject::Missing => {
                    negative_absence_observations = negative_absence_observations
                        .checked_add(1)
                        .ok_or_else(|| {
                            RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit)
                        })?;
                }
            }
        }
        let members = positive_object_revisions
            .checked_add(negative_absence_observations)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?;
        Ok(PaimonClosureRetainedAudit {
            positive_object_revisions,
            negative_absence_observations,
            members,
            retained_bytes,
        })
    }

    fn get(&self, relative_path: &str) -> Option<&PaimonCapturedObject> {
        self.records
            .binary_search_by(|record| record.relative_path.as_ref().cmp(relative_path))
            .ok()
            .map(|index| &self.records[index].observation)
    }

    fn iter(&self) -> impl Iterator<Item = (&str, &PaimonCapturedObject)> {
        self.records
            .iter()
            .map(|record| (record.relative_path.as_ref(), &record.observation))
    }

    fn values(&self) -> impl Iterator<Item = &PaimonCapturedObject> {
        self.records.iter().map(|record| &record.observation)
    }

    fn len(&self) -> usize {
        self.records.len()
    }
}

fn validate_closure_audit(
    audit: PaimonClosureRetainedAudit,
    budget: &PaimonRemoteClosureBudget,
) -> Result<(), RemoteAccessError> {
    for (axis, attempted, limit) in [
        (
            PaimonOptionalCapacityAxis::PositiveObjectRevisions,
            audit.positive_object_revisions,
            budget.positive_object_revisions,
        ),
        (
            PaimonOptionalCapacityAxis::NegativeAbsenceObservations,
            audit.negative_absence_observations,
            budget.negative_observations,
        ),
        (
            PaimonOptionalCapacityAxis::ClosureMembers,
            audit.members,
            budget.closure_members,
        ),
        (
            PaimonOptionalCapacityAxis::ClosureRetainedBytes,
            audit.retained_bytes,
            budget.retained_bytes,
        ),
    ] {
        if attempted > limit {
            return Err(
                RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit)
                    .with_optional_capacity(PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::RetainedClosure,
                        axis,
                        attempted,
                        limit,
                    }),
            );
        }
    }
    Ok(())
}

fn checked_closure_bytes(current: u64, added: usize) -> Result<u64, RemoteAccessError> {
    current
        .checked_add(
            u64::try_from(added)
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?,
        )
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))
}

fn object_retained_payload_bytes(object: &BoundS3Object) -> Result<usize, RemoteAccessError> {
    let mut bytes = object.path.as_ref().len();
    let revision_bytes = match &object.revision {
        ObjectRevision::VersionQualified { version, etag, .. } => {
            version.capacity().checked_add(etag.capacity())
        }
        ObjectRevision::EtagConditioned { etag, .. } => Some(etag.capacity()),
    }
    .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?;
    bytes = bytes
        .checked_add(revision_bytes)
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))?;
    Ok(bytes)
}

impl PaimonTableObjectSet {
    fn scope(&self) -> S3ObjectScope {
        S3ObjectScope {
            inner: Arc::clone(&self.scope),
        }
    }

    fn object_key(&self, relative_path: &str) -> Result<String, RemoteAccessError> {
        validate_paimon_relative_path(relative_path)?;
        if self.table_prefix.is_empty() {
            Ok(relative_path.to_owned())
        } else {
            let joined = format!("{}/{}", self.table_prefix, relative_path);
            if joined.len() > MAX_S3_KEY_BYTES {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::InvalidObjectKey,
                ));
            }
            Ok(joined)
        }
    }

    fn captured(
        &self,
        relative_path: &str,
    ) -> Result<Option<PaimonCapturedObject>, RemoteAccessError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        match &*state {
            PaimonTableObjectState::Capturing(objects) => Ok(objects.get(relative_path).cloned()),
            PaimonTableObjectState::Frozen(objects) => {
                Ok(Some(objects.get(relative_path).cloned().ok_or_else(
                    || RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey),
                )?))
            }
        }
    }

    fn promote_required_observation(&self, relative_path: &str) -> Result<(), RemoteAccessError> {
        let mut stages = self
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        for stage in stages.values_mut() {
            stage.paths.remove(relative_path);
        }
        self.optional_committed_paths
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .remove(relative_path);
        Ok(())
    }

    fn retain_observation(
        &self,
        relative_path: &str,
        observed: PaimonCapturedObject,
        optional_stage: Option<u64>,
    ) -> Result<PaimonCapturedObject, RemoteAccessError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        match &mut *state {
            PaimonTableObjectState::Capturing(objects) => {
                if let Some(existing) = objects.get(relative_path) {
                    if !paimon_captured_object_matches(existing, &observed) {
                        return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
                    }
                    if optional_stage.is_none() {
                        let mut stages = self
                            .optional_stages
                            .lock()
                            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
                        for stage in stages.values_mut() {
                            stage.paths.remove(relative_path);
                        }
                        self.optional_committed_paths
                            .lock()
                            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
                            .remove(relative_path);
                    }
                    return Ok(existing.clone());
                }
                objects.insert(relative_path.to_owned(), observed.clone());
                if let Some(stage_id) = optional_stage {
                    self.optional_stages
                        .lock()
                        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
                        .get_mut(&stage_id)
                        .ok_or_else(|| {
                            RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy)
                        })?
                        .paths
                        .insert(relative_path.to_owned());
                }
                Ok(observed)
            }
            PaimonTableObjectState::Frozen(objects) => objects
                .get(relative_path)
                .filter(|existing| paimon_captured_object_matches(existing, &observed))
                .cloned()
                .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey)),
        }
    }

    fn begin_optional_read(
        self: &Arc<Self>,
        stage_id: u64,
    ) -> Result<PaimonOptionalReadGuard, RemoteAccessError> {
        let mut stages = self
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let stage = stages
            .get_mut(&stage_id)
            .filter(|stage| stage.accepting)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let observed = duration_millis(self.scope.runtime.elapsed_since(stage.started));
        if observed >= stage.deadline_millis {
            return Err(
                RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired)
                    .with_optional_capacity(PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::HistorySubdeadline,
                        axis: PaimonOptionalCapacityAxis::HistorySubdeadlineMillis,
                        attempted: observed,
                        limit: stage.deadline_millis,
                    }),
            );
        }
        stage.in_flight = stage
            .in_flight
            .checked_add(1)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        Ok(PaimonOptionalReadGuard {
            objects: Arc::clone(self),
            stage_id,
        })
    }

    fn request_optional_rollback(&self, stage_id: u64) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Ok(mut stages) = self.optional_stages.lock() else {
            return;
        };
        let Some(stage) = stages.get_mut(&stage_id) else {
            return;
        };
        stage.accepting = false;
        stage.rollback_pending = true;
        if stage.in_flight != 0 {
            return;
        }
        let staged_paths = stages
            .remove(&stage_id)
            .expect("the rollback stage remains registered")
            .paths;
        if let PaimonTableObjectState::Capturing(objects) = &mut *state {
            for relative_path in staged_paths {
                objects.remove(&relative_path);
            }
        }
        drop(stages);
        drop(state);
        self.optional_stage_changed.notify_waiters();
    }

    fn finish_optional_read(&self, stage_id: u64) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Ok(mut stages) = self.optional_stages.lock() else {
            return;
        };
        let Some(stage) = stages.get_mut(&stage_id) else {
            return;
        };
        stage.in_flight = stage.in_flight.saturating_sub(1);
        if stage.in_flight == 0 && stage.rollback_pending {
            let staged_paths = stages
                .remove(&stage_id)
                .expect("the drained rollback stage remains registered")
                .paths;
            if let PaimonTableObjectState::Capturing(objects) = &mut *state {
                for relative_path in staged_paths {
                    objects.remove(&relative_path);
                }
            }
        }
        drop(stages);
        drop(state);
        self.optional_stage_changed.notify_waiters();
    }

    fn record_optional_failure(&self, stage_id: u64, error: &RemoteAccessError) {
        let Ok(mut stages) = self.optional_stages.lock() else {
            return;
        };
        let Some(stage) = stages.get_mut(&stage_id) else {
            return;
        };
        let candidate = PaimonOptionalStageFailure {
            code: error.code(),
            capacity: error.optional_capacity(),
        };
        let rank = |failure: PaimonOptionalStageFailure| match (failure.code, failure.capacity) {
            (RemoteAccessErrorCode::Canceled, _) => 0,
            (RemoteAccessErrorCode::OperationExpired, None) => 1,
            (_, None) => 2,
            (_, Some(_)) => 3,
        };
        if stage
            .failure
            .is_none_or(|existing| rank(candidate) < rank(existing))
        {
            stage.failure = Some(candidate);
        }
    }

    fn optional_failure(
        &self,
        stage_id: u64,
    ) -> Result<Option<PaimonOptionalStageFailure>, RemoteAccessError> {
        self.optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .get(&stage_id)
            .map(|stage| stage.failure)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))
    }

    fn validate_capturing_closure(&self) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let PaimonTableObjectState::Capturing(objects) = &*state else {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            ));
        };
        let audit = PaimonFrozenClosure::measure_captured(self, objects)?;
        validate_closure_audit(audit, &self.closure_budget)?;
        Ok(audit)
    }

    fn required_member_count(&self) -> Result<u64, RemoteAccessError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let PaimonTableObjectState::Capturing(objects) = &*state else {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            ));
        };
        let stages = self
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let committed = self
            .optional_committed_paths
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let optional = stages
            .values()
            .flat_map(|stage| stage.paths.iter())
            .chain(committed.iter())
            .collect::<BTreeSet<_>>();
        u64::try_from(
            objects
                .keys()
                .filter(|path| !optional.contains(path))
                .count(),
        )
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RetainedClosureLimit))
    }

    fn frozen_object(&self, relative_path: &str) -> Result<BoundS3Object, RemoteAccessError> {
        validate_paimon_relative_path(relative_path)?;
        let state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        match &*state {
            PaimonTableObjectState::Frozen(objects) => match objects.get(relative_path) {
                Some(PaimonCapturedObject::Present(object)) => Ok(object.clone()),
                Some(PaimonCapturedObject::Missing) => Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ObjectNotFound,
                )),
                None => Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::InvalidObjectKey,
                )),
            },
            PaimonTableObjectState::Capturing(_) => Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            )),
        }
    }

    fn frozen_objects(&self) -> Result<Arc<PaimonFrozenClosure>, RemoteAccessError> {
        let state = self
            .state
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        match &*state {
            PaimonTableObjectState::Frozen(objects) => Ok(Arc::clone(objects)),
            PaimonTableObjectState::Capturing(_) => Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            )),
        }
    }
}

impl Drop for PaimonOptionalReadGuard {
    fn drop(&mut self) {
        self.objects.finish_optional_read(self.stage_id);
    }
}

fn paimon_captured_object_matches(
    left: &PaimonCapturedObject,
    right: &PaimonCapturedObject,
) -> bool {
    match (left, right) {
        (PaimonCapturedObject::Missing, PaimonCapturedObject::Missing) => true,
        (PaimonCapturedObject::Present(left), PaimonCapturedObject::Present(right)) => {
            left.same_revision_as(right)
        }
        _ => false,
    }
}

impl PaimonTableCapture {
    pub(crate) fn operator(&self) -> OpendalOperator {
        paimon_operator(PaimonOpendalMode::Capture {
            capture: self.clone(),
            operation: self.operation.clone(),
            optional_stage: None,
        })
    }

    /// Resolves one manifest-selected non-Parquet child through the same
    /// required Open ledger without exposing arbitrary object access.
    pub(crate) async fn external_format_source(
        &self,
        relative_path: &str,
    ) -> Result<(BoundS3Object, RemoteReadOperation, String), RemoteAccessError> {
        let object = self
            .resolve_object(&self.operation, relative_path, None)
            .await?;
        let mount_relative_key = if self.objects.table_prefix.is_empty() {
            relative_path.to_owned()
        } else {
            format!(
                "{}/{}",
                self.objects.table_prefix.trim_end_matches('/'),
                relative_path
            )
        };
        Ok((object, self.operation.clone(), mount_relative_key))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn begin_optional_closure_stage(
        &self,
    ) -> Result<PaimonOptionalClosureStage, RemoteAccessError> {
        let (started, deadline_millis) = self.optional_stage_timing()?;
        self.ensure_final_freeze_reservation()?;
        let mut stages = self
            .objects
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        if !stages.is_empty() {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ConcurrencyLimit,
            ));
        }
        let stage_id = self
            .objects
            .next_optional_stage
            .fetch_add(1, Ordering::Relaxed)
            .checked_add(1)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?;
        stages.insert(
            stage_id,
            PaimonOptionalStageState {
                paths: BTreeSet::new(),
                in_flight: 0,
                accepting: true,
                rollback_pending: false,
                started,
                deadline_millis,
                failure: None,
            },
        );
        Ok(PaimonOptionalClosureStage {
            capture: self.clone(),
            stage_id,
            resolved: false,
        })
    }

    fn ensure_final_freeze_reservation(&self) -> Result<(), RemoteAccessError> {
        let members = self.objects.required_member_count()?;
        let logical_requests = members;
        let http_attempts = members
            .checked_mul(self.objects.scope.policy.attempts_per_request)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::AttemptLimit))?;
        let wire_body_bytes = http_attempts
            .checked_mul(self.objects.scope.policy.sanitized_error_body_bytes)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::WireByteLimit))?;
        let budget = &self.operation.budget;
        self.operation
            .reserve_final_freeze(FinalFreezeLedgerReservation {
                logical_requests,
                attempts: http_attempts,
                wire_bytes: wire_body_bytes,
            })?;
        let open_runtime = budget
            .open_capture_runtime
            .as_ref()
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let progress = open_runtime.progress();
        let remaining_millis = open_runtime
            .limits()
            .deadline_millis
            .saturating_sub(progress.elapsed_millis);
        if remaining_millis
            <= u64::try_from(self.objects.final_validation_reserve.as_millis()).unwrap_or(u64::MAX)
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::OperationExpired,
            ));
        }
        Ok(())
    }

    fn optional_stage_timing(&self) -> Result<(Duration, u64), RemoteAccessError> {
        self.operation.budget.check_cancellation()?;
        let open_runtime = self
            .operation
            .budget
            .open_capture_runtime
            .as_ref()
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let progress = open_runtime.progress();
        if progress.cancel_requested {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
        }
        if progress.deadline_exceeded
            || progress.elapsed_millis >= open_runtime.limits().deadline_millis
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::OperationExpired,
            ));
        }
        let remaining = open_runtime
            .limits()
            .deadline_millis
            .saturating_sub(progress.elapsed_millis);
        let reserve =
            u64::try_from(self.objects.final_validation_reserve.as_millis()).unwrap_or(u64::MAX);
        let available = remaining.saturating_sub(reserve);
        let configured =
            u64::try_from(self.objects.optional_capture_deadline.as_millis()).unwrap_or(u64::MAX);
        let deadline_millis = available.min(configured);
        if remaining <= reserve || deadline_millis == 0 {
            return Err(
                RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired)
                    .with_optional_capacity(PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::HistorySubdeadline,
                        axis: PaimonOptionalCapacityAxis::HistorySubdeadlineMillis,
                        attempted: 1,
                        limit: 0,
                    }),
            );
        }
        Ok((self.operation.budget.runtime.now(), deadline_millis))
    }

    fn check_optional_stage_deadline(&self, stage_id: u64) -> Result<(), RemoteAccessError> {
        self.operation.budget.check_cancellation()?;
        let open_runtime = self
            .operation
            .budget
            .open_capture_runtime
            .as_ref()
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let progress = open_runtime.progress();
        if progress.cancel_requested {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
        }
        if progress.deadline_exceeded
            || progress.elapsed_millis >= open_runtime.limits().deadline_millis
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::OperationExpired,
            ));
        }
        let (started, limit) = self
            .objects
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .get(&stage_id)
            .map(|stage| (stage.started, stage.deadline_millis))
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let observed = duration_millis(self.operation.budget.runtime.elapsed_since(started));
        if observed >= limit {
            return Err(
                RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired)
                    .with_optional_capacity(PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::HistorySubdeadline,
                        axis: PaimonOptionalCapacityAxis::HistorySubdeadlineMillis,
                        attempted: observed,
                        limit,
                    }),
            );
        }
        Ok(())
    }

    async fn validate_optional_stage(&self, stage_id: u64) -> Result<(), RemoteAccessError> {
        let paths = self
            .objects
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .get(&stage_id)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?
            .paths
            .clone();
        let observations = {
            let state = self
                .objects
                .state
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            let PaimonTableObjectState::Capturing(objects) = &*state else {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RevisionGuardUnavailable,
                ));
            };
            paths
                .iter()
                .map(|path| {
                    objects
                        .get(path)
                        .cloned()
                        .map(|observation| (path.clone(), observation))
                        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        let operation = self
            .operation
            .with_admission_class(RemoteReadAdmissionClass::Optional);
        for (relative_path, observation) in observations {
            match observation {
                PaimonCapturedObject::Present(object) => {
                    operation.validate_current_revision(&object).await?;
                }
                PaimonCapturedObject::Missing => {
                    let key = self.objects.object_key(&relative_path)?;
                    match operation.observe_inner(&key).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ObjectChanged,
                            ));
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn progress_handle(&self) -> RemoteReadProgressHandle {
        self.operation.progress_handle()
    }

    pub(crate) fn successful_summary(&self) -> RemoteReadSummary {
        self.operation.successful_summary()
    }

    pub(crate) fn failed_summary(&self) -> RemoteReadSummary {
        self.operation.failed_summary()
    }

    pub(crate) fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        self.operation.last_error_code()
    }

    pub(crate) fn source_name(&self) -> &str {
        &self.objects.source_name
    }

    pub(crate) fn source_path(&self) -> &str {
        &self.objects.source_path
    }

    async fn resolve_object(
        &self,
        operation: &RemoteReadOperation,
        relative_path: &str,
        optional_stage: Option<u64>,
    ) -> Result<BoundS3Object, RemoteAccessError> {
        if let Some(object) = self.objects.captured(relative_path)? {
            if optional_stage.is_none() {
                self.objects.promote_required_observation(relative_path)?;
            }
            return match object {
                PaimonCapturedObject::Present(object) => Ok(object),
                PaimonCapturedObject::Missing => Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ObjectNotFound,
                )),
            };
        }
        let key = self.objects.object_key(relative_path)?;
        match operation.observe_inner(&key).await {
            Ok(observed) => match self.objects.retain_observation(
                relative_path,
                PaimonCapturedObject::Present(observed),
                optional_stage,
            )? {
                PaimonCapturedObject::Present(object) => Ok(object),
                PaimonCapturedObject::Missing => {
                    Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))
                }
            },
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                self.objects.retain_observation(
                    relative_path,
                    PaimonCapturedObject::Missing,
                    optional_stage,
                )?;
                Err(error)
            }
            Err(error) => {
                operation.budget.record_error(error.code());
                Err(error)
            }
        }
    }

    pub(crate) async fn freeze(self) -> Result<PaimonTableClosure, RemoteAccessError> {
        if !self
            .objects
            .optional_stages
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .is_empty()
        {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        self.ensure_final_freeze_reservation()?;
        let mut captured = {
            let state = self
                .objects
                .state
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            match &*state {
                PaimonTableObjectState::Capturing(objects) if !objects.is_empty() => {
                    objects.clone()
                }
                PaimonTableObjectState::Capturing(_) => {
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::RevisionGuardUnavailable,
                    ));
                }
                PaimonTableObjectState::Frozen(_) => {
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::ProtocolViolation,
                    ));
                }
            }
        };
        let optional_committed = self
            .objects
            .optional_committed_paths
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .clone();
        // A committed optional section is part of the same frozen closure. It
        // consumes only the unreserved optional ledger allowance, but it must
        // still be revalidated at the final freeze boundary before required
        // validation consumes its protected reserve.
        let optional_operation = self
            .operation
            .with_admission_class(RemoteReadAdmissionClass::Optional);
        let mut optional_discarded = None;
        for relative_path in &optional_committed {
            let object = captured
                .get(relative_path)
                .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))?;
            match object {
                PaimonCapturedObject::Present(object) => {
                    if let Err(error) = optional_operation.validate_current_revision(object).await {
                        if matches!(
                            error.code(),
                            RemoteAccessErrorCode::Canceled
                                | RemoteAccessErrorCode::OperationExpired
                        ) {
                            return Err(error);
                        }
                        optional_discarded = Some(error.code());
                        break;
                    }
                }
                PaimonCapturedObject::Missing => {
                    let key = self.objects.object_key(relative_path)?;
                    match optional_operation.observe_inner(&key).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            optional_discarded = Some(RemoteAccessErrorCode::ObjectChanged);
                            break;
                        }
                        Err(error)
                            if matches!(
                                error.code(),
                                RemoteAccessErrorCode::Canceled
                                    | RemoteAccessErrorCode::OperationExpired
                            ) =>
                        {
                            return Err(error);
                        }
                        Err(error) => {
                            optional_discarded = Some(error.code());
                            break;
                        }
                    }
                }
            }
        }
        if optional_discarded.is_some() {
            for path in &optional_committed {
                captured.remove(path);
            }
            let mut state = self
                .objects
                .state
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            let PaimonTableObjectState::Capturing(objects) = &mut *state else {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ProtocolViolation,
                ));
            };
            for path in &optional_committed {
                objects.remove(path);
            }
        }
        let _required_freeze = self.operation.budget.begin_required_freeze()?;
        let required_operation = self
            .operation
            .with_admission_class(RemoteReadAdmissionClass::RequiredFreeze);
        for (relative_path, object) in &captured {
            if optional_committed.contains(relative_path) {
                continue;
            }
            match object {
                PaimonCapturedObject::Present(object) => {
                    required_operation.validate_current_revision(object).await?;
                }
                PaimonCapturedObject::Missing => {
                    let key = self.objects.object_key(relative_path)?;
                    match required_operation.observe_inner(&key).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ObjectChanged,
                            ));
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        self.objects
            .optional_committed_paths
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .clear();
        let frozen = Arc::new(PaimonFrozenClosure::from_captured(
            captured,
            &self.objects,
            &self.objects.closure_budget,
        )?);
        {
            let mut state = self
                .objects
                .state
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            let PaimonTableObjectState::Capturing(current) = &*state else {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ProtocolViolation,
                ));
            };
            if current.len() != frozen.len()
                || current.iter().any(|(path, object)| {
                    frozen
                        .get(path)
                        .is_none_or(|expected| !paimon_captured_object_matches(expected, object))
                })
            {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
            }
            *state = PaimonTableObjectState::Frozen(Arc::clone(&frozen));
        }
        Ok(PaimonTableClosure {
            objects: self.objects,
            optional_discarded,
        })
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl PaimonOptionalClosureStage {
    pub(crate) fn operator(&self) -> OpendalOperator {
        paimon_operator(PaimonOpendalMode::Capture {
            capture: self.capture.clone(),
            operation: self
                .capture
                .operation
                .with_admission_class(RemoteReadAdmissionClass::Optional),
            optional_stage: Some(self.stage_id),
        })
    }

    pub(crate) async fn prepare(
        mut self,
    ) -> Result<PreparedPaimonOptionalClosureStage, RemoteAccessError> {
        self.capture.check_optional_stage_deadline(self.stage_id)?;
        {
            let mut stages = self
                .capture
                .objects
                .optional_stages
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            let stage = stages
                .get_mut(&self.stage_id)
                .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
            stage.accepting = false;
        }
        loop {
            let changed = self.capture.objects.optional_stage_changed.notified();
            let drained = self
                .capture
                .objects
                .optional_stages
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
                .get(&self.stage_id)
                .is_some_and(|stage| stage.in_flight == 0);
            if drained {
                break;
            }
            changed.await;
        }
        if let Some(failure) = self.capture.objects.optional_failure(self.stage_id)? {
            self.capture
                .objects
                .request_optional_rollback(self.stage_id);
            self.resolved = true;
            return Err(failure.into_error());
        }
        self.capture.check_optional_stage_deadline(self.stage_id)?;
        if let Err(error) = self.capture.objects.validate_capturing_closure() {
            self.capture
                .objects
                .request_optional_rollback(self.stage_id);
            self.resolved = true;
            return Err(error);
        }
        if let Err(error) = self.capture.ensure_final_freeze_reservation() {
            self.capture
                .objects
                .request_optional_rollback(self.stage_id);
            self.resolved = true;
            return Err(error);
        }
        if let Err(error) = self.capture.validate_optional_stage(self.stage_id).await {
            self.capture
                .objects
                .request_optional_rollback(self.stage_id);
            self.resolved = true;
            return Err(error);
        }
        self.capture.check_optional_stage_deadline(self.stage_id)?;
        if let Err(error) = self.capture.ensure_final_freeze_reservation() {
            self.capture
                .objects
                .request_optional_rollback(self.stage_id);
            self.resolved = true;
            return Err(error);
        }
        self.resolved = true;
        Ok(PreparedPaimonOptionalClosureStage {
            capture: self.capture.clone(),
            stage_id: self.stage_id,
            resolved: false,
        })
    }

    pub(crate) async fn commit(self) -> Result<(), RemoteAccessError> {
        self.prepare().await?.commit();
        Ok(())
    }
}

impl Drop for PaimonOptionalClosureStage {
    fn drop(&mut self) {
        if self.resolved {
            return;
        }
        self.capture
            .objects
            .request_optional_rollback(self.stage_id);
    }
}

#[cfg_attr(not(test), allow(dead_code))]
impl PreparedPaimonOptionalClosureStage {
    pub(crate) fn commit(mut self) {
        let mut stages = self
            .capture
            .objects
            .optional_stages
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut committed = self
            .capture
            .objects
            .optional_committed_paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let stage = stages
            .remove(&self.stage_id)
            .expect("a prepared optional closure stage remains registered");
        assert!(
            !stage.accepting && stage.in_flight == 0 && !stage.rollback_pending,
            "prepare establishes the infallible optional closure commit state"
        );
        committed.extend(stage.paths);
        self.resolved = true;
        drop(committed);
        drop(stages);
        self.capture.objects.optional_stage_changed.notify_waiters();
    }
}

impl Drop for PreparedPaimonOptionalClosureStage {
    fn drop(&mut self) {
        if self.resolved {
            return;
        }
        self.capture
            .objects
            .request_optional_rollback(self.stage_id);
    }
}

impl PaimonTableClosure {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn optional_discarded(&self) -> Option<RemoteAccessErrorCode> {
        self.optional_discarded
    }

    #[cfg(test)]
    pub(crate) fn operator(
        &self,
        purpose: RemoteReadPurpose,
    ) -> Result<OpendalOperator, RemoteAccessError> {
        self.operator_with_operation(purpose, None)
            .map(|(operator, _)| operator)
    }

    pub(crate) fn operator_with_operation(
        &self,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> Result<(OpendalOperator, RemoteReadOperation), RemoteAccessError> {
        if !matches!(
            purpose,
            RemoteReadPurpose::LiveRead | RemoteReadPurpose::Query
        ) {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        let scope = self.objects.scope();
        let operation = match cancellation {
            Some(cancellation) => scope.begin_read_inner(purpose, Some(cancellation)),
            None => scope.begin_read(purpose),
        };
        let operator = paimon_operator(PaimonOpendalMode::Frozen {
            closure: self.clone(),
            operation: operation.clone(),
        });
        Ok((operator, operation))
    }

    pub(crate) fn parquet_reader_with_cancellation(
        &self,
        relative_path: &str,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> Result<BoundS3ParquetReader, RemoteAccessError> {
        if !matches!(
            purpose,
            RemoteReadPurpose::LiveRead | RemoteReadPurpose::Query
        ) {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        let object = self.objects.frozen_object(relative_path)?;
        let scope = self.objects.scope();
        let operation = match cancellation {
            Some(cancellation) => scope.begin_read_inner(purpose, Some(cancellation)),
            None => scope.begin_read(purpose),
        };
        operation.parquet_reader(&object)
    }

    pub(crate) async fn validate_all_with_operation(
        &self,
        operation: &RemoteReadOperation,
    ) -> Result<(), RemoteAccessError> {
        if !Arc::ptr_eq(&self.objects.scope, &operation.scope) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        for object in self.objects.frozen_objects()?.values() {
            if let PaimonCapturedObject::Present(object) = object {
                operation.validate_current_revision(object).await?;
            }
        }
        Ok(())
    }

    pub(crate) fn retained_audit(&self) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        let frozen = self.objects.frozen_objects()?;
        let measured = frozen.remeasure(&self.objects)?;
        if measured != frozen.audit {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ProtocolViolation,
            ));
        }
        validate_closure_audit(measured, &self.objects.closure_budget)?;
        Ok(measured)
    }

    pub(crate) fn scope(&self) -> S3ObjectScope {
        self.objects.scope()
    }

    pub(crate) fn bound_object(
        &self,
        relative_path: &str,
    ) -> Result<BoundS3Object, RemoteAccessError> {
        self.objects.frozen_object(relative_path)
    }

    pub(crate) fn source_access_projection(
        &self,
        target_revision_id: String,
    ) -> Result<RemoteSourceAccessProjection, RemoteAccessError> {
        let objects = self.objects.frozen_objects()?;
        let mut digest = Sha256::new();
        let mut present = 0_u64;
        let mut etag_conditioned = false;
        for (relative_path, object) in objects.iter() {
            digest.update(relative_path.as_bytes());
            digest.update([0]);
            match object {
                PaimonCapturedObject::Present(object) => {
                    present = present.saturating_add(1);
                    etag_conditioned |= matches!(
                        object.revision_guarantee(),
                        ObjectRevisionGuarantee::EtagConditioned
                    );
                    digest.update(object.revision.fingerprint().as_bytes());
                }
                PaimonCapturedObject::Missing => digest.update(b"missing"),
            }
            digest.update([0xff]);
        }
        if present == 0 {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            ));
        }
        let digest = digest.finalize();
        let mut suffix = String::with_capacity(12);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in &digest[..6] {
            suffix.push(HEX[usize::from(byte >> 4)] as char);
            suffix.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        let (guard_strength, label) = if etag_conditioned {
            (ObjectRevisionGuarantee::EtagConditioned, "etag")
        } else {
            (ObjectRevisionGuarantee::VersionQualified, "version")
        };
        Ok(RemoteSourceAccessProjection {
            connection_id: self.objects.scope.connection_id.clone(),
            connection_name: self.objects.scope.connection_display_name.clone(),
            connection_revision: self.objects.scope.connection_revision.clone(),
            transport: self.objects.scope.transport,
            guard_strength,
            revision_fingerprint: format!("{label}·{suffix}"),
            http_warning: self.objects.scope.transport == TransportSecurity::HttpCleartext,
            target_revision_id,
        })
    }
}

impl HudiTableCapture {
    pub(crate) fn object_store(&self) -> Arc<dyn object_store::ObjectStore> {
        self.store.clone()
    }

    pub(crate) fn progress_handle(&self) -> RemoteReadProgressHandle {
        self.inner.progress_handle()
    }

    pub(crate) fn successful_summary(&self) -> RemoteReadSummary {
        self.inner.successful_summary()
    }

    pub(crate) fn failed_summary(&self) -> RemoteReadSummary {
        self.inner.failed_summary()
    }

    pub(crate) fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        self.inner.last_error_code()
    }

    pub(crate) async fn freeze(self) -> Result<HudiTableClosure, RemoteAccessError> {
        let current_paths = self
            .inner
            .objects
            .scope()
            .list_hudi_table_paths(&self.table_prefix, self.max_entries)
            .await?;
        if current_paths.as_slice() != self.listed_paths.as_ref() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
        }
        let closure = self.inner.freeze().await?;
        let frozen = closure.objects.frozen_objects()?;
        let records = frozen
            .records
            .iter()
            .map(|record| HudiFrozenRecord {
                relative_path: record.relative_path.to_string(),
                observation: match &record.observation {
                    PaimonCapturedObject::Present(object) => HudiFrozenObservation::Present {
                        path: object.path.clone(),
                        revision: object.revision.clone(),
                    },
                    PaimonCapturedObject::Missing => HudiFrozenObservation::Missing,
                },
            })
            .collect::<Vec<_>>();
        let records: Arc<[HudiFrozenRecord]> = records.into();
        let scope = closure.objects.scope();
        let operation = scope.begin_read(RemoteReadPurpose::LiveRead);
        *self
            .store
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))? =
            HudiRemoteStoreMode::Frozen {
                records: Arc::clone(&records),
                operation,
            };
        Ok(HudiTableClosure {
            scope,
            table_prefix: self.table_prefix,
            source_name: closure.objects.source_name.clone(),
            source_path: closure.objects.source_path.clone(),
            records,
            listed_paths: self.listed_paths,
            audit: frozen.audit,
            max_entries: self.max_entries,
        })
    }
}

impl DeltaTableCapture {
    pub(crate) fn object_store(&self) -> Arc<dyn object_store::ObjectStore> {
        self.store.clone()
    }

    pub(crate) fn progress_handle(&self) -> RemoteReadProgressHandle {
        self.inner.progress_handle()
    }

    pub(crate) fn successful_summary(&self) -> RemoteReadSummary {
        self.inner.successful_summary()
    }

    pub(crate) fn failed_summary(&self) -> RemoteReadSummary {
        self.inner.failed_summary()
    }

    pub(crate) fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        self.inner.last_error_code()
    }

    pub(crate) async fn freeze(self) -> Result<DeltaTableClosure, RemoteAccessError> {
        let current_paths = self
            .inner
            .objects
            .scope()
            .list_delta_log_paths(&self.table_prefix, self.max_entries)
            .await?;
        if current_paths.as_slice() != self.listed_paths.as_ref() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
        }
        let open_operation = self.inner.operation.clone();
        let closure = self.inner.freeze().await?;
        *self
            .store
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))? =
            DeltaRemoteStoreMode::Frozen {
                closure: closure.clone(),
                operation: open_operation,
            };
        Ok(DeltaTableClosure {
            inner: closure,
            listed_paths: self.listed_paths,
            table_prefix: self.table_prefix,
            max_entries: self.max_entries,
        })
    }
}

impl DeltaTableClosure {
    pub(crate) fn scope(&self) -> S3ObjectScope {
        self.inner.scope()
    }

    pub(crate) fn source_name(&self) -> &str {
        &self.inner.objects.source_name
    }

    pub(crate) fn source_path(&self) -> &str {
        &self.inner.objects.source_path
    }

    pub(crate) fn retained_audit(&self) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        self.inner.retained_audit()
    }

    pub(crate) fn source_access_projection(
        &self,
        target_revision_id: String,
    ) -> Result<RemoteSourceAccessProjection, RemoteAccessError> {
        self.inner.source_access_projection(target_revision_id)
    }

    pub(crate) async fn object_store_with_scope(
        &self,
        scope: &S3ObjectScope,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> Result<(Arc<dyn object_store::ObjectStore>, RemoteReadOperation), RemoteAccessError> {
        if !self.scope().same_binding(scope)
            || !matches!(
                purpose,
                RemoteReadPurpose::Query | RemoteReadPurpose::LiveRead
            )
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let operation = match cancellation {
            Some(cancellation) => scope.begin_read_inner(purpose, Some(cancellation)),
            None => scope.begin_read(purpose),
        };
        self.validate_with_operation(&operation).await?;
        let root = ObjectPath::from("table");
        let mut listed = BTreeMap::new();
        for relative_path in self.listed_paths.iter() {
            let object = self.inner.bound_object(relative_path)?;
            let rebound = BoundS3Object {
                owner: Arc::clone(&operation.scope),
                path: object.path,
                revision: object.revision,
            };
            let location = ObjectPath::parse(format!("table/{relative_path}"))
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
            listed.insert(location.clone(), hudi_object_meta(location, &rebound));
        }
        let store = Arc::new(DeltaRemoteObjectStore {
            root,
            listed: Arc::new(listed),
            mode: Mutex::new(DeltaRemoteStoreMode::Frozen {
                closure: self.inner.clone(),
                operation: operation.clone(),
            }),
        });
        Ok((store, operation))
    }

    pub(crate) async fn validate_with_operation(
        &self,
        operation: &RemoteReadOperation,
    ) -> Result<(), RemoteAccessError> {
        let operation_scope = S3ObjectScope {
            inner: Arc::clone(&operation.scope),
        };
        if !self.scope().same_binding(&operation_scope) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let current_paths = operation_scope
            .list_delta_log_paths(&self.table_prefix, self.max_entries)
            .await?;
        if current_paths.as_slice() != self.listed_paths.as_ref() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
        }
        let frozen = self.inner.objects.frozen_objects()?;
        for (relative_path, observation) in frozen.iter() {
            match observation {
                PaimonCapturedObject::Present(object) => {
                    operation
                        .validate_current_revision(&BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: object.path.clone(),
                            revision: object.revision.clone(),
                        })
                        .await?;
                }
                PaimonCapturedObject::Missing => {
                    let key = self.inner.objects.object_key(relative_path)?;
                    match operation.observe_inner(&key).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ObjectChanged,
                            ));
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn bound_object(
        &self,
        relative_path: &str,
    ) -> Result<BoundS3Object, RemoteAccessError> {
        self.inner.bound_object(relative_path)
    }

    pub(crate) fn mount_relative_key(&self, relative_path: &str) -> String {
        if self.table_prefix.is_empty() {
            relative_path.to_owned()
        } else {
            format!("{}/{}", self.table_prefix, relative_path)
        }
    }

    pub(crate) fn parquet_reader_with_cancellation(
        &self,
        relative_path: &str,
        purpose: RemoteReadPurpose,
        cancellation: RemoteReadCancellation,
    ) -> Result<BoundS3ParquetReader, RemoteAccessError> {
        let object = self.bound_object(relative_path)?;
        Ok(BoundS3ParquetReader {
            operation: self.scope().begin_read_inner(purpose, Some(cancellation)),
            object,
        })
    }
}

impl IcebergTableCapture {
    pub(crate) fn remote_store(&self) -> Arc<dyn IcebergRemoteStore> {
        self.store.clone()
    }

    pub(crate) fn metadata_object(&self) -> IcebergRemoteObject {
        self.metadata_object.clone()
    }

    pub(crate) fn metadata_bytes(&self) -> Bytes {
        self.metadata_bytes.clone()
    }

    pub(crate) fn authorized_prefix(&self) -> &str {
        &self.authorized_prefix
    }

    pub(crate) fn progress_handle(&self) -> RemoteReadProgressHandle {
        self.inner.progress_handle()
    }

    pub(crate) fn successful_summary(&self) -> RemoteReadSummary {
        self.inner.successful_summary()
    }

    pub(crate) fn failed_summary(&self) -> RemoteReadSummary {
        self.inner.failed_summary()
    }

    pub(crate) fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        self.inner.operation.last_error_code()
    }

    pub(crate) async fn freeze(self) -> Result<IcebergTableClosure, RemoteAccessError> {
        let open_operation = self.inner.operation.clone();
        let closure = self.inner.freeze().await?;
        *self
            .store
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))? =
            IcebergRemoteStoreMode::Frozen {
                closure: closure.clone(),
                operation: open_operation,
            };
        Ok(IcebergTableClosure { inner: closure })
    }
}

impl IcebergTableClosure {
    pub(crate) fn scope(&self) -> S3ObjectScope {
        self.inner.scope()
    }

    pub(crate) fn retained_audit(&self) -> Result<PaimonClosureRetainedAudit, RemoteAccessError> {
        self.inner.retained_audit()
    }

    pub(crate) fn source_access_projection(
        &self,
        target_revision_id: String,
    ) -> Result<RemoteSourceAccessProjection, RemoteAccessError> {
        self.inner.source_access_projection(target_revision_id)
    }

    pub(crate) async fn store_with_scope(
        &self,
        scope: &S3ObjectScope,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> Result<(Arc<dyn IcebergRemoteStore>, RemoteReadOperation), RemoteAccessError> {
        if !self.scope().same_binding(scope)
            || !matches!(
                purpose,
                RemoteReadPurpose::Query | RemoteReadPurpose::LiveRead
            )
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let operation = match cancellation {
            Some(cancellation) => scope.begin_read_inner(purpose, Some(cancellation)),
            None => scope.begin_read(purpose),
        };
        self.validate_with_operation(&operation).await?;
        let store = Arc::new(IcebergRemoteS3Store {
            scope: scope.clone(),
            mode: Mutex::new(IcebergRemoteStoreMode::Frozen {
                closure: self.inner.clone(),
                operation: operation.clone(),
            }),
        });
        Ok((store, operation))
    }

    pub(crate) async fn validate_with_operation(
        &self,
        operation: &RemoteReadOperation,
    ) -> Result<(), RemoteAccessError> {
        if !self.scope().same_binding(&S3ObjectScope {
            inner: Arc::clone(&operation.scope),
        }) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let frozen = self.inner.objects.frozen_objects()?;
        for (relative_path, observation) in frozen.iter() {
            match observation {
                PaimonCapturedObject::Present(object) => {
                    operation
                        .validate_current_revision(&BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: object.path.clone(),
                            revision: object.revision.clone(),
                        })
                        .await?;
                }
                PaimonCapturedObject::Missing => {
                    match operation.observe_inner(relative_path).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ObjectChanged,
                            ));
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn bound_object_for_location(
        &self,
        location: &str,
    ) -> Result<(String, BoundS3Object), RemoteAccessError> {
        let relative = iceberg_location_relative(&self.scope(), location)?;
        let object = self.inner.bound_object(&relative)?;
        Ok((relative, object))
    }

    pub(crate) fn parquet_reader_with_cancellation(
        &self,
        location: &str,
        purpose: RemoteReadPurpose,
        cancellation: RemoteReadCancellation,
    ) -> Result<BoundS3ParquetReader, RemoteAccessError> {
        let (_, object) = self.bound_object_for_location(location)?;
        Ok(object.parquet_reader_with_cancellation(purpose, cancellation))
    }
}

impl HudiTableClosure {
    pub(crate) fn scope(&self) -> S3ObjectScope {
        self.scope.clone()
    }

    pub(crate) fn source_name(&self) -> &str {
        &self.source_name
    }

    pub(crate) fn source_path(&self) -> &str {
        &self.source_path
    }

    pub(crate) fn retained_audit(&self) -> PaimonClosureRetainedAudit {
        self.audit
    }

    pub(crate) fn source_access_projection(
        &self,
        target_revision_id: String,
    ) -> Result<RemoteSourceAccessProjection, RemoteAccessError> {
        let mut digest = Sha256::new();
        let mut etag_conditioned = false;
        for record in self.records.iter() {
            digest.update(record.relative_path.as_bytes());
            digest.update([0]);
            match &record.observation {
                HudiFrozenObservation::Present { revision, .. } => {
                    etag_conditioned |= matches!(revision, ObjectRevision::EtagConditioned { .. });
                    digest.update(revision.fingerprint().as_bytes());
                }
                HudiFrozenObservation::Missing => digest.update(b"missing"),
            }
            digest.update([0xff]);
        }
        let digest = digest.finalize();
        let suffix = digest[..6]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let (guard_strength, label) = if etag_conditioned {
            (ObjectRevisionGuarantee::EtagConditioned, "etag")
        } else {
            (ObjectRevisionGuarantee::VersionQualified, "version")
        };
        Ok(RemoteSourceAccessProjection {
            connection_id: self.scope.inner.connection_id.clone(),
            connection_name: self.scope.inner.connection_display_name.clone(),
            connection_revision: self.scope.inner.connection_revision.clone(),
            transport: self.scope.inner.transport,
            guard_strength,
            revision_fingerprint: format!("{label}·{suffix}"),
            http_warning: self.scope.inner.transport == TransportSecurity::HttpCleartext,
            target_revision_id,
        })
    }

    pub(crate) async fn object_store_with_scope(
        &self,
        scope: &S3ObjectScope,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> Result<(Arc<dyn object_store::ObjectStore>, RemoteReadOperation), RemoteAccessError> {
        if !self.scope.same_binding(scope)
            || !matches!(
                purpose,
                RemoteReadPurpose::Query | RemoteReadPurpose::LiveRead
            )
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let operation = match cancellation {
            Some(cancellation) => scope.begin_read_inner(purpose, Some(cancellation)),
            None => scope.begin_read(purpose),
        };
        self.validate_with_operation(&operation).await?;
        let root = ObjectPath::from("table");
        let mut listed = BTreeMap::new();
        for record in self.records.iter() {
            let HudiFrozenObservation::Present { path, revision } = &record.observation else {
                continue;
            };
            let object = BoundS3Object {
                owner: Arc::clone(&operation.scope),
                path: path.clone(),
                revision: revision.clone(),
            };
            let location = ObjectPath::parse(format!("table/{}", record.relative_path))
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
            listed.insert(location.clone(), hudi_object_meta(location, &object));
        }
        let store = Arc::new(HudiRemoteObjectStore {
            root,
            listed: Arc::new(listed),
            mode: Mutex::new(HudiRemoteStoreMode::Frozen {
                records: Arc::clone(&self.records),
                operation: operation.clone(),
            }),
        });
        Ok((store, operation))
    }

    pub(crate) async fn validate_with_operation(
        &self,
        operation: &RemoteReadOperation,
    ) -> Result<(), RemoteAccessError> {
        if !Arc::ptr_eq(&operation.scope, &self.scope.inner)
            && !self.scope.same_binding(&S3ObjectScope {
                inner: Arc::clone(&operation.scope),
            })
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let current_scope = S3ObjectScope {
            inner: Arc::clone(&operation.scope),
        };
        let current_paths = current_scope
            .list_hudi_table_paths(&self.table_prefix, self.max_entries)
            .await?;
        if current_paths.as_slice() != self.listed_paths.as_ref() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
        }
        for record in self.records.iter() {
            let relative_key = if self.table_prefix.is_empty() {
                record.relative_path.clone()
            } else {
                format!("{}/{}", self.table_prefix, record.relative_path)
            };
            match &record.observation {
                HudiFrozenObservation::Present { path, revision } => {
                    operation
                        .validate_current_revision(&BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: path.clone(),
                            revision: revision.clone(),
                        })
                        .await?;
                }
                HudiFrozenObservation::Missing => {
                    match operation.observe_inner(&relative_key).await {
                        Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                        Ok(_) => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ObjectChanged,
                            ));
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn bound_object(
        &self,
        relative_path: &str,
    ) -> Result<BoundS3Object, RemoteAccessError> {
        let record = self
            .records
            .iter()
            .find(|record| record.relative_path == relative_path)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
        match &record.observation {
            HudiFrozenObservation::Present { path, revision } => Ok(BoundS3Object {
                owner: Arc::clone(&self.scope.inner),
                path: path.clone(),
                revision: revision.clone(),
            }),
            HudiFrozenObservation::Missing => Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ObjectNotFound,
            )),
        }
    }

    pub(crate) fn mount_relative_key(&self, relative_path: &str) -> String {
        if self.table_prefix.is_empty() {
            relative_path.to_owned()
        } else {
            format!("{}/{}", self.table_prefix, relative_path)
        }
    }

    pub(crate) fn parquet_reader_with_cancellation(
        &self,
        relative_path: &str,
        purpose: RemoteReadPurpose,
        cancellation: RemoteReadCancellation,
    ) -> Result<BoundS3ParquetReader, RemoteAccessError> {
        let object = self.bound_object(relative_path)?;
        Ok(BoundS3ParquetReader {
            operation: self.scope.begin_read_inner(purpose, Some(cancellation)),
            object,
        })
    }
}

impl PaimonOpendalMode {
    async fn resolve_object(
        &self,
        relative_path: &str,
    ) -> Result<BoundS3Object, RemoteAccessError> {
        match self {
            Self::Capture {
                capture,
                operation,
                optional_stage,
            } => {
                let _guard = optional_stage
                    .map(|stage_id| capture.objects.begin_optional_read(stage_id))
                    .transpose()?;
                let result = capture
                    .resolve_object(operation, relative_path, *optional_stage)
                    .await;
                if let (Some(stage_id), Err(error)) = (optional_stage, &result)
                    && error.code() != RemoteAccessErrorCode::ObjectNotFound
                {
                    capture.objects.record_optional_failure(*stage_id, error);
                }
                result
            }
            Self::Frozen { closure, .. } => closure.objects.frozen_object(relative_path),
        }
    }

    fn operation(&self) -> &RemoteReadOperation {
        match self {
            Self::Capture { operation, .. } => operation,
            Self::Frozen { operation, .. } => operation,
        }
    }
}

fn paimon_operator(mode: PaimonOpendalMode) -> OpendalOperator {
    let service = Arc::new(PaimonOpendalService { mode }) as OpendalServicer;
    OpendalOperator::from_parts(OpendalOperationContext::default(), service)
}

fn validate_paimon_relative_path(path: &str) -> Result<(), RemoteAccessError> {
    if path.is_empty()
        || path.len() > MAX_S3_KEY_BYTES
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains("//")
        || path.contains("://")
        || path.contains(['\\', '%', '?', '#'])
        || path
            .chars()
            .any(|character| character <= '\u{001f}' || character == '\u{007f}')
        || path
            .split('/')
            .any(|segment| segment.is_empty() || matches!(segment, "." | ".."))
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    Ok(())
}

fn is_delta_json_commit(path: &str) -> bool {
    let Some(name) = path.strip_prefix("_delta_log/") else {
        return false;
    };
    let Some(version) = name.strip_suffix(".json") else {
        return false;
    };
    version.len() == 20 && version.bytes().all(|byte| byte.is_ascii_digit())
}

fn paimon_opendal_error(error: RemoteAccessError) -> OpendalError {
    let kind = match error.code() {
        RemoteAccessErrorCode::ObjectNotFound | RemoteAccessErrorCode::ObjectVersionUnavailable => {
            OpendalErrorKind::NotFound
        }
        RemoteAccessErrorCode::PermissionDenied | RemoteAccessErrorCode::AuthenticationFailed => {
            OpendalErrorKind::PermissionDenied
        }
        RemoteAccessErrorCode::ObjectChanged
        | RemoteAccessErrorCode::RevisionGuardUnavailable
        | RemoteAccessErrorCode::RevisionGuardUnsupported => OpendalErrorKind::ConditionNotMatch,
        RemoteAccessErrorCode::InvalidRange
        | RemoteAccessErrorCode::RangeTooLarge
        | RemoteAccessErrorCode::RangeUnsupported => OpendalErrorKind::RangeNotSatisfied,
        RemoteAccessErrorCode::LogicalRequestLimit
        | RemoteAccessErrorCode::AttemptLimit
        | RemoteAccessErrorCode::SourceByteLimit
        | RemoteAccessErrorCode::WireByteLimit
        | RemoteAccessErrorCode::UniqueObjectLimit
        | RemoteAccessErrorCode::RetainedClosureLimit
        | RemoteAccessErrorCode::ConcurrencyLimit => OpendalErrorKind::RateLimited,
        _ => OpendalErrorKind::Unexpected,
    };
    OpendalError::new(
        kind,
        format!("contained remote Paimon read failed ({:?})", error.code()),
    )
    .with_operation("prisena_paimon_read")
    .set_permanent()
}

fn paimon_read_only_error(operation: &'static str) -> OpendalError {
    OpendalError::new(
        OpendalErrorKind::Unsupported,
        "the remote Paimon capability is read-only",
    )
    .with_operation(operation)
    .set_permanent()
}

fn paimon_metadata(object: &BoundS3Object) -> OpendalMetadata {
    let mut metadata =
        OpendalMetadata::new(OpendalEntryMode::FILE).with_content_length(object.len());
    let modified = object.revision.last_modified();
    if let Ok(timestamp) = OpendalTimestamp::new(
        modified.timestamp(),
        i32::try_from(modified.timestamp_subsec_nanos()).unwrap_or(i32::MAX),
    ) {
        metadata = metadata.with_last_modified(timestamp);
    }
    metadata
}

impl OpendalService for PaimonOpendalService {
    type Reader = PaimonOpendalReader;
    type Writer = ();
    type Lister = ();
    type Deleter = ();
    type Copier = ();

    fn info(&self) -> OpendalServiceInfo {
        OpendalServiceInfo::new("prisena-paimon", "/", "contained-table")
    }

    fn capability(&self) -> OpendalCapability {
        OpendalCapability {
            stat: true,
            read: true,
            read_with_suffix: true,
            ..OpendalCapability::default()
        }
    }

    async fn create_dir(
        &self,
        _: &OpendalOperationContext,
        _: &str,
        _: OpCreateDir,
    ) -> OpendalResult<RpCreateDir> {
        Err(paimon_read_only_error("create_dir"))
    }

    async fn stat(
        &self,
        _: &OpendalOperationContext,
        path: &str,
        _: OpStat,
    ) -> OpendalResult<RpStat> {
        validate_paimon_relative_path(path).map_err(paimon_opendal_error)?;
        let object = self
            .mode
            .resolve_object(path)
            .await
            .map_err(paimon_opendal_error)?;
        Ok(RpStat::new(paimon_metadata(&object)))
    }

    fn read(
        &self,
        _: &OpendalOperationContext,
        path: &str,
        _: OpRead,
    ) -> OpendalResult<Self::Reader> {
        validate_paimon_relative_path(path).map_err(paimon_opendal_error)?;
        Ok(PaimonOpendalReader {
            mode: self.mode.clone(),
            relative_path: path.to_owned(),
        })
    }

    fn write(
        &self,
        _: &OpendalOperationContext,
        _: &str,
        _: OpWrite,
    ) -> OpendalResult<Self::Writer> {
        Err(paimon_read_only_error("write"))
    }

    fn delete(&self, _: &OpendalOperationContext) -> OpendalResult<Self::Deleter> {
        Err(paimon_read_only_error("delete"))
    }

    fn list(&self, _: &OpendalOperationContext, _: &str, _: OpList) -> OpendalResult<Self::Lister> {
        Err(paimon_read_only_error("list"))
    }

    fn copy(
        &self,
        _: &OpendalOperationContext,
        _: &str,
        _: &str,
        _: OpCopy,
        _: OpCopier,
    ) -> OpendalResult<Self::Copier> {
        Err(paimon_read_only_error("copy"))
    }

    async fn rename(
        &self,
        _: &OpendalOperationContext,
        _: &str,
        _: &str,
        _: OpRename,
    ) -> OpendalResult<RpRename> {
        Err(paimon_read_only_error("rename"))
    }

    async fn presign(
        &self,
        _: &OpendalOperationContext,
        _: &str,
        _: OpPresign,
    ) -> OpendalResult<RpPresign> {
        Err(paimon_read_only_error("presign"))
    }
}

impl oio::Read for PaimonOpendalReader {
    async fn open(
        &self,
        range: OpendalBytesRange,
    ) -> OpendalResult<(RpRead, Box<dyn oio::ReadStreamDyn>)> {
        let (reply, buffer) = self.read(range).await?;
        Ok((reply, Box::new(buffer)))
    }

    async fn read(&self, range: OpendalBytesRange) -> OpendalResult<(RpRead, OpendalBuffer)> {
        let object = self
            .mode
            .resolve_object(&self.relative_path)
            .await
            .map_err(paimon_opendal_error)?;
        let content_length = usize::try_from(object.len()).map_err(|_| {
            OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "remote object length exceeds this platform",
            )
            .with_operation("prisena_paimon_read")
            .set_permanent()
        })?;
        let selected = range.to_content_range(content_length)?;
        let metadata = paimon_metadata(&object);
        if selected.is_empty() {
            return Ok((RpRead::new(metadata), OpendalBuffer::new()));
        }
        let start = u64::try_from(selected.start).map_err(|_| {
            OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "remote range start exceeds u64",
            )
        })?;
        let end = u64::try_from(selected.end).map_err(|_| {
            OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "remote range end exceeds u64",
            )
        })?;
        let selected_bytes = end.saturating_sub(start);
        if selected_bytes > MAX_PAIMON_INPUT_READ_BYTES {
            return Err(OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "one Paimon input read exceeds the bounded metadata allowance",
            )
            .with_operation("prisena_paimon_read")
            .set_permanent());
        }
        let capacity = usize::try_from(selected_bytes).map_err(|_| {
            OpendalError::new(
                OpendalErrorKind::RangeNotSatisfied,
                "Paimon input read does not fit this platform",
            )
            .with_operation("prisena_paimon_read")
            .set_permanent()
        })?;
        let mut assembled = BytesMut::with_capacity(capacity);
        let mut cursor = start;
        let maximum_range_bytes = self.mode.operation().scope.policy.maximum_range_bytes;
        while cursor < end {
            let chunk_end = cursor.saturating_add(maximum_range_bytes).min(end);
            let bytes = self
                .mode
                .operation()
                .read_range(&object, cursor..chunk_end)
                .await
                .map_err(paimon_opendal_error)?;
            assembled.extend_from_slice(&bytes);
            cursor = chunk_end;
        }
        if assembled.len() != capacity {
            return Err(OpendalError::new(
                OpendalErrorKind::Unexpected,
                "bounded Paimon input assembly length mismatch",
            )
            .with_operation("prisena_paimon_read")
            .set_permanent());
        }
        Ok((
            RpRead::new(metadata),
            OpendalBuffer::from(assembled.freeze()),
        ))
    }
}

enum IcebergResolvedObservation {
    Present {
        object: BoundS3Object,
        operation: RemoteReadOperation,
    },
    Missing {
        observation: String,
    },
}

impl IcebergRemoteS3Store {
    async fn resolve(
        &self,
        location: &str,
    ) -> Result<IcebergResolvedObservation, RemoteAccessError> {
        let relative = iceberg_location_relative(&self.scope, location)?;
        let mode = self
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .clone();
        match mode {
            IcebergRemoteStoreMode::Capture(capture) => {
                let operation = capture.operation.clone();
                match capture.resolve_object(&operation, &relative, None).await {
                    Ok(object) => Ok(IcebergResolvedObservation::Present { object, operation }),
                    Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                        Ok(IcebergResolvedObservation::Missing {
                            observation: iceberg_absence_token(&self.scope, &relative),
                        })
                    }
                    Err(error) => Err(error),
                }
            }
            IcebergRemoteStoreMode::Frozen { closure, operation } => {
                let frozen = closure.objects.frozen_objects()?;
                match frozen.get(&relative) {
                    Some(PaimonCapturedObject::Present(object)) => {
                        let rebound = BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: object.path.clone(),
                            revision: object.revision.clone(),
                        };
                        operation.validate_current_revision(&rebound).await?;
                        Ok(IcebergResolvedObservation::Present {
                            object: rebound,
                            operation,
                        })
                    }
                    Some(PaimonCapturedObject::Missing) => {
                        match operation.observe_inner(&relative).await {
                            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                                Ok(IcebergResolvedObservation::Missing {
                                    observation: iceberg_absence_token(&self.scope, &relative),
                                })
                            }
                            Ok(_) => {
                                Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))
                            }
                            Err(error) => Err(error),
                        }
                    }
                    None => Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::InvalidObjectKey,
                    )),
                }
            }
        }
    }
}

#[async_trait::async_trait]
impl IcebergRemoteStore for IcebergRemoteS3Store {
    async fn observe(
        &self,
        location: &str,
    ) -> Result<IcebergRemoteObservation, IcebergRemoteStoreError> {
        match self.resolve(location).await.map_err(iceberg_store_error)? {
            IcebergResolvedObservation::Present { object, .. } => {
                Ok(IcebergRemoteObservation::Present {
                    revision: iceberg_revision_token(&object.revision),
                    size: object.len(),
                })
            }
            IcebergResolvedObservation::Missing { observation } => {
                Ok(IcebergRemoteObservation::Missing { observation })
            }
        }
    }

    async fn read_range(
        &self,
        expected: &IcebergRemoteObject,
        range: Range<u64>,
    ) -> Result<IcebergRemoteRead, IcebergRemoteStoreError> {
        let IcebergResolvedObservation::Present { object, operation } = self
            .resolve(&expected.location)
            .await
            .map_err(iceberg_store_error)?
        else {
            return Err(IcebergRemoteStoreError::new("objectNotFound"));
        };
        let revision = iceberg_revision_token(&object.revision);
        if revision != expected.revision || object.len() != expected.size {
            return Err(IcebergRemoteStoreError::new("objectChanged"));
        }
        if range.start > range.end || range.end > object.len() {
            return Err(IcebergRemoteStoreError::new("invalidRange"));
        }
        let mut bytes = BytesMut::new();
        let mut cursor = range.start;
        while cursor < range.end {
            let end = cursor
                .saturating_add(operation.scope.policy.maximum_range_bytes)
                .min(range.end);
            bytes.extend_from_slice(
                &operation
                    .read_range(&object, cursor..end)
                    .await
                    .map_err(iceberg_store_error)?,
            );
            cursor = end;
        }
        let expected_length = usize::try_from(range.end - range.start)
            .map_err(|_| IcebergRemoteStoreError::new("invalidRange"))?;
        if bytes.len() != expected_length {
            return Err(IcebergRemoteStoreError::new("rangeLengthMismatch"));
        }
        Ok(IcebergRemoteRead {
            bytes: bytes.freeze(),
            revision,
            size: object.len(),
        })
    }
}

fn iceberg_store_error(error: RemoteAccessError) -> IcebergRemoteStoreError {
    IcebergRemoteStoreError::new(format!("{:?}", error.code()))
}

async fn iceberg_read_bound_range(
    operation: &RemoteReadOperation,
    object: &BoundS3Object,
    range: Range<u64>,
) -> Result<Bytes, RemoteAccessError> {
    if range.start > range.end || range.end > object.len() {
        return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange));
    }
    let mut bytes = BytesMut::new();
    let mut cursor = range.start;
    while cursor < range.end {
        let end = cursor
            .saturating_add(operation.scope.policy.maximum_range_bytes)
            .min(range.end);
        bytes.extend_from_slice(&operation.read_range(object, cursor..end).await?);
        cursor = end;
    }
    if bytes.len()
        != usize::try_from(range.end - range.start)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::RangeUnsupported,
        ));
    }
    Ok(bytes.freeze())
}

fn iceberg_authorized_prefix(scope: &S3ObjectScope) -> String {
    if scope.inner.prefix.is_empty() {
        format!("s3://{}", scope.inner.bucket)
    } else {
        format!("s3://{}/{}", scope.inner.bucket, scope.inner.prefix)
    }
}

fn iceberg_location_for_relative(
    scope: &S3ObjectScope,
    relative: &str,
) -> Result<String, RemoteAccessError> {
    validate_paimon_relative_path(relative)?;
    let key = if scope.inner.prefix.is_empty() {
        relative.to_owned()
    } else {
        format!("{}/{}", scope.inner.prefix, relative)
    };
    Ok(format!("s3://{}/{key}", scope.inner.bucket))
}

fn iceberg_location_relative(
    scope: &S3ObjectScope,
    location: &str,
) -> Result<String, RemoteAccessError> {
    let url = Url::parse(location)
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
    let lower_path = url.path().to_ascii_lowercase();
    if url.scheme() != "s3"
        || url.host_str() != Some(scope.inner.bucket.as_str())
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path().contains('\\')
        || lower_path.contains("%2e")
        || lower_path.contains("%2f")
        || lower_path.contains("%5c")
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    let key = url.path().trim_start_matches('/');
    let relative = if scope.inner.prefix.is_empty() {
        key
    } else {
        key.strip_prefix(&scope.inner.prefix)
            .and_then(|suffix| suffix.strip_prefix('/'))
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?
    };
    validate_paimon_relative_path(relative)?;
    Ok(relative.to_owned())
}

fn iceberg_revision_token(revision: &ObjectRevision) -> String {
    let mut digest = Sha256::new();
    match revision {
        ObjectRevision::VersionQualified {
            version,
            etag,
            size,
            last_modified,
        } => {
            digest.update(b"version\0");
            digest.update(version.as_bytes());
            digest.update([0]);
            digest.update(etag.as_bytes());
            digest.update(size.to_be_bytes());
            digest.update(last_modified.timestamp_millis().to_be_bytes());
        }
        ObjectRevision::EtagConditioned {
            etag,
            size,
            last_modified,
        } => {
            digest.update(b"etag\0");
            digest.update(etag.as_bytes());
            digest.update(size.to_be_bytes());
            digest.update(last_modified.timestamp_millis().to_be_bytes());
        }
    }
    format!("iceberg-object-v1:{}", hex_digest(&digest.finalize()))
}

fn iceberg_absence_token(scope: &S3ObjectScope, relative: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"iceberg-absence-v1\0");
    digest.update(
        scope
            .inner
            .cache_namespace
            .connection_revision
            .connection_id
            .as_bytes(),
    );
    digest.update([0]);
    digest.update(
        scope
            .inner
            .cache_namespace
            .connection_revision
            .connection_revision
            .as_bytes(),
    );
    digest.update([0]);
    if let Some(endpoint) = &scope.inner.cache_namespace.endpoint {
        digest.update(endpoint.as_bytes());
    }
    digest.update([0]);
    digest.update(scope.inner.cache_namespace.region.as_bytes());
    digest.update([u8::from(scope.inner.cache_namespace.virtual_hosted_style)]);
    digest.update(scope.inner.cache_namespace.bucket.as_bytes());
    digest.update([0]);
    digest.update(scope.inner.mount_id.as_bytes());
    digest.update([0]);
    digest.update(scope.inner.prefix.as_bytes());
    digest.update([0]);
    digest.update(relative.as_bytes());
    format!("iceberg-absence-v1:{}", hex_digest(&digest.finalize()))
}

fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[usize::from(byte >> 4)] as char);
        output.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    output
}

impl DeltaRemoteObjectStore {
    fn relative_path(&self, location: &ObjectPath) -> object_store::Result<String> {
        let suffix = location.prefix_match(&self.root).ok_or_else(|| {
            delta_object_store_error("Delta object path escaped its contained root")
        })?;
        let relative = suffix
            .map(|part| part.as_ref().to_owned())
            .collect::<Vec<_>>()
            .join("/");
        validate_paimon_relative_path(&relative)
            .map_err(|_| delta_object_store_error("Delta object path is invalid"))?;
        Ok(relative)
    }

    async fn resolve(
        &self,
        relative_path: &str,
    ) -> Result<(BoundS3Object, RemoteReadOperation), RemoteAccessError> {
        let mode = self
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .clone();
        match mode {
            DeltaRemoteStoreMode::Capture(capture) => {
                let operation = capture.operation.clone();
                let object = capture
                    .resolve_object(&operation, relative_path, None)
                    .await?;
                Ok((object, operation))
            }
            DeltaRemoteStoreMode::Frozen { closure, operation } => {
                let frozen = closure.objects.frozen_objects()?;
                match frozen.get(relative_path) {
                    Some(PaimonCapturedObject::Present(object)) => {
                        let rebound = BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: object.path.clone(),
                            revision: object.revision.clone(),
                        };
                        operation.validate_current_revision(&rebound).await?;
                        Ok((rebound, operation))
                    }
                    Some(PaimonCapturedObject::Missing) => {
                        let key = closure.objects.object_key(relative_path)?;
                        match operation.observe_inner(&key).await {
                            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                                Err(error)
                            }
                            Ok(_) => {
                                Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))
                            }
                            Err(error) => Err(error),
                        }
                    }
                    None => Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::InvalidObjectKey,
                    )),
                }
            }
        }
    }

    fn deny<T>(&self, operation: &str) -> object_store::Result<T> {
        Err(object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "Prisena contained remote Delta adapter".to_owned(),
        })
    }
}

#[async_trait::async_trait]
impl object_store::ObjectStore for DeltaRemoteObjectStore {
    async fn put_opts(
        &self,
        _location: &ObjectPath,
        _payload: object_store::PutPayload,
        _options: object_store::PutOptions,
    ) -> object_store::Result<object_store::PutResult> {
        self.deny("put_opts")
    }

    async fn put_multipart_opts(
        &self,
        _location: &ObjectPath,
        _options: object_store::PutMultipartOptions,
    ) -> object_store::Result<Box<dyn object_store::MultipartUpload>> {
        self.deny("put_multipart_opts")
    }

    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: object_store::GetOptions,
    ) -> object_store::Result<object_store::GetResult> {
        let relative = self.relative_path(location)?;
        let (object, operation) = self
            .resolve(&relative)
            .await
            .map_err(|error| delta_remote_object_error(location, error))?;
        let meta = hudi_object_meta(location.clone(), &object);
        if let Some(version) = &options.version
            && meta.version.as_ref() != Some(version)
        {
            return Err(object_store::Error::Precondition {
                path: location.to_string(),
                source: "Delta object version condition did not match".into(),
            });
        }
        options.check_preconditions(&meta)?;
        if options.head {
            return Ok(object_store::GetResult {
                payload: object_store::GetResultPayload::Stream(Box::pin(
                    futures_util::stream::empty(),
                )),
                meta,
                range: 0..0,
                attributes: object_store::Attributes::default(),
            });
        }
        let range = options
            .range
            .as_ref()
            .map(|range| range.as_range(meta.size))
            .transpose()
            .map_err(|error| delta_object_store_error(error.to_string()))?
            .unwrap_or(0..meta.size);
        let expected = usize::try_from(range.end.saturating_sub(range.start))
            .map_err(|_| delta_object_store_error("Delta range does not fit this platform"))?;
        let mut bytes = BytesMut::with_capacity(expected);
        let mut cursor = range.start;
        while cursor < range.end {
            let end = cursor
                .saturating_add(operation.scope.policy.maximum_range_bytes)
                .min(range.end);
            bytes.extend_from_slice(&operation.read_range(&object, cursor..end).await.map_err(
                |error| {
                    delta_object_store_error(format!(
                        "contained Delta range failed ({:?})",
                        error.code()
                    ))
                },
            )?);
            cursor = end;
        }
        if bytes.len() != expected {
            return Err(delta_object_store_error(
                "Delta range assembly length mismatch",
            ));
        }
        Ok(object_store::GetResult {
            payload: object_store::GetResultPayload::Stream(Box::pin(futures_util::stream::once(
                async move { Ok(bytes.freeze()) },
            ))),
            meta,
            range,
            attributes: object_store::Attributes::default(),
        })
    }

    fn delete_stream(
        &self,
        _locations: futures_util::stream::BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> futures_util::stream::BoxStream<'static, object_store::Result<ObjectPath>> {
        Box::pin(futures_util::stream::once(async {
            Err(object_store::Error::NotImplemented {
                operation: "delete_stream".to_owned(),
                implementer: "Prisena contained remote Delta adapter".to_owned(),
            })
        }))
    }

    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> futures_util::stream::BoxStream<'static, object_store::Result<ObjectMeta>> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        if !effective.prefix_matches(&self.root) && !self.root.prefix_matches(&effective) {
            return Box::pin(futures_util::stream::once(async {
                Err(delta_object_store_error("Delta listing escaped its root"))
            }));
        }
        let values = self
            .listed
            .values()
            .filter(|meta| meta.location.prefix_matches(&effective))
            .cloned()
            .map(Ok)
            .collect::<Vec<_>>();
        Box::pin(futures_util::stream::iter(values))
    }

    async fn list_with_delimiter(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> object_store::Result<object_store::ListResult> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        let listed = self.list(Some(&effective)).collect::<Vec<_>>().await;
        let mut objects = Vec::new();
        let mut prefixes = BTreeSet::new();
        for meta in listed {
            let meta = meta?;
            let Some(mut suffix) = meta.location.prefix_match(&effective) else {
                return Err(delta_object_store_error("Delta delimiter listing escaped"));
            };
            let Some(first) = suffix.next() else {
                continue;
            };
            let nested = suffix.next().is_some();
            drop(suffix);
            if nested {
                prefixes.insert(effective.clone().join(first));
            } else {
                objects.push(meta);
            }
        }
        Ok(object_store::ListResult {
            common_prefixes: prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(
        &self,
        _from: &ObjectPath,
        _to: &ObjectPath,
        _options: object_store::CopyOptions,
    ) -> object_store::Result<()> {
        self.deny("copy_opts")
    }
}

fn delta_object_store_error(message: impl Into<String>) -> object_store::Error {
    object_store::Error::Generic {
        store: "prisena-delta-remote",
        source: Box::new(std::io::Error::other(message.into())),
    }
}

fn delta_remote_object_error(
    location: &ObjectPath,
    error: RemoteAccessError,
) -> object_store::Error {
    if error.code() == RemoteAccessErrorCode::ObjectNotFound {
        object_store::Error::NotFound {
            path: location.to_string(),
            source: Box::new(std::io::Error::other(
                "contained Delta object was not found",
            )),
        }
    } else {
        delta_object_store_error(format!("contained Delta read failed ({:?})", error.code()))
    }
}

impl HudiRemoteObjectStore {
    fn relative_path(&self, location: &ObjectPath) -> object_store::Result<String> {
        let suffix = location.prefix_match(&self.root).ok_or_else(|| {
            hudi_object_store_error("Hudi object path escaped its contained root")
        })?;
        let relative = suffix
            .map(|part| part.as_ref().to_owned())
            .collect::<Vec<_>>()
            .join("/");
        validate_paimon_relative_path(&relative)
            .map_err(|_| hudi_object_store_error("Hudi object path is invalid"))?;
        Ok(relative)
    }

    async fn resolve(
        &self,
        relative_path: &str,
    ) -> Result<(BoundS3Object, RemoteReadOperation), RemoteAccessError> {
        let mode = self
            .mode
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?
            .clone();
        match mode {
            HudiRemoteStoreMode::Capture(capture) => {
                let operation = capture.operation.clone();
                let object = capture
                    .resolve_object(&operation, relative_path, None)
                    .await?;
                Ok((object, operation))
            }
            HudiRemoteStoreMode::Frozen { records, operation } => {
                let record = records
                    .iter()
                    .find(|record| record.relative_path == relative_path)
                    .ok_or_else(|| {
                        RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey)
                    })?;
                match &record.observation {
                    HudiFrozenObservation::Present { path, revision } => Ok((
                        BoundS3Object {
                            owner: Arc::clone(&operation.scope),
                            path: path.clone(),
                            revision: revision.clone(),
                        },
                        operation,
                    )),
                    HudiFrozenObservation::Missing => Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::ObjectNotFound,
                    )),
                }
            }
        }
    }

    fn deny<T>(&self, operation: &str) -> object_store::Result<T> {
        Err(object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: "Prisena contained remote Hudi adapter".to_owned(),
        })
    }
}

#[async_trait::async_trait]
impl object_store::ObjectStore for HudiRemoteObjectStore {
    async fn put_opts(
        &self,
        _location: &ObjectPath,
        _payload: object_store::PutPayload,
        _options: object_store::PutOptions,
    ) -> object_store::Result<object_store::PutResult> {
        self.deny("put_opts")
    }

    async fn put_multipart_opts(
        &self,
        _location: &ObjectPath,
        _options: object_store::PutMultipartOptions,
    ) -> object_store::Result<Box<dyn object_store::MultipartUpload>> {
        self.deny("put_multipart_opts")
    }

    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: object_store::GetOptions,
    ) -> object_store::Result<object_store::GetResult> {
        let relative = self.relative_path(location)?;
        let (object, operation) = self.resolve(&relative).await.map_err(|error| {
            hudi_object_store_error(format!("contained Hudi read failed ({:?})", error.code()))
        })?;
        let meta = hudi_object_meta(location.clone(), &object);
        if let Some(version) = &options.version
            && meta.version.as_ref() != Some(version)
        {
            return Err(object_store::Error::Precondition {
                path: location.to_string(),
                source: "Hudi object version condition did not match".into(),
            });
        }
        options.check_preconditions(&meta)?;
        if options.head {
            return Ok(object_store::GetResult {
                payload: object_store::GetResultPayload::Stream(Box::pin(
                    futures_util::stream::empty(),
                )),
                meta,
                range: 0..0,
                attributes: object_store::Attributes::default(),
            });
        }
        let range = options
            .range
            .as_ref()
            .map(|range| range.as_range(meta.size))
            .transpose()
            .map_err(|error| hudi_object_store_error(error.to_string()))?
            .unwrap_or(0..meta.size);
        let expected = usize::try_from(range.end.saturating_sub(range.start))
            .map_err(|_| hudi_object_store_error("Hudi range does not fit this platform"))?;
        let mut bytes = BytesMut::with_capacity(expected);
        let mut cursor = range.start;
        while cursor < range.end {
            let end = cursor
                .saturating_add(operation.scope.policy.maximum_range_bytes)
                .min(range.end);
            bytes.extend_from_slice(&operation.read_range(&object, cursor..end).await.map_err(
                |error| {
                    hudi_object_store_error(format!(
                        "contained Hudi range failed ({:?})",
                        error.code()
                    ))
                },
            )?);
            cursor = end;
        }
        if bytes.len() != expected {
            return Err(hudi_object_store_error(
                "Hudi range assembly length mismatch",
            ));
        }
        Ok(object_store::GetResult {
            payload: object_store::GetResultPayload::Stream(Box::pin(futures_util::stream::once(
                async move { Ok(bytes.freeze()) },
            ))),
            meta,
            range,
            attributes: object_store::Attributes::default(),
        })
    }

    fn delete_stream(
        &self,
        _locations: futures_util::stream::BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> futures_util::stream::BoxStream<'static, object_store::Result<ObjectPath>> {
        Box::pin(futures_util::stream::once(async {
            Err(object_store::Error::NotImplemented {
                operation: "delete_stream".to_owned(),
                implementer: "Prisena contained remote Hudi adapter".to_owned(),
            })
        }))
    }

    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> futures_util::stream::BoxStream<'static, object_store::Result<ObjectMeta>> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        if !effective.prefix_matches(&self.root) && !self.root.prefix_matches(&effective) {
            return Box::pin(futures_util::stream::once(async {
                Err(hudi_object_store_error("Hudi listing escaped its root"))
            }));
        }
        let values = self
            .listed
            .values()
            .filter(|meta| meta.location.prefix_matches(&effective))
            .cloned()
            .map(Ok)
            .collect::<Vec<_>>();
        Box::pin(futures_util::stream::iter(values))
    }

    async fn list_with_delimiter(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> object_store::Result<object_store::ListResult> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        let listed = self.list(Some(&effective)).collect::<Vec<_>>().await;
        let mut objects = Vec::new();
        let mut prefixes = BTreeSet::new();
        for meta in listed {
            let meta = meta?;
            let Some(mut suffix) = meta.location.prefix_match(&effective) else {
                return Err(hudi_object_store_error("Hudi delimiter listing escaped"));
            };
            let Some(first) = suffix.next() else {
                continue;
            };
            let nested = suffix.next().is_some();
            drop(suffix);
            if nested {
                prefixes.insert(effective.clone().join(first));
            } else {
                objects.push(meta);
            }
        }
        Ok(object_store::ListResult {
            common_prefixes: prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(
        &self,
        _from: &ObjectPath,
        _to: &ObjectPath,
        _options: object_store::CopyOptions,
    ) -> object_store::Result<()> {
        self.deny("copy_opts")
    }
}

fn hudi_object_meta(location: ObjectPath, object: &BoundS3Object) -> ObjectMeta {
    let fingerprint = object.revision.fingerprint();
    ObjectMeta {
        location,
        last_modified: *object.revision.last_modified(),
        size: object.len(),
        e_tag: Some(fingerprint.clone()),
        version: Some(fingerprint),
    }
}

fn hudi_object_store_error(message: impl Into<String>) -> object_store::Error {
    object_store::Error::Generic {
        store: "prisena-hudi-remote",
        source: Box::new(std::io::Error::other(message.into())),
    }
}

struct LeaseBoundS3 {
    lease: AccessLease,
    connection_id: String,
    connection_display_name: String,
    connection_revision: String,
    transport: TransportSecurity,
    _store: AmazonS3,
    http: HttpClient,
    credentials: AwsCredentialProvider,
    sign_requests: bool,
    list_endpoint: Url,
    signing_region: String,
    mount_id: String,
    bucket: String,
    prefix: String,
    cache_namespace: CacheNamespace,
    policy: RemoteReadBudgetPolicy,
    runtime: Arc<dyn RemoteExecutionRuntime>,
    admission: Arc<ConnectionAdmission>,
    _cache_lifetime: Arc<CacheRevisionLifetime>,
}

/// Process-local transport admission shared by every live Revision of one
/// stable Connection identity. A Revision change may replace credentials or
/// endpoint policy, but it must not multiply that Connection's concurrency or
/// memory budget while older revision-bound Sessions are still alive.
struct ConnectionAdmission {
    active_attempts: Arc<Semaphore>,
    pending_attempts: Arc<Semaphore>,
    buffer_bytes: Arc<Semaphore>,
    final_freeze_reservations: AtomicU64,
    active_attempt_limit: usize,
    pending_attempt_limit: usize,
    buffer_byte_limit: usize,
}

impl ConnectionAdmission {
    fn new(policy: &RemoteTransportBudget) -> Self {
        let active_attempt_limit = usize::try_from(policy.client_active_attempts)
            .expect("validated client active-attempt limit fits usize");
        let pending_attempt_limit = usize::try_from(policy.client_pending_attempts)
            .expect("validated client pending-attempt limit fits usize");
        let buffer_byte_limit = usize::try_from(policy.client_buffer_bytes)
            .expect("validated client buffer-byte limit fits usize");
        Self {
            active_attempts: Arc::new(Semaphore::new(active_attempt_limit)),
            pending_attempts: Arc::new(Semaphore::new(pending_attempt_limit)),
            buffer_bytes: Arc::new(Semaphore::new(buffer_byte_limit)),
            final_freeze_reservations: AtomicU64::new(0),
            active_attempt_limit,
            pending_attempt_limit,
            buffer_byte_limit,
        }
    }

    fn matches(&self, policy: &RemoteTransportBudget) -> bool {
        self.active_attempt_limit == policy.client_active_attempts as usize
            && self.pending_attempt_limit == policy.client_pending_attempts as usize
            && self.buffer_byte_limit == policy.client_buffer_bytes as usize
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ConnectionRevisionKey {
    connection_id: String,
    connection_revision: String,
}

#[derive(Default)]
struct LegacySnapshotUsage {
    process_snapshots: usize,
    process_bytes: usize,
    by_revision: HashMap<ConnectionRevisionKey, usize>,
}

#[derive(Default)]
struct LegacySnapshotPool {
    usage: Mutex<LegacySnapshotUsage>,
}

struct LegacySnapshotAdmission {
    pool: Arc<LegacySnapshotPool>,
    revision: ConnectionRevisionKey,
    bytes: usize,
}

impl LegacySnapshotPool {
    fn admit(
        self: &Arc<Self>,
        revision: ConnectionRevisionKey,
        bytes: usize,
    ) -> Result<Arc<LegacySnapshotAdmission>, BucketDiscoveryError> {
        if bytes > MAX_LEGACY_SNAPSHOT_BYTES {
            return Err(BucketDiscoveryError::new(
                BucketDiscoveryErrorCode::ResponseTooLarge,
            ));
        }
        let mut usage = self
            .usage
            .lock()
            .expect("legacy Bucket Discovery snapshot pool lock poisoned");
        let revision_snapshots = usage.by_revision.get(&revision).copied().unwrap_or(0);
        let next_process_snapshots = usage
            .process_snapshots
            .checked_add(1)
            .filter(|next| *next <= MAX_PROCESS_LEGACY_SNAPSHOTS)
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::CursorLimit))?;
        let next_revision_snapshots = revision_snapshots
            .checked_add(1)
            .filter(|next| *next <= MAX_LEGACY_SNAPSHOTS_PER_REVISION)
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::CursorLimit))?;
        let next_process_bytes = usage
            .process_bytes
            .checked_add(bytes)
            .filter(|next| *next <= PROCESS_LEGACY_SNAPSHOT_BYTES)
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::CursorLimit))?;

        usage.process_snapshots = next_process_snapshots;
        usage.process_bytes = next_process_bytes;
        usage
            .by_revision
            .insert(revision.clone(), next_revision_snapshots);
        drop(usage);
        Ok(Arc::new(LegacySnapshotAdmission {
            pool: Arc::clone(self),
            revision,
            bytes,
        }))
    }
}

impl Drop for LegacySnapshotAdmission {
    fn drop(&mut self) {
        let mut usage = self
            .pool
            .usage
            .lock()
            .expect("legacy Bucket Discovery snapshot pool lock poisoned");
        usage.process_snapshots = usage.process_snapshots.saturating_sub(1);
        usage.process_bytes = usage.process_bytes.saturating_sub(self.bytes);
        if let Some(revision_snapshots) = usage.by_revision.get_mut(&self.revision) {
            *revision_snapshots = revision_snapshots.saturating_sub(1);
            if *revision_snapshots == 0 {
                usage.by_revision.remove(&self.revision);
            }
        }
    }
}

struct DiscoveryBoundS3 {
    lease: ConnectionDiscoveryLease,
    http: HttpClient,
    credentials: AwsCredentialProvider,
    sign_requests: bool,
    endpoint: Url,
    addressing: Addressing,
    aws_region_resolution_allowed: bool,
    signing_region: String,
    region_filter_must_match_endpoint: bool,
    connection_revision: String,
    policy: RemoteReadBudgetPolicy,
    runtime: Arc<dyn RemoteExecutionRuntime>,
    admission: Arc<ConnectionAdmission>,
    snapshot_pool: Arc<LegacySnapshotPool>,
    snapshot_revision: ConnectionRevisionKey,
    _cache_lifetime: Arc<CacheRevisionLifetime>,
}

/// One operation-owned AWS HeadBucket region-resolution ledger. This shares
/// the account-level discovery lease but never mints a bucket data-plane scope.
struct BucketRegionResolutionTask {
    owner: Arc<DiscoveryBoundS3>,
    bucket_endpoint: Url,
    started: Duration,
    logical_requests: AtomicU64,
    attempts: AtomicU64,
    retries: AtomicU64,
    throttling_retries: AtomicU64,
    wire_bytes: AtomicU64,
    last_error: Mutex<Option<BucketDiscoveryErrorCode>>,
}

struct BucketDiscoveryTask {
    owner: Arc<DiscoveryBoundS3>,
    name_prefix: Option<String>,
    region_filter: Option<String>,
    page_size: usize,
    logical_requests: AtomicU64,
    attempts: AtomicU64,
    service_items: AtomicU64,
    seen_service_tokens: Mutex<HashSet<String>>,
}

enum BucketDiscoveryNext {
    Service { token: String },
    Snapshot(Box<BucketDiscoverySnapshot>),
}

struct BucketDiscoverySnapshot {
    buckets: Arc<Vec<BucketCandidate>>,
    offset: usize,
    service_token: Option<String>,
    paging: BucketPagingSemantics,
    admission: Arc<LegacySnapshotAdmission>,
    remote_read_summary: RemoteReadSummary,
}

#[derive(Clone, Copy)]
struct BucketDiscoveryPageAccounting<'a> {
    logical_request_admitted: bool,
    attempts_before: u64,
    source_bytes: u64,
    list_items: u64,
    throttling_retries: &'a AtomicU64,
    wire_bytes: &'a AtomicU64,
}

struct ParsedBucketResponse {
    buckets: Vec<BucketCandidate>,
    continuation_token: Option<String>,
    source_bytes: u64,
}

struct ParsedObjectListResponse {
    entries: Vec<RemoteDirectoryEntry>,
    raw_items: usize,
    continuation_token: Option<String>,
    service_truncated: bool,
}

struct RemoteDirectoryTask {
    owner: Arc<LeaseBoundS3>,
    absolute_prefix: String,
    relative_prefix: String,
    page_size: usize,
    started: Duration,
    logical_requests: AtomicU64,
    attempts: AtomicU64,
    wire_bytes: AtomicU64,
    raw_items: AtomicU64,
    seen_service_tokens: Mutex<HashSet<String>>,
}

/// One operation-owned HeadBucket ledger. It is deliberately separate from
/// Workspace ListObjects pagination: Mounted Root Check has its own 30-second,
/// one-request/three-attempt/192-KiB envelope and admits no source bytes.
struct MountedRootCheckTask {
    owner: Arc<LeaseBoundS3>,
    started: Duration,
    logical_requests: AtomicU64,
    attempts: AtomicU64,
    retries: AtomicU64,
    throttling_retries: AtomicU64,
    wire_bytes: AtomicU64,
    last_error: Mutex<Option<RemoteAccessErrorCode>>,
}

#[derive(Clone)]
enum RemoteDirectoryNext {
    Service {
        token: String,
    },
    Snapshot {
        entries: Arc<Vec<RemoteDirectoryEntry>>,
        offset: usize,
    },
}

struct DiscoveryTransport {
    http: HttpClient,
    credentials: AwsCredentialProvider,
    sign_requests: bool,
    endpoint: Url,
    signing_region: String,
    region_filter_must_match_endpoint: bool,
}

struct BuiltDataPlane {
    store: AmazonS3,
    http: HttpClient,
    credentials: AwsCredentialProvider,
    sign_requests: bool,
    list_endpoint: Url,
    signing_region: String,
}

#[derive(Clone, Eq, Hash, PartialEq)]
enum ObjectRevision {
    VersionQualified {
        version: String,
        etag: String,
        size: u64,
        last_modified: chrono::DateTime<chrono::Utc>,
    },
    EtagConditioned {
        etag: String,
        size: u64,
        last_modified: chrono::DateTime<chrono::Utc>,
    },
}

struct OperationBudget {
    purpose: RemoteReadPurpose,
    started: Duration,
    runtime: Arc<dyn RemoteExecutionRuntime>,
    limits: OperationLimits,
    logical_requests: AtomicU64,
    attempts: AtomicU64,
    retries: AtomicU64,
    throttling_retries: AtomicU64,
    source_bytes: AtomicU64,
    wire_bytes: AtomicU64,
    coalescing_overread_bytes: AtomicU64,
    discarded_late_body_bytes: AtomicU64,
    list_pages: AtomicU64,
    list_items: AtomicU64,
    unique_objects: Mutex<HashSet<ObjectPath>>,
    cache_hit_requests: AtomicU64,
    cache_hit_bytes: AtomicU64,
    cache_miss_requests: AtomicU64,
    cache_joins: AtomicU64,
    cache_insertions: AtomicU64,
    cache_evictions: AtomicU64,
    cache_bypasses: AtomicU64,
    last_error: Mutex<Option<RemoteAccessErrorCode>>,
    cancellation: Option<RemoteReadCancellation>,
    open_capture_runtime: Option<CaptureRuntime>,
    final_freeze_reservation: Mutex<Option<FinalFreezeLedgerReservation>>,
    required_freeze_active: AtomicBool,
    final_freeze_admission: Mutex<Option<Arc<ConnectionAdmission>>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FinalFreezeLedgerReservation {
    logical_requests: u64,
    attempts: u64,
    wire_bytes: u64,
}

struct RequiredFreezeGuard {
    budget: Arc<OperationBudget>,
}

impl Drop for RequiredFreezeGuard {
    fn drop(&mut self) {
        self.budget
            .required_freeze_active
            .store(false, Ordering::Release);
        release_final_freeze_admission(&self.budget);
    }
}

impl Drop for OperationBudget {
    fn drop(&mut self) {
        if let Ok(admission) = self.final_freeze_admission.get_mut()
            && let Some(admission) = admission.take()
        {
            admission
                .final_freeze_reservations
                .fetch_sub(1, Ordering::AcqRel);
            PROCESS_FINAL_FREEZE_RESERVATIONS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

fn release_final_freeze_admission(budget: &OperationBudget) {
    let Ok(mut retained) = budget.final_freeze_admission.lock() else {
        return;
    };
    let Some(admission) = retained.take() else {
        return;
    };
    admission
        .final_freeze_reservations
        .fetch_sub(1, Ordering::AcqRel);
    PROCESS_FINAL_FREEZE_RESERVATIONS.fetch_sub(1, Ordering::AcqRel);
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ConnectionRevisionCacheKey {
    connection_id: String,
    connection_revision: String,
}

struct CacheRevisionLifetime {
    revision: ConnectionRevisionCacheKey,
    registration_id: u64,
}

struct CacheRevisionLifetimeRegistration {
    lifetime: Weak<CacheRevisionLifetime>,
    registration_id: u64,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct CacheNamespace {
    connection_revision: ConnectionRevisionCacheKey,
    endpoint: Option<String>,
    region: String,
    virtual_hosted_style: bool,
    bucket: String,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct RangeCacheKey {
    namespace: CacheNamespace,
    path: ObjectPath,
    revision: ObjectRevision,
    start: u64,
    end: u64,
}

struct CachedRangeBlock {
    bytes: Bytes,
    last_used: u64,
}

struct CacheFlight {
    state: Mutex<CacheFlightState>,
    ready: Notify,
}

struct CacheFlightState {
    outcome: Option<Result<Bytes, RemoteAccessErrorCode>>,
    waiters: usize,
    canceled: bool,
    task: Option<tokio::task::AbortHandle>,
}

struct CacheFlightWaiter {
    key: RangeCacheKey,
    flight: Arc<CacheFlight>,
}

struct RangeCache {
    entries: HashMap<RangeCacheKey, CachedRangeBlock>,
    flights: HashMap<RangeCacheKey, Arc<CacheFlight>>,
    revision_usage: HashMap<ConnectionRevisionCacheKey, CacheUsage>,
    bytes: u64,
    clock: u64,
}

#[derive(Clone, Copy, Default)]
struct CacheUsage {
    bytes: u64,
    entries: usize,
}

struct CacheAdmission {
    inserted: bool,
    evictions: u64,
    bypassed: bool,
}

enum CacheLookup {
    Hit(Bytes),
    Leader(CacheFlightWaiter),
    Join(CacheFlightWaiter),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct OperationLimits {
    duration: Duration,
    logical_requests: u64,
    attempts: u64,
    source_bytes: u64,
    wire_bytes: u64,
    unique_objects: u64,
    list_pages: Option<u64>,
    list_items: Option<u64>,
}

struct AttemptPermits {
    _client: OwnedSemaphorePermit,
    _process: OwnedSemaphorePermit,
}

fn one_attempt_permit(
    mut permits: OwnedSemaphorePermit,
    preserved_one: bool,
) -> OwnedSemaphorePermit {
    if preserved_one {
        let admitted = permits
            .split(1)
            .expect("a preserved final-freeze lane acquired two permits");
        drop(permits);
        admitted
    } else {
        permits
    }
}

struct BufferPermits {
    _client: OwnedSemaphorePermit,
    _process: OwnedSemaphorePermit,
    _open_capture: Option<CaptureReservation>,
}

fn actual_buffer_permit(
    mut permits: OwnedSemaphorePermit,
    actual: u32,
    preserved_lane: bool,
) -> OwnedSemaphorePermit {
    if preserved_lane {
        let admitted = permits
            .split(actual as usize)
            .expect("a preserved response lane acquired actual plus reserve bytes");
        drop(permits);
        admitted
    } else {
        permits
    }
}

struct GuardedParquetReader<'a> {
    operation: &'a RemoteReadOperation,
    object: &'a BoundS3Object,
    last_remote_error: Mutex<Option<RemoteAccessErrorCode>>,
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

/// Fixture transports for leases bound below the caller, keyed by endpoint.
///
/// A member Open resolves its own Credential Generation at dispatch and binds
/// it *itself*, inside `open_prepared_member` — deliberately, since that is what
/// lets a queued member outlive the Session it was minted from. The consequence
/// is that there is no parameter through which a test can hand that bind the
/// fixture HTTP service its parent Session was built with, so the maintained
/// member seam could only ever be exercised against the real network. The
/// superseded single-attempt pipeline, which reused the parent's retained
/// closure, was therefore the only one these tests covered: the coverage was on
/// the path being retired.
///
/// This exists only under `cfg(test)`; no release build contains it, and it
/// grants nothing — a lease still authorizes itself and is still checked
/// against the object it is bound to. It substitutes the transport, not the
/// authority. Keyed by endpoint because the suite runs in parallel and every
/// fixture already owns a distinct one.
#[cfg(test)]
type TestLeaseTransport = (Arc<dyn RemoteExecutionRuntime>, HttpClient);

#[cfg(test)]
static TEST_LEASE_TRANSPORTS: std::sync::OnceLock<
    Mutex<std::collections::HashMap<String, TestLeaseTransport>>,
> = std::sync::OnceLock::new();

#[cfg(test)]
fn test_transport_key(endpoint: &ConnectionEndpoint) -> String {
    match endpoint {
        ConnectionEndpoint::Custom { base_url, .. } => base_url.clone(),
        ConnectionEndpoint::AwsRegional { region } => format!("aws-regional:{region}"),
    }
}

#[cfg(test)]
fn register_test_lease_transport(
    endpoint: &ConnectionEndpoint,
    runtime: Arc<dyn RemoteExecutionRuntime>,
    http: HttpClient,
) {
    TEST_LEASE_TRANSPORTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(test_transport_key(endpoint), (runtime, http));
}

#[cfg(test)]
fn test_lease_transport(endpoint: &ConnectionEndpoint) -> Option<TestLeaseTransport> {
    TEST_LEASE_TRANSPORTS
        .get()?
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&test_transport_key(endpoint))
        .cloned()
}

impl S3ConnectionClient {
    pub fn from_lease(
        lease: AccessLease,
        policy: RemoteReadBudgetPolicy,
    ) -> Result<Self, RemoteAccessError> {
        #[cfg(test)]
        if let Some((runtime, http)) = test_lease_transport(&lease.remote_material().endpoint) {
            return Self::from_lease_with_runtime_and_http(lease, policy, runtime, Some(http));
        }
        Self::from_lease_with_runtime(lease, policy, system_remote_runtime())
    }

    fn from_lease_with_runtime(
        lease: AccessLease,
        policy: RemoteReadBudgetPolicy,
        runtime: Arc<dyn RemoteExecutionRuntime>,
    ) -> Result<Self, RemoteAccessError> {
        Self::from_lease_with_runtime_and_http(lease, policy, runtime, None)
    }

    fn from_lease_with_runtime_and_http(
        lease: AccessLease,
        policy: RemoteReadBudgetPolicy,
        runtime: Arc<dyn RemoteExecutionRuntime>,
        http: Option<HttpClient>,
    ) -> Result<Self, RemoteAccessError> {
        if !policy_is_valid(&policy) {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        install_process_transport_policy(&policy.transport);
        lease.authorize_request().map_err(map_lease_error)?;
        let material = lease.remote_material();
        let cache_namespace = cache_namespace(&material)?;
        let cache_lifetime = cache_revision_lifetime(cache_namespace.connection_revision.clone());
        let built = match http {
            Some(http) => {
                let mut default_headers = HeaderMap::new();
                default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
                build_store_with_http(&material, &policy, http, default_headers)?
            }
            None => build_store(&material, &policy)?,
        };
        let admission = connection_admission(&material.connection_id, &policy.transport);
        Ok(Self {
            inner: Arc::new(LeaseBoundS3 {
                lease,
                connection_id: material.connection_id,
                connection_display_name: material.connection_display_name,
                connection_revision: material.connection_revision,
                transport: material.transport,
                _store: built.store,
                http: built.http,
                credentials: built.credentials,
                sign_requests: built.sign_requests,
                list_endpoint: built.list_endpoint,
                signing_region: built.signing_region,
                mount_id: material.mount_id,
                bucket: material.bucket,
                prefix: material.prefix,
                cache_namespace,
                policy,
                runtime,
                admission,
                _cache_lifetime: cache_lifetime,
            }),
        })
    }

    pub fn mounted_scope(&self) -> S3ObjectScope {
        S3ObjectScope {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// A queued Open's exact native binding, without its old credential Generation.
#[derive(Clone)]
pub struct DeferredS3Binding {
    intent: SessionAccessIntent,
    namespace: CacheNamespace,
    mount_id: String,
    prefix: String,
}
impl DeferredS3Binding {
    pub fn access_intent(&self) -> SessionAccessIntent {
        self.intent.clone()
    }
    pub(crate) fn matches(&self, scope: &S3ObjectScope) -> bool {
        self.namespace == scope.inner.cache_namespace
            && self.mount_id == scope.inner.mount_id
            && self.prefix == scope.inner.prefix
    }
    pub fn bind(&self, lease: AccessLease) -> Result<S3ObjectScope, RemoteAccessError> {
        let scope = S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())?
            .mounted_scope();
        if !self.matches(&scope) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        Ok(scope)
    }
}

impl S3ObjectScope {
    pub fn defer_open(&self) -> DeferredS3Binding {
        DeferredS3Binding {
            intent: self.session_reacquire_intent(),
            namespace: self.inner.cache_namespace.clone(),
            mount_id: self.inner.mount_id.clone(),
            prefix: self.inner.prefix.clone(),
        }
    }

    #[cfg(test)]
    fn revoke_for_test(&self) -> bool {
        self.inner.lease.revoke_for_test()
    }

    pub(crate) fn matches_mount_id(&self, mount_id: &str) -> bool {
        self.inner.mount_id == mount_id
    }

    pub(crate) fn source_access_projection(
        &self,
        object: &BoundS3Object,
        target_revision_id: String,
    ) -> Result<RemoteSourceAccessProjection, RemoteAccessError> {
        if !Arc::ptr_eq(&self.inner, &object.owner) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        Ok(RemoteSourceAccessProjection {
            connection_id: self.inner.connection_id.clone(),
            connection_name: self.inner.connection_display_name.clone(),
            connection_revision: self.inner.connection_revision.clone(),
            transport: self.inner.transport,
            guard_strength: object.revision_guarantee(),
            revision_fingerprint: object.revision.fingerprint(),
            http_warning: self.inner.transport == TransportSecurity::HttpCleartext,
            target_revision_id,
        })
    }

    /// Produces only an opaque intent for reacquiring this Session's exact
    /// Connection Revision. Credential bytes and transport objects do not
    /// cross the capability boundary.
    pub fn session_reacquire_intent(&self) -> SessionAccessIntent {
        self.inner.lease.session_reacquire_intent()
    }

    /// Confirms a newly reacquired lease still projects the exact source
    /// binding retained by the Session. This intentionally compares the
    /// resolved transport/bucket/prefix identity, never mutable Mount state.
    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        self.inner.cache_namespace == other.inner.cache_namespace
            && self.inner.mount_id == other.inner.mount_id
            && self.inner.prefix == other.inner.prefix
    }

    pub fn begin_read(&self, purpose: RemoteReadPurpose) -> RemoteReadOperation {
        self.begin_read_inner(purpose, None)
    }

    pub(crate) fn begin_open_read(
        &self,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
    ) -> RemoteReadOperation {
        RemoteReadOperation {
            scope: Arc::clone(&self.inner),
            budget: Arc::new(OperationBudget::new_with_cancellation(
                RemoteReadPurpose::ParquetOpen,
                Arc::clone(&self.inner.runtime),
                operation_limits(&self.inner.policy, RemoteReadPurpose::ParquetOpen),
                Some(cancellation),
                Some(capture_runtime),
            )),
            honor_caller_cancellation: true,
            admission_class: RemoteReadAdmissionClass::Ordinary,
        }
    }

    pub(crate) fn begin_format_open_read(
        &self,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
    ) -> RemoteReadOperation {
        RemoteReadOperation {
            scope: Arc::clone(&self.inner),
            budget: Arc::new(OperationBudget::new_with_cancellation(
                RemoteReadPurpose::FileOpen,
                Arc::clone(&self.inner.runtime),
                operation_limits(&self.inner.policy, RemoteReadPurpose::FileOpen),
                Some(cancellation),
                Some(capture_runtime),
            )),
            honor_caller_cancellation: true,
            admission_class: RemoteReadAdmissionClass::Ordinary,
        }
    }

    pub(crate) fn begin_paimon_table_capture(
        &self,
        table_relative_prefix: &str,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
        closure_budget: PaimonRemoteClosureBudget,
        optional_capture_deadline_millis: u64,
        final_validation_reserve_millis: u64,
    ) -> Result<PaimonTableCapture, RemoteAccessError> {
        self.begin_table_capture(
            table_relative_prefix,
            cancellation,
            capture_runtime,
            closure_budget,
            optional_capture_deadline_millis,
            final_validation_reserve_millis,
            RemoteReadPurpose::PaimonOpen,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_table_capture(
        &self,
        table_relative_prefix: &str,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
        closure_budget: PaimonRemoteClosureBudget,
        optional_capture_deadline_millis: u64,
        final_validation_reserve_millis: u64,
        purpose: RemoteReadPurpose,
    ) -> Result<PaimonTableCapture, RemoteAccessError> {
        if closure_budget.closure_members
            > operation_budget(&self.inner.policy, purpose).unique_objects
        {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        let absolute_prefix =
            contained_directory_prefix(&self.inner.prefix, table_relative_prefix)?;
        let absolute_table_key = absolute_prefix.trim_end_matches('/');
        let source_path = if absolute_table_key.is_empty() {
            format!("s3://{}", self.inner.bucket)
        } else {
            format!("s3://{}/{}", self.inner.bucket, absolute_table_key)
        };
        let source_name = table_relative_prefix
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .or_else(|| {
                self.inner
                    .prefix
                    .rsplit('/')
                    .next()
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or(&self.inner.bucket)
            .to_owned();
        let operation = RemoteReadOperation {
            scope: Arc::clone(&self.inner),
            budget: Arc::new(OperationBudget::new_with_cancellation(
                purpose,
                Arc::clone(&self.inner.runtime),
                operation_limits(&self.inner.policy, purpose),
                Some(cancellation),
                Some(capture_runtime),
            )),
            honor_caller_cancellation: true,
            admission_class: RemoteReadAdmissionClass::Ordinary,
        };
        Ok(PaimonTableCapture {
            objects: Arc::new(PaimonTableObjectSet {
                scope: Arc::clone(&self.inner),
                table_prefix: table_relative_prefix.to_owned(),
                source_name,
                source_path,
                closure_budget,
                optional_capture_deadline: Duration::from_millis(optional_capture_deadline_millis),
                final_validation_reserve: Duration::from_millis(final_validation_reserve_millis),
                state: Mutex::new(PaimonTableObjectState::Capturing(BTreeMap::new())),
                next_optional_stage: AtomicU64::new(0),
                optional_stages: Mutex::new(BTreeMap::new()),
                optional_committed_paths: Mutex::new(BTreeSet::new()),
                optional_stage_changed: Notify::new(),
            }),
            operation,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn begin_hudi_table_capture(
        &self,
        table_relative_prefix: &str,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
        closure_budget: PaimonRemoteClosureBudget,
        optional_capture_deadline_millis: u64,
        final_validation_reserve_millis: u64,
        max_entries: usize,
    ) -> Result<HudiTableCapture, RemoteAccessError> {
        let inner = self.begin_table_capture(
            table_relative_prefix,
            cancellation,
            capture_runtime,
            closure_budget,
            optional_capture_deadline_millis,
            final_validation_reserve_millis,
            RemoteReadPurpose::HudiOpen,
        )?;
        let listed_paths = self
            .list_hudi_table_paths(table_relative_prefix, max_entries)
            .await?;
        let mut listed = BTreeMap::new();
        let root = ObjectPath::from("table");
        for relative_path in &listed_paths {
            let object = inner
                .resolve_object(&inner.operation, relative_path, None)
                .await?;
            let location = ObjectPath::parse(format!("table/{relative_path}"))
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
            listed.insert(location.clone(), hudi_object_meta(location, &object));
        }
        for absence in [
            ".hoodie/timeline/history/_version_",
            ".hoodie/metadata/.hoodie/hoodie.properties",
        ] {
            if listed_paths
                .binary_search_by(|path| path.as_str().cmp(absence))
                .is_ok()
            {
                continue;
            }
            match inner.resolve_object(&inner.operation, absence, None).await {
                Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {}
                Ok(_) => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged));
                }
                Err(error) => return Err(error),
            }
        }
        let listed_paths: Arc<[String]> = listed_paths.into();
        let store = Arc::new(HudiRemoteObjectStore {
            root,
            listed: Arc::new(listed),
            mode: Mutex::new(HudiRemoteStoreMode::Capture(inner.clone())),
        });
        Ok(HudiTableCapture {
            inner,
            store,
            listed_paths,
            table_prefix: table_relative_prefix.to_owned(),
            max_entries,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn begin_delta_table_capture(
        &self,
        table_relative_prefix: &str,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
        closure_budget: PaimonRemoteClosureBudget,
        optional_capture_deadline_millis: u64,
        final_validation_reserve_millis: u64,
        max_entries: usize,
    ) -> Result<DeltaTableCapture, RemoteAccessError> {
        let inner = self.begin_table_capture(
            table_relative_prefix,
            cancellation,
            capture_runtime,
            closure_budget,
            optional_capture_deadline_millis,
            final_validation_reserve_millis,
            RemoteReadPurpose::DeltaOpen,
        )?;
        let listed_paths = self
            .list_delta_log_paths(table_relative_prefix, max_entries)
            .await?;
        let mut listed = BTreeMap::new();
        let root = ObjectPath::from("table");
        for relative_path in &listed_paths {
            let object = inner
                .resolve_object(&inner.operation, relative_path, None)
                .await?;
            let location = ObjectPath::parse(format!("table/{relative_path}"))
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
            listed.insert(location.clone(), hudi_object_meta(location, &object));
        }
        let listed_paths: Arc<[String]> = listed_paths.into();
        let store = Arc::new(DeltaRemoteObjectStore {
            root,
            listed: Arc::new(listed),
            mode: Mutex::new(DeltaRemoteStoreMode::Capture(inner.clone())),
        });
        Ok(DeltaTableCapture {
            inner,
            store,
            listed_paths,
            table_prefix: table_relative_prefix.to_owned(),
            max_entries,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn begin_iceberg_table_capture(
        &self,
        metadata_relative_key: &str,
        cancellation: RemoteReadCancellation,
        capture_runtime: CaptureRuntime,
        closure_budget: PaimonRemoteClosureBudget,
        optional_capture_deadline_millis: u64,
        final_validation_reserve_millis: u64,
    ) -> Result<IcebergTableCapture, RemoteAccessError> {
        validate_paimon_relative_path(metadata_relative_key)?;
        let inner = self.begin_table_capture(
            "",
            cancellation,
            capture_runtime,
            closure_budget,
            optional_capture_deadline_millis,
            final_validation_reserve_millis,
            RemoteReadPurpose::IcebergOpen,
        )?;
        let object = inner
            .resolve_object(&inner.operation, metadata_relative_key, None)
            .await?;
        let metadata_location = iceberg_location_for_relative(self, metadata_relative_key)?;
        let metadata_object = IcebergRemoteObject {
            location: metadata_location,
            revision: iceberg_revision_token(&object.revision),
            size: object.len(),
        };
        let metadata_bytes =
            iceberg_read_bound_range(&inner.operation, &object, 0..object.len()).await?;
        let store = Arc::new(IcebergRemoteS3Store {
            scope: self.clone(),
            mode: Mutex::new(IcebergRemoteStoreMode::Capture(inner.clone())),
        });
        Ok(IcebergTableCapture {
            inner,
            store,
            metadata_object,
            metadata_bytes,
            authorized_prefix: iceberg_authorized_prefix(self),
        })
    }

    async fn list_hudi_table_paths(
        &self,
        table_relative_prefix: &str,
        max_entries: usize,
    ) -> Result<Vec<String>, RemoteAccessError> {
        if max_entries == 0 || max_entries > MAX_DIRECTORY_LIST_ITEMS {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        let mut pending = vec![table_relative_prefix.to_owned()];
        let mut files = Vec::new();
        let mut observed = 0_usize;
        while let Some(directory) = pending.pop() {
            let mut page = self
                .list_directory(&directory, MAX_WORKSPACE_LIST_PAGE_SIZE)
                .await?;
            loop {
                for entry in page.entries {
                    observed = observed.checked_add(1).ok_or_else(|| {
                        RemoteAccessError::new(RemoteAccessErrorCode::LogicalRequestLimit)
                    })?;
                    if observed > max_entries {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::UniqueObjectLimit,
                        ));
                    }
                    match entry.kind {
                        RemoteDirectoryEntryKind::Directory
                        | RemoteDirectoryEntryKind::PaimonTableCandidate => {
                            pending.push(entry.relative_path)
                        }
                        RemoteDirectoryEntryKind::File
                        | RemoteDirectoryEntryKind::ParquetCandidate => {
                            let relative = entry
                                .relative_path
                                .strip_prefix(table_relative_prefix)
                                .and_then(|path| path.strip_prefix('/'))
                                .unwrap_or(&entry.relative_path)
                                .to_owned();
                            validate_paimon_relative_path(&relative)?;
                            files.push(relative);
                        }
                    }
                }
                let Some(continuation) = page.continuation else {
                    break;
                };
                page = continuation.next_page().await?;
            }
        }
        files.sort();
        files.dedup();
        if files
            .binary_search_by(|path| path.as_str().cmp(".hoodie/hoodie.properties"))
            .is_err()
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ObjectNotFound,
            ));
        }
        Ok(files)
    }

    async fn list_delta_log_paths(
        &self,
        table_relative_prefix: &str,
        max_entries: usize,
    ) -> Result<Vec<String>, RemoteAccessError> {
        if max_entries == 0 || max_entries > MAX_DIRECTORY_LIST_ITEMS {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        let log_prefix = if table_relative_prefix.is_empty() {
            "_delta_log".to_owned()
        } else {
            contained_directory_prefix("", table_relative_prefix)?;
            format!("{table_relative_prefix}/_delta_log")
        };
        let mut pending = vec![log_prefix];
        let mut files = Vec::new();
        let mut observed = 0_usize;
        while let Some(directory) = pending.pop() {
            let mut page = self
                .list_directory(&directory, MAX_WORKSPACE_LIST_PAGE_SIZE)
                .await?;
            loop {
                for entry in page.entries {
                    observed = observed.checked_add(1).ok_or_else(|| {
                        RemoteAccessError::new(RemoteAccessErrorCode::LogicalRequestLimit)
                    })?;
                    if observed > max_entries {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::UniqueObjectLimit,
                        ));
                    }
                    match entry.kind {
                        RemoteDirectoryEntryKind::Directory
                        | RemoteDirectoryEntryKind::PaimonTableCandidate => {
                            pending.push(entry.relative_path)
                        }
                        RemoteDirectoryEntryKind::File
                        | RemoteDirectoryEntryKind::ParquetCandidate => {
                            let relative = entry
                                .relative_path
                                .strip_prefix(table_relative_prefix)
                                .and_then(|path| path.strip_prefix('/'))
                                .unwrap_or(&entry.relative_path)
                                .to_owned();
                            validate_paimon_relative_path(&relative)?;
                            files.push(relative);
                        }
                    }
                }
                let Some(continuation) = page.continuation else {
                    break;
                };
                page = continuation.next_page().await?;
            }
        }
        files.sort();
        files.dedup();
        if !files.iter().any(|path| is_delta_json_commit(path)) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ObjectNotFound,
            ));
        }
        Ok(files)
    }

    fn begin_read_inner(
        &self,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> RemoteReadOperation {
        RemoteReadOperation {
            scope: Arc::clone(&self.inner),
            budget: Arc::new(OperationBudget::new_with_cancellation(
                purpose,
                Arc::clone(&self.inner.runtime),
                operation_limits(&self.inner.policy, purpose),
                cancellation,
                None,
            )),
            honor_caller_cancellation: true,
            admission_class: RemoteReadAdmissionClass::Ordinary,
        }
    }

    /// Lists one contained directory through bounded ListObjectsV2 pages. Raw
    /// keys and service continuation tokens remain native-only; callers get
    /// only validated immediate structural directories/files. Format
    /// recognition is a separate bounded Workspace operation.
    pub async fn list_directory(
        &self,
        relative_prefix: &str,
        page_size: usize,
    ) -> Result<RemoteDirectoryPage, RemoteAccessError> {
        if !(1..=MAX_WORKSPACE_LIST_PAGE_SIZE).contains(&page_size) {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange));
        }
        let absolute_prefix = contained_directory_prefix(&self.inner.prefix, relative_prefix)?;
        let task = Arc::new(RemoteDirectoryTask {
            owner: Arc::clone(&self.inner),
            absolute_prefix,
            relative_prefix: relative_prefix.to_owned(),
            page_size,
            started: self.inner.runtime.now(),
            logical_requests: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            wire_bytes: AtomicU64::new(0),
            raw_items: AtomicU64::new(0),
            seen_service_tokens: Mutex::new(HashSet::new()),
        });
        task.fetch_service_page(None).await
    }

    /// One on-demand format probe used only when a remote directory is
    /// expanded or activated. Every Paimon table begins with schema ID zero;
    /// the exact Open still validates the selected Snapshot and Schema rather
    /// than trusting this discovery hint.
    pub(crate) async fn is_paimon_table(
        &self,
        relative_prefix: &str,
    ) -> Result<bool, RemoteAccessError> {
        let schema_zero = if relative_prefix.is_empty() {
            "schema/schema-0".to_owned()
        } else {
            contained_directory_prefix("", relative_prefix)?;
            format!("{relative_prefix}/schema/schema-0")
        };
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        match operation.observe(&schema_zero).await {
            Ok(object)
                if object.is_empty() || object.len() > self.inner.policy.maximum_range_bytes =>
            {
                Ok(false)
            }
            Ok(object) => {
                let bytes = operation.read_range(&object, 0..object.len()).await?;
                operation.validate_current_revision(&object).await?;
                let Ok(schema) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                    return Ok(false);
                };
                Ok(
                    schema.get("id").and_then(serde_json::Value::as_i64) == Some(0)
                        && schema
                            .get("version")
                            .and_then(serde_json::Value::as_i64)
                            .is_some()
                        && schema
                            .get("fields")
                            .and_then(serde_json::Value::as_array)
                            .is_some(),
                )
            }
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn is_hudi_table(
        &self,
        relative_prefix: &str,
    ) -> Result<bool, RemoteAccessError> {
        let properties = if relative_prefix.is_empty() {
            ".hoodie/hoodie.properties".to_owned()
        } else {
            contained_directory_prefix("", relative_prefix)?;
            format!("{relative_prefix}/.hoodie/hoodie.properties")
        };
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        let object = match operation.observe(&properties).await {
            Ok(object) if !object.is_empty() && object.len() <= 8 * 1024 * 1024 => object,
            Ok(_) => return Ok(false),
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let bytes = operation.read_range(&object, 0..object.len()).await?;
        operation.validate_current_revision(&object).await?;
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => return Ok(false),
        };
        let values = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect::<BTreeMap<_, _>>();
        Ok(values.contains_key("hoodie.table.name")
            && values.contains_key("hoodie.table.type")
            && (values.contains_key("hoodie.table.version")
                || values.contains_key("hoodie.table.initial.version")))
    }

    pub(crate) async fn is_delta_table(
        &self,
        relative_prefix: &str,
    ) -> Result<bool, RemoteAccessError> {
        let version_zero = if relative_prefix.is_empty() {
            "_delta_log/00000000000000000000.json".to_owned()
        } else {
            contained_directory_prefix("", relative_prefix)?;
            format!("{relative_prefix}/_delta_log/00000000000000000000.json")
        };
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        match operation.observe(&version_zero).await {
            Ok(object) => Ok(!object.is_empty()
                && object.len()
                    <= prisena_delta::DeltaOpenLimits::default().raw_artifact_bytes_each),
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Performs the bounded discovery-only signature check for one listed
    /// object. The exact Open still binds and validates its own immutable
    /// revision; this result only controls whether Explorer offers activation.
    pub(crate) async fn is_iceberg_metadata_file(
        &self,
        relative_key: &str,
    ) -> Result<bool, RemoteAccessError> {
        if !relative_key
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("json"))
        {
            return Ok(false);
        }
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        let object = match operation.observe(relative_key).await {
            Ok(object) => object,
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let limit = prisena_iceberg::IcebergOpenLimits::default().metadata_bytes;
        if object.is_empty() || object.len() > limit {
            return Ok(false);
        }
        let bytes = iceberg_read_bound_range(&operation, &object, 0..object.len()).await?;
        operation.validate_current_revision(&object).await?;
        let metadata = IcebergRemoteObject {
            location: iceberg_location_for_relative(self, relative_key)?,
            revision: iceberg_revision_token(&object.revision),
            size: object.len(),
        };
        Ok(prisena_iceberg::is_remote_iceberg_metadata_candidate(
            &iceberg_authorized_prefix(self),
            &metadata,
            &bytes,
        ))
    }

    pub(crate) async fn is_parquet_file(
        &self,
        relative_key: &str,
    ) -> Result<bool, RemoteAccessError> {
        if !relative_key.rsplit_once('.').is_some_and(|(_, extension)| {
            extension.eq_ignore_ascii_case("parquet") || extension.eq_ignore_ascii_case("pq")
        }) {
            return Ok(false);
        }
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        let object = match operation.observe(relative_key).await {
            Ok(object) => object,
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        if object.len() < 8 {
            return Ok(false);
        }
        let head = operation.read_range(&object, 0..4).await?;
        let tail = operation
            .read_range(&object, object.len().saturating_sub(4)..object.len())
            .await?;
        operation.validate_current_revision(&object).await?;
        Ok(head.as_ref() == b"PAR1" && tail.as_ref() == b"PAR1")
    }

    pub(crate) async fn is_orc_file(&self, relative_key: &str) -> Result<bool, RemoteAccessError> {
        if !relative_key
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("orc"))
        {
            return Ok(false);
        }
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        let object = match operation.observe(relative_key).await {
            Ok(object) => object,
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        if object.len() < 4 {
            return Ok(false);
        }
        let head = operation.read_range(&object, 0..3).await?;
        let postscript_length = operation
            .read_range(&object, object.len() - 1..object.len())
            .await?[0];
        operation.validate_current_revision(&object).await?;
        Ok(head.as_ref() == b"ORC" && postscript_length != 0)
    }

    pub(crate) async fn is_avro_file(&self, relative_key: &str) -> Result<bool, RemoteAccessError> {
        if !relative_key
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("avro"))
        {
            return Ok(false);
        }
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        let object = match operation.observe(relative_key).await {
            Ok(object) => object,
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        if object.len() < 21 {
            return Ok(false);
        }
        let head = operation.read_range(&object, 0..4).await?;
        operation.validate_current_revision(&object).await?;
        Ok(head.as_ref() == b"Obj\x01")
    }

    pub(crate) async fn is_csv_file(&self, relative_key: &str) -> Result<bool, RemoteAccessError> {
        if !relative_key
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("csv"))
        {
            return Ok(false);
        }
        let operation = self.begin_read(RemoteReadPurpose::LiveRead);
        match operation.observe(relative_key).await {
            Ok(object) => {
                operation.validate_current_revision(&object).await?;
                Ok(true)
            }
            Err(error) if error.code() == RemoteAccessErrorCode::ObjectNotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Checks only the mounted bucket through one bounded HeadBucket logical
    /// request. Prefix readability and later object identity are deliberately
    /// not inferred from this proof.
    pub async fn check_mounted_root(&self) -> Result<RemoteReadSummary, RemoteAccessError> {
        let task = MountedRootCheckTask {
            owner: Arc::clone(&self.inner),
            started: self.inner.runtime.now(),
            logical_requests: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            retries: AtomicU64::new(0),
            throttling_retries: AtomicU64::new(0),
            wire_bytes: AtomicU64::new(0),
            last_error: Mutex::new(None),
        };
        match task.execute().await {
            Ok(()) => Ok(task.summary(RemoteReadOutcome::Succeeded)),
            Err(error) => {
                task.record_error(error.code());
                Err(error.with_remote_read_summary(task.summary(RemoteReadOutcome::Failed)))
            }
        }
    }
}

const MAX_WORKSPACE_LIST_PAGE_SIZE: usize = 500;

impl RemoteDirectoryContinuation {
    pub async fn next_page(self) -> Result<RemoteDirectoryPage, RemoteAccessError> {
        match self.next {
            RemoteDirectoryNext::Service { token } => {
                self.task.fetch_service_page(Some(token)).await
            }
            RemoteDirectoryNext::Snapshot { entries, offset } => {
                self.task.charge_logical_request()?;
                self.task.page_snapshot(entries, offset)
            }
        }
    }
}

impl RemoteDirectoryTask {
    async fn fetch_service_page(
        self: &Arc<Self>,
        continuation_token: Option<String>,
    ) -> Result<RemoteDirectoryPage, RemoteAccessError> {
        self.charge_logical_request()?;
        self.check_time()?;
        let parsed = self.dispatch(continuation_token.as_deref()).await?;
        self.raw_items
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(parsed.raw_items as u64)
                    .filter(|next| *next <= MAX_DIRECTORY_LIST_ITEMS as u64)
            })
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::LogicalRequestLimit))?;
        let mut entries = parsed.entries;
        entries.sort_by(|left, right| {
            left.name.cmp(&right.name).then_with(|| {
                remote_directory_entry_order(left.kind)
                    .cmp(&remote_directory_entry_order(right.kind))
            })
        });
        entries.dedup_by(|left, right| {
            left.relative_path == right.relative_path && left.kind == right.kind
        });
        if let Some(token) = parsed.continuation_token {
            if !parsed.service_truncated
                || token.is_empty()
                || token.len() > MAX_OBJECT_LIST_TOKEN_BYTES
                || entries.len() > self.page_size
            {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ProtocolViolation,
                ));
            }
            let inserted = self
                .seen_service_tokens
                .lock()
                .expect("remote directory token lock poisoned")
                .insert(token.clone());
            if !inserted {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ProtocolViolation,
                ));
            }
            return Ok(RemoteDirectoryPage {
                entries,
                truncated: false,
                continuation: Some(RemoteDirectoryContinuation {
                    task: Arc::clone(self),
                    next: RemoteDirectoryNext::Service { token },
                }),
            });
        }
        if parsed.service_truncated {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ProtocolViolation,
            ));
        }
        if entries.len() <= self.page_size {
            return Ok(RemoteDirectoryPage {
                entries,
                truncated: false,
                continuation: None,
            });
        }
        self.page_snapshot(Arc::new(entries), 0)
    }

    fn page_snapshot(
        self: &Arc<Self>,
        entries: Arc<Vec<RemoteDirectoryEntry>>,
        offset: usize,
    ) -> Result<RemoteDirectoryPage, RemoteAccessError> {
        self.owner
            .lease
            .authorize_request()
            .map_err(map_lease_error)?;
        self.check_time()?;
        if offset > entries.len() {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ProtocolViolation,
            ));
        }
        let end = offset.saturating_add(self.page_size).min(entries.len());
        let page = entries[offset..end].to_vec();
        let continuation = (end < entries.len()).then(|| RemoteDirectoryContinuation {
            task: Arc::clone(self),
            next: RemoteDirectoryNext::Snapshot {
                entries,
                offset: end,
            },
        });
        Ok(RemoteDirectoryPage {
            entries: page,
            truncated: false,
            continuation,
        })
    }

    async fn dispatch(
        &self,
        continuation_token: Option<&str>,
    ) -> Result<ParsedObjectListResponse, RemoteAccessError> {
        let mut url = self.owner.list_endpoint.clone();
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("delimiter", "/");
            query.append_pair("list-type", "2");
            query.append_pair("max-keys", &self.page_size.to_string());
            if !self.absolute_prefix.is_empty() {
                query.append_pair("prefix", &self.absolute_prefix);
            }
            if let Some(token) = continuation_token {
                query.append_pair("continuation-token", token);
            }
        }
        let retry_started = self.owner.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            request_attempt = request_attempt.saturating_add(1);
            self.before_attempt()?;
            let permits = self.acquire_attempt_permits().await?;
            let request = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = self.signed_request(&url) => result?,
            };
            let attempt_started = TokioInstant::now();
            let response = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(
                    policy_duration(self.owner.policy.control_attempt_timeout_millis),
                    self.owner.http.execute(request),
                ) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    let (code, retry_kind) = classify_remote_http_error(&error);
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(_) => {
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            Some(RetryKind::Transient),
                            None,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::OperationExpired,
                    ));
                }
            };
            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.owner.runtime.as_ref());
            if status.is_redirection() {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RedirectRejected,
                ));
            }
            let body = self.collect_body(status, response, attempt_started).await?;
            drop(permits);
            if !self.owner.lease.admit_completion() {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            if status.is_success() {
                return parse_object_list_response(
                    &body,
                    &self.absolute_prefix,
                    &self.relative_prefix,
                );
            }
            let (code, retry_kind) = classify_remote_response(status, &body);
            if self
                .should_retry(request_attempt, retry_started, retry_kind, retry_after)
                .await?
            {
                continue;
            }
            return Err(RemoteAccessError::new(code));
        }
    }

    async fn signed_request(&self, url: &Url) -> Result<HttpRequest, RemoteAccessError> {
        let mut request = http::Request::builder()
            .method(Method::GET)
            .uri(url.as_str())
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
            .body(HttpRequestBody::empty())
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
        if self.owner.sign_requests {
            let credential =
                self.owner.credentials.get_credential().await.map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::AuthenticationFailed)
                })?;
            AwsAuthorizer::new(&credential, "s3", &self.owner.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_body(
        &self,
        status: StatusCode,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
    ) -> Result<Bytes, RemoteAccessError> {
        let body_limit = if status.is_success() {
            MAX_BUCKET_DISCOVERY_BODY_BYTES
        } else {
            usize::try_from(self.owner.policy.sanitized_error_body_bytes)
                .expect("validated remote error body fits usize")
        };
        if status.is_success()
            && response
                .headers()
                .get(http::header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<usize>().ok())
                .is_some_and(|length| length > body_limit)
        {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::WireByteLimit));
        }
        let permits =
            u32::try_from(body_limit).expect("remote directory body bound fits semaphore permits");
        let _client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(&self.owner.admission.buffer_bytes).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let _process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(process_buffer()).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let chunk = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(self.response_wait(attempt_started)?, stream.next()) => result,
            }
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk
                .map_err(|error| RemoteAccessError::new(classify_remote_http_error(&error).0))?;
            let remaining = body_limit.saturating_sub(body.len());
            let observed = chunk.len().min(remaining);
            charge(
                &self.wire_bytes,
                chunk.len() as u64,
                MAX_BUCKET_DISCOVERY_BODY_BYTES as u64,
                RemoteCapacityCharge {
                    code: RemoteAccessErrorCode::WireByteLimit,
                    axis: PaimonOptionalCapacityAxis::WireBodyBytes,
                },
            )?;
            if status.is_success() && chunk.len() > remaining {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::WireByteLimit));
            }
            if remaining == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..observed]);
            if body.len() == body_limit && !status.is_success() {
                break;
            }
        }
        Ok(body.freeze())
    }

    fn response_wait(&self, attempt_started: TokioInstant) -> Result<Duration, RemoteAccessError> {
        let task_remaining = REMOTE_DIRECTORY_TASK_LIFETIME
            .checked_sub(self.owner.runtime.elapsed_since(self.started))
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?;
        let attempt_remaining = policy_duration(self.owner.policy.control_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?;
        Ok(task_remaining.min(attempt_remaining))
    }

    fn charge_logical_request(&self) -> Result<(), RemoteAccessError> {
        charge(
            &self.logical_requests,
            1,
            MAX_OBJECT_LIST_SERVICE_PAGES,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::LogicalRequestLimit,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
            },
        )
    }

    fn before_attempt(&self) -> Result<(), RemoteAccessError> {
        self.check_time()?;
        self.owner
            .lease
            .authorize_request()
            .map_err(map_lease_error)?;
        charge(
            &self.attempts,
            1,
            MAX_OBJECT_LIST_ATTEMPTS,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::AttemptLimit,
                axis: PaimonOptionalCapacityAxis::HttpAttempts,
            },
        )
    }

    fn check_time(&self) -> Result<(), RemoteAccessError> {
        if self.owner.runtime.elapsed_since(self.started) > REMOTE_DIRECTORY_TASK_LIFETIME {
            Err(RemoteAccessError::new(
                RemoteAccessErrorCode::OperationExpired,
            ))
        } else {
            Ok(())
        }
    }

    async fn should_retry(
        &self,
        request_attempt: u8,
        retry_started: Duration,
        retry_kind: Option<RetryKind>,
        server_delay: Option<Duration>,
    ) -> Result<bool, RemoteAccessError> {
        let Some(retry_kind) = retry_kind else {
            return Ok(false);
        };
        if request_attempt >= policy_attempts_per_request(&self.owner.policy) {
            return Ok(false);
        }
        self.owner
            .lease
            .authorize_request()
            .map_err(map_lease_error)?;
        let delay = retry_backoff(
            self.owner.runtime.as_ref(),
            request_attempt,
            retry_kind,
            server_delay,
        );
        if self
            .owner
            .runtime
            .elapsed_since(retry_started)
            .saturating_add(delay)
            > policy_duration(self.owner.policy.retry_window_millis)
            || self
                .owner
                .runtime
                .elapsed_since(self.started)
                .saturating_add(delay)
                > REMOTE_DIRECTORY_TASK_LIFETIME
        {
            return Ok(false);
        }
        tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            _ = self.owner.runtime.sleep(delay) => {}
        }
        Ok(true)
    }

    async fn acquire_attempt_permits(&self) -> Result<AttemptPermits, RemoteAccessError> {
        let client_pending = Arc::clone(&self.owner.admission.pending_attempts)
            .try_acquire_owned()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process_pending = Arc::clone(process_pending())
            .try_acquire_owned()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                REMOTE_DIRECTORY_TASK_LIFETIME
                    .saturating_sub(self.owner.runtime.elapsed_since(self.started)),
                Arc::clone(&self.owner.admission.active_attempts).acquire_owned(),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                REMOTE_DIRECTORY_TASK_LIFETIME
                    .saturating_sub(self.owner.runtime.elapsed_since(self.started)),
                Arc::clone(process_active()).acquire_owned(),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        drop(client_pending);
        drop(process_pending);
        Ok(AttemptPermits {
            _client: client,
            _process: process,
        })
    }
}

impl MountedRootCheckTask {
    async fn execute(&self) -> Result<(), RemoteAccessError> {
        charge(
            &self.logical_requests,
            1,
            1,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::LogicalRequestLimit,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
            },
        )?;
        self.check_time()?;

        let retry_started = self.owner.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            request_attempt = request_attempt.saturating_add(1);
            self.before_attempt()?;
            let permits = self.acquire_attempt_permits().await?;
            let request = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = self.signed_request() => result?,
            };
            let attempt_started = TokioInstant::now();
            let response = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(
                    policy_duration(self.owner.policy.control_attempt_timeout_millis),
                    self.owner.http.execute(request),
                ) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    drop(permits);
                    let (code, retry_kind) = classify_remote_http_error(&error);
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(_) => {
                    drop(permits);
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            Some(RetryKind::Transient),
                            None,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::OperationExpired,
                    ));
                }
            };
            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.owner.runtime.as_ref());
            if status.is_redirection() {
                drop(permits);
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RedirectRejected,
                ));
            }
            if status.is_success() {
                drop(response);
                drop(permits);
                if !self.owner.lease.admit_completion() {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                return Ok(());
            }
            let body = self.collect_error_body(response, attempt_started).await?;
            drop(permits);
            if !self.owner.lease.admit_completion() {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            let (code, retry_kind) = classify_remote_response(status, &body);
            if self
                .should_retry(request_attempt, retry_started, retry_kind, retry_after)
                .await?
            {
                continue;
            }
            return Err(RemoteAccessError::new(code));
        }
    }

    async fn signed_request(&self) -> Result<HttpRequest, RemoteAccessError> {
        let mut request = http::Request::builder()
            .method(Method::HEAD)
            .uri(self.owner.list_endpoint.as_str())
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
            .body(HttpRequestBody::empty())
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
        if self.owner.sign_requests {
            let credential =
                self.owner.credentials.get_credential().await.map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::AuthenticationFailed)
                })?;
            AwsAuthorizer::new(&credential, "s3", &self.owner.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_error_body(
        &self,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
    ) -> Result<Bytes, RemoteAccessError> {
        let permits = u32::try_from(MAX_MOUNTED_ROOT_CHECK_ERROR_BODY_BYTES)
            .expect("Mounted Root Check error-body bound fits semaphore permits");
        let _client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(&self.owner.admission.buffer_bytes).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let _process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(process_buffer()).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let chunk = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(self.response_wait(attempt_started)?, stream.next()) => result,
            }
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk
                .map_err(|error| RemoteAccessError::new(classify_remote_http_error(&error).0))?;
            let remaining = MAX_MOUNTED_ROOT_CHECK_ERROR_BODY_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let observed = chunk.len().min(remaining);
            charge(
                &self.wire_bytes,
                chunk.len() as u64,
                MAX_MOUNTED_ROOT_CHECK_WIRE_BYTES,
                RemoteCapacityCharge {
                    code: RemoteAccessErrorCode::WireByteLimit,
                    axis: PaimonOptionalCapacityAxis::WireBodyBytes,
                },
            )?;
            body.extend_from_slice(&chunk[..observed]);
            if observed < chunk.len() || body.len() == MAX_MOUNTED_ROOT_CHECK_ERROR_BODY_BYTES {
                break;
            }
        }
        Ok(body.freeze())
    }

    fn before_attempt(&self) -> Result<(), RemoteAccessError> {
        self.check_time()?;
        self.owner
            .lease
            .authorize_request()
            .map_err(map_lease_error)?;
        charge(
            &self.attempts,
            1,
            MAX_MOUNTED_ROOT_CHECK_ATTEMPTS,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::AttemptLimit,
                axis: PaimonOptionalCapacityAxis::HttpAttempts,
            },
        )
    }

    fn check_time(&self) -> Result<(), RemoteAccessError> {
        self.remaining().map(|_| ())
    }

    fn remaining(&self) -> Result<Duration, RemoteAccessError> {
        MOUNTED_ROOT_CHECK_LIFETIME
            .checked_sub(self.owner.runtime.elapsed_since(self.started))
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))
    }

    fn response_wait(&self, attempt_started: TokioInstant) -> Result<Duration, RemoteAccessError> {
        let attempt_remaining = policy_duration(self.owner.policy.control_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?;
        Ok(self.remaining()?.min(attempt_remaining))
    }

    async fn should_retry(
        &self,
        request_attempt: u8,
        retry_started: Duration,
        retry_kind: Option<RetryKind>,
        server_delay: Option<Duration>,
    ) -> Result<bool, RemoteAccessError> {
        let Some(retry_kind) = retry_kind else {
            return Ok(false);
        };
        if request_attempt >= policy_attempts_per_request(&self.owner.policy) {
            return Ok(false);
        }
        self.owner
            .lease
            .authorize_request()
            .map_err(map_lease_error)?;
        let delay = retry_backoff(
            self.owner.runtime.as_ref(),
            request_attempt,
            retry_kind,
            server_delay,
        );
        if self
            .owner
            .runtime
            .elapsed_since(retry_started)
            .saturating_add(delay)
            >= policy_duration(self.owner.policy.retry_window_millis)
            || self
                .owner
                .runtime
                .elapsed_since(self.started)
                .saturating_add(delay)
                >= MOUNTED_ROOT_CHECK_LIFETIME
        {
            return Ok(false);
        }
        increment_counter(&self.retries, 1)?;
        if retry_kind == RetryKind::Throttled {
            increment_counter(&self.throttling_retries, 1)?;
        }
        tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            _ = self.owner.runtime.sleep(delay) => {}
        }
        Ok(true)
    }

    async fn acquire_attempt_permits(&self) -> Result<AttemptPermits, RemoteAccessError> {
        let client_pending = Arc::clone(&self.owner.admission.pending_attempts)
            .try_acquire_owned()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process_pending = Arc::clone(process_pending())
            .try_acquire_owned()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.remaining()?,
                Arc::clone(&self.owner.admission.active_attempts).acquire_owned(),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                self.remaining()?,
                Arc::clone(process_active()).acquire_owned(),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        drop(client_pending);
        drop(process_pending);
        Ok(AttemptPermits {
            _client: client,
            _process: process,
        })
    }

    fn record_error(&self, code: RemoteAccessErrorCode) {
        *self
            .last_error
            .lock()
            .expect("Mounted Root Check error lock poisoned") = Some(code);
    }

    fn summary(&self, outcome: RemoteReadOutcome) -> RemoteReadSummary {
        let byte_limited = outcome == RemoteReadOutcome::Failed
            && matches!(
                *self
                    .last_error
                    .lock()
                    .expect("Mounted Root Check error lock poisoned"),
                Some(RemoteAccessErrorCode::WireByteLimit)
            );
        RemoteReadSummary {
            policy_version: self.owner.policy.policy_version,
            operation: RemoteReadSummaryOperation::MountedRootCheck,
            outcome,
            logical_requests: self.logical_requests.load(Ordering::Acquire),
            http_attempts: self.attempts.load(Ordering::Acquire),
            retries: self.retries.load(Ordering::Acquire),
            throttling_retries: self.throttling_retries.load(Ordering::Acquire),
            admitted_source_bytes: 0,
            wire_body_bytes: self.wire_bytes.load(Ordering::Acquire),
            coalescing_overread_bytes: 0,
            discarded_late_body_bytes: 0,
            list_pages: 0,
            list_items: 0,
            unique_objects: 0,
            cache_hit_requests: 0,
            cache_hit_bytes: 0,
            cache_miss_requests: 0,
            cache_joins: 0,
            cache_insertions: 0,
            cache_evictions: 0,
            cache_bypasses: 0,
            limiting_axis: None,
            byte_limited,
            warnings: Vec::new(),
            omitted_warning_count: 0,
        }
    }
}

impl S3BucketDiscoveryClient {
    pub fn from_lease(
        lease: ConnectionDiscoveryLease,
        policy: RemoteReadBudgetPolicy,
    ) -> Result<Self, BucketDiscoveryError> {
        Self::from_lease_with_runtime(lease, policy, system_remote_runtime())
    }

    fn from_lease_with_runtime(
        lease: ConnectionDiscoveryLease,
        policy: RemoteReadBudgetPolicy,
        runtime: Arc<dyn RemoteExecutionRuntime>,
    ) -> Result<Self, BucketDiscoveryError> {
        Self::from_lease_with_runtime_and_http(lease, policy, runtime, None)
    }

    fn from_lease_with_runtime_and_http(
        lease: ConnectionDiscoveryLease,
        policy: RemoteReadBudgetPolicy,
        runtime: Arc<dyn RemoteExecutionRuntime>,
        http: Option<HttpClient>,
    ) -> Result<Self, BucketDiscoveryError> {
        if !policy_is_valid(&policy) {
            return Err(BucketDiscoveryError::new(
                BucketDiscoveryErrorCode::InvalidRequest,
            ));
        }
        install_process_transport_policy(&policy.transport);
        lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        let material = lease.remote_material();
        let transport = match http {
            Some(http) => build_discovery_transport_with_http(&material, http)?,
            None => build_discovery_transport(&material, &policy)?,
        };
        let addressing = material.addressing;
        let aws_region_resolution_allowed =
            matches!(&material.endpoint, ConnectionEndpoint::AwsRegional { .. });
        let admission = connection_admission(&material.connection_id, &policy.transport);
        let snapshot_revision = ConnectionRevisionKey {
            connection_id: material.connection_id.clone(),
            connection_revision: material.connection_revision.clone(),
        };
        let cache_lifetime = cache_revision_lifetime(ConnectionRevisionCacheKey {
            connection_id: material.connection_id.clone(),
            connection_revision: material.connection_revision.clone(),
        });
        Ok(Self {
            inner: Arc::new(DiscoveryBoundS3 {
                lease,
                http: transport.http,
                credentials: transport.credentials,
                sign_requests: transport.sign_requests,
                endpoint: transport.endpoint,
                addressing,
                aws_region_resolution_allowed,
                signing_region: transport.signing_region,
                region_filter_must_match_endpoint: transport.region_filter_must_match_endpoint,
                connection_revision: material.connection_revision,
                policy,
                runtime,
                admission,
                snapshot_pool: Arc::clone(legacy_snapshot_pool()),
                snapshot_revision,
                _cache_lifetime: cache_lifetime,
            }),
        })
    }

    pub async fn discover_buckets(
        &self,
        name_prefix: Option<String>,
        region_filter: Option<String>,
        page_size: usize,
    ) -> Result<BucketDiscoveryResult, BucketDiscoveryError> {
        validate_bucket_discovery_request(
            &self.inner,
            name_prefix.as_deref(),
            region_filter.as_deref(),
            page_size,
        )?;
        let task = Arc::new(BucketDiscoveryTask {
            owner: Arc::clone(&self.inner),
            name_prefix,
            region_filter,
            page_size,
            logical_requests: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            service_items: AtomicU64::new(0),
            seen_service_tokens: Mutex::new(HashSet::new()),
        });
        let page_started = task.owner.runtime.now();
        task.fetch_service_page(None, page_started).await
    }

    /// Resolves only the AWS-reported region for one validated bucket name.
    /// A successful result remains independent of bucket readability: AWS may
    /// disclose `x-amz-bucket-region` on a denied HeadBucket response.
    pub async fn resolve_aws_bucket_region(
        &self,
        bucket: &str,
    ) -> Result<BucketRegionResolution, BucketDiscoveryError> {
        let bucket_endpoint = aws_bucket_region_endpoint(&self.inner, bucket)?;
        let task = BucketRegionResolutionTask {
            owner: Arc::clone(&self.inner),
            bucket_endpoint,
            started: self.inner.runtime.now(),
            logical_requests: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            retries: AtomicU64::new(0),
            throttling_retries: AtomicU64::new(0),
            wire_bytes: AtomicU64::new(0),
            last_error: Mutex::new(None),
        };
        match task.execute().await {
            Ok(region) => Ok(BucketRegionResolution {
                connection_revision: task.owner.connection_revision.clone(),
                region,
                remote_read_summary: task.summary(RemoteReadOutcome::Succeeded),
            }),
            Err(error) => {
                task.record_error(error.code());
                Err(error.with_remote_read_summary(task.summary(RemoteReadOutcome::Failed)))
            }
        }
    }
}

fn aws_bucket_region_endpoint(
    owner: &DiscoveryBoundS3,
    bucket: &str,
) -> Result<Url, BucketDiscoveryError> {
    if !owner.aws_region_resolution_allowed {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::Unsupported,
        ));
    }
    if !is_valid_bucket(bucket, owner.addressing) {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::InvalidRequest,
        ));
    }
    let mut endpoint = owner.endpoint.clone();
    match owner.addressing {
        Addressing::PathStyle => endpoint.set_path(&format!("/{bucket}/")),
        Addressing::VirtualHostedStyle => {
            let host = endpoint.host_str().ok_or_else(|| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest)
            })?;
            endpoint
                .set_host(Some(&format!("{bucket}.{host}")))
                .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest))?;
            endpoint.set_path("/");
        }
    }
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    Ok(endpoint)
}

impl BucketRegionResolutionTask {
    async fn execute(&self) -> Result<String, BucketDiscoveryError> {
        self.logical_requests
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.checked_add(1).filter(|next| *next <= 1)
            })
            .map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::LogicalRequestLimit)
            })?;
        self.check_time()?;

        let retry_started = self.owner.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            request_attempt = request_attempt.saturating_add(1);
            self.before_attempt()?;
            let permits = self.acquire_attempt_permits().await?;
            let request = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = self.signed_request() => result?,
            };
            let attempt_started = TokioInstant::now();
            let response = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = timeout(
                    policy_duration(self.owner.policy.control_attempt_timeout_millis),
                    self.owner.http.execute(request),
                ) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    drop(permits);
                    let (code, retry_kind) = classify_discovery_http_error(&error);
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(BucketDiscoveryError::new(code));
                }
                Err(_) => {
                    drop(permits);
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            Some(RetryKind::Transient),
                            None,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Timeout));
                }
            };
            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.owner.runtime.as_ref());
            if !self.owner.lease.admit_completion() {
                drop(response);
                drop(permits);
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            match parse_aws_bucket_region_header(response.headers()) {
                Ok(Some(region)) => {
                    drop(response);
                    drop(permits);
                    return Ok(region);
                }
                Err(error) => {
                    drop(response);
                    drop(permits);
                    return Err(error);
                }
                Ok(None) => {}
            }
            if status.is_redirection() {
                drop(response);
                drop(permits);
                return Err(BucketDiscoveryError::new(
                    BucketDiscoveryErrorCode::RedirectRejected,
                ));
            }
            if status.is_success() {
                drop(response);
                drop(permits);
                return Err(BucketDiscoveryError::new(
                    BucketDiscoveryErrorCode::InvalidResponse,
                ));
            }
            let body = self.collect_error_body(response, attempt_started).await?;
            drop(permits);
            if !self.owner.lease.admit_completion() {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            let (code, retry_kind) = classify_discovery_response(status, &body);
            if self
                .should_retry(request_attempt, retry_started, retry_kind, retry_after)
                .await?
            {
                continue;
            }
            return Err(BucketDiscoveryError::new(code));
        }
    }

    async fn signed_request(&self) -> Result<HttpRequest, BucketDiscoveryError> {
        let mut request = http::Request::builder()
            .method(Method::HEAD)
            .uri(self.bucket_endpoint.as_str())
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
            .body(HttpRequestBody::empty())
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest))?;
        if self.owner.sign_requests {
            let credential = self.owner.credentials.get_credential().await.map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::CredentialUnavailable)
            })?;
            AwsAuthorizer::new(&credential, "s3", &self.owner.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_error_body(
        &self,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
    ) -> Result<Bytes, BucketDiscoveryError> {
        let permits = u32::try_from(MAX_BUCKET_REGION_RESOLUTION_ERROR_BODY_BYTES)
            .expect("bucket-region error-body bound fits semaphore permits");
        let _client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(&self.owner.admission.buffer_bytes).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        let _process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                self.response_wait(attempt_started)?,
                Arc::clone(process_buffer()).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let chunk = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = timeout(self.response_wait(attempt_started)?, stream.next()) => result,
            }
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk.map_err(|error| {
                BucketDiscoveryError::new(classify_discovery_http_error(&error).0)
            })?;
            let remaining =
                MAX_BUCKET_REGION_RESOLUTION_ERROR_BODY_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let observed = chunk.len().min(remaining);
            self.wire_bytes
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                    current
                        .checked_add(chunk.len() as u64)
                        .filter(|next| *next <= MAX_BUCKET_REGION_RESOLUTION_WIRE_BYTES)
                })
                .map_err(|_| {
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                        .limited_by(RemoteReadLimitingAxis::WireBodyBytes, true)
                })?;
            body.extend_from_slice(&chunk[..observed]);
            if observed < chunk.len() || body.len() == MAX_BUCKET_REGION_RESOLUTION_ERROR_BODY_BYTES
            {
                break;
            }
        }
        Ok(body.freeze())
    }

    fn before_attempt(&self) -> Result<(), BucketDiscoveryError> {
        self.check_time()?;
        self.owner
            .lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        self.attempts
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(1)
                    .filter(|next| *next <= MAX_BUCKET_REGION_RESOLUTION_ATTEMPTS)
            })
            .map(|_| ())
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::AttemptLimit))
    }

    fn check_time(&self) -> Result<(), BucketDiscoveryError> {
        self.remaining().map(|_| ())
    }

    fn remaining(&self) -> Result<Duration, BucketDiscoveryError> {
        BUCKET_REGION_RESOLUTION_LIFETIME
            .checked_sub(self.owner.runtime.elapsed_since(self.started))
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))
    }

    fn response_wait(
        &self,
        attempt_started: TokioInstant,
    ) -> Result<Duration, BucketDiscoveryError> {
        let attempt_remaining = policy_duration(self.owner.policy.control_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::Timeout))?;
        Ok(self.remaining()?.min(attempt_remaining))
    }

    async fn should_retry(
        &self,
        request_attempt: u8,
        retry_started: Duration,
        retry_kind: Option<RetryKind>,
        server_delay: Option<Duration>,
    ) -> Result<bool, BucketDiscoveryError> {
        let Some(retry_kind) = retry_kind else {
            return Ok(false);
        };
        if request_attempt >= policy_attempts_per_request(&self.owner.policy) {
            return Ok(false);
        }
        self.owner
            .lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        let delay = retry_backoff(
            self.owner.runtime.as_ref(),
            request_attempt,
            retry_kind,
            server_delay,
        );
        if self
            .owner
            .runtime
            .elapsed_since(retry_started)
            .saturating_add(delay)
            >= policy_duration(self.owner.policy.retry_window_millis)
            || self
                .owner
                .runtime
                .elapsed_since(self.started)
                .saturating_add(delay)
                >= BUCKET_REGION_RESOLUTION_LIFETIME
        {
            return Ok(false);
        }
        increment_counter(&self.retries, 1)
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::AttemptLimit))?;
        if retry_kind == RetryKind::Throttled {
            increment_counter(&self.throttling_retries, 1)
                .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::AttemptLimit))?;
        }
        tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            _ = self.owner.runtime.sleep(delay) => {}
        }
        Ok(true)
    }

    async fn acquire_attempt_permits(&self) -> Result<AttemptPermits, BucketDiscoveryError> {
        let client_pending = Arc::clone(&self.owner.admission.pending_attempts)
            .try_acquire_owned()
            .map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable)
            })?;
        let process_pending = Arc::clone(process_pending())
            .try_acquire_owned()
            .map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable)
            })?;
        let client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                self.remaining()?,
                Arc::clone(&self.owner.admission.active_attempts).acquire_owned(),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        let process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                self.remaining()?,
                Arc::clone(process_active()).acquire_owned(),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        drop(client_pending);
        drop(process_pending);
        Ok(AttemptPermits {
            _client: client,
            _process: process,
        })
    }

    fn record_error(&self, code: BucketDiscoveryErrorCode) {
        *self
            .last_error
            .lock()
            .expect("bucket-region error lock poisoned") = Some(code);
    }

    fn summary(&self, outcome: RemoteReadOutcome) -> RemoteReadSummary {
        let byte_limited = outcome == RemoteReadOutcome::Failed
            && matches!(
                *self
                    .last_error
                    .lock()
                    .expect("bucket-region error lock poisoned"),
                Some(BucketDiscoveryErrorCode::ResponseTooLarge)
            );
        RemoteReadSummary {
            policy_version: self.owner.policy.policy_version,
            operation: RemoteReadSummaryOperation::BucketRegionResolution,
            outcome,
            logical_requests: self.logical_requests.load(Ordering::Acquire),
            http_attempts: self.attempts.load(Ordering::Acquire),
            retries: self.retries.load(Ordering::Acquire),
            throttling_retries: self.throttling_retries.load(Ordering::Acquire),
            admitted_source_bytes: 0,
            wire_body_bytes: self.wire_bytes.load(Ordering::Acquire),
            coalescing_overread_bytes: 0,
            discarded_late_body_bytes: 0,
            list_pages: 0,
            list_items: 0,
            unique_objects: 0,
            cache_hit_requests: 0,
            cache_hit_bytes: 0,
            cache_miss_requests: 0,
            cache_joins: 0,
            cache_insertions: 0,
            cache_evictions: 0,
            cache_bypasses: 0,
            limiting_axis: byte_limited.then_some(RemoteReadLimitingAxis::WireBodyBytes),
            byte_limited,
            warnings: Vec::new(),
            omitted_warning_count: 0,
        }
    }
}

fn parse_aws_bucket_region_header(
    headers: &HeaderMap,
) -> Result<Option<String>, BucketDiscoveryError> {
    let mut values = headers.get_all("x-amz-bucket-region").iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::InvalidResponse,
        ));
    }
    let region = value
        .to_str()
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse))?;
    if !is_valid_region(region) {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::InvalidResponse,
        ));
    }
    Ok(Some(region.to_owned()))
}

impl BucketDiscoveryContinuation {
    /// Consumes this cursor so one remote continuation token cannot be replayed
    /// accidentally by a shell cursor registry.
    pub async fn next_page(self) -> Result<BucketDiscoveryResult, BucketDiscoveryError> {
        let page_started = self.task.owner.runtime.now();
        match self.next {
            BucketDiscoveryNext::Service { token } => {
                self.task
                    .fetch_service_page(Some(token), page_started)
                    .await
            }
            BucketDiscoveryNext::Snapshot(snapshot) => {
                self.task.page_snapshot(*snapshot, page_started)
            }
        }
    }
}

impl BucketDiscoveryTask {
    async fn fetch_service_page(
        self: &Arc<Self>,
        continuation_token: Option<String>,
        page_started: Duration,
    ) -> Result<BucketDiscoveryResult, BucketDiscoveryError> {
        let wire_bytes = AtomicU64::new(0);
        let throttling_retries = AtomicU64::new(0);
        let mut accounting = BucketDiscoveryPageAccounting {
            logical_request_admitted: false,
            attempts_before: self.attempts.load(Ordering::Acquire),
            source_bytes: 0,
            list_items: 0,
            throttling_retries: &throttling_retries,
            wire_bytes: &wire_bytes,
        };
        self.charge_logical_request()
            .map_err(|error| self.account_discovery_error(error, &accounting))?;
        accounting.logical_request_admitted = true;
        self.check_time(page_started)
            .map_err(|error| self.account_discovery_error(error, &accounting))?;
        let parsed = self
            .dispatch(
                continuation_token.as_deref(),
                page_started,
                &throttling_retries,
                &wire_bytes,
            )
            .await
            .map_err(|error| self.account_discovery_error(error, &accounting))?;
        accounting.source_bytes = parsed.source_bytes;
        let mut buckets = parsed
            .buckets
            .into_iter()
            .filter(|bucket| {
                self.name_prefix
                    .as_ref()
                    .is_none_or(|prefix| bucket.name.starts_with(prefix))
            })
            .collect::<Vec<_>>();
        buckets.sort_by(|left, right| left.name.cmp(&right.name));
        buckets.dedup_by(|left, right| left.name == right.name);
        accounting.list_items = buckets.len() as u64;
        self.service_items
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(buckets.len() as u64)
                    .filter(|next| *next <= MAX_BUCKET_DISCOVERY_ITEMS as u64)
            })
            .map_err(|_| {
                self.account_discovery_error(
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                        .limited_by(RemoteReadLimitingAxis::ListItems, false),
                    &accounting,
                )
            })?;
        if buckets.len() > MAX_BUCKET_DISCOVERY_ITEMS {
            return Err(self.account_discovery_error(
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                    .limited_by(RemoteReadLimitingAxis::ListItems, false),
                &accounting,
            ));
        }
        let remote_read_summary =
            self.discovery_summary(RemoteReadOutcome::Succeeded, &accounting, false);

        if let Some(token) = parsed.continuation_token {
            if token.is_empty()
                || token.len() > MAX_BUCKET_DISCOVERY_TOKEN_BYTES
                || buckets.len() > MAX_BUCKET_DISCOVERY_PAGE_SIZE
            {
                return Err(self.account_discovery_error(
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidContinuation),
                    &accounting,
                ));
            }
            let inserted = self
                .seen_service_tokens
                .lock()
                .expect("bucket discovery token lock poisoned")
                .insert(token.clone());
            if !inserted {
                return Err(self.account_discovery_error(
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidContinuation),
                    &accounting,
                ));
            }
            if buckets.len() > self.page_size {
                return self
                    .start_snapshot(
                        buckets,
                        Some(token),
                        BucketPagingSemantics::ServiceContinuation,
                        remote_read_summary,
                        page_started,
                    )
                    .map_err(|error| self.account_discovery_error(error, &accounting));
            }
            return Ok(BucketDiscoveryResult {
                page: BucketDiscoveryPage {
                    connection_revision: self.owner.connection_revision.clone(),
                    buckets,
                    paging: BucketPagingSemantics::ServiceContinuation,
                    has_more: true,
                },
                continuation: Some(BucketDiscoveryContinuation {
                    task: Arc::clone(self),
                    next: BucketDiscoveryNext::Service { token },
                }),
                remote_read_summary,
            });
        }

        let was_service_continuation = continuation_token.is_some();
        if buckets.len() <= self.page_size {
            return Ok(BucketDiscoveryResult {
                page: BucketDiscoveryPage {
                    connection_revision: self.owner.connection_revision.clone(),
                    buckets,
                    paging: if was_service_continuation {
                        BucketPagingSemantics::ServiceContinuation
                    } else {
                        BucketPagingSemantics::BoundedSnapshot
                    },
                    has_more: false,
                },
                continuation: None,
                remote_read_summary,
            });
        }

        self.start_snapshot(
            buckets,
            None,
            if was_service_continuation {
                BucketPagingSemantics::ServiceContinuation
            } else {
                BucketPagingSemantics::BoundedSnapshot
            },
            remote_read_summary,
            page_started,
        )
        .map_err(|error| self.account_discovery_error(error, &accounting))
    }

    fn start_snapshot(
        self: &Arc<Self>,
        mut buckets: Vec<BucketCandidate>,
        service_token: Option<String>,
        paging: BucketPagingSemantics,
        remote_read_summary: RemoteReadSummary,
        page_started: Duration,
    ) -> Result<BucketDiscoveryResult, BucketDiscoveryError> {
        for bucket in &mut buckets {
            bucket.name.shrink_to_fit();
            if let Some(region) = &mut bucket.region {
                region.shrink_to_fit();
            }
        }
        buckets.shrink_to_fit();
        let retained_bytes = legacy_snapshot_retained_bytes(&buckets)?;
        let admission = self
            .owner
            .snapshot_pool
            .admit(self.owner.snapshot_revision.clone(), retained_bytes)?;
        self.page_snapshot(
            BucketDiscoverySnapshot {
                buckets: Arc::new(buckets),
                offset: 0,
                service_token,
                paging,
                admission,
                remote_read_summary,
            },
            page_started,
        )
    }

    fn page_snapshot(
        self: &Arc<Self>,
        snapshot: BucketDiscoverySnapshot,
        page_started: Duration,
    ) -> Result<BucketDiscoveryResult, BucketDiscoveryError> {
        let BucketDiscoverySnapshot {
            buckets,
            offset,
            service_token,
            paging,
            admission,
            remote_read_summary,
        } = snapshot;
        self.owner
            .lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        self.check_time(page_started)?;
        if offset > buckets.len() {
            return Err(BucketDiscoveryError::new(
                BucketDiscoveryErrorCode::InvalidContinuation,
            ));
        }
        let end = offset.saturating_add(self.page_size).min(buckets.len());
        let page = buckets[offset..end].to_vec();
        let continuation = if end < buckets.len() {
            Some(BucketDiscoveryContinuation {
                task: Arc::clone(self),
                next: BucketDiscoveryNext::Snapshot(Box::new(BucketDiscoverySnapshot {
                    buckets,
                    offset: end,
                    service_token,
                    paging,
                    admission,
                    remote_read_summary: remote_read_summary.clone(),
                })),
            })
        } else {
            service_token.map(|token| BucketDiscoveryContinuation {
                task: Arc::clone(self),
                next: BucketDiscoveryNext::Service { token },
            })
        };
        Ok(BucketDiscoveryResult {
            page: BucketDiscoveryPage {
                connection_revision: self.owner.connection_revision.clone(),
                buckets: page,
                paging,
                has_more: continuation.is_some(),
            },
            continuation,
            remote_read_summary,
        })
    }

    fn account_discovery_error(
        &self,
        error: BucketDiscoveryError,
        accounting: &BucketDiscoveryPageAccounting<'_>,
    ) -> BucketDiscoveryError {
        let byte_limited = error.byte_limited;
        let list_items = error.list_items_observed.unwrap_or(accounting.list_items);
        let limiting_axis = error.limiting_axis.or_else(|| match error.code() {
            BucketDiscoveryErrorCode::LogicalRequestLimit => {
                Some(RemoteReadLimitingAxis::ListPages)
            }
            BucketDiscoveryErrorCode::AttemptLimit => Some(RemoteReadLimitingAxis::HttpAttempts),
            BucketDiscoveryErrorCode::OperationExpired | BucketDiscoveryErrorCode::Timeout => {
                Some(RemoteReadLimitingAxis::OperationDeadline)
            }
            _ => None,
        });
        let mut summary = self.discovery_summary(
            RemoteReadOutcome::Failed,
            &BucketDiscoveryPageAccounting {
                list_items,
                ..*accounting
            },
            byte_limited,
        );
        summary.limiting_axis = limiting_axis;
        error.with_remote_read_summary(summary)
    }

    fn discovery_summary(
        &self,
        outcome: RemoteReadOutcome,
        accounting: &BucketDiscoveryPageAccounting<'_>,
        byte_limited: bool,
    ) -> RemoteReadSummary {
        let http_attempts = self
            .attempts
            .load(Ordering::Acquire)
            .saturating_sub(accounting.attempts_before);
        RemoteReadSummary {
            policy_version: self.owner.policy.policy_version,
            operation: RemoteReadSummaryOperation::BucketDiscovery,
            outcome,
            logical_requests: u64::from(accounting.logical_request_admitted),
            http_attempts,
            retries: http_attempts.saturating_sub(1),
            throttling_retries: accounting.throttling_retries.load(Ordering::Acquire),
            admitted_source_bytes: accounting.source_bytes,
            wire_body_bytes: accounting.wire_bytes.load(Ordering::Acquire),
            coalescing_overread_bytes: 0,
            discarded_late_body_bytes: 0,
            list_pages: u64::from(accounting.logical_request_admitted),
            list_items: accounting.list_items,
            unique_objects: 0,
            cache_hit_requests: 0,
            cache_hit_bytes: 0,
            cache_miss_requests: 0,
            cache_joins: 0,
            cache_insertions: 0,
            cache_evictions: 0,
            cache_bypasses: 0,
            limiting_axis: None,
            byte_limited,
            warnings: Vec::new(),
            omitted_warning_count: 0,
        }
    }

    async fn dispatch(
        &self,
        continuation_token: Option<&str>,
        page_started: Duration,
        throttling_retries: &AtomicU64,
        wire_bytes: &AtomicU64,
    ) -> Result<ParsedBucketResponse, BucketDiscoveryError> {
        let mut url = self.owner.endpoint.clone();
        {
            let mut query = url.query_pairs_mut();
            if let Some(region) = &self.region_filter {
                query.append_pair("bucket-region", region);
            }
            if let Some(token) = continuation_token {
                query.append_pair("continuation-token", token);
            }
            query.append_pair("max-buckets", &MAX_BUCKET_DISCOVERY_PAGE_SIZE.to_string());
            if let Some(prefix) = &self.name_prefix {
                query.append_pair("prefix", prefix);
            }
        }

        let retry_started = self.owner.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            request_attempt = request_attempt.saturating_add(1);
            self.before_attempt(page_started)?;
            let permits = self.acquire_attempt_permits(page_started).await?;
            let request = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = self.signed_request(&url) => result?,
            };
            let attempt_started = TokioInstant::now();
            let response = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = timeout(
                    policy_duration(self.owner.policy.control_attempt_timeout_millis),
                    self.owner.http.execute(request),
                ) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    let (code, retry_kind) = classify_discovery_http_error(&error);
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            page_started,
                            retry_kind,
                            None,
                            throttling_retries,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(BucketDiscoveryError::new(code));
                }
                Err(_) => {
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            page_started,
                            Some(RetryKind::Transient),
                            None,
                            throttling_retries,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Timeout));
                }
            };
            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.owner.runtime.as_ref());
            if status.is_redirection() {
                return Err(BucketDiscoveryError::new(
                    BucketDiscoveryErrorCode::RedirectRejected,
                ));
            }
            let body = self
                .collect_body(status, response, page_started, attempt_started, wire_bytes)
                .await?;
            drop(permits);
            if !self.owner.lease.admit_completion() {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            if status.is_success() {
                let mut parsed = parse_bucket_response(&body)?;
                parsed.source_bytes = body.len() as u64;
                return Ok(parsed);
            }
            let failure = classify_discovery_response(status, &body);
            if self
                .should_retry(
                    request_attempt,
                    retry_started,
                    page_started,
                    failure.1,
                    retry_after,
                    throttling_retries,
                )
                .await?
            {
                continue;
            }
            return Err(BucketDiscoveryError::new(failure.0));
        }
    }

    async fn signed_request(&self, url: &Url) -> Result<HttpRequest, BucketDiscoveryError> {
        let mut request = http::Request::builder()
            .method(Method::GET)
            .uri(url.as_str())
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
            .body(HttpRequestBody::empty())
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest))?;
        if self.owner.sign_requests {
            let credential = self.owner.credentials.get_credential().await.map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::CredentialUnavailable)
            })?;
            AwsAuthorizer::new(&credential, "s3", &self.owner.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_body(
        &self,
        status: StatusCode,
        response: object_store::client::HttpResponse,
        page_started: Duration,
        attempt_started: TokioInstant,
        wire_bytes: &AtomicU64,
    ) -> Result<Bytes, BucketDiscoveryError> {
        let body_limit = if status.is_success() {
            MAX_BUCKET_DISCOVERY_BODY_BYTES
        } else {
            usize::try_from(self.owner.policy.sanitized_error_body_bytes)
                .expect("validated remote error body fits usize")
        };
        if status.is_success()
            && response
                .headers()
                .get(http::header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<usize>().ok())
                .is_some_and(|length| length > body_limit)
        {
            return Err(
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                    .limited_by(RemoteReadLimitingAxis::WireBodyBytes, true),
            );
        }
        let _buffers = self
            .acquire_body_permits(body_limit, page_started, attempt_started)
            .await?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let (remaining, expiry_code) = self.response_wait(page_started, attempt_started)?;
            let chunk = tokio::select! {
                biased;
                _ = self.owner.lease.wait_for_revocation() => {
                    return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
                }
                result = timeout(remaining, stream.next()) => result,
            }
            .map_err(|_| BucketDiscoveryError::new(expiry_code))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk.map_err(|error| {
                let (code, _) = classify_discovery_http_error(&error);
                BucketDiscoveryError::new(code)
            })?;
            let remaining = body_limit.saturating_sub(body.len());
            let observed = chunk.len().min(remaining);
            let accounted = chunk.len();
            wire_bytes
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                    current
                        .checked_add(accounted as u64)
                        .filter(|next| *next <= MAX_BUCKET_DISCOVERY_PAGE_WIRE_BYTES)
                })
                .map_err(|_| {
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                        .limited_by(RemoteReadLimitingAxis::WireBodyBytes, true)
                })?;
            if status.is_success() && accounted > remaining {
                return Err(
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge)
                        .limited_by(RemoteReadLimitingAxis::WireBodyBytes, true),
                );
            }
            if remaining == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..observed]);
            if body.len() == body_limit && !status.is_success() {
                break;
            }
        }
        Ok(body.freeze())
    }

    fn charge_logical_request(&self) -> Result<(), BucketDiscoveryError> {
        self.logical_requests
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(1)
                    .filter(|next| *next <= MAX_BUCKET_DISCOVERY_SERVICE_PAGES)
            })
            .map(|_| ())
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::LogicalRequestLimit))
    }

    fn before_attempt(&self, page_started: Duration) -> Result<(), BucketDiscoveryError> {
        self.check_time(page_started)?;
        self.owner
            .lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        self.attempts
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(1)
                    .filter(|next| *next <= MAX_BUCKET_DISCOVERY_ATTEMPTS)
            })
            .map(|_| ())
            .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::AttemptLimit))
    }

    fn check_time(&self, page_started: Duration) -> Result<(), BucketDiscoveryError> {
        if self.owner.runtime.elapsed_since(page_started) > BUCKET_DISCOVERY_PAGE_LIFETIME {
            Err(BucketDiscoveryError::new(
                BucketDiscoveryErrorCode::OperationExpired,
            ))
        } else {
            Ok(())
        }
    }

    async fn should_retry(
        &self,
        request_attempt: u8,
        retry_started: Duration,
        page_started: Duration,
        retry_kind: Option<RetryKind>,
        server_delay: Option<Duration>,
        throttling_retries: &AtomicU64,
    ) -> Result<bool, BucketDiscoveryError> {
        let Some(retry_kind) = retry_kind else {
            return Ok(false);
        };
        if request_attempt >= policy_attempts_per_request(&self.owner.policy) {
            return Ok(false);
        }
        self.owner
            .lease
            .authorize_request()
            .map_err(map_discovery_lease_error)?;
        let delay = retry_backoff(
            self.owner.runtime.as_ref(),
            request_attempt,
            retry_kind,
            server_delay,
        );
        if self
            .owner
            .runtime
            .elapsed_since(retry_started)
            .saturating_add(delay)
            > policy_duration(self.owner.policy.retry_window_millis)
            || self
                .owner
                .runtime
                .elapsed_since(page_started)
                .saturating_add(delay)
                > BUCKET_DISCOVERY_PAGE_LIFETIME
        {
            return Ok(false);
        }
        if retry_kind == RetryKind::Throttled {
            increment_counter(throttling_retries, 1)
                .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::AttemptLimit))?;
        }
        tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            _ = self.owner.runtime.sleep(delay) => {}
        }
        Ok(true)
    }

    async fn acquire_attempt_permits(
        &self,
        page_started: Duration,
    ) -> Result<AttemptPermits, BucketDiscoveryError> {
        let client_pending = Arc::clone(&self.owner.admission.pending_attempts)
            .try_acquire_owned()
            .map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable)
            })?;
        let process_pending = Arc::clone(process_pending())
            .try_acquire_owned()
            .map_err(|_| {
                BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable)
            })?;
        let client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                BUCKET_DISCOVERY_PAGE_LIFETIME
                    .saturating_sub(self.owner.runtime.elapsed_since(page_started)),
                Arc::clone(&self.owner.admission.active_attempts).acquire_owned(),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        let process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                BUCKET_DISCOVERY_PAGE_LIFETIME
                    .saturating_sub(self.owner.runtime.elapsed_since(page_started)),
                Arc::clone(process_active()).acquire_owned(),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        drop(client_pending);
        drop(process_pending);
        Ok(AttemptPermits {
            _client: client,
            _process: process,
        })
    }

    async fn acquire_body_permits(
        &self,
        body_limit: usize,
        page_started: Duration,
        attempt_started: TokioInstant,
    ) -> Result<BufferPermits, BucketDiscoveryError> {
        let permits =
            u32::try_from(body_limit).expect("discovery body bound fits semaphore permits");
        let (remaining, expiry_code) = self.response_wait(page_started, attempt_started)?;
        let client = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(&self.owner.admission.buffer_bytes).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(expiry_code))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        let (remaining, expiry_code) = self.response_wait(page_started, attempt_started)?;
        let process = tokio::select! {
            biased;
            _ = self.owner.lease.wait_for_revocation() => {
                return Err(BucketDiscoveryError::new(BucketDiscoveryErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(process_buffer()).acquire_many_owned(permits),
            ) => result,
        }
        .map_err(|_| BucketDiscoveryError::new(expiry_code))?
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
        Ok(BufferPermits {
            _client: client,
            _process: process,
            _open_capture: None,
        })
    }

    fn response_wait(
        &self,
        page_started: Duration,
        attempt_started: TokioInstant,
    ) -> Result<(Duration, BucketDiscoveryErrorCode), BucketDiscoveryError> {
        let page_remaining = BUCKET_DISCOVERY_PAGE_LIFETIME
            .checked_sub(self.owner.runtime.elapsed_since(page_started))
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::OperationExpired))?;
        let attempt_remaining = policy_duration(self.owner.policy.control_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::Timeout))?;
        if page_remaining <= attempt_remaining {
            Ok((page_remaining, BucketDiscoveryErrorCode::OperationExpired))
        } else {
            Ok((attempt_remaining, BucketDiscoveryErrorCode::Timeout))
        }
    }
}

impl RemoteReadOperation {
    fn with_admission_class(&self, admission_class: RemoteReadAdmissionClass) -> Self {
        let mut operation = self.clone();
        operation.admission_class = admission_class;
        operation
    }

    fn reserve_final_freeze(
        &self,
        requested: FinalFreezeLedgerReservation,
    ) -> Result<(), RemoteAccessError> {
        let installed = {
            let mut admission = self
                .budget
                .final_freeze_admission
                .lock()
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
            if admission.is_none() {
                self.scope
                    .admission
                    .final_freeze_reservations
                    .fetch_add(1, Ordering::AcqRel);
                PROCESS_FINAL_FREEZE_RESERVATIONS.fetch_add(1, Ordering::AcqRel);
                *admission = Some(Arc::clone(&self.scope.admission));
                true
            } else {
                false
            }
        };
        if let Err(error) = self.budget.reserve_final_freeze(requested) {
            if installed {
                release_final_freeze_admission(&self.budget);
            }
            return Err(error);
        }
        Ok(())
    }

    pub async fn observe(&self, relative_key: &str) -> Result<BoundS3Object, RemoteAccessError> {
        let outcome = self.observe_inner(relative_key).await;
        if let Err(error) = &outcome {
            self.budget.record_error(error.code());
        }
        outcome
    }

    async fn observe_inner(&self, relative_key: &str) -> Result<BoundS3Object, RemoteAccessError> {
        let path = contained_path(&self.scope.prefix, relative_key)?;
        self.budget.charge_logical_request(self.admission_class)?;
        self.budget.admit_object(&path)?;
        let meta = self.execute_object_head(&path, None).await?;
        let revision = ObjectRevision::from_observation(meta)?;
        Ok(BoundS3Object {
            owner: Arc::clone(&self.scope),
            path,
            revision,
        })
    }

    async fn execute_object_head(
        &self,
        path: &ObjectPath,
        expected: Option<&ObjectRevision>,
    ) -> Result<ObjectMeta, RemoteAccessError> {
        let retry_started = self.scope.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            request_attempt += 1;
            self.before_attempt()?;
            let permits = self.acquire_attempt_permits().await?;
            let request = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = self.signed_object_head_request(path, expected) => result?,
            };
            let attempt_started = TokioInstant::now();
            let (remaining, timeout_code) = self.control_response_wait(attempt_started)?;
            let response = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(remaining, self.scope.http.execute(request)) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    drop(permits);
                    let (code, retry_kind) = classify_remote_http_error(&error);
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(_) => {
                    drop(permits);
                    if timeout_code == RemoteAccessErrorCode::OperationExpired {
                        return Err(RemoteAccessError::new(timeout_code));
                    }
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            Some(RetryKind::Transient),
                            None,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(timeout_code));
                }
            };
            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.scope.runtime.as_ref());
            if status.is_redirection() {
                drop(permits);
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RedirectRejected,
                ));
            }
            if status == StatusCode::OK {
                let meta =
                    object_meta_from_head_response(path, response.headers()).map_err(|error| {
                        if expected.is_some()
                            && error.code() == RemoteAccessErrorCode::RevisionGuardUnavailable
                        {
                            RemoteAccessError::new(RemoteAccessErrorCode::RevisionGuardUnsupported)
                        } else {
                            error
                        }
                    })?;
                drop(response);
                drop(permits);
                self.check_caller_cancellation()?;
                if let Some(expected) = expected {
                    expected.validate_response(&meta)?;
                }
                if !self.scope.lease.admit_completion() {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                return Ok(meta);
            }
            let body = self
                .collect_object_head_error_body(response, attempt_started)
                .await?;
            drop(permits);
            if !self.scope.lease.admit_completion() {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            let (code, retry_kind) = classify_remote_response(status, &body);
            let code = expected
                .map(|revision| revision.qualify_not_found(code))
                .unwrap_or(code);
            if self
                .should_retry(request_attempt, retry_started, retry_kind, retry_after)
                .await?
            {
                continue;
            }
            return Err(RemoteAccessError::new(code));
        }
    }

    async fn signed_object_head_request(
        &self,
        path: &ObjectPath,
        expected: Option<&ObjectRevision>,
    ) -> Result<HttpRequest, RemoteAccessError> {
        let mut url = object_head_url(&self.scope.list_endpoint, path)?;
        let mut builder = http::Request::builder()
            .method(Method::HEAD)
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        match expected {
            Some(ObjectRevision::VersionQualified { version, .. }) => {
                url.query_pairs_mut().append_pair("versionId", version);
            }
            Some(ObjectRevision::EtagConditioned { etag, .. }) => {
                builder = builder.header(IF_MATCH, etag);
            }
            None => {}
        }
        let mut request = builder
            .uri(url.as_str())
            .body(HttpRequestBody::empty())
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))?;
        if self.scope.sign_requests {
            let credential =
                self.scope.credentials.get_credential().await.map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::AuthenticationFailed)
                })?;
            AwsAuthorizer::new(&credential, "s3", &self.scope.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_object_head_error_body(
        &self,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
    ) -> Result<Bytes, RemoteAccessError> {
        let body_limit = usize::try_from(self.scope.policy.sanitized_error_body_bytes)
            .expect("validated remote error body fits usize");
        let (remaining, timeout_code) = self.control_response_wait(attempt_started)?;
        let buffers = timeout(remaining, self.acquire_buffer_permits(body_limit as u64))
            .await
            .map_err(|_| RemoteAccessError::new(timeout_code))??;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let (remaining, timeout_code) = self.control_response_wait(attempt_started)?;
            let chunk = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(remaining, stream.next()) => result,
            }
            .map_err(|_| RemoteAccessError::new(timeout_code))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk
                .map_err(|error| RemoteAccessError::new(classify_remote_http_error(&error).0))?;
            let remaining = body_limit.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let observed = chunk.len().min(remaining);
            self.budget
                .charge_wire_bytes(chunk.len() as u64, self.admission_class)?;
            body.extend_from_slice(&chunk[..observed]);
            if observed < chunk.len() || body.len() == body_limit {
                break;
            }
        }
        drop(buffers);
        Ok(body.freeze())
    }

    fn control_response_wait(
        &self,
        attempt_started: TokioInstant,
    ) -> Result<(Duration, RemoteAccessErrorCode), RemoteAccessError> {
        let operation_remaining = self.remaining()?;
        let attempt_remaining = policy_duration(self.scope.policy.control_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?;
        if operation_remaining <= attempt_remaining {
            Ok((operation_remaining, RemoteAccessErrorCode::OperationExpired))
        } else {
            Ok((
                attempt_remaining,
                RemoteAccessErrorCode::EndpointUnavailable,
            ))
        }
    }

    pub async fn read_range(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
    ) -> Result<Bytes, RemoteAccessError> {
        let outcome = self.read_range_inner(object, range).await;
        if let Err(error) = &outcome {
            self.budget.record_error(error.code());
        }
        outcome
    }

    async fn read_range_inner(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
    ) -> Result<Bytes, RemoteAccessError> {
        if !Arc::ptr_eq(&self.scope, &object.owner) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        let length = range
            .end
            .checked_sub(range.start)
            .filter(|length| *length != 0)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
        if length > self.scope.policy.maximum_range_bytes {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::RangeTooLarge));
        }
        if range.end > object.revision.size() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange));
        }
        self.authorize_request()?;
        self.budget.admit_object(&object.path)?;
        self.budget.charge_logical_request(self.admission_class)?;

        let capacity = usize::try_from(length)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
        let mut assembled = BytesMut::with_capacity(capacity);
        for block_range in aligned_cache_blocks(range.clone(), object.revision.size())? {
            let block = self.read_cache_block(object, block_range.clone()).await?;
            let selected_start = range.start.max(block_range.start);
            let selected_end = range.end.min(block_range.end);
            let local_start = usize::try_from(selected_start - block_range.start)
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
            let local_end = usize::try_from(selected_end - block_range.start)
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
            let selected_len = local_end.saturating_sub(local_start);
            let overread = block.len().saturating_sub(selected_len) as u64;
            self.budget.record_coalescing_overread(overread)?;
            assembled.extend_from_slice(&block[local_start..local_end]);
        }
        if assembled.len() != capacity {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ProtocolViolation,
            ));
        }
        Ok(assembled.freeze())
    }

    async fn read_cache_block(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
    ) -> Result<Bytes, RemoteAccessError> {
        self.authorize_request()?;
        let key = RangeCacheKey {
            namespace: self.scope.cache_namespace.clone(),
            path: object.path.clone(),
            revision: object.revision.clone(),
            start: range.start,
            end: range.end,
        };
        let lookup = process_range_cache()
            .lock()
            .expect("process remote range cache lock poisoned")
            .lookup(key.clone());
        let bytes = match lookup {
            CacheLookup::Hit(bytes) => {
                self.budget.record_cache_hit(bytes.len() as u64)?;
                bytes
            }
            CacheLookup::Join(waiter) => {
                self.budget.record_cache_join()?;
                self.await_cache_flight(waiter).await?
            }
            CacheLookup::Leader(waiter) => {
                self.budget.record_cache_miss()?;
                let flight = Arc::clone(&waiter.flight);
                let mut operation = self.clone();
                operation.honor_caller_cancellation = false;
                let object = object.clone();
                let task_key = key.clone();
                let task_flight = Arc::clone(&flight);
                let task_range = range.clone();
                let task = tokio::spawn(async move {
                    let mut outcome = operation
                        .fetch_guarded_range(&object, task_range)
                        .await
                        .map_err(|error| error.code());
                    if outcome.is_ok()
                        && let Err(error) = operation.authorize_request()
                    {
                        outcome = Err(error.code());
                    }
                    let mut cache = process_range_cache()
                        .lock()
                        .expect("process remote range cache lock poisoned");
                    let mut state = task_flight
                        .state
                        .lock()
                        .expect("remote range-cache flight lock poisoned");
                    if state.canceled || state.waiters == 0 {
                        outcome = Err(RemoteAccessErrorCode::OperationExpired);
                    } else if !operation.scope.lease.admit_completion() {
                        outcome = Err(RemoteAccessErrorCode::Revoked);
                    } else if let Ok(bytes) = &outcome {
                        let admission = cache.insert(task_key.clone(), bytes.clone());
                        if admission.inserted {
                            let _ = operation.budget.record_cache_insertion();
                        }
                        if admission.evictions != 0 {
                            let _ = operation.budget.record_cache_evictions(admission.evictions);
                        }
                        if admission.bypassed {
                            let _ = operation.budget.record_cache_bypass();
                        }
                    }
                    state.outcome = Some(outcome);
                    state.task.take();
                    cache.finish_flight(&task_key, &task_flight);
                    drop(state);
                    drop(cache);
                    task_flight.ready.notify_waiters();
                });
                install_cache_flight_task(&key, &flight, task.abort_handle());
                drop(task);
                self.await_cache_flight(waiter).await?
            }
        };
        self.authorize_request()?;
        self.budget.charge_source_bytes(bytes.len() as u64)?;
        Ok(bytes)
    }

    async fn await_cache_flight(
        &self,
        waiter: CacheFlightWaiter,
    ) -> Result<Bytes, RemoteAccessError> {
        let remaining = self.budget.remaining()?;
        tokio::select! {
            biased;
            _ = self.budget.canceled() => {
                Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled))
            }
            _ = self.scope.lease.wait_for_revocation() => {
                Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked))
            }
            result = timeout(remaining, waiter.wait()) => {
                result
                    .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
                    .map_err(RemoteAccessError::new)
            }
        }
    }

    async fn fetch_guarded_range(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
    ) -> Result<Bytes, RemoteAccessError> {
        let length = range.end - range.start;
        let retry_started = self.scope.runtime.now();
        let mut request_attempt = 0_u8;
        loop {
            let open_capture = self.reserve_open_capture(length)?;
            request_attempt += 1;
            self.before_attempt()?;
            let permits = self.acquire_attempt_permits().await?;
            let request = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = self.signed_guarded_range_request(object, range.clone()) => result?,
            };
            let attempt_started = TokioInstant::now();
            let (remaining, timeout_code) = self.range_response_wait(attempt_started)?;
            let response = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(remaining, self.scope.http.execute(request)) => result,
            };
            let response = match response {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    drop(permits);
                    let (mut code, retry_kind) = classify_guarded_range_http_error(&error);
                    if retry_kind.is_some() && code == RemoteAccessErrorCode::OperationExpired {
                        code = RemoteAccessErrorCode::EndpointUnavailable;
                    }
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(_) => {
                    drop(permits);
                    if timeout_code == RemoteAccessErrorCode::OperationExpired {
                        return Err(RemoteAccessError::new(timeout_code));
                    }
                    if self
                        .should_retry(
                            request_attempt,
                            retry_started,
                            Some(RetryKind::Transient),
                            None,
                        )
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::EndpointUnavailable,
                    ));
                }
            };

            let status = response.status();
            let retry_after = retry_after_delay(response.headers(), self.scope.runtime.as_ref());
            if status.is_redirection() {
                drop(response);
                drop(permits);
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RedirectRejected,
                ));
            }

            if status != StatusCode::PARTIAL_CONTENT {
                if status.is_success() {
                    drop(response);
                    drop(permits);
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::RangeUnsupported,
                    ));
                }
                drop(open_capture);
                let body = self
                    .collect_guarded_range_error_body(response, attempt_started)
                    .await;
                drop(permits);
                let body = match body {
                    Ok(body) => body,
                    Err(GuardedRangeAttemptError::Http(error)) => {
                        let (mut code, retry_kind) = classify_guarded_range_http_error(&error);
                        if retry_kind.is_some() && code == RemoteAccessErrorCode::OperationExpired {
                            code = RemoteAccessErrorCode::EndpointUnavailable;
                        }
                        if self
                            .should_retry(request_attempt, retry_started, retry_kind, None)
                            .await?
                        {
                            continue;
                        }
                        return Err(RemoteAccessError::new(code));
                    }
                    Err(GuardedRangeAttemptError::Retryable(code, retry_kind)) => {
                        if self
                            .should_retry(request_attempt, retry_started, Some(retry_kind), None)
                            .await?
                        {
                            continue;
                        }
                        return Err(RemoteAccessError::new(code));
                    }
                    Err(GuardedRangeAttemptError::Terminal(code)) => {
                        return Err(RemoteAccessError::new(code));
                    }
                };
                if !self.scope.lease.admit_completion() {
                    return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
                }
                let (code, retry_kind) = classify_remote_response(status, &body);
                let code = object.revision.qualify_not_found(code);
                if self
                    .should_retry(request_attempt, retry_started, retry_kind, retry_after)
                    .await?
                {
                    continue;
                }
                return Err(RemoteAccessError::new(code));
            }

            let result = self
                .collect_guarded_range_success(
                    object,
                    range.clone(),
                    response,
                    attempt_started,
                    open_capture,
                )
                .await;
            drop(permits);
            let (meta, returned_range, bytes) = match result {
                Ok(value) => value,
                Err(GuardedRangeAttemptError::Http(error)) => {
                    let (mut code, retry_kind) = classify_guarded_range_http_error(&error);
                    if retry_kind.is_some() && code == RemoteAccessErrorCode::OperationExpired {
                        code = RemoteAccessErrorCode::EndpointUnavailable;
                    }
                    if self
                        .should_retry(request_attempt, retry_started, retry_kind, None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(GuardedRangeAttemptError::Retryable(code, retry_kind)) => {
                    if self
                        .should_retry(request_attempt, retry_started, Some(retry_kind), None)
                        .await?
                    {
                        continue;
                    }
                    return Err(RemoteAccessError::new(code));
                }
                Err(GuardedRangeAttemptError::Terminal(code)) => {
                    return Err(RemoteAccessError::new(code));
                }
            };
            if returned_range != range || bytes.len() as u64 != length {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::RangeUnsupported,
                ));
            }
            object.revision.validate_response(&meta)?;
            self.check_caller_cancellation()?;
            if !self.scope.lease.admit_completion() {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            return Ok(bytes);
        }
    }

    async fn signed_guarded_range_request(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
    ) -> Result<HttpRequest, RemoteAccessError> {
        let inclusive_end = range
            .end
            .checked_sub(1)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
        let mut url = object_head_url(&self.scope.list_endpoint, &object.path)?;
        let mut builder = http::Request::builder()
            .method(Method::GET)
            .header(ACCEPT_ENCODING, HeaderValue::from_static("identity"))
            .header(RANGE, format!("bytes={}-{}", range.start, inclusive_end));
        match &object.revision {
            ObjectRevision::VersionQualified { version, .. } => {
                url.query_pairs_mut().append_pair("versionId", version);
            }
            ObjectRevision::EtagConditioned { etag, .. } => {
                builder = builder.header(IF_MATCH, etag);
            }
        }
        let mut request = builder
            .uri(url.as_str())
            .body(HttpRequestBody::empty())
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange))?;
        if self.scope.sign_requests {
            let credential =
                self.scope.credentials.get_credential().await.map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::AuthenticationFailed)
                })?;
            AwsAuthorizer::new(&credential, "s3", &self.scope.signing_region)
                .authorize(&mut request, None);
        }
        Ok(request)
    }

    async fn collect_guarded_range_success(
        &self,
        object: &BoundS3Object,
        range: Range<u64>,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
        open_capture: Option<CaptureReservation>,
    ) -> Result<(ObjectMeta, Range<u64>, Bytes), GuardedRangeAttemptError> {
        let (meta, returned_range) =
            object_meta_from_range_response(&object.path, response.headers())
                .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
        let expected = usize::try_from(range.end - range.start).map_err(|_| {
            GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::RangeTooLarge)
        })?;
        let content_length =
            usize::try_from(returned_range.end - returned_range.start).map_err(|_| {
                GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::RangeUnsupported)
            })?;
        if content_length != expected {
            return Err(GuardedRangeAttemptError::Terminal(
                RemoteAccessErrorCode::RangeUnsupported,
            ));
        }
        let (remaining, timeout_code) = self
            .range_response_wait(attempt_started)
            .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
        let _buffers = timeout(
            remaining,
            self.acquire_buffer_permits_with_capture(expected as u64, open_capture),
        )
        .await
        .map_err(|_| range_timeout_attempt_error(timeout_code))?
        .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::with_capacity(expected);
        loop {
            let (remaining, timeout_code) = self
                .range_response_wait(attempt_started)
                .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
            let chunk = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(remaining, stream.next()) => result,
            }
            .map_err(|_| range_timeout_attempt_error(timeout_code))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk.map_err(GuardedRangeAttemptError::Http)?;
            self.budget
                .charge_wire_bytes(chunk.len() as u64, self.admission_class)
                .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
            if body.len().saturating_add(chunk.len()) > expected {
                return Err(GuardedRangeAttemptError::Terminal(
                    RemoteAccessErrorCode::RangeUnsupported,
                ));
            }
            body.extend_from_slice(&chunk);
        }
        if body.len() != expected {
            return Err(GuardedRangeAttemptError::Terminal(
                RemoteAccessErrorCode::RangeUnsupported,
            ));
        }
        Ok((meta, returned_range, body.freeze()))
    }

    async fn collect_guarded_range_error_body(
        &self,
        response: object_store::client::HttpResponse,
        attempt_started: TokioInstant,
    ) -> Result<Bytes, GuardedRangeAttemptError> {
        let body_limit = usize::try_from(self.scope.policy.sanitized_error_body_bytes)
            .expect("validated remote error body fits usize");
        let (remaining, timeout_code) = self
            .range_response_wait(attempt_started)
            .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
        let _buffers = timeout(remaining, self.acquire_buffer_permits(body_limit as u64))
            .await
            .map_err(|_| range_timeout_attempt_error(timeout_code))?
            .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
        let mut stream = response.into_body().bytes_stream();
        let mut body = BytesMut::new();
        loop {
            let (remaining, timeout_code) = self
                .range_response_wait(attempt_started)
                .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
            let chunk = tokio::select! {
                biased;
                _ = self.canceled() => {
                    return Err(GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::Canceled));
                }
                _ = self.scope.lease.wait_for_revocation() => {
                    return Err(GuardedRangeAttemptError::Terminal(RemoteAccessErrorCode::Revoked));
                }
                result = timeout(remaining, stream.next()) => result,
            }
            .map_err(|_| range_timeout_attempt_error(timeout_code))?;
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk.map_err(GuardedRangeAttemptError::Http)?;
            let remaining = body_limit.saturating_sub(body.len());
            if remaining == 0 {
                break;
            }
            let observed = chunk.len().min(remaining);
            self.budget
                .charge_wire_bytes(chunk.len() as u64, self.admission_class)
                .map_err(|error| GuardedRangeAttemptError::Terminal(error.code()))?;
            body.extend_from_slice(&chunk[..observed]);
            if observed < chunk.len() || body.len() == body_limit {
                break;
            }
        }
        Ok(body.freeze())
    }

    fn range_response_wait(
        &self,
        attempt_started: TokioInstant,
    ) -> Result<(Duration, RemoteAccessErrorCode), RemoteAccessError> {
        let operation_remaining = self.remaining()?;
        let attempt_remaining = policy_duration(self.scope.policy.range_attempt_timeout_millis)
            .checked_sub(attempt_started.elapsed())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?;
        if operation_remaining <= attempt_remaining {
            Ok((operation_remaining, RemoteAccessErrorCode::OperationExpired))
        } else {
            Ok((
                attempt_remaining,
                RemoteAccessErrorCode::EndpointUnavailable,
            ))
        }
    }

    /// Projects only the retained Parquet Overview through the format-native
    /// random-read seam. It does not publish a Session or a complete remote
    /// structure arena.
    pub async fn inspect_parquet_overview(
        &self,
        object: &BoundS3Object,
        session_number: u64,
        policy: &ParquetOpenBudget,
    ) -> Result<ParquetOverview, RemoteParquetOverviewError> {
        if self.budget.purpose != RemoteReadPurpose::ParquetOpen {
            return Err(RemoteParquetOverviewError::new(
                RemoteParquetOverviewErrorCode::InvalidOperationPurpose,
            ));
        }
        if !Arc::ptr_eq(&self.scope, &object.owner) {
            return Err(RemoteParquetOverviewError::new(
                RemoteParquetOverviewErrorCode::InvalidObjectBinding,
            ));
        }
        let reader = GuardedParquetReader {
            operation: self,
            object,
            last_remote_error: Mutex::new(None),
        };
        let source_name = object
            .path
            .filename()
            .unwrap_or("remote.parquet")
            .to_owned();
        let source_path = format!("s3://{}/{}", self.scope.bucket, object.path.as_ref());
        let provenance = RemoteParquetOverviewProvenance {
            source_name,
            source_path,
            source_revision: make_scoped_id("remote-revision", session_number),
            modified_at: object
                .revision
                .last_modified()
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        };
        match inspect_parquet_overview_from_random_access(
            &reader,
            provenance,
            session_number,
            policy,
        )
        .await
        {
            Ok(overview) => Ok(overview),
            Err(_) => {
                let remote = reader
                    .last_remote_error
                    .lock()
                    .expect("guarded Parquet reader error lock poisoned")
                    .take();
                Err(RemoteParquetOverviewError::new(match remote {
                    Some(code) => RemoteParquetOverviewErrorCode::Remote(code),
                    None => RemoteParquetOverviewErrorCode::InvalidParquet,
                }))
            }
        }
    }

    /// Capture the complete admitted Parquet structure through this operation's
    /// one bound Object Revision. No transport capability is retained by the
    /// format subject; the composing Session owns `object` for later reads.
    pub async fn inspect_parquet(
        &self,
        object: &BoundS3Object,
        session_number: u64,
        policy: &ParquetOpenBudget,
    ) -> Result<(ParquetSubject, ParquetOverview), RemoteParquetOverviewError> {
        if self.budget.purpose != RemoteReadPurpose::ParquetOpen {
            return Err(RemoteParquetOverviewError::new(
                RemoteParquetOverviewErrorCode::InvalidOperationPurpose,
            ));
        }
        if !Arc::ptr_eq(&self.scope, &object.owner) {
            return Err(RemoteParquetOverviewError::new(
                RemoteParquetOverviewErrorCode::InvalidObjectBinding,
            ));
        }
        let reader = GuardedParquetReader {
            operation: self,
            object,
            last_remote_error: Mutex::new(None),
        };
        let source_name = object
            .path
            .filename()
            .unwrap_or("remote.parquet")
            .to_owned();
        let provenance = RemoteParquetOverviewProvenance {
            source_name,
            source_path: format!("s3://{}/{}", self.scope.bucket, object.path.as_ref()),
            source_revision: make_scoped_id("remote-revision", session_number),
            modified_at: object
                .revision
                .last_modified()
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        };
        let captured =
            inspect_parquet_file_from_random_access(&reader, provenance, session_number, policy)
                .await;
        let (subject, overview) = match captured {
            Ok(captured) => captured,
            Err(_) => {
                let remote = reader
                    .last_remote_error
                    .lock()
                    .expect("guarded Parquet reader error lock poisoned")
                    .take();
                return Err(RemoteParquetOverviewError::new(match remote {
                    Some(code) => RemoteParquetOverviewErrorCode::Remote(code),
                    None => RemoteParquetOverviewErrorCode::InvalidParquet,
                }));
            }
        };
        self.validate_current_revision(object)
            .await
            .map_err(|error| {
                RemoteParquetOverviewError::new(RemoteParquetOverviewErrorCode::Remote(
                    error.code(),
                ))
            })?;
        Ok((subject, overview))
    }

    /// Final Open witness check. It is version/condition-qualified just like a
    /// range and publishes no body.
    pub async fn validate_current_revision(
        &self,
        object: &BoundS3Object,
    ) -> Result<(), RemoteAccessError> {
        let outcome = self.validate_current_revision_inner(object).await;
        if let Err(error) = &outcome {
            self.budget.record_error(error.code());
        }
        outcome
    }

    async fn validate_current_revision_inner(
        &self,
        object: &BoundS3Object,
    ) -> Result<(), RemoteAccessError> {
        if !Arc::ptr_eq(&self.scope, &object.owner) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        self.budget.admit_object(&object.path)?;
        self.budget.charge_logical_request(self.admission_class)?;
        self.execute_object_head(&object.path, Some(&object.revision))
            .await
            .map(|_| ())
    }

    /// Create a format-facing reader that shares this exact operation budget.
    /// It is intentionally available only for an already-bound object owned by
    /// the same capability.
    pub fn parquet_reader(
        &self,
        object: &BoundS3Object,
    ) -> Result<BoundS3ParquetReader, RemoteAccessError> {
        if !Arc::ptr_eq(&self.scope, &object.owner) {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::InvalidObjectKey,
            ));
        }
        Ok(BoundS3ParquetReader {
            operation: self.clone(),
            object: object.clone(),
        })
    }

    pub fn budget_snapshot(&self) -> RemoteReadBudgetSnapshot {
        self.budget.snapshot()
    }

    /// Retains only this operation's bounded counter ledger, not its lease or
    /// object-store scope.
    pub fn progress_handle(&self) -> RemoteReadProgressHandle {
        RemoteReadProgressHandle {
            policy_version: self.scope.policy.policy_version,
            budget: Arc::clone(&self.budget),
        }
    }

    pub fn successful_summary(&self) -> RemoteReadSummary {
        self.budget.summary(
            self.scope.policy.policy_version,
            RemoteReadOutcome::Succeeded,
        )
    }

    pub fn failed_summary(&self) -> RemoteReadSummary {
        self.budget
            .summary(self.scope.policy.policy_version, RemoteReadOutcome::Failed)
    }

    pub fn last_error_code(&self) -> Option<RemoteAccessErrorCode> {
        *self
            .budget
            .last_error
            .lock()
            .expect("remote operation error lock poisoned")
    }

    fn check_caller_cancellation(&self) -> Result<(), RemoteAccessError> {
        self.budget.check_admission_class(self.admission_class)?;
        if self.honor_caller_cancellation {
            self.budget.check_cancellation()
        } else {
            Ok(())
        }
    }

    fn check_time(&self) -> Result<(), RemoteAccessError> {
        self.check_caller_cancellation()?;
        self.remaining().map(|_| ())
    }

    fn remaining(&self) -> Result<Duration, RemoteAccessError> {
        self.check_caller_cancellation()?;
        self.budget.remaining_time()
    }

    async fn canceled(&self) {
        if self.honor_caller_cancellation {
            self.budget.canceled().await;
        } else {
            std::future::pending::<()>().await;
        }
    }

    fn authorize_request(&self) -> Result<(), RemoteAccessError> {
        self.check_caller_cancellation()?;
        self.scope.lease.authorize_request().map_err(|error| {
            process_range_cache()
                .lock()
                .expect("process remote range cache lock poisoned")
                .purge_revision(&self.scope.cache_namespace.connection_revision);
            map_lease_error(error)
        })
    }

    fn before_attempt(&self) -> Result<(), RemoteAccessError> {
        self.check_time()?;
        self.authorize_request()?;
        self.budget.charge_attempt(self.admission_class)
    }

    async fn should_retry(
        &self,
        request_attempt: u8,
        retry_started: Duration,
        retry_kind: Option<RetryKind>,
        server_delay: Option<Duration>,
    ) -> Result<bool, RemoteAccessError> {
        let Some(retry_kind) = retry_kind else {
            return Ok(false);
        };
        if request_attempt >= policy_attempts_per_request(&self.scope.policy) {
            return Ok(false);
        }
        self.authorize_request()?;
        let delay = retry_backoff(
            self.scope.runtime.as_ref(),
            request_attempt,
            retry_kind,
            server_delay,
        );
        if self
            .scope
            .runtime
            .elapsed_since(retry_started)
            .saturating_add(delay)
            > policy_duration(self.scope.policy.retry_window_millis)
        {
            return Ok(false);
        }
        let remaining = self.remaining()?;
        if delay > remaining {
            return Ok(false);
        }
        self.budget.record_retry(retry_kind)?;
        tokio::select! {
            biased;
            _ = self.canceled() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
            }
            _ = self.scope.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            _ = self.scope.runtime.sleep(delay) => {}
        }
        Ok(true)
    }

    async fn acquire_attempt_permits(&self) -> Result<AttemptPermits, RemoteAccessError> {
        let preserve_client = self.admission_class != RemoteReadAdmissionClass::RequiredFreeze
            && self
                .scope
                .admission
                .final_freeze_reservations
                .load(Ordering::Acquire)
                > 0;
        let preserve_process = self.admission_class != RemoteReadAdmissionClass::RequiredFreeze
            && PROCESS_FINAL_FREEZE_RESERVATIONS.load(Ordering::Acquire) > 0;
        let client_permits = if preserve_client { 2 } else { 1 };
        let process_permits = if preserve_process { 2 } else { 1 };
        let client_pending = Arc::clone(&self.scope.admission.pending_attempts)
            .try_acquire_many_owned(client_permits)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process_pending = Arc::clone(process_pending())
            .try_acquire_many_owned(process_permits)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let remaining = self.remaining()?;
        let client = tokio::select! {
            biased;
            _ = self.canceled() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
            }
            _ = self.scope.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(&self.scope.admission.active_attempts)
                    .acquire_many_owned(client_permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let remaining = self.remaining()?;
        let process = tokio::select! {
            biased;
            _ = self.canceled() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
            }
            _ = self.scope.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(process_active()).acquire_many_owned(process_permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let client = one_attempt_permit(client, preserve_client);
        let process = one_attempt_permit(process, preserve_process);
        drop(one_attempt_permit(client_pending, preserve_client));
        drop(one_attempt_permit(process_pending, preserve_process));
        Ok(AttemptPermits {
            _client: client,
            _process: process,
        })
    }

    async fn acquire_buffer_permits(&self, bytes: u64) -> Result<BufferPermits, RemoteAccessError> {
        let open_capture = self.reserve_open_capture(bytes)?;
        self.acquire_buffer_permits_with_capture(bytes, open_capture)
            .await
    }

    fn reserve_open_capture(
        &self,
        bytes: u64,
    ) -> Result<Option<CaptureReservation>, RemoteAccessError> {
        self.budget
            .open_capture_runtime
            .as_ref()
            .map(|runtime| {
                runtime
                    .reserve(ResourceDelta::default().working_bytes(bytes))
                    .map_err(map_capture_failure)
            })
            .transpose()
    }

    async fn acquire_buffer_permits_with_capture(
        &self,
        bytes: u64,
        open_capture: Option<CaptureReservation>,
    ) -> Result<BufferPermits, RemoteAccessError> {
        let permits = u32::try_from(bytes)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RangeTooLarge))?;
        let preserve_client = self.admission_class != RemoteReadAdmissionClass::RequiredFreeze
            && self
                .scope
                .admission
                .final_freeze_reservations
                .load(Ordering::Acquire)
                > 0;
        let preserve_process = self.admission_class != RemoteReadAdmissionClass::RequiredFreeze
            && PROCESS_FINAL_FREEZE_RESERVATIONS.load(Ordering::Acquire) > 0;
        let response_lane = u32::try_from(self.scope.policy.sanitized_error_body_bytes)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        let client_permits = permits
            .checked_add(if preserve_client { response_lane } else { 0 })
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let process_permits = permits
            .checked_add(if preserve_process { response_lane } else { 0 })
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let remaining = self.remaining()?;
        let client = tokio::select! {
            biased;
            _ = self.canceled() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
            }
            _ = self.scope.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(&self.scope.admission.buffer_bytes)
                    .acquire_many_owned(client_permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        let remaining = self.remaining()?;
        let process = tokio::select! {
            biased;
            _ = self.canceled() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled));
            }
            _ = self.scope.lease.wait_for_revocation() => {
                return Err(RemoteAccessError::new(RemoteAccessErrorCode::Revoked));
            }
            result = timeout(
                remaining,
                Arc::clone(process_buffer()).acquire_many_owned(process_permits),
            ) => result,
        }
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))?
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ConcurrencyLimit))?;
        Ok(BufferPermits {
            _client: actual_buffer_permit(client, permits, preserve_client),
            _process: actual_buffer_permit(process, permits, preserve_process),
            _open_capture: open_capture,
        })
    }
}

/// An exact member witness without its old lease, credential generation or closure.
#[derive(Clone)]
pub struct DeferredS3Object {
    binding: DeferredS3Binding,
    path: ObjectPath,
    revision: ObjectRevision,
}
impl DeferredS3Object {
    pub fn access_intent(&self) -> SessionAccessIntent {
        self.binding.access_intent()
    }
    pub(crate) fn bind(&self, lease: AccessLease) -> Result<S3ObjectScope, RemoteAccessError> {
        self.binding.bind(lease)
    }
    pub(crate) fn matches(&self, object: &BoundS3Object) -> bool {
        self.path == object.path
            && self.revision == object.revision
            && self.binding.matches(&S3ObjectScope {
                inner: object.owner.clone(),
            })
    }
    pub fn source_name(&self) -> String {
        self.path.filename().unwrap_or("member").to_owned()
    }
}
impl BoundS3Object {
    pub(crate) fn defer_open(&self) -> DeferredS3Object {
        DeferredS3Object {
            binding: S3ObjectScope {
                inner: self.owner.clone(),
            }
            .defer_open(),
            path: self.path.clone(),
            revision: self.revision.clone(),
        }
    }

    pub(crate) fn source_name(&self, fallback: &str) -> String {
        self.path.filename().unwrap_or(fallback).to_owned()
    }

    pub(crate) fn modified_at(&self) -> String {
        self.revision
            .last_modified()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    }
    pub(crate) fn same_revision_as(&self, other: &Self) -> bool {
        self.path == other.path
            && self.revision == other.revision
            && self.owner.cache_namespace == other.owner.cache_namespace
            && self.owner.mount_id == other.owner.mount_id
            && self.owner.prefix == other.owner.prefix
    }

    pub fn begin_read(&self, purpose: RemoteReadPurpose) -> RemoteReadOperation {
        self.begin_read_inner(purpose, None)
    }

    pub(crate) fn begin_read_with_cancellation(
        &self,
        purpose: RemoteReadPurpose,
        cancellation: RemoteReadCancellation,
    ) -> RemoteReadOperation {
        self.begin_read_inner(purpose, Some(cancellation))
    }

    fn begin_read_inner(
        &self,
        purpose: RemoteReadPurpose,
        cancellation: Option<RemoteReadCancellation>,
    ) -> RemoteReadOperation {
        RemoteReadOperation {
            scope: Arc::clone(&self.owner),
            budget: Arc::new(OperationBudget::new_with_cancellation(
                purpose,
                Arc::clone(&self.owner.runtime),
                operation_limits(&self.owner.policy, purpose),
                cancellation,
                None,
            )),
            honor_caller_cancellation: true,
            admission_class: RemoteReadAdmissionClass::Ordinary,
        }
    }

    pub fn parquet_reader(&self, purpose: RemoteReadPurpose) -> BoundS3ParquetReader {
        BoundS3ParquetReader {
            operation: self.begin_read(purpose),
            object: self.clone(),
        }
    }

    pub(crate) fn parquet_reader_with_cancellation(
        &self,
        purpose: RemoteReadPurpose,
        cancellation: RemoteReadCancellation,
    ) -> BoundS3ParquetReader {
        BoundS3ParquetReader {
            operation: self.begin_read_with_cancellation(purpose, cancellation),
            object: self.clone(),
        }
    }

    pub fn len(&self) -> u64 {
        self.revision.size()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn revision_guarantee(&self) -> ObjectRevisionGuarantee {
        match self.revision {
            ObjectRevision::VersionQualified { .. } => ObjectRevisionGuarantee::VersionQualified,
            ObjectRevision::EtagConditioned { .. } => ObjectRevisionGuarantee::EtagConditioned,
        }
    }
}

impl ParquetRandomAccess for BoundS3ParquetReader {
    fn len(&self) -> u64 {
        self.object.len()
    }

    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            self.operation
                .read_range(&self.object, range)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

impl ObjectRevision {
    fn fingerprint(&self) -> String {
        let (label, identity) = match self {
            Self::VersionQualified { version, .. } => ("version", version.as_bytes()),
            Self::EtagConditioned { etag, .. } => ("etag", etag.as_bytes()),
        };
        let digest = Sha256::digest(identity);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut suffix = String::with_capacity(12);
        for byte in &digest[..6] {
            suffix.push(HEX[usize::from(byte >> 4)] as char);
            suffix.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        format!("{label}·{suffix}")
    }

    fn qualify_not_found(&self, code: RemoteAccessErrorCode) -> RemoteAccessErrorCode {
        if code == RemoteAccessErrorCode::ObjectNotFound
            && matches!(self, Self::VersionQualified { .. })
        {
            RemoteAccessErrorCode::ObjectVersionUnavailable
        } else {
            code
        }
    }

    fn from_observation(meta: ObjectMeta) -> Result<Self, RemoteAccessError> {
        let etag = meta
            .e_tag
            .filter(|etag| is_strong_etag(etag))
            .ok_or_else(|| {
                RemoteAccessError::new(RemoteAccessErrorCode::RevisionGuardUnavailable)
            })?;
        if meta.last_modified.timestamp() == 0 && meta.last_modified.timestamp_subsec_nanos() == 0 {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnavailable,
            ));
        }
        match meta
            .version
            .filter(|version| !version.is_empty() && version != "null")
        {
            Some(version) => Ok(Self::VersionQualified {
                version,
                etag,
                size: meta.size,
                last_modified: meta.last_modified,
            }),
            None => Ok(Self::EtagConditioned {
                etag,
                size: meta.size,
                last_modified: meta.last_modified,
            }),
        }
    }

    fn size(&self) -> u64 {
        match self {
            Self::VersionQualified { size, .. } | Self::EtagConditioned { size, .. } => *size,
        }
    }

    fn last_modified(&self) -> &chrono::DateTime<chrono::Utc> {
        match self {
            Self::VersionQualified { last_modified, .. }
            | Self::EtagConditioned { last_modified, .. } => last_modified,
        }
    }

    fn validate_response(&self, meta: &ObjectMeta) -> Result<(), RemoteAccessError> {
        let requires_version = matches!(self, Self::VersionQualified { .. });
        let identity_complete = meta.e_tag.as_ref().is_some_and(|etag| !etag.is_empty())
            && (!requires_version
                || meta
                    .version
                    .as_ref()
                    .is_some_and(|version| !version.is_empty()))
            && !(meta.last_modified.timestamp() == 0
                && meta.last_modified.timestamp_subsec_nanos() == 0);
        if !identity_complete {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::RevisionGuardUnsupported,
            ));
        }
        let unchanged = match self {
            Self::VersionQualified {
                version,
                etag,
                size,
                last_modified,
            } => {
                meta.version.as_ref() == Some(version)
                    && meta.e_tag.as_ref() == Some(etag)
                    && meta.size == *size
                    && meta.last_modified == *last_modified
            }
            Self::EtagConditioned {
                etag,
                size,
                last_modified,
            } => {
                meta.e_tag.as_ref() == Some(etag)
                    && meta.size == *size
                    && meta.last_modified == *last_modified
            }
        };
        if unchanged {
            Ok(())
        } else {
            Err(RemoteAccessError::new(RemoteAccessErrorCode::ObjectChanged))
        }
    }
}

impl ParquetRandomAccess for GuardedParquetReader<'_> {
    fn len(&self) -> u64 {
        self.object.len()
    }

    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            match self.operation.read_range(self.object, range).await {
                Ok(bytes) => Ok(bytes),
                Err(error) => {
                    *self
                        .last_remote_error
                        .lock()
                        .expect("guarded Parquet reader error lock poisoned") = Some(error.code());
                    Err(error.to_string())
                }
            }
        })
    }
}

impl CacheFlight {
    fn new() -> Self {
        Self {
            state: Mutex::new(CacheFlightState {
                outcome: None,
                waiters: 0,
                canceled: false,
                task: None,
            }),
            ready: Notify::new(),
        }
    }

    async fn wait(&self) -> Result<Bytes, RemoteAccessErrorCode> {
        loop {
            if let Some(outcome) = self
                .state
                .lock()
                .expect("remote range-cache flight lock poisoned")
                .outcome
                .clone()
            {
                return outcome;
            }
            let ready = self.ready.notified();
            if let Some(outcome) = self
                .state
                .lock()
                .expect("remote range-cache flight lock poisoned")
                .outcome
                .clone()
            {
                return outcome;
            }
            ready.await;
        }
    }
}

impl CacheFlightWaiter {
    async fn wait(&self) -> Result<Bytes, RemoteAccessErrorCode> {
        self.flight.wait().await
    }
}

impl Drop for CacheFlightWaiter {
    fn drop(&mut self) {
        let abort = {
            let mut cache = process_range_cache()
                .lock()
                .expect("process remote range cache lock poisoned");
            let mut state = self
                .flight
                .state
                .lock()
                .expect("remote range-cache flight lock poisoned");
            debug_assert_ne!(state.waiters, 0, "registered cache waiter underflow");
            state.waiters = state.waiters.saturating_sub(1);
            if state.waiters == 0 && state.outcome.is_none() {
                state.canceled = true;
                cache.finish_flight(&self.key, &self.flight);
                state.task.take()
            } else {
                None
            }
        };
        if let Some(abort) = abort {
            abort.abort();
        }
    }
}

fn install_cache_flight_task(
    key: &RangeCacheKey,
    flight: &Arc<CacheFlight>,
    abort: tokio::task::AbortHandle,
) {
    let mut pending_abort = Some(abort);
    {
        let mut cache = process_range_cache()
            .lock()
            .expect("process remote range cache lock poisoned");
        let mut state = flight
            .state
            .lock()
            .expect("remote range-cache flight lock poisoned");
        if state.canceled || state.waiters == 0 || state.outcome.is_some() {
            cache.finish_flight(key, flight);
        } else {
            state.task = pending_abort.take();
        }
    }
    if let Some(abort) = pending_abort {
        abort.abort();
    }
}

impl RangeCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            flights: HashMap::new(),
            revision_usage: HashMap::new(),
            bytes: 0,
            clock: 0,
        }
    }

    fn lookup(&mut self, key: RangeCacheKey) -> CacheLookup {
        self.clock = self.clock.saturating_add(1);
        if let Some(block) = self.entries.get_mut(&key) {
            block.last_used = self.clock;
            return CacheLookup::Hit(block.bytes.clone());
        }
        if let Some(flight) = self.flights.get(&key) {
            let flight = Arc::clone(flight);
            flight
                .state
                .lock()
                .expect("remote range-cache flight lock poisoned")
                .waiters += 1;
            return CacheLookup::Join(CacheFlightWaiter { key, flight });
        }
        let flight = Arc::new(CacheFlight::new());
        flight
            .state
            .lock()
            .expect("remote range-cache flight lock poisoned")
            .waiters = 1;
        self.flights.insert(key.clone(), Arc::clone(&flight));
        CacheLookup::Leader(CacheFlightWaiter { key, flight })
    }

    fn insert(&mut self, key: RangeCacheKey, bytes: Bytes) -> CacheAdmission {
        let block_bytes = bytes.len() as u64;
        let policy = process_transport_policy();
        if block_bytes == 0
            || block_bytes > policy.cache_block_bytes
            || block_bytes > policy.process_cache_bytes
            || block_bytes > policy.revision_cache_bytes
        {
            return CacheAdmission {
                inserted: false,
                evictions: 0,
                bypassed: true,
            };
        }
        if self.entries.contains_key(&key) {
            return CacheAdmission {
                inserted: false,
                evictions: 0,
                bypassed: false,
            };
        }

        let revision = key.namespace.connection_revision.clone();
        let mut evictions = 0_u64;
        loop {
            let revision_usage = self
                .revision_usage
                .get(&revision)
                .copied()
                .unwrap_or_default();
            let revision_over = revision_usage.entries >= policy.revision_cache_entries as usize
                || revision_usage.bytes.saturating_add(block_bytes) > policy.revision_cache_bytes;
            let process_over = self.entries.len() >= policy.process_cache_entries as usize
                || self.bytes.saturating_add(block_bytes) > policy.process_cache_bytes;
            if !revision_over && !process_over {
                break;
            }
            let candidate = if revision_over {
                self.least_recently_used(Some(&revision))
            } else {
                self.least_recently_used(None)
            };
            let Some(candidate) = candidate else {
                return CacheAdmission {
                    inserted: false,
                    evictions,
                    bypassed: true,
                };
            };
            self.remove_entry(&candidate);
            evictions = evictions.saturating_add(1);
        }

        self.clock = self.clock.saturating_add(1);
        self.bytes = self.bytes.saturating_add(block_bytes);
        let usage = self.revision_usage.entry(revision).or_default();
        usage.bytes = usage.bytes.saturating_add(block_bytes);
        usage.entries = usage.entries.saturating_add(1);
        self.entries.insert(
            key,
            CachedRangeBlock {
                bytes,
                last_used: self.clock,
            },
        );
        CacheAdmission {
            inserted: true,
            evictions,
            bypassed: false,
        }
    }

    fn least_recently_used(
        &self,
        revision: Option<&ConnectionRevisionCacheKey>,
    ) -> Option<RangeCacheKey> {
        self.entries
            .iter()
            .filter(|(key, _)| {
                revision.is_none_or(|revision| &key.namespace.connection_revision == revision)
            })
            .min_by_key(|(_, block)| block.last_used)
            .map(|(key, _)| key.clone())
    }

    fn remove_entry(&mut self, key: &RangeCacheKey) {
        let Some(block) = self.entries.remove(key) else {
            return;
        };
        let bytes = block.bytes.len() as u64;
        self.bytes = self.bytes.saturating_sub(bytes);
        let revision = &key.namespace.connection_revision;
        if let Some(usage) = self.revision_usage.get_mut(revision) {
            usage.bytes = usage.bytes.saturating_sub(bytes);
            usage.entries = usage.entries.saturating_sub(1);
            if usage.entries == 0 {
                self.revision_usage.remove(revision);
            }
        }
    }

    fn finish_flight(&mut self, key: &RangeCacheKey, flight: &Arc<CacheFlight>) {
        if self
            .flights
            .get(key)
            .is_some_and(|current| Arc::ptr_eq(current, flight))
        {
            self.flights.remove(key);
        }
    }

    fn purge_revision(&mut self, revision: &ConnectionRevisionCacheKey) {
        let keys = self
            .entries
            .keys()
            .filter(|key| &key.namespace.connection_revision == revision)
            .cloned()
            .collect::<Vec<_>>();
        for key in keys {
            self.remove_entry(&key);
        }
    }
}

impl OperationBudget {
    fn new_with_cancellation(
        purpose: RemoteReadPurpose,
        runtime: Arc<dyn RemoteExecutionRuntime>,
        limits: OperationLimits,
        cancellation: Option<RemoteReadCancellation>,
        open_capture_runtime: Option<CaptureRuntime>,
    ) -> Self {
        Self {
            purpose,
            started: runtime.now(),
            runtime,
            limits,
            logical_requests: AtomicU64::new(0),
            attempts: AtomicU64::new(0),
            retries: AtomicU64::new(0),
            throttling_retries: AtomicU64::new(0),
            source_bytes: AtomicU64::new(0),
            wire_bytes: AtomicU64::new(0),
            coalescing_overread_bytes: AtomicU64::new(0),
            discarded_late_body_bytes: AtomicU64::new(0),
            list_pages: AtomicU64::new(0),
            list_items: AtomicU64::new(0),
            unique_objects: Mutex::new(HashSet::new()),
            cache_hit_requests: AtomicU64::new(0),
            cache_hit_bytes: AtomicU64::new(0),
            cache_miss_requests: AtomicU64::new(0),
            cache_joins: AtomicU64::new(0),
            cache_insertions: AtomicU64::new(0),
            cache_evictions: AtomicU64::new(0),
            cache_bypasses: AtomicU64::new(0),
            last_error: Mutex::new(None),
            cancellation,
            open_capture_runtime,
            final_freeze_reservation: Mutex::new(None),
            required_freeze_active: AtomicBool::new(false),
            final_freeze_admission: Mutex::new(None),
        }
    }

    fn remaining(&self) -> Result<Duration, RemoteAccessError> {
        self.check_cancellation()?;
        self.remaining_time()
    }

    fn remaining_time(&self) -> Result<Duration, RemoteAccessError> {
        self.limits
            .duration
            .checked_sub(self.runtime.elapsed_since(self.started))
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::OperationExpired))
    }

    fn check_cancellation(&self) -> Result<(), RemoteAccessError> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(RemoteReadCancellation::is_canceled)
        {
            Err(RemoteAccessError::new(RemoteAccessErrorCode::Canceled))
        } else {
            Ok(())
        }
    }

    fn check_admission_class(
        &self,
        admission_class: RemoteReadAdmissionClass,
    ) -> Result<(), RemoteAccessError> {
        let required_active = self.required_freeze_active.load(Ordering::Acquire);
        if (required_active && admission_class != RemoteReadAdmissionClass::RequiredFreeze)
            || (!required_active && admission_class == RemoteReadAdmissionClass::RequiredFreeze)
        {
            Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ConcurrencyLimit,
            ))
        } else {
            Ok(())
        }
    }

    fn reserve_final_freeze(
        &self,
        requested: FinalFreezeLedgerReservation,
    ) -> Result<(), RemoteAccessError> {
        let mut reservation = self
            .final_freeze_reservation
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        let merged = match *reservation {
            Some(existing) => FinalFreezeLedgerReservation {
                logical_requests: existing.logical_requests.max(requested.logical_requests),
                attempts: existing.attempts.max(requested.attempts),
                wire_bytes: existing.wire_bytes.max(requested.wire_bytes),
            },
            None => requested,
        };
        for (observed, reserved, limit, code, axis) in [
            (
                self.logical_requests.load(Ordering::Acquire),
                merged.logical_requests,
                self.limits.logical_requests,
                RemoteAccessErrorCode::LogicalRequestLimit,
                PaimonOptionalCapacityAxis::LogicalRequests,
            ),
            (
                self.attempts.load(Ordering::Acquire),
                merged.attempts,
                self.limits.attempts,
                RemoteAccessErrorCode::AttemptLimit,
                PaimonOptionalCapacityAxis::HttpAttempts,
            ),
            (
                self.wire_bytes.load(Ordering::Acquire),
                merged.wire_bytes,
                self.limits.wire_bytes,
                RemoteAccessErrorCode::WireByteLimit,
                PaimonOptionalCapacityAxis::WireBodyBytes,
            ),
        ] {
            let attempted = observed.saturating_add(reserved);
            if attempted > limit {
                return Err(RemoteAccessError::new(code).with_optional_capacity(
                    PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::RemoteLedger,
                        axis,
                        attempted,
                        limit,
                    },
                ));
            }
        }
        *reservation = Some(merged);
        Ok(())
    }

    fn begin_required_freeze(self: &Arc<Self>) -> Result<RequiredFreezeGuard, RemoteAccessError> {
        let mut reservation = self
            .final_freeze_reservation
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        if reservation.is_none() {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy));
        }
        if self
            .required_freeze_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ConcurrencyLimit,
            ));
        }
        // The reservation mutex is the transition lock shared with every
        // ledger charge. Publish required-active before consuming the reserve,
        // so an ordinary request can observe neither "no reserve" nor
        // "required inactive" in the transition.
        let _reserved = reservation
            .take()
            .expect("the reservation was checked while holding its transition lock");
        Ok(RequiredFreezeGuard {
            budget: Arc::clone(self),
        })
    }

    fn charge_with_final_freeze_reservation(
        &self,
        counter: &AtomicU64,
        amount: u64,
        axis: fn(FinalFreezeLedgerReservation) -> u64,
        limit: u64,
        admission_class: RemoteReadAdmissionClass,
        capacity: RemoteCapacityCharge,
    ) -> Result<(), RemoteAccessError> {
        let reservation = self
            .final_freeze_reservation
            .lock()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::Revoked))?;
        self.check_admission_class(admission_class)?;
        let reserved = if admission_class == RemoteReadAdmissionClass::RequiredFreeze {
            0
        } else {
            reservation.map(axis).unwrap_or(0)
        };
        let effective_limit = limit
            .checked_sub(reserved)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::InvalidPolicy))?;
        charge(counter, amount, effective_limit, capacity)
    }

    async fn canceled(&self) {
        match &self.cancellation {
            Some(cancellation) => cancellation.canceled().await,
            None => std::future::pending::<()>().await,
        }
    }

    fn charge_logical_request(
        &self,
        admission_class: RemoteReadAdmissionClass,
    ) -> Result<(), RemoteAccessError> {
        self.charge_with_final_freeze_reservation(
            &self.logical_requests,
            1,
            |reservation| reservation.logical_requests,
            self.limits.logical_requests,
            admission_class,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::LogicalRequestLimit,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
            },
        )
    }

    fn charge_source_bytes(&self, source_bytes: u64) -> Result<(), RemoteAccessError> {
        charge(
            &self.source_bytes,
            source_bytes,
            self.limits.source_bytes,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::SourceByteLimit,
                axis: PaimonOptionalCapacityAxis::AdmittedSourceBytes,
            },
        )
    }

    fn record_cache_hit(&self, bytes: u64) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_hit_requests, 1)?;
        increment_counter(&self.cache_hit_bytes, bytes)
    }

    fn record_cache_miss(&self) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_miss_requests, 1)
    }

    fn record_cache_join(&self) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_joins, 1)
    }

    fn record_cache_insertion(&self) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_insertions, 1)
    }

    fn record_cache_evictions(&self, count: u64) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_evictions, count)
    }

    fn record_cache_bypass(&self) -> Result<(), RemoteAccessError> {
        increment_counter(&self.cache_bypasses, 1)
    }

    fn record_retry(&self, retry_kind: RetryKind) -> Result<(), RemoteAccessError> {
        increment_counter(&self.retries, 1)?;
        if retry_kind == RetryKind::Throttled {
            increment_counter(&self.throttling_retries, 1)?;
        }
        Ok(())
    }

    fn record_coalescing_overread(&self, bytes: u64) -> Result<(), RemoteAccessError> {
        increment_counter(&self.coalescing_overread_bytes, bytes)
    }

    fn record_error(&self, code: RemoteAccessErrorCode) {
        *self
            .last_error
            .lock()
            .expect("remote operation error lock poisoned") = Some(code);
    }

    fn charge_attempt(
        &self,
        admission_class: RemoteReadAdmissionClass,
    ) -> Result<(), RemoteAccessError> {
        self.charge_with_final_freeze_reservation(
            &self.attempts,
            1,
            |reservation| reservation.attempts,
            self.limits.attempts,
            admission_class,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::AttemptLimit,
                axis: PaimonOptionalCapacityAxis::HttpAttempts,
            },
        )
    }

    fn charge_wire_bytes(
        &self,
        bytes: u64,
        admission_class: RemoteReadAdmissionClass,
    ) -> Result<(), RemoteAccessError> {
        self.charge_with_final_freeze_reservation(
            &self.wire_bytes,
            bytes,
            |reservation| reservation.wire_bytes,
            self.limits.wire_bytes,
            admission_class,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::WireByteLimit,
                axis: PaimonOptionalCapacityAxis::WireBodyBytes,
            },
        )
    }

    fn admit_object(&self, path: &ObjectPath) -> Result<(), RemoteAccessError> {
        let mut objects = self
            .unique_objects
            .lock()
            .expect("remote operation object-set lock poisoned");
        if objects.contains(path) {
            return Ok(());
        }
        if objects.len() as u64 >= self.limits.unique_objects {
            return Err(
                RemoteAccessError::new(RemoteAccessErrorCode::UniqueObjectLimit)
                    .with_optional_capacity(PaimonOptionalCapacityFailure {
                        source: PaimonOptionalFailureSource::RemoteLedger,
                        axis: PaimonOptionalCapacityAxis::UniqueObjects,
                        attempted: u64::try_from(objects.len())
                            .unwrap_or(u64::MAX)
                            .saturating_add(1),
                        limit: self.limits.unique_objects,
                    }),
            );
        }
        objects.insert(path.clone());
        Ok(())
    }

    fn snapshot(&self) -> RemoteReadBudgetSnapshot {
        RemoteReadBudgetSnapshot {
            purpose: self.purpose,
            logical_requests: self.logical_requests.load(Ordering::Acquire),
            attempts: self.attempts.load(Ordering::Acquire),
            source_bytes: self.source_bytes.load(Ordering::Acquire),
            wire_bytes: self.wire_bytes.load(Ordering::Acquire),
            unique_objects: self
                .unique_objects
                .lock()
                .expect("remote operation object-set lock poisoned")
                .len() as u64,
            cache_hit_requests: self.cache_hit_requests.load(Ordering::Acquire),
            cache_hit_bytes: self.cache_hit_bytes.load(Ordering::Acquire),
            cache_miss_requests: self.cache_miss_requests.load(Ordering::Acquire),
            cache_joins: self.cache_joins.load(Ordering::Acquire),
            cache_insertions: self.cache_insertions.load(Ordering::Acquire),
            cache_evictions: self.cache_evictions.load(Ordering::Acquire),
            cache_bypasses: self.cache_bypasses.load(Ordering::Acquire),
        }
    }

    fn progress(&self, policy_version: u32) -> RemoteReadProgress {
        let snapshot = self.snapshot();
        let counter = |completed, limit| RemoteReadProgressCounter { completed, limit };
        RemoteReadProgress {
            policy_version,
            operation: self.purpose.into(),
            logical_requests: counter(
                snapshot.logical_requests,
                Some(self.limits.logical_requests),
            ),
            http_attempts: counter(snapshot.attempts, Some(self.limits.attempts)),
            admitted_source_bytes: counter(snapshot.source_bytes, Some(self.limits.source_bytes)),
            wire_body_bytes: counter(snapshot.wire_bytes, Some(self.limits.wire_bytes)),
            objects_observed: counter(snapshot.unique_objects, Some(self.limits.unique_objects)),
            list_pages: counter(
                self.list_pages.load(Ordering::Acquire),
                self.limits.list_pages,
            ),
            list_items: counter(
                self.list_items.load(Ordering::Acquire),
                self.limits.list_items,
            ),
            retries: self.retries.load(Ordering::Acquire),
            cache_hit_requests: snapshot.cache_hit_requests,
            cache_hit_bytes: snapshot.cache_hit_bytes,
            elapsed_millis: duration_millis(self.runtime.elapsed_since(self.started)),
            deadline_millis: duration_millis(self.limits.duration),
        }
    }

    fn summary(&self, policy_version: u32, outcome: RemoteReadOutcome) -> RemoteReadSummary {
        let snapshot = self.snapshot();
        let last_error = *self
            .last_error
            .lock()
            .expect("remote operation error lock poisoned");
        let byte_limited = outcome == RemoteReadOutcome::Failed
            && matches!(
                last_error,
                Some(
                    RemoteAccessErrorCode::RangeTooLarge
                        | RemoteAccessErrorCode::SourceByteLimit
                        | RemoteAccessErrorCode::WireByteLimit
                )
            );
        RemoteReadSummary {
            policy_version,
            operation: snapshot.purpose.into(),
            outcome,
            logical_requests: snapshot.logical_requests,
            http_attempts: snapshot.attempts,
            retries: self.retries.load(Ordering::Acquire),
            throttling_retries: self.throttling_retries.load(Ordering::Acquire),
            admitted_source_bytes: snapshot.source_bytes,
            wire_body_bytes: snapshot.wire_bytes,
            coalescing_overread_bytes: self.coalescing_overread_bytes.load(Ordering::Acquire),
            discarded_late_body_bytes: self.discarded_late_body_bytes.load(Ordering::Acquire),
            list_pages: self.list_pages.load(Ordering::Acquire),
            list_items: self.list_items.load(Ordering::Acquire),
            unique_objects: snapshot.unique_objects,
            cache_hit_requests: snapshot.cache_hit_requests,
            cache_hit_bytes: snapshot.cache_hit_bytes,
            cache_miss_requests: snapshot.cache_miss_requests,
            cache_joins: snapshot.cache_joins,
            cache_insertions: snapshot.cache_insertions,
            cache_evictions: snapshot.cache_evictions,
            cache_bypasses: snapshot.cache_bypasses,
            limiting_axis: (outcome == RemoteReadOutcome::Failed)
                .then(|| remote_limiting_axis(last_error))
                .flatten(),
            byte_limited,
            warnings: Vec::new(),
            omitted_warning_count: 0,
        }
    }
}

fn remote_limiting_axis(error: Option<RemoteAccessErrorCode>) -> Option<RemoteReadLimitingAxis> {
    match error? {
        RemoteAccessErrorCode::RangeTooLarge => Some(RemoteReadLimitingAxis::RangeBytes),
        RemoteAccessErrorCode::OperationExpired => Some(RemoteReadLimitingAxis::OperationDeadline),
        RemoteAccessErrorCode::LogicalRequestLimit => Some(RemoteReadLimitingAxis::LogicalRequests),
        RemoteAccessErrorCode::AttemptLimit => Some(RemoteReadLimitingAxis::HttpAttempts),
        RemoteAccessErrorCode::SourceByteLimit => Some(RemoteReadLimitingAxis::AdmittedSourceBytes),
        RemoteAccessErrorCode::WireByteLimit => Some(RemoteReadLimitingAxis::WireBodyBytes),
        RemoteAccessErrorCode::UniqueObjectLimit => Some(RemoteReadLimitingAxis::UniqueObjects),
        RemoteAccessErrorCode::ConcurrencyLimit => Some(RemoteReadLimitingAxis::Concurrency),
        _ => None,
    }
}

impl OperationLimits {
    #[cfg(test)]
    fn for_purpose(purpose: RemoteReadPurpose) -> Self {
        operation_limits(&RemoteReadBudgetPolicy::default(), purpose)
    }

    #[cfg(test)]
    fn is_positive_and_no_larger_than(self, ceiling: Self) -> bool {
        !self.duration.is_zero()
            && self.duration <= ceiling.duration
            && self.logical_requests != 0
            && self.logical_requests <= ceiling.logical_requests
            && self.attempts != 0
            && self.attempts <= ceiling.attempts
            && self.source_bytes != 0
            && self.source_bytes <= ceiling.source_bytes
            && self.wire_bytes != 0
            && self.wire_bytes <= ceiling.wire_bytes
            && self.unique_objects != 0
            && self.unique_objects <= ceiling.unique_objects
            && self.list_pages == ceiling.list_pages
            && self.list_items == ceiling.list_items
    }
}

fn operation_budget(
    policy: &RemoteReadBudgetPolicy,
    purpose: RemoteReadPurpose,
) -> &RemoteOperationBudget {
    match purpose {
        RemoteReadPurpose::ParquetOpen => &policy.operations.parquet_open,
        RemoteReadPurpose::FileOpen => &policy.operations.parquet_open,
        RemoteReadPurpose::PaimonOpen => &policy.operations.paimon_open,
        RemoteReadPurpose::IcebergOpen => &policy.operations.iceberg_open,
        RemoteReadPurpose::DeltaOpen => &policy.operations.delta_open,
        RemoteReadPurpose::HudiOpen => &policy.operations.hudi_open,
        RemoteReadPurpose::LiveRead => &policy.operations.live_read,
        RemoteReadPurpose::Query => &policy.operations.query,
    }
}

fn operation_limits(
    policy: &RemoteReadBudgetPolicy,
    purpose: RemoteReadPurpose,
) -> OperationLimits {
    let budget = operation_budget(policy, purpose);
    OperationLimits {
        duration: policy_duration(budget.deadline_millis),
        logical_requests: budget.logical_requests,
        attempts: budget.http_attempts,
        source_bytes: budget.source_bytes,
        wire_bytes: budget.wire_body_bytes,
        unique_objects: budget.unique_objects,
        list_pages: budget.list_pages,
        list_items: budget.list_items,
    }
}

fn build_store(
    material: &RemoteLeaseMaterial,
    policy: &RemoteReadBudgetPolicy,
) -> Result<BuiltDataPlane, RemoteAccessError> {
    let allow_http = material.transport == TransportSecurity::HttpCleartext;
    let mut default_headers = HeaderMap::new();
    default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let reqwest_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(policy_duration(policy.connect_timeout_millis))
        .timeout(policy_duration(policy.range_attempt_timeout_millis))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .http1_only()
        .https_only(!allow_http)
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .default_headers(default_headers.clone())
        .build()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?;
    build_store_with_http(
        material,
        policy,
        HttpClient::new(reqwest_client),
        default_headers,
    )
}

fn build_store_with_http(
    material: &RemoteLeaseMaterial,
    policy: &RemoteReadBudgetPolicy,
    http: HttpClient,
    default_headers: HeaderMap,
) -> Result<BuiltDataPlane, RemoteAccessError> {
    let allow_http = material.transport == TransportSecurity::HttpCleartext;
    let client_options = ClientOptions::new()
        .with_allow_http(allow_http)
        .with_allow_invalid_certificates(false)
        .with_connect_timeout(policy_duration(policy.connect_timeout_millis))
        .with_timeout(policy_duration(policy.range_attempt_timeout_millis))
        .with_pool_idle_timeout(Duration::from_secs(90))
        .with_pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .with_http1_only()
        .with_default_headers(default_headers);
    let (region, endpoint) = endpoint_configuration(material)?;
    let list_endpoint = data_plane_list_endpoint(material, &region, endpoint.as_deref())?;
    let (credentials, sign_requests) = match &material.credential {
        RemoteCredentialMaterial::Anonymous => (
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: "anonymous".to_owned(),
                secret_key: "anonymous".to_owned(),
                token: None,
            })) as AwsCredentialProvider,
            false,
        ),
        RemoteCredentialMaterial::AwsStatic {
            access_key_id,
            secret_access_key,
            session_token,
        } => (
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: access_key_id.as_str().to_owned(),
                secret_key: secret_access_key.as_str().to_owned(),
                token: session_token
                    .as_ref()
                    .map(|token| token.as_str().to_owned()),
            })) as AwsCredentialProvider,
            true,
        ),
    };
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(material.bucket.clone())
        .with_region(region.clone())
        .with_allow_http(allow_http)
        .with_virtual_hosted_style_request(material.addressing == Addressing::VirtualHostedStyle)
        .with_client_options(client_options)
        .with_http_connector(FixedHttpConnector {
            client: http.clone(),
        })
        .with_retry(RetryConfig {
            max_retries: 0,
            retry_timeout: policy_duration(policy.retry_window_millis),
            ..RetryConfig::default()
        });
    if let Some(endpoint) = endpoint {
        builder = builder.with_endpoint(endpoint);
    }
    builder = builder.with_credentials(Arc::clone(&credentials));
    if !sign_requests {
        builder = builder.with_skip_signature(true);
    }
    let store = builder
        .build()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?;
    Ok(BuiltDataPlane {
        store,
        http,
        credentials,
        sign_requests,
        list_endpoint,
        signing_region: region,
    })
}

fn data_plane_list_endpoint(
    material: &RemoteLeaseMaterial,
    region: &str,
    custom_endpoint: Option<&str>,
) -> Result<Url, RemoteAccessError> {
    let allow_http = material.transport == TransportSecurity::HttpCleartext;
    let mut endpoint = if let Some(endpoint) = custom_endpoint {
        Url::parse(endpoint)
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?
    } else {
        let scheme = if allow_http { "http" } else { "https" };
        let host = if material.addressing == Addressing::VirtualHostedStyle {
            format!("{}.s3.{region}.amazonaws.com", material.bucket)
        } else {
            format!("s3.{region}.amazonaws.com")
        };
        Url::parse(&format!("{scheme}://{host}/"))
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable))?
    };
    if material.addressing == Addressing::PathStyle {
        endpoint.set_path(&format!("{}/", material.bucket));
    } else {
        endpoint.set_path("/");
    }
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    Ok(endpoint)
}

fn build_discovery_transport(
    material: &RemoteDiscoveryMaterial,
    policy: &RemoteReadBudgetPolicy,
) -> Result<DiscoveryTransport, BucketDiscoveryError> {
    let allow_http = material.transport == TransportSecurity::HttpCleartext;
    let mut default_headers = HeaderMap::new();
    default_headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    let reqwest_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(policy_duration(policy.connect_timeout_millis))
        .timeout(policy_duration(policy.control_attempt_timeout_millis))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(policy.transport.client_active_attempts as usize)
        .http1_only()
        .https_only(!allow_http)
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .default_headers(default_headers)
        .build()
        .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::EndpointUnavailable))?;
    build_discovery_transport_with_http(material, HttpClient::new(reqwest_client))
}

fn build_discovery_transport_with_http(
    material: &RemoteDiscoveryMaterial,
    http: HttpClient,
) -> Result<DiscoveryTransport, BucketDiscoveryError> {
    let allow_http = material.transport == TransportSecurity::HttpCleartext;
    let (endpoint, signing_region, region_filter_must_match_endpoint) = match &material.endpoint {
        ConnectionEndpoint::AwsRegional { region } => {
            let scheme = if allow_http { "http" } else { "https" };
            let endpoint = Url::parse(&format!("{scheme}://s3.{region}.amazonaws.com/"))
                .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest))?;
            (endpoint, region.clone(), true)
        }
        ConnectionEndpoint::Custom {
            base_url,
            signing_region,
            ..
        } => (
            Url::parse(base_url)
                .map_err(|_| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidRequest))?,
            signing_region.clone(),
            false,
        ),
    };
    let (credentials, sign_requests) = match &material.credential {
        RemoteCredentialMaterial::Anonymous => (
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: "anonymous".to_owned(),
                secret_key: "anonymous".to_owned(),
                token: None,
            })) as AwsCredentialProvider,
            false,
        ),
        RemoteCredentialMaterial::AwsStatic {
            access_key_id,
            secret_access_key,
            session_token,
        } => (
            Arc::new(StaticCredentialProvider::new(AwsCredential {
                key_id: access_key_id.as_str().to_owned(),
                secret_key: secret_access_key.as_str().to_owned(),
                token: session_token
                    .as_ref()
                    .map(|token| token.as_str().to_owned()),
            })) as AwsCredentialProvider,
            true,
        ),
    };
    Ok(DiscoveryTransport {
        http,
        credentials,
        sign_requests,
        endpoint,
        signing_region,
        region_filter_must_match_endpoint,
    })
}

fn validate_bucket_discovery_request(
    owner: &DiscoveryBoundS3,
    name_prefix: Option<&str>,
    region_filter: Option<&str>,
    page_size: usize,
) -> Result<(), BucketDiscoveryError> {
    if !(1..=MAX_BUCKET_DISCOVERY_PAGE_SIZE).contains(&page_size)
        || name_prefix.is_some_and(|prefix| {
            prefix.is_empty()
                || prefix.len() > MAX_BUCKET_DISCOVERY_FIELD_BYTES
                || prefix.trim() != prefix
                || prefix.chars().any(|character| character.is_control())
        })
        || region_filter.is_some_and(|region| !is_valid_discovery_region(region))
        || owner.region_filter_must_match_endpoint
            && region_filter.is_some_and(|region| region != owner.signing_region)
    {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::InvalidRequest,
        ));
    }
    Ok(())
}

fn is_valid_discovery_region(region: &str) -> bool {
    !region.is_empty()
        && region.len() <= 64
        && region
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn parse_bucket_response(body: &[u8]) -> Result<ParsedBucketResponse, BucketDiscoveryError> {
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Field {
        BucketName,
        BucketRegion,
        Continuation,
    }

    let mut reader = Reader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut saw_root = false;
    let mut in_bucket = false;
    let mut current_name = None;
    let mut current_region = None;
    let mut field = None;
    let mut field_text = String::new();
    let mut buckets = Vec::new();
    let mut continuation_token = None;
    let mut event_count = 0_usize;
    let mut depth = 0_usize;

    loop {
        event_count = event_count
            .checked_add(1)
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse))?;
        if event_count > MAX_BUCKET_DISCOVERY_XML_EVENTS {
            return Err(BucketDiscoveryError::new(
                BucketDiscoveryErrorCode::InvalidResponse,
            ));
        }
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(start)) => {
                depth = depth.checked_add(1).ok_or_else(|| {
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                })?;
                if depth > MAX_BUCKET_DISCOVERY_XML_DEPTH {
                    return Err(BucketDiscoveryError::new(
                        BucketDiscoveryErrorCode::InvalidResponse,
                    ));
                }
                if depth == 1 {
                    if saw_root
                        || !matches!(
                            start.local_name().as_ref(),
                            b"ListAllMyBucketsResult" | b"ListBucketsResult"
                        )
                    {
                        return Err(BucketDiscoveryError::new(
                            BucketDiscoveryErrorCode::InvalidResponse,
                        ));
                    }
                    saw_root = true;
                }
                match start.local_name().as_ref() {
                    b"ListAllMyBucketsResult" | b"ListBucketsResult" if depth != 1 => {
                        return Err(BucketDiscoveryError::new(
                            BucketDiscoveryErrorCode::InvalidResponse,
                        ));
                    }
                    b"ListAllMyBucketsResult" | b"ListBucketsResult" => {}
                    b"Bucket" => {
                        if in_bucket {
                            return Err(BucketDiscoveryError::new(
                                BucketDiscoveryErrorCode::InvalidResponse,
                            ));
                        }
                        in_bucket = true;
                        current_name = None;
                        current_region = None;
                    }
                    b"Name" if in_bucket => {
                        field = Some(Field::BucketName);
                        field_text.clear();
                    }
                    b"BucketRegion" | b"Region" if in_bucket => {
                        field = Some(Field::BucketRegion);
                        field_text.clear();
                    }
                    b"ContinuationToken" | b"NextContinuationToken" if !in_bucket => {
                        field = Some(Field::Continuation);
                        field_text.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(text)) => {
                if text.len() > MAX_BUCKET_DISCOVERY_XML_TEXT_NODE_BYTES {
                    return Err(BucketDiscoveryError::new(
                        BucketDiscoveryErrorCode::InvalidResponse,
                    ));
                }
                let decoded = text.decode().map_err(|_| {
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                })?;
                if depth == 0 && !decoded.trim().is_empty() {
                    return Err(BucketDiscoveryError::new(
                        BucketDiscoveryErrorCode::InvalidResponse,
                    ));
                }
                if field.is_some() {
                    let decoded = quick_xml::escape::unescape(&decoded).map_err(|_| {
                        BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                    })?;
                    let (limit, overflow) = if field == Some(Field::Continuation) {
                        (
                            MAX_BUCKET_DISCOVERY_TOKEN_BYTES,
                            BucketDiscoveryErrorCode::InvalidContinuation,
                        )
                    } else {
                        (
                            MAX_BUCKET_DISCOVERY_FIELD_BYTES,
                            BucketDiscoveryErrorCode::ResponseTooLarge,
                        )
                    };
                    append_discovery_field(&mut field_text, &decoded, limit, overflow)?;
                }
            }
            Ok(Event::CData(text)) => {
                if text.len() > MAX_BUCKET_DISCOVERY_XML_TEXT_NODE_BYTES {
                    return Err(BucketDiscoveryError::new(
                        BucketDiscoveryErrorCode::InvalidResponse,
                    ));
                }
                if depth == 0 {
                    return Err(BucketDiscoveryError::new(
                        BucketDiscoveryErrorCode::InvalidResponse,
                    ));
                }
                if field.is_some() {
                    let decoded = text.decode().map_err(|_| {
                        BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                    })?;
                    let (limit, overflow) = if field == Some(Field::Continuation) {
                        (
                            MAX_BUCKET_DISCOVERY_TOKEN_BYTES,
                            BucketDiscoveryErrorCode::InvalidContinuation,
                        )
                    } else {
                        (
                            MAX_BUCKET_DISCOVERY_FIELD_BYTES,
                            BucketDiscoveryErrorCode::ResponseTooLarge,
                        )
                    };
                    append_discovery_field(&mut field_text, &decoded, limit, overflow)?;
                }
            }
            Ok(Event::End(end)) => {
                match end.local_name().as_ref() {
                    b"Name" if field == Some(Field::BucketName) => {
                        current_name = Some(std::mem::take(&mut field_text));
                        field = None;
                    }
                    b"BucketRegion" | b"Region" if field == Some(Field::BucketRegion) => {
                        current_region = Some(std::mem::take(&mut field_text));
                        field = None;
                    }
                    b"ContinuationToken" | b"NextContinuationToken"
                        if field == Some(Field::Continuation) =>
                    {
                        if continuation_token.is_some() {
                            return Err(BucketDiscoveryError::new(
                                BucketDiscoveryErrorCode::InvalidResponse,
                            ));
                        }
                        continuation_token = Some(std::mem::take(&mut field_text));
                        field = None;
                    }
                    b"Bucket" if in_bucket => {
                        let name = current_name.take().ok_or_else(|| {
                            BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                        })?;
                        if !is_valid_bucket_candidate(&name)
                            || current_region
                                .as_deref()
                                .is_some_and(|region| !is_valid_discovery_region(region))
                        {
                            return Err(BucketDiscoveryError::new(
                                BucketDiscoveryErrorCode::InvalidResponse,
                            ));
                        }
                        buckets.push(BucketCandidate {
                            name,
                            region: current_region.take(),
                        });
                        if buckets.len() > MAX_BUCKET_DISCOVERY_ITEMS {
                            let observed = buckets.len() as u64;
                            return Err(BucketDiscoveryError::new(
                                BucketDiscoveryErrorCode::ResponseTooLarge,
                            )
                            .limited_by(RemoteReadLimitingAxis::ListItems, false)
                            .with_list_items_observed(observed));
                        }
                        in_bucket = false;
                        field = None;
                        field_text.clear();
                    }
                    _ => {}
                }
                depth = depth.checked_sub(1).ok_or_else(|| {
                    BucketDiscoveryError::new(BucketDiscoveryErrorCode::InvalidResponse)
                })?;
            }
            Ok(Event::Empty(_)) if depth == 0 || depth >= MAX_BUCKET_DISCOVERY_XML_DEPTH => {
                return Err(BucketDiscoveryError::new(
                    BucketDiscoveryErrorCode::InvalidResponse,
                ));
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(BucketDiscoveryError::new(
                    BucketDiscoveryErrorCode::InvalidResponse,
                ));
            }
        }
        buffer.clear();
    }
    if !saw_root || in_bucket || field.is_some() || depth != 0 {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::InvalidResponse,
        ));
    }
    Ok(ParsedBucketResponse {
        buckets,
        continuation_token,
        source_bytes: 0,
    })
}

fn append_discovery_field(
    target: &mut String,
    value: &str,
    limit: usize,
    overflow: BucketDiscoveryErrorCode,
) -> Result<(), BucketDiscoveryError> {
    if target.len().saturating_add(value.len()) > limit {
        return Err(BucketDiscoveryError::new(overflow));
    }
    target.push_str(value);
    Ok(())
}

fn is_valid_bucket_candidate(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_BUCKET_CANDIDATE_NAME_BYTES
        && name.trim() == name
        && !name.chars().any(char::is_control)
}

fn contained_directory_prefix(
    mounted_prefix: &str,
    relative_prefix: &str,
) -> Result<String, RemoteAccessError> {
    if !relative_prefix.is_empty()
        && (relative_prefix.len() > MAX_S3_KEY_BYTES
            || relative_prefix.starts_with('/')
            || relative_prefix.ends_with('/')
            || relative_prefix.contains("//")
            || relative_prefix.contains("://")
            || relative_prefix.contains(['\\', '%', '?', '#'])
            || relative_prefix
                .chars()
                .any(|character| character <= '\u{001f}' || character == '\u{007f}')
            || relative_prefix
                .split('/')
                .any(|segment| segment.is_empty() || matches!(segment, "." | "..")))
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    let mut prefix = match (mounted_prefix.is_empty(), relative_prefix.is_empty()) {
        (true, true) => String::new(),
        (true, false) => relative_prefix.to_owned(),
        (false, true) => mounted_prefix.to_owned(),
        (false, false) => format!("{mounted_prefix}/{relative_prefix}"),
    };
    if !prefix.is_empty() {
        prefix.push('/');
    }
    if prefix.len() > MAX_S3_KEY_BYTES {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    Ok(prefix)
}

fn remote_directory_entry_order(kind: RemoteDirectoryEntryKind) -> u8 {
    match kind {
        RemoteDirectoryEntryKind::Directory => 0,
        RemoteDirectoryEntryKind::File => 1,
        RemoteDirectoryEntryKind::PaimonTableCandidate => 2,
        RemoteDirectoryEntryKind::ParquetCandidate => 3,
    }
}

fn parse_object_list_response(
    body: &[u8],
    absolute_prefix: &str,
    relative_prefix: &str,
) -> Result<ParsedObjectListResponse, RemoteAccessError> {
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Field {
        ObjectKey,
        CommonPrefix,
        Continuation,
        Truncated,
    }

    let mut reader = Reader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut saw_root = false;
    let mut in_contents = false;
    let mut in_common_prefix = false;
    let mut field = None;
    let mut field_text = String::new();
    let mut entries = Vec::new();
    let mut raw_items = 0_usize;
    let mut continuation_token = None;
    let mut service_truncated = None;

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(start)) => match start.local_name().as_ref() {
                b"ListBucketResult" => saw_root = true,
                b"Contents" => {
                    if in_contents || in_common_prefix {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    in_contents = true;
                }
                b"CommonPrefixes" => {
                    if in_contents || in_common_prefix {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    in_common_prefix = true;
                }
                b"Key" if in_contents => {
                    field = Some(Field::ObjectKey);
                    field_text.clear();
                }
                b"Prefix" if in_common_prefix => {
                    field = Some(Field::CommonPrefix);
                    field_text.clear();
                }
                b"NextContinuationToken" if !in_contents && !in_common_prefix => {
                    field = Some(Field::Continuation);
                    field_text.clear();
                }
                b"IsTruncated" if !in_contents && !in_common_prefix => {
                    field = Some(Field::Truncated);
                    field_text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(text)) => {
                if field.is_some() {
                    let decoded = text.decode().map_err(|_| {
                        RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation)
                    })?;
                    let decoded = quick_xml::escape::unescape(&decoded).map_err(|_| {
                        RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation)
                    })?;
                    let limit = match field {
                        Some(Field::Continuation) => MAX_OBJECT_LIST_TOKEN_BYTES,
                        Some(Field::Truncated) => 5,
                        Some(Field::ObjectKey | Field::CommonPrefix) => MAX_S3_KEY_BYTES,
                        None => 0,
                    };
                    append_object_list_field(&mut field_text, &decoded, limit)?;
                }
            }
            Ok(Event::CData(text)) => {
                if field.is_some() {
                    let decoded = text.decode().map_err(|_| {
                        RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation)
                    })?;
                    let limit = match field {
                        Some(Field::Continuation) => MAX_OBJECT_LIST_TOKEN_BYTES,
                        Some(Field::Truncated) => 5,
                        Some(Field::ObjectKey | Field::CommonPrefix) => MAX_S3_KEY_BYTES,
                        None => 0,
                    };
                    append_object_list_field(&mut field_text, &decoded, limit)?;
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                b"Key" if field == Some(Field::ObjectKey) => {
                    let key = std::mem::take(&mut field_text);
                    field = None;
                    raw_items = raw_items.checked_add(1).ok_or_else(|| {
                        RemoteAccessError::new(RemoteAccessErrorCode::LogicalRequestLimit)
                    })?;
                    if raw_items > MAX_DIRECTORY_LIST_ITEMS {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::LogicalRequestLimit,
                        ));
                    }
                    if let Some(entry) =
                        object_key_to_remote_entry(&key, absolute_prefix, relative_prefix)?
                    {
                        entries.push(entry);
                    }
                }
                b"Prefix" if field == Some(Field::CommonPrefix) => {
                    let prefix = std::mem::take(&mut field_text);
                    field = None;
                    raw_items = raw_items.checked_add(1).ok_or_else(|| {
                        RemoteAccessError::new(RemoteAccessErrorCode::LogicalRequestLimit)
                    })?;
                    if raw_items > MAX_DIRECTORY_LIST_ITEMS {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::LogicalRequestLimit,
                        ));
                    }
                    entries.push(common_prefix_to_remote_entry(
                        &prefix,
                        absolute_prefix,
                        relative_prefix,
                    )?);
                }
                b"NextContinuationToken" if field == Some(Field::Continuation) => {
                    if continuation_token.is_some() {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    continuation_token = Some(std::mem::take(&mut field_text));
                    field = None;
                }
                b"IsTruncated" if field == Some(Field::Truncated) => {
                    if service_truncated.is_some() {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    service_truncated = Some(match field_text.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => {
                            return Err(RemoteAccessError::new(
                                RemoteAccessErrorCode::ProtocolViolation,
                            ));
                        }
                    });
                    field_text.clear();
                    field = None;
                }
                b"Contents" if in_contents => {
                    if field.is_some() {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    in_contents = false;
                }
                b"CommonPrefixes" if in_common_prefix => {
                    if field.is_some() {
                        return Err(RemoteAccessError::new(
                            RemoteAccessErrorCode::ProtocolViolation,
                        ));
                    }
                    in_common_prefix = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(RemoteAccessError::new(
                    RemoteAccessErrorCode::ProtocolViolation,
                ));
            }
        }
        buffer.clear();
    }

    let service_truncated = service_truncated
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?;
    if !saw_root
        || in_contents
        || in_common_prefix
        || field.is_some()
        || service_truncated != continuation_token.is_some()
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::ProtocolViolation,
        ));
    }
    Ok(ParsedObjectListResponse {
        entries,
        raw_items,
        continuation_token,
        service_truncated,
    })
}

fn append_object_list_field(
    target: &mut String,
    value: &str,
    limit: usize,
) -> Result<(), RemoteAccessError> {
    if target.len().saturating_add(value.len()) > limit {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::ProtocolViolation,
        ));
    }
    target.push_str(value);
    Ok(())
}

fn object_key_to_remote_entry(
    key: &str,
    absolute_prefix: &str,
    relative_prefix: &str,
) -> Result<Option<RemoteDirectoryEntry>, RemoteAccessError> {
    let remainder = key
        .strip_prefix(absolute_prefix)
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?;
    if remainder.is_empty() {
        return Ok(None);
    }
    validate_immediate_remote_name(remainder)?;
    Ok(Some(RemoteDirectoryEntry {
        relative_path: join_remote_relative_path(relative_prefix, remainder),
        name: remainder.to_owned(),
        kind: RemoteDirectoryEntryKind::File,
    }))
}

fn common_prefix_to_remote_entry(
    prefix: &str,
    absolute_prefix: &str,
    relative_prefix: &str,
) -> Result<RemoteDirectoryEntry, RemoteAccessError> {
    let remainder = prefix
        .strip_prefix(absolute_prefix)
        .and_then(|value| value.strip_suffix('/'))
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?;
    validate_immediate_remote_name(remainder)?;
    Ok(RemoteDirectoryEntry {
        relative_path: join_remote_relative_path(relative_prefix, remainder),
        name: remainder.to_owned(),
        kind: RemoteDirectoryEntryKind::Directory,
    })
}

fn validate_immediate_remote_name(name: &str) -> Result<(), RemoteAccessError> {
    if name.is_empty()
        || name.len() > MAX_S3_KEY_BYTES
        || name.contains('/')
        || name.contains(['\\', '%', '?', '#'])
        || matches!(name, "." | "..")
        || name
            .chars()
            .any(|character| character <= '\u{001f}' || character == '\u{007f}')
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::ProtocolViolation,
        ));
    }
    Ok(())
}

fn join_remote_relative_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

fn parse_s3_error_code(body: &[u8]) -> Option<String> {
    let mut reader = Reader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut in_code = false;
    let mut value = String::new();
    loop {
        match reader.read_event_into(&mut buffer).ok()? {
            Event::Start(start) if start.local_name().as_ref() == b"Code" => {
                in_code = true;
                value.clear();
            }
            Event::Text(text) if in_code => {
                let decoded = text.decode().ok()?;
                let decoded = quick_xml::escape::unescape(&decoded).ok()?;
                if value.len().saturating_add(decoded.len()) > 128 {
                    return None;
                }
                value.push_str(&decoded);
            }
            Event::End(end) if in_code && end.local_name().as_ref() == b"Code" => {
                return (!value.is_empty()).then_some(value);
            }
            Event::Eof => return None,
            _ => {}
        }
        buffer.clear();
    }
}

fn classify_discovery_response(
    status: StatusCode,
    body: &[u8],
) -> (BucketDiscoveryErrorCode, Option<RetryKind>) {
    let service_code = parse_s3_error_code(body);
    let code = match service_code.as_deref() {
        Some(
            "InvalidAccessKeyId"
            | "SignatureDoesNotMatch"
            | "ExpiredToken"
            | "InvalidToken"
            | "TokenRefreshRequired",
        ) => BucketDiscoveryErrorCode::AuthenticationFailed,
        Some("AccessDenied" | "AllAccessDisabled") => BucketDiscoveryErrorCode::PermissionDenied,
        Some("NotImplemented" | "UnsupportedOperation") => BucketDiscoveryErrorCode::Unsupported,
        _ if status == StatusCode::UNAUTHORIZED => BucketDiscoveryErrorCode::AuthenticationFailed,
        _ if status == StatusCode::FORBIDDEN => BucketDiscoveryErrorCode::PermissionDenied,
        _ if status == StatusCode::NOT_FOUND || status == StatusCode::NOT_IMPLEMENTED => {
            BucketDiscoveryErrorCode::Unsupported
        }
        Some("RequestTimeout") => BucketDiscoveryErrorCode::Timeout,
        Some("SlowDown" | "InternalError") => BucketDiscoveryErrorCode::EndpointUnavailable,
        _ if status == StatusCode::REQUEST_TIMEOUT => BucketDiscoveryErrorCode::Timeout,
        _ if matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::INTERNAL_SERVER_ERROR
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        ) =>
        {
            BucketDiscoveryErrorCode::EndpointUnavailable
        }
        _ => BucketDiscoveryErrorCode::InvalidResponse,
    };
    let retry_kind = matches!(
        code,
        BucketDiscoveryErrorCode::EndpointUnavailable | BucketDiscoveryErrorCode::Timeout
    )
    .then(|| retry_kind_for_response(status, service_code.as_deref()))
    .flatten();
    (code, retry_kind)
}

fn classify_discovery_http_error(
    error: &object_store::client::HttpError,
) -> (BucketDiscoveryErrorCode, Option<RetryKind>) {
    match error.kind() {
        HttpErrorKind::Timeout => (
            BucketDiscoveryErrorCode::Timeout,
            Some(RetryKind::Transient),
        ),
        HttpErrorKind::Connect | HttpErrorKind::Request | HttpErrorKind::Interrupted => {
            let diagnostic = error.to_string().to_ascii_lowercase();
            if diagnostic.contains("certificate") || diagnostic.contains("tls") {
                (BucketDiscoveryErrorCode::TlsRejected, None)
            } else {
                (
                    BucketDiscoveryErrorCode::EndpointUnavailable,
                    Some(RetryKind::Transient),
                )
            }
        }
        HttpErrorKind::Decode | HttpErrorKind::Unknown => {
            (BucketDiscoveryErrorCode::InvalidResponse, None)
        }
        _ => (BucketDiscoveryErrorCode::EndpointUnavailable, None),
    }
}

fn classify_remote_response(
    status: StatusCode,
    body: &[u8],
) -> (RemoteAccessErrorCode, Option<RetryKind>) {
    let service_code = parse_s3_error_code(body);
    let code = match service_code.as_deref() {
        Some(
            "InvalidAccessKeyId"
            | "SignatureDoesNotMatch"
            | "ExpiredToken"
            | "InvalidToken"
            | "TokenRefreshRequired",
        ) => RemoteAccessErrorCode::AuthenticationFailed,
        Some("AccessDenied" | "AllAccessDisabled") => RemoteAccessErrorCode::PermissionDenied,
        Some("NoSuchBucket" | "NoSuchKey") => RemoteAccessErrorCode::ObjectNotFound,
        Some("NotImplemented" | "UnsupportedOperation") => RemoteAccessErrorCode::ProtocolViolation,
        _ if status == StatusCode::UNAUTHORIZED => RemoteAccessErrorCode::AuthenticationFailed,
        _ if status == StatusCode::FORBIDDEN => RemoteAccessErrorCode::PermissionDenied,
        _ if status == StatusCode::NOT_FOUND => RemoteAccessErrorCode::ObjectNotFound,
        _ if matches!(
            status,
            StatusCode::PRECONDITION_FAILED | StatusCode::RANGE_NOT_SATISFIABLE
        ) =>
        {
            RemoteAccessErrorCode::ObjectChanged
        }
        Some("SlowDown" | "InternalError" | "RequestTimeout") => {
            RemoteAccessErrorCode::EndpointUnavailable
        }
        _ if matches!(
            status,
            StatusCode::REQUEST_TIMEOUT
                | StatusCode::TOO_MANY_REQUESTS
                | StatusCode::INTERNAL_SERVER_ERROR
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        ) =>
        {
            RemoteAccessErrorCode::EndpointUnavailable
        }
        _ => RemoteAccessErrorCode::ProtocolViolation,
    };
    let retry_kind = (code == RemoteAccessErrorCode::EndpointUnavailable)
        .then(|| retry_kind_for_response(status, service_code.as_deref()))
        .flatten();
    (code, retry_kind)
}

fn classify_remote_http_error(
    error: &object_store::client::HttpError,
) -> (RemoteAccessErrorCode, Option<RetryKind>) {
    match error.kind() {
        HttpErrorKind::Timeout => (
            RemoteAccessErrorCode::OperationExpired,
            Some(RetryKind::Transient),
        ),
        HttpErrorKind::Connect | HttpErrorKind::Request | HttpErrorKind::Interrupted => {
            let diagnostic = error.to_string().to_ascii_lowercase();
            if diagnostic.contains("certificate") || diagnostic.contains("tls") {
                (RemoteAccessErrorCode::EndpointUnavailable, None)
            } else {
                (
                    RemoteAccessErrorCode::EndpointUnavailable,
                    Some(RetryKind::Transient),
                )
            }
        }
        HttpErrorKind::Decode | HttpErrorKind::Unknown => {
            (RemoteAccessErrorCode::ProtocolViolation, None)
        }
        _ => (RemoteAccessErrorCode::EndpointUnavailable, None),
    }
}

fn classify_guarded_range_http_error(
    error: &object_store::client::HttpError,
) -> (RemoteAccessErrorCode, Option<RetryKind>) {
    let diagnostic = error.to_string();
    if diagnostic.contains("non-partial response when range requested")
        || diagnostic.contains("Content-Length")
    {
        (RemoteAccessErrorCode::RangeUnsupported, None)
    } else if diagnostic.contains("Content-Range")
        || diagnostic.contains("Requested") && diagnostic.contains("got")
    {
        (RemoteAccessErrorCode::ProtocolViolation, None)
    } else if diagnostic.contains("redirect")
        || [301, 302, 303, 307, 308]
            .into_iter()
            .any(|status| diagnostic_contains_status(&diagnostic, status))
    {
        (RemoteAccessErrorCode::RedirectRejected, None)
    } else if diagnostic_contains_status(&diagnostic, 416)
        || diagnostic_contains_status(&diagnostic, 412)
    {
        (RemoteAccessErrorCode::ObjectChanged, None)
    } else if diagnostic_contains_status(&diagnostic, 404) {
        (RemoteAccessErrorCode::ObjectNotFound, None)
    } else if diagnostic_contains_status(&diagnostic, 401) {
        (RemoteAccessErrorCode::AuthenticationFailed, None)
    } else if diagnostic_contains_status(&diagnostic, 403) {
        (RemoteAccessErrorCode::PermissionDenied, None)
    } else if diagnostic_contains_status(&diagnostic, 409)
        || diagnostic_contains_status(&diagnostic, 501)
    {
        (RemoteAccessErrorCode::ProtocolViolation, None)
    } else if diagnostic.contains("SlowDown") {
        (
            RemoteAccessErrorCode::EndpointUnavailable,
            Some(RetryKind::Throttled),
        )
    } else if diagnostic.contains("InternalError")
        || diagnostic.contains("RequestTimeout")
        || [408, 500, 502, 504]
            .into_iter()
            .any(|status| diagnostic_contains_status(&diagnostic, status))
    {
        (
            RemoteAccessErrorCode::EndpointUnavailable,
            Some(RetryKind::Transient),
        )
    } else if diagnostic_contains_status(&diagnostic, 429)
        || diagnostic_contains_status(&diagnostic, 503)
    {
        (
            RemoteAccessErrorCode::EndpointUnavailable,
            Some(RetryKind::Throttled),
        )
    } else if diagnostic.contains("status code:") {
        (RemoteAccessErrorCode::ProtocolViolation, None)
    } else {
        classify_remote_http_error(error)
    }
}

fn diagnostic_contains_status(diagnostic: &str, status: u16) -> bool {
    diagnostic.contains(&format!("status code: {status}"))
}

fn retry_kind_for_response(status: StatusCode, service_code: Option<&str>) -> Option<RetryKind> {
    if status == StatusCode::TOO_MANY_REQUESTS || service_code == Some("SlowDown") {
        return Some(RetryKind::Throttled);
    }
    if matches!(service_code, Some("InternalError" | "RequestTimeout"))
        || matches!(
            status,
            StatusCode::REQUEST_TIMEOUT
                | StatusCode::INTERNAL_SERVER_ERROR
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        )
    {
        return Some(RetryKind::Transient);
    }
    None
}

fn map_discovery_lease_error(error: AccessLeaseError) -> BucketDiscoveryError {
    BucketDiscoveryError::new(match error {
        AccessLeaseError::Expired => BucketDiscoveryErrorCode::CredentialExpired,
        AccessLeaseError::Revoked => BucketDiscoveryErrorCode::Revoked,
    })
}

fn endpoint_configuration(
    material: &RemoteLeaseMaterial,
) -> Result<(String, Option<String>), RemoteAccessError> {
    match &material.endpoint {
        ConnectionEndpoint::AwsRegional { region } => {
            let effective_region = match &material.region_binding {
                RegionBinding::Fixed { region } => region.clone(),
                RegionBinding::ConnectionDefault => region.clone(),
            };
            Ok((effective_region, None))
        }
        ConnectionEndpoint::Custom {
            base_url,
            signing_region,
            ..
        } => {
            let endpoint = if material.addressing == Addressing::VirtualHostedStyle {
                let mut url = Url::parse(base_url).map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable)
                })?;
                let host = url.host_str().ok_or_else(|| {
                    RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable)
                })?;
                if host.parse::<std::net::IpAddr>().is_ok() {
                    return Err(RemoteAccessError::new(
                        RemoteAccessErrorCode::EndpointUnavailable,
                    ));
                }
                let virtual_host = format!("{}.{}", material.bucket, host);
                url.set_host(Some(&virtual_host)).map_err(|_| {
                    RemoteAccessError::new(RemoteAccessErrorCode::EndpointUnavailable)
                })?;
                url.to_string().trim_end_matches('/').to_owned()
            } else {
                base_url.trim_end_matches('/').to_owned()
            };
            Ok((signing_region.clone(), Some(endpoint)))
        }
    }
}

fn contained_path(prefix: &str, relative_key: &str) -> Result<ObjectPath, RemoteAccessError> {
    if relative_key.is_empty()
        || relative_key.starts_with('/')
        || relative_key.ends_with('/')
        || relative_key.contains("//")
        || relative_key.contains("://")
        || relative_key.contains(['\\', '%', '?', '#'])
        || relative_key
            .chars()
            .any(|character| character <= '\u{001f}' || character == '\u{007f}')
        || relative_key
            .split('/')
            .any(|segment| segment.is_empty() || matches!(segment, "." | ".."))
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    let joined = if prefix.is_empty() {
        relative_key.to_owned()
    } else {
        format!("{prefix}/{relative_key}")
    };
    ObjectPath::parse(joined)
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::InvalidObjectKey))
}

fn object_head_url(base: &Url, path: &ObjectPath) -> Result<Url, RemoteAccessError> {
    // AwsAuthorizer takes an S3 URL's path as its already encoded
    // CanonicalURI. URL path-segment escaping leaves '=' and '+' literal,
    // which produces a different signature for ordinary partition keys.
    // Match object_store's S3 path encoding: preserve '/' and RFC3986
    // unreserved bytes, and percent-encode everything else exactly once.
    const ENCODE: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    if base.cannot_be_a_base() {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::InvalidObjectKey,
        ));
    }
    let mut url = base.clone();
    let encoded = percent_encoding::utf8_percent_encode(path.as_ref(), ENCODE);
    url.set_path(&format!("{}/{encoded}", base.path().trim_end_matches('/')));
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

fn object_meta_from_head_response(
    path: &ObjectPath,
    headers: &HeaderMap,
) -> Result<ObjectMeta, RemoteAccessError> {
    if headers
        .get(CONTENT_ENCODING)
        .is_some_and(|value| value.as_bytes() != b"identity")
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::RangeUnsupported,
        ));
    }
    let header_text = |name| {
        headers
            .get(name)
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RevisionGuardUnavailable))?
            .to_str()
            .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))
    };
    let size = header_text(CONTENT_LENGTH)?
        .parse::<u64>()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?;
    let last_modified = DateTime::parse_from_rfc2822(header_text(LAST_MODIFIED)?)
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?
        .with_timezone(&Utc);
    let e_tag = Some(header_text(ETAG)?.to_owned());
    let version = headers
        .get("x-amz-version-id")
        .map(|value| {
            value
                .to_str()
                .map(str::to_owned)
                .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))
        })
        .transpose()?;
    Ok(ObjectMeta {
        location: path.clone(),
        last_modified,
        size,
        e_tag,
        version,
    })
}

fn object_meta_from_range_response(
    path: &ObjectPath,
    headers: &HeaderMap,
) -> Result<(ObjectMeta, Range<u64>), RemoteAccessError> {
    let optional_single_header = |name: &http::header::HeaderName| {
        let mut values = headers.get_all(name).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(RemoteAccessError::new(
                RemoteAccessErrorCode::ProtocolViolation,
            ));
        }
        first
            .map(|value| {
                value
                    .to_str()
                    .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))
            })
            .transpose()
    };
    let required_range_header = |name: &http::header::HeaderName| {
        optional_single_header(name)?
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))
    };
    let required_identity_header = |name: &http::header::HeaderName| {
        optional_single_header(name)?
            .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RevisionGuardUnsupported))
    };

    if optional_single_header(&CONTENT_ENCODING)?
        .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity"))
    {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::RangeUnsupported,
        ));
    }

    let content_length = required_range_header(&CONTENT_LENGTH)?
        .parse::<u64>()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let content_range = required_range_header(&CONTENT_RANGE)?
        .strip_prefix("bytes ")
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let (span, total) = content_range
        .split_once('/')
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let (start, inclusive_end) = span
        .split_once('-')
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let start = start
        .parse::<u64>()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let inclusive_end = inclusive_end
        .parse::<u64>()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let total = total
        .parse::<u64>()
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    let end = inclusive_end
        .checked_add(1)
        .filter(|end| start < *end && *end <= total)
        .ok_or_else(|| RemoteAccessError::new(RemoteAccessErrorCode::RangeUnsupported))?;
    if end - start != content_length {
        return Err(RemoteAccessError::new(
            RemoteAccessErrorCode::RangeUnsupported,
        ));
    }

    let last_modified = DateTime::parse_from_rfc2822(required_identity_header(&LAST_MODIFIED)?)
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))?
        .with_timezone(&Utc);
    let e_tag = Some(required_identity_header(&ETAG)?.to_owned());
    let version =
        optional_single_header(&http::header::HeaderName::from_static("x-amz-version-id"))?
            .map(str::to_owned);
    Ok((
        ObjectMeta {
            location: path.clone(),
            last_modified,
            size: total,
            e_tag,
            version,
        },
        start..end,
    ))
}

fn range_timeout_attempt_error(code: RemoteAccessErrorCode) -> GuardedRangeAttemptError {
    if code == RemoteAccessErrorCode::OperationExpired {
        GuardedRangeAttemptError::Terminal(code)
    } else {
        GuardedRangeAttemptError::Retryable(code, RetryKind::Transient)
    }
}

fn is_strong_etag(etag: &str) -> bool {
    !etag.is_empty() && !etag.starts_with("W/") && etag.trim() == etag
}

fn charge(
    counter: &AtomicU64,
    amount: u64,
    limit: u64,
    capacity: RemoteCapacityCharge,
) -> Result<(), RemoteAccessError> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current.checked_add(amount).filter(|next| *next <= limit)
        })
        .map(|_| ())
        .map_err(|current| {
            RemoteAccessError::new(capacity.code).with_optional_capacity(
                PaimonOptionalCapacityFailure {
                    source: PaimonOptionalFailureSource::RemoteLedger,
                    axis: capacity.axis,
                    attempted: current.saturating_add(amount),
                    limit,
                },
            )
        })
}

fn increment_counter(counter: &AtomicU64, amount: u64) -> Result<(), RemoteAccessError> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current.checked_add(amount)
        })
        .map(|_| ())
        .map_err(|_| RemoteAccessError::new(RemoteAccessErrorCode::ProtocolViolation))
}

fn duration_millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn aligned_cache_blocks(
    range: Range<u64>,
    object_size: u64,
) -> Result<Vec<Range<u64>>, RemoteAccessError> {
    if range.start >= range.end || range.end > object_size {
        return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange));
    }
    let cache_block_bytes = process_transport_policy().cache_block_bytes;
    let mut start = (range.start / cache_block_bytes) * cache_block_bytes;
    let mut blocks = Vec::new();
    while start < range.end {
        let end = start.saturating_add(cache_block_bytes).min(object_size);
        if end <= start {
            return Err(RemoteAccessError::new(RemoteAccessErrorCode::InvalidRange));
        }
        blocks.push(start..end);
        start = end;
    }
    Ok(blocks)
}

fn cache_namespace(material: &RemoteLeaseMaterial) -> Result<CacheNamespace, RemoteAccessError> {
    let (region, endpoint) = endpoint_configuration(material)?;
    Ok(CacheNamespace {
        connection_revision: ConnectionRevisionCacheKey {
            connection_id: material.connection_id.clone(),
            connection_revision: material.connection_revision.clone(),
        },
        endpoint,
        region,
        virtual_hosted_style: material.addressing == Addressing::VirtualHostedStyle,
        bucket: material.bucket.clone(),
    })
}

fn retry_backoff(
    runtime: &dyn RemoteExecutionRuntime,
    request_attempt: u8,
    retry_kind: RetryKind,
    server_delay: Option<Duration>,
) -> Duration {
    let exponent = u32::from(request_attempt.saturating_sub(1)).min(5);
    let base_millis = match retry_kind {
        RetryKind::Transient => 50_u64,
        RetryKind::Throttled => 1_000_u64,
    };
    let ceiling_millis = base_millis.saturating_mul(1_u64 << exponent).min(2_000);
    let jitter = runtime.full_jitter(Duration::from_millis(ceiling_millis));
    server_delay
        .map(|delay| delay.min(Duration::from_secs(5)).max(jitter))
        .unwrap_or(jitter)
}

fn retry_after_delay(
    headers: &HeaderMap,
    runtime: &dyn RemoteExecutionRuntime,
) -> Option<Duration> {
    let value = headers.get(http::header::RETRY_AFTER)?.to_str().ok()?;
    if value.is_empty() || value.len() > 64 {
        return None;
    }
    if value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value.parse::<u64>().ok().map(Duration::from_secs);
    }
    let retry_at = chrono::DateTime::parse_from_rfc2822(value)
        .ok()?
        .with_timezone(&chrono::Utc);
    let retry_at = u64::try_from(retry_at.timestamp()).ok()?;
    let now = runtime
        .wall_now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    retry_at.checked_sub(now).map(Duration::from_secs)
}

fn map_lease_error(error: AccessLeaseError) -> RemoteAccessError {
    RemoteAccessError::new(match error {
        AccessLeaseError::Expired => RemoteAccessErrorCode::CredentialExpired,
        AccessLeaseError::Revoked => RemoteAccessErrorCode::Revoked,
    })
}

fn map_capture_failure(error: CaptureFailure) -> RemoteAccessError {
    RemoteAccessError::new(match error {
        CaptureFailure::Canceled => RemoteAccessErrorCode::Canceled,
        CaptureFailure::DeadlineExceeded { .. } => RemoteAccessErrorCode::OperationExpired,
        CaptureFailure::LimitExceeded { .. } => RemoteAccessErrorCode::SourceByteLimit,
        CaptureFailure::InvalidConfiguration { .. } | CaptureFailure::RuntimeSealed => {
            RemoteAccessErrorCode::InvalidPolicy
        }
        CaptureFailure::InvalidCheckpoint { .. }
        | CaptureFailure::ArithmeticOverflow { .. }
        | CaptureFailure::WorkerFailed { .. }
        | CaptureFailure::NotDrained { .. }
        | CaptureFailure::RetainedAuditMismatch { .. }
        | CaptureFailure::PaimonRetainedAuditMismatch { .. }
        | CaptureFailure::IcebergRetainedAuditMismatch { .. }
        | CaptureFailure::DeltaRetainedAuditMismatch { .. }
        | CaptureFailure::HudiRetainedAuditMismatch { .. }
        | CaptureFailure::TableFormatKindMismatch => RemoteAccessErrorCode::ProtocolViolation,
    })
}

fn connection_admission(
    connection_id: &str,
    policy: &RemoteTransportBudget,
) -> Arc<ConnectionAdmission> {
    let mut admissions = CONNECTION_ADMISSIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .expect("stable Connection admission registry lock poisoned");
    admissions.retain(|_, admission| admission.strong_count() > 0);
    if let Some(admission) = admissions.get(connection_id).and_then(Weak::upgrade) {
        assert!(
            admission.matches(policy),
            "one stable Connection identity cannot change its frozen admission limits"
        );
        return admission;
    }

    let admission = Arc::new(ConnectionAdmission::new(policy));
    admissions.insert(connection_id.to_owned(), Arc::downgrade(&admission));
    admission
}

fn legacy_snapshot_pool() -> &'static Arc<LegacySnapshotPool> {
    PROCESS_LEGACY_SNAPSHOT_POOL.get_or_init(|| Arc::new(LegacySnapshotPool::default()))
}

fn legacy_snapshot_retained_bytes(
    buckets: &Vec<BucketCandidate>,
) -> Result<usize, BucketDiscoveryError> {
    let mut bytes = std::mem::size_of::<Vec<BucketCandidate>>()
        .checked_add(2 * std::mem::size_of::<usize>())
        .and_then(|bytes| {
            buckets
                .capacity()
                .checked_mul(std::mem::size_of::<BucketCandidate>())
                .and_then(|candidate_bytes| bytes.checked_add(candidate_bytes))
        })
        .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge))?;
    for bucket in buckets {
        bytes = bytes
            .checked_add(bucket.name.capacity())
            .and_then(|bytes| {
                bucket
                    .region
                    .as_ref()
                    .map_or(Some(bytes), |region| bytes.checked_add(region.capacity()))
            })
            .ok_or_else(|| BucketDiscoveryError::new(BucketDiscoveryErrorCode::ResponseTooLarge))?;
    }
    if bytes > MAX_LEGACY_SNAPSHOT_BYTES {
        return Err(BucketDiscoveryError::new(
            BucketDiscoveryErrorCode::ResponseTooLarge,
        ));
    }
    Ok(bytes)
}

fn install_process_transport_policy(policy: &RemoteTransportBudget) {
    if let Some(existing) = PROCESS_TRANSPORT_POLICY.get() {
        assert_eq!(
            existing, policy,
            "one process cannot change frozen Remote Read transport admission"
        );
    } else {
        let _ = PROCESS_TRANSPORT_POLICY.set(policy.clone());
    }
}

fn process_transport_policy() -> &'static RemoteTransportBudget {
    PROCESS_TRANSPORT_POLICY.get_or_init(|| RemoteReadBudgetPolicy::default().transport)
}

fn process_active() -> &'static Arc<Semaphore> {
    PROCESS_ACTIVE.get_or_init(|| {
        Arc::new(Semaphore::new(
            process_transport_policy().process_active_attempts as usize,
        ))
    })
}

fn process_pending() -> &'static Arc<Semaphore> {
    PROCESS_PENDING.get_or_init(|| {
        Arc::new(Semaphore::new(
            process_transport_policy().process_pending_attempts as usize,
        ))
    })
}

fn process_buffer() -> &'static Arc<Semaphore> {
    PROCESS_BUFFER.get_or_init(|| {
        Arc::new(Semaphore::new(
            usize::try_from(process_transport_policy().process_buffer_bytes)
                .expect("validated process buffer bytes fit usize"),
        ))
    })
}

fn process_range_cache() -> &'static Mutex<RangeCache> {
    PROCESS_RANGE_CACHE.get_or_init(|| Mutex::new(RangeCache::new()))
}

fn cache_revision_lifetime(revision: ConnectionRevisionCacheKey) -> Arc<CacheRevisionLifetime> {
    let lifetimes = CACHE_REVISION_LIFETIMES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut lifetimes = lifetimes
        .lock()
        .expect("remote cache Revision lifetime lock poisoned");
    if let Some(lifetime) = lifetimes
        .get(&revision)
        .and_then(|registration| registration.lifetime.upgrade())
    {
        return lifetime;
    }
    let registration_id = CACHE_REVISION_LIFETIME_SEQUENCE.fetch_add(1, Ordering::AcqRel);
    let lifetime = Arc::new(CacheRevisionLifetime {
        revision: revision.clone(),
        registration_id,
    });
    lifetimes.insert(
        revision,
        CacheRevisionLifetimeRegistration {
            lifetime: Arc::downgrade(&lifetime),
            registration_id,
        },
    );
    lifetime
}

impl Drop for CacheRevisionLifetime {
    fn drop(&mut self) {
        let Some(lifetimes) = CACHE_REVISION_LIFETIMES.get() else {
            return;
        };
        let mut lifetimes = lifetimes
            .lock()
            .expect("remote cache Revision lifetime lock poisoned");
        let owns_registration = lifetimes
            .get(&self.revision)
            .is_some_and(|registration| registration.registration_id == self.registration_id);
        if !owns_registration {
            return;
        }
        if let Some(cache) = PROCESS_RANGE_CACHE.get() {
            cache
                .lock()
                .expect("process remote range cache lock poisoned")
                .purge_revision(&self.revision);
        }
        lifetimes.remove(&self.revision);
    }
}

impl fmt::Debug for S3ConnectionClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3ConnectionClient { capability: [REDACTED] }")
    }
}

impl fmt::Debug for S3BucketDiscoveryClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3BucketDiscoveryClient { capability: [REDACTED] }")
    }
}

impl fmt::Debug for BucketDiscoveryContinuation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BucketDiscoveryContinuation { cursor: [REDACTED] }")
    }
}

impl fmt::Debug for RemoteDirectoryContinuation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RemoteDirectoryContinuation { cursor: [REDACTED] }")
    }
}

impl fmt::Debug for RemoteDirectoryPage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteDirectoryPage")
            .field("entries", &self.entries)
            .field("truncated", &self.truncated)
            .field("has_continuation", &self.continuation.is_some())
            .finish()
    }
}

impl fmt::Debug for BucketDiscoveryResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BucketDiscoveryResult")
            .field("page", &self.page)
            .field("has_continuation", &self.continuation.is_some())
            .finish()
    }
}

impl fmt::Debug for S3ObjectScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3ObjectScope { mounted_root: [REDACTED] }")
    }
}

impl fmt::Debug for RemoteReadOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RemoteReadOperation")
            .field("budget", &self.budget.snapshot())
            .finish()
    }
}

impl fmt::Debug for BoundS3Object {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BoundS3Object")
            .field("length", &self.len())
            .field("guarantee", &self.revision_guarantee())
            .finish()
    }
}

#[cfg(test)]
#[path = "../tests/support/paimon_query_cases.rs"]
mod paimon_query_cases;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_settings::{
        Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
        TransportSecurity,
    };
    use crate::connection_registry::{
        AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionDiscoveryLease,
        ConnectionMutationOutcome, ConnectionMutationTarget, CredentialSourceIntent,
        NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError,
        NativeStaticCredential, NativeStaticCredentialPresenter,
        NativeStaticCredentialPromptOutcome, RegistryDerivedTarget,
    };
    use std::collections::{BTreeMap, HashMap, VecDeque};
    use std::sync::atomic::{AtomicU8, AtomicUsize};
    use std::task::{Context, Poll};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn s3_object_urls_encode_partition_delimiters_before_sigv4_signing() {
        // AwsAuthorizer uses the S3 URL path verbatim as CanonicalURI. A URL
        // library's legal raw '=' or '+' is not AWS's required URI encoding.
        let base = Url::parse("https://objects.example.test/warehouse/").unwrap();
        let path = ObjectPath::parse("tables/day_pt=20684/a+b @é~.parquet").unwrap();
        let url = object_head_url(&base, &path).unwrap();
        assert_eq!(
            url.path(),
            "/warehouse/tables/day_pt%3D20684/a%2Bb%20%40%C3%A9~.parquet"
        );
        assert_eq!(url.host_str(), base.host_str());
        assert!(url.query().is_none());
    }

    #[test]
    fn remote_transport_adapter_uses_the_model_owned_v2_defaults() {
        let policy = RemoteReadBudgetPolicy::default();
        assert!(policy_is_valid(&policy));
        assert_eq!(policy.policy_version, 2);
        assert_eq!(policy.maximum_range_bytes, MAX_RANGE_BYTES);
        assert_eq!(
            policy.transport.client_active_attempts as usize,
            CLIENT_ACTIVE_ATTEMPTS
        );
        assert_eq!(
            policy.transport.client_buffer_bytes as usize,
            CLIENT_BUFFER_BYTES
        );
        assert_eq!(policy.transport.cache_block_bytes, CACHE_BLOCK_BYTES);
        assert_eq!(policy.transport.process_cache_bytes, PROCESS_CACHE_BYTES);
        assert_eq!(
            policy.transport.process_cache_entries as usize,
            PROCESS_CACHE_ENTRIES
        );
        assert_eq!(policy.transport.revision_cache_bytes, REVISION_CACHE_BYTES);
        assert_eq!(
            policy.transport.revision_cache_entries as usize,
            REVISION_CACHE_ENTRIES
        );
        assert_eq!(
            operation_limits(&policy, RemoteReadPurpose::PaimonOpen),
            OperationLimits {
                duration: Duration::from_secs(5 * 60),
                logical_requests: 20_000,
                attempts: 30_000,
                source_bytes: 2 * 1024 * 1024 * 1024,
                wire_bytes: 3 * 1024 * 1024 * 1024,
                unique_objects: 2_048,
                list_pages: Some(64),
                list_items: Some(32_768),
            }
        );
        assert_eq!(
            operation_limits(&policy, RemoteReadPurpose::IcebergOpen),
            operation_limits(&policy, RemoteReadPurpose::PaimonOpen),
            "Iceberg owns an explicit policy field even while the accepted defaults match Paimon"
        );
        let mut independently_tuned = policy.clone();
        independently_tuned.operations.iceberg_open.logical_requests = 19_999;
        independently_tuned
            .validate()
            .expect("valid Iceberg override");
        assert_eq!(
            operation_limits(&independently_tuned, RemoteReadPurpose::IcebergOpen).logical_requests,
            19_999
        );
        assert_eq!(
            operation_limits(&independently_tuned, RemoteReadPurpose::PaimonOpen).logical_requests,
            20_000
        );
        assert_eq!(
            operation_limits(&policy, RemoteReadPurpose::HudiOpen),
            operation_limits(&policy, RemoteReadPurpose::PaimonOpen),
            "Hudi owns an explicit policy field even while the accepted defaults match Paimon"
        );
        assert_eq!(
            operation_limits(&policy, RemoteReadPurpose::DeltaOpen),
            operation_limits(&policy, RemoteReadPurpose::PaimonOpen),
            "Delta owns an explicit policy field even while the accepted defaults match Paimon"
        );
        assert_eq!(
            serde_json::to_value(RemoteReadSummaryOperation::from(
                RemoteReadPurpose::IcebergOpen
            ))
            .unwrap(),
            "icebergOpen"
        );
        assert_eq!(
            serde_json::to_value(RemoteReadSummaryOperation::from(
                RemoteReadPurpose::DeltaOpen
            ))
            .unwrap(),
            "deltaOpen"
        );
    }

    #[test]
    fn final_freeze_ledger_reservation_is_atomic_and_consumed_only_by_required_work() {
        let budget = Arc::new(OperationBudget::new_with_cancellation(
            RemoteReadPurpose::PaimonOpen,
            Arc::new(DeterministicRemoteRuntime::new([])),
            OperationLimits {
                duration: Duration::from_secs(60),
                logical_requests: 5,
                attempts: 10,
                source_bytes: 1,
                wire_bytes: 100,
                unique_objects: 8,
                list_pages: None,
                list_items: None,
            },
            None,
            None,
        ));
        budget
            .reserve_final_freeze(FinalFreezeLedgerReservation {
                logical_requests: 2,
                attempts: 4,
                wire_bytes: 40,
            })
            .expect("reserve required final freeze");
        for _ in 0..3 {
            budget
                .charge_logical_request(RemoteReadAdmissionClass::Optional)
                .expect("optional work fits only the net ledger");
        }
        let limited = budget
            .charge_logical_request(RemoteReadAdmissionClass::Optional)
            .expect_err("optional work cannot consume the required reserve");
        assert_eq!(limited.code(), RemoteAccessErrorCode::LogicalRequestLimit);
        assert_eq!(
            limited.optional_capacity(),
            Some(PaimonOptionalCapacityFailure {
                source: PaimonOptionalFailureSource::RemoteLedger,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
                attempted: 4,
                limit: 3,
            })
        );
        for _ in 0..6 {
            budget
                .charge_attempt(RemoteReadAdmissionClass::Optional)
                .expect("optional attempts fit net ledger");
        }
        budget
            .charge_wire_bytes(60, RemoteReadAdmissionClass::Optional)
            .expect("optional body fits net ledger");

        let _required = budget
            .begin_required_freeze()
            .expect("consume the earmarked ledger");
        assert!(
            budget
                .charge_logical_request(RemoteReadAdmissionClass::Optional)
                .is_err()
        );
        for _ in 0..2 {
            budget
                .charge_logical_request(RemoteReadAdmissionClass::RequiredFreeze)
                .expect("required logical reservation remains available");
        }
        for _ in 0..4 {
            budget
                .charge_attempt(RemoteReadAdmissionClass::RequiredFreeze)
                .expect("required attempt reservation remains available");
        }
        budget
            .charge_wire_bytes(40, RemoteReadAdmissionClass::RequiredFreeze)
            .expect("required wire reservation remains available");
    }

    #[test]
    fn optional_remote_capacity_codes_preserve_typed_axis_and_not_retained_classification() {
        for (code, axis) in [
            (
                RemoteAccessErrorCode::LogicalRequestLimit,
                PaimonOptionalCapacityAxis::LogicalRequests,
            ),
            (
                RemoteAccessErrorCode::AttemptLimit,
                PaimonOptionalCapacityAxis::HttpAttempts,
            ),
            (
                RemoteAccessErrorCode::SourceByteLimit,
                PaimonOptionalCapacityAxis::AdmittedSourceBytes,
            ),
            (
                RemoteAccessErrorCode::WireByteLimit,
                PaimonOptionalCapacityAxis::WireBodyBytes,
            ),
        ] {
            let counter = AtomicU64::new(5);
            let error = charge(&counter, 2, 6, RemoteCapacityCharge { code, axis })
                .expect_err("the exact +1 remote capacity value must fail");
            assert_eq!(
                error.optional_capacity(),
                Some(PaimonOptionalCapacityFailure {
                    source: PaimonOptionalFailureSource::RemoteLedger,
                    axis,
                    attempted: 7,
                    limit: 6,
                })
            );
            assert!(matches!(
                crate::paimon_optional_remote_outcome(error),
                crate::PaimonOptionalPrepareOutcome::NotRetained {
                    source: crate::PaimonOptionalCapacitySource::RemoteLedger,
                    axis: crate::PaimonOptionalPrepareCapacityAxis::Remote(observed),
                    attempted: 7,
                    limit: 6,
                    ..
                } if observed == axis
            ));
        }

        let budget = OperationBudget::new_with_cancellation(
            RemoteReadPurpose::PaimonOpen,
            Arc::new(DeterministicRemoteRuntime::new([])),
            OperationLimits {
                duration: Duration::from_secs(60),
                logical_requests: 1,
                attempts: 1,
                source_bytes: 1,
                wire_bytes: 1,
                unique_objects: 1,
                list_pages: None,
                list_items: None,
            },
            None,
            None,
        );
        budget
            .admit_object(&ObjectPath::from("first"))
            .expect("first unique object fits");
        let unique = budget
            .admit_object(&ObjectPath::from("second"))
            .expect_err("second unique object exceeds the policy");
        assert_eq!(
            unique.optional_capacity(),
            Some(PaimonOptionalCapacityFailure {
                source: PaimonOptionalFailureSource::RemoteLedger,
                axis: PaimonOptionalCapacityAxis::UniqueObjects,
                attempted: 2,
                limit: 1,
            })
        );
        assert!(matches!(
            crate::paimon_optional_remote_outcome(unique),
            crate::PaimonOptionalPrepareOutcome::NotRetained {
                axis: crate::PaimonOptionalPrepareCapacityAxis::Remote(
                    PaimonOptionalCapacityAxis::UniqueObjects
                ),
                ..
            }
        ));
    }

    struct DeterministicRemoteRuntime {
        now_millis: AtomicU64,
        jitters: Mutex<VecDeque<Duration>>,
        sleeps: Mutex<Vec<Duration>>,
    }

    impl DeterministicRemoteRuntime {
        fn new(jitters: impl IntoIterator<Item = Duration>) -> Self {
            Self {
                now_millis: AtomicU64::new(0),
                jitters: Mutex::new(jitters.into_iter().collect()),
                sleeps: Mutex::new(Vec::new()),
            }
        }

        fn sleeps(&self) -> Vec<Duration> {
            self.sleeps
                .lock()
                .expect("deterministic runtime sleep lock")
                .clone()
        }

        fn advance(&self, duration: Duration) {
            let millis = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
            self.now_millis.fetch_add(millis, Ordering::AcqRel);
        }
    }

    impl RemoteExecutionRuntime for DeterministicRemoteRuntime {
        fn now(&self) -> Duration {
            Duration::from_millis(self.now_millis.load(Ordering::Acquire))
        }

        fn wall_now(&self) -> SystemTime {
            UNIX_EPOCH + Duration::from_secs(1_700_000_000)
        }

        fn full_jitter(&self, ceiling: Duration) -> Duration {
            let jitter = self
                .jitters
                .lock()
                .expect("deterministic runtime jitter lock")
                .pop_front()
                .expect("one literal jitter per expected retry");
            assert!(
                jitter <= ceiling,
                "literal jitter respects full-jitter ceiling"
            );
            jitter
        }

        fn sleep(&self, duration: Duration) -> RemoteSleepFuture {
            self.sleeps
                .lock()
                .expect("deterministic runtime sleep lock")
                .push(duration);
            let millis = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
            self.now_millis.fetch_add(millis, Ordering::AcqRel);
            Box::pin(async {})
        }
    }

    type RetryRequest = (String, BTreeMap<String, String>);

    async fn read_retry_request(stream: &mut tokio::net::TcpStream) -> RetryRequest {
        let mut bytes = Vec::new();
        let mut buffer = [0_u8; 2_048];
        loop {
            let read = stream.read(&mut buffer).await.expect("read retry request");
            assert_ne!(read, 0, "retry request ended before headers");
            bytes.extend_from_slice(&buffer[..read]);
            if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let request = String::from_utf8(bytes).expect("retry request is UTF-8");
        let mut lines = request.split("\r\n");
        let target = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .expect("retry request target")
            .to_owned();
        let headers = lines
            .take_while(|line| !line.is_empty())
            .map(|line| {
                let (name, value) = line.split_once(':').expect("retry header syntax");
                (name.to_ascii_lowercase(), value.trim().to_owned())
            })
            .collect();
        (target, headers)
    }

    struct RetryFixture {
        endpoint: String,
        requests: Arc<Mutex<Vec<RetryRequest>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl RetryFixture {
        async fn spawn(responses: impl IntoIterator<Item = (u16, &'static str)>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated retry fixture");
            let address = listener.local_addr().expect("read retry fixture address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let responses = Arc::new(Mutex::new(responses.into_iter().collect::<VecDeque<_>>()));
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let (target, headers) = read_retry_request(&mut stream).await;
                    let is_bucket_discovery = target.contains("max-buckets=");
                    captured
                        .lock()
                        .expect("retry fixture request lock")
                        .push((target, headers));
                    let (status, service_code) = responses
                        .lock()
                        .expect("retry fixture response lock")
                        .pop_front()
                        .expect("one response per expected attempt");
                    let response = match (status, is_bucket_discovery) {
                        (200, true) => {
                            let body = "<ListAllMyBucketsResult><Buckets><Bucket><Name>retry-bucket</Name></Bucket></Buckets></ListAllMyBucketsResult>";
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                        }
                        (200, false) => "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nETag: \"retry-etag\"\r\nx-amz-version-id: retry-version\r\nConnection: close\r\n\r\n".to_owned(),
                        status => {
                            let body = format!("<Error><Code>{service_code}</Code></Error>");
                            format!(
                                "HTTP/1.1 {} Fixture\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                status.0,
                                body.len()
                            )
                        }
                    };
                    stream
                        .write_all(response.as_bytes())
                        .await
                        .expect("write retry response");
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                task,
            }
        }

        fn requests(&self) -> Vec<RetryRequest> {
            self.requests
                .lock()
                .expect("retry fixture request lock")
                .clone()
        }
    }

    impl Drop for RetryFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    #[derive(Clone, Debug)]
    struct CapturedHttpRequest {
        method: Method,
        uri: String,
        headers: BTreeMap<String, String>,
    }

    #[derive(Clone)]
    struct CapturingHttpService {
        requests: Arc<Mutex<Vec<CapturedHttpRequest>>>,
        object_size: u64,
    }

    impl fmt::Debug for CapturingHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("CapturingHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for CapturingHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            let captured = CapturedHttpRequest {
                method: request.method().clone(),
                uri: request.uri().to_string(),
                headers: request
                    .headers()
                    .iter()
                    .map(|(name, value)| {
                        (
                            name.as_str().to_owned(),
                            value
                                .to_str()
                                .expect("captured request header is visible ASCII")
                                .to_owned(),
                        )
                    })
                    .collect(),
            };
            self.requests
                .lock()
                .expect("capturing HTTP service request lock")
                .push(captured);
            if request.method() == Method::GET
                && request
                    .uri()
                    .query()
                    .is_some_and(|query| query.contains("max-buckets="))
            {
                let body = "<ListAllMyBucketsResult><Buckets><Bucket><Name>warehouse</Name><BucketRegion>us-west-2</BucketRegion></Bucket></Buckets></ListAllMyBucketsResult>";
                Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_TYPE, "application/xml")
                    .header(http::header::CONTENT_LENGTH, body.len().to_string())
                    .body(body.to_owned().into())
                    .expect("construct scripted ListBuckets response"))
            } else if request.method() == Method::GET {
                let range = request
                    .headers()
                    .get(http::header::RANGE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.strip_prefix("bytes="))
                    .and_then(|value| value.split_once('-'))
                    .and_then(|(start, end)| {
                        Some(start.parse::<u64>().ok()?..end.parse::<u64>().ok()?)
                    })
                    .expect("scripted object GET is a bounded byte range");
                let inclusive_end = range.end;
                let body_len = inclusive_end
                    .checked_sub(range.start)
                    .and_then(|length| length.checked_add(1))
                    .and_then(|length| usize::try_from(length).ok())
                    .expect("scripted range length fits memory");
                let fill = u8::try_from((range.start / CACHE_BLOCK_BYTES) % 251)
                    .expect("scripted fill byte is bounded");
                let body = vec![fill; body_len];
                Ok(http::Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(http::header::CONTENT_LENGTH, body_len.to_string())
                    .header(
                        http::header::CONTENT_RANGE,
                        format!("bytes {}-{inclusive_end}/{}", range.start, self.object_size),
                    )
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"scripted-etag\"")
                    .header("x-amz-version-id", "scripted-version")
                    .body(body.into())
                    .expect("construct scripted range response"))
            } else {
                Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, self.object_size.to_string())
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"scripted-etag\"")
                    .header("x-amz-version-id", "scripted-version")
                    .body(Bytes::new().into())
                    .expect("construct scripted HEAD response"))
            }
        }
    }

    impl CapturingHttpService {
        fn new() -> Self {
            Self::with_object_size(11)
        }

        fn with_object_size(object_size: u64) -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                object_size,
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn requests(&self) -> Vec<CapturedHttpRequest> {
            self.requests
                .lock()
                .expect("capturing HTTP service request lock")
                .clone()
        }
    }

    #[derive(Clone)]
    struct BucketRegionHttpService {
        status: StatusCode,
        region: Option<String>,
        requests: Arc<Mutex<Vec<CapturedHttpRequest>>>,
    }

    impl fmt::Debug for BucketRegionHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("BucketRegionHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for BucketRegionHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            self.requests
                .lock()
                .expect("bucket-region request lock")
                .push(CapturedHttpRequest {
                    method: request.method().clone(),
                    uri: request.uri().to_string(),
                    headers: request
                        .headers()
                        .iter()
                        .map(|(name, value)| {
                            (
                                name.as_str().to_owned(),
                                value
                                    .to_str()
                                    .expect("captured request header is visible ASCII")
                                    .to_owned(),
                            )
                        })
                        .collect(),
                });
            let mut response = http::Response::builder()
                .status(self.status)
                .header(http::header::CONTENT_LENGTH, "0");
            if let Some(region) = &self.region {
                response = response.header("x-amz-bucket-region", region);
            }
            Ok(response
                .body(Bytes::new().into())
                .expect("construct bucket-region response"))
        }
    }

    impl BucketRegionHttpService {
        fn new(status: StatusCode, region: Option<String>) -> Self {
            Self {
                status,
                region,
                requests: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn requests(&self) -> Vec<CapturedHttpRequest> {
            self.requests
                .lock()
                .expect("bucket-region request lock")
                .clone()
        }
    }

    #[derive(Clone)]
    struct ObservationHttpService {
        requests: Arc<AtomicUsize>,
        responses: Arc<Mutex<VecDeque<ObservationResponse>>>,
    }

    #[derive(Clone, Copy)]
    enum ObservationResponse {
        SlowDown { retry_after_seconds: u64 },
        PermissionDeniedAtBodyCeiling,
        PermissionDeniedBeyondBodyCeiling,
        Success,
    }

    struct PrefixThenPendingBody(Option<Bytes>);

    impl http_body::Body for PrefixThenPendingBody {
        type Data = Bytes;
        type Error = object_store::client::HttpError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _context: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
            match self.0.take() {
                Some(prefix) => Poll::Ready(Some(Ok(http_body::Frame::data(prefix)))),
                None => Poll::Pending,
            }
        }
    }

    struct ChunkSequenceBody(VecDeque<Bytes>);

    impl http_body::Body for ChunkSequenceBody {
        type Data = Bytes;
        type Error = object_store::client::HttpError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _context: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
            Poll::Ready(
                self.0
                    .pop_front()
                    .map(|chunk| Ok(http_body::Frame::data(chunk))),
            )
        }
    }

    #[derive(Clone, Copy)]
    enum OversizedSuccessXml {
        BucketDiscovery,
        ObjectListing,
    }

    #[derive(Clone)]
    struct OversizedSuccessBodyHttpService {
        xml: OversizedSuccessXml,
    }

    impl fmt::Debug for OversizedSuccessBodyHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("OversizedSuccessBodyHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for OversizedSuccessBodyHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            assert_eq!(request.method(), Method::GET);
            let (prefix, suffix): (&[u8], &[u8]) = match self.xml {
                OversizedSuccessXml::BucketDiscovery => (
                    b"<ListAllMyBucketsResult><!--",
                    b"--></ListAllMyBucketsResult>",
                ),
                OversizedSuccessXml::ObjectListing => (
                    b"<ListBucketResult><IsTruncated>false</IsTruncated><!--",
                    b"--></ListBucketResult>",
                ),
            };
            let filler_len = MAX_BUCKET_DISCOVERY_BODY_BYTES
                .checked_sub(prefix.len() + suffix.len())
                .expect("bounded XML envelope fits the body ceiling");
            let mut body = Vec::with_capacity(MAX_BUCKET_DISCOVERY_BODY_BYTES);
            body.extend_from_slice(prefix);
            body.resize(body.len() + filler_len, b'x');
            body.extend_from_slice(suffix);
            assert_eq!(body.len(), MAX_BUCKET_DISCOVERY_BODY_BYTES);
            Ok(http::Response::builder()
                .status(StatusCode::OK)
                .header(http::header::CONTENT_TYPE, "application/xml")
                .body(object_store::client::HttpResponseBody::new(
                    ChunkSequenceBody(VecDeque::from([
                        Bytes::from(body),
                        Bytes::from_static(b"x"),
                    ])),
                ))
                .expect("construct oversized chunked success response"))
        }
    }

    impl fmt::Debug for ObservationHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("ObservationHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for ObservationHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            assert_eq!(request.method(), Method::HEAD);
            self.requests.fetch_add(1, Ordering::AcqRel);
            match self
                .responses
                .lock()
                .expect("observation response lock")
                .pop_front()
                .expect("one scripted observation response per attempt")
            {
                ObservationResponse::SlowDown {
                    retry_after_seconds,
                } => {
                    let body = "<Error><Code>SlowDown</Code></Error>";
                    Ok(http::Response::builder()
                        .status(StatusCode::SERVICE_UNAVAILABLE)
                        .header(http::header::CONTENT_TYPE, "application/xml")
                        .header(http::header::CONTENT_LENGTH, body.len().to_string())
                        .header(http::header::RETRY_AFTER, retry_after_seconds.to_string())
                        .body(body.to_owned().into())
                        .expect("construct scripted SlowDown response"))
                }
                ObservationResponse::PermissionDeniedAtBodyCeiling => {
                    let mut body = b"<Error><Code>AccessDenied</Code></Error>".to_vec();
                    body.resize(MAX_SANITIZED_ERROR_BODY_BYTES, b' ');
                    Ok(http::Response::builder()
                        .status(StatusCode::FORBIDDEN)
                        .header(http::header::CONTENT_TYPE, "application/xml")
                        .body(object_store::client::HttpResponseBody::new(
                            PrefixThenPendingBody(Some(body.into())),
                        ))
                        .expect("construct pending bounded-error response"))
                }
                ObservationResponse::PermissionDeniedBeyondBodyCeiling => {
                    let mut body = b"<Error><Code>AccessDenied</Code></Error>".to_vec();
                    body.resize(MAX_SANITIZED_ERROR_BODY_BYTES + 1, b' ');
                    Ok(http::Response::builder()
                        .status(StatusCode::FORBIDDEN)
                        .header(http::header::CONTENT_TYPE, "application/xml")
                        .body(object_store::client::HttpResponseBody::new(
                            ChunkSequenceBody(VecDeque::from([Bytes::from(body)])),
                        ))
                        .expect("construct oversized observation error response"))
                }
                ObservationResponse::Success => Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"observation-etag\"")
                    .header("x-amz-version-id", "observation-version")
                    .body(Bytes::new().into())
                    .expect("construct scripted observation response")),
            }
        }
    }

    impl ObservationHttpService {
        fn slowdown_then_success(retry_after_seconds: u64) -> Self {
            Self {
                requests: Arc::new(AtomicUsize::new(0)),
                responses: Arc::new(Mutex::new(VecDeque::from([
                    ObservationResponse::SlowDown {
                        retry_after_seconds,
                    },
                    ObservationResponse::Success,
                ]))),
            }
        }

        fn permission_denied_at_body_ceiling() -> Self {
            Self {
                requests: Arc::new(AtomicUsize::new(0)),
                responses: Arc::new(Mutex::new(VecDeque::from([
                    ObservationResponse::PermissionDeniedAtBodyCeiling,
                ]))),
            }
        }

        fn permission_denied_beyond_body_ceiling() -> Self {
            Self {
                requests: Arc::new(AtomicUsize::new(0)),
                responses: Arc::new(Mutex::new(VecDeque::from([
                    ObservationResponse::PermissionDeniedBeyondBodyCeiling,
                ]))),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }
    }

    #[derive(Clone)]
    struct RangeRetryHttpService {
        get_attempts: Arc<AtomicUsize>,
    }

    impl fmt::Debug for RangeRetryHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("RangeRetryHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for RangeRetryHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            if request.method() == Method::HEAD {
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"range-retry-etag\"")
                    .header("x-amz-version-id", "range-retry-version")
                    .body(Bytes::new().into())
                    .expect("construct range-retry HEAD response"));
            }

            assert_eq!(request.method(), Method::GET);
            assert_eq!(
                request
                    .headers()
                    .get(http::header::RANGE)
                    .and_then(|value| value.to_str().ok()),
                Some("bytes=0-10")
            );
            let attempt = self.get_attempts.fetch_add(1, Ordering::AcqRel);
            if attempt == 0 {
                let body = "<Error><Code>SlowDown</Code></Error>";
                return Ok(http::Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .header(http::header::CONTENT_TYPE, "application/xml")
                    .header(http::header::CONTENT_LENGTH, body.len().to_string())
                    .header(http::header::RETRY_AFTER, "4")
                    .body(body.to_owned().into())
                    .expect("construct range-retry SlowDown response"));
            }

            Ok(http::Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(http::header::CONTENT_LENGTH, "11")
                .header(http::header::CONTENT_RANGE, "bytes 0-10/11")
                .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                .header(http::header::ETAG, "\"range-retry-etag\"")
                .header("x-amz-version-id", "range-retry-version")
                .body(Bytes::from_static(b"hello-world").into())
                .expect("construct successful guarded range response"))
        }
    }

    impl RangeRetryHttpService {
        fn new() -> Self {
            Self {
                get_attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }
    }

    #[derive(Clone)]
    struct OversizedRangeBodyHttpService {
        get_attempts: Arc<AtomicUsize>,
    }

    impl fmt::Debug for OversizedRangeBodyHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("OversizedRangeBodyHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for OversizedRangeBodyHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            if request.method() == Method::HEAD {
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"oversized-range-etag\"")
                    .header("x-amz-version-id", "oversized-range-version")
                    .body(Bytes::new().into())
                    .expect("construct oversized-range HEAD response"));
            }

            assert_eq!(request.method(), Method::GET);
            self.get_attempts.fetch_add(1, Ordering::AcqRel);
            Ok(http::Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(http::header::CONTENT_LENGTH, "11")
                .header(http::header::CONTENT_RANGE, "bytes 0-10/11")
                .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                .header(http::header::ETAG, "\"oversized-range-etag\"")
                .header("x-amz-version-id", "oversized-range-version")
                .body(object_store::client::HttpResponseBody::new(
                    ChunkSequenceBody(VecDeque::from([
                        Bytes::from_static(b"hello-world"),
                        Bytes::from_static(b"x"),
                    ])),
                ))
                .expect("construct oversized guarded range response"))
        }
    }

    impl OversizedRangeBodyHttpService {
        fn new() -> Self {
            Self {
                get_attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }
    }

    #[derive(Clone)]
    struct OversizedRangeErrorBodyHttpService {
        get_attempts: Arc<AtomicUsize>,
    }

    impl fmt::Debug for OversizedRangeErrorBodyHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("OversizedRangeErrorBodyHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for OversizedRangeErrorBodyHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            if request.method() == Method::HEAD {
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"oversized-error-etag\"")
                    .header("x-amz-version-id", "oversized-error-version")
                    .body(Bytes::new().into())
                    .expect("construct oversized-error HEAD response"));
            }

            assert_eq!(request.method(), Method::GET);
            self.get_attempts.fetch_add(1, Ordering::AcqRel);
            let mut body = b"<Error><Code>AccessDenied</Code></Error>".to_vec();
            body.resize(MAX_SANITIZED_ERROR_BODY_BYTES + 1, b' ');
            Ok(http::Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(http::header::CONTENT_TYPE, "application/xml")
                .body(object_store::client::HttpResponseBody::new(
                    ChunkSequenceBody(VecDeque::from([Bytes::from(body)])),
                ))
                .expect("construct oversized guarded-range error response"))
        }
    }

    impl OversizedRangeErrorBodyHttpService {
        fn new() -> Self {
            Self {
                get_attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }
    }

    #[derive(Clone)]
    struct PendingRangeBodyHttpService {
        get_attempts: Arc<AtomicUsize>,
    }

    impl fmt::Debug for PendingRangeBodyHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("PendingRangeBodyHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for PendingRangeBodyHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            if request.method() == Method::HEAD {
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"pending-range-etag\"")
                    .header("x-amz-version-id", "pending-range-version")
                    .body(Bytes::new().into())
                    .expect("construct pending-range HEAD response"));
            }

            assert_eq!(request.method(), Method::GET);
            self.get_attempts.fetch_add(1, Ordering::AcqRel);
            Ok(http::Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(http::header::CONTENT_LENGTH, "11")
                .header(http::header::CONTENT_RANGE, "bytes 0-10/11")
                .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                .header(http::header::ETAG, "\"pending-range-etag\"")
                .header("x-amz-version-id", "pending-range-version")
                .body(object_store::client::HttpResponseBody::new(
                    PrefixThenPendingBody(Some(Bytes::from_static(b"hello"))),
                ))
                .expect("construct incomplete guarded range response"))
        }
    }

    impl PendingRangeBodyHttpService {
        fn new() -> Self {
            Self {
                get_attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }
    }

    #[derive(Clone)]
    struct BlockingHttpService {
        calls: Arc<AtomicUsize>,
        active: Arc<AtomicUsize>,
        max_active: Arc<AtomicUsize>,
        released: Arc<AtomicBool>,
        changed: Arc<Notify>,
    }

    impl fmt::Debug for BlockingHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("BlockingHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for BlockingHttpService {
        async fn call(
            &self,
            _request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            let active = self.active.fetch_add(1, Ordering::AcqRel) + 1;
            self.max_active.fetch_max(active, Ordering::AcqRel);
            loop {
                let changed = self.changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if self.released.load(Ordering::Acquire) {
                    break;
                }
                changed.await;
            }
            self.active.fetch_sub(1, Ordering::AcqRel);
            Ok(http::Response::builder()
                .status(StatusCode::OK)
                .header(http::header::CONTENT_LENGTH, "11")
                .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                .header(http::header::ETAG, "\"blocking-etag\"")
                .header("x-amz-version-id", "blocking-version")
                .body(Bytes::new().into())
                .expect("construct blocking HEAD response"))
        }
    }

    impl BlockingHttpService {
        fn new() -> Self {
            Self {
                calls: Arc::new(AtomicUsize::new(0)),
                active: Arc::new(AtomicUsize::new(0)),
                max_active: Arc::new(AtomicUsize::new(0)),
                released: Arc::new(AtomicBool::new(false)),
                changed: Arc::new(Notify::new()),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn release(&self) {
            self.released.store(true, Ordering::Release);
            self.changed.notify_waiters();
        }
    }

    struct DiscoveryRetryFixture {
        endpoint: String,
        requests: Arc<Mutex<Vec<RetryRequest>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl DiscoveryRetryFixture {
        async fn spawn(retry_after: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated discovery retry fixture");
            let address = listener
                .local_addr()
                .expect("read discovery retry fixture address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let responses = Arc::new(Mutex::new(VecDeque::from([
                (503_u16, Some(retry_after)),
                (200_u16, None),
            ])));
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let request = read_retry_request(&mut stream).await;
                    captured
                        .lock()
                        .expect("discovery retry fixture request lock")
                        .push(request);
                    let (status, retry_after) = responses
                        .lock()
                        .expect("discovery retry fixture response lock")
                        .pop_front()
                        .expect("one discovery response per attempt");
                    let (body, retry_header) = if status == 200 {
                        (
                            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListAllMyBucketsResult><Buckets><Bucket><Name>warehouse</Name></Bucket></Buckets></ListAllMyBucketsResult>".to_owned(),
                            String::new(),
                        )
                    } else {
                        (
                            "<Error><Code>SlowDown</Code></Error>".to_owned(),
                            retry_after
                                .map(|value| format!("Retry-After: {value}\r\n"))
                                .unwrap_or_default(),
                        )
                    };
                    let response = format!(
                        "HTTP/1.1 {status} Fixture\r\nContent-Type: application/xml\r\n{retry_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream
                        .write_all(response.as_bytes())
                        .await
                        .expect("write discovery retry response");
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                task,
            }
        }

        fn request_count(&self) -> usize {
            self.requests
                .lock()
                .expect("discovery retry fixture request lock")
                .len()
        }
    }

    impl Drop for DiscoveryRetryFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    struct DiscoveryPageFixture {
        endpoint: String,
        requests: Arc<Mutex<Vec<RetryRequest>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl DiscoveryPageFixture {
        async fn spawn(bodies: impl IntoIterator<Item = String>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated discovery page fixture");
            let address = listener
                .local_addr()
                .expect("read discovery page fixture address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let bodies = Arc::new(Mutex::new(bodies.into_iter().collect::<VecDeque<_>>()));
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let request = read_retry_request(&mut stream).await;
                    captured
                        .lock()
                        .expect("discovery page fixture request lock")
                        .push(request);
                    let body = bodies
                        .lock()
                        .expect("discovery page fixture response lock")
                        .pop_front()
                        .expect("one discovery body per service page");
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream
                        .write_all(response.as_bytes())
                        .await
                        .expect("write discovery page response");
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                task,
            }
        }

        fn request_count(&self) -> usize {
            self.requests
                .lock()
                .expect("discovery page fixture request lock")
                .len()
        }
    }

    impl Drop for DiscoveryPageFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    struct PausedDiscoveryFixture {
        endpoint: String,
        request_seen: Arc<Notify>,
        release_response: Arc<Notify>,
        task: tokio::task::JoinHandle<()>,
    }

    impl PausedDiscoveryFixture {
        async fn spawn() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated paused discovery fixture");
            let address = listener
                .local_addr()
                .expect("read paused discovery fixture address");
            let request_seen = Arc::new(Notify::new());
            let release_response = Arc::new(Notify::new());
            let served_request = Arc::clone(&request_seen);
            let served_release = Arc::clone(&release_response);
            let task = tokio::spawn(async move {
                let (mut stream, _) = listener
                    .accept()
                    .await
                    .expect("accept paused discovery request");
                let _ = read_retry_request(&mut stream).await;
                served_request.notify_one();
                served_release.notified().await;
                let body = "<ListAllMyBucketsResult><Buckets><Bucket><Name>late</Name></Bucket></Buckets></ListAllMyBucketsResult>";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream
                    .write_all(response.as_bytes())
                    .await
                    .expect("write paused discovery response");
            });
            Self {
                endpoint: format!("http://{address}"),
                request_seen,
                release_response,
                task,
            }
        }

        async fn wait_for_request(&self) {
            timeout(Duration::from_secs(1), self.request_seen.notified())
                .await
                .expect("paused fixture observes the discovery request");
        }

        fn release_response(&self) {
            self.release_response.notify_one();
        }
    }

    impl Drop for PausedDiscoveryFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    struct PausedRangeFixture {
        endpoint: String,
        requests: Arc<Mutex<Vec<RetryRequest>>>,
        range_seen: Arc<Notify>,
        release_range: Arc<Notify>,
        task: tokio::task::JoinHandle<()>,
    }

    impl PausedRangeFixture {
        async fn spawn() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated paused-range fixture");
            let address = listener
                .local_addr()
                .expect("read paused-range fixture address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let range_seen = Arc::new(Notify::new());
            let served_range_seen = Arc::clone(&range_seen);
            let release_range = Arc::new(Notify::new());
            let served_release_range = Arc::clone(&release_range);
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let request = read_retry_request(&mut stream).await;
                    let is_range = request.1.contains_key("range");
                    captured
                        .lock()
                        .expect("paused-range fixture request lock")
                        .push(request);
                    if is_range {
                        served_range_seen.notify_one();
                        served_release_range.notified().await;
                        stream
                            .write_all(
                                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 11\r\nContent-Range: bytes 0-10/11\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nETag: \"retry-etag\"\r\nx-amz-version-id: retry-version\r\nConnection: close\r\n\r\nhello-world",
                            )
                            .await
                            .expect("write paused guarded range response");
                    } else {
                        stream
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nETag: \"retry-etag\"\r\nx-amz-version-id: retry-version\r\nConnection: close\r\n\r\n",
                            )
                            .await
                            .expect("write paused-range observation response");
                    }
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                range_seen,
                release_range,
                task,
            }
        }

        async fn wait_for_range(&self) {
            timeout(Duration::from_secs(1), self.range_seen.notified())
                .await
                .expect("paused-range fixture observes the guarded GET");
        }

        fn release_range(&self) {
            self.release_range.notify_one();
        }

        fn request_count(&self) -> usize {
            self.requests
                .lock()
                .expect("paused-range fixture request lock")
                .len()
        }
    }

    impl Drop for PausedRangeFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    struct UnterminatedDiscoveryErrorFixture {
        endpoint: String,
        requests: Arc<Mutex<Vec<RetryRequest>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl UnterminatedDiscoveryErrorFixture {
        async fn spawn(body_bytes: usize) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind isolated bounded-error fixture");
            let address = listener
                .local_addr()
                .expect("read bounded-error fixture address");
            let requests = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&requests);
            let task = tokio::spawn(async move {
                let (mut stream, _) = listener
                    .accept()
                    .await
                    .expect("accept bounded-error request");
                let request = read_retry_request(&mut stream).await;
                captured
                    .lock()
                    .expect("bounded-error fixture request lock")
                    .push(request);
                let mut body = b"<Error><Code>AccessDenied</Code></Error>".to_vec();
                assert!(body_bytes >= body.len());
                body.resize(body_bytes, b' ');
                let headers = format!(
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/xml\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
                    body.len()
                );
                stream
                    .write_all(headers.as_bytes())
                    .await
                    .expect("write bounded-error headers");
                stream
                    .write_all(&body)
                    .await
                    .expect("write bounded-error prefix");
                stream
                    .write_all(b"\r\n")
                    .await
                    .expect("finish bounded-error chunk");
                std::future::pending::<()>().await;
            });
            Self {
                endpoint: format!("http://{address}"),
                requests,
                task,
            }
        }

        fn request_count(&self) -> usize {
            self.requests
                .lock()
                .expect("bounded-error fixture request lock")
                .len()
        }
    }

    impl Drop for UnterminatedDiscoveryErrorFixture {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    fn test_native_credential_store() -> NativeCredentialStore {
        let values = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
        let add_values = Arc::clone(&values);
        let read_values = Arc::clone(&values);
        let delete_values = Arc::clone(&values);
        NativeCredentialStore::new(
            move |binding_id, payload| {
                let values = Arc::clone(&add_values);
                async move {
                    values
                        .lock()
                        .expect("test credential lock")
                        .insert(binding_id, payload.as_bytes().to_vec());
                    Ok(())
                }
            },
            move |binding_id| {
                let values = Arc::clone(&read_values);
                async move {
                    let bytes = values
                        .lock()
                        .expect("test credential lock")
                        .get(&binding_id)
                        .cloned()
                        .ok_or(NativeCredentialStoreError::Missing)?;
                    NativeCredentialPayload::new(bytes)
                        .map_err(|_| NativeCredentialStoreError::Misconfigured)
                }
            },
            move |binding_id| {
                let values = Arc::clone(&delete_values);
                async move {
                    values
                        .lock()
                        .expect("test credential lock")
                        .remove(&binding_id);
                    Ok(())
                }
            },
        )
    }

    /// Points the lease-binding path at a fixture's HTTP service.
    ///
    /// `test_authority` builds `ConnectionEndpoint::Custom { base_url: endpoint }`
    /// verbatim, so the endpoint string a test already passes is the key. Needed
    /// because a member Open binds its own freshly resolved lease below the
    /// caller; see `TEST_LEASE_TRANSPORTS`.
    fn register_fixture_transport(endpoint: &str, service: &HudiFixtureHttpService) {
        register_test_lease_transport(
            &ConnectionEndpoint::Custom {
                base_url: endpoint.to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                Duration::ZERO,
                64,
            ))),
            service.client(),
        );
    }

    async fn test_authority(
        endpoint: &str,
    ) -> (tempfile::TempDir, ConnectionAuthority, String, String) {
        let credential = NativeStaticCredential::new(
            "retry-access-key".to_owned(),
            "retry-secret-key".to_owned(),
            Some("retry-session-token".to_owned()),
        )
        .expect("valid retry credential");
        test_authority_with_credential(endpoint, credential).await
    }

    async fn test_authority_with_credential(
        endpoint: &str,
        credential: NativeStaticCredential,
    ) -> (tempfile::TempDir, ConnectionAuthority, String, String) {
        let directory = tempfile::tempdir().expect("create settings directory");
        let settings = match NativeSettings::open(directory.path()).expect("open test settings") {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("test settings begin empty"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            test_native_credential_store(),
        );
        let presenter = NativeStaticCredentialPresenter::new(move || async move {
            Ok(NativeStaticCredentialPromptOutcome::Submitted(credential))
        });
        let connection = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateConnection {
                    expected_document_revision: 0,
                    display_name: "Retry fixture".to_owned(),
                    presentation_order: 0,
                    endpoint: ConnectionEndpoint::Custom {
                        base_url: endpoint.to_owned(),
                        signing_region: "us-east-1".to_owned(),
                        default_bucket_region: "us-east-1".to_owned(),
                    },
                    addressing: Addressing::PathStyle,
                    transport: TransportSecurity::HttpCleartext,
                    credential_source: CredentialSourceIntent::KeychainStatic,
                },
                presenter,
            )
            .await
            .expect("create retry Connection");
        let ConnectionMutationOutcome::Applied(connection) = connection else {
            panic!("credential handoff completes")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = connection.target
        else {
            panic!("Connection mutation returns identity")
        };
        (directory, authority, connection_id, connection_revision)
    }

    async fn test_access_lease(endpoint: &str) -> (tempfile::TempDir, AccessLease) {
        let (directory, mut authority, connection_id, connection_revision) =
            test_authority(endpoint).await;
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Retry root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create retry Mount");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount mutation returns identity")
        };
        let lease = authority
            .acquire(AccessIntent {
                connection_id,
                connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire retry lease");
        (directory, lease)
    }

    async fn test_access_leases(
        endpoint: &str,
        count: usize,
    ) -> (tempfile::TempDir, Vec<AccessLease>) {
        let (directory, mut authority, connection_id, connection_revision) =
            test_authority(endpoint).await;
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Hudi root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount identity")
        };
        let mut leases = Vec::new();
        for _ in 0..count {
            leases.push(
                authority
                    .acquire(AccessIntent {
                        connection_id: connection_id.clone(),
                        connection_revision: connection_revision.clone(),
                        target: RegistryDerivedTarget::MountedRoot {
                            mount_id: mount_id.clone(),
                        },
                    })
                    .await
                    .unwrap(),
            );
        }
        (directory, leases)
    }

    async fn test_access_leases_with_prefix(
        endpoint: &str,
        prefix: &str,
        count: usize,
    ) -> (tempfile::TempDir, Vec<AccessLease>) {
        let (directory, mut authority, connection_id, connection_revision) =
            test_authority(endpoint).await;
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Exact table root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: prefix.to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount identity")
        };
        let mut leases = Vec::new();
        for _ in 0..count {
            leases.push(
                authority
                    .acquire(AccessIntent {
                        connection_id: connection_id.clone(),
                        connection_revision: connection_revision.clone(),
                        target: RegistryDerivedTarget::MountedRoot {
                            mount_id: mount_id.clone(),
                        },
                    })
                    .await
                    .unwrap(),
            );
        }
        (directory, leases)
    }

    async fn test_access_lease_for_connection(
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        region_binding: RegionBinding,
    ) -> (tempfile::TempDir, AccessLease) {
        let directory = tempfile::tempdir().expect("create settings directory");
        let settings = match NativeSettings::open(directory.path()).expect("open test settings") {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("test settings begin empty"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            test_native_credential_store(),
        );
        let presenter = NativeStaticCredentialPresenter::new(|| async move {
            Ok(NativeStaticCredentialPromptOutcome::Submitted(
                NativeStaticCredential::new(
                    "endpoint-access-key".to_owned(),
                    "endpoint-secret-key".to_owned(),
                    None,
                )
                .expect("valid endpoint-test credential"),
            ))
        });
        let connection = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateConnection {
                    expected_document_revision: 0,
                    display_name: "Endpoint fixture".to_owned(),
                    presentation_order: 0,
                    endpoint,
                    addressing,
                    transport,
                    credential_source: CredentialSourceIntent::KeychainStatic,
                },
                presenter,
            )
            .await
            .expect("create endpoint-test Connection");
        let ConnectionMutationOutcome::Applied(connection) = connection else {
            panic!("endpoint-test credential handoff completes")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = connection.target
        else {
            panic!("endpoint-test Connection returns identity")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Endpoint root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding,
            })
            .expect("create endpoint-test Mount");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("endpoint-test Mount completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("endpoint-test Mount returns identity")
        };
        let lease = authority
            .acquire(AccessIntent {
                connection_id,
                connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire endpoint-test lease");
        (directory, lease)
    }

    async fn test_discovery_lease(endpoint: &str) -> (tempfile::TempDir, ConnectionDiscoveryLease) {
        let (directory, mut authority, connection_id, connection_revision) =
            test_authority(endpoint).await;
        let lease = authority
            .acquire_bucket_discovery(&connection_id, &connection_revision)
            .await
            .expect("acquire retry discovery lease");
        (directory, lease)
    }

    async fn test_discovery_lease_for_connection(
        endpoint: ConnectionEndpoint,
        transport: TransportSecurity,
    ) -> (tempfile::TempDir, ConnectionDiscoveryLease) {
        let directory = tempfile::tempdir().expect("create settings directory");
        let settings = match NativeSettings::open(directory.path()).expect("open test settings") {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("test settings begin empty"),
        };
        let mut authority = ConnectionAuthority::new_with_native_credential_store(
            settings,
            test_native_credential_store(),
        );
        let presenter = NativeStaticCredentialPresenter::new(|| async move {
            Ok(NativeStaticCredentialPromptOutcome::Submitted(
                NativeStaticCredential::new(
                    "discovery-access-key".to_owned(),
                    "discovery-secret-key".to_owned(),
                    None,
                )
                .expect("valid discovery-test credential"),
            ))
        });
        let connection = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateConnection {
                    expected_document_revision: 0,
                    display_name: "Discovery endpoint fixture".to_owned(),
                    presentation_order: 0,
                    endpoint,
                    addressing: Addressing::PathStyle,
                    transport,
                    credential_source: CredentialSourceIntent::KeychainStatic,
                },
                presenter,
            )
            .await
            .expect("create discovery endpoint-test Connection");
        let ConnectionMutationOutcome::Applied(connection) = connection else {
            panic!("discovery endpoint-test credential handoff completes")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = connection.target
        else {
            panic!("discovery endpoint-test Connection returns identity")
        };
        let lease = authority
            .acquire_bucket_discovery(&connection_id, &connection_revision)
            .await
            .expect("acquire discovery endpoint-test lease");
        (directory, lease)
    }

    #[tokio::test]
    async fn aws_bucket_region_resolution_accepts_a_bounded_header_on_forbidden_head() {
        let (_directory, lease) = test_discovery_lease_for_connection(
            ConnectionEndpoint::AwsRegional {
                region: "us-east-1".to_owned(),
            },
            TransportSecurity::HttpsSystemTrust,
        )
        .await;
        let service =
            BucketRegionHttpService::new(StatusCode::FORBIDDEN, Some("us-west-2".to_owned()));
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct AWS bucket-region client");

        let resolution = client
            .resolve_aws_bucket_region("warehouse")
            .await
            .expect("the safe AWS region header resolves independently of access");

        assert!(!resolution.connection_revision.is_empty());
        assert_eq!(resolution.region, "us-west-2");
        assert_eq!(
            resolution.remote_read_summary.operation,
            RemoteReadSummaryOperation::BucketRegionResolution
        );
        assert_eq!(resolution.remote_read_summary.logical_requests, 1);
        assert_eq!(resolution.remote_read_summary.http_attempts, 1);
        assert_eq!(resolution.remote_read_summary.admitted_source_bytes, 0);
        let requests = service.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, Method::HEAD);
        assert_eq!(
            requests[0].uri,
            "https://s3.us-east-1.amazonaws.com/warehouse/"
        );
        assert!(requests[0].headers.contains_key("authorization"));
    }

    #[tokio::test]
    async fn bucket_region_resolution_rejects_non_aws_and_invalid_evidence_before_admission() {
        let (_directory, lease) = test_discovery_lease_for_connection(
            ConnectionEndpoint::Custom {
                base_url: "https://objects.example.test".to_owned(),
                signing_region: "custom-signing".to_owned(),
                default_bucket_region: "custom-default".to_owned(),
            },
            TransportSecurity::HttpsSystemTrust,
        )
        .await;
        let service = BucketRegionHttpService::new(StatusCode::OK, Some("us-west-2".to_owned()));
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct custom discovery client");
        let error = client
            .resolve_aws_bucket_region("warehouse")
            .await
            .expect_err("custom endpoints never inherit AWS region resolution");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::Unsupported);
        assert!(service.requests().is_empty());

        let (_directory, lease) = test_discovery_lease_for_connection(
            ConnectionEndpoint::AwsRegional {
                region: "us-east-1".to_owned(),
            },
            TransportSecurity::HttpsSystemTrust,
        )
        .await;
        let oversized = "r".repeat(129);
        let service = BucketRegionHttpService::new(StatusCode::FORBIDDEN, Some(oversized));
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct bounded AWS region client");
        let error = client
            .resolve_aws_bucket_region("warehouse")
            .await
            .expect_err("oversized region evidence is never projected");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidResponse);
        let summary = error
            .remote_read_summary()
            .expect("terminal evidence failure retains one bounded summary");
        assert_eq!(
            summary.operation,
            RemoteReadSummaryOperation::BucketRegionResolution
        );

        let invalid_bucket = client
            .resolve_aws_bucket_region("../warehouse")
            .await
            .expect_err("bucket input is validated before dispatch");
        assert_eq!(
            invalid_bucket.code(),
            BucketDiscoveryErrorCode::InvalidRequest
        );
        assert_eq!(service.requests().len(), 1);

        let (_directory, lease) = test_discovery_lease_for_connection(
            ConnectionEndpoint::AwsRegional {
                region: "us-east-1".to_owned(),
            },
            TransportSecurity::HttpsSystemTrust,
        )
        .await;
        let service = BucketRegionHttpService::new(StatusCode::MOVED_PERMANENTLY, None);
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct redirect-rejecting AWS region client");
        let error = client
            .resolve_aws_bucket_region("warehouse")
            .await
            .expect_err("a redirect without bounded region evidence is never followed");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::RedirectRejected);
        assert_eq!(service.requests().len(), 1);
    }

    #[tokio::test]
    async fn scripted_transport_proves_exact_endpoint_addressing_and_signing_region() {
        let cases = [
            (
                "custom IPv4 path style",
                ConnectionEndpoint::Custom {
                    base_url: "http://192.0.2.10:9443".to_owned(),
                    signing_region: "custom-signing-1".to_owned(),
                    default_bucket_region: "bucket-default-1".to_owned(),
                },
                Addressing::PathStyle,
                TransportSecurity::HttpCleartext,
                RegionBinding::Fixed {
                    region: "bucket-fixed-9".to_owned(),
                },
                "http://192.0.2.10:9443/warehouse/tables/exact.parquet",
                "192.0.2.10:9443",
                "custom-signing-1",
            ),
            (
                "custom IPv6 path style",
                ConnectionEndpoint::Custom {
                    base_url: "http://[2001:db8::10]:9443".to_owned(),
                    signing_region: "custom-signing-2".to_owned(),
                    default_bucket_region: "bucket-default-2".to_owned(),
                },
                Addressing::PathStyle,
                TransportSecurity::HttpCleartext,
                RegionBinding::ConnectionDefault,
                "http://[2001:db8::10]:9443/warehouse/tables/exact.parquet",
                "[2001:db8::10]:9443",
                "custom-signing-2",
            ),
            (
                "custom virtual hosted",
                ConnectionEndpoint::Custom {
                    base_url: "https://storage.example.test:9443".to_owned(),
                    signing_region: "custom-signing-3".to_owned(),
                    default_bucket_region: "bucket-default-3".to_owned(),
                },
                Addressing::VirtualHostedStyle,
                TransportSecurity::HttpsSystemTrust,
                RegionBinding::ConnectionDefault,
                "https://warehouse.storage.example.test:9443/tables/exact.parquet",
                "warehouse.storage.example.test:9443",
                "custom-signing-3",
            ),
            (
                "AWS regional path style with fixed bucket region",
                ConnectionEndpoint::AwsRegional {
                    region: "us-east-1".to_owned(),
                },
                Addressing::PathStyle,
                TransportSecurity::HttpsSystemTrust,
                RegionBinding::Fixed {
                    region: "us-west-2".to_owned(),
                },
                "https://s3.us-west-2.amazonaws.com/warehouse/tables/exact.parquet",
                "s3.us-west-2.amazonaws.com",
                "us-west-2",
            ),
            (
                "AWS regional virtual hosted with fixed bucket region",
                ConnectionEndpoint::AwsRegional {
                    region: "us-east-1".to_owned(),
                },
                Addressing::VirtualHostedStyle,
                TransportSecurity::HttpsSystemTrust,
                RegionBinding::Fixed {
                    region: "eu-central-1".to_owned(),
                },
                "https://warehouse.s3.eu-central-1.amazonaws.com/tables/exact.parquet",
                "warehouse.s3.eu-central-1.amazonaws.com",
                "eu-central-1",
            ),
        ];

        for (
            label,
            endpoint,
            addressing,
            transport,
            region_binding,
            expected_uri,
            expected_host,
            expected_signing_region,
        ) in cases
        {
            let service = CapturingHttpService::new();
            let (_directory, lease) =
                test_access_lease_for_connection(endpoint, addressing, transport, region_binding)
                    .await;
            let runtime: Arc<dyn RemoteExecutionRuntime> =
                Arc::new(DeterministicRemoteRuntime::new([]));
            let client = S3ConnectionClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime,
                Some(service.client()),
            )
            .unwrap_or_else(|error| panic!("{label}: construct client: {error}"));
            client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::ParquetOpen)
                .observe("exact.parquet")
                .await
                .unwrap_or_else(|error| panic!("{label}: observe exact object: {error}"));

            let requests = service.requests();
            assert_eq!(requests.len(), 1, "{label}");
            let request = &requests[0];
            assert_eq!(request.method, Method::HEAD, "{label}");
            assert_eq!(request.uri, expected_uri, "{label}");
            assert_eq!(
                request.headers.get("host").map(String::as_str),
                Some(expected_host),
                "{label}"
            );
            assert_eq!(
                request.headers.get("accept-encoding").map(String::as_str),
                Some("identity"),
                "{label}"
            );
            let authorization = request
                .headers
                .get("authorization")
                .unwrap_or_else(|| panic!("{label}: signed request has Authorization"));
            assert!(
                authorization.contains(&format!("/{expected_signing_region}/s3/aws4_request")),
                "{label}: wrong signing scope"
            );
        }
    }

    #[tokio::test]
    async fn guarded_range_accepts_exactly_eight_mib_and_rejects_one_more_before_dispatch() {
        let endpoint = "http://range-boundary.example.test:9443";
        let (_directory, lease) = test_access_lease(endpoint).await;
        let service = CapturingHttpService::with_object_size(MAX_RANGE_BYTES + 1);
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct range-boundary client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("range-boundary.parquet")
            .await
            .expect("bind the range-boundary object Revision");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        let bytes = operation
            .read_range(&object, 0..MAX_RANGE_BYTES)
            .await
            .expect("the exact 8 MiB range is admitted");
        assert_eq!(bytes.len() as u64, MAX_RANGE_BYTES);
        let requests_before_rejection = service.requests();
        assert_eq!(
            requests_before_rejection
                .iter()
                .filter(|request| request.method == Method::GET)
                .count(),
            usize::try_from(MAX_RANGE_BYTES / CACHE_BLOCK_BYTES)
                .expect("the bounded block count fits usize")
        );
        for request in requests_before_rejection
            .iter()
            .filter(|request| request.method == Method::GET)
        {
            assert!(request.headers.contains_key("range"));
            assert!(request.uri.contains("versionId=scripted-version"));
        }

        let error = operation
            .read_range(&object, 0..MAX_RANGE_BYTES + 1)
            .await
            .expect_err("an 8 MiB plus one-byte semantic range is rejected");
        assert_eq!(error.code(), RemoteAccessErrorCode::RangeTooLarge);
        assert_eq!(
            service.requests().len(),
            requests_before_rejection.len(),
            "the oversized range dispatches neither a range nor a full-object fallback"
        );
    }

    #[tokio::test]
    async fn object_observation_accounts_error_body_and_honors_retry_after() {
        let service = ObservationHttpService::slowdown_then_success(4);
        let runtime = Arc::new(DeterministicRemoteRuntime::new([Duration::from_millis(10)]));
        let (_directory, lease) = test_access_lease("http://storage.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            Arc::clone(&runtime) as Arc<dyn RemoteExecutionRuntime>,
            Some(service.client()),
        )
        .expect("construct scripted observation client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        operation
            .observe("exact.parquet")
            .await
            .expect("the second identical guarded HEAD succeeds");

        assert_eq!(service.requests.load(Ordering::Acquire), 2);
        assert_eq!(runtime.sleeps(), vec![Duration::from_secs(4)]);
        let summary = operation.successful_summary();
        assert_eq!(summary.logical_requests, 1);
        assert_eq!(summary.http_attempts, 2);
        assert_eq!(summary.retries, 1);
        assert_eq!(summary.throttling_retries, 1);
        assert_eq!(
            summary.wire_body_bytes,
            b"<Error><Code>SlowDown</Code></Error>".len() as u64
        );
    }

    #[tokio::test]
    async fn guarded_range_accounts_retry_body_and_honors_retry_after() {
        let service = RangeRetryHttpService::new();
        let runtime = Arc::new(DeterministicRemoteRuntime::new([Duration::from_millis(10)]));
        let (_directory, lease) = test_access_lease("http://storage.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            Arc::clone(&runtime) as Arc<dyn RemoteExecutionRuntime>,
            Some(service.client()),
        )
        .expect("construct range-retry client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("retry-range.parquet")
            .await
            .expect("bind the exact object Revision");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        assert_eq!(
            operation
                .read_range(&object, 0..1)
                .await
                .expect("the identical guarded range succeeds after one retry")
                .as_ref(),
            b"h"
        );

        assert_eq!(service.get_attempts.load(Ordering::Acquire), 2);
        assert_eq!(runtime.sleeps(), vec![Duration::from_secs(4)]);
        let summary = operation.successful_summary();
        assert_eq!(summary.logical_requests, 1);
        assert_eq!(summary.http_attempts, 2);
        assert_eq!(summary.retries, 1);
        assert_eq!(summary.throttling_retries, 1);
        assert_eq!(
            summary.wire_body_bytes,
            (b"<Error><Code>SlowDown</Code></Error>".len() + b"hello-world".len()) as u64
        );
        assert_eq!(summary.admitted_source_bytes, b"hello-world".len() as u64);
        assert_eq!(summary.coalescing_overread_bytes, 10);
    }

    #[tokio::test]
    async fn guarded_range_counts_an_oversized_stream_chunk_before_rejecting_it() {
        let service = OversizedRangeBodyHttpService::new();
        let (_directory, lease) = test_access_lease("http://oversized.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct oversized-range client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("oversized-range.parquet")
            .await
            .expect("bind the exact object Revision");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        let error = operation
            .read_range(&object, 1..5)
            .await
            .expect_err("a byte beyond the declared range must fail closed");

        assert_eq!(error.code(), RemoteAccessErrorCode::RangeUnsupported);
        assert_eq!(service.get_attempts.load(Ordering::Acquire), 1);
        let summary = operation.failed_summary();
        assert_eq!(summary.admitted_source_bytes, 0);
        assert_eq!(summary.wire_body_bytes, 12);
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(summary.retries, 0);
    }

    #[tokio::test]
    async fn guarded_range_counts_the_full_observed_error_chunk_but_retains_only_the_ceiling() {
        let service = OversizedRangeErrorBodyHttpService::new();
        let (_directory, lease) =
            test_access_lease("http://oversized-error.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct oversized range-error client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("oversized-error.parquet")
            .await
            .expect("bind the exact object Revision");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        let error = operation
            .read_range(&object, 0..1)
            .await
            .expect_err("the definitive permission response remains terminal");

        assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
        assert_eq!(service.get_attempts.load(Ordering::Acquire), 1);
        let summary = operation.failed_summary();
        assert_eq!(summary.admitted_source_bytes, 0);
        assert_eq!(
            summary.wire_body_bytes,
            (MAX_SANITIZED_ERROR_BODY_BYTES + 1) as u64
        );
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(summary.retries, 0);
    }

    #[tokio::test]
    async fn object_observation_stops_at_the_sanitized_error_body_ceiling() {
        let service = ObservationHttpService::permission_denied_at_body_ceiling();
        let (_directory, lease) = test_access_lease("http://storage.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct bounded-error observation client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            operation.observe("bounded-error.parquet"),
        )
        .await
        .expect("bounded object error parsing does not wait for peer EOF");
        let error = result.expect_err("the object permission error remains terminal");

        assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
        assert_eq!(service.requests.load(Ordering::Acquire), 1);
        let summary = operation.failed_summary();
        assert_eq!(summary.logical_requests, 1);
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(
            summary.wire_body_bytes,
            MAX_SANITIZED_ERROR_BODY_BYTES as u64
        );
        assert_eq!(summary.limiting_axis, None);
        assert!(!summary.byte_limited);
    }

    #[tokio::test]
    async fn object_observation_counts_a_full_error_chunk_beyond_the_diagnostic_ceiling() {
        let service = ObservationHttpService::permission_denied_beyond_body_ceiling();
        let (_directory, lease) = test_access_lease("http://storage.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct oversized-error observation client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        let error = operation
            .observe("oversized-observation-error.parquet")
            .await
            .expect_err("the permission error remains terminal");

        assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
        assert_eq!(service.requests.load(Ordering::Acquire), 1);
        let summary = operation.failed_summary();
        assert_eq!(summary.admitted_source_bytes, 0);
        assert_eq!(
            summary.wire_body_bytes,
            (MAX_SANITIZED_ERROR_BODY_BYTES + 1) as u64
        );
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(summary.retries, 0);
    }

    #[tokio::test]
    async fn virtual_hosted_custom_endpoints_reject_ip_literals_before_dispatch() {
        for base_url in ["http://192.0.2.10:9443", "http://[2001:db8::10]:9443"] {
            let service = CapturingHttpService::new();
            let (_directory, lease) = test_access_lease_for_connection(
                ConnectionEndpoint::Custom {
                    base_url: base_url.to_owned(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                Addressing::VirtualHostedStyle,
                TransportSecurity::HttpCleartext,
                RegionBinding::ConnectionDefault,
            )
            .await;
            let runtime: Arc<dyn RemoteExecutionRuntime> =
                Arc::new(DeterministicRemoteRuntime::new([]));
            let error = S3ConnectionClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime,
                Some(service.client()),
            )
            .expect_err("virtual-hosted IP literals are outside the admitted endpoint subset");
            assert_eq!(error.code(), RemoteAccessErrorCode::EndpointUnavailable);
            assert!(service.requests().is_empty());
        }
    }

    #[tokio::test]
    async fn scripted_discovery_uses_the_service_root_and_exact_signing_region() {
        let cases = [
            (
                "custom service root",
                ConnectionEndpoint::Custom {
                    base_url: "http://storage.example.test:9443".to_owned(),
                    signing_region: "custom-discovery-1".to_owned(),
                    default_bucket_region: "us-west-2".to_owned(),
                },
                TransportSecurity::HttpCleartext,
                "us-west-2",
                "http://storage.example.test:9443/?bucket-region=us-west-2&max-buckets=500&prefix=ware",
                "storage.example.test:9443",
                "custom-discovery-1",
                false,
            ),
            (
                "AWS regional service root",
                ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".to_owned(),
                },
                TransportSecurity::HttpsSystemTrust,
                "us-west-2",
                "https://s3.us-west-2.amazonaws.com/?bucket-region=us-west-2&max-buckets=500&prefix=ware",
                "s3.us-west-2.amazonaws.com",
                "us-west-2",
                true,
            ),
        ];

        for (
            label,
            endpoint,
            transport,
            region_filter,
            expected_uri,
            expected_host,
            expected_signing_region,
            rejects_mismatched_region,
        ) in cases
        {
            let service = CapturingHttpService::new();
            let (_directory, lease) =
                test_discovery_lease_for_connection(endpoint, transport).await;
            let runtime: Arc<dyn RemoteExecutionRuntime> =
                Arc::new(DeterministicRemoteRuntime::new([]));
            let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime,
                Some(service.client()),
            )
            .unwrap_or_else(|error| panic!("{label}: construct discovery client: {error}"));

            if rejects_mismatched_region {
                let error = client
                    .discover_buckets(Some("ware".to_owned()), Some("eu-west-1".to_owned()), 30)
                    .await
                    .expect_err("AWS discovery region filter must match its Regional endpoint");
                assert_eq!(error.code(), BucketDiscoveryErrorCode::InvalidRequest);
                assert!(service.requests().is_empty(), "{label}");
            }

            let result = client
                .discover_buckets(Some("ware".to_owned()), Some(region_filter.to_owned()), 30)
                .await
                .unwrap_or_else(|error| panic!("{label}: discover one bucket: {error}"));
            assert_eq!(result.page.buckets.len(), 1, "{label}");
            assert_eq!(result.page.buckets[0].name, "warehouse", "{label}");

            let requests = service.requests();
            assert_eq!(requests.len(), 1, "{label}");
            let request = &requests[0];
            assert_eq!(request.method, Method::GET, "{label}");
            assert_eq!(request.uri, expected_uri, "{label}");
            assert_eq!(
                request.headers.get("host").map(String::as_str),
                Some(expected_host),
                "{label}"
            );
            assert_eq!(
                request.headers.get("accept-encoding").map(String::as_str),
                Some("identity"),
                "{label}"
            );
            let authorization = request
                .headers
                .get("authorization")
                .unwrap_or_else(|| panic!("{label}: signed discovery has Authorization"));
            assert!(
                authorization.contains(&format!("/{expected_signing_region}/s3/aws4_request")),
                "{label}: wrong discovery signing scope"
            );
        }
    }

    #[tokio::test]
    async fn revision_cache_enforces_its_byte_limit_with_observable_lru_eviction() {
        let object_size = 33 * CACHE_BLOCK_BYTES;
        let service = CapturingHttpService::with_object_size(object_size);
        let (_directory, lease) = test_access_lease_for_connection(
            ConnectionEndpoint::Custom {
                base_url: "http://cache.example.test".to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            Addressing::PathStyle,
            TransportSecurity::HttpCleartext,
            RegionBinding::ConnectionDefault,
        )
        .await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct cache-bound scripted client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("lru.parquet")
            .await
            .expect("observe the cache test object");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        for block in 0..32_u64 {
            let start = block * CACHE_BLOCK_BYTES;
            operation
                .read_range(&object, start..start + CACHE_BLOCK_BYTES)
                .await
                .expect("populate one complete aligned cache block");
        }
        operation
            .read_range(&object, 0..CACHE_BLOCK_BYTES)
            .await
            .expect("touch the first block so it is not least-recently used");
        operation
            .read_range(&object, 32 * CACHE_BLOCK_BYTES..33 * CACHE_BLOCK_BYTES)
            .await
            .expect("the thirty-third block evicts one older block");
        operation
            .read_range(&object, 0..CACHE_BLOCK_BYTES)
            .await
            .expect("the recently touched first block remains cached");
        operation
            .read_range(&object, CACHE_BLOCK_BYTES..2 * CACHE_BLOCK_BYTES)
            .await
            .expect("the least-recently used second block must be fetched again");

        let summary = operation.successful_summary();
        assert_eq!(summary.logical_requests, 36);
        assert_eq!(summary.http_attempts, 34);
        assert_eq!(summary.cache_hit_requests, 2);
        assert_eq!(summary.cache_miss_requests, 34);
        assert_eq!(summary.cache_insertions, 34);
        assert_eq!(summary.cache_evictions, 2);
        assert_eq!(summary.cache_bypasses, 0);
        assert_eq!(summary.wire_body_bytes, 34 * CACHE_BLOCK_BYTES);
        assert_eq!(summary.admitted_source_bytes, 36 * CACHE_BLOCK_BYTES);
        assert_eq!(service.requests().len(), 35, "one HEAD plus 34 GETs");
    }

    #[test]
    fn range_cache_enforces_process_and_revision_byte_and_entry_limits() {
        let key = |revision: usize, ordinal: usize| RangeCacheKey {
            namespace: CacheNamespace {
                connection_revision: ConnectionRevisionCacheKey {
                    connection_id: format!("connection-{revision}"),
                    connection_revision: format!("revision-{revision}"),
                },
                endpoint: Some("http://cache.example.test".to_owned()),
                region: "us-east-1".to_owned(),
                virtual_hosted_style: false,
                bucket: "warehouse".to_owned(),
            },
            path: ObjectPath::from(format!("object-{ordinal}")),
            revision: ObjectRevision::EtagConditioned {
                etag: format!("\"etag-{revision}-{ordinal}\""),
                size: 1,
                last_modified: chrono::DateTime::from_timestamp(1, 0)
                    .expect("fixed test timestamp"),
            },
            start: 0,
            end: 1,
        };
        let one_byte = || Bytes::from_static(b"x");

        let mut revision_bytes = RangeCache::new();
        let revision_oldest = key(0, 0);
        assert!(
            revision_bytes
                .insert(revision_oldest.clone(), one_byte())
                .inserted
        );
        let revision_usage = revision_bytes
            .revision_usage
            .get_mut(&revision_oldest.namespace.connection_revision)
            .expect("revision usage exists");
        revision_usage.bytes = REVISION_CACHE_BYTES;
        revision_usage.entries = 2;
        let admission = revision_bytes.insert(key(0, 1), one_byte());
        assert!(admission.inserted);
        assert_eq!(admission.evictions, 1);
        assert!(!admission.bypassed);
        assert!(!revision_bytes.entries.contains_key(&revision_oldest));
        assert_eq!(
            revision_bytes
                .revision_usage
                .get(&ConnectionRevisionCacheKey {
                    connection_id: "connection-0".to_owned(),
                    connection_revision: "revision-0".to_owned(),
                })
                .expect("replacement retains revision usage")
                .bytes,
            REVISION_CACHE_BYTES
        );

        let mut process_bytes = RangeCache::new();
        let process_oldest = key(0, 0);
        assert!(
            process_bytes
                .insert(process_oldest.clone(), one_byte())
                .inserted
        );
        process_bytes.bytes = PROCESS_CACHE_BYTES;
        let admission = process_bytes.insert(key(1, 1), one_byte());
        assert!(admission.inserted);
        assert_eq!(admission.evictions, 1);
        assert!(!admission.bypassed);
        assert!(!process_bytes.entries.contains_key(&process_oldest));
        assert_eq!(process_bytes.bytes, PROCESS_CACHE_BYTES);

        let mut revision_entries = RangeCache::new();
        let revision_entry_oldest = key(0, 0);
        for ordinal in 0..REVISION_CACHE_ENTRIES {
            assert!(
                revision_entries
                    .insert(key(0, ordinal), one_byte())
                    .inserted
            );
        }
        let admission = revision_entries.insert(key(0, REVISION_CACHE_ENTRIES), one_byte());
        assert!(admission.inserted);
        assert_eq!(admission.evictions, 1);
        assert!(!admission.bypassed);
        assert_eq!(revision_entries.entries.len(), REVISION_CACHE_ENTRIES);
        assert!(
            !revision_entries
                .entries
                .contains_key(&revision_entry_oldest)
        );

        let mut process_entries = RangeCache::new();
        for ordinal in 0..PROCESS_CACHE_ENTRIES {
            let revision = ordinal / REVISION_CACHE_ENTRIES;
            assert!(
                process_entries
                    .insert(key(revision, ordinal), one_byte())
                    .inserted
            );
        }
        let process_entry_oldest = key(0, 0);
        let admission = process_entries.insert(key(4, PROCESS_CACHE_ENTRIES), one_byte());
        assert!(admission.inserted);
        assert_eq!(admission.evictions, 1);
        assert!(!admission.bypassed);
        assert_eq!(process_entries.entries.len(), PROCESS_CACHE_ENTRIES);
        assert!(!process_entries.entries.contains_key(&process_entry_oldest));

        let exact = key(0, 0);
        let mut other_connection_revision = exact.clone();
        other_connection_revision
            .namespace
            .connection_revision
            .connection_revision = "revision-other".to_owned();
        let mut other_object_revision = exact.clone();
        other_object_revision.revision = ObjectRevision::EtagConditioned {
            etag: "\"etag-other\"".to_owned(),
            size: 1,
            last_modified: chrono::DateTime::from_timestamp(1, 0).expect("fixed test timestamp"),
        };
        let mut identity_cache = RangeCache::new();
        assert!(identity_cache.insert(exact.clone(), one_byte()).inserted);
        assert!(identity_cache.entries.contains_key(&exact));
        assert!(
            !identity_cache
                .entries
                .contains_key(&other_connection_revision)
        );
        assert!(!identity_cache.entries.contains_key(&other_object_revision));
    }

    #[tokio::test]
    async fn stable_connection_rejects_work_beyond_eight_active_and_sixteen_pending() {
        let service = BlockingHttpService::new();
        let (_directory, lease) = test_access_lease_for_connection(
            ConnectionEndpoint::Custom {
                base_url: "http://admission.example.test".to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            Addressing::PathStyle,
            TransportSecurity::HttpCleartext,
            RegionBinding::ConnectionDefault,
        )
        .await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct admission-test client");
        let barrier = Arc::new(tokio::sync::Barrier::new(26));
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..25 {
            let client = client.clone();
            let barrier = Arc::clone(&barrier);
            tasks.spawn(async move {
                barrier.wait().await;
                let operation = client
                    .mounted_scope()
                    .begin_read(RemoteReadPurpose::ParquetOpen);
                let outcome = operation
                    .observe(&format!("pending-{index}.parquet"))
                    .await
                    .map(|_| ())
                    .map_err(|error| error.code());
                let summary = if outcome.is_ok() {
                    operation.successful_summary()
                } else {
                    operation.failed_summary()
                };
                (outcome, summary)
            });
        }
        barrier.wait().await;

        timeout(Duration::from_secs(2), async {
            while service.calls.load(Ordering::Acquire) != CLIENT_ACTIVE_ATTEMPTS {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("exactly eight requests occupy the active Connection slots");
        let (outcome, summary) = timeout(Duration::from_secs(2), tasks.join_next())
            .await
            .expect("the over-capacity item fails without waiting for a response")
            .expect("one admission task completes")
            .expect("one admission task remains joinable");
        assert_eq!(outcome, Err(RemoteAccessErrorCode::ConcurrencyLimit));
        assert_eq!(
            summary.limiting_axis,
            Some(RemoteReadLimitingAxis::Concurrency)
        );
        assert!(!summary.byte_limited);

        service.release();
        let mut successes = 0_usize;
        while let Some(result) = tasks.join_next().await {
            let (outcome, _) = result.expect("admitted task remains joinable");
            outcome.expect("the 24 admitted items finish after release");
            successes += 1;
        }
        assert_eq!(successes, 24);
        assert_eq!(service.calls.load(Ordering::Acquire), 24);
        assert!(service.max_active.load(Ordering::Acquire) <= CLIENT_ACTIVE_ATTEMPTS);
    }

    #[tokio::test]
    async fn data_plane_and_discovery_share_stable_connection_admission() {
        let (_directory, mut authority, connection_id, connection_revision) =
            test_authority("http://127.0.0.1:9").await;
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Shared admission root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one Mount for the shared Connection");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount mutation returns identity")
        };
        let access_lease = authority
            .acquire(AccessIntent {
                connection_id: connection_id.clone(),
                connection_revision: connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire one data-plane lease");
        let discovery_lease = authority
            .acquire_bucket_discovery(&connection_id, &connection_revision)
            .await
            .expect("acquire one discovery lease");
        let data = S3ConnectionClient::from_lease(access_lease, RemoteReadBudgetPolicy::default())
            .expect("construct data-plane client");
        let discovery =
            S3BucketDiscoveryClient::from_lease(discovery_lease, RemoteReadBudgetPolicy::default())
                .expect("construct discovery client");

        assert!(Arc::ptr_eq(
            &data.inner.admission,
            &discovery.inner.admission
        ));
    }

    #[tokio::test]
    async fn open_range_buffers_participate_in_capture_high_water_and_rollback() {
        let service = CapturingHttpService::new();
        let (_directory, lease) =
            test_access_lease("http://capture-buffer.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            policy_for_control_attempt_timeout_test(Duration::from_millis(100)),
            runtime,
            Some(service.client()),
        )
        .expect("construct one-attempt Open accounting client");
        let scope = client.mounted_scope();
        let capture_limits = |accounted_high_water_bytes| prisena_capture::CaptureLimits {
            retained_bytes: accounted_high_water_bytes,
            accounted_high_water_bytes,
            metadata_source_read_bytes: 64,
            witnessed_subjects: 4,
            provider_paths: 4,
            opaque_handles: 4,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        };
        let capture = CaptureRuntime::new("capture-open-buffer", capture_limits(64))
            .expect("construct capture runtime");
        let operation = scope.begin_open_read(RemoteReadCancellation::default(), capture.clone());
        let object = operation
            .observe("buffer.parquet")
            .await
            .expect("observe the eleven-byte fixture object");
        assert_eq!(
            operation
                .read_range(&object, 0..4)
                .await
                .expect("the valid partial response is captured")
                .len(),
            4
        );
        let progress = capture.progress();
        assert_eq!(progress.accounted_high_water_bytes, 11);
        assert_eq!(progress.working_bytes, 0);
        assert_eq!(progress.outstanding_reservations, 0);
        assert_eq!(service.requests().len(), 2);

        let tight_capture = CaptureRuntime::new("capture-open-buffer-tight", capture_limits(10))
            .expect("construct tight capture runtime");
        let tight = scope.begin_open_read(RemoteReadCancellation::default(), tight_capture.clone());
        let tight_object = tight
            .observe("buffer-tight.parquet")
            .await
            .expect("observe a distinct eleven-byte fixture object");
        let requests_before_tight_range = service.requests().len();
        let error = tight
            .read_range(&tight_object, 0..4)
            .await
            .expect_err("an eleven-byte response reservation exceeds a ten-byte high-water");
        assert_eq!(error.code(), RemoteAccessErrorCode::SourceByteLimit);
        assert_eq!(
            service.requests().len(),
            requests_before_tight_range,
            "capture admission fails before the guarded GET is dispatched"
        );
        let progress = tight_capture.progress();
        assert_eq!(progress.accounted_high_water_bytes, 0);
        assert_eq!(progress.working_bytes, 0);
        assert_eq!(progress.outstanding_reservations, 0);
    }

    #[tokio::test]
    async fn an_expired_generation_is_rejected_before_remote_dispatch() {
        let fixture = RetryFixture::spawn([(200, "unused")]).await;
        let expiry = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let credential = NativeStaticCredential::new_with_expiry(
            "expiry-access".to_owned(),
            "expiry-secret".to_owned(),
            Some("expiry-token".to_owned()),
            Some(expiry),
        )
        .expect("construct one expiring native credential");
        let (_directory, mut authority, connection_id, connection_revision) =
            test_authority_with_credential(&fixture.endpoint, credential).await;
        let now = Arc::new(Mutex::new(expiry - Duration::from_secs(1)));
        let clock_now = Arc::clone(&now);
        authority.replace_credential_clock_for_test(move || {
            *clock_now.lock().expect("credential test clock lock")
        });
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Expiry root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one Mount");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount mutation returns identity")
        };
        let lease = authority
            .acquire(AccessIntent {
                connection_id,
                connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire one still-unexpired lease");
        let client = S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
            .expect("construct the client before expiry");

        *now.lock().expect("credential test clock lock") = expiry;
        let error = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::LiveRead)
            .observe("expired.parquet")
            .await
            .expect_err("expiry is checked before signing or dispatch");
        assert_eq!(error.code(), RemoteAccessErrorCode::CredentialExpired);
        assert!(fixture.requests().is_empty());
    }

    #[tokio::test]
    async fn canceling_the_cache_leader_detaches_only_that_waiter() {
        let fixture = PausedRangeFixture::spawn().await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let client = S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
            .expect("construct paused-range client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("shared-cancel.parquet")
            .await
            .expect("observe one exact Object Revision");

        let leader_cancellation = RemoteReadCancellation::default();
        let leader = object
            .begin_read_with_cancellation(RemoteReadPurpose::LiveRead, leader_cancellation.clone());
        let leader_object = object.clone();
        let leader_task =
            tokio::spawn(async move { leader.read_range(&leader_object, 1..5).await });
        fixture.wait_for_range().await;

        let joiner = object.begin_read(RemoteReadPurpose::LiveRead);
        let joiner_probe = joiner.clone();
        let joiner_object = object.clone();
        let joiner_task =
            tokio::spawn(async move { joiner.read_range(&joiner_object, 2..6).await });
        timeout(Duration::from_secs(1), async {
            loop {
                if joiner_probe.budget_snapshot().cache_joins == 1 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the second operation joins the exact cache flight");

        assert!(leader_cancellation.cancel());
        let leader_error = timeout(Duration::from_secs(1), leader_task)
            .await
            .expect("the canceled leader detaches promptly")
            .expect("the canceled leader task remains joinable")
            .expect_err("the canceled caller receives no shared result");
        assert_eq!(leader_error.code(), RemoteAccessErrorCode::Canceled);

        fixture.release_range();
        assert_eq!(
            joiner_task
                .await
                .expect("the remaining waiter task stays joinable")
                .expect("the remaining waiter receives the guarded bytes")
                .as_ref(),
            b"llo-"
        );
        assert_eq!(
            fixture.request_count(),
            2,
            "one HEAD and one shared guarded GET remain sufficient"
        );
    }

    #[tokio::test]
    async fn retryable_observation_uses_exactly_three_attempts_and_literal_full_jitter() {
        let fixture =
            RetryFixture::spawn([(503, "SlowDown"), (503, "SlowDown"), (200, "unused")]).await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([
            Duration::from_millis(37),
            Duration::from_millis(83),
        ]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic retry client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        let object = operation
            .observe("retry.parquet")
            .await
            .expect("third qualified observation succeeds");
        assert_eq!(object.len(), 11);
        assert_eq!(
            runtime.sleeps(),
            [Duration::from_millis(37), Duration::from_millis(83)]
        );
        let snapshot = operation.budget_snapshot();
        assert_eq!(snapshot.logical_requests, 1);
        assert_eq!(snapshot.attempts, 3);
        let summary = operation.successful_summary();
        assert_eq!(summary.http_attempts, 3);
        assert_eq!(summary.retries, 2);
        assert_eq!(summary.throttling_retries, 0);

        let requests = fixture.requests();
        assert_eq!(requests.len(), 3);
        assert!(
            requests
                .iter()
                .all(|(target, _)| target == requests[0].0.as_str())
        );
        assert!(requests.iter().all(|(_, headers)| {
            headers.get("authorization").is_some_and(|value| {
                value.starts_with("AWS4-HMAC-SHA256 Credential=retry-access-key/")
            }) && headers
                .get("x-amz-security-token")
                .is_some_and(|value| value == "retry-session-token")
        }));
    }

    #[tokio::test]
    async fn every_selected_retryable_status_uses_the_one_three_attempt_layer() {
        for (status, service_code) in [
            (408, "RequestTimeout"),
            (429, "Throttling"),
            (500, "InternalError"),
            (502, "InternalError"),
            (503, "SlowDown"),
            (504, "RequestTimeout"),
        ] {
            let fixture = RetryFixture::spawn([
                (status, service_code),
                (status, service_code),
                (200, "unused"),
            ])
            .await;
            let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
            let runtime = Arc::new(DeterministicRemoteRuntime::new([
                Duration::ZERO,
                Duration::ZERO,
            ]));
            let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
            let client = S3ConnectionClient::from_lease_with_runtime(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime_erased,
            )
            .expect("construct retry-class client");
            let operation = client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::ParquetOpen);

            operation
                .observe("retry-class.parquet")
                .await
                .unwrap_or_else(|error| {
                    panic!("{status}/{service_code} should succeed on attempt three: {error}")
                });
            assert_eq!(fixture.requests().len(), 3, "{status}/{service_code}");
            let summary = operation.successful_summary();
            assert_eq!(summary.http_attempts, 3, "{status}/{service_code}");
            assert_eq!(summary.retries, 2, "{status}/{service_code}");
            assert_eq!(runtime.sleeps().len(), 2, "{status}/{service_code}");
        }
    }

    #[tokio::test]
    async fn every_selected_retryable_service_code_uses_the_one_three_attempt_layer() {
        for service_code in ["SlowDown", "InternalError", "RequestTimeout"] {
            let fixture =
                RetryFixture::spawn([(400, service_code), (400, service_code), (200, "unused")])
                    .await;
            let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
            let runtime = Arc::new(DeterministicRemoteRuntime::new([
                Duration::ZERO,
                Duration::ZERO,
            ]));
            let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
            let client = S3BucketDiscoveryClient::from_lease_with_runtime(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime_erased,
            )
            .expect("construct retry-code discovery client");

            let result = client
                .discover_buckets(None, None, 10)
                .await
                .unwrap_or_else(|error| {
                    panic!("{service_code} should succeed on attempt three: {error}")
                });
            assert_eq!(result.page.buckets[0].name, "retry-bucket");
            assert_eq!(fixture.requests().len(), 3, "{service_code}");
            assert_eq!(
                result.remote_read_summary.http_attempts, 3,
                "{service_code}"
            );
            assert_eq!(result.remote_read_summary.retries, 2, "{service_code}");
            assert_eq!(runtime.sleeps().len(), 2, "{service_code}");
        }
    }

    #[tokio::test]
    async fn non_retryable_permission_failure_dispatches_once_without_waiting() {
        let fixture = RetryFixture::spawn([(403, "AccessDenied")]).await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic permission client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        let error = operation
            .observe("denied.parquet")
            .await
            .expect_err("permission failure is terminal");
        assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
        assert!(runtime.sleeps().is_empty());
        assert_eq!(fixture.requests().len(), 1);
        let summary = operation.failed_summary();
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(summary.retries, 0);
        assert_eq!(
            operation.last_error_code(),
            Some(RemoteAccessErrorCode::PermissionDenied)
        );
        assert_eq!(summary.limiting_axis, None);
    }

    #[tokio::test]
    async fn transient_server_failure_uses_the_short_full_jitter_schedule() {
        let fixture = RetryFixture::spawn([
            (500, "InternalError"),
            (500, "InternalError"),
            (200, "unused"),
        ])
        .await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([
            Duration::from_millis(17),
            Duration::from_millis(83),
        ]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic transient client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        operation
            .observe("transient.parquet")
            .await
            .expect("third transient observation succeeds");
        assert_eq!(
            runtime.sleeps(),
            [Duration::from_millis(17), Duration::from_millis(83)]
        );
        assert_eq!(fixture.requests().len(), 3);
        assert_eq!(operation.successful_summary().retries, 2);
    }

    #[tokio::test]
    async fn throttled_observation_uses_the_long_full_jitter_schedule() {
        let fixture =
            RetryFixture::spawn([(429, "Throttling"), (429, "Throttling"), (200, "unused")]).await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([
            Duration::from_millis(900),
            Duration::from_millis(1_900),
        ]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic throttling client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen);

        operation
            .observe("throttled.parquet")
            .await
            .expect("third throttled observation succeeds");
        assert_eq!(
            runtime.sleeps(),
            [Duration::from_millis(900), Duration::from_millis(1_900)]
        );
        assert_eq!(fixture.requests().len(), 3);
        assert_eq!(operation.successful_summary().retries, 2);
    }

    #[tokio::test]
    async fn definitive_http_statuses_never_retry_or_wait() {
        for (status, service_code, expected) in [
            (
                400,
                "InvalidRequest",
                RemoteAccessErrorCode::ProtocolViolation,
            ),
            (
                401,
                "InvalidToken",
                RemoteAccessErrorCode::AuthenticationFailed,
            ),
            (403, "AccessDenied", RemoteAccessErrorCode::PermissionDenied),
            (404, "NoSuchKey", RemoteAccessErrorCode::ObjectNotFound),
            (
                409,
                "OperationAborted",
                RemoteAccessErrorCode::ProtocolViolation,
            ),
            (
                412,
                "PreconditionFailed",
                RemoteAccessErrorCode::ObjectChanged,
            ),
            (416, "InvalidRange", RemoteAccessErrorCode::ObjectChanged),
            (
                501,
                "NotImplemented",
                RemoteAccessErrorCode::ProtocolViolation,
            ),
        ] {
            let fixture = RetryFixture::spawn([(status, service_code)]).await;
            let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
            let runtime = Arc::new(DeterministicRemoteRuntime::new([]));
            let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
            let client = S3ConnectionClient::from_lease_with_runtime(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime_erased,
            )
            .expect("construct deterministic terminal-status client");
            let operation = client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::ParquetOpen);

            let error = operation
                .observe("terminal.parquet")
                .await
                .expect_err("definitive status is terminal");
            assert_eq!(error.code(), expected, "HTTP status {status}");
            assert!(runtime.sleeps().is_empty(), "HTTP status {status}");
            assert_eq!(fixture.requests().len(), 1, "HTTP status {status}");
            assert_eq!(
                operation.failed_summary().retries,
                0,
                "HTTP status {status}"
            );
        }
    }

    #[tokio::test]
    async fn failed_summary_marks_a_byte_limited_live_read() {
        let fixture = RetryFixture::spawn([(200, "unused")]).await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
        )
        .expect("construct byte-limit client");
        let operation = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::LiveRead);
        let object = operation
            .observe("bounded.parquet")
            .await
            .expect("observe bounded object");

        let error = operation
            .read_range(&object, 0..MAX_RANGE_BYTES + 1)
            .await
            .expect_err("oversized range is terminal");
        assert_eq!(error.code(), RemoteAccessErrorCode::RangeTooLarge);
        let summary = operation.failed_summary();
        assert!(summary.byte_limited);
        assert_eq!(
            summary.limiting_axis,
            Some(RemoteReadLimitingAxis::RangeBytes)
        );
    }

    #[tokio::test]
    async fn discovery_honors_bounded_delta_and_http_date_retry_after_without_real_sleep() {
        for (retry_after, expected_delay) in [
            ("4", Duration::from_secs(4)),
            ("9", Duration::from_secs(5)),
            ("Tue, 14 Nov 2023 22:13:23 GMT", Duration::from_secs(3)),
            ("not-a-delay", Duration::from_millis(900)),
        ] {
            let fixture = DiscoveryRetryFixture::spawn(retry_after).await;
            let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
            let runtime = Arc::new(DeterministicRemoteRuntime::new([Duration::from_millis(
                900,
            )]));
            let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
            let client = S3BucketDiscoveryClient::from_lease_with_runtime(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime_erased,
            )
            .expect("construct deterministic discovery retry client");

            let result = client
                .discover_buckets(None, None, 10)
                .await
                .expect("discovery retry succeeds");
            assert_eq!(result.page.buckets.len(), 1, "Retry-After {retry_after}");
            assert_eq!(
                result.remote_read_summary.operation,
                RemoteReadSummaryOperation::BucketDiscovery
            );
            assert_eq!(result.remote_read_summary.logical_requests, 1);
            assert_eq!(result.remote_read_summary.http_attempts, 2);
            assert_eq!(result.remote_read_summary.retries, 1);
            assert_eq!(result.remote_read_summary.throttling_retries, 1);
            assert!(result.remote_read_summary.admitted_source_bytes > 0);
            assert!(
                result.remote_read_summary.wire_body_bytes
                    >= result.remote_read_summary.admitted_source_bytes
            );
            assert_eq!(
                runtime.sleeps(),
                [expected_delay],
                "Retry-After {retry_after}"
            );
            assert_eq!(fixture.request_count(), 2, "Retry-After {retry_after}");
        }
    }

    #[tokio::test]
    async fn each_bucket_discovery_page_receives_a_fresh_operation_deadline() {
        let fixture = DiscoveryPageFixture::spawn([
            "<ListAllMyBucketsResult><Buckets><Bucket><Name>first</Name></Bucket></Buckets><ContinuationToken>next-page</ContinuationToken></ListAllMyBucketsResult>".to_owned(),
            "<ListAllMyBucketsResult><Buckets><Bucket><Name>second</Name></Bucket></Buckets></ListAllMyBucketsResult>".to_owned(),
        ])
        .await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic paged discovery client");

        let first = client
            .discover_buckets(None, None, 10)
            .await
            .expect("first discovery page succeeds");
        assert_eq!(first.page.buckets[0].name, "first");
        let continuation = first
            .continuation
            .expect("first service page has a continuation");
        runtime.advance(Duration::from_secs(61));

        let second = continuation
            .next_page()
            .await
            .expect("the next UI page owns a fresh sixty-second deadline");
        assert_eq!(second.page.buckets[0].name, "second");
        assert!(second.continuation.is_none());
        assert_eq!(fixture.request_count(), 2);
    }

    #[tokio::test]
    async fn bucket_discovery_wire_body_budget_is_independent_for_each_ui_page() {
        let padding = "x".repeat(4_200_000);
        let fixture = DiscoveryPageFixture::spawn([
            format!(
                "<ListAllMyBucketsResult><Buckets><Bucket><Name>first-large</Name></Bucket></Buckets><ContinuationToken>next-large-page</ContinuationToken><!--{padding}--></ListAllMyBucketsResult>"
            ),
            format!(
                "<ListAllMyBucketsResult><Buckets><Bucket><Name>second-large</Name></Bucket></Buckets><!--{padding}--></ListAllMyBucketsResult>"
            ),
        ])
        .await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
        )
        .expect("construct deterministic large-page discovery client");

        let first = client
            .discover_buckets(None, None, 10)
            .await
            .expect("first bounded service page succeeds");
        let second = first
            .continuation
            .expect("first page continues")
            .next_page()
            .await
            .expect("the second UI page owns an independent wire-body budget");

        assert_eq!(second.page.buckets[0].name, "second-large");
        assert_eq!(fixture.request_count(), 2);
    }

    #[tokio::test]
    async fn chunked_bucket_discovery_body_cannot_hide_bytes_after_the_exact_ceiling() {
        let endpoint = "http://oversized-discovery.example.test:9443";
        let (_directory, lease) = test_discovery_lease(endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(HttpClient::new(OversizedSuccessBodyHttpService {
                xml: OversizedSuccessXml::BucketDiscovery,
            })),
        )
        .expect("construct bounded discovery client");

        let error = client
            .discover_buckets(None, None, 10)
            .await
            .expect_err("a byte after the exact 8 MiB ceiling must fail, never truncate");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::ResponseTooLarge);
        let summary = error
            .remote_read_summary()
            .expect("oversized success body retains one bounded terminal summary");
        assert_eq!(
            summary.wire_body_bytes,
            MAX_BUCKET_DISCOVERY_BODY_BYTES as u64 + 1
        );
        assert_eq!(
            summary.limiting_axis,
            Some(RemoteReadLimitingAxis::WireBodyBytes)
        );
        assert!(summary.byte_limited);
    }

    #[tokio::test]
    async fn bucket_discovery_limits_live_snapshots_per_connection_revision() {
        let legacy_response = "<ListAllMyBucketsResult><Buckets><Bucket><Name>alpha</Name></Bucket><Bucket><Name>beta</Name></Bucket></Buckets></ListAllMyBucketsResult>".to_owned();
        let fixture = DiscoveryPageFixture::spawn([
            legacy_response.clone(),
            legacy_response.clone(),
            legacy_response.clone(),
            legacy_response,
        ])
        .await;
        let (_directory, mut authority, connection_id, connection_revision) =
            test_authority(&fixture.endpoint).await;
        let mut clients = Vec::new();
        for _ in 0..3 {
            let lease = authority
                .acquire_bucket_discovery(&connection_id, &connection_revision)
                .await
                .expect("acquire one discovery lease for the same Revision");
            clients.push(
                S3BucketDiscoveryClient::from_lease(lease, RemoteReadBudgetPolicy::default())
                    .expect("construct one discovery client"),
            );
        }

        let first = clients[0]
            .discover_buckets(None, None, 1)
            .await
            .expect("the first legacy snapshot is admitted");
        let second = clients[1]
            .discover_buckets(None, None, 1)
            .await
            .expect("the second legacy snapshot is admitted");
        assert!(first.continuation.is_some());
        assert!(second.continuation.is_some());

        let error = clients[2]
            .discover_buckets(None, None, 1)
            .await
            .expect_err("a third live snapshot for the same Revision is rejected");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::CursorLimit);
        drop(first);
        let replacement = clients[2]
            .discover_buckets(None, None, 1)
            .await
            .expect("dropping a snapshot immediately returns its admission");
        assert!(replacement.continuation.is_some());
        assert_eq!(fixture.request_count(), 4);
    }

    #[test]
    fn legacy_snapshot_pool_enforces_process_count_and_byte_limits() {
        let pool = Arc::new(LegacySnapshotPool::default());
        let revision = |suffix: usize| ConnectionRevisionKey {
            connection_id: format!("connection-{suffix}"),
            connection_revision: format!("revision-{suffix}"),
        };
        let mut admissions = Vec::new();
        for suffix in 0..MAX_PROCESS_LEGACY_SNAPSHOTS {
            admissions.push(
                pool.admit(revision(suffix), 1)
                    .expect("each process snapshot slot is admitted once"),
            );
        }
        let count_error = match pool.admit(revision(MAX_PROCESS_LEGACY_SNAPSHOTS), 1) {
            Ok(_) => panic!("the ninth process snapshot must be rejected"),
            Err(error) => error,
        };
        assert_eq!(count_error.code(), BucketDiscoveryErrorCode::CursorLimit);
        drop(admissions);

        let mut byte_admissions = Vec::new();
        for suffix in 0..4 {
            byte_admissions.push(
                pool.admit(revision(suffix), MAX_LEGACY_SNAPSHOT_BYTES)
                    .expect("four eight-MiB snapshots fit the process byte pool"),
            );
        }
        let byte_error = match pool.admit(revision(4), 1) {
            Ok(_) => panic!("a snapshot beyond the process byte pool must be rejected"),
            Err(error) => error,
        };
        assert_eq!(byte_error.code(), BucketDiscoveryErrorCode::CursorLimit);
        drop(byte_admissions);

        let oversized = match pool.admit(revision(0), MAX_LEGACY_SNAPSHOT_BYTES + 1) {
            Ok(_) => panic!("one snapshot may never retain more than eight MiB"),
            Err(error) => error,
        };
        assert_eq!(oversized.code(), BucketDiscoveryErrorCode::ResponseTooLarge);
        let usage = pool
            .usage
            .lock()
            .expect("legacy snapshot pool lock remains available");
        assert_eq!(usage.process_snapshots, 0);
        assert_eq!(usage.process_bytes, 0);
        assert!(usage.by_revision.is_empty());
    }

    #[tokio::test]
    async fn chunked_object_listing_cannot_hide_bytes_after_the_exact_ceiling() {
        let endpoint = "http://oversized-listing.example.test:9443";
        let (_directory, lease) = test_access_lease(endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(HttpClient::new(OversizedSuccessBodyHttpService {
                xml: OversizedSuccessXml::ObjectListing,
            })),
        )
        .expect("construct bounded listing client");

        let error = client
            .mounted_scope()
            .list_directory("", 10)
            .await
            .expect_err("a byte after the exact 8 MiB ceiling must fail, never truncate");
        assert_eq!(error.code(), RemoteAccessErrorCode::WireByteLimit);
    }

    #[tokio::test]
    async fn bucket_discovery_rejects_a_completion_after_thirty_seconds() {
        let fixture = PausedDiscoveryFixture::spawn().await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([]));
        let runtime_erased: Arc<dyn RemoteExecutionRuntime> = runtime.clone();
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime_erased,
        )
        .expect("construct deterministic deadline client");
        let request = tokio::spawn(async move { client.discover_buckets(None, None, 10).await });
        fixture.wait_for_request().await;
        runtime.advance(Duration::from_secs(31));
        fixture.release_response();

        let error = request
            .await
            .expect("discovery task remains joinable")
            .expect_err("a late successful response is not admitted");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::OperationExpired);
    }

    #[tokio::test]
    async fn discovery_stops_at_the_sanitized_error_body_ceiling() {
        let fixture =
            UnterminatedDiscoveryErrorFixture::spawn(MAX_SANITIZED_ERROR_BODY_BYTES).await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
        )
        .expect("construct bounded-error discovery client");

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            client.discover_buckets(None, None, 10),
        )
        .await
        .expect("bounded error parsing does not wait for peer EOF");
        let error = result.expect_err("permission error remains terminal");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::PermissionDenied);
        assert_eq!(fixture.request_count(), 1);
    }

    #[tokio::test]
    async fn directory_listing_stops_at_the_sanitized_error_body_ceiling() {
        let fixture =
            UnterminatedDiscoveryErrorFixture::spawn(MAX_SANITIZED_ERROR_BODY_BYTES).await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
        )
        .expect("construct bounded-error directory client");

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            client.mounted_scope().list_directory("", 10),
        )
        .await
        .expect("bounded error parsing does not wait for peer EOF");
        let error = result.expect_err("permission error remains terminal");
        assert_eq!(error.code(), RemoteAccessErrorCode::PermissionDenied);
        assert_eq!(fixture.request_count(), 1);
    }

    #[tokio::test]
    async fn directory_listing_buffer_wait_obeys_the_control_attempt_timeout() {
        let fixture = DiscoveryPageFixture::spawn([
            "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>tables/bounded.parquet</Key></Contents></ListBucketResult>".to_owned(),
        ])
        .await;
        let (_directory, lease) = test_access_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime(
            lease,
            policy_for_control_attempt_timeout_test(Duration::from_millis(50)),
            runtime,
        )
        .expect("construct short-timeout directory client");
        let held_buffers = Arc::clone(&client.inner.admission.buffer_bytes)
            .acquire_many_owned(
                u32::try_from(CLIENT_BUFFER_BYTES).expect("client buffer capacity fits permits"),
            )
            .await
            .expect("reserve the isolated client's response buffers");

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            client.mounted_scope().list_directory("", 10),
        )
        .await
        .expect("the operation deadline bounds directory response-buffer admission");
        let error = result.expect_err("buffer admission cannot outlive its control attempt");
        assert_eq!(error.code(), RemoteAccessErrorCode::OperationExpired);
        assert_eq!(fixture.request_count(), 1);
        drop(held_buffers);
    }

    #[tokio::test]
    async fn control_attempt_timeout_includes_an_incomplete_response_body() {
        let fixture =
            UnterminatedDiscoveryErrorFixture::spawn(MAX_SANITIZED_ERROR_BODY_BYTES - 1).await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            policy_for_control_attempt_timeout_test(Duration::from_millis(50)),
            runtime,
        )
        .expect("construct short-timeout discovery client");

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            client.discover_buckets(None, None, 10),
        )
        .await
        .expect("the control attempt owns body-read time");
        let error = result.expect_err("incomplete response body times out");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::Timeout);
        assert_eq!(fixture.request_count(), 1);
    }

    #[tokio::test]
    async fn range_attempt_timeout_includes_an_incomplete_response_body_and_rolls_back() {
        let service = PendingRangeBodyHttpService::new();
        let (_directory, lease) = test_access_lease("http://pending-range.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            policy_for_range_attempt_timeout_test(Duration::from_millis(50)),
            runtime,
            Some(service.client()),
        )
        .expect("construct short-timeout range client");
        let object = client
            .mounted_scope()
            .begin_read(RemoteReadPurpose::ParquetOpen)
            .observe("pending-range.parquet")
            .await
            .expect("bind the exact object Revision");
        let operation = object.begin_read(RemoteReadPurpose::LiveRead);

        let result =
            tokio::time::timeout(Duration::from_secs(1), operation.read_range(&object, 0..1))
                .await
                .expect("the range attempt owns body-read time");
        let error = result.expect_err("the incomplete range body times out");

        assert_eq!(error.code(), RemoteAccessErrorCode::EndpointUnavailable);
        assert_eq!(service.get_attempts.load(Ordering::Acquire), 1);
        assert_eq!(
            client.inner.admission.buffer_bytes.available_permits(),
            CLIENT_BUFFER_BYTES
        );
        let summary = operation.failed_summary();
        assert_eq!(summary.http_attempts, 1);
        assert_eq!(summary.retries, 0);
        assert_eq!(summary.wire_body_bytes, 5);
        assert_eq!(summary.admitted_source_bytes, 0);
        assert_eq!(summary.cache_insertions, 0);
    }

    #[tokio::test]
    async fn bucket_discovery_buffer_wait_obeys_the_control_attempt_timeout() {
        let fixture = DiscoveryPageFixture::spawn([
            "<ListAllMyBucketsResult><Buckets><Bucket><Name>bounded</Name></Bucket></Buckets></ListAllMyBucketsResult>".to_owned(),
        ])
        .await;
        let (_directory, lease) = test_discovery_lease(&fixture.endpoint).await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3BucketDiscoveryClient::from_lease_with_runtime(
            lease,
            policy_for_control_attempt_timeout_test(Duration::from_millis(50)),
            runtime,
        )
        .expect("construct short-timeout discovery client");
        let held_buffers = Arc::clone(&client.inner.admission.buffer_bytes)
            .acquire_many_owned(
                u32::try_from(CLIENT_BUFFER_BYTES).expect("client buffer capacity fits permits"),
            )
            .await
            .expect("reserve the isolated client's response buffers");

        let result = tokio::time::timeout(
            Duration::from_secs(1),
            client.discover_buckets(None, None, 10),
        )
        .await
        .expect("the operation deadline bounds response-buffer admission");
        let error = result.expect_err("buffer admission cannot outlive its control attempt");
        assert_eq!(error.code(), BucketDiscoveryErrorCode::Timeout);
        assert_eq!(fixture.request_count(), 1);
        drop(held_buffers);
    }

    #[derive(Clone)]
    struct FairnessHttpService {
        requests: Arc<Mutex<Vec<(Method, String)>>>,
        releases: Arc<Semaphore>,
    }

    impl fmt::Debug for FairnessHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("FairnessHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for FairnessHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            self.requests
                .lock()
                .expect("fairness request lock")
                .push((request.method().clone(), request.uri().to_string()));
            self.releases
                .acquire()
                .await
                .expect("fairness release semaphore stays open")
                .forget();
            if request.method() == Method::GET
                && request
                    .uri()
                    .query()
                    .is_some_and(|query| query.contains("max-buckets="))
            {
                let body = "<ListAllMyBucketsResult><Buckets><Bucket><Name>warehouse</Name></Bucket></Buckets></ListAllMyBucketsResult>";
                Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_TYPE, "application/xml")
                    .header(http::header::CONTENT_LENGTH, body.len().to_string())
                    .body(body.to_owned().into())
                    .expect("construct fairness discovery response"))
            } else {
                assert_eq!(request.method(), Method::HEAD);
                Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"fairness-etag\"")
                    .header("x-amz-version-id", "fairness-version")
                    .body(Bytes::new().into())
                    .expect("construct fairness observation response"))
            }
        }
    }

    impl FairnessHttpService {
        fn new() -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                releases: Arc::new(Semaphore::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn requests(&self) -> Vec<(Method, String)> {
            self.requests.lock().expect("fairness request lock").clone()
        }

        fn release(&self, count: usize) {
            self.releases.add_permits(count);
        }
    }

    #[derive(Clone)]
    struct DiagnosticHttpService {
        diagnostic: &'static str,
        calls: Arc<AtomicUsize>,
    }

    impl fmt::Debug for DiagnosticHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("DiagnosticHttpService([REDACTED])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for DiagnosticHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if request.method() == Method::HEAD {
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "11")
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, "\"diagnostic-etag\"")
                    .header("x-amz-version-id", "diagnostic-version")
                    .body(Bytes::new().into())
                    .expect("construct diagnostic observation response"));
            }
            assert_eq!(request.method(), Method::GET);
            Err(object_store::client::HttpError::new(
                HttpErrorKind::Request,
                std::io::Error::other(self.diagnostic),
            ))
        }
    }

    impl DiagnosticHttpService {
        fn new(diagnostic: &'static str) -> Self {
            Self {
                diagnostic,
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::Acquire)
        }
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    #[repr(u8)]
    enum QueryHttpMode {
        Normal = 0,
        EndpointUnavailable = 1,
        Pending = 2,
    }

    #[derive(Clone)]
    struct QueryHttpService {
        object: Arc<Bytes>,
        mode: Arc<AtomicU8>,
        calls: Arc<AtomicUsize>,
        active: Arc<AtomicUsize>,
        requests: Arc<Mutex<Vec<(Method, String)>>>,
    }

    impl fmt::Debug for QueryHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("QueryHttpService([REDACTED])")
        }
    }

    struct QueryHttpCallGuard(Arc<AtomicUsize>);

    impl Drop for QueryHttpCallGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for QueryHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.active.fetch_add(1, Ordering::AcqRel);
            let _active = QueryHttpCallGuard(Arc::clone(&self.active));
            self.requests
                .lock()
                .expect("Query request lock")
                .push((request.method().clone(), request.uri().to_string()));
            match self.mode() {
                QueryHttpMode::Pending => std::future::pending().await,
                QueryHttpMode::EndpointUnavailable => {
                    let body = "<Error><Code>SlowDown</Code></Error>";
                    Ok(http::Response::builder()
                        .status(StatusCode::SERVICE_UNAVAILABLE)
                        .header(http::header::CONTENT_TYPE, "application/xml")
                        .header(http::header::CONTENT_LENGTH, body.len().to_string())
                        .body(body.to_owned().into())
                        .expect("construct Query endpoint failure"))
                }
                QueryHttpMode::Normal if request.method() == Method::HEAD => {
                    Ok(http::Response::builder()
                        .status(StatusCode::OK)
                        .header(http::header::CONTENT_LENGTH, self.object.len().to_string())
                        .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                        .header(http::header::ETAG, "\"query-etag\"")
                        .header("x-amz-version-id", "query-version")
                        .body(Bytes::new().into())
                        .expect("construct Query HEAD response"))
                }
                QueryHttpMode::Normal if request.method() == Method::GET => {
                    let (start, inclusive_end) = request
                        .headers()
                        .get(http::header::RANGE)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.strip_prefix("bytes="))
                        .and_then(|value| value.split_once('-'))
                        .and_then(|(start, end)| {
                            Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()?))
                        })
                        .expect("Query object GET is one bounded range");
                    let body = self
                        .object
                        .get(start..=inclusive_end)
                        .expect("Query range remains inside the object")
                        .to_vec();
                    Ok(http::Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(http::header::CONTENT_LENGTH, body.len().to_string())
                        .header(
                            http::header::CONTENT_RANGE,
                            format!("bytes {start}-{inclusive_end}/{}", self.object.len()),
                        )
                        .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                        .header(http::header::ETAG, "\"query-etag\"")
                        .header("x-amz-version-id", "query-version")
                        .body(body.into())
                        .expect("construct Query range response"))
                }
                QueryHttpMode::Normal => panic!("unexpected Query method {}", request.method()),
            }
        }
    }

    impl QueryHttpService {
        fn new() -> Self {
            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-data/prisena-demo.parquet");
            Self::with_object(std::fs::read(path).expect("read checked-in Query fixture"))
        }

        fn with_object(object: Vec<u8>) -> Self {
            Self {
                object: Arc::new(object.into()),
                mode: Arc::new(AtomicU8::new(QueryHttpMode::Normal as u8)),
                calls: Arc::new(AtomicUsize::new(0)),
                active: Arc::new(AtomicUsize::new(0)),
                requests: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn set_mode(&self, mode: QueryHttpMode) {
            self.mode.store(mode as u8, Ordering::Release);
        }

        fn mode(&self) -> QueryHttpMode {
            match self.mode.load(Ordering::Acquire) {
                0 => QueryHttpMode::Normal,
                1 => QueryHttpMode::EndpointUnavailable,
                2 => QueryHttpMode::Pending,
                mode => panic!("unexpected Query HTTP mode {mode}"),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::Acquire)
        }

        fn active(&self) -> usize {
            self.active.load(Ordering::Acquire)
        }

        fn requests(&self) -> Vec<(Method, String)> {
            self.requests.lock().expect("Query request lock").clone()
        }
    }

    fn query_limits(
        duration: Duration,
        logical_requests: u64,
        source_bytes: u64,
        wire_bytes: u64,
    ) -> OperationLimits {
        OperationLimits {
            duration,
            logical_requests,
            source_bytes,
            wire_bytes,
            ..OperationLimits::for_purpose(RemoteReadPurpose::Query)
        }
    }

    #[tokio::test]
    async fn full_process_rejects_remote_parquet_open_before_any_http_request() {
        let process = crate::ProcessWorkbenchRuntime::default();
        let mut policy = prisena_model::OpenBudgetPolicy::default();
        policy.process.sessions = 1;
        let local_window = process
            .new_window_workbench_with_policy(policy.clone())
            .expect("local Window process policy");
        let remote_window = process
            .new_window_workbench_with_policy(policy)
            .expect("remote Window shares the process allowance");
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet");
        let local = crate::open_parquet_file(&local_window, path)
            .await
            .expect("local Session fills the process allowance");

        let service = QueryHttpService::new();
        let (_directory, lease) = test_access_lease("http://query-storage.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            system_remote_runtime(),
            Some(service.client()),
        )
        .expect("prepare the existing injected remote Parquet fixture");
        let error = crate::open_remote_parquet_file_with_scope(
            &remote_window,
            client.mounted_scope(),
            "prisena-demo.parquet".to_owned(),
        )
        .await
        .err()
        .expect("full process capacity refuses remote Open before capture");
        assert!(error.contains("Session count"), "{error}");
        assert!(
            service.requests().is_empty(),
            "an already-full process must issue neither HEAD nor GET"
        );

        assert!(crate::close_inspection_session(&local_window, local.session_id()).await);
        let remote = crate::open_remote_parquet_file_with_scope(
            &remote_window,
            client.mounted_scope(),
            "prisena-demo.parquet".to_owned(),
        )
        .await
        .expect("a fresh remote Open uses the slot released by the other Window");
        assert!(
            !service.requests().is_empty(),
            "the same prepared fixture serves actual capture after admission"
        );
        assert!(crate::close_inspection_session(&remote_window, remote.session_id()).await);
    }

    async fn open_query_test_session(
        policy: RemoteReadBudgetPolicy,
        runtime: Arc<dyn RemoteExecutionRuntime>,
        service: &QueryHttpService,
    ) -> (
        tempfile::TempDir,
        crate::Workbench,
        S3ConnectionClient,
        String,
    ) {
        let (directory, lease) = test_access_lease("http://query-storage.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            policy,
            runtime,
            Some(service.client()),
        )
        .expect("construct purpose-budgeted Query client");
        let workbench = crate::Workbench::default();
        let overview = crate::open_remote_parquet_file_with_scope(
            &workbench,
            client.mounted_scope(),
            "prisena-demo.parquet".to_owned(),
        )
        .await
        .unwrap_or_else(|error| {
            panic!(
                "publish one normal remote Parquet Session: {error}; requests={:?}",
                service.requests()
            )
        });
        let session_id = overview.session_id().to_owned();
        (directory, workbench, client, session_id)
    }

    async fn open_remote_format_test_session(
        object: Vec<u8>,
        relative_key: &str,
        format: crate::RemoteStandaloneFormat,
    ) -> (
        tempfile::TempDir,
        QueryHttpService,
        crate::Workbench,
        String,
    ) {
        let service = QueryHttpService::with_object(object);
        let (directory, lease) = test_access_lease("http://query-storage.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            system_remote_runtime(),
            Some(service.client()),
        )
        .expect("construct remote format client");
        let workbench = crate::Workbench::default();
        let overview = crate::open_remote_format_file_with_scope(
            &workbench,
            client.mounted_scope(),
            relative_key.to_owned(),
            format,
        )
        .await
        .unwrap_or_else(|error| panic!("publish remote format Session: {error}"));
        let session_id = overview.session_id().to_owned();
        (directory, service, workbench, session_id)
    }

    #[tokio::test]
    async fn remote_orc_avro_and_csv_use_guarded_open_preview_and_query_paths() {
        let orc = std::fs::read(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../test-data/paimon/orc_append/bucket-0/data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc",
            ),
        )
        .expect("ORC fixture");
        let (_directory, _service, workbench, session_id) =
            open_remote_format_test_session(orc, "sample.orc", crate::RemoteStandaloneFormat::Orc)
                .await;
        let preview = crate::preview_orc_data(&workbench, session_id.clone(), None, 0, 10)
            .await
            .expect("remote ORC Preview");
        assert!(preview.evidence.total_rows > 0);
        assert_eq!(
            preview.remote_read_summary.as_ref().unwrap().operation,
            RemoteReadSummaryOperation::LiveRead
        );
        let run = crate::run_query(&workbench, &session_id, "SELECT * FROM data".to_owned(), 10)
            .await
            .expect("remote ORC Query");
        assert!(run.total_rows > 0);

        let avro = std::fs::read(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../test-data/paimon/avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
            ),
        )
        .expect("Avro fixture");
        let (_directory, _service, workbench, session_id) = open_remote_format_test_session(
            avro,
            "sample.avro",
            crate::RemoteStandaloneFormat::Avro,
        )
        .await;
        let preview = crate::preview_avro_data(&workbench, session_id.clone(), None, 0, 10)
            .await
            .expect("remote Avro Preview");
        assert_eq!(preview.evidence.total_rows, 1);
        let run = crate::run_query(&workbench, &session_id, "SELECT * FROM data".to_owned(), 10)
            .await
            .expect("remote Avro Query");
        assert_eq!(run.total_rows, 1);

        let (_directory, _service, workbench, session_id) = open_remote_format_test_session(
            b"id,name\n1,Ada\n2,\n".to_vec(),
            "sample.csv",
            crate::RemoteStandaloneFormat::Csv,
        )
        .await;
        let preview = crate::preview_csv_data(&workbench, session_id.clone(), 0, 10)
            .await
            .expect("remote CSV Preview");
        assert_eq!(preview.evidence.total_rows, 2);
        let run = crate::run_query(&workbench, &session_id, "SELECT * FROM data".to_owned(), 10)
            .await
            .expect("remote CSV Query");
        assert_eq!(run.total_rows, 2);
    }

    fn purge_query_fixture_cache(client: &S3ConnectionClient) {
        process_range_cache()
            .lock()
            .expect("process remote range cache lock")
            .purge_revision(&client.inner.cache_namespace.connection_revision);
    }

    async fn assert_query_failure(
        workbench: &crate::Workbench,
        session_id: &str,
        expected_code: &str,
        expected_axis: Option<&str>,
    ) -> serde_json::Value {
        let failure = crate::run_query_with_typed_error(
            workbench,
            session_id,
            "SELECT trip_id FROM data".to_owned(),
            5,
        )
        .await;
        let Err(failure) = failure else {
            panic!("a bounded Query failure cannot publish a successful Run")
        };
        let failure = serde_json::to_value(failure).expect("serialize typed Query failure");
        assert_eq!(failure["code"], expected_code, "{failure}");
        assert_eq!(failure["operation"], "query");
        assert_eq!(failure["availabilityEffect"], "none");
        assert_eq!(failure["nextAction"], "retrySameRevision");
        assert_eq!(failure["remoteReadSummary"]["operation"], "query");
        assert_eq!(failure["remoteReadSummary"]["outcome"], "failed");
        match expected_axis {
            Some(axis) => assert_eq!(failure["remoteReadSummary"]["limitingAxis"], axis),
            None => assert!(failure["remoteReadSummary"].get("limitingAxis").is_none()),
        }
        for successful_run_field in ["runId", "status", "rows", "totalRows", "planEvidence"] {
            assert!(
                failure.get(successful_run_field).is_none(),
                "failure envelope cannot contain partial successful Run field {successful_run_field}"
            );
        }
        let retained = crate::get_row_groups(workbench, session_id.to_owned(), None, 0, 1)
            .await
            .expect("Query failure retains Open-time structure");
        assert!(retained.total > 0);
        failure
    }

    #[tokio::test]
    async fn remote_query_request_byte_deadline_and_transport_failures_publish_no_run() {
        let default_query = OperationLimits::for_purpose(RemoteReadPurpose::Query);

        let request_service = QueryHttpService::new();
        let request_runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let (_directory, workbench, _client, session_id) = open_query_test_session(
            policy_for_query_limits_test(OperationLimits {
                logical_requests: 1,
                ..default_query
            }),
            request_runtime,
            &request_service,
        )
        .await;
        assert_query_failure(
            &workbench,
            &session_id,
            "remoteRequestBudgetExceeded",
            Some("logicalRequests"),
        )
        .await;

        let source_service = QueryHttpService::new();
        let source_runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let (_directory, workbench, _client, session_id) = open_query_test_session(
            policy_for_query_limits_test(OperationLimits {
                source_bytes: 1,
                ..default_query
            }),
            source_runtime,
            &source_service,
        )
        .await;
        assert_query_failure(
            &workbench,
            &session_id,
            "remoteByteBudgetExceeded",
            Some("admittedSourceBytes"),
        )
        .await;

        let wire_service = QueryHttpService::new();
        let wire_runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let (_directory, workbench, client, session_id) = open_query_test_session(
            policy_for_query_limits_test(OperationLimits {
                wire_bytes: 1,
                ..default_query
            }),
            wire_runtime,
            &wire_service,
        )
        .await;
        purge_query_fixture_cache(&client);
        assert_query_failure(
            &workbench,
            &session_id,
            "remoteByteBudgetExceeded",
            Some("wireBodyBytes"),
        )
        .await;

        let deadline_service = QueryHttpService::new();
        let deadline_runtime = system_remote_runtime();
        let (_directory, workbench, client, session_id) = open_query_test_session(
            policy_for_query_limits_test(query_limits(
                Duration::from_millis(50),
                default_query.logical_requests,
                default_query.source_bytes,
                default_query.wire_bytes,
            )),
            deadline_runtime,
            &deadline_service,
        )
        .await;
        purge_query_fixture_cache(&client);
        deadline_service.set_mode(QueryHttpMode::Pending);
        let calls_before_query = deadline_service.calls();
        tokio::time::timeout(
            Duration::from_secs(1),
            assert_query_failure(
                &workbench,
                &session_id,
                "timeout",
                Some("operationDeadline"),
            ),
        )
        .await
        .expect("the Query operation deadline bounds a pending HTTP future");
        assert!(deadline_service.calls() > calls_before_query);
        tokio::time::timeout(Duration::from_secs(1), async {
            while deadline_service.active() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("deadline abort drains the cache flight and transport future");

        let transport_service = QueryHttpService::new();
        let transport_runtime: Arc<dyn RemoteExecutionRuntime> = Arc::new(
            DeterministicRemoteRuntime::new(std::iter::repeat_n(Duration::ZERO, 32)),
        );
        let (_directory, workbench, client, session_id) = open_query_test_session(
            RemoteReadBudgetPolicy::default(),
            transport_runtime,
            &transport_service,
        )
        .await;
        purge_query_fixture_cache(&client);
        transport_service.set_mode(QueryHttpMode::EndpointUnavailable);
        assert_query_failure(&workbench, &session_id, "endpointUnavailable", None).await;
    }

    #[tokio::test]
    async fn stable_connection_fifo_admission_prevents_later_reads_from_starving_discovery() {
        let endpoint = "http://fairness-storage.example.test:9443";
        let (_directory, mut authority, connection_id, connection_revision) =
            test_authority(endpoint).await;
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Fairness root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create fairness Mount");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("fairness Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("fairness Mount mutation returns identity")
        };
        let access_lease = authority
            .acquire(AccessIntent {
                connection_id: connection_id.clone(),
                connection_revision: connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire fairness data-plane lease");
        let discovery_lease = authority
            .acquire_bucket_discovery(&connection_id, &connection_revision)
            .await
            .expect("acquire fairness discovery lease");
        let service = FairnessHttpService::new();
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let data = S3ConnectionClient::from_lease_with_runtime_and_http(
            access_lease,
            RemoteReadBudgetPolicy::default(),
            Arc::clone(&runtime),
            Some(service.client()),
        )
        .expect("construct fairness data-plane client");
        let discovery = S3BucketDiscoveryClient::from_lease_with_runtime_and_http(
            discovery_lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct fairness discovery client");
        let mut initial = tokio::task::JoinSet::new();
        for ordinal in 0..CLIENT_ACTIVE_ATTEMPTS {
            let data = data.clone();
            initial.spawn(async move {
                data.mounted_scope()
                    .begin_read(RemoteReadPurpose::Query)
                    .observe(&format!("initial-{ordinal}.parquet"))
                    .await
            });
        }
        timeout(Duration::from_secs(1), async {
            while service.requests().len() != CLIENT_ACTIVE_ATTEMPTS {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("eight data attempts occupy the stable Connection");

        let mut discovery_future =
            Box::pin(async move { discovery.discover_buckets(None, None, 10).await });
        let first_poll =
            std::future::poll_fn(|context| Poll::Ready(discovery_future.as_mut().poll(context)))
                .await;
        assert!(
            first_poll.is_pending(),
            "Discovery waits behind the eight occupied Connection slots"
        );
        let discovery_task = tokio::spawn(discovery_future);

        let mut later = tokio::task::JoinSet::new();
        for ordinal in 0..4 {
            let data = data.clone();
            let mut future = Box::pin(async move {
                data.mounted_scope()
                    .begin_read(RemoteReadPurpose::Query)
                    .observe(&format!("later-{ordinal}.parquet"))
                    .await
            });
            let first_poll =
                std::future::poll_fn(|context| Poll::Ready(future.as_mut().poll(context))).await;
            assert!(
                first_poll.is_pending(),
                "later data read waits behind Discovery"
            );
            later.spawn(future);
        }

        service.release(1);
        timeout(Duration::from_secs(1), async {
            while service.requests().len() != CLIENT_ACTIVE_ATTEMPTS + 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("one released slot dispatches the oldest pending operation");
        let ninth = &service.requests()[CLIENT_ACTIVE_ATTEMPTS];
        assert_eq!(ninth.0, Method::GET);
        assert!(ninth.1.contains("max-buckets=500"));

        service.release(CLIENT_ACTIVE_ATTEMPTS + 4);
        discovery_task
            .await
            .expect("Discovery task remains joinable")
            .expect("Discovery completes after receiving its fair slot");
        while let Some(result) = initial.join_next().await {
            result
                .expect("initial data task remains joinable")
                .expect("initial data observation completes");
        }
        while let Some(result) = later.join_next().await {
            result
                .expect("later data task remains joinable")
                .expect("later data observation completes");
        }
    }

    #[tokio::test]
    async fn transport_diagnostic_precedence_is_stable_at_the_external_http_seam() {
        let cases = [
            (
                "non-partial response when range requested; redirect; status code: 412; SlowDown",
                RemoteAccessErrorCode::RangeUnsupported,
                1,
                0,
            ),
            (
                "Content-Range mismatch; redirect; status code: 412",
                RemoteAccessErrorCode::ProtocolViolation,
                1,
                0,
            ),
            (
                "redirect rejected; status code: 412; SlowDown",
                RemoteAccessErrorCode::RedirectRejected,
                1,
                0,
            ),
            (
                "status code: 412; SlowDown",
                RemoteAccessErrorCode::ObjectChanged,
                1,
                0,
            ),
            (
                "status code: 403; SlowDown",
                RemoteAccessErrorCode::PermissionDenied,
                1,
                0,
            ),
            (
                "SlowDown; status code: 500",
                RemoteAccessErrorCode::EndpointUnavailable,
                3,
                2,
            ),
            (
                "InternalError; status code: 429",
                RemoteAccessErrorCode::EndpointUnavailable,
                3,
                0,
            ),
            (
                "status code: 599",
                RemoteAccessErrorCode::ProtocolViolation,
                1,
                0,
            ),
        ];
        for (ordinal, (diagnostic, expected_code, expected_attempts, throttling_retries)) in
            cases.into_iter().enumerate()
        {
            let service = DiagnosticHttpService::new(diagnostic);
            let (_directory, lease) =
                test_access_lease("http://diagnostic-storage.example.test:9443").await;
            let runtime: Arc<dyn RemoteExecutionRuntime> = Arc::new(
                DeterministicRemoteRuntime::new(std::iter::repeat_n(Duration::ZERO, 2)),
            );
            let client = S3ConnectionClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                runtime,
                Some(service.client()),
            )
            .expect("construct diagnostic transport client");
            let object = client
                .mounted_scope()
                .begin_read(RemoteReadPurpose::ParquetOpen)
                .observe(&format!("diagnostic-{ordinal}.parquet"))
                .await
                .expect("bind the diagnostic test object before its range failure");
            let operation = object.begin_read(RemoteReadPurpose::LiveRead);
            let error = operation
                .read_range(&object, 0..1)
                .await
                .expect_err("the scripted transport diagnostic remains terminal");
            assert_eq!(error.code(), expected_code, "{diagnostic}");
            assert!(
                !error.to_string().contains(diagnostic),
                "raw transport diagnostic cannot cross the safe error surface"
            );
            let summary = operation.failed_summary();
            assert_eq!(summary.http_attempts, expected_attempts, "{diagnostic}");
            assert_eq!(summary.retries, expected_attempts - 1, "{diagnostic}");
            assert_eq!(
                summary.throttling_retries, throttling_retries,
                "{diagnostic}"
            );
            assert_eq!(
                service.calls(),
                1 + usize::try_from(expected_attempts).expect("attempt count fits usize"),
                "one HEAD plus the classified range attempts: {diagnostic}"
            );
        }
    }

    type PaimonFixtureRequest = (Method, String, Option<String>);

    #[derive(Clone)]
    struct PaimonFixtureHttpService {
        objects: Arc<BTreeMap<String, Bytes>>,
        requests: Arc<Mutex<Vec<PaimonFixtureRequest>>>,
        generation: Arc<AtomicU8>,
        replaced_paths: Arc<Mutex<BTreeSet<String>>>,
        rooted_at_mount: bool,
    }

    impl fmt::Debug for PaimonFixtureHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("PaimonFixtureHttpService([fixture objects])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for PaimonFixtureHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            // An S3 server resolves an encoded request URI to the logical key.
            let path = percent_encoding::percent_decode_str(request.uri().path())
                .decode_utf8_lossy()
                .into_owned();
            let range = request
                .headers()
                .get(http::header::RANGE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            self.requests
                .lock()
                .expect("Paimon fixture request lock")
                .push((request.method().clone(), path.clone(), range.clone()));
            if request.method() == Method::GET
                && request
                    .uri()
                    .query()
                    .is_some_and(|query| query.contains("list-type=2"))
            {
                let query = request.uri().query().unwrap_or_default();
                let common_prefixes = if self.rooted_at_mount || query.contains("remote-table") {
                    let prefix = if self.rooted_at_mount {
                        "tables"
                    } else {
                        "tables/remote-table"
                    };
                    ["bucket-0", "manifest", "schema", "snapshot"]
                        .into_iter()
                        .map(|name| {
                            format!(
                                "<CommonPrefixes><Prefix>{prefix}/{name}/</Prefix></CommonPrefixes>"
                            )
                        })
                        .collect::<String>()
                } else {
                    "<CommonPrefixes><Prefix>tables/remote-table/</Prefix></CommonPrefixes>"
                        .to_owned()
                };
                let body = format!(
                    "<ListBucketResult>{common_prefixes}<IsTruncated>false</IsTruncated></ListBucketResult>"
                );
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_TYPE, "application/xml")
                    .header(http::header::CONTENT_LENGTH, body.len().to_string())
                    .body(body.into())
                    .expect("construct Paimon fixture ListObjects response"));
            }
            let Some(bytes) = self.objects.get(&path) else {
                return Ok(http::Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .header(http::header::CONTENT_LENGTH, "0")
                    .body(Bytes::new().into())
                    .expect("construct missing Paimon fixture response"));
            };
            let generation = self.generation.load(Ordering::Acquire)
                + u8::from(
                    self.replaced_paths
                        .lock()
                        .expect("Paimon fixture replaced-path lock")
                        .contains(&path),
                );
            let version = format!("paimon-fixture-version-{generation}");
            let etag = format!("\"paimon-fixture-etag-{generation}\"");
            let common = |builder: http::response::Builder| {
                builder
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, &etag)
                    .header("x-amz-version-id", &version)
            };
            if request.method() == Method::HEAD {
                return Ok(common(http::Response::builder().status(StatusCode::OK))
                    .header(http::header::CONTENT_LENGTH, bytes.len().to_string())
                    .body(Bytes::new().into())
                    .expect("construct Paimon fixture HEAD response"));
            }
            assert_eq!(request.method(), Method::GET);
            let (start, inclusive_end) = range
                .as_deref()
                .and_then(|value| value.strip_prefix("bytes="))
                .and_then(|value| value.split_once('-'))
                .and_then(|(start, end)| {
                    Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()?))
                })
                .expect("Paimon fixture GET is one explicit range");
            assert!(start <= inclusive_end && inclusive_end < bytes.len());
            let selected = bytes.slice(start..inclusive_end + 1);
            Ok(
                common(http::Response::builder().status(StatusCode::PARTIAL_CONTENT))
                    .header(http::header::CONTENT_LENGTH, selected.len().to_string())
                    .header(
                        http::header::CONTENT_RANGE,
                        format!("bytes {start}-{inclusive_end}/{}", bytes.len()),
                    )
                    .body(selected.into())
                    .expect("construct Paimon fixture range response"),
            )
        }
    }

    impl PaimonFixtureHttpService {
        fn from_checked_in_table() -> Self {
            Self::from_checked_in_fixture("append_only")
        }

        fn from_checked_in_fixture(name: &str) -> Self {
            fn visit(
                root: &std::path::Path,
                directory: &std::path::Path,
                objects: &mut BTreeMap<String, Bytes>,
            ) {
                for entry in std::fs::read_dir(directory).expect("read Paimon fixture directory") {
                    let entry = entry.expect("read Paimon fixture entry");
                    let path = entry.path();
                    if path.is_dir() {
                        visit(root, &path, objects);
                    } else {
                        let relative = path
                            .strip_prefix(root)
                            .expect("fixture remains below its root")
                            .to_string_lossy()
                            .replace('\\', "/");
                        objects.insert(
                            format!("/warehouse/tables/remote-table/{relative}"),
                            Bytes::from(std::fs::read(path).expect("read Paimon fixture object")),
                        );
                    }
                }
            }

            let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-data/paimon")
                .join(name);
            let mut objects = BTreeMap::new();
            visit(&root, &root, &mut objects);
            objects.insert(
                "/warehouse/tables/remote-table/large-metadata".to_owned(),
                Bytes::from(vec![0x5a; 9 * 1024 * 1024]),
            );
            Self {
                objects: Arc::new(objects),
                requests: Arc::new(Mutex::new(Vec::new())),
                generation: Arc::new(AtomicU8::new(0)),
                replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
                rooted_at_mount: false,
            }
        }

        fn rooted_at_checked_in_table() -> Self {
            let ordinary = Self::from_checked_in_table();
            let objects = ordinary
                .objects
                .iter()
                .filter_map(|(path, bytes)| {
                    path.strip_prefix("/warehouse/tables/remote-table/")
                        .map(|relative| (format!("/warehouse/tables/{relative}"), bytes.clone()))
                })
                .collect();
            Self {
                objects: Arc::new(objects),
                requests: Arc::new(Mutex::new(Vec::new())),
                generation: Arc::new(AtomicU8::new(0)),
                replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
                rooted_at_mount: true,
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn requests(&self) -> Vec<PaimonFixtureRequest> {
            self.requests
                .lock()
                .expect("Paimon fixture request lock")
                .clone()
        }

        fn replace_all_revisions(&self) {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }

        fn replace_path_revision(&self, path: &str) {
            self.replaced_paths
                .lock()
                .expect("Paimon fixture replaced-path lock")
                .insert(path.to_owned());
        }
    }

    #[derive(Clone)]
    struct HudiFixtureHttpService {
        objects: Arc<Mutex<BTreeMap<String, Bytes>>>,
        generation: Arc<AtomicU8>,
        replaced_paths: Arc<Mutex<BTreeSet<String>>>,
        denied_paths: Arc<Mutex<BTreeSet<String>>>,
        drift_on_second_head_path: Arc<Mutex<Option<String>>>,
        drift_first_head_seen: Arc<AtomicBool>,
        drift_on_second_head_fired: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
    }

    impl fmt::Debug for HudiFixtureHttpService {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("HudiFixtureHttpService([fixture objects])")
        }
    }

    #[async_trait::async_trait]
    impl object_store::client::HttpService for HudiFixtureHttpService {
        async fn call(
            &self,
            request: HttpRequest,
        ) -> Result<object_store::client::HttpResponse, object_store::client::HttpError> {
            if self.stopped.load(Ordering::Acquire) {
                return Ok(http::Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .header(http::header::CONTENT_LENGTH, "0")
                    .body(Bytes::new().into())
                    .unwrap());
            }
            if request.method() == Method::GET
                && request
                    .uri()
                    .query()
                    .is_some_and(|query| query.contains("list-type=2"))
            {
                let prefix = request
                    .uri()
                    .query()
                    .and_then(|query| {
                        url::form_urlencoded::parse(query.as_bytes())
                            .find(|(key, _)| key == "prefix")
                            .map(|(_, value)| value.into_owned())
                    })
                    .unwrap_or_default();
                let absolute_prefix = format!("/warehouse/{prefix}");
                let objects = self.objects.lock().unwrap();
                let mut files = BTreeSet::new();
                let mut directories = BTreeSet::new();
                for (path, bytes) in objects.iter() {
                    let Some(relative) = path.strip_prefix(&absolute_prefix) else {
                        continue;
                    };
                    let relative = relative.trim_start_matches('/');
                    if relative.is_empty() {
                        continue;
                    }
                    if let Some((first, _)) = relative.split_once('/') {
                        directories.insert(format!("{prefix}{first}/"));
                    } else {
                        files.insert((format!("{prefix}{relative}"), bytes.len()));
                    }
                }
                let common = directories
                    .into_iter()
                    .map(|path| format!("<CommonPrefixes><Prefix>{path}</Prefix></CommonPrefixes>"))
                    .collect::<String>();
                let contents = files
                    .into_iter()
                    .map(|(path, size)| {
                        format!("<Contents><Key>{path}</Key><LastModified>2015-10-21T07:28:00Z</LastModified><ETag>&quot;hudi-list&quot;</ETag><Size>{size}</Size></Contents>")
                    })
                    .collect::<String>();
                let body = format!(
                    "<ListBucketResult>{common}{contents}<IsTruncated>false</IsTruncated></ListBucketResult>"
                );
                return Ok(http::Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_TYPE, "application/xml")
                    .header(http::header::CONTENT_LENGTH, body.len().to_string())
                    .body(body.into())
                    .unwrap());
            }
            let decoded_path =
                percent_encoding::percent_decode_str(request.uri().path()).decode_utf8_lossy();
            let path = decoded_path.as_ref();
            if self.denied_paths.lock().unwrap().contains(path) {
                return Ok(http::Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .header(http::header::CONTENT_LENGTH, "0")
                    .body(Bytes::new().into())
                    .unwrap());
            }
            let drift_path = self.drift_on_second_head_path.lock().unwrap().clone();
            if request.method() == Method::HEAD
                && drift_path.as_deref() == Some(path)
                && self.drift_first_head_seen.swap(true, Ordering::AcqRel)
            {
                self.replaced_paths.lock().unwrap().insert(path.to_owned());
                self.drift_on_second_head_fired
                    .store(true, Ordering::Release);
            }
            let objects = self.objects.lock().unwrap();
            let Some(bytes) = objects.get(path) else {
                return Ok(http::Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .header(http::header::CONTENT_LENGTH, "0")
                    .body(Bytes::new().into())
                    .unwrap());
            };
            let generation = self.generation.load(Ordering::Acquire)
                + u8::from(self.replaced_paths.lock().unwrap().contains(path));
            let etag = format!("\"hudi-etag-{generation}-{path}\"");
            let version = format!("hudi-version-{generation}-{path}");
            let common = |builder: http::response::Builder| {
                builder
                    .header(http::header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
                    .header(http::header::ETAG, &etag)
                    .header("x-amz-version-id", &version)
            };
            if request.method() == Method::HEAD {
                return Ok(common(http::Response::builder().status(StatusCode::OK))
                    .header(http::header::CONTENT_LENGTH, bytes.len().to_string())
                    .body(Bytes::new().into())
                    .unwrap());
            }
            let range = request
                .headers()
                .get(http::header::RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("bytes="))
                .and_then(|value| value.split_once('-'))
                .and_then(|(start, end)| {
                    Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()?))
                })
                .expect("Hudi fixture read is ranged");
            let selected = bytes.slice(range.0..=range.1);
            Ok(
                common(http::Response::builder().status(StatusCode::PARTIAL_CONTENT))
                    .header(http::header::CONTENT_LENGTH, selected.len().to_string())
                    .header(
                        http::header::CONTENT_RANGE,
                        format!("bytes {}-{}/{}", range.0, range.1, bytes.len()),
                    )
                    .body(selected.into())
                    .unwrap(),
            )
        }
    }

    impl HudiFixtureHttpService {
        fn from_fixture(name: &str) -> Self {
            use std::io::Read;

            let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-data/hudi")
                .join(format!("{name}.zip.fixture"));
            let bytes = std::fs::read(path).unwrap();
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let prefix = format!("{name}/");
            let mut objects = BTreeMap::new();
            for index in 0..archive.len() {
                let mut entry = archive.by_index(index).unwrap();
                if entry.is_dir() || !entry.name().starts_with(&prefix) {
                    continue;
                }
                let relative = entry.name()[prefix.len()..].to_owned();
                if relative.is_empty() {
                    continue;
                }
                let mut payload = Vec::new();
                entry.read_to_end(&mut payload).unwrap();
                objects.insert(
                    format!("/warehouse/tables/remote-table/{relative}"),
                    Bytes::from(payload),
                );
            }
            Self {
                objects: Arc::new(Mutex::new(objects)),
                generation: Arc::new(AtomicU8::new(0)),
                replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
                denied_paths: Arc::new(Mutex::new(BTreeSet::new())),
                drift_on_second_head_path: Arc::new(Mutex::new(None)),
                drift_first_head_seen: Arc::new(AtomicBool::new(false)),
                drift_on_second_head_fired: Arc::new(AtomicBool::new(false)),
                stopped: Arc::new(AtomicBool::new(false)),
            }
        }

        fn from_delta_fixture(name: &str) -> Self {
            fn visit(
                root: &std::path::Path,
                directory: &std::path::Path,
                objects: &mut BTreeMap<String, Bytes>,
            ) {
                for entry in std::fs::read_dir(directory).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        visit(root, &entry.path(), objects);
                    } else {
                        let relative = entry
                            .path()
                            .strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/");
                        objects.insert(
                            format!("/warehouse/tables/remote-table/{relative}"),
                            Bytes::from(std::fs::read(entry.path()).unwrap()),
                        );
                    }
                }
            }

            let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../test-data/delta")
                .join(name);
            let mut objects = BTreeMap::new();
            visit(&root, &root, &mut objects);
            Self {
                objects: Arc::new(Mutex::new(objects)),
                generation: Arc::new(AtomicU8::new(0)),
                replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
                denied_paths: Arc::new(Mutex::new(BTreeSet::new())),
                drift_on_second_head_path: Arc::new(Mutex::new(None)),
                drift_first_head_seen: Arc::new(AtomicBool::new(false)),
                drift_on_second_head_fired: Arc::new(AtomicBool::new(false)),
                stopped: Arc::new(AtomicBool::new(false)),
            }
        }

        fn client(&self) -> HttpClient {
            HttpClient::new(self.clone())
        }

        fn replace_matching(&self, needle: &str) {
            let path = self
                .objects
                .lock()
                .unwrap()
                .keys()
                .find(|path| path.contains(needle))
                .cloned()
                .unwrap();
            self.replaced_paths.lock().unwrap().insert(path);
        }

        fn clear_replacements(&self) {
            self.replaced_paths.lock().unwrap().clear();
            *self.drift_on_second_head_path.lock().unwrap() = None;
            self.drift_first_head_seen.store(false, Ordering::Release);
        }

        fn deny_matching(&self, needle: &str) {
            let path = self
                .objects
                .lock()
                .unwrap()
                .keys()
                .find(|path| path.contains(needle))
                .cloned()
                .unwrap();
            self.denied_paths.lock().unwrap().insert(path);
        }

        fn drift_on_second_head_matching(&self, needle: &str) {
            let path = self
                .objects
                .lock()
                .unwrap()
                .keys()
                .find(|path| path.contains(needle))
                .cloned()
                .unwrap();
            *self.drift_on_second_head_path.lock().unwrap() = Some(path);
            self.drift_first_head_seen.store(false, Ordering::Release);
            self.drift_on_second_head_fired
                .store(false, Ordering::Release);
        }

        fn remove_matching(&self, needle: &str) {
            let path = self
                .objects
                .lock()
                .unwrap()
                .keys()
                .find(|path| path.contains(needle))
                .cloned()
                .unwrap();
            self.objects.lock().unwrap().remove(&path);
        }

        fn add_late(&self) {
            self.objects.lock().unwrap().insert(
                "/warehouse/tables/remote-table/late.parquet".to_owned(),
                Bytes::from_static(b"late"),
            );
        }

        fn add_delta_commit(&self, version: u64) {
            self.objects.lock().unwrap().insert(
                format!("/warehouse/tables/remote-table/_delta_log/{version:020}.json"),
                Bytes::from_static(b"{\"commitInfo\":{\"timestamp\":1}}\n"),
            );
        }

        fn add_delta_sidecar(&self) {
            self.objects.lock().unwrap().insert(
                "/warehouse/tables/remote-table/_delta_log/_sidecars/retained.bin".to_owned(),
                Bytes::from_static(b"bounded-sidecar-evidence"),
            );
        }

        fn add_delta_cdf(&self) {
            let mut objects = self.objects.lock().unwrap();
            let data = objects
                .iter()
                .find(|(path, _)| path.ends_with(".snappy.parquet"))
                .map(|(_, bytes)| bytes.clone())
                .expect("Delta fixture data Parquet");
            let size = data.len();
            objects.insert(
                "/warehouse/tables/remote-table/cdf/change.parquet".to_owned(),
                data,
            );
            objects.insert(
                "/warehouse/tables/remote-table/_delta_log/00000000000000000002.json"
                    .to_owned(),
                Bytes::from(format!(
                    "{{\"cdc\":{{\"path\":\"cdf/change.parquet\",\"partitionValues\":{{}},\"size\":{size},\"dataChange\":false}}}}\n"
                )),
            );
        }

        fn make_delta_dv_external(&self) {
            let mut objects = self.objects.lock().unwrap();
            let (_, bytes) = objects
                .iter_mut()
                .find(|(path, _)| path.ends_with("00000000000000000001.json"))
                .expect("Delta Version 1 JSON");
            let mut output = String::new();
            for line in std::str::from_utf8(bytes).unwrap().lines() {
                let mut action: serde_json::Value = serde_json::from_str(line).unwrap();
                if let Some(vector) = action
                    .pointer_mut("/add/deletionVector")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    vector.insert("storageType".to_owned(), serde_json::json!("p"));
                    vector.insert(
                        "pathOrInlineDv".to_owned(),
                        serde_json::json!("memory:///outside/foreign.bin"),
                    );
                    vector.insert("offset".to_owned(), serde_json::Value::Null);
                }
                output.push_str(&serde_json::to_string(&action).unwrap());
                output.push('\n');
            }
            *bytes = Bytes::from(output);
        }
    }

    fn parquet_fixture_bytes(
        schema: Arc<arrow_schema::Schema>,
        columns: Vec<Arc<dyn arrow_array::Array>>,
    ) -> Bytes {
        let batch = arrow_array::RecordBatch::try_new(Arc::clone(&schema), columns).unwrap();
        let mut writer = parquet::arrow::ArrowWriter::try_new(Vec::new(), schema, None).unwrap();
        writer.write(&batch).unwrap();
        Bytes::from(writer.into_inner().unwrap())
    }

    async fn iceberg_fixture_service() -> HudiFixtureHttpService {
        use iceberg::io::FileIO;
        use iceberg::spec::{
            DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter,
            ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
        };

        const SNAPSHOT: i64 = 41;
        let staging = tempfile::TempDir::new().unwrap();
        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(7)
                .with_identifier_field_ids([1])
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .unwrap(),
        );
        let partition = PartitionSpec::unpartition_spec();
        let data_location = "s3://warehouse/tables/remote-table/data/rows.parquet";
        let equality_location = "s3://warehouse/tables/remote-table/data/equality-deletes.parquet";
        let position_location = "s3://warehouse/tables/remote-table/data/position-deletes.parquet";
        let expired_location = "s3://warehouse/tables/remote-table/data/expired.parquet";
        let data_arrow_schema = Arc::new(arrow_schema::Schema::new([Arc::new(
            arrow_schema::Field::new("id", arrow_schema::DataType::Int64, false).with_metadata(
                HashMap::from([(
                    parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "1".to_owned(),
                )]),
            ),
        )]));
        let data_bytes = parquet_fixture_bytes(
            Arc::clone(&data_arrow_schema),
            vec![Arc::new(arrow_array::Int64Array::from(vec![1_i64, 2, 3]))],
        );
        let equality_bytes = parquet_fixture_bytes(
            data_arrow_schema,
            vec![Arc::new(arrow_array::Int64Array::from(vec![2_i64]))],
        );
        let position_schema = Arc::new(arrow_schema::Schema::new([
            Arc::new(
                arrow_schema::Field::new("file_path", arrow_schema::DataType::Utf8, false)
                    .with_metadata(HashMap::from([(
                        parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                        "2147483546".to_owned(),
                    )])),
            ),
            Arc::new(
                arrow_schema::Field::new("pos", arrow_schema::DataType::Int64, false)
                    .with_metadata(HashMap::from([(
                        parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                        "2147483545".to_owned(),
                    )])),
            ),
        ]));
        let position_bytes = parquet_fixture_bytes(
            position_schema,
            vec![
                Arc::new(arrow_array::StringArray::from(vec![data_location])),
                Arc::new(arrow_array::Int64Array::from(vec![0_i64])),
            ],
        );
        let io = FileIO::new_with_fs();
        let data_manifest_path = staging.path().join("data-manifest.avro");
        let mut data_writer = ManifestWriterBuilder::new(
            io.new_output(data_manifest_path.to_string_lossy()).unwrap(),
            Some(SNAPSHOT),
            Arc::clone(&schema),
            partition.clone(),
        )
        .build_v2_data();
        data_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(data_location.to_owned())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(3)
                    .file_size_in_bytes(data_bytes.len() as u64)
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                4,
            )
            .unwrap();
        data_writer
            .add_delete_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(expired_location.to_owned())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(17)
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                2,
                Some(2),
            )
            .unwrap();
        let mut data_manifest = data_writer.write_manifest_file().await.unwrap();
        let data_manifest_bytes = Bytes::from(std::fs::read(&data_manifest_path).unwrap());
        data_manifest.manifest_path =
            "s3://warehouse/tables/remote-table/metadata/data-manifest.avro".to_owned();

        let delete_manifest_path = staging.path().join("delete-manifest.avro");
        let mut delete_writer = ManifestWriterBuilder::new(
            io.new_output(delete_manifest_path.to_string_lossy())
                .unwrap(),
            Some(SNAPSHOT),
            schema,
            partition,
        )
        .build_v2_deletes();
        delete_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::EqualityDeletes)
                    .file_path(equality_location.to_owned())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(equality_bytes.len() as u64)
                    .equality_ids(Some(vec![1]))
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                5,
            )
            .unwrap();
        delete_writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::PositionDeletes)
                    .file_path(position_location.to_owned())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(position_bytes.len() as u64)
                    .referenced_data_file(Some(data_location.to_owned()))
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                5,
            )
            .unwrap();
        let mut delete_manifest = delete_writer.write_manifest_file().await.unwrap();
        let delete_manifest_bytes = Bytes::from(std::fs::read(&delete_manifest_path).unwrap());
        delete_manifest.manifest_path =
            "s3://warehouse/tables/remote-table/metadata/delete-manifest.avro".to_owned();

        let list_path = staging.path().join("snapshot.avro");
        let output = io
            .new_output(list_path.to_string_lossy())
            .unwrap()
            .writer()
            .await
            .unwrap();
        let mut list_writer = ManifestListWriter::v2(output, SNAPSHOT, None, 7);
        list_writer
            .add_manifests([data_manifest, delete_manifest].into_iter())
            .unwrap();
        list_writer.close().await.unwrap();
        let list_bytes = Bytes::from(std::fs::read(&list_path).unwrap());
        let metadata_bytes = Bytes::from(
            serde_json::to_vec(&serde_json::json!({
                "format-version": 2,
                "table-uuid": "2fca6d88-3f5c-4c6e-93f7-57fa7f26ba93",
                "location": "s3://warehouse/tables/remote-table",
                "last-sequence-number": 7,
                "last-updated-ms": 1720000000000_i64,
                "last-column-id": 1,
                "schemas": [{"type":"struct","schema-id":7,"fields":[{"id":1,"name":"id","required":true,"type":"long"}],"identifier-field-ids":[1]}],
                "current-schema-id": 7,
                "partition-specs": [{"spec-id":0,"fields":[]}],
                "default-spec-id": 0,
                "last-partition-id": 999,
                "properties": {},
                "current-snapshot-id": SNAPSHOT,
                "snapshots": [{"snapshot-id":SNAPSHOT,"sequence-number":7,"timestamp-ms":1720000000000_i64,"manifest-list":"s3://warehouse/tables/remote-table/metadata/snapshot.avro","summary":{"operation":"append"},"schema-id":7}],
                "snapshot-log": [{"timestamp-ms":1720000000000_i64,"snapshot-id":SNAPSHOT}],
                "metadata-log": [],
                "sort-orders": [{"order-id":0,"fields":[]}],
                "default-sort-order-id": 0,
                "refs": {"main":{"snapshot-id":SNAPSHOT,"type":"branch"}}
            }))
            .unwrap(),
        );
        let objects = BTreeMap::from([
            (
                "/warehouse/tables/remote-table/metadata/00001.metadata.json".to_owned(),
                metadata_bytes,
            ),
            (
                "/warehouse/tables/remote-table/metadata/snapshot.avro".to_owned(),
                list_bytes,
            ),
            (
                "/warehouse/tables/remote-table/metadata/data-manifest.avro".to_owned(),
                data_manifest_bytes,
            ),
            (
                "/warehouse/tables/remote-table/metadata/delete-manifest.avro".to_owned(),
                delete_manifest_bytes,
            ),
            (
                "/warehouse/tables/remote-table/data/rows.parquet".to_owned(),
                data_bytes,
            ),
            (
                "/warehouse/tables/remote-table/data/equality-deletes.parquet".to_owned(),
                equality_bytes,
            ),
            (
                "/warehouse/tables/remote-table/data/position-deletes.parquet".to_owned(),
                position_bytes,
            ),
        ]);
        HudiFixtureHttpService {
            objects: Arc::new(Mutex::new(objects)),
            generation: Arc::new(AtomicU8::new(0)),
            replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
            denied_paths: Arc::new(Mutex::new(BTreeSet::new())),
            drift_on_second_head_path: Arc::new(Mutex::new(None)),
            drift_first_head_seen: Arc::new(AtomicBool::new(false)),
            drift_on_second_head_fired: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
        }
    }

    async fn iceberg_physical_fixture_service(
        format: iceberg::spec::DataFileFormat,
        checked_in_path: &str,
    ) -> HudiFixtureHttpService {
        use iceberg::io::FileIO;
        use iceberg::spec::{
            DataContentType, DataFileBuilder, ManifestListWriter, ManifestWriterBuilder,
            NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
        };

        let staging = tempfile::TempDir::new().unwrap();
        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(7)
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .unwrap(),
        );
        let payload = Bytes::from(
            std::fs::read(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../test-data/paimon")
                    .join(checked_in_path),
            )
            .unwrap(),
        );
        let extension = match format {
            iceberg::spec::DataFileFormat::Orc => "orc",
            iceberg::spec::DataFileFormat::Avro => "avro",
            iceberg::spec::DataFileFormat::Puffin => "puffin",
            _ => unreachable!("physical fixture is ORC, Avro, or rejected Puffin"),
        };
        let data_location = format!("s3://warehouse/tables/remote-table/data/physical.{extension}");
        let io = FileIO::new_with_fs();
        let manifest_path = staging.path().join("data-manifest.avro");
        let mut writer = ManifestWriterBuilder::new(
            io.new_output(manifest_path.to_string_lossy()).unwrap(),
            Some(51),
            schema,
            PartitionSpec::unpartition_spec(),
        )
        .build_v2_data();
        writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path(data_location)
                    .file_format(format)
                    .partition(Struct::empty())
                    .record_count(1)
                    .file_size_in_bytes(payload.len() as u64)
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                1,
            )
            .unwrap();
        let mut manifest = writer.write_manifest_file().await.unwrap();
        let manifest_bytes = Bytes::from(std::fs::read(&manifest_path).unwrap());
        manifest.manifest_path =
            "s3://warehouse/tables/remote-table/metadata/data-manifest.avro".to_owned();
        let list_path = staging.path().join("snapshot.avro");
        let output = io
            .new_output(list_path.to_string_lossy())
            .unwrap()
            .writer()
            .await
            .unwrap();
        let mut list_writer = ManifestListWriter::v2(output, 51, None, 1);
        list_writer.add_manifests([manifest].into_iter()).unwrap();
        list_writer.close().await.unwrap();
        let list_bytes = Bytes::from(std::fs::read(&list_path).unwrap());
        let metadata_bytes = Bytes::from(
            serde_json::to_vec(&serde_json::json!({
                "format-version": 2,
                "table-uuid": "e37669b1-70b7-4fe8-9ea2-6ef04c08da9d",
                "location": "s3://warehouse/tables/remote-table",
                "last-sequence-number": 1,
                "last-updated-ms": 1720000000000_i64,
                "last-column-id": 1,
                "schemas": [{"type":"struct","schema-id":7,"fields":[{"id":1,"name":"id","required":true,"type":"long"}]}],
                "current-schema-id": 7,
                "partition-specs": [{"spec-id":0,"fields":[]}],
                "default-spec-id": 0,
                "last-partition-id": 999,
                "properties": {},
                "current-snapshot-id": 51,
                "snapshots": [{"snapshot-id":51,"sequence-number":1,"timestamp-ms":1720000000000_i64,"manifest-list":"s3://warehouse/tables/remote-table/metadata/snapshot.avro","summary":{"operation":"append"},"schema-id":7}],
                "snapshot-log": [{"timestamp-ms":1720000000000_i64,"snapshot-id":51}],
                "metadata-log": [],
                "sort-orders": [{"order-id":0,"fields":[]}],
                "default-sort-order-id": 0,
                "refs": {"main":{"snapshot-id":51,"type":"branch"}}
            }))
            .unwrap(),
        );
        HudiFixtureHttpService {
            objects: Arc::new(Mutex::new(BTreeMap::from([
                (
                    "/warehouse/tables/remote-table/metadata/00001.metadata.json".to_owned(),
                    metadata_bytes,
                ),
                (
                    "/warehouse/tables/remote-table/metadata/snapshot.avro".to_owned(),
                    list_bytes,
                ),
                (
                    "/warehouse/tables/remote-table/metadata/data-manifest.avro".to_owned(),
                    manifest_bytes,
                ),
                (
                    format!("/warehouse/tables/remote-table/data/physical.{extension}"),
                    payload,
                ),
            ]))),
            generation: Arc::new(AtomicU8::new(0)),
            replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
            denied_paths: Arc::new(Mutex::new(BTreeSet::new())),
            drift_on_second_head_path: Arc::new(Mutex::new(None)),
            drift_first_head_seen: Arc::new(AtomicBool::new(false)),
            drift_on_second_head_fired: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
        }
    }

    async fn iceberg_v1_fixture_service() -> HudiFixtureHttpService {
        use iceberg::io::FileIO;
        use iceberg::spec::{
            DataContentType, DataFileBuilder, DataFileFormat, ManifestListWriter,
            ManifestWriterBuilder, NestedField, PartitionSpec, PrimitiveType, Schema, Struct, Type,
        };

        let staging = tempfile::TempDir::new().unwrap();
        let schema = Arc::new(
            Schema::builder()
                .with_schema_id(0)
                .with_fields([Arc::new(NestedField::required(
                    1,
                    "id",
                    Type::Primitive(PrimitiveType::Long),
                ))])
                .build()
                .unwrap(),
        );
        let arrow_schema = Arc::new(arrow_schema::Schema::new([Arc::new(
            arrow_schema::Field::new("id", arrow_schema::DataType::Int64, false).with_metadata(
                HashMap::from([(
                    parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "1".to_owned(),
                )]),
            ),
        )]));
        let data = parquet_fixture_bytes(
            arrow_schema,
            vec![Arc::new(arrow_array::Int64Array::from(vec![4_i64, 5]))],
        );
        let io = FileIO::new_with_fs();
        let manifest_path = staging.path().join("manifest.avro");
        let mut writer = ManifestWriterBuilder::new(
            io.new_output(manifest_path.to_string_lossy()).unwrap(),
            Some(61),
            schema,
            PartitionSpec::unpartition_spec(),
        )
        .build_v1();
        writer
            .add_file(
                DataFileBuilder::default()
                    .content(DataContentType::Data)
                    .file_path("s3://warehouse/tables/remote-table/data/rows.parquet".to_owned())
                    .file_format(DataFileFormat::Parquet)
                    .partition(Struct::empty())
                    .record_count(2)
                    .file_size_in_bytes(data.len() as u64)
                    .partition_spec_id(0)
                    .build()
                    .unwrap(),
                0,
            )
            .unwrap();
        let mut manifest = writer.write_manifest_file().await.unwrap();
        let manifest_bytes = Bytes::from(std::fs::read(&manifest_path).unwrap());
        manifest.manifest_path =
            "s3://warehouse/tables/remote-table/metadata/manifest.avro".to_owned();
        let list_path = staging.path().join("snapshot.avro");
        let output = io
            .new_output(list_path.to_string_lossy())
            .unwrap()
            .writer()
            .await
            .unwrap();
        let mut list_writer = ManifestListWriter::v1(output, 61, None);
        list_writer.add_manifests([manifest].into_iter()).unwrap();
        list_writer.close().await.unwrap();
        let list = Bytes::from(std::fs::read(&list_path).unwrap());
        let metadata = Bytes::from(
            serde_json::to_vec(&serde_json::json!({
                "format-version": 1,
                "table-uuid": "4aebcd8f-7110-4c93-bf99-4c14c70eb4ae",
                "location": "s3://warehouse/tables/remote-table",
                "last-updated-ms": 1720000000000_i64,
                "last-column-id": 1,
                "schema": {"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},
                "partition-spec": [],
                "properties": {},
                "current-snapshot-id": 61,
                "snapshots": [{"snapshot-id":61,"timestamp-ms":1720000000000_i64,"manifest-list":"s3://warehouse/tables/remote-table/metadata/snapshot.avro","summary":{"operation":"append"}}],
                "snapshot-log": [{"timestamp-ms":1720000000000_i64,"snapshot-id":61}],
                "metadata-log": []
            }))
            .unwrap(),
        );
        HudiFixtureHttpService {
            objects: Arc::new(Mutex::new(BTreeMap::from([
                (
                    "/warehouse/tables/remote-table/metadata/00001.metadata.json".to_owned(),
                    metadata,
                ),
                (
                    "/warehouse/tables/remote-table/metadata/snapshot.avro".to_owned(),
                    list,
                ),
                (
                    "/warehouse/tables/remote-table/metadata/manifest.avro".to_owned(),
                    manifest_bytes,
                ),
                (
                    "/warehouse/tables/remote-table/data/rows.parquet".to_owned(),
                    data,
                ),
            ]))),
            generation: Arc::new(AtomicU8::new(0)),
            replaced_paths: Arc::new(Mutex::new(BTreeSet::new())),
            denied_paths: Arc::new(Mutex::new(BTreeSet::new())),
            drift_on_second_head_path: Arc::new(Mutex::new(None)),
            drift_first_head_seen: Arc::new(AtomicBool::new(false)),
            drift_on_second_head_fired: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
        }
    }

    /// One spare lease beyond the scopes asked for.
    ///
    /// A member Open resolves its own Credential Generation at dispatch rather
    /// than reusing the parent Session's retained closure, so a test that opens
    /// a member needs a lease of its own. `AccessLease` is deliberately not
    /// `Clone`, so the spare is held back before the rest become scopes.
    async fn iceberg_scopes_with_member_lease(
        endpoint: &str,
        service: &HudiFixtureHttpService,
        count: usize,
    ) -> (tempfile::TempDir, Vec<S3ObjectScope>, AccessLease) {
        let (directory, mut leases) = test_access_leases(endpoint, count + 1).await;
        register_fixture_transport(endpoint, service);
        let member_lease = leases.pop().expect("a spare member lease");
        (
            directory,
            iceberg_scopes_from_leases(service, leases),
            member_lease,
        )
    }

    async fn iceberg_scopes(
        endpoint: &str,
        service: &HudiFixtureHttpService,
        count: usize,
    ) -> (tempfile::TempDir, Vec<S3ObjectScope>) {
        let (directory, leases) = test_access_leases(endpoint, count).await;
        register_fixture_transport(endpoint, service);
        (directory, iceberg_scopes_from_leases(service, leases))
    }

    fn iceberg_scopes_from_leases(
        service: &HudiFixtureHttpService,
        leases: Vec<AccessLease>,
    ) -> Vec<S3ObjectScope> {
        leases
            .into_iter()
            .map(|lease| {
                S3ConnectionClient::from_lease_with_runtime_and_http(
                    lease,
                    RemoteReadBudgetPolicy::default(),
                    Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                        Duration::ZERO,
                        64,
                    ))),
                    Some(service.client()),
                )
                .unwrap()
                .mounted_scope()
            })
            .collect()
    }

    async fn encrypt_first_iceberg_manifest(service: &HudiFixtureHttpService) {
        use iceberg::io::FileIO;
        use iceberg::spec::{FormatVersion, ManifestList, ManifestListWriter};

        let key = "/warehouse/tables/remote-table/metadata/snapshot.avro";
        let current = service.objects.lock().unwrap().get(key).unwrap().clone();
        let parsed = ManifestList::parse_with_version(&current, FormatVersion::V2).unwrap();
        let mut manifests = parsed.entries().to_vec();
        manifests[0].key_metadata = Some(vec![1, 2, 3]);
        let staging = tempfile::TempDir::new().unwrap();
        let output = FileIO::new_with_fs()
            .new_output(staging.path().join("encrypted.avro").to_string_lossy())
            .unwrap()
            .writer()
            .await
            .unwrap();
        let mut writer = ManifestListWriter::v2(output, 41, None, 7);
        writer.add_manifests(manifests.into_iter()).unwrap();
        writer.close().await.unwrap();
        service.objects.lock().unwrap().insert(
            key.to_owned(),
            Bytes::from(std::fs::read(staging.path().join("encrypted.avro")).unwrap()),
        );
    }

    #[tokio::test]
    async fn optional_history_subdeadline_is_not_retained_but_common_cancel_is_hard() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-optional-deadline.example.test:9443").await;
        let runtime = Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            Arc::clone(&runtime) as Arc<dyn RemoteExecutionRuntime>,
            Some(service.client()),
        )
        .expect("construct optional-deadline client");
        let capture_runtime = CaptureRuntime::new(
            "remote-paimon-optional-deadline",
            prisena_capture::CaptureLimits {
                retained_bytes: 64 * 1024 * 1024,
                accounted_high_water_bytes: 64 * 1024 * 1024,
                metadata_source_read_bytes: 64 * 1024 * 1024,
                witnessed_subjects: 2_048,
                provider_paths: 2_048,
                opaque_handles: 2_048,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
        )
        .expect("construct optional-deadline capture runtime");
        let cancellation = RemoteReadCancellation::default();
        let capture = client
            .mounted_scope()
            .begin_paimon_table_capture(
                "remote-table",
                cancellation.clone(),
                capture_runtime,
                prisena_model::OpenBudgetPolicy::default()
                    .paimon
                    .remote_closure,
                15_000,
                10_000,
            )
            .expect("construct optional-deadline table capture");
        let stage = capture
            .begin_optional_closure_stage()
            .expect("begin optional-deadline stage");
        runtime.advance(Duration::from_millis(15_000));
        let deadline = match stage.prepare().await {
            Err(error) => error,
            Ok(_) => panic!("reaching the History subdeadline must be terminal optional capacity"),
        };
        assert_eq!(deadline.code(), RemoteAccessErrorCode::OperationExpired);
        assert_eq!(
            deadline.optional_capacity(),
            Some(PaimonOptionalCapacityFailure {
                source: PaimonOptionalFailureSource::HistorySubdeadline,
                axis: PaimonOptionalCapacityAxis::HistorySubdeadlineMillis,
                attempted: 15_000,
                limit: 15_000,
            })
        );
        assert!(matches!(
            crate::paimon_optional_remote_outcome(deadline),
            crate::PaimonOptionalPrepareOutcome::NotRetained {
                source: crate::PaimonOptionalCapacitySource::HistorySubdeadline,
                ..
            }
        ));

        let canceled = capture
            .begin_optional_closure_stage()
            .expect("required capture continues after optional subdeadline");
        cancellation.cancel();
        let canceled = match canceled.prepare().await {
            Err(error) => error,
            Ok(_) => panic!("common cancellation must remain a hard Open outcome"),
        };
        assert_eq!(canceled.code(), RemoteAccessErrorCode::Canceled);
        assert!(canceled.optional_capacity().is_none());
        assert_eq!(
            crate::paimon_optional_remote_outcome(canceled),
            crate::PaimonOptionalPrepareOutcome::Canceled {
                phase: crate::PaimonOptionalPreparePhase::RemoteClosure,
            }
        );
        assert_eq!(
            crate::paimon_optional_remote_outcome(RemoteAccessError::new(
                RemoteAccessErrorCode::OperationExpired,
            )),
            crate::PaimonOptionalPrepareOutcome::OpenAborted {
                phase: crate::PaimonOptionalPreparePhase::RemoteClosure,
                code: RemoteAccessErrorCode::OperationExpired,
            }
        );
    }

    async fn query_paimon_operator(operator: OpendalOperator) -> usize {
        use paimon::catalog::Identifier;
        use paimon::io::FileIOBuilder;
        use paimon::table::{SchemaManager, SnapshotManager, Table};

        let file_io = FileIOBuilder::new("file")
            .with_fs_operator(operator)
            .build()
            .expect("construct caller-injected Paimon FileIO");
        let location = "file:/".to_owned();
        let snapshot = SnapshotManager::new(file_io.clone(), location.clone())
            .get_latest_snapshot()
            .await
            .expect("read latest Paimon snapshot")
            .expect("fixture has a snapshot");
        let schema = SchemaManager::new(file_io.clone(), location.clone())
            .schema(snapshot.schema_id())
            .await
            .expect("read exact Paimon schema");
        let table = Table::from_resolved_schema(
            file_io,
            Identifier::new("prisena", "data"),
            location,
            schema.as_ref().clone(),
            "main",
        )
        .expect("construct catalog-free Paimon table")
        .copy_with_time_travel(HashMap::from([(
            "scan.snapshot-id".to_owned(),
            snapshot.id().to_string(),
        )]))
        .await
        .expect("pin exact Paimon snapshot");
        let context = datafusion::prelude::SessionContext::new();
        context
            .register_table(
                "data",
                Arc::new(
                    paimon_datafusion::PaimonTableProvider::try_new(table)
                        .expect("construct Paimon provider"),
                ),
            )
            .expect("register Paimon provider");
        context
            .sql("SELECT id, name FROM data ORDER BY id")
            .await
            .expect("plan Paimon query")
            .collect()
            .await
            .expect("execute Paimon query")
            .iter()
            .map(|batch| batch.num_rows())
            .sum()
    }

    #[tokio::test]
    async fn caller_injected_paimon_operator_freezes_one_read_only_object_closure() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-storage.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct Paimon fixture client");
        let capture_runtime = CaptureRuntime::new(
            "remote-paimon-operator-test",
            prisena_capture::CaptureLimits {
                retained_bytes: 64 * 1024 * 1024,
                accounted_high_water_bytes: 64 * 1024 * 1024,
                metadata_source_read_bytes: 64 * 1024 * 1024,
                witnessed_subjects: 2_048,
                provider_paths: 2_048,
                opaque_handles: 2_048,
                deadline_millis: 300_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
        )
        .expect("construct Paimon capture runtime");
        let representation_runtime = capture_runtime.clone();
        let capture = client
            .mounted_scope()
            .begin_paimon_table_capture(
                "remote-table",
                RemoteReadCancellation::default(),
                capture_runtime,
                prisena_model::OpenBudgetPolicy::default()
                    .paimon
                    .remote_closure,
                prisena_model::OpenBudgetPolicy::default()
                    .paimon
                    .history
                    .capture_deadline_millis,
                prisena_model::OpenBudgetPolicy::default()
                    .paimon
                    .history
                    .final_validation_reserve_millis,
            )
            .expect("construct contained Paimon table capture");

        assert_eq!(capture.source_name(), "remote-table");
        assert_eq!(capture.source_path(), "s3://warehouse/tables/remote-table");
        let capture_operator = capture.operator();
        let file_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(capture_operator.clone())
            .build()
            .expect("construct large-metadata FileIO");
        assert_eq!(
            file_io
                .new_input("file:/large-metadata")
                .expect("construct large metadata input")
                .read()
                .await
                .expect("large metadata is assembled from bounded ranges")
                .len(),
            9 * 1024 * 1024
        );
        assert_eq!(query_paimon_operator(capture_operator).await, 5);
        let draining_stage = capture
            .begin_optional_closure_stage()
            .expect("begin drain-tested optional closure transaction");
        assert_eq!(
            capture
                .objects
                .scope
                .admission
                .final_freeze_reservations
                .load(Ordering::Acquire),
            1,
            "the Connection scheduler must keep one final-freeze lane eligible"
        );
        let in_flight = capture
            .objects
            .begin_optional_read(draining_stage.stage_id)
            .expect("admit one optional in-flight read");
        let draining_commit = tokio::spawn(async move { draining_stage.commit().await });
        tokio::task::yield_now().await;
        assert!(
            !draining_commit.is_finished(),
            "optional commit must wait for every admitted source read"
        );
        drop(in_flight);
        draining_commit
            .await
            .expect("drain-tested commit task")
            .expect("drained optional closure commits");
        let committed_optional = capture
            .begin_optional_closure_stage()
            .expect("begin committed optional closure transaction");
        let committed_optional_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(committed_optional.operator())
            .build()
            .expect("construct committed optional FileIO");
        assert!(
            committed_optional_io
                .new_input("file:/optional-history-committed-missing")
                .expect("construct committed optional missing input")
                .read()
                .await
                .is_err()
        );
        assert!(
            !committed_optional_io
                .new_input("file:/snapshot/snapshot-1")
                .expect("construct committed optional historical root")
                .read()
                .await
                .expect("capture committed optional historical root")
                .is_empty()
        );
        let mut representation = representation_runtime
            .begin_optional_section(prisena_capture::OptionalSectionScope::PaimonHistory)
            .expect("begin joint representation transaction");
        representation
            .reserve(prisena_capture::ResourceDelta::default().retained_bytes(1))
            .expect("reserve joint representation");
        let prepared_optional = crate::prepare_paimon_optional_transaction(
            representation,
            prisena_capture::RetainedAudit {
                retained_bytes: 1,
                ..prisena_capture::RetainedAudit::default()
            },
            prisena_model::PaimonResourceVector::default(),
            committed_optional,
        )
        .await
        .expect("prepare joint optional transaction");
        assert!(
            capture
                .objects
                .optional_committed_paths
                .lock()
                .expect("committed-path lock")
                .is_empty(),
            "prepare must retain rollback ownership without publishing paths"
        );
        let optional_account = prepared_optional.commit();
        assert_eq!(optional_account.retained.retained_bytes, 1);
        let prepared_drop = capture
            .begin_optional_closure_stage()
            .expect("begin prepared-drop optional transaction");
        let prepared_drop_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(prepared_drop.operator())
            .build()
            .expect("construct prepared-drop FileIO");
        assert!(
            prepared_drop_io
                .new_input("file:/optional-history-prepared-drop")
                .expect("construct prepared-drop missing input")
                .read()
                .await
                .is_err()
        );
        let prepared_drop = prepared_drop
            .prepare()
            .await
            .expect("prepare rollback-owned optional transaction");
        drop(prepared_drop);
        assert!(
            capture
                .objects
                .captured("optional-history-prepared-drop")
                .expect("inspect rolled-back prepared observation")
                .is_none()
        );

        let joint_drop_stage = capture
            .begin_optional_closure_stage()
            .expect("begin joint-drop remote transaction");
        let joint_drop_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(joint_drop_stage.operator())
            .build()
            .expect("construct joint-drop FileIO");
        assert!(
            joint_drop_io
                .new_input("file:/optional-history-joint-drop")
                .expect("construct joint-drop missing input")
                .read()
                .await
                .is_err()
        );
        let mut joint_drop_representation = representation_runtime
            .begin_optional_section(prisena_capture::OptionalSectionScope::PaimonHistory)
            .expect("begin joint-drop representation");
        joint_drop_representation
            .reserve(prisena_capture::ResourceDelta::default().retained_bytes(2))
            .expect("reserve joint-drop representation");
        let joint_drop = crate::prepare_paimon_optional_transaction(
            joint_drop_representation,
            prisena_capture::RetainedAudit {
                retained_bytes: 1,
                ..prisena_capture::RetainedAudit::default()
            },
            prisena_model::PaimonResourceVector::default(),
            joint_drop_stage,
        )
        .await
        .expect("prepare joint-drop transaction");
        drop(joint_drop);
        assert_eq!(representation_runtime.progress().retained_bytes, 1);
        assert_eq!(representation_runtime.progress().reserved_retained_bytes, 0);
        assert!(
            capture
                .objects
                .captured("optional-history-joint-drop")
                .expect("inspect joint-drop rollback")
                .is_none()
        );

        let representation_failure_stage = capture
            .begin_optional_closure_stage()
            .expect("begin representation-failure remote transaction");
        let representation_failure_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(representation_failure_stage.operator())
            .build()
            .expect("construct representation-failure FileIO");
        assert!(
            representation_failure_io
                .new_input("file:/optional-history-representation-failure")
                .expect("construct representation-failure missing input")
                .read()
                .await
                .is_err()
        );
        let mut representation_failure = representation_runtime
            .begin_optional_section(prisena_capture::OptionalSectionScope::PaimonHistory)
            .expect("begin failing representation");
        representation_failure
            .reserve(prisena_capture::ResourceDelta::default().retained_bytes(1))
            .expect("reserve failing representation");
        let representation_failure = match crate::prepare_paimon_optional_transaction(
            representation_failure,
            prisena_capture::RetainedAudit {
                retained_bytes: 2,
                ..prisena_capture::RetainedAudit::default()
            },
            prisena_model::PaimonResourceVector::default(),
            representation_failure_stage,
        )
        .await
        {
            Err(failure) => failure,
            Ok(_) => panic!("representation over reservation must fail prepare"),
        };
        assert!(matches!(
            representation_failure,
            crate::PaimonOptionalPrepareOutcome::NotRetained {
                phase: crate::PaimonOptionalPreparePhase::Representation,
                ..
            }
        ));
        assert!(
            capture
                .objects
                .captured("optional-history-representation-failure")
                .expect("inspect representation-failure rollback")
                .is_none()
        );

        let remote_failure_stage = capture
            .begin_optional_closure_stage()
            .expect("begin remote-failure transaction");
        let remote_failure_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(remote_failure_stage.operator())
            .build()
            .expect("construct remote-failure FileIO");
        assert!(
            !remote_failure_io
                .new_input("file:/snapshot/EARLIEST")
                .expect("construct remote-failure historical input")
                .read()
                .await
                .expect("capture optional historical input")
                .is_empty()
        );
        service.replace_path_revision("/warehouse/tables/remote-table/snapshot/EARLIEST");
        let mut remote_failure_representation = representation_runtime
            .begin_optional_section(prisena_capture::OptionalSectionScope::PaimonHistory)
            .expect("begin remote-failure representation");
        remote_failure_representation
            .reserve(prisena_capture::ResourceDelta::default().retained_bytes(1))
            .expect("reserve remote-failure representation");
        let remote_failure = match crate::prepare_paimon_optional_transaction(
            remote_failure_representation,
            prisena_capture::RetainedAudit {
                retained_bytes: 1,
                ..prisena_capture::RetainedAudit::default()
            },
            prisena_model::PaimonResourceVector::default(),
            remote_failure_stage,
        )
        .await
        {
            Err(failure) => failure,
            Ok(_) => panic!("drifted remote stage must fail prepare"),
        };
        assert_eq!(
            remote_failure,
            crate::PaimonOptionalPrepareOutcome::Unavailable {
                phase: crate::PaimonOptionalPreparePhase::RemoteClosure,
                code: RemoteAccessErrorCode::ObjectChanged,
            }
        );
        assert_eq!(representation_runtime.progress().retained_bytes, 1);
        assert_eq!(representation_runtime.progress().reserved_retained_bytes, 0);

        service.replace_path_revision("/warehouse/tables/remote-table/snapshot/snapshot-1");
        let requests_before_optional = service.requests().len();
        {
            let optional = capture
                .begin_optional_closure_stage()
                .expect("begin optional closure transaction");
            let optional_io = paimon::io::FileIOBuilder::new("file")
                .with_fs_operator(optional.operator())
                .build()
                .expect("construct optional FileIO");
            assert!(
                optional_io
                    .new_input("file:/optional-history-missing")
                    .expect("construct optional missing input")
                    .read()
                    .await
                    .is_err()
            );
            // Drop is the transactional rollback. The shared request ledger is
            // deliberately monotonic and is asserted below.
        }
        assert!(service.requests().len() > requests_before_optional);
        let open_summary = capture.successful_summary();
        assert_eq!(
            open_summary.operation,
            RemoteReadSummaryOperation::PaimonOpen
        );
        let closure = capture
            .freeze()
            .await
            .expect("validate and freeze exact Paimon object revisions");
        assert_eq!(
            closure.optional_discarded(),
            Some(RemoteAccessErrorCode::ObjectChanged),
            "one changed member terminally discards the complete optional section"
        );
        assert_eq!(
            closure
                .objects
                .scope
                .admission
                .final_freeze_reservations
                .load(Ordering::Acquire),
            0,
            "required freeze releases its scheduler priority reservation"
        );
        let retained = closure
            .retained_audit()
            .expect("audit the complete frozen closure");
        assert_eq!(retained.positive_object_revisions, 12);
        assert!(
            retained.negative_absence_observations > 0,
            "the exact closure must retain the dependency's negative root observations"
        );
        assert_eq!(
            retained.members,
            retained.positive_object_revisions + retained.negative_absence_observations,
        );
        assert!(retained.retained_bytes > 0);
        assert!(
            closure
                .objects
                .frozen_objects()
                .expect("inspect discarded committed optional closure")
                .get("optional-history-committed-missing")
                .is_none(),
            "a failed optional section publishes neither stable nor changed members"
        );
        assert!(
            closure
                .objects
                .frozen_objects()
                .expect("inspect discarded historical root")
                .get("snapshot/snapshot-1")
                .is_none()
        );
        assert!(
            closure
                .objects
                .frozen_objects()
                .expect("inspect frozen test closure")
                .get("optional-history-missing")
                .is_none(),
            "discarded optional closure observations must not publish"
        );
        let source = closure
            .source_access_projection("main@snapshot-2·schema-0".to_owned())
            .expect("project one composite table Revision");
        assert_eq!(
            source.guard_strength,
            ObjectRevisionGuarantee::VersionQualified
        );
        assert!(source.revision_fingerprint.starts_with("version·"));
        assert!(!source.revision_fingerprint.contains("fixture-version"));

        assert_eq!(
            query_paimon_operator(
                closure
                    .operator(RemoteReadPurpose::Query)
                    .expect("construct fresh Query operator"),
            )
            .await,
            5
        );
        let file_io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(
                closure
                    .operator(RemoteReadPurpose::LiveRead)
                    .expect("construct fresh Live Read operator"),
            )
            .build()
            .expect("construct frozen Paimon FileIO");
        assert!(
            file_io
                .new_input("file:/not-in-open-closure")
                .expect("construct unknown input handle")
                .read()
                .await
                .is_err(),
            "an unknown post-Open object must fail before network dispatch"
        );
        assert!(
            file_io
                .new_output("file:/forbidden")
                .expect("construct output handle")
                .write(Bytes::from_static(b"forbidden"))
                .await
                .is_err(),
            "the injected FileIO must remain operationally read-only"
        );
        assert!(
            file_io.new_input("s3://other-bucket/escape").is_err(),
            "a scheme-qualified path must not reach the contained operator"
        );
        let requests = service.requests();
        assert!(
            requests
                .iter()
                .filter(|(method, path, range)| {
                    method == Method::GET && path.ends_with("/large-metadata") && range.is_some()
                })
                .count()
                > 1,
            "metadata above one transport range is never fetched as a full body"
        );
        assert!(requests.iter().any(|(method, path, range)| {
            method == Method::GET && path.ends_with(".parquet") && range.is_some()
        }));
        assert!(
            requests
                .iter()
                .all(|(_, path, _)| { path.starts_with("/warehouse/tables/remote-table/") })
        );
    }

    #[test]
    fn frozen_paimon_closure_rejects_the_negative_member_limit_plus_one() {
        let mut budget = prisena_model::OpenBudgetPolicy::default()
            .paimon
            .remote_closure;
        budget.positive_object_revisions = 8;
        budget.negative_observations = 2;
        budget.closure_members = 8;
        let error = validate_closure_audit(
            PaimonClosureRetainedAudit {
                positive_object_revisions: 0,
                negative_absence_observations: 3,
                members: 3,
                retained_bytes: 1,
            },
            &budget,
        )
        .expect_err("negative closure limit +1 must fail");
        assert_eq!(error.code(), RemoteAccessErrorCode::RetainedClosureLimit);
        assert_eq!(
            error.optional_capacity(),
            Some(PaimonOptionalCapacityFailure {
                source: PaimonOptionalFailureSource::RetainedClosure,
                axis: PaimonOptionalCapacityAxis::NegativeAbsenceObservations,
                attempted: 3,
                limit: 2,
            })
        );
    }

    #[tokio::test]
    async fn optional_closure_overflow_rolls_back_without_rolling_back_its_remote_ledger() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-optional-limit.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new([])),
            Some(service.client()),
        )
        .expect("construct optional-limit client");
        let policy = prisena_model::OpenBudgetPolicy::default();
        let capture_runtime = CaptureRuntime::new_with_paimon(
            policy.policy_version.clone(),
            prisena_capture::CaptureLimits {
                retained_bytes: policy.common.session_retained_bytes,
                accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
                metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
                witnessed_subjects: policy.common.witnessed_subjects,
                provider_paths: policy.common.provider_paths,
                opaque_handles: policy.common.opaque_handles,
                deadline_millis: policy.common.deadline_millis,
                max_blocking_tasks: policy.common.max_blocking_tasks,
                max_open_subjects: policy.common.max_open_subjects,
            },
            prisena_capture::PaimonCaptureLimits::from_open_policy(&policy),
        )
        .expect("construct optional-limit capture runtime");
        let mut closure_budget = policy.paimon.remote_closure.clone();
        closure_budget.negative_observations = 0;
        let capture = client
            .mounted_scope()
            .begin_paimon_table_capture(
                "remote-table",
                RemoteReadCancellation::default(),
                capture_runtime,
                closure_budget,
                policy.paimon.history.capture_deadline_millis,
                policy.paimon.history.final_validation_reserve_millis,
            )
            .expect("construct optional-limit table capture");
        let stage = capture
            .begin_optional_closure_stage()
            .expect("begin optional-limit stage");
        let io = paimon::io::FileIOBuilder::new("file")
            .with_fs_operator(stage.operator())
            .build()
            .expect("construct optional-limit FileIO");
        assert!(
            io.new_input("file:/optional-overflow-missing")
                .expect("construct optional overflow input")
                .read()
                .await
                .is_err()
        );
        let error = stage
            .commit()
            .await
            .expect_err("negative limit overflow must discard the optional stage");
        assert_eq!(error.code(), RemoteAccessErrorCode::RetainedClosureLimit);
        assert!(matches!(
            crate::paimon_optional_remote_outcome(error),
            crate::PaimonOptionalPrepareOutcome::NotRetained {
                source: crate::PaimonOptionalCapacitySource::RetainedClosure,
                axis: crate::PaimonOptionalPrepareCapacityAxis::Remote(
                    PaimonOptionalCapacityAxis::NegativeAbsenceObservations
                ),
                attempted: 1,
                limit: 0,
                ..
            }
        ));
        assert!(matches!(
            &*capture.objects.state.lock().expect("capture state lock"),
            PaimonTableObjectState::Capturing(objects) if objects.is_empty()
        ));
        assert!(
            capture
                .objects
                .optional_stages
                .lock()
                .expect("optional stage lock")
                .is_empty()
        );
        assert!(capture.successful_summary().logical_requests > 0);
    }

    #[tokio::test]
    async fn remote_paimon_session_reuses_structure_preview_and_query_seams() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, mut leases) =
            test_access_leases("http://paimon-session.example.test:9443", 2).await;
        // One for this Session's client, one for the member Open: the prepared
        // seam resolves a member's own Credential Generation at dispatch rather
        // than reusing the parent's retained closure, which is what lets a
        // queued member outlive the Session it was minted from.
        let member_lease = leases.pop().expect("a lease for the member Open");
        let lease = leases.pop().expect("a lease for the parent Session");
        register_test_lease_transport(
            &ConnectionEndpoint::Custom {
                base_url: "http://paimon-session.example.test:9443".to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            Arc::new(DeterministicRemoteRuntime::new([])),
            service.client(),
        );
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct remote Paimon Session client");
        let state = crate::Workbench::default();
        let overview = crate::open_remote_paimon_table_with_scope(
            &state,
            client.mounted_scope(),
            "remote-table".to_owned(),
        )
        .await
        .expect("publish one remote Paimon Session");
        let overview_json = serde_json::to_value(&overview).expect("serialize remote Overview");
        assert_eq!(overview_json["targetKind"], "paimonTable");
        assert_eq!(
            overview_json["sourcePath"],
            "s3://warehouse/tables/remote-table"
        );
        assert_eq!(overview_json["sourceAccess"]["kind"], "remote");
        assert_eq!(
            overview_json["remoteReadSummary"]["operation"],
            "paimonOpen"
        );

        let session = crate::paimon_session(&state, overview.session_id())
            .await
            .expect("resolve remote Paimon Session");
        let manifests = serde_json::to_value(session.manifests_page(0, 500))
            .expect("serialize remote manifests");
        let mut file_reference = None;
        for manifest in manifests["items"]
            .as_array()
            .expect("manifest items are an array")
        {
            let Some(reference) = manifest["reference"].as_str() else {
                continue;
            };
            let entries = serde_json::to_value(
                session
                    .manifest_entries_page(reference, 0, 500)
                    .expect("page remote manifest entries"),
            )
            .expect("serialize remote entries");
            file_reference = entries["items"].as_array().and_then(|items| {
                items.iter().find_map(|entry| {
                    entry["drillIn"]["fileReference"]
                        .as_str()
                        .map(str::to_owned)
                })
            });
            if file_reference.is_some() {
                break;
            }
        }
        let file_reference = file_reference.expect("remote active Parquet child has a reference");
        let preview = crate::preview_parquet_data(
            &state,
            overview.session_id().to_owned(),
            Some(file_reference.clone()),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            5,
        )
        .await
        .expect("preview remote Paimon child through guarded ranges");
        let preview = serde_json::to_value(preview).expect("serialize remote child Preview");
        assert_eq!(preview["remoteReadSummary"]["operation"], "liveRead");
        let physical = crate::preview_paimon_file_rows(
            &state,
            overview.session_id().to_owned(),
            file_reference.clone(),
            0,
            5,
        )
        .await
        .expect("Paimon-specific Preview uses the same guarded reader");
        let physical = serde_json::to_value(physical).expect("serialize Physical File Rows");
        assert_eq!(physical["semantics"], "physicalFileRows");
        assert_eq!(physical["remoteReadSummary"]["operation"], "liveRead");

        let child = crate::member_open::open_member_as_target_for_test(
            &state,
            overview.session_id(),
            &file_reference,
            Some(member_lease),
        )
        .await
        .expect("open the exact closure member as an independent Parquet Session");
        let child_json = serde_json::to_value(&child).expect("serialize child Overview");
        assert_eq!(child_json["targetKind"], "parquetFile");
        assert_eq!(child_json["sourceAccess"]["kind"], "remote");
        assert!(child.source_path().contains("/remote-table/bucket-0/"));

        let query = crate::run_query(
            &state,
            overview.session_id(),
            "SELECT COUNT(*) AS row_count FROM data".to_owned(),
            5,
        )
        .await
        .expect("query remote Paimon through a fresh closure operator");
        let query = serde_json::to_value(query).expect("serialize remote Paimon Query");
        assert_eq!(query["status"], "completed");
        assert_eq!(query["rows"][0][0], "5");
        assert_eq!(query["remoteReadSummary"]["operation"], "query");

        service.replace_all_revisions();
        let error = match crate::run_query_with_typed_error(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_owned(),
            5,
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("a replaced object closure cannot publish another Run"),
        };
        let error = serde_json::to_value(error).expect("serialize typed replacement failure");
        assert_eq!(error["code"], "objectChanged");
        assert_eq!(error["availabilityEffect"], "sessionLiveReadsUnavailable");
        assert_eq!(error["nextAction"], "openLatestRevision");
    }

    #[tokio::test]
    async fn remote_paimon_local_sql_matches_reference_rows_through_guarded_http() {
        for fixture in paimon_query_cases::paimon_query_fixtures() {
            let service = PaimonFixtureHttpService::from_checked_in_fixture(fixture.name);
            let (_directory, lease) =
                test_access_lease("http://paimon-query.example.test:9443").await;
            let client = S3ConnectionClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                Arc::new(DeterministicRemoteRuntime::new([])),
                Some(service.client()),
            )
            .expect("construct isolated remote Paimon client");
            let workbench = crate::Workbench::default();
            let overview = crate::open_remote_paimon_table_with_scope(
                &workbench,
                client.mounted_scope(),
                "remote-table".to_owned(),
            )
            .await
            .unwrap_or_else(|error| panic!("open {}: {error}", fixture.name));
            let overview_json = serde_json::to_value(&overview).unwrap();
            let mut run_ids = BTreeSet::new();
            purge_query_fixture_cache(&client);
            let runs_before = workbench.run_sequence.load(Ordering::Relaxed);
            let preview = crate::preview_paimon_rows_with_typed_error(
                &workbench,
                overview.session_id().to_owned(),
                crate::PaimonPreviewScope::Table,
                0,
                100,
            )
            .await
            .unwrap_or_else(|error| panic!("{} logical Preview: {error}", fixture.name));
            let preview = serde_json::to_value(preview).unwrap();
            fixture.assert_preview(&preview);
            if fixture.name == "partitioned_buckets" {
                let mut pages = Vec::new();
                for kind in [
                    prisena_paimon::PaimonAccountPageKind::Partitions,
                    prisena_paimon::PaimonAccountPageKind::BucketCoordinates,
                ] {
                    let page = crate::get_paimon_account_page(
                        &workbench,
                        overview.session_id().to_owned(),
                        prisena_paimon::PaimonAccountPageRequest {
                            kind,
                            parent: None,
                            offset: 0,
                            limit: 100,
                        },
                    )
                    .await
                    .unwrap();
                    pages.push(serde_json::to_value(page).unwrap());
                }
                for (scope, mut expected) in fixture.layout_previews(&pages[0], &pages[1]) {
                    let preview = crate::preview_paimon_rows_with_typed_error(
                        &workbench,
                        overview.session_id().to_owned(),
                        serde_json::from_value(scope).unwrap(),
                        0,
                        100,
                    )
                    .await
                    .unwrap();
                    let preview = serde_json::to_value(preview).unwrap();
                    let mut rows = preview["rows"].as_array().unwrap().clone();
                    rows.sort_by_key(serde_json::Value::to_string);
                    expected.sort_by_key(serde_json::Value::to_string);
                    assert_eq!(rows, expected, "exact remote layout population");
                }
            }
            let next = crate::preview_paimon_rows_with_typed_error(
                &workbench,
                overview.session_id().to_owned(),
                crate::PaimonPreviewScope::Table,
                1,
                1,
            )
            .await
            .unwrap();
            let next = serde_json::to_value(next).unwrap();
            assert_eq!(next["rows"][0], preview["rows"][1]);
            assert_eq!(next["totalIsExact"], false);
            assert_eq!(workbench.run_sequence.load(Ordering::Relaxed), runs_before);
            let query_start = service.requests().len();
            for case in &fixture.cases {
                // Small fixtures can fit in Open's cache. A cold query proves
                // the provider actually reads remote data, not just metadata
                // counts or bytes retained while opening the table.
                purge_query_fixture_cache(&client);
                let query = crate::run_query_with_typed_error(
                    &workbench,
                    overview.session_id(),
                    case.sql.to_owned(),
                    case.preview_rows,
                )
                .await
                .unwrap_or_else(|error| panic!("{} / {}: {error}", fixture.name, case.label));
                assert!(run_ids.insert(query.run_id.clone()));
                case.assert_run(&serde_json::to_value(query).unwrap(), &overview_json);
            }
            let requests = service.requests();
            let query_requests = &requests[query_start..];
            assert!(query_requests.iter().all(|(method, path, _)| {
                (*method == Method::GET || *method == Method::HEAD)
                    && path.starts_with("/warehouse/tables/remote-table/")
            }));
            let data_path = query_requests
                .iter()
                .find(|(method, path, range)| {
                    *method == Method::GET && path.contains("/bucket-") && range.is_some()
                })
                .map(|(_, path, _)| path.clone())
                .unwrap_or_else(|| panic!("{} must fetch remote data ranges", fixture.name));

            for sql in paimon_query_cases::REJECTED_SQL {
                let failure = crate::run_query_with_typed_error(
                    &workbench,
                    overview.session_id(),
                    sql.to_owned(),
                    5,
                )
                .await;
                let Err(failure) = failure else {
                    panic!("write SQL must not publish a successful Run");
                };
                let failure = serde_json::to_value(failure).unwrap();
                assert_eq!(failure["operation"], "query");
                assert_eq!(failure["remoteReadSummary"]["outcome"], "failed");
            }
            assert!(
                service
                    .requests()
                    .iter()
                    .all(|(method, _, _)| { *method == Method::GET || *method == Method::HEAD })
            );
            let first_case = &fixture.cases[0];
            let after_rejected_write = crate::run_query(
                &workbench,
                overview.session_id(),
                first_case.sql.to_owned(),
                first_case.preview_rows,
            )
            .await
            .expect("rejected SQL must leave the Session queryable and rows unchanged");
            first_case.assert_run(
                &serde_json::to_value(after_rejected_write).unwrap(),
                &overview_json,
            );

            service.replace_path_revision(&data_path);
            let preview_failure = crate::preview_paimon_rows_with_typed_error(
                &workbench,
                overview.session_id().to_owned(),
                crate::PaimonPreviewScope::Table,
                0,
                100,
            )
            .await
            .expect_err("a changed object cannot publish a remote logical Preview");
            let preview_failure = serde_json::to_value(preview_failure).unwrap();
            assert_eq!(preview_failure["code"], "objectChanged");
            assert_eq!(preview_failure["operation"], "preview");
            assert_eq!(preview_failure["remoteReadSummary"]["outcome"], "failed");
            let failure = crate::run_query_with_typed_error(
                &workbench,
                overview.session_id(),
                first_case.sql.to_owned(),
                first_case.preview_rows,
            )
            .await;
            let Err(failure) = failure else {
                panic!("changed data must not publish a successful Run");
            };
            let failure = serde_json::to_value(failure).unwrap();
            assert_eq!(failure["code"], "objectChanged", "{}", fixture.name);
            assert_eq!(failure["nextAction"], "openLatestRevision");
            let requests_before_structure = service.requests().len();
            crate::get_paimon_manifests(&workbench, overview.session_id().to_owned(), 0, 100)
                .await
                .expect("retained structure remains available after data changes");
            assert_eq!(service.requests().len(), requests_before_structure);
        }
    }

    #[tokio::test]
    async fn remote_paimon_logical_preview_reads_rows_without_a_run() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-logical-preview.example.test:9443").await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new([])),
            Some(service.client()),
        )
        .unwrap();
        let workbench = crate::Workbench::default();
        let overview = crate::open_remote_paimon_table_with_scope(
            &workbench,
            client.mounted_scope(),
            "remote-table".to_owned(),
        )
        .await
        .unwrap();
        let runs_before = workbench.run_sequence.load(Ordering::Relaxed);
        let preview = crate::preview_paimon_rows(
            &workbench,
            overview.session_id().to_owned(),
            crate::PaimonPreviewScope::Table,
            0,
            100,
        )
        .await
        .unwrap_or_else(|error| panic!("remote table logical Preview failed: {error}"));
        let preview = serde_json::to_value(preview).unwrap();
        let mut rows = preview["rows"].as_array().unwrap().clone();
        rows.sort_by_key(serde_json::Value::to_string);
        assert_eq!(
            rows,
            serde_json::json!([["1", "a"], ["2", "b"], ["3", "c"], ["4", "d"], ["5", "e"]])
                .as_array()
                .unwrap()
                .clone()
        );
        assert_eq!(preview["total"], 5);
        assert_eq!(workbench.run_sequence.load(Ordering::Relaxed), runs_before);
    }

    #[tokio::test]
    async fn remote_paimon_logical_preview_budget_is_typed_without_poisoning_query() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-preview-budget.example.test:9443").await;
        let mut policy = RemoteReadBudgetPolicy::default();
        policy.operations.live_read.logical_requests = 1;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            policy,
            Arc::new(DeterministicRemoteRuntime::new([])),
            Some(service.client()),
        )
        .unwrap();
        let workbench = crate::Workbench::default();
        let overview = crate::open_remote_paimon_table_with_scope(
            &workbench,
            client.mounted_scope(),
            "remote-table".to_owned(),
        )
        .await
        .unwrap();
        let error = crate::preview_paimon_rows_with_typed_error(
            &workbench,
            overview.session_id().to_owned(),
            crate::PaimonPreviewScope::Table,
            0,
            100,
        )
        .await
        .expect_err("Preview must use its Live Read budget");
        let error = serde_json::to_value(error).unwrap();
        assert_eq!(error["operation"], "preview");
        assert_eq!(error["code"], "remoteRequestBudgetExceeded");
        assert_eq!(error["availabilityEffect"], "none");
        assert_eq!(error["nextAction"], "retrySameRevision");
        assert_eq!(error["remoteReadSummary"]["operation"], "liveRead");
        assert_eq!(
            error["remoteReadSummary"]["limitingAxis"],
            "logicalRequests"
        );
        assert_eq!(workbench.run_sequence.load(Ordering::Relaxed), 0);
        let query = crate::run_query(
            &workbench,
            overview.session_id(),
            "SELECT id, name FROM data ORDER BY id".to_owned(),
            100,
        )
        .await
        .expect("an exhausted Preview budget must not disable the bound Query");
        assert_eq!(query.total_rows, 5);
    }

    async fn hudi_scopes(
        endpoint: &str,
        service: &HudiFixtureHttpService,
        count: usize,
    ) -> (tempfile::TempDir, Vec<S3ObjectScope>) {
        let (directory, leases) = test_access_leases(endpoint, count).await;
        let scopes = leases
            .into_iter()
            .map(|lease| {
                S3ConnectionClient::from_lease_with_runtime_and_http(
                    lease,
                    RemoteReadBudgetPolicy::default(),
                    Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                        Duration::ZERO,
                        32,
                    ))),
                    Some(service.client()),
                )
                .unwrap()
                .mounted_scope()
            })
            .collect();
        (directory, scopes)
    }

    /// One spare lease beyond the scopes asked for.
    ///
    /// A member Open resolves its own Credential Generation at dispatch rather
    /// than reusing the parent Session's retained closure, so a test that opens
    /// a member needs a lease of its own. `AccessLease` is deliberately not
    /// `Clone`, so the spare is held back before the rest become scopes.
    async fn delta_scopes_with_member_lease(
        endpoint: &str,
        service: &HudiFixtureHttpService,
        count: usize,
    ) -> (tempfile::TempDir, Vec<S3ObjectScope>, AccessLease) {
        let (directory, mut leases) = test_access_leases(endpoint, count + 1).await;
        register_fixture_transport(endpoint, service);
        let member_lease = leases.pop().expect("a spare member lease");
        (
            directory,
            delta_scopes_from_leases(service, leases),
            member_lease,
        )
    }

    async fn delta_scopes(
        endpoint: &str,
        service: &HudiFixtureHttpService,
        count: usize,
    ) -> (tempfile::TempDir, Vec<S3ObjectScope>) {
        let (directory, leases) = test_access_leases(endpoint, count).await;
        register_fixture_transport(endpoint, service);
        (directory, delta_scopes_from_leases(service, leases))
    }

    fn delta_scopes_from_leases(
        service: &HudiFixtureHttpService,
        leases: Vec<AccessLease>,
    ) -> Vec<S3ObjectScope> {
        leases
            .into_iter()
            .map(|lease| {
                S3ConnectionClient::from_lease_with_runtime_and_http(
                    lease,
                    RemoteReadBudgetPolicy::default(),
                    Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                        Duration::ZERO,
                        64,
                    ))),
                    Some(service.client()),
                )
                .unwrap()
                .mounted_scope()
            })
            .collect()
    }

    #[tokio::test]
    async fn remote_delta_dv_uses_fresh_query_latest_and_physical_child_seams() {
        let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        let (_directory, mut scopes, member_lease) =
            delta_scopes_with_member_lease("http://delta-dv.example.test:9443", &service, 4).await;
        let open_scope = scopes.remove(0);
        let query_scope = scopes.remove(0);
        let latest_scope = scopes.remove(0);
        let historical_scope = scopes.remove(0);
        let state = crate::Workbench::default();
        let overview = crate::open_remote_delta_table_with_scope(
            &state,
            open_scope,
            "remote-table".to_owned(),
        )
        .await
        .expect("remote Delta Open");
        let overview_json = serde_json::to_value(&overview).unwrap();
        assert_eq!(overview_json["targetKind"], "deltaTable");
        assert_eq!(overview_json["sourceAccess"]["kind"], "remote");
        assert_eq!(overview_json["remoteReadSummary"]["operation"], "deltaOpen");
        assert_eq!(overview_json["boundVersion"]["version"], "1");

        let root = crate::get_delta_revision_account(&state, overview.session_id().to_owned())
            .await
            .unwrap();
        let page = crate::get_delta_account_page(
            &state,
            overview.session_id().to_owned(),
            crate::delta_table::DeltaAccountPageRequest {
                parent_ref: root.sections.active_files,
                cursor: None,
                offset: None,
                limit: 10,
            },
        )
        .await
        .unwrap();
        let prisena_delta::DeltaPageItem::ActiveFile(member) = &page.items[0] else {
            panic!("active Delta file")
        };
        let preview = crate::preview_parquet_data(
            &state,
            overview.session_id().to_owned(),
            Some(member.file_reference.clone()),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            3,
        )
        .await
        .expect("remote Delta physical Preview");
        assert_eq!(
            serde_json::to_value(preview).unwrap()["remoteReadSummary"]["operation"],
            "liveRead"
        );
        let child = crate::member_open::open_member_as_target_for_test(
            &state,
            overview.session_id(),
            &member.file_reference,
            Some(member_lease),
        )
        .await
        .expect("remote Delta independent member Target");
        assert_eq!(
            serde_json::to_value(child).unwrap()["sourceAccess"]["kind"],
            "remote"
        );

        let run = crate::run_remote_delta_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT CAST(SUM(value) AS BIGINT) FROM data".to_owned(),
            10,
            query_scope,
        )
        .await
        .expect("fresh-generation remote Delta Query");
        let run = serde_json::to_value(run).unwrap();
        assert_eq!(run["targetBinding"]["targetKind"], "deltaTable");
        assert_eq!(run["remoteReadSummary"]["operation"], "query");
        assert_eq!(run["rows"], serde_json::json!([["36"]]));

        let latest =
            crate::open_latest_remote_delta_with_scope(&state, overview.session_id(), latest_scope)
                .await
                .expect("fresh-generation remote Delta Open Latest");
        assert_eq!(latest.source_revision(), overview.source_revision());

        let (_other_directory, mut other_scopes) =
            delta_scopes("http://delta-other-binding.example.test:9443", &service, 1).await;
        assert!(
            crate::run_remote_delta_query_with_scope(
                &state,
                overview.session_id(),
                "SELECT COUNT(*) FROM data".to_owned(),
                5,
                other_scopes.remove(0),
            )
            .await
            .is_err(),
            "an unrelated Connection/Mount binding cannot be adopted"
        );

        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Delta(session) = session else {
            unreachable!()
        };
        let crate::DeltaSessionSource::Remote {
            closure,
            cancellation,
            ..
        } = &session.source
        else {
            unreachable!()
        };
        let closure_audit = closure.retained_audit().unwrap();
        assert!(closure_audit.negative_absence_observations >= 1);
        let (store, operation) = closure
            .object_store_with_scope(&historical_scope, RemoteReadPurpose::Query, None)
            .await
            .unwrap();
        assert!(
            object_store::ObjectStore::put_opts(
                store.as_ref(),
                &ObjectPath::from("table/forbidden"),
                Bytes::from_static(b"write").into(),
                object_store::PutOptions::default(),
            )
            .await
            .is_err(),
            "the Delta adapter remains read-only"
        );
        let mut exact = prisena_delta::DeltaExactObjectStoreOpen::new(
            store,
            url::Url::parse("memory:///table").unwrap(),
            ObjectPath::from("table"),
            0,
        );
        exact.limits = session.open_limits;
        let historical = prisena_delta::open_exact_object_store(exact)
            .await
            .expect("historical exact Delta Version");
        let provider = historical.provider().await.unwrap();
        let context = datafusion::prelude::SessionContext::new();
        context.register_table("data", provider).unwrap();
        let rows = context
            .sql("SELECT CAST(SUM(value) AS BIGINT) FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            rows[0]
                .column(0)
                .as_any()
                .downcast_ref::<arrow_array::Int64Array>()
                .unwrap()
                .value(0),
            45
        );
        historical.validate_provider_inventory().await.unwrap();
        closure.validate_with_operation(&operation).await.unwrap();
        assert!(crate::close_inspection_session(&state, overview.session_id()).await);
        assert!(cancellation.is_canceled());
    }

    #[tokio::test]
    async fn remote_delta_rejects_changed_missing_late_endpoint_stop_and_revocation() {
        for (ordinal, mutation) in [
            "change-data",
            "missing-data",
            "change-dv",
            "missing-dv",
            "late-log",
            "stop",
            "revoke",
        ]
        .into_iter()
        .enumerate()
        {
            let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
            let endpoint = format!("http://delta-failure-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = delta_scopes(&endpoint, &service, 2).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_delta_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table".to_owned(),
            )
            .await
            .expect("remote Delta Open before mutation");
            let query_scope = scopes.remove(0);
            match mutation {
                "change-data" => service.replace_matching(".snappy.parquet"),
                "missing-data" => service.remove_matching(".snappy.parquet"),
                "change-dv" => service.replace_matching("deletion_vector_"),
                "missing-dv" => service.remove_matching("deletion_vector_"),
                "late-log" => service.add_delta_commit(2),
                "stop" => service.stopped.store(true, Ordering::Release),
                "revoke" => assert!(query_scope.revoke_for_test()),
                _ => unreachable!(),
            }
            let error = match crate::run_remote_delta_query_with_scope(
                &state,
                overview.session_id(),
                "SELECT COUNT(*) FROM data".to_owned(),
                5,
                query_scope,
            )
            .await
            {
                Err(error) => error,
                Ok(_) => panic!("{mutation} must fail closed"),
            };
            let error = serde_json::to_value(error).unwrap();
            assert!(error["code"].as_str().is_some(), "{mutation}: {error}");
            crate::get_delta_revision_account(&state, overview.session_id().to_owned())
                .await
                .expect("retained Delta Structure survives Live source failure");
        }
    }

    #[tokio::test]
    async fn remote_delta_external_reference_publishes_no_session() {
        let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        service.make_delta_dv_external();
        let (_directory, mut scopes) =
            delta_scopes("http://delta-external.example.test:9443", &service, 1).await;
        let state = crate::Workbench::default();
        assert!(
            crate::open_remote_delta_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table".to_owned(),
            )
            .await
            .is_err()
        );
        assert!(state.sessions.read().await.is_empty());
        assert!(state.session_accounts.read().await.is_empty());
    }

    #[tokio::test]
    async fn remote_delta_name_mapping_checkpoint_sidecar_and_cdf_matrix() {
        let mapping = HudiFixtureHttpService::from_delta_fixture("table_with_column_mapping");
        let (_mapping_directory, mut mapping_scopes) =
            delta_scopes("http://delta-mapping.example.test:9443", &mapping, 2).await;
        let state = crate::Workbench::default();
        let overview = crate::open_remote_delta_table_with_scope(
            &state,
            mapping_scopes.remove(0),
            "remote-table".to_owned(),
        )
        .await
        .expect("remote column-mapped Delta Open");
        let run = crate::run_remote_delta_query_with_scope(
            &state,
            overview.session_id(),
            r#"SELECT CAST(SUM(LENGTH("Super Name")) AS BIGINT)
               FROM data WHERE "Company Very Short" = 'BME'"#
                .to_owned(),
            10,
            mapping_scopes.remove(0),
        )
        .await
        .expect("remote column-mapped Delta Query");
        assert_eq!(
            serde_json::to_value(run).unwrap()["rows"],
            serde_json::json!([["12"]])
        );

        let checkpoint = HudiFixtureHttpService::from_delta_fixture("simple_table_with_checkpoint");
        checkpoint.add_delta_sidecar();
        let (_checkpoint_directory, mut checkpoint_scopes) =
            delta_scopes("http://delta-checkpoint.example.test:9443", &checkpoint, 2).await;
        let checkpoint_state = crate::Workbench::default();
        let checkpoint_overview = crate::open_remote_delta_table_with_scope(
            &checkpoint_state,
            checkpoint_scopes.remove(0),
            "remote-table".to_owned(),
        )
        .await
        .expect("remote checkpoint Delta Open");
        let root = crate::get_delta_revision_account(
            &checkpoint_state,
            checkpoint_overview.session_id().to_owned(),
        )
        .await
        .unwrap();
        assert_eq!(root.bound_version.version.as_str(), "10");
        let artifacts = crate::get_delta_account_page(
            &checkpoint_state,
            checkpoint_overview.session_id().to_owned(),
            crate::delta_table::DeltaAccountPageRequest {
                parent_ref: root.sections.log_artifacts,
                cursor: None,
                offset: None,
                limit: 500,
            },
        )
        .await
        .unwrap();
        assert!(artifacts.items.iter().any(|item| matches!(
            item,
            prisena_delta::DeltaPageItem::LogArtifact(artifact)
                if artifact.path == "_delta_log/_sidecars/retained.bin"
        )));
        let run = crate::run_remote_delta_query_with_scope(
            &checkpoint_state,
            checkpoint_overview.session_id(),
            "SELECT COUNT(*) FROM data".to_owned(),
            20,
            checkpoint_scopes.remove(0),
        )
        .await
        .expect("remote checkpoint Delta Query");
        assert_eq!(
            serde_json::to_value(run).unwrap()["rows"],
            serde_json::json!([["11"]])
        );

        let cdf = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        cdf.add_delta_cdf();
        let (_cdf_directory, mut cdf_scopes) =
            delta_scopes("http://delta-cdf.example.test:9443", &cdf, 1).await;
        let cdf_state = crate::Workbench::default();
        let cdf_overview = crate::open_remote_delta_table_with_scope(
            &cdf_state,
            cdf_scopes.remove(0),
            "remote-table".to_owned(),
        )
        .await
        .expect("remote CDF Delta Open");
        let session = crate::inspection_session(&cdf_state, cdf_overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Delta(session) = session else {
            unreachable!()
        };
        assert!(session.parquet_children.len() >= 2);
        assert_eq!(session.overview.format.bound_version.version.as_str(), "2");
    }

    #[tokio::test]
    async fn remote_delta_cancellation_drains_without_publication() {
        let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        let (_directory, mut scopes) =
            delta_scopes("http://delta-cancel.example.test:9443", &service, 1).await;
        let state = crate::Workbench::default();
        let policy = state.open_budget_policy().await;
        let attempt =
            crate::begin_delta_open_attempt(&state, "remote-delta-canceled".to_owned(), policy)
                .await
                .unwrap();
        attempt.runtime.request_cancel();
        let result =
            crate::stage_remote_delta_session_with_typed_error(crate::RemoteDeltaStageRequest {
                scope: scopes.remove(0),
                table_relative_prefix: "remote-table".to_owned(),
                session_number: 1,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "canceled".to_owned(),
            })
            .await;
        let error = match result {
            Err(error) => serde_json::to_value(error).unwrap(),
            Ok(_) => panic!("canceled Delta Open must not stage a Session"),
        };
        assert_eq!(error["code"], "canceled");
        assert_eq!(error["operation"], "open");
        let drained = attempt.runtime.cancel_and_drain().await;
        assert_eq!(drained.outstanding_reservations, 0);
        assert_eq!(drained.open_subjects, 0);
    }

    #[tokio::test]
    async fn remote_iceberg_v2_closes_deletes_and_uses_fresh_query_and_latest_generations() {
        let service = iceberg_fixture_service().await;
        let (_directory, mut scopes, member_lease) =
            iceberg_scopes_with_member_lease("http://iceberg-v2.example.test:9443", &service, 3)
                .await;
        let open_scope = scopes.remove(0);
        let query_scope = scopes.remove(0);
        let latest_scope = scopes.remove(0);
        let state = crate::Workbench::default();
        let overview = crate::open_remote_iceberg_table_with_scope(
            &state,
            open_scope,
            "remote-table/metadata/00001.metadata.json".to_owned(),
        )
        .await
        .expect("remote Iceberg Open");
        let overview_json = serde_json::to_value(&overview).unwrap();
        assert_eq!(overview_json["targetKind"], "icebergTable");
        assert_eq!(overview_json["sourceAccess"]["kind"], "remote");
        assert!(
            overview_json["sourceAccess"]["revisionFingerprint"]
                .as_str()
                .is_some_and(|value| {
                    value.starts_with("version·") || value.starts_with("etag·")
                })
        );
        assert_eq!(
            overview_json["remoteReadSummary"]["operation"],
            "icebergOpen"
        );
        assert_eq!(overview_json["activeDataFiles"], "1");
        assert_eq!(overview_json["activeDeleteFiles"], "2");

        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Iceberg(session) = session else {
            unreachable!()
        };
        let data_member = session
            .format
            .active_remote_member_subjects()
            .find(|member| member.member.content == prisena_iceberg::IcebergMemberContent::Data)
            .cloned()
            .expect("active data member");
        let crate::IcebergSessionSource::Remote { closure, .. } = &session.source else {
            unreachable!()
        };
        let crate::IcebergSessionSource::Remote { cancellation, .. } = &session.source else {
            unreachable!()
        };
        let session_cancellation = cancellation.clone();
        let closure_audit = closure.retained_audit().unwrap();
        assert_eq!(closure_audit.positive_object_revisions, 7);
        assert_eq!(closure_audit.negative_absence_observations, 1);
        assert!(
            closure.scope().same_binding(&query_scope),
            "fresh Query scope must retain the exact Connection Revision and Mount binding"
        );
        service.objects.lock().unwrap().insert(
            "/warehouse/tables/remote-table/metadata/00002.metadata.json".to_owned(),
            Bytes::from_static(b"later metadata must not be discovered"),
        );

        let preview = crate::preview_parquet_data(
            &state,
            overview.session_id().to_owned(),
            Some(data_member.file_ref.clone()),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            3,
        )
        .await
        .expect("remote Iceberg physical Preview");
        assert_eq!(
            serde_json::to_value(preview).unwrap()["remoteReadSummary"]["operation"],
            "liveRead"
        );
        let child = crate::member_open::open_member_as_target_for_test(
            &state,
            overview.session_id(),
            &data_member.file_ref,
            Some(member_lease),
        )
        .await
        .expect("remote Iceberg independent member Target");
        assert_eq!(
            serde_json::to_value(child).unwrap()["sourceAccess"]["kind"],
            "remote"
        );

        let run = crate::run_remote_iceberg_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_owned(),
            10,
            query_scope,
        )
        .await
        .expect("fresh-generation remote Iceberg Query");
        let run = serde_json::to_value(run).unwrap();
        assert_eq!(run["targetBinding"]["targetKind"], "icebergTable");
        assert_eq!(run["remoteReadSummary"]["operation"], "query");
        assert_eq!(run["remoteReadSummary"]["listPages"], 0);
        assert_eq!(run["remoteReadSummary"]["listItems"], 0);
        assert_eq!(run["rows"], serde_json::json!([["3"]]));

        let latest = crate::open_latest_remote_iceberg_with_scope(
            &state,
            overview.session_id(),
            latest_scope,
        )
        .await
        .expect("fresh-generation remote Iceberg Open Latest");
        assert_eq!(latest.source_revision(), overview.source_revision());

        let (_other_directory, mut other) = iceberg_scopes(
            "http://iceberg-other-binding.example.test:9443",
            &service,
            1,
        )
        .await;
        assert!(
            crate::run_remote_iceberg_query_with_scope(
                &state,
                overview.session_id(),
                "SELECT COUNT(*) FROM data".to_owned(),
                5,
                other.remove(0),
            )
            .await
            .is_err(),
            "unrelated binding cannot be adopted"
        );
        assert!(crate::close_inspection_session(&state, overview.session_id()).await);
        assert!(session_cancellation.is_canceled());
    }

    #[tokio::test]
    async fn remote_iceberg_v1_uses_the_same_cache_disabled_exact_provider() {
        let service = iceberg_v1_fixture_service().await;
        let (_directory, mut scopes) =
            iceberg_scopes("http://iceberg-v1.example.test:9443", &service, 2).await;
        let state = crate::Workbench::default();
        let overview = crate::open_remote_iceberg_table_with_scope(
            &state,
            scopes.remove(0),
            "remote-table/metadata/00001.metadata.json".to_owned(),
        )
        .await
        .expect("remote Iceberg v1 Open");
        let overview_json = serde_json::to_value(&overview).unwrap();
        assert_eq!(overview_json["formatVersion"], 1);
        assert_eq!(overview_json["query"]["status"], "available");
        let run = crate::run_remote_iceberg_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_owned(),
            5,
            scopes.remove(0),
        )
        .await
        .expect("remote Iceberg v1 Query");
        assert_eq!(
            serde_json::to_value(run).unwrap()["rows"],
            serde_json::json!([["4"], ["5"]])
        );
    }

    #[tokio::test]
    async fn remote_iceberg_rejects_changed_missing_negative_late_endpoint_stop_and_revocation() {
        for (ordinal, mutation) in ["change", "missing", "negative", "stop", "revoke"]
            .into_iter()
            .enumerate()
        {
            let service = iceberg_fixture_service().await;
            let endpoint = format!("http://iceberg-failure-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = iceberg_scopes(&endpoint, &service, 2).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_iceberg_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table/metadata/00001.metadata.json".to_owned(),
            )
            .await
            .expect("remote Iceberg Open before mutation");
            let query_scope = scopes.remove(0);
            match mutation {
                "change" => service.replace_matching("rows.parquet"),
                "missing" => service.remove_matching("rows.parquet"),
                "negative" => {
                    service.objects.lock().unwrap().insert(
                        "/warehouse/tables/remote-table/data/expired.parquet".to_owned(),
                        Bytes::from_static(b"late negative member"),
                    );
                }
                "stop" => service.stopped.store(true, Ordering::Release),
                "revoke" => assert!(query_scope.revoke_for_test()),
                _ => unreachable!(),
            }
            assert!(
                crate::run_remote_iceberg_query_with_scope(
                    &state,
                    overview.session_id(),
                    "SELECT COUNT(*) FROM data".to_owned(),
                    5,
                    query_scope,
                )
                .await
                .is_err(),
                "{mutation} must fail closed"
            );
        }
    }

    #[tokio::test]
    async fn remote_iceberg_cancellation_drains_without_publication() {
        let service = iceberg_fixture_service().await;
        let (_directory, mut scopes) =
            iceberg_scopes("http://iceberg-cancel.example.test:9443", &service, 1).await;
        let state = crate::Workbench::default();
        let policy = state.open_budget_policy().await;
        let attempt =
            crate::begin_iceberg_open_attempt(&state, "remote-iceberg-canceled".to_owned(), policy)
                .await
                .unwrap();
        attempt.runtime.request_cancel();
        let error = match crate::stage_remote_iceberg_session_with_typed_error(
            crate::RemoteIcebergStageRequest {
                scope: scopes.remove(0),
                metadata_relative_key: "remote-table/metadata/00001.metadata.json".to_owned(),
                session_number: 1,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "canceled".to_owned(),
            },
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("canceled Iceberg Open must not stage a Session"),
        };
        let error = serde_json::to_value(error).unwrap();
        assert_eq!(error["code"], "canceled");
        assert_eq!(error["operation"], "open");
        let drained = attempt.runtime.cancel_and_drain().await;
        assert_eq!(drained.outstanding_reservations, 0);
        assert_eq!(drained.open_subjects, 0);
    }

    #[tokio::test]
    async fn remote_workspace_recognizes_and_activates_only_the_explicit_iceberg_metadata_entry() {
        let service = iceberg_fixture_service().await;
        service.objects.lock().unwrap().insert(
            "/warehouse/tables/remote-table/metadata/not-a-table.json".to_owned(),
            Bytes::from_static(br#"{"hello":"world"}"#),
        );
        let (_directory, mut leases) =
            test_access_leases("http://iceberg-workspace.example.test:9443", 1).await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            leases.remove(0),
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                Duration::ZERO,
                64,
            ))),
            Some(service.client()),
        )
        .unwrap();
        let mounted = crate::connection_registry::MountedRootProjection {
            mount_id: client.inner.mount_id.clone(),
            connection_id: client.inner.connection_id.clone(),
            display_name: "Remote Iceberg fixture".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        };
        let prepared =
            crate::workspace_root::prepare_mounted_workspace_root(mounted, client.mounted_scope())
                .unwrap();
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .unwrap()
            .unwrap();
        let root_page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .unwrap();
        let root_page = serde_json::to_value(root_page).unwrap();
        let table_id = root_page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "remote-table")
            .and_then(|entry| entry["entryId"].as_str())
            .unwrap()
            .to_owned();
        let table_page = crate::list_workspace_entries(
            &state,
            root.root_id.clone(),
            Some(table_id),
            None,
            Some(100),
        )
        .await
        .unwrap();
        let table_page = serde_json::to_value(table_page).unwrap();
        let metadata_id = table_page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "metadata")
            .and_then(|entry| entry["entryId"].as_str())
            .unwrap()
            .to_owned();
        let metadata_page = crate::list_workspace_entries(
            &state,
            root.root_id.clone(),
            Some(metadata_id),
            None,
            Some(100),
        )
        .await
        .unwrap();
        let metadata_page = serde_json::to_value(metadata_page).unwrap();
        let metadata_entry = metadata_page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "00001.metadata.json")
            .unwrap();
        let metadata_entry_id = metadata_entry["entryId"].as_str().unwrap().to_owned();
        let ordinary_json_id = metadata_page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "not-a-table.json")
            .and_then(|entry| entry["entryId"].as_str())
            .unwrap()
            .to_owned();
        let generation = metadata_page["generation"].as_u64().unwrap();
        let recognized =
            crate::recognize_workspace_entries(&state, root.root_id.clone(), generation, Some(64))
                .await
                .unwrap();
        let recognized = serde_json::to_value(recognized).unwrap();
        assert!(recognized["items"].as_array().unwrap().iter().any(|entry| {
            entry["entryId"] == metadata_entry_id && entry["recognition"]["targetKind"] == "iceberg"
        }));
        assert!(recognized["items"].as_array().unwrap().iter().any(|entry| {
            entry["entryId"] == ordinary_json_id && entry["recognition"]["status"] == "notTarget"
        }));
        let activated = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            metadata_entry_id,
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("activate Iceberg only by opaque Root/Entry IDs");
        let activated = serde_json::to_value(activated).unwrap();
        assert_eq!(activated["kind"], "opened");
        assert_eq!(activated["overview"]["targetKind"], "icebergTable");
        assert_eq!(
            activated["overview"]["sourcePath"],
            "s3://warehouse/tables/remote-table/metadata/00001.metadata.json"
        );
    }

    #[tokio::test]
    async fn remote_iceberg_orc_and_avro_retain_physical_children_and_gate_query() {
        for (ordinal, format, path, expected_kind) in [
            (
                0,
                iceberg::spec::DataFileFormat::Orc,
                "orc_append/bucket-0/data-dff4b32a-7b18-4a97-8313-af9ace31e1ff-0.orc",
                "orcFile",
            ),
            (
                1,
                iceberg::spec::DataFileFormat::Avro,
                "avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
                "avroFile",
            ),
        ] {
            let service = iceberg_physical_fixture_service(format, path).await;
            let endpoint = format!("http://iceberg-physical-{ordinal}.example.test:9443");
            let (_directory, mut scopes, member_lease) =
                iceberg_scopes_with_member_lease(&endpoint, &service, 1).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_iceberg_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table/metadata/00001.metadata.json".to_owned(),
            )
            .await
            .unwrap_or_else(|error| panic!("{expected_kind} Open: {error}"));
            let session = crate::inspection_session(&state, overview.session_id())
                .await
                .unwrap();
            let crate::InspectionSession::Iceberg(session) = session else {
                unreachable!()
            };
            assert!(matches!(
                session.format.query_availability(),
                prisena_iceberg::IcebergQueryAvailability::Disabled { .. }
            ));
            let member = session
                .format
                .active_remote_member_subjects()
                .next()
                .cloned()
                .unwrap();
            match format {
                iceberg::spec::DataFileFormat::Orc => {
                    assert!(session.orc_children.contains_key(&member.file_ref));
                }
                iceberg::spec::DataFileFormat::Avro => {
                    assert!(session.avro_children.contains_key(&member.file_ref));
                }
                _ => unreachable!(),
            }
            let before = state.run_sequence.load(Ordering::Relaxed);
            assert!(
                crate::run_query_with_typed_error(
                    &state,
                    overview.session_id(),
                    "SELECT COUNT(*) FROM data".to_owned(),
                    5,
                )
                .await
                .is_err()
            );
            assert_eq!(state.run_sequence.load(Ordering::Relaxed), before);
            let child = crate::member_open::open_member_as_target_for_test(
                &state,
                overview.session_id(),
                &member.file_ref,
                Some(member_lease),
            )
            .await
            .expect("open remote physical child independently");
            assert_eq!(
                serde_json::to_value(child).unwrap()["targetKind"],
                expected_kind
            );
        }
    }

    #[tokio::test]
    async fn remote_iceberg_v3_encryption_and_puffin_are_typed_terminal_opens() {
        let v3 = iceberg_fixture_service().await;
        {
            let key = "/warehouse/tables/remote-table/metadata/00001.metadata.json";
            let current = v3.objects.lock().unwrap().get(key).unwrap().clone();
            let mut metadata: serde_json::Value = serde_json::from_slice(&current).unwrap();
            metadata["format-version"] = serde_json::json!(3);
            metadata["next-row-id"] = serde_json::json!(0);
            v3.objects.lock().unwrap().insert(
                key.to_owned(),
                Bytes::from(serde_json::to_vec(&metadata).unwrap()),
            );
        }
        let encrypted = iceberg_fixture_service().await;
        encrypt_first_iceberg_manifest(&encrypted).await;
        let external = iceberg_fixture_service().await;
        {
            let key = "/warehouse/tables/remote-table/metadata/00001.metadata.json";
            let current = external.objects.lock().unwrap().get(key).unwrap().clone();
            let mut metadata: serde_json::Value = serde_json::from_slice(&current).unwrap();
            metadata["snapshots"][0]["manifest-list"] =
                serde_json::json!("s3://other-bucket/table/snapshot.avro");
            external.objects.lock().unwrap().insert(
                key.to_owned(),
                Bytes::from(serde_json::to_vec(&metadata).unwrap()),
            );
        }
        let puffin = iceberg_physical_fixture_service(
            iceberg::spec::DataFileFormat::Puffin,
            "avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
        )
        .await;
        for (ordinal, service) in [v3, encrypted, puffin, external].into_iter().enumerate() {
            let endpoint = format!("http://iceberg-terminal-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = iceberg_scopes(&endpoint, &service, 1).await;
            let state = crate::Workbench::default();
            let policy = state.open_budget_policy().await;
            let attempt =
                crate::begin_iceberg_open_attempt(&state, format!("terminal-{ordinal}"), policy)
                    .await
                    .unwrap();
            let error = match crate::stage_remote_iceberg_session_with_typed_error(
                crate::RemoteIcebergStageRequest {
                    scope: scopes.remove(0),
                    metadata_relative_key: "remote-table/metadata/00001.metadata.json".to_owned(),
                    session_number: ordinal as u64 + 1,
                    policy: &attempt.policy,
                    runtime: &attempt.runtime,
                    cancellation: attempt.remote_cancellation.clone(),
                    remote_progress: &attempt.remote_progress,
                    error_scope: format!("terminal-{ordinal}"),
                },
            )
            .await
            {
                Err(error) => error,
                Ok(_) => panic!("unsupported Iceberg surface must be terminal"),
            };
            let error = serde_json::to_value(error).unwrap();
            assert_eq!(error["code"], "formatFailure");
            assert_eq!(error["operation"], "open");
            let drained = attempt.runtime.cancel_and_drain().await;
            assert_eq!(drained.outstanding_reservations, 0);
            assert_eq!(drained.open_subjects, 0);
        }
    }

    #[tokio::test]
    async fn remote_hudi_cow_uses_fresh_query_generation_and_physical_base_seam() {
        let service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
        let (_directory, mut scopes) =
            hudi_scopes("http://hudi-cow.example.test:9443", &service, 3).await;
        let open_scope = scopes.remove(0);
        let query_scope = scopes.remove(0);
        let latest_scope = scopes.remove(0);
        let state = crate::Workbench::default();
        let overview =
            crate::open_remote_hudi_table_with_scope(&state, open_scope, "remote-table".to_owned())
                .await
                .expect("remote COW Open");
        let overview_json = serde_json::to_value(&overview).unwrap();
        assert_eq!(overview_json["targetKind"], "hudiTable");
        assert_eq!(overview_json["sourceAccess"]["kind"], "remote");
        assert!(
            overview_json["sourceAccess"]["revisionFingerprint"]
                .as_str()
                .is_some_and(|value| {
                    value.starts_with("version·") || value.starts_with("etag·")
                })
        );
        assert_eq!(overview_json["remoteReadSummary"]["operation"], "hudiOpen");

        let page = crate::get_hudi_account_page(
            &state,
            overview.session_id().to_owned(),
            prisena_hudi::HudiPageRequest {
                kind: prisena_hudi::HudiPageKind::ActiveBaseFiles,
                parent_ref: None,
                offset: 0,
                limit: 1,
            },
        )
        .await
        .unwrap();
        let prisena_hudi::HudiPageItem::ActiveBaseFile(member) = &page.items[0] else {
            panic!("active base")
        };
        let preview = crate::preview_parquet_data(
            &state,
            overview.session_id().to_owned(),
            Some(member.file_ref.clone()),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            2,
        )
        .await
        .expect("remote Hudi physical Preview");
        assert_eq!(
            serde_json::to_value(preview).unwrap()["remoteReadSummary"]["operation"],
            "liveRead"
        );
        let run = crate::run_remote_hudi_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_owned(),
            10,
            query_scope,
        )
        .await
        .expect("fresh-generation remote Hudi Query");
        let run = serde_json::to_value(run).unwrap();
        assert_eq!(run["targetBinding"]["targetKind"], "hudiTable");
        assert_eq!(run["remoteReadSummary"]["operation"], "query");
        assert_eq!(run["rows"].as_array().unwrap().len(), 4);
        let (_other_directory, mut other_scopes) =
            hudi_scopes("http://hudi-other-binding.example.test:9443", &service, 1).await;
        assert!(
            crate::run_remote_hudi_query_with_scope(
                &state,
                overview.session_id(),
                "SELECT COUNT(*) FROM data".to_owned(),
                5,
                other_scopes.remove(0),
            )
            .await
            .is_err(),
            "mutable or unrelated current registry binding cannot be adopted"
        );

        let latest =
            crate::open_latest_remote_hudi_with_scope(&state, overview.session_id(), latest_scope)
                .await
                .expect("fresh-generation remote Hudi Open Latest");
        assert_eq!(latest.source_revision(), overview.source_revision());

        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Hudi(session) = session else {
            unreachable!()
        };
        let crate::HudiSessionSource::Remote { closure, .. } = &session.source else {
            unreachable!()
        };
        assert!(closure.retained_audit().negative_absence_observations >= 2);
        let (store, _) = closure
            .object_store_with_scope(&closure.scope(), RemoteReadPurpose::LiveRead, None)
            .await
            .unwrap();
        assert!(
            object_store::ObjectStore::put_opts(
                store.as_ref(),
                &ObjectPath::from("table/forbidden"),
                Bytes::from_static(b"write").into(),
                object_store::PutOptions::default(),
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn remote_hudi_admitted_mor_matrix_matches_expected_rows() {
        for (ordinal, fixture, sql, expected_rows) in [
            (
                0,
                "v6_trips_8i1u",
                "SELECT rider, fare FROM data WHERE city='san_francisco' AND rider='rider-D'",
                serde_json::json!([["rider-D", "25.0"]]),
            ),
            (
                1,
                "v6_trips_8i3d",
                "SELECT rider FROM data WHERE city='san_francisco' ORDER BY rider",
                serde_json::json!([["rider-E"]]),
            ),
            (
                2,
                "v6_nonpartitioned_rollback",
                r#"SELECT id, name, "isActive" FROM data ORDER BY id"#,
                serde_json::json!([
                    ["1", "Alice", "true"],
                    ["2", "Bob", "true"],
                    ["3", "Carol", "true"]
                ]),
            ),
            (
                3,
                "table_log_only",
                "SELECT key, level FROM data WHERE severity >= 1 ORDER BY key",
                serde_json::json!([["k1", "UPD"], ["k2", "WARN"]]),
            ),
            (
                4,
                "table_log_compaction",
                "SELECT key, level, severity, round FROM data ORDER BY key",
                serde_json::json!([
                    ["k1", "U1", "1", "2"],
                    ["k2", "U2", "2", "3"],
                    ["k3", "ERROR", "99", "4"]
                ]),
            ),
        ] {
            let service = HudiFixtureHttpService::from_fixture(fixture);
            let endpoint = format!("http://hudi-mor-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = hudi_scopes(&endpoint, &service, 2).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_hudi_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table".to_owned(),
            )
            .await
            .unwrap_or_else(|error| panic!("{fixture} Open: {error}"));
            let run = crate::run_remote_hudi_query_with_scope(
                &state,
                overview.session_id(),
                sql.to_owned(),
                20,
                scopes.remove(0),
            )
            .await
            .unwrap_or_else(|error| panic!("{fixture} Query: {error}"));
            assert_eq!(serde_json::to_value(run).unwrap()["rows"], expected_rows);
        }
    }

    #[tokio::test]
    async fn remote_hudi_rejects_change_missing_late_and_endpoint_stop() {
        for (ordinal, mutation) in ["change", "missing", "late", "stop", "revoke"]
            .into_iter()
            .enumerate()
        {
            let service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
            let endpoint = format!("http://hudi-failure-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = hudi_scopes(&endpoint, &service, 2).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_hudi_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table".to_owned(),
            )
            .await
            .unwrap();
            let query_scope = scopes.remove(0);
            match mutation {
                "change" => service.replace_matching(".parquet"),
                "missing" => service.remove_matching(".parquet"),
                "late" => service.add_late(),
                "stop" => service.stopped.store(true, Ordering::Release),
                "revoke" => assert!(query_scope.revoke_for_test()),
                _ => unreachable!(),
            }
            assert!(
                crate::run_remote_hudi_query_with_scope(
                    &state,
                    overview.session_id(),
                    "SELECT COUNT(*) FROM data".to_owned(),
                    5,
                    query_scope,
                )
                .await
                .is_err(),
                "{mutation} must fail closed"
            );
        }
    }

    #[tokio::test]
    async fn remote_hudi_construction_preserves_transport_revision_and_permission_codes() {
        for (ordinal, fault, expected, expected_wire) in [
            (
                0,
                "revision",
                RemoteAccessErrorCode::ObjectChanged,
                "objectChanged",
            ),
            (
                1,
                "permission",
                RemoteAccessErrorCode::PermissionDenied,
                "permissionDenied",
            ),
            (
                2,
                "endpoint",
                RemoteAccessErrorCode::EndpointUnavailable,
                "endpointUnavailable",
            ),
        ] {
            let service = HudiFixtureHttpService::from_fixture("v6_trips_8i1u");
            let endpoint = format!("http://hudi-construction-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = hudi_scopes(&endpoint, &service, 1).await;
            let state = crate::Workbench::default();
            let policy = state.open_budget_policy().await;
            let attempt = crate::begin_hudi_open_attempt(
                &state,
                format!("hudi-construction-{ordinal}"),
                policy,
            )
            .await
            .unwrap();
            let closure_budget = prisena_model::PaimonRemoteClosureBudget {
                positive_object_revisions: attempt.policy.hudi.positive_object_revisions,
                negative_observations: attempt.policy.hudi.negative_observations,
                closure_members: attempt.policy.hudi.closure_members,
                retained_bytes: attempt.policy.hudi.remote_closure_retained_bytes,
            };
            let capture = scopes
                .remove(0)
                .begin_hudi_table_capture(
                    "remote-table",
                    attempt.remote_cancellation.clone(),
                    attempt.runtime.clone(),
                    closure_budget,
                    attempt.policy.common.deadline_millis,
                    attempt.policy.common.deadline_millis / 4,
                    usize::try_from(attempt.policy.hudi.provider_paths.min(10_000)).unwrap(),
                )
                .await
                .expect("healthy capture precedes the construction-stage fault");
            let workbench = prisena_hudi::HudiWorkbench::new(
                "memory:///table",
                capture.object_store(),
                prisena_hudi::HudiOpenPolicy::default(),
            )
            .unwrap();
            let selection = workbench
                .select_current()
                .await
                .expect("the first Hudi selection is healthy");
            match fault {
                "revision" => service.replace_matching(".log."),
                "permission" => service.deny_matching(".log."),
                "endpoint" => service.stopped.store(true, Ordering::Release),
                _ => unreachable!(),
            }
            assert!(
                workbench.open_selected(selection.as_str()).await.is_err(),
                "{fault} must fail during the authoritative Hudi construction Open"
            );
            assert_eq!(capture.last_error_code(), Some(expected), "{fault}");
            let envelope = serde_json::to_value(crate::remote_hudi_stage_error(
                &capture,
                format!("construction-{ordinal}"),
            ))
            .unwrap();
            assert_eq!(envelope["code"], expected_wire, "{fault}");
            assert_eq!(envelope["operation"], "open", "{fault}");
            drop(workbench);
            drop(capture);
            let drained = attempt.runtime.cancel_and_drain().await;
            assert_eq!(drained.outstanding_reservations, 0);
            assert_eq!(drained.open_subjects, 0);
        }
    }

    #[tokio::test]
    async fn remote_hudi_preview_and_query_failures_remain_latched_after_source_reversion() {
        let preview_service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
        let (_directory, mut scopes) = hudi_scopes(
            "http://hudi-preview-latch.example.test:9443",
            &preview_service,
            1,
        )
        .await;
        let state = crate::Workbench::default();
        let overview = crate::open_remote_hudi_table_with_scope(
            &state,
            scopes.remove(0),
            "remote-table".to_owned(),
        )
        .await
        .expect("remote Hudi Open before Preview drift");
        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Hudi(session) = session else {
            unreachable!()
        };
        let member = session.format.active_base_files[0].clone();
        let crate::HudiSessionSource::Remote {
            live_read_failure, ..
        } = &session.source
        else {
            unreachable!()
        };
        preview_service.replace_matching(&member.relative_path);
        let first = crate::preview_parquet_data_with_typed_error(
            &state,
            overview.session_id().to_owned(),
            Some(member.file_ref.clone()),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            1,
        )
        .await
        .expect_err("drifted Hudi Preview must fail");
        assert_eq!(
            serde_json::to_value(first).unwrap()["code"],
            "objectChanged"
        );
        assert_eq!(
            *live_read_failure.lock().unwrap(),
            Some(RemoteAccessErrorCode::ObjectChanged)
        );
        preview_service.clear_replacements();
        let second = crate::preview_parquet_data_with_typed_error(
            &state,
            overview.session_id().to_owned(),
            Some(member.file_ref),
            crate::parquet_inspection::ParquetPreviewScope::File,
            0,
            1,
        )
        .await
        .expect_err("restoring bytes must not clear the Hudi Preview latch");
        assert_eq!(
            serde_json::to_value(second).unwrap()["code"],
            "objectChanged"
        );

        let query_service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
        let (_directory, mut scopes) = hudi_scopes(
            "http://hudi-query-latch.example.test:9443",
            &query_service,
            3,
        )
        .await;
        let state = crate::Workbench::default();
        let overview = crate::open_remote_hudi_table_with_scope(
            &state,
            scopes.remove(0),
            "remote-table".to_owned(),
        )
        .await
        .expect("remote Hudi Open before Query drift");
        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Hudi(session) = session else {
            unreachable!()
        };
        query_service
            .drift_on_second_head_matching(&session.format.active_base_files[0].relative_path);
        let first = match crate::run_remote_hudi_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT id FROM data ORDER BY id".to_owned(),
            5,
            scopes.remove(0),
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("postflight Hudi drift must discard the Run"),
        };
        assert!(
            query_service
                .drift_on_second_head_fired
                .load(Ordering::Acquire),
            "the injected revision changed only on the postflight HEAD"
        );
        assert_eq!(
            serde_json::to_value(first).unwrap()["code"],
            "objectChanged"
        );
        let session = crate::inspection_session(&state, overview.session_id())
            .await
            .unwrap();
        let crate::InspectionSession::Hudi(session) = session else {
            unreachable!()
        };
        let crate::HudiSessionSource::Remote {
            live_read_failure, ..
        } = &session.source
        else {
            unreachable!()
        };
        assert_eq!(
            *live_read_failure.lock().unwrap(),
            Some(RemoteAccessErrorCode::ObjectChanged)
        );
        query_service.clear_replacements();
        let second = match crate::run_remote_hudi_query_with_scope(
            &state,
            overview.session_id(),
            "SELECT COUNT(*) FROM data".to_owned(),
            5,
            scopes.remove(0),
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("restoring the remote source must not clear the Query latch"),
        };
        assert_eq!(
            serde_json::to_value(second).unwrap()["code"],
            "objectChanged"
        );
    }

    #[tokio::test]
    async fn remote_hudi_v8_v9_open_query_gates_and_cancellation_are_typed() {
        for (ordinal, fixture, version) in [
            (0, "v8_nonpartitioned", "8"),
            (1, "v9_txns_nonpart_nometa", "9"),
        ] {
            let service = HudiFixtureHttpService::from_fixture(fixture);
            let endpoint = format!("http://hudi-version-{ordinal}.example.test:9443");
            let (_directory, mut scopes) = hudi_scopes(&endpoint, &service, 2).await;
            let state = crate::Workbench::default();
            let overview = crate::open_remote_hudi_table_with_scope(
                &state,
                scopes.remove(0),
                "remote-table".to_owned(),
            )
            .await
            .unwrap();
            let overview_json = serde_json::to_value(&overview).unwrap();
            assert_eq!(overview_json["tableContract"]["tableVersion"], version);
            assert_eq!(overview_json["query"]["status"], "available");
            crate::run_remote_hudi_query_with_scope(
                &state,
                overview.session_id(),
                "SELECT COUNT(*) FROM data".to_owned(),
                5,
                scopes.remove(0),
            )
            .await
            .expect("V8/V9 COW Query");
        }

        let service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
        let (_directory, mut scopes) =
            hudi_scopes("http://hudi-cancel.example.test:9443", &service, 1).await;
        let state = crate::Workbench::default();
        let policy = state.open_budget_policy().await;
        let attempt =
            crate::begin_hudi_open_attempt(&state, "remote-hudi-canceled".to_owned(), policy)
                .await
                .unwrap();
        attempt.runtime.request_cancel();
        let result =
            crate::stage_remote_hudi_session_with_typed_error(crate::RemoteHudiStageRequest {
                scope: scopes.remove(0),
                table_relative_prefix: "remote-table".to_owned(),
                session_number: 1,
                policy: &attempt.policy,
                runtime: &attempt.runtime,
                cancellation: attempt.remote_cancellation.clone(),
                remote_progress: &attempt.remote_progress,
                error_scope: "canceled".to_owned(),
            })
            .await;
        assert!(result.is_err());
        let drained = attempt.runtime.cancel_and_drain().await;
        assert_eq!(drained.outstanding_reservations, 0);
        assert_eq!(drained.open_subjects, 0);
    }

    #[tokio::test]
    async fn remote_workspace_recognizes_and_activates_hudi_by_opaque_ids() {
        let service = HudiFixtureHttpService::from_fixture("v6_nonpartitioned");
        let (_directory, mut leases) =
            test_access_leases("http://hudi-workspace.example.test:9443", 1).await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            leases.remove(0),
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                Duration::ZERO,
                32,
            ))),
            Some(service.client()),
        )
        .unwrap();
        let mounted = crate::connection_registry::MountedRootProjection {
            mount_id: client.inner.mount_id.clone(),
            connection_id: client.inner.connection_id.clone(),
            display_name: "Remote Hudi fixture".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        };
        let prepared =
            crate::workspace_root::prepare_mounted_workspace_root(mounted, client.mounted_scope())
                .unwrap();
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .unwrap()
            .unwrap();
        let page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .unwrap();
        let page = serde_json::to_value(page).unwrap();
        let candidate = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "remote-table")
            .unwrap();
        let entry_id = candidate["entryId"].as_str().unwrap().to_owned();
        let recognized = crate::recognize_workspace_entries(
            &state,
            root.root_id.clone(),
            page["generation"].as_u64().unwrap(),
            Some(16),
        )
        .await
        .unwrap();
        let recognized = serde_json::to_value(recognized).unwrap();
        assert!(recognized["items"].as_array().unwrap().iter().any(|entry| {
            entry["entryId"] == entry_id && entry["recognition"]["targetKind"] == "hudi"
        }));
        let activated = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            entry_id,
            crate::workspace_root::WorkspaceActivationMode::Fresh,
            None,
        )
        .await
        .expect("remote Hudi activation");
        assert_eq!(
            serde_json::to_value(activated).unwrap()["overview"]["targetKind"],
            "hudiTable"
        );
    }

    #[tokio::test]
    async fn remote_workspace_recognizes_and_activates_exact_delta_revision_by_opaque_ids() {
        let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        let (_directory, mut leases) =
            test_access_leases("http://delta-workspace.example.test:9443", 1).await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            leases.remove(0),
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                Duration::ZERO,
                64,
            ))),
            Some(service.client()),
        )
        .unwrap();
        let mounted = crate::connection_registry::MountedRootProjection {
            mount_id: client.inner.mount_id.clone(),
            connection_id: client.inner.connection_id.clone(),
            display_name: "Remote Delta fixture".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        };
        let prepared =
            crate::workspace_root::prepare_mounted_workspace_root(mounted, client.mounted_scope())
                .unwrap();
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .unwrap()
            .unwrap();
        let page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .unwrap();
        let page = serde_json::to_value(page).unwrap();
        let entry_id = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "remote-table")
            .and_then(|entry| entry["entryId"].as_str())
            .unwrap()
            .to_owned();
        let recognized = crate::recognize_workspace_entries(
            &state,
            root.root_id.clone(),
            page["generation"].as_u64().unwrap(),
            Some(16),
        )
        .await
        .unwrap();
        let recognized = serde_json::to_value(recognized).unwrap();
        assert!(recognized["items"].as_array().unwrap().iter().any(|entry| {
            entry["entryId"] == entry_id && entry["recognition"]["targetKind"] == "delta"
        }));
        let first = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id.clone(),
            entry_id.clone(),
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("remote Delta activation");
        let first = serde_json::to_value(first).unwrap();
        assert_eq!(first["kind"], "opened");
        assert_eq!(first["overview"]["boundVersion"]["version"], "1");
        let focused = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id.clone(),
            entry_id.clone(),
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("unchanged Delta revision focuses");
        assert_eq!(serde_json::to_value(focused).unwrap()["kind"], "existing");

        service.add_delta_commit(2);
        let changed = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            entry_id,
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("new Delta Version opens a new Session");
        let changed = serde_json::to_value(changed).unwrap();
        assert_eq!(changed["kind"], "opened");
        assert_eq!(changed["overview"]["boundVersion"]["version"], "2");
    }

    #[tokio::test]
    async fn mounted_prefix_equal_to_delta_table_exposes_one_opaque_root_target() {
        let service = HudiFixtureHttpService::from_delta_fixture("table-with-dv-small");
        let (_directory, mut leases) = test_access_leases_with_prefix(
            "http://delta-root-target.example.test:9443",
            "tables/remote-table",
            1,
        )
        .await;
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            leases.remove(0),
            RemoteReadBudgetPolicy::default(),
            Arc::new(DeterministicRemoteRuntime::new(std::iter::repeat_n(
                Duration::ZERO,
                64,
            ))),
            Some(service.client()),
        )
        .unwrap();
        let mounted = crate::connection_registry::MountedRootProjection {
            mount_id: client.inner.mount_id.clone(),
            connection_id: client.inner.connection_id.clone(),
            display_name: "Exact Delta table".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables/remote-table".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        };
        let prepared =
            crate::workspace_root::prepare_mounted_workspace_root(mounted, client.mounted_scope())
                .unwrap();
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .unwrap()
            .unwrap();
        let page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .unwrap();
        let page = serde_json::to_value(page).unwrap();
        let target = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["relativeDisplayPath"] == "")
            .expect("root Target row");
        let entry_id = target["entryId"].as_str().unwrap().to_owned();
        let recognized = crate::recognize_workspace_entries(
            &state,
            root.root_id.clone(),
            page["generation"].as_u64().unwrap(),
            Some(16),
        )
        .await
        .unwrap();
        assert!(
            serde_json::to_value(recognized).unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["entryId"] == entry_id
                    && entry["recognition"]["targetKind"] == "delta")
        );
        let activated = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            entry_id,
            crate::workspace_root::WorkspaceActivationMode::Fresh,
            None,
        )
        .await
        .expect("activate exact mounted Delta table");
        assert_eq!(
            serde_json::to_value(activated).unwrap()["overview"]["targetKind"],
            "deltaTable"
        );
    }

    #[tokio::test]
    async fn contained_remote_current_revision_matrix_uses_public_workbench_pages_without_io() {
        use prisena_paimon::{PaimonAccountPageKind, PaimonAccountPageRequest};

        for (ordinal, name) in [
            "append_only",
            "pk_mor",
            "pk_dv",
            "orc_append",
            "schema_evo",
            "partitioned_buckets",
            "pk_changelog",
            "avro_append",
            "dynamic_pk",
            "adversarial_manifest_list",
            "adversarial_manifest_name",
            "adversarial_data_file",
        ]
        .into_iter()
        .enumerate()
        {
            let service = PaimonFixtureHttpService::from_checked_in_fixture(name);
            let endpoint = format!("http://paimon-matrix-{ordinal}.example.test:9443");
            let (_directory, lease) = test_access_lease(&endpoint).await;
            let client = S3ConnectionClient::from_lease_with_runtime_and_http(
                lease,
                RemoteReadBudgetPolicy::default(),
                Arc::new(DeterministicRemoteRuntime::new([])),
                Some(service.client()),
            )
            .unwrap_or_else(|error| panic!("construct {name} contained client: {error:?}"));
            let state = crate::Workbench::default();
            let overview = crate::open_remote_paimon_table_with_scope(
                &state,
                client.mounted_scope(),
                "remote-table".to_owned(),
            )
            .await
            .unwrap_or_else(|error| panic!("contained remote {name} should open: {error}"));
            let session_id = overview.session_id().to_owned();
            let root = crate::get_paimon_current_revision_account(&state, session_id.clone())
                .await
                .unwrap_or_else(|error| panic!("{name} Current root: {error}"));
            let root = serde_json::to_value(root).expect("Current root serializes");
            assert_eq!(root["origin"]["kind"], "native", "{name}");

            let mut pages = Vec::new();
            for kind in [
                PaimonAccountPageKind::ManifestOccurrences,
                PaimonAccountPageKind::ManifestArtifacts,
                PaimonAccountPageKind::ManifestEntries,
                PaimonAccountPageKind::DataFileIdentities,
                PaimonAccountPageKind::Partitions,
                PaimonAccountPageKind::BucketCoordinates,
                PaimonAccountPageKind::ChangelogEntries,
                PaimonAccountPageKind::IndexEntries,
                PaimonAccountPageKind::DeletionVectors,
            ] {
                let page = crate::get_paimon_account_page(
                    &state,
                    session_id.clone(),
                    PaimonAccountPageRequest {
                        kind,
                        parent: None,
                        offset: 0,
                        limit: 500,
                    },
                )
                .await
                .unwrap_or_else(|error| panic!("{name} {kind:?}: {error}"));
                pages.push(serde_json::to_value(page).expect("Current page serializes"));
            }

            if name == "partitioned_buckets" {
                assert_eq!(pages[3]["total"], 7);
            }
            if name == "pk_changelog" {
                assert!(pages[6]["total"].as_u64().is_some_and(|total| total > 0));
            }
            if name == "dynamic_pk" {
                assert_eq!(pages[7]["total"], 4);
            }
            let safe = format!("{root}{pages:?}");
            for forbidden in [
                "sourcePath",
                "objectKey",
                "versionId",
                "etag",
                "byteRange",
                "credential",
            ] {
                assert!(!safe.contains(forbidden), "{name} leaked {forbidden}");
            }

            let requests_before_retained_replay = service.requests().len();
            service.replace_all_revisions();
            crate::get_paimon_current_revision_account(&state, session_id.clone())
                .await
                .expect("retained root survives endpoint revision drift");
            crate::get_paimon_account_page(
                &state,
                session_id,
                PaimonAccountPageRequest {
                    kind: PaimonAccountPageKind::ManifestOccurrences,
                    parent: None,
                    offset: 0,
                    limit: 100,
                },
            )
            .await
            .expect("retained page survives endpoint revision drift");
            assert_eq!(
                service.requests().len(),
                requests_before_retained_replay,
                "{name} retained Current routes must perform zero source I/O"
            );
        }
    }

    #[tokio::test]
    async fn remote_workspace_directory_is_promoted_and_activated_as_paimon() {
        let service = PaimonFixtureHttpService::from_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-workspace.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct remote Paimon Workspace client");
        let mounted = crate::connection_registry::MountedRootProjection {
            mount_id: client.inner.mount_id.clone(),
            connection_id: client.inner.connection_id.clone(),
            display_name: "Remote Paimon fixture".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        };
        let prepared =
            crate::workspace_root::prepare_mounted_workspace_root(mounted, client.mounted_scope())
                .expect("prepare remote Paimon Workspace Root");
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .expect("bind remote Paimon Root")
            .expect("blank Workbench accepts Root");
        let page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .expect("list remote Paimon parent directory");
        let page = serde_json::to_value(page).expect("serialize remote Workspace page");
        let candidate = page["items"]
            .as_array()
            .expect("Workspace items are an array")
            .iter()
            .find(|entry| entry["name"] == "remote-table")
            .expect("remote table directory is visible");
        assert_eq!(candidate["structuralKind"], "directory");
        let entry_id = candidate["entryId"]
            .as_str()
            .expect("candidate carries opaque entry identity")
            .to_owned();
        let recognized = crate::recognize_workspace_entries(
            &state,
            root.root_id.clone(),
            page["generation"].as_u64().expect("page generation"),
            Some(16),
        )
        .await
        .expect("recognize remote Paimon candidates");
        let recognized = serde_json::to_value(recognized).expect("serialize recognition batch");
        assert!(recognized["items"].as_array().is_some_and(|items| {
            items.iter().any(|entry| {
                entry["entryId"] == entry_id && entry["recognition"]["targetKind"] == "paimon"
            })
        }));
        let activated = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            entry_id,
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("recognized Paimon table opens through the ordinary activation seam");
        let activated = serde_json::to_value(activated).expect("serialize activation");
        assert_eq!(activated["kind"], "opened");
        assert_eq!(activated["overview"]["targetKind"], "paimonTable");
        assert_eq!(
            activated["overview"]["sourcePath"],
            "s3://warehouse/tables/remote-table"
        );
    }

    #[tokio::test]
    async fn mounted_prefix_that_is_the_table_exposes_one_root_target() {
        let service = PaimonFixtureHttpService::rooted_at_checked_in_table();
        let (_directory, lease) =
            test_access_lease("http://paimon-root-table.example.test:9443").await;
        let runtime: Arc<dyn RemoteExecutionRuntime> =
            Arc::new(DeterministicRemoteRuntime::new([]));
        let client = S3ConnectionClient::from_lease_with_runtime_and_http(
            lease,
            RemoteReadBudgetPolicy::default(),
            runtime,
            Some(service.client()),
        )
        .expect("construct table-root client");
        let prepared = crate::workspace_root::prepare_mounted_workspace_root(
            crate::connection_registry::MountedRootProjection {
                mount_id: client.inner.mount_id.clone(),
                connection_id: client.inner.connection_id.clone(),
                display_name: "Mounted table".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            },
            client.mounted_scope(),
        )
        .expect("prepare table-root Workspace");
        let state = crate::Workbench::default();
        let root = crate::bind_prepared_mounted_workspace_root_if_blank(&state, &prepared)
            .await
            .expect("bind table-root Workspace")
            .expect("blank Workbench accepts table root");
        let page =
            crate::list_workspace_entries(&state, root.root_id.clone(), None, None, Some(100))
                .await
                .expect("list table-root Workspace");
        let page = serde_json::to_value(page).expect("serialize table-root page");
        let target = page["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|entry| entry["relativeDisplayPath"] == "")
            })
            .expect("mounted table root has one synthetic target");
        assert_eq!(target["relativeDisplayPath"], "");
        let target_id = target["entryId"]
            .as_str()
            .expect("target entry id")
            .to_owned();
        let recognized = crate::recognize_workspace_entries(
            &state,
            root.root_id.clone(),
            page["generation"].as_u64().expect("page generation"),
            Some(16),
        )
        .await
        .expect("recognize the mounted table root");
        let recognized = serde_json::to_value(recognized).expect("serialize recognition batch");
        assert_eq!(
            recognized["items"][0]["recognition"]["targetKind"],
            "paimon"
        );
        let activated = crate::activate_workspace_entry_with_typed_error(
            &state,
            root.root_id,
            target_id,
            crate::workspace_root::WorkspaceActivationMode::FocusOrOpen,
            None,
        )
        .await
        .expect("open the Mounted Root itself as Paimon");
        let activated = serde_json::to_value(activated).expect("serialize root activation");
        assert_eq!(activated["overview"]["sourcePath"], "s3://warehouse/tables");
    }

    #[test]
    fn request_ledger_counters_fail_closed_instead_of_wrapping() {
        let limited = AtomicU64::new(u64::MAX - 1);
        charge(
            &limited,
            1,
            u64::MAX,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::LogicalRequestLimit,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
            },
        )
        .expect("the exact representable limit is admissible");
        let error = charge(
            &limited,
            1,
            u64::MAX,
            RemoteCapacityCharge {
                code: RemoteAccessErrorCode::LogicalRequestLimit,
                axis: PaimonOptionalCapacityAxis::LogicalRequests,
            },
        )
        .expect_err("a checked overflow cannot wrap the bounded ledger");
        assert_eq!(error.code(), RemoteAccessErrorCode::LogicalRequestLimit);
        assert_eq!(limited.load(Ordering::Acquire), u64::MAX);

        let evidence_only = AtomicU64::new(u64::MAX);
        let error = increment_counter(&evidence_only, 1)
            .expect_err("an evidence counter cannot wrap into a plausible value");
        assert_eq!(error.code(), RemoteAccessErrorCode::ProtocolViolation);
        assert_eq!(evidence_only.load(Ordering::Acquire), u64::MAX);
    }
}
