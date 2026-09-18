//! Contained S3-compatible source binding for the Hudi adapter.
//!
//! One binding has no catalog, default credential, or mutation surface. The
//! bounded listing of the table prefix is the only discovery it performs;
//! every later read is a conditional range guarded by the strong ETag observed
//! for that object, and the binding records its positive and negative
//! observations so the adapter can account the remote closure one Session
//! retains.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use http::HeaderMap;
use http::header::{ACCEPT_ENCODING, HeaderValue};
use object_store::aws::{AmazonS3Builder, AwsCredential, AwsCredentialProvider};
use object_store::client::{HttpClient, HttpConnector};
use object_store::path::Path as ObjectPath;
use object_store::{
    Attributes, ClientOptions, CopyOptions, GetOptions, GetRange, GetResult, GetResultPayload,
    ListResult, MultipartUpload, ObjectMeta, ObjectStore, ObjectStoreExt, PutMultipartOptions,
    PutOptions, PutPayload, PutResult, RetryConfig, StaticCredentialProvider,
};
use prisena_format_plugin_contract::grpc_wire::{
    RemoteAddressing, RemoteSelectionKind, RemoteTransportSecurity, remote_endpoint,
    remote_region_binding,
};
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterSourceAccessError, AdapterSourceAuthority,
    JobExecutionContext,
};
use prisena_model::{RemoteOperationBudget, RemoteReadBudgetPolicy};
use sha2::{Digest, Sha256};
use url::Url;

const MAX_REMOTE_PATH_BYTES: usize = 8 * 1024;
const TABLE_PREFIX: &str = "table";
const PROPERTIES_PATH: &str = ".hoodie/hoodie.properties";
const STORE_NAME: &str = "PrisenaHudiTableStore";

/// The credential-free virtual URL prisena-hudi binds a contained table to.
pub(crate) fn table_url() -> Url {
    Url::parse("memory:///table").expect("the static contained Hudi table URL parses")
}

/// The virtual root prefix that mirrors [`table_url`].
fn table_prefix() -> ObjectPath {
    ObjectPath::from(TABLE_PREFIX)
}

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
            Self::Open => &policy.operations.hudi_open,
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
    maximum_list_pages: Option<u64>,
    maximum_list_items: Option<u64>,
    requests: AtomicU64,
    source_bytes: AtomicU64,
    list_pages: AtomicU64,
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
            maximum_list_pages: limits.list_pages,
            maximum_list_items: limits.list_items,
            requests: AtomicU64::new(0),
            source_bytes: AtomicU64::new(0),
            list_pages: AtomicU64::new(0),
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
        self.remaining()
            .map(|remaining| remaining.min(self.attempt_timeout))
    }

    /// Admits one bounded listing page. Purposes without a listing allowance
    /// still pay for the page as one logical request; the caller bounds the
    /// item count with the Open-time closure limit.
    fn admit_listing(&self) -> Result<Duration, AdapterFailure> {
        let timeout = self.admit(0)?;
        if let Some(maximum) = self.maximum_list_pages {
            self.list_pages
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                    current.checked_add(1).filter(|next| *next <= maximum)
                })
                .map_err(|_| AdapterFailure::new("listPageLimit", "source"))?;
        }
        Ok(timeout)
    }

    fn listing_item_bound(&self, max_entries: usize) -> usize {
        self.maximum_list_items.map_or(max_entries, |items| {
            usize::try_from(items).map_or(max_entries, |items| items.min(max_entries))
        })
    }

    fn remaining(&self) -> Result<Duration, AdapterFailure> {
        self.deadline
            .checked_sub(self.started.elapsed())
            .filter(|value| !value.is_zero())
            .ok_or_else(|| AdapterFailure::new("readDeadlineExceeded", "source"))
    }

    fn complete(&self) -> Result<(), AdapterFailure> {
        if self.started.elapsed() >= self.deadline {
            return Err(AdapterFailure::new("readDeadlineExceeded", "source"));
        }
        self.context.admit_read_completion()
    }
}

/// One observed object revision. The strong ETag and byte length are the
/// identity every later conditional read is guarded by; the modification time
/// is evidence only, because listings and HEAD responses may round it
/// differently.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RemoteRevision {
    etag: String,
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
            size: meta.size,
            modified_at: meta.last_modified,
        })
    }

    pub(crate) fn modified_at(&self) -> String {
        self.modified_at.to_rfc3339()
    }

    pub(crate) fn identity(&self) -> String {
        let mut digest = Sha256::new();
        for value in [self.etag.as_bytes(), self.size.to_string().as_bytes()] {
            digest.update((value.len() as u64).to_le_bytes());
            digest.update(value);
        }
        format!("s3v1-{:x}", digest.finalize())
    }

    fn same_object(&self, other: &Self) -> bool {
        self.etag == other.etag && self.size == other.size
    }

    fn options(&self, range: Option<Range<u64>>, head: bool) -> GetOptions {
        GetOptions {
            if_match: Some(self.etag.clone()),
            range: range.map(GetRange::Bounded),
            head,
            ..GetOptions::default()
        }
    }

    fn meta(&self, location: ObjectPath) -> ObjectMeta {
        ObjectMeta {
            location,
            last_modified: self.modified_at,
            size: self.size,
            e_tag: Some(self.etag.clone()),
            version: None,
        }
    }
}

/// One table-relative object plus the revision it was admitted at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HudiObject {
    pub(crate) relative_path: String,
    pub(crate) revision: RemoteRevision,
}

/// The bounded table listing one Session was bound from. Keys are
/// table-relative object paths.
#[derive(Clone, Debug, Default)]
pub(crate) struct ListedTable {
    entries: BTreeMap<String, RemoteRevision>,
}

impl ListedTable {
    pub(crate) fn same_revisions(&self, other: &Self) -> bool {
        self.entries.len() == other.entries.len()
            && self.entries.iter().all(|(path, revision)| {
                other
                    .entries
                    .get(path)
                    .is_some_and(|candidate| candidate.same_object(revision))
            })
    }

    pub(crate) fn revision(&self, relative_path: &str) -> Option<&RemoteRevision> {
        self.entries.get(relative_path)
    }

    pub(crate) fn contains(&self, relative_path: &str) -> bool {
        self.entries.contains_key(relative_path)
    }

    fn metas(&self) -> BTreeMap<ObjectPath, ObjectMeta> {
        self.entries
            .iter()
            .map(|(relative, revision)| {
                let location = ObjectPath::from_iter(
                    table_prefix()
                        .parts()
                        .chain(ObjectPath::from(relative.as_str()).parts()),
                );
                (location.clone(), revision.meta(location))
            })
            .collect()
    }
}

/// The remote closure one binding observed: every distinct positive object
/// revision plus every distinct negative (absent) observation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ClosureAudit {
    pub(crate) positive_object_revisions: u64,
    pub(crate) negative_observations: u64,
    pub(crate) retained_identity_bytes: u64,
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
    observations: Mutex<BTreeMap<String, Option<String>>>,
}

impl fmt::Debug for RemoteBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RemoteHudiBinding([REVISION-BOUND])")
    }
}

#[derive(Clone)]
pub(crate) struct HudiSource {
    binding: Arc<RemoteBinding>,
}

impl HudiSource {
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
                observations: Mutex::new(BTreeMap::new()),
            }),
        })
    }

    pub(crate) fn authorized_uri(&self) -> &str {
        &self.binding.authorized_uri
    }

    pub(crate) fn source_name(&self) -> String {
        self.binding
            .table_root
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(self.binding.bucket.as_str())
            .to_owned()
    }

    pub(crate) fn object_uri(&self, relative_path: &str) -> String {
        format!("{}/{relative_path}", self.binding.authorized_uri)
    }

    /// Lists the complete table prefix once, bounded by `max_entries` and the
    /// purpose's listing allowance. Every listed object must carry a strong
    /// ETag and `.hoodie/hoodie.properties` must be present.
    pub(crate) async fn list_table(
        &self,
        max_entries: usize,
    ) -> Result<ListedTable, AdapterFailure> {
        if max_entries == 0 {
            return Err(AdapterFailure::new("invalidOpenBudget", "hudi"));
        }
        let bound = self.binding.budget.listing_item_bound(max_entries);
        // The properties file is the table's recognition object; resolving it
        // also proves the delegated authority is still live before listing.
        self.binding.object_key(PROPERTIES_PATH)?;
        let prefix = self.binding.root_key()?;
        let timeout = self.binding.budget.admit_listing()?;
        let listing = tokio::time::timeout(timeout, async {
            let mut stream = self.binding.store.list(prefix.as_ref());
            let mut entries = BTreeMap::new();
            while let Some(item) = stream.next().await {
                let meta = item.map_err(object_store_failure)?;
                if entries.len() >= bound {
                    return Err(AdapterFailure::new("captureLimitExceeded", "table"));
                }
                let relative = self.binding.relative_path(&meta.location)?;
                let revision = RemoteRevision::observe(&meta)?;
                self.binding
                    .record_observation(&relative, Some(revision.identity()));
                entries.insert(relative, revision);
            }
            Ok::<_, AdapterFailure>(entries)
        })
        .await
        .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))
        .and_then(|listing| listing)
        .map_err(|failure| self.binding.record_failure(failure))?;
        self.binding.budget.complete()?;
        if !listing.contains_key(PROPERTIES_PATH) {
            return Err(self
                .binding
                .record_failure(AdapterFailure::new("objectUnavailable", "table")));
        }
        Ok(ListedTable { entries: listing })
    }

    /// Builds the contained ObjectStore prisena-hudi binds the table through.
    /// Listing is served from the retained table listing; every object
    /// read is a conditional range through this binding.
    pub(crate) fn table_store(&self, listed: &ListedTable) -> Arc<HudiTableStore> {
        Arc::new(HudiTableStore {
            root: table_prefix(),
            listed: listed.metas(),
            binding: Mutex::new(Some(Arc::clone(&self.binding))),
        })
    }

    /// Observes one table-relative object. `None` is a recorded negative
    /// observation.
    pub(crate) async fn observe(
        &self,
        relative_path: &str,
    ) -> Result<Option<RemoteRevision>, AdapterFailure> {
        self.observe_inner(relative_path)
            .await
            .map_err(|failure| self.binding.record_failure(failure))
    }

    pub(crate) async fn read_range(
        &self,
        object: &HudiObject,
        range: Range<u64>,
    ) -> Result<Bytes, AdapterFailure> {
        self.read_inner(object, range)
            .await
            .map_err(|failure| self.binding.record_failure(failure))
    }

    pub(crate) fn reader(&self, object: HudiObject) -> HudiObjectReader {
        HudiObjectReader {
            source: self.clone(),
            object,
        }
    }

    pub(crate) fn closure_audit(&self) -> ClosureAudit {
        let observations = self
            .binding
            .observations
            .lock()
            .map(|observations| observations.clone())
            .unwrap_or_default();
        let mut audit = ClosureAudit::default();
        for (path, identity) in observations {
            let identity_bytes = identity.as_ref().map_or(0, |value| value.len() as u64);
            audit.retained_identity_bytes = audit
                .retained_identity_bytes
                .saturating_add(path.len() as u64)
                .saturating_add(identity_bytes);
            if identity.is_some() {
                audit.positive_object_revisions = audit.positive_object_revisions.saturating_add(1);
            } else {
                audit.negative_observations = audit.negative_observations.saturating_add(1);
            }
        }
        audit
    }

    pub(crate) fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        self.binding.failure_or(code, subject)
    }

    async fn observe_inner(
        &self,
        relative_path: &str,
    ) -> Result<Option<RemoteRevision>, AdapterFailure> {
        let path = self.binding.object_key(relative_path)?;
        let timeout = self.binding.budget.admit(0)?;
        let result = tokio::time::timeout(timeout, self.binding.store.head(&path))
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?;
        let observation = match result {
            Ok(meta) => {
                let revision = RemoteRevision::observe(&meta)?;
                self.binding
                    .record_observation(relative_path, Some(revision.identity()));
                Some(revision)
            }
            Err(object_store::Error::NotFound { .. }) => {
                self.binding.record_observation(relative_path, None);
                None
            }
            Err(error) => return Err(object_store_failure(error)),
        };
        self.binding.budget.complete()?;
        Ok(observation)
    }

    async fn read_inner(
        &self,
        object: &HudiObject,
        range: Range<u64>,
    ) -> Result<Bytes, AdapterFailure> {
        let total = range
            .end
            .checked_sub(range.start)
            .ok_or_else(|| AdapterFailure::new("invalidReadRange", "source"))?;
        if range.end > object.revision.size {
            return Err(AdapterFailure::new("invalidReadRange", "source"));
        }
        let current = self
            .observe_inner(&object.relative_path)
            .await?
            .ok_or_else(|| AdapterFailure::new("objectUnavailable", "source"))?;
        if !current.same_object(&object.revision) {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        if total == 0 {
            return Ok(Bytes::new());
        }
        let path = self.binding.object_key(&object.relative_path)?;
        let expected = usize::try_from(total)
            .map_err(|_| AdapterFailure::new("invalidReadRange", "source"))?;
        let mut assembled = BytesMut::with_capacity(expected);
        let mut cursor = range.start;
        while cursor < range.end {
            let end = cursor
                .saturating_add(self.binding.budget.maximum_range_bytes)
                .min(range.end);
            let chunk = cursor..end;
            let timeout = self.binding.budget.admit(end - cursor)?;
            let started = Instant::now();
            let response = tokio::time::timeout(
                timeout,
                self.binding
                    .store
                    .get_opts(&path, object.revision.options(Some(chunk.clone()), false)),
            )
            .await
            .map_err(|_| AdapterFailure::new("readAttemptTimeout", "source"))?
            .map_err(object_store_failure)?;
            let response_revision = RemoteRevision::observe(&response.meta)?;
            if !response_revision.same_object(&object.revision) || response.range != chunk {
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
            if payload.len() as u64 != end - cursor {
                return Err(AdapterFailure::new("shortRead", "source"));
            }
            assembled.extend_from_slice(&payload);
            self.binding.budget.complete()?;
            cursor = end;
        }
        if assembled.len() != expected {
            return Err(AdapterFailure::new("shortRead", "source"));
        }
        Ok(assembled.freeze())
    }
}

impl RemoteBinding {
    /// The full listing prefix of the table root, or `None` when the table is
    /// the bucket root itself.
    fn root_key(&self) -> Result<Option<ObjectPath>, AdapterFailure> {
        let full_root = join_key(&self.mount_prefix, &self.table_root);
        if full_root.is_empty() {
            return Ok(None);
        }
        ObjectPath::parse(full_root)
            .map(Some)
            .map_err(|_| AdapterFailure::new("invalidSource", "object"))
    }

    /// Resolves one table-relative path to its authorized full object key.
    fn object_key(&self, relative_path: &str) -> Result<ObjectPath, AdapterFailure> {
        validate_relative_path(relative_path)?;
        let mount_relative = join_key(&self.table_root, relative_path);
        let scoped = self
            .authority
            .authorize_remote_key(&mount_relative)
            .map_err(source_access_failure)?;
        ObjectPath::parse(scoped).map_err(|_| AdapterFailure::new("invalidSource", "object"))
    }

    /// Recovers the table-relative path of one listed full object key.
    fn relative_path(&self, location: &ObjectPath) -> Result<String, AdapterFailure> {
        let full_key = location.as_ref();
        validate_relative_path(full_key)?;
        let mount_relative = strip_prefix(full_key, &self.mount_prefix)
            .ok_or_else(|| AdapterFailure::new("sourceOutsideScope", "object"))?;
        let relative = strip_prefix(mount_relative, &self.table_root)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AdapterFailure::new("sourceOutsideScope", "object"))?;
        validate_relative_path(relative)?;
        Ok(relative.to_owned())
    }

    fn record_observation(&self, relative_path: &str, identity: Option<String>) {
        if let Ok(mut observations) = self.observations.lock() {
            observations.insert(relative_path.to_owned(), identity);
        }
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

/// Random access over one admitted remote Parquet member.
#[derive(Clone)]
pub(crate) struct HudiObjectReader {
    source: HudiSource,
    object: HudiObject,
}

impl prisena_parquet::ParquetRandomAccess for HudiObjectReader {
    fn len(&self) -> u64 {
        self.object.revision.size
    }

    fn read_range(&self, range: Range<u64>) -> prisena_parquet::ParquetRangeFuture<'_> {
        Box::pin(async move {
            self.source
                .read_range(&self.object, range)
                .await
                .map_err(|failure| format!("{}:{}", failure.code, failure.subject))
        })
    }
}

/// The contained ObjectStore prisena-hudi binds one remote table through.
///
/// Listing is answered from the retained table listing, every read is a
/// conditional range through the job's binding, and every mutation is denied.
/// [`Self::release`] severs the credential-backed binding once Open has
/// sealed, so the retained table performs no further I/O.
pub(crate) struct HudiTableStore {
    root: ObjectPath,
    listed: BTreeMap<ObjectPath, ObjectMeta>,
    binding: Mutex<Option<Arc<RemoteBinding>>>,
}

impl HudiTableStore {
    pub(crate) fn release(&self) {
        if let Ok(mut binding) = self.binding.lock() {
            *binding = None;
        }
    }

    fn source(&self) -> object_store::Result<HudiSource> {
        self.binding
            .lock()
            .ok()
            .and_then(|binding| binding.clone())
            .map(|binding| HudiSource { binding })
            .ok_or_else(|| store_error("the contained Hudi binding was released"))
    }

    fn relative_path(&self, location: &ObjectPath) -> object_store::Result<String> {
        let suffix = location
            .prefix_match(&self.root)
            .ok_or_else(|| store_error("Hudi object path escaped its contained root"))?;
        let relative = ObjectPath::from_iter(suffix).to_string();
        if relative.is_empty() {
            return Err(store_error("Hudi object path resolves to the table root"));
        }
        validate_relative_path(&relative)
            .map_err(|_| store_error("Hudi object path is invalid"))?;
        Ok(relative)
    }

    fn deny<T>(&self, operation: &str) -> object_store::Result<T> {
        Err(object_store::Error::NotImplemented {
            operation: operation.to_owned(),
            implementer: STORE_NAME.to_owned(),
        })
    }
}

impl fmt::Debug for HudiTableStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HudiTableStore([contained read-only])")
    }
}

impl fmt::Display for HudiTableStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(STORE_NAME)
    }
}

#[async_trait]
impl ObjectStore for HudiTableStore {
    async fn put_opts(
        &self,
        _location: &ObjectPath,
        _payload: PutPayload,
        _options: PutOptions,
    ) -> object_store::Result<PutResult> {
        self.deny("put_opts")
    }

    async fn put_multipart_opts(
        &self,
        _location: &ObjectPath,
        _options: PutMultipartOptions,
    ) -> object_store::Result<Box<dyn MultipartUpload>> {
        self.deny("put_multipart_opts")
    }

    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: GetOptions,
    ) -> object_store::Result<GetResult> {
        let relative = self.relative_path(location)?;
        let source = self.source()?;
        let revision = source
            .observe(&relative)
            .await
            .map_err(|failure| store_failure(location, failure))?
            .ok_or_else(|| object_store::Error::NotFound {
                path: location.to_string(),
                source: Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "the contained Hudi object is absent",
                )),
            })?;
        let meta = revision.meta(location.clone());
        if options.version.is_some() {
            return Err(object_store::Error::Precondition {
                path: location.to_string(),
                source: "the contained Hudi binding does not expose object versions".into(),
            });
        }
        options.check_preconditions(&meta)?;
        if options.head {
            return Ok(GetResult {
                payload: GetResultPayload::Stream(Box::pin(futures_util::stream::empty())),
                meta,
                range: 0..0,
                attributes: Attributes::default(),
            });
        }
        let range = options
            .range
            .as_ref()
            .map(|range| range.as_range(meta.size))
            .transpose()
            .map_err(|error| store_error(error.to_string()))?
            .unwrap_or(0..meta.size);
        let object = HudiObject {
            relative_path: relative,
            revision,
        };
        let bytes = source
            .read_range(&object, range.clone())
            .await
            .map_err(|failure| store_failure(location, failure))?;
        Ok(GetResult {
            payload: GetResultPayload::Stream(Box::pin(futures_util::stream::once(async move {
                Ok(bytes)
            }))),
            meta,
            range,
            attributes: Attributes::default(),
        })
    }

    fn delete_stream(
        &self,
        _locations: BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> BoxStream<'static, object_store::Result<ObjectPath>> {
        Box::pin(futures_util::stream::once(async {
            Err(object_store::Error::NotImplemented {
                operation: "delete_stream".to_owned(),
                implementer: STORE_NAME.to_owned(),
            })
        }))
    }

    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> BoxStream<'static, object_store::Result<ObjectMeta>> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        if !effective.prefix_matches(&self.root) && !self.root.prefix_matches(&effective) {
            return Box::pin(futures_util::stream::once(async {
                Err(store_error("Hudi listing escaped its contained root"))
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
    ) -> object_store::Result<ListResult> {
        let effective = prefix.cloned().unwrap_or_else(|| self.root.clone());
        let listed = self.list(Some(&effective)).collect::<Vec<_>>().await;
        let mut objects = Vec::new();
        let mut prefixes = std::collections::BTreeSet::new();
        for meta in listed {
            let meta = meta?;
            let Some(mut suffix) = meta.location.prefix_match(&effective) else {
                return Err(store_error("Hudi delimiter listing escaped its prefix"));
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
        Ok(ListResult {
            common_prefixes: prefixes.into_iter().collect(),
            objects,
        })
    }

    async fn copy_opts(
        &self,
        _from: &ObjectPath,
        _to: &ObjectPath,
        _options: CopyOptions,
    ) -> object_store::Result<()> {
        self.deny("copy_opts")
    }
}

fn store_error(message: impl Into<String>) -> object_store::Error {
    object_store::Error::Generic {
        store: STORE_NAME,
        source: Box::new(std::io::Error::other(message.into())),
    }
}

fn store_failure(location: &ObjectPath, failure: AdapterFailure) -> object_store::Error {
    let message = format!("{}:{}", failure.code, failure.subject);
    match failure.code.as_str() {
        "objectUnavailable" => object_store::Error::NotFound {
            path: location.to_string(),
            source: Box::new(std::io::Error::new(std::io::ErrorKind::NotFound, message)),
        },
        "sourceChanged" => object_store::Error::Precondition {
            path: location.to_string(),
            source: message.into(),
        },
        _ => store_error(message),
    }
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
