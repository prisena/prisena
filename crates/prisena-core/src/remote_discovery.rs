//! Engine-free object-store discovery for the host (ADR-0140).
//!
//! The host keeps exactly the remote operations that produce no Session
//! evidence: account-level Bucket Discovery, AWS bucket-region resolution, the
//! Mounted Root check, and the delimiter listing that backs an object-store
//! Workspace Root. Every one of them is a bounded HTTP request signed for
//! Amazon S3's REST dialect; no object bytes are read here, because object
//! reads belong to the Worker that owns the Session.
//!
//! Nothing in this module is a format or an engine: it links an HTTP client,
//! an XML tokenizer and the SigV4 primitives, and it publishes only validated
//! names, prefixes and counters.

use crate::application_settings::{Addressing, ConnectionEndpoint, TransportSecurity};
use crate::connection_registry::{
    AccessLease, AccessLeaseError, ConnectionDiscoveryLease, RemoteCredentialMaterial,
};
use hmac::{Hmac, Mac};
use quick_xml::Reader;
use quick_xml::events::Event;
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;
use url::Url;

/// The fixed policy version every host discovery summary is published under.
pub const REMOTE_DISCOVERY_POLICY_VERSION: u32 = 3;
pub const MAX_BUCKET_DISCOVERY_PAGE_SIZE: usize = 500;
pub const MAX_DIRECTORY_PAGE_SIZE: usize = 500;
pub(crate) const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_TOKEN_BYTES: usize = 2_048;
pub(crate) const MAX_KEY_BYTES: usize = 1_024;
const MAX_LIST_ITEMS: usize = 20_000;
const MAX_BUCKETS: usize = 10_000;
pub(crate) const REQUEST_ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// S3 transport facts, independent of any browser's capability vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum S3BucketKind {
    AwsGeneral,
    AwsDirectory,
    Compatible,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteDiscoveryOperation {
    BucketDiscovery,
    BucketRegionResolution,
    MountedRootCheck,
    LiveRead,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadOutcome {
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteReadLimitingAxis {
    OperationDeadline,
    HttpAttempts,
    ListPages,
    ListItems,
    WireBodyBytes,
}

/// The bounded ledger one discovery operation publishes with its result. The
/// host keeps no cache, so every cache counter is an honest zero.
/// Warnings one remote read summary may carry; the rest are counted.
pub const MAX_REMOTE_READ_WARNINGS: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReadSummary {
    pub policy_version: u32,
    pub operation: RemoteDiscoveryOperation,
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
    #[schemars(length(max = "MAX_REMOTE_READ_WARNINGS"))]
    pub warnings: Vec<String>,
    pub omitted_warning_count: u64,
}

impl RemoteReadSummary {
    fn new(operation: RemoteDiscoveryOperation) -> Self {
        Self {
            policy_version: REMOTE_DISCOVERY_POLICY_VERSION,
            operation,
            outcome: RemoteReadOutcome::Succeeded,
            logical_requests: 0,
            http_attempts: 0,
            retries: 0,
            throttling_retries: 0,
            admitted_source_bytes: 0,
            wire_body_bytes: 0,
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
            byte_limited: false,
            warnings: Vec::new(),
            omitted_warning_count: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteDiscoveryErrorCode {
    InvalidRequest,
    CredentialUnavailable,
    Revoked,
    Expired,
    EndpointUnavailable,
    Unauthorized,
    NotFound,
    Throttled,
    OperationExpired,
    ProtocolViolation,
    ResponseTooLarge,
    Unsupported,
}

/// One sanitized failure: a fixed code, whether a retry may succeed, and the
/// ledger of the attempt that failed. It never carries a provider message.
#[derive(Clone, Debug)]
pub struct RemoteDiscoveryError {
    code: RemoteDiscoveryErrorCode,
    retryable: bool,
    summary: Option<Box<RemoteReadSummary>>,
}

impl RemoteDiscoveryError {
    fn new(code: RemoteDiscoveryErrorCode) -> Self {
        let retryable = matches!(
            code,
            RemoteDiscoveryErrorCode::EndpointUnavailable
                | RemoteDiscoveryErrorCode::Throttled
                | RemoteDiscoveryErrorCode::OperationExpired
        );
        Self {
            code,
            retryable,
            summary: None,
        }
    }

    pub fn code(&self) -> RemoteDiscoveryErrorCode {
        self.code
    }

    pub fn retryable(&self) -> bool {
        self.retryable
    }

    pub fn remote_read_summary(&self) -> Option<&RemoteReadSummary> {
        self.summary.as_deref()
    }

    fn with_summary(mut self, summary: RemoteReadSummary) -> Self {
        self.summary = Some(Box::new(summary));
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BucketCandidate {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BucketPagingSemantics {
    ServiceContinuation,
    BoundedSnapshot,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BucketDiscoveryPage {
    pub connection_revision: String,
    pub buckets: Vec<BucketCandidate>,
    pub paging: BucketPagingSemantics,
    pub has_more: bool,
}

/// One page of Bucket Discovery with the service token that continues it.
#[derive(Clone, Debug)]
pub struct BucketDiscoveryResult {
    pub page: BucketDiscoveryPage,
    pub continuation_token: Option<String>,
    pub remote_read_summary: RemoteReadSummary,
}

#[derive(Clone, Debug)]
pub struct BucketRegionResolution {
    pub connection_revision: String,
    pub region: String,
    pub remote_read_summary: RemoteReadSummary,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteDirectoryEntryKind {
    Directory,
    File,
}

/// One immediate child of a contained remote directory, named relative to the
/// mounted prefix. Raw keys and service tokens never leave this module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteDirectoryEntry {
    pub name: String,
    pub relative_path: String,
    pub kind: RemoteDirectoryEntryKind,
}

#[derive(Clone, Debug)]
pub struct RemoteDirectoryPage {
    pub entries: Vec<RemoteDirectoryEntry>,
    pub continuation_token: Option<String>,
}

struct SigningCredential {
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
}

/// One bound HTTP client for an exact Connection Revision. Discovery clients
/// know no bucket; Mounted Root clients are scoped to one bucket and prefix.
pub struct S3DiscoveryClient {
    mounted_lease: Option<std::sync::Arc<AccessLease>>,
    http: reqwest::Client,
    connect_timeout: Duration,
    transport: TransportSecurity,
    endpoint: Url,
    addressing: Addressing,
    signing_region: String,
    aws_regional: bool,
    credential: Option<SigningCredential>,
    connection_revision: String,
    bucket: Option<String>,
    prefix: String,
    authorize: Box<dyn Fn() -> Result<(), AccessLeaseError> + Send + Sync>,
    complete: Box<dyn Fn() -> bool + Send + Sync>,
}

impl std::fmt::Debug for S3DiscoveryClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("S3DiscoveryClient { credential: [REDACTED] }")
    }
}

fn build_http(
    transport: TransportSecurity,
    connect_timeout: Duration,
) -> Result<reqwest::Client, RemoteDiscoveryError> {
    build_http_with_idle_limit(transport, connect_timeout, None)
}

fn build_http_with_idle_limit(
    transport: TransportSecurity,
    connect_timeout: Duration,
    idle_limit: Option<usize>,
) -> Result<reqwest::Client, RemoteDiscoveryError> {
    if connect_timeout.is_zero() {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(connect_timeout)
        .timeout(REQUEST_TIMEOUT)
        .https_only(transport != TransportSecurity::HttpCleartext);
    let builder = if let Some(limit) = idle_limit {
        builder.pool_max_idle_per_host(limit)
    } else {
        builder
    };
    builder
        .build()
        .map_err(|_| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::EndpointUnavailable))
}

fn endpoint_of(
    endpoint: &ConnectionEndpoint,
    transport: TransportSecurity,
) -> Result<(Url, String, bool), RemoteDiscoveryError> {
    match endpoint {
        ConnectionEndpoint::AwsRegional { region } => {
            if !is_valid_region(region) {
                return Err(RemoteDiscoveryError::new(
                    RemoteDiscoveryErrorCode::InvalidRequest,
                ));
            }
            let scheme = if transport == TransportSecurity::HttpCleartext {
                "http"
            } else {
                "https"
            };
            let url = Url::parse(&format!("{scheme}://s3.{region}.amazonaws.com/"))
                .map_err(|_| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest))?;
            Ok((url, region.clone(), true))
        }
        ConnectionEndpoint::Custom {
            base_url,
            signing_region,
            ..
        } => {
            let url = Url::parse(base_url)
                .map_err(|_| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest))?;
            if url.cannot_be_a_base() || url.host_str().is_none() {
                return Err(RemoteDiscoveryError::new(
                    RemoteDiscoveryErrorCode::InvalidRequest,
                ));
            }
            Ok((url, signing_region.clone(), false))
        }
    }
}

fn signing_credential(material: &RemoteCredentialMaterial) -> Option<SigningCredential> {
    match material {
        RemoteCredentialMaterial::Anonymous => None,
        RemoteCredentialMaterial::AwsStatic {
            access_key_id,
            secret_access_key,
            session_token,
        } => Some(SigningCredential {
            access_key_id: access_key_id.as_str().to_owned(),
            secret_access_key: secret_access_key.as_str().to_owned(),
            session_token: session_token
                .as_ref()
                .map(|token| token.as_str().to_owned()),
        }),
    }
}

impl S3DiscoveryClient {
    /// An account-level client: buckets and their regions, never objects.
    pub fn from_discovery_lease(
        lease: std::sync::Arc<ConnectionDiscoveryLease>,
    ) -> Result<Self, RemoteDiscoveryError> {
        lease.authorize_request().map_err(map_lease_error)?;
        let material = lease.remote_material();
        let (endpoint, signing_region, aws_regional) =
            endpoint_of(&material.endpoint, material.transport)?;
        Ok(Self {
            http: build_http(material.transport, CONNECT_TIMEOUT)?,
            connect_timeout: CONNECT_TIMEOUT,
            transport: material.transport,
            endpoint,
            addressing: material.addressing,
            signing_region,
            aws_regional,
            credential: signing_credential(&material.credential),
            connection_revision: material.connection_revision.clone(),
            bucket: None,
            prefix: String::new(),
            authorize: {
                let lease = std::sync::Arc::clone(&lease);
                Box::new(move || lease.authorize_request())
            },
            mounted_lease: None,
            complete: Box::new(move || lease.admit_completion()),
        })
    }

    pub(crate) fn mounted_access_lease(&self) -> Option<std::sync::Arc<AccessLease>> {
        self.mounted_lease.clone()
    }

    /// A Mounted Root client: one bucket, one contained prefix.
    pub fn from_access_lease(
        lease: std::sync::Arc<AccessLease>,
    ) -> Result<Self, RemoteDiscoveryError> {
        Self::access_lease_client(lease, None, CONNECT_TIMEOUT)
    }

    /// Storage Browser construction: WP7 supplies the Slice connection budget.
    /// reqwest applies it to TCP + TLS, independently of the request timeout.
    pub(crate) fn for_browser(
        lease: std::sync::Arc<AccessLease>,
        connect_timeout: Duration,
    ) -> Result<Self, RemoteDiscoveryError> {
        lease.authorize_request().map_err(map_lease_error)?;
        // D8 value adopted 2026-10-31, revisable by measurement: keep the WP5 one-connection
        // keep-alive baseline as one idle socket, paid by the Browser Root.
        // Active requests keep their separate finite-operation reservations.
        let http = build_http_with_idle_limit(
            lease.remote_material().transport,
            connect_timeout,
            Some(1),
        )?;
        Self::access_lease_client(lease, Some(http), connect_timeout)
    }

    pub(crate) fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Retains the exact Root's HTTP/TLS pool while installing only the newly
    /// issued signing material and gates. The caller validates original
    /// Binding/target identity; transport facts are checked again here.
    pub(crate) fn with_access_lease(
        &self,
        lease: std::sync::Arc<AccessLease>,
    ) -> Result<Self, RemoteDiscoveryError> {
        let client =
            Self::access_lease_client(lease, Some(self.http.clone()), self.connect_timeout)?;
        if client.connection_revision != self.connection_revision
            || client.endpoint != self.endpoint
            || client.transport != self.transport
            || client.addressing != self.addressing
            || client.signing_region != self.signing_region
            || client.bucket != self.bucket
            || client.prefix != self.prefix
        {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        Ok(client)
    }

    fn access_lease_client(
        lease: std::sync::Arc<AccessLease>,
        http: Option<reqwest::Client>,
        connect_timeout: Duration,
    ) -> Result<Self, RemoteDiscoveryError> {
        lease.authorize_request().map_err(map_lease_error)?;
        let material = lease.remote_material();
        let (endpoint, signing_region, aws_regional) =
            endpoint_of(&material.endpoint, material.transport)?;
        let signing_region = match &material.region_binding {
            crate::application_settings::RegionBinding::Fixed { region } if aws_regional => {
                region.clone()
            }
            _ => signing_region,
        };
        if !is_valid_bucket(&material.bucket, material.addressing) {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let prefix = normalize_prefix(&material.prefix)?;
        Ok(Self {
            mounted_lease: Some(lease.clone()),
            http: match http {
                Some(client) => client,
                None => build_http(material.transport, connect_timeout)?,
            },
            connect_timeout,
            transport: material.transport,
            endpoint,
            addressing: material.addressing,
            signing_region,
            aws_regional,
            credential: signing_credential(&material.credential),
            connection_revision: material.connection_revision.clone(),
            bucket: Some(material.bucket.clone()),
            prefix,
            authorize: {
                let lease = std::sync::Arc::clone(&lease);
                Box::new(move || lease.authorize_request())
            },
            complete: Box::new(move || lease.admit_completion()),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(endpoint: Url, bucket: Option<&str>, prefix: &str) -> Self {
        Self::for_browser_test(endpoint, bucket, prefix, Duration::from_secs(5))
    }

    #[cfg(test)]
    pub(crate) fn for_browser_test(
        endpoint: Url,
        bucket: Option<&str>,
        prefix: &str,
        connect_timeout: Duration,
    ) -> Self {
        Self {
            mounted_lease: None,
            connect_timeout,
            transport: TransportSecurity::HttpCleartext,
            http: build_http(TransportSecurity::HttpCleartext, connect_timeout).unwrap(),
            endpoint,
            addressing: Addressing::PathStyle,
            signing_region: "us-east-1".into(),
            aws_regional: true,
            credential: Some(SigningCredential {
                access_key_id: "AKIDEXAMPLE".into(),
                secret_access_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
                session_token: None,
            }),
            connection_revision: "revision-test".into(),
            bucket: bucket.map(str::to_owned),
            prefix: prefix.to_owned(),
            authorize: Box::new(|| Ok(())),
            complete: Box::new(|| true),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_browser_test_gates(
        &mut self,
        authorize: impl Fn() -> Result<(), AccessLeaseError> + Send + Sync + 'static,
        complete: impl Fn() -> bool + Send + Sync + 'static,
    ) {
        self.authorize = Box::new(authorize);
        self.complete = Box::new(complete);
    }

    pub fn connection_revision(&self) -> &str {
        &self.connection_revision
    }

    /// Completion rejects revocation, not expiry of an already dispatched
    /// request. The Root must repeat this check under its commit lock.
    pub(crate) fn admit_completion(&self) -> bool {
        (self.complete)()
    }

    /// Private Storage Browser seam. The caller gates each physical attempt
    /// with its OperationAuthority as well as this original AccessLease.
    pub(crate) fn authorize_browser_attempt(&self) -> Result<(), RemoteDiscoveryError> {
        (self.authorize)().map_err(map_lease_error)
    }

    pub(crate) fn bucket_kind(&self) -> S3BucketKind {
        let directory_name = self
            .bucket
            .as_deref()
            .is_some_and(|bucket| bucket.ends_with("--x-s3"));
        // A custom endpoint that is still an AWS host (an S3 Express zonal
        // endpoint, say) keeps the directory-bucket refusal: v1 qualifies no
        // directory bucket, whichever endpoint names it.
        let aws_host = self.aws_regional
            || self.endpoint.host_str().is_some_and(|host| {
                host.ends_with(".amazonaws.com") || host.ends_with(".amazonaws.com.cn")
            });
        if directory_name && aws_host {
            S3BucketKind::AwsDirectory
        } else if !self.aws_regional {
            S3BucketKind::Compatible
        } else {
            S3BucketKind::AwsGeneral
        }
    }

    /// Raw key bytes are query data, never a URL path or a lossy UTF-8 name.
    /// Keep the old listing/recognition entry points unchanged until WP7.
    pub(crate) fn browser_list_request(
        &self,
        relative_prefix: &[u8],
        max_keys: usize,
        start_after: Option<&[u8]>,
        continuation: Option<&str>,
    ) -> Result<reqwest::Request, RemoteDiscoveryError> {
        if !(1..=1_000).contains(&max_keys)
            || self.prefix.len().saturating_add(relative_prefix.len()) > MAX_KEY_BYTES
            || start_after.is_some_and(|key| key.len() > MAX_KEY_BYTES)
            || continuation.is_some_and(|token| token.is_empty() || token.len() > MAX_TOKEN_BYTES)
            || (start_after.is_some() && continuation.is_some())
        {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let mut url = self.bucket_url(self.mounted_bucket()?)?;
        let mut query =
            format!("list-type=2&encoding-type=url&delimiter=%2F&max-keys={max_keys}&prefix=");
        query.push_str(&uri_encode_bytes(self.prefix.as_bytes(), true));
        query.push_str(&uri_encode_bytes(relative_prefix, true));
        if let Some(key) = start_after {
            query.push_str("&start-after=");
            query.push_str(&uri_encode_bytes(key, true));
        }
        if let Some(token) = continuation {
            query.push_str("&continuation-token=");
            query.push_str(&uri_encode(token, true));
        }
        url.set_query(Some(&query));
        self.signed_request(http::Method::GET, &url)
    }

    /// Executes one already-admitted physical attempt. This deliberately does
    /// not issue a second authorization decision: the Driver must check its
    /// stop/deadline, register a DispatchTicket and call
    /// authorize_browser_attempt immediately before entering this future.
    /// Every success/failure must consume that ticket, then check completion.
    pub(crate) async fn execute_browser_attempt(
        &self,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        self.http.execute(request).await
    }

    /// The mounted prefix this client is contained to, with no leading slash
    /// and a trailing slash when it is not the bucket root.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    fn bucket_url(&self, bucket: &str) -> Result<Url, RemoteDiscoveryError> {
        let mut url = self.endpoint.clone();
        match self.addressing {
            Addressing::PathStyle => {
                let base = url.path().trim_end_matches('/').to_owned();
                url.set_path(&format!("{base}/{bucket}/"));
            }
            Addressing::VirtualHostedStyle => {
                let host = url
                    .host_str()
                    .ok_or_else(|| {
                        RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest)
                    })?
                    .to_owned();
                url.set_host(Some(&format!("{bucket}.{host}")))
                    .map_err(|_| {
                        RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest)
                    })?;
                if url.path().is_empty() {
                    url.set_path("/");
                }
            }
        }
        url.set_query(None);
        url.set_fragment(None);
        Ok(url)
    }

    fn mounted_bucket(&self) -> Result<&str, RemoteDiscoveryError> {
        self.bucket
            .as_deref()
            .ok_or_else(|| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::Unsupported))
    }

    /// One page of the account's buckets: AWS pages through its own
    /// continuation token, other endpoints answer one bounded snapshot.
    pub async fn discover_buckets(
        &self,
        name_prefix: Option<&str>,
        page_size: usize,
        continuation_token: Option<&str>,
    ) -> Result<BucketDiscoveryResult, RemoteDiscoveryError> {
        if !(1..=MAX_BUCKET_DISCOVERY_PAGE_SIZE).contains(&page_size)
            || name_prefix.is_some_and(|prefix| !is_valid_bucket_prefix(prefix))
            || continuation_token
                .is_some_and(|token| token.is_empty() || token.len() > MAX_TOKEN_BYTES)
        {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::BucketDiscovery);
        let mut url = self.endpoint.clone();
        url.set_query(None);
        if self.aws_regional {
            let mut query = url.query_pairs_mut();
            query.append_pair("max-buckets", &page_size.to_string());
            if let Some(prefix) = name_prefix {
                query.append_pair("prefix", prefix);
            }
            if let Some(token) = continuation_token {
                query.append_pair("continuation-token", token);
            }
        } else if continuation_token.is_some() {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let body = match self.get(url, &mut summary).await {
            Ok(body) => body,
            Err(error) => return Err(self.fail(error, summary)),
        };
        summary.list_pages = 1;
        let parsed = match parse_bucket_list(&body) {
            Ok(parsed) => parsed,
            Err(error) => return Err(self.fail(error, summary)),
        };
        let mut buckets: Vec<BucketCandidate> = parsed
            .buckets
            .into_iter()
            .filter(|bucket| name_prefix.is_none_or(|prefix| bucket.name.starts_with(prefix)))
            .collect();
        buckets.sort_by(|left, right| left.name.cmp(&right.name));
        buckets.dedup_by(|left, right| left.name == right.name);
        summary.list_items = buckets.len() as u64;
        let (buckets, has_more, continuation, paging) = if self.aws_regional {
            let token = parsed.continuation_token;
            let overflow = buckets.len() > page_size;
            buckets.truncate(page_size);
            (
                buckets,
                token.is_some() || overflow,
                token,
                BucketPagingSemantics::ServiceContinuation,
            )
        } else {
            buckets.truncate(page_size);
            (buckets, false, None, BucketPagingSemantics::BoundedSnapshot)
        };
        Ok(BucketDiscoveryResult {
            page: BucketDiscoveryPage {
                connection_revision: self.connection_revision.clone(),
                buckets,
                paging,
                has_more,
            },
            continuation_token: continuation,
            remote_read_summary: summary,
        })
    }

    /// Only the AWS-reported region of one bucket. AWS discloses
    /// `x-amz-bucket-region` even on a denied HeadBucket, so readability is
    /// deliberately not inferred from a resolved region.
    pub async fn resolve_aws_bucket_region(
        &self,
        bucket: &str,
    ) -> Result<BucketRegionResolution, RemoteDiscoveryError> {
        if !self.aws_regional {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::Unsupported,
            ));
        }
        if !is_valid_bucket(bucket, self.addressing) {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::BucketRegionResolution);
        let url = self.bucket_url(bucket)?;
        let response = match self.head(url, &mut summary).await {
            Ok(response) => response,
            Err(error) => return Err(self.fail(error, summary)),
        };
        let region = response
            .headers
            .get("x-amz-bucket-region")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .filter(|region| is_valid_region(region));
        match region {
            Some(region) => Ok(BucketRegionResolution {
                connection_revision: self.connection_revision.clone(),
                region,
                remote_read_summary: summary,
            }),
            None => Err(self.fail(
                RemoteDiscoveryError::new(match response.status {
                    404 => RemoteDiscoveryErrorCode::NotFound,
                    401 | 403 => RemoteDiscoveryErrorCode::Unauthorized,
                    _ => RemoteDiscoveryErrorCode::ProtocolViolation,
                }),
                summary,
            )),
        }
    }

    /// One bounded HeadBucket against the mounted bucket. It proves that the
    /// exact Connection Revision can reach the bucket, nothing about the
    /// prefix or any object.
    pub async fn check_mounted_root(&self) -> Result<RemoteReadSummary, RemoteDiscoveryError> {
        let bucket = self.mounted_bucket()?;
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::MountedRootCheck);
        let url = self.bucket_url(bucket)?;
        let response = match self.head(url, &mut summary).await {
            Ok(response) => response,
            Err(error) => return Err(self.fail(error, summary)),
        };
        match response.status {
            200 => Ok(summary),
            404 => Err(self.fail(
                RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::NotFound),
                summary,
            )),
            401 | 403 => Err(self.fail(
                RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::Unauthorized),
                summary,
            )),
            _ => Err(self.fail(
                RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::ProtocolViolation),
                summary,
            )),
        }
    }

    /// The immediate children of one contained directory through one bounded
    /// ListObjectsV2 page. `relative_prefix` is relative to the mounted
    /// prefix; an empty string is the mounted root itself.
    pub async fn list_directory(
        &self,
        relative_prefix: &str,
        page_size: usize,
        continuation_token: Option<&str>,
    ) -> Result<RemoteDirectoryPage, RemoteDiscoveryError> {
        self.list_directory_until_stopped(relative_prefix, page_size, continuation_token, &|| false)
            .await
    }

    pub(crate) async fn list_directory_until_stopped(
        &self,
        relative_prefix: &str,
        page_size: usize,
        continuation_token: Option<&str>,
        stopped: &(dyn Fn() -> bool + Sync),
    ) -> Result<RemoteDirectoryPage, RemoteDiscoveryError> {
        let bucket = self.mounted_bucket()?;
        if !(1..=MAX_DIRECTORY_PAGE_SIZE).contains(&page_size)
            || continuation_token
                .is_some_and(|token| token.is_empty() || token.len() > MAX_TOKEN_BYTES)
        {
            return Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::InvalidRequest,
            ));
        }
        let absolute_prefix = contained_prefix(&self.prefix, relative_prefix)?;
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::LiveRead);
        let mut url = self.bucket_url(bucket)?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("list-type", "2");
            query.append_pair("delimiter", "/");
            query.append_pair("max-keys", &page_size.to_string());
            if !absolute_prefix.is_empty() {
                query.append_pair("prefix", &absolute_prefix);
            }
            if let Some(token) = continuation_token {
                query.append_pair("continuation-token", token);
            }
        }
        let body = match self.get_until_stopped(url, &mut summary, stopped).await {
            Ok(body) => body,
            Err(error) => return Err(self.fail(error, summary)),
        };
        let parsed = match parse_object_list(&body, &absolute_prefix) {
            Ok(parsed) => parsed,
            Err(error) => return Err(self.fail(error, summary)),
        };
        let mut entries = parsed.entries;
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        entries.dedup_by(|left, right| {
            left.relative_path == right.relative_path && left.kind == right.kind
        });
        let entries = entries
            .into_iter()
            .map(|entry| RemoteDirectoryEntry {
                relative_path: if relative_prefix.is_empty() {
                    entry.name.clone()
                } else {
                    format!("{}/{}", relative_prefix.trim_end_matches('/'), entry.name)
                },
                name: entry.name,
                kind: entry.kind,
            })
            .collect();
        if parsed.truncated && parsed.continuation_token.is_none() {
            return Err(self.fail(
                RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::ProtocolViolation),
                summary,
            ));
        }
        Ok(RemoteDirectoryPage {
            entries,
            continuation_token: parsed
                .truncated
                .then_some(parsed.continuation_token)
                .flatten(),
        })
    }

    /// Whether one contained object exists, by HeadObject. A format marker
    /// probe for directory recognition; it reads no bytes.
    pub async fn object_exists(&self, relative_key: &str) -> Result<bool, RemoteDiscoveryError> {
        let bucket = self.mounted_bucket()?;
        let key = contained_key(&self.prefix, relative_key)?;
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::LiveRead);
        let mut url = self.bucket_url(bucket)?;
        {
            let base = url.path().trim_end_matches('/').to_owned();
            url.set_path(&format!("{base}/{key}"));
        }
        let response = self
            .head(url, &mut summary)
            .await
            .map_err(|error| self.fail(error, summary.clone()))?;
        match response.status {
            200 => Ok(true),
            404 => Ok(false),
            401 | 403 => Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::Unauthorized,
            )),
            _ => Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::ProtocolViolation,
            )),
        }
    }

    /// Whether any object key starts with one contained prefix, by a single
    /// one-key ListObjectsV2. Used for directory-marker recognition rules.
    pub async fn prefix_has_object(
        &self,
        relative_prefix: &str,
        accept: impl Fn(&str) -> bool,
    ) -> Result<bool, RemoteDiscoveryError> {
        let bucket = self.mounted_bucket()?;
        let absolute_prefix = contained_prefix(&self.prefix, relative_prefix)?;
        let mut summary = RemoteReadSummary::new(RemoteDiscoveryOperation::LiveRead);
        let mut url = self.bucket_url(bucket)?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("list-type", "2");
            query.append_pair("max-keys", "8");
            if !absolute_prefix.is_empty() {
                query.append_pair("prefix", &absolute_prefix);
            }
        }
        let body = self
            .get(url, &mut summary)
            .await
            .map_err(|error| self.fail(error, summary.clone()))?;
        let parsed = parse_object_list(&body, &absolute_prefix)?;
        Ok(parsed
            .keys
            .iter()
            .any(|key| accept(key.strip_prefix(absolute_prefix.as_str()).unwrap_or(key))))
    }

    fn fail(
        &self,
        error: RemoteDiscoveryError,
        mut summary: RemoteReadSummary,
    ) -> RemoteDiscoveryError {
        summary.outcome = RemoteReadOutcome::Failed;
        error.with_summary(summary)
    }

    async fn get(
        &self,
        url: Url,
        summary: &mut RemoteReadSummary,
    ) -> Result<Vec<u8>, RemoteDiscoveryError> {
        self.get_until_stopped(url, summary, &|| false).await
    }

    async fn get_until_stopped(
        &self,
        url: Url,
        summary: &mut RemoteReadSummary,
        stopped: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<u8>, RemoteDiscoveryError> {
        let response = self
            .dispatch(http::Method::GET, url, summary, stopped)
            .await?;
        match response.status {
            200 => Ok(response.body),
            401 | 403 => Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::Unauthorized,
            )),
            404 => Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::NotFound,
            )),
            _ => Err(RemoteDiscoveryError::new(
                RemoteDiscoveryErrorCode::ProtocolViolation,
            )),
        }
    }

    async fn head(
        &self,
        url: Url,
        summary: &mut RemoteReadSummary,
    ) -> Result<DispatchedResponse, RemoteDiscoveryError> {
        self.dispatch(http::Method::HEAD, url, summary, &|| false)
            .await
    }

    /// One logical request, at most `REQUEST_ATTEMPTS` HTTP attempts. Only a
    /// transport failure, a throttled reply or a server error is retried.
    async fn dispatch(
        &self,
        method: http::Method,
        url: Url,
        summary: &mut RemoteReadSummary,
        stopped: &(dyn Fn() -> bool + Sync),
    ) -> Result<DispatchedResponse, RemoteDiscoveryError> {
        summary.logical_requests += 1;
        let mut attempt = 0;
        loop {
            if stopped() {
                return Err(RemoteDiscoveryError::new(
                    RemoteDiscoveryErrorCode::OperationExpired,
                ));
            }
            (self.authorize)().map_err(map_lease_error)?;
            attempt += 1;
            summary.http_attempts += 1;
            let request = self.signed_request(method.clone(), &url)?;
            let outcome = match self.http.execute(request).await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    let headers = response.headers().clone();
                    let body = if method == http::Method::HEAD {
                        Vec::new()
                    } else {
                        let bytes = response.bytes().await.map_err(|_| {
                            RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::EndpointUnavailable)
                        })?;
                        summary.wire_body_bytes += bytes.len() as u64;
                        if bytes.len() > MAX_RESPONSE_BYTES {
                            summary.limiting_axis = Some(RemoteReadLimitingAxis::WireBodyBytes);
                            summary.byte_limited = true;
                            return Err(RemoteDiscoveryError::new(
                                RemoteDiscoveryErrorCode::ResponseTooLarge,
                            ));
                        }
                        bytes.to_vec()
                    };
                    Ok(DispatchedResponse {
                        status,
                        headers,
                        body,
                    })
                }
                Err(error) => Err(if error.is_timeout() {
                    RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::OperationExpired)
                } else {
                    RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::EndpointUnavailable)
                }),
            };
            match outcome {
                Ok(response) if response.status == 429 || response.status == 503 => {
                    if attempt >= REQUEST_ATTEMPTS {
                        summary.limiting_axis = Some(RemoteReadLimitingAxis::HttpAttempts);
                        return Err(RemoteDiscoveryError::new(
                            RemoteDiscoveryErrorCode::Throttled,
                        ));
                    }
                    summary.retries += 1;
                    summary.throttling_retries += 1;
                }
                Ok(response) if response.status >= 500 => {
                    if attempt >= REQUEST_ATTEMPTS {
                        summary.limiting_axis = Some(RemoteReadLimitingAxis::HttpAttempts);
                        return Err(RemoteDiscoveryError::new(
                            RemoteDiscoveryErrorCode::EndpointUnavailable,
                        ));
                    }
                    summary.retries += 1;
                }
                Ok(response) => return Ok(response),
                Err(error) => {
                    if attempt >= REQUEST_ATTEMPTS {
                        summary.limiting_axis = Some(RemoteReadLimitingAxis::HttpAttempts);
                        return Err(error);
                    }
                    summary.retries += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(150 * u64::from(attempt))).await;
        }
    }

    fn signed_request(
        &self,
        method: http::Method,
        url: &Url,
    ) -> Result<reqwest::Request, RemoteDiscoveryError> {
        let mut request = reqwest::Request::new(method.clone(), url.clone());
        let host = url
            .host_str()
            .ok_or_else(|| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest))?
            .to_owned();
        let host = match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        };
        let headers = request.headers_mut();
        headers.insert(
            http::header::HOST,
            http::HeaderValue::from_str(&host)
                .map_err(|_| RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest))?,
        );
        headers.insert(
            http::header::ACCEPT_ENCODING,
            http::HeaderValue::from_static("identity"),
        );
        if let Some(credential) = &self.credential {
            let now = chrono::Utc::now();
            sign_v4(
                headers,
                &method,
                url,
                credential,
                &self.signing_region,
                &now.format("%Y%m%dT%H%M%SZ").to_string(),
            )?;
        }
        Ok(request)
    }
}

struct DispatchedResponse {
    status: u16,
    headers: http::HeaderMap,
    body: Vec<u8>,
}

fn map_lease_error(error: AccessLeaseError) -> RemoteDiscoveryError {
    match error {
        AccessLeaseError::Revoked => RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::Revoked),
        AccessLeaseError::Expired => RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::Expired),
    }
}

// ---------------------------------------------------------------------------
// SigV4
// ---------------------------------------------------------------------------

const EMPTY_PAYLOAD_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Sign one request with AWS Signature Version 4 for the `s3` service. The
/// payload is always empty here (GET and HEAD), so the canonical payload hash
/// is the digest of nothing.
fn sign_v4(
    headers: &mut http::HeaderMap,
    method: &http::Method,
    url: &Url,
    credential: &SigningCredential,
    region: &str,
    amz_date: &str,
) -> Result<(), RemoteDiscoveryError> {
    let invalid = || RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::InvalidRequest);
    headers.insert(
        "x-amz-date",
        http::HeaderValue::from_str(amz_date).map_err(|_| invalid())?,
    );
    headers.insert(
        "x-amz-content-sha256",
        http::HeaderValue::from_static(EMPTY_PAYLOAD_SHA256),
    );
    if let Some(token) = &credential.session_token {
        headers.insert(
            "x-amz-security-token",
            http::HeaderValue::from_str(token).map_err(|_| invalid())?,
        );
    }
    let mut canonical_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(name, value)| {
            let name = name.as_str().to_ascii_lowercase();
            if name == "host" || name == "range" || name.starts_with("x-amz-") {
                Some((name, value.to_str().ok()?.trim().to_owned()))
            } else {
                None
            }
        })
        .collect();
    canonical_headers.sort();
    let signed_headers = canonical_headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let canonical_uri = canonical_uri(url.path());
    let canonical_query = canonical_query(url);
    let mut canonical_request = format!("{method}\n{canonical_uri}\n{canonical_query}\n");
    for (name, value) in &canonical_headers {
        canonical_request.push_str(&format!("{name}:{value}\n"));
    }
    canonical_request.push('\n');
    canonical_request.push_str(&signed_headers);
    canonical_request.push('\n');
    canonical_request.push_str(EMPTY_PAYLOAD_SHA256);
    let date = &amz_date[..8];
    let scope = format!("{date}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex::encode(Sha256::digest(canonical_request.as_bytes()))
    );
    let k_date = hmac_sha256(
        format!("AWS4{}", credential.secret_access_key).as_bytes(),
        date.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        credential.access_key_id
    );
    headers.insert(
        http::header::AUTHORIZATION,
        http::HeaderValue::from_str(&authorization).map_err(|_| invalid())?,
    );
    Ok(())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// AWS URI encoding: unreserved bytes pass, everything else is `%XX`.
fn uri_encode(input: &str, encode_slash: bool) -> String {
    uri_encode_bytes(input.as_bytes(), encode_slash)
}

fn uri_encode_bytes(input: &[u8], encode_slash: bool) -> String {
    let mut output = String::with_capacity(input.len());
    for &byte in input {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                output.push(byte as char)
            }
            b'/' if !encode_slash => output.push('/'),
            _ => output.push_str(&format!("%{byte:02X}")),
        }
    }
    output
}

/// The canonical URI: the already percent-encoded wire path is decoded once
/// and each segment re-encoded, so a key containing `+` or a space signs the
/// same way S3 reads it.
fn canonical_uri(path: &str) -> String {
    let decoded = percent_decode(path);
    if decoded.is_empty() {
        return "/".into();
    }
    uri_encode(&decoded, false)
}

fn percent_decode(input: &str) -> String {
    String::from_utf8_lossy(&percent_decode_bytes(input, false)).into_owned()
}

fn canonical_query(url: &Url) -> String {
    // query_pairs() uses replacement characters for non-UTF-8 keys. Signing
    // must cover the same exact bytes sent in StartAfter/prefix instead.
    let mut pairs = url
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (
                uri_encode_bytes(&percent_decode_bytes(key, true), true),
                uri_encode_bytes(&percent_decode_bytes(value, true), true),
            )
        })
        .collect::<Vec<_>>();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent_decode_bytes(input: &str, form_plus: bool) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = (bytes[index] == b'%' && index + 2 < bytes.len())
            .then(|| hex_pair(bytes[index + 1], bytes[index + 2]))
            .flatten();
        match escaped {
            Some(value) => {
                output.push(value);
                index += 3;
            }
            None => {
                output.push(if form_plus && bytes[index] == b'+' {
                    b' '
                } else {
                    bytes[index]
                });
                index += 1;
            }
        }
    }
    output
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    let high = (high as char).to_digit(16)?;
    let low = (low as char).to_digit(16)?;
    Some((high * 16 + low) as u8)
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn is_valid_region(region: &str) -> bool {
    !region.is_empty()
        && region.len() <= 64
        && region
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn is_valid_bucket(bucket: &str, addressing: Addressing) -> bool {
    let bytes = bucket.as_bytes();
    if bytes.len() < 3 || bytes.len() > 63 {
        return false;
    }
    let charset = bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'.'
    });
    let ends = bytes[0].is_ascii_alphanumeric() && bytes[bytes.len() - 1].is_ascii_alphanumeric();
    let dotted = bucket.contains('.');
    charset && ends && !bucket.contains("..") && (addressing == Addressing::PathStyle || !dotted)
}

fn is_valid_bucket_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && prefix.len() <= 63
        && prefix.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'.'
        })
}

fn valid_path_component(component: &str) -> bool {
    !component.is_empty()
        && component != "."
        && component != ".."
        && component.len() <= 255
        && !component.chars().any(char::is_control)
}

/// A mounted prefix without leading slash and with one trailing slash unless
/// it is empty.
fn normalize_prefix(prefix: &str) -> Result<String, RemoteDiscoveryError> {
    let trimmed = prefix.trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > MAX_KEY_BYTES || !trimmed.split('/').all(valid_path_component) {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    Ok(format!("{trimmed}/"))
}

/// The absolute listing prefix of one contained directory.
fn contained_prefix(mounted: &str, relative: &str) -> Result<String, RemoteDiscoveryError> {
    let relative = relative.trim_matches('/');
    if relative.is_empty() {
        return Ok(mounted.to_owned());
    }
    if !relative.split('/').all(valid_path_component) {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    let absolute = format!("{mounted}{relative}/");
    if absolute.len() > MAX_KEY_BYTES {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    Ok(absolute)
}

fn contained_key(mounted: &str, relative: &str) -> Result<String, RemoteDiscoveryError> {
    let relative = relative.trim_start_matches('/');
    if relative.is_empty()
        || relative.ends_with('/')
        || !relative.split('/').all(valid_path_component)
    {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    let key = format!("{mounted}{relative}");
    if key.len() > MAX_KEY_BYTES {
        return Err(RemoteDiscoveryError::new(
            RemoteDiscoveryErrorCode::InvalidRequest,
        ));
    }
    Ok(key)
}

// ---------------------------------------------------------------------------
// XML
// ---------------------------------------------------------------------------

struct ParsedBucketList {
    buckets: Vec<BucketCandidate>,
    continuation_token: Option<String>,
}

fn parse_bucket_list(body: &[u8]) -> Result<ParsedBucketList, RemoteDiscoveryError> {
    let violation = || RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::ProtocolViolation);
    let mut reader = Reader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut saw_root = false;
    let mut in_bucket = false;
    let mut name: Option<String> = None;
    let mut region: Option<String> = None;
    let mut field: Option<&'static str> = None;
    let mut text = String::new();
    let mut buckets = Vec::new();
    let mut continuation_token = None;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(start)) => match start.local_name().as_ref() {
                b"ListAllMyBucketsResult" | b"ListBucketsResult" => saw_root = true,
                b"Bucket" => {
                    if in_bucket {
                        return Err(violation());
                    }
                    in_bucket = true;
                    name = None;
                    region = None;
                }
                b"Name" if in_bucket => {
                    field = Some("name");
                    text.clear();
                }
                b"BucketRegion" if in_bucket => {
                    field = Some("region");
                    text.clear();
                }
                b"ContinuationToken" | b"NextContinuationToken" if !in_bucket => {
                    field = Some("token");
                    text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(value)) => {
                if field.is_some() {
                    let decoded = value.decode().map_err(|_| violation())?;
                    let decoded = quick_xml::escape::unescape(&decoded).map_err(|_| violation())?;
                    text.push_str(&decoded);
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::CData(value)) => {
                if field.is_some() {
                    text.push_str(&String::from_utf8_lossy(value.as_ref()));
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if field.is_some() {
                    text.push(resolve_entity(&reference).ok_or_else(violation)?);
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                b"Name" if field == Some("name") => {
                    name = Some(std::mem::take(&mut text));
                    field = None;
                }
                b"BucketRegion" if field == Some("region") => {
                    region = Some(std::mem::take(&mut text));
                    field = None;
                }
                b"ContinuationToken" | b"NextContinuationToken" if field == Some("token") => {
                    let token = std::mem::take(&mut text);
                    field = None;
                    if !token.is_empty() {
                        continuation_token = Some(token);
                    }
                }
                b"Bucket" if in_bucket => {
                    in_bucket = false;
                    let Some(name) = name.take() else {
                        return Err(violation());
                    };
                    if !is_valid_bucket(&name, Addressing::PathStyle) {
                        return Err(violation());
                    }
                    buckets.push(BucketCandidate {
                        name,
                        region: region.take().filter(|region| is_valid_region(region)),
                    });
                    if buckets.len() > MAX_BUCKETS {
                        return Err(RemoteDiscoveryError::new(
                            RemoteDiscoveryErrorCode::ResponseTooLarge,
                        ));
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(violation()),
        }
        buffer.clear();
    }
    if !saw_root || in_bucket {
        return Err(violation());
    }
    Ok(ParsedBucketList {
        buckets,
        continuation_token,
    })
}

struct ParsedObjectList {
    entries: Vec<RemoteDirectoryEntry>,
    keys: Vec<String>,
    continuation_token: Option<String>,
    truncated: bool,
}

fn parse_object_list(
    body: &[u8],
    absolute_prefix: &str,
) -> Result<ParsedObjectList, RemoteDiscoveryError> {
    let violation = || RemoteDiscoveryError::new(RemoteDiscoveryErrorCode::ProtocolViolation);
    let mut reader = Reader::from_reader(body);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut saw_root = false;
    let mut in_contents = false;
    let mut in_common_prefix = false;
    let mut field: Option<&'static str> = None;
    let mut text = String::new();
    let mut entries = Vec::new();
    let mut keys = Vec::new();
    let mut continuation_token = None;
    let mut truncated = false;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(start)) => match start.local_name().as_ref() {
                b"ListBucketResult" => saw_root = true,
                b"Contents" => {
                    if in_contents || in_common_prefix {
                        return Err(violation());
                    }
                    in_contents = true;
                }
                b"CommonPrefixes" => {
                    if in_contents || in_common_prefix {
                        return Err(violation());
                    }
                    in_common_prefix = true;
                }
                b"Key" if in_contents => {
                    field = Some("key");
                    text.clear();
                }
                b"Prefix" if in_common_prefix => {
                    field = Some("prefix");
                    text.clear();
                }
                b"NextContinuationToken" if !in_contents && !in_common_prefix => {
                    field = Some("token");
                    text.clear();
                }
                b"IsTruncated" if !in_contents && !in_common_prefix => {
                    field = Some("truncated");
                    text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(value)) => {
                if field.is_some() {
                    let decoded = value.decode().map_err(|_| violation())?;
                    let decoded = quick_xml::escape::unescape(&decoded).map_err(|_| violation())?;
                    text.push_str(&decoded);
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::CData(value)) => {
                if field.is_some() {
                    text.push_str(&String::from_utf8_lossy(value.as_ref()));
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if field.is_some() {
                    text.push(resolve_entity(&reference).ok_or_else(violation)?);
                    if text.len() > MAX_TOKEN_BYTES {
                        return Err(violation());
                    }
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                b"Key" if field == Some("key") => {
                    let key = std::mem::take(&mut text);
                    field = None;
                    if keys.len() >= MAX_LIST_ITEMS {
                        return Err(RemoteDiscoveryError::new(
                            RemoteDiscoveryErrorCode::ResponseTooLarge,
                        ));
                    }
                    if let Some(name) = immediate_child(&key, absolute_prefix, false) {
                        entries.push(RemoteDirectoryEntry {
                            name: name.clone(),
                            relative_path: name,
                            kind: RemoteDirectoryEntryKind::File,
                        });
                    }
                    keys.push(key);
                }
                b"Prefix" if field == Some("prefix") => {
                    let prefix = std::mem::take(&mut text);
                    field = None;
                    if let Some(name) = immediate_child(&prefix, absolute_prefix, true) {
                        entries.push(RemoteDirectoryEntry {
                            name: name.clone(),
                            relative_path: name,
                            kind: RemoteDirectoryEntryKind::Directory,
                        });
                    }
                    if entries.len() > MAX_LIST_ITEMS {
                        return Err(RemoteDiscoveryError::new(
                            RemoteDiscoveryErrorCode::ResponseTooLarge,
                        ));
                    }
                }
                b"NextContinuationToken" if field == Some("token") => {
                    let token = std::mem::take(&mut text);
                    field = None;
                    if !token.is_empty() {
                        continuation_token = Some(token);
                    }
                }
                b"IsTruncated" if field == Some("truncated") => {
                    let value = std::mem::take(&mut text);
                    field = None;
                    truncated = match value.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => return Err(violation()),
                    };
                }
                b"Contents" if in_contents => in_contents = false,
                b"CommonPrefixes" if in_common_prefix => in_common_prefix = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(violation()),
        }
        buffer.clear();
    }
    if !saw_root || in_contents || in_common_prefix {
        return Err(violation());
    }
    Ok(ParsedObjectList {
        entries,
        keys,
        continuation_token,
        truncated,
    })
}

/// A predefined or numeric character reference inside element text; S3
/// escapes `&`, `<` and `>` in keys and tokens this way.
fn resolve_entity(reference: &quick_xml::events::BytesRef<'_>) -> Option<char> {
    if let Ok(Some(character)) = reference.resolve_char_ref() {
        return Some(character);
    }
    match reference.decode().ok()?.as_ref() {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

/// The name of one immediate child under `absolute_prefix`, or `None` for the
/// prefix's own placeholder object, a nested key or anything a listing must
/// not publish as a name.
fn immediate_child(key: &str, absolute_prefix: &str, directory: bool) -> Option<String> {
    let remainder = key.strip_prefix(absolute_prefix)?;
    let remainder = if directory {
        remainder.strip_suffix('/')?
    } else {
        remainder
    };
    if remainder.is_empty() || remainder.contains('/') || !valid_path_component(remainder) {
        return None;
    }
    Some(remainder.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigv4_reproduces_the_documented_s3_get_object_signature() {
        // Amazon S3's own worked example for an Authorization-header GET with
        // an empty payload: examplebucket/test.txt on 2013-05-24, us-east-1.
        let credential = SigningCredential {
            access_key_id: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            session_token: None,
        };
        let url: Url = "https://examplebucket.s3.amazonaws.com/test.txt"
            .parse()
            .unwrap();
        let mut headers = http::HeaderMap::new();
        headers.insert(
            http::header::HOST,
            http::HeaderValue::from_static("examplebucket.s3.amazonaws.com"),
        );
        headers.insert(
            http::header::RANGE,
            http::HeaderValue::from_static("bytes=0-9"),
        );
        sign_v4(
            &mut headers,
            &http::Method::GET,
            &url,
            &credential,
            "us-east-1",
            "20130524T000000Z",
        )
        .unwrap();
        let authorization = headers[http::header::AUTHORIZATION].to_str().unwrap();
        assert_eq!(
            authorization,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn canonical_uri_and_query_encode_the_way_s3_reads_them() {
        assert_eq!(canonical_uri("/a%20b/c+d"), "/a%20b/c%2Bd");
        assert_eq!(canonical_uri(""), "/");
        assert_eq!(
            uri_encode("prefix/with space", true),
            "prefix%2Fwith%20space"
        );
        let url: Url = "https://example.test/?start-after=%FF%00%25%2B&prefix=with+space"
            .parse()
            .unwrap();
        assert_eq!(
            canonical_query(&url),
            "prefix=with%20space&start-after=%FF%00%25%2B"
        );
    }

    #[test]
    fn bucket_lists_publish_only_valid_names_and_a_bounded_token() {
        let body = b"<?xml version=\"1.0\"?><ListAllMyBucketsResult><Buckets><Bucket><Name>warehouse</Name><BucketRegion>us-west-2</BucketRegion></Bucket><Bucket><Name>archive-cold</Name></Bucket></Buckets><ContinuationToken>next-page</ContinuationToken></ListAllMyBucketsResult>";
        let parsed = parse_bucket_list(body).unwrap();
        assert_eq!(parsed.continuation_token.as_deref(), Some("next-page"));
        assert_eq!(
            parsed.buckets,
            [
                BucketCandidate {
                    name: "warehouse".into(),
                    region: Some("us-west-2".into())
                },
                BucketCandidate {
                    name: "archive-cold".into(),
                    region: None
                },
            ]
        );
        assert!(parse_bucket_list(b"<Other/>").is_err());
        assert!(parse_bucket_list(b"<ListAllMyBucketsResult><Buckets><Bucket><Name>UPPER</Name></Bucket></Buckets></ListAllMyBucketsResult>").is_err());
    }

    #[test]
    fn object_lists_publish_immediate_children_under_the_contained_prefix() {
        let body = b"<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>t&amp;1</NextContinuationToken><Contents><Key>tables/</Key></Contents><Contents><Key>tables/orders.parquet</Key></Contents><Contents><Key>tables/nested/deep.parquet</Key></Contents><CommonPrefixes><Prefix>tables/archived_orders/</Prefix></CommonPrefixes></ListBucketResult>";
        let parsed = parse_object_list(body, "tables/").unwrap();
        assert!(parsed.truncated);
        assert_eq!(parsed.continuation_token.as_deref(), Some("t&1"));
        assert_eq!(
            parsed.entries,
            [
                RemoteDirectoryEntry {
                    name: "orders.parquet".into(),
                    relative_path: "orders.parquet".into(),
                    kind: RemoteDirectoryEntryKind::File
                },
                RemoteDirectoryEntry {
                    name: "archived_orders".into(),
                    relative_path: "archived_orders".into(),
                    kind: RemoteDirectoryEntryKind::Directory
                },
            ]
        );
        assert_eq!(parsed.keys.len(), 3);
        assert!(
            parse_object_list(
                b"<ListBucketResult><IsTruncated>maybe</IsTruncated></ListBucketResult>",
                ""
            )
            .is_err()
        );
    }

    #[test]
    fn prefixes_and_keys_stay_contained() {
        assert_eq!(
            normalize_prefix("/warehouse/tables/").unwrap(),
            "warehouse/tables/"
        );
        assert_eq!(normalize_prefix("").unwrap(), "");
        assert!(normalize_prefix("a/../b").is_err());
        assert_eq!(
            contained_prefix("warehouse/", "orders").unwrap(),
            "warehouse/orders/"
        );
        assert_eq!(contained_prefix("warehouse/", "").unwrap(), "warehouse/");
        assert!(contained_prefix("warehouse/", "../secret").is_err());
        assert_eq!(
            contained_key("warehouse/", "orders/_log/0.json").unwrap(),
            "warehouse/orders/_log/0.json"
        );
        assert!(contained_key("warehouse/", "orders/").is_err());
    }

    #[test]
    fn bucket_urls_follow_the_connection_addressing() {
        let client = S3DiscoveryClient::for_test(
            "https://s3.us-east-1.amazonaws.com/".parse().unwrap(),
            Some("warehouse"),
            "",
        );
        assert_eq!(
            client.bucket_url("warehouse").unwrap().as_str(),
            "https://s3.us-east-1.amazonaws.com/warehouse/"
        );
        let mut hosted = S3DiscoveryClient::for_test(
            "https://s3.us-east-1.amazonaws.com/".parse().unwrap(),
            Some("warehouse"),
            "",
        );
        hosted.addressing = Addressing::VirtualHostedStyle;
        assert_eq!(
            hosted.bucket_url("warehouse").unwrap().as_str(),
            "https://warehouse.s3.us-east-1.amazonaws.com/"
        );
        assert!(is_valid_bucket("my-bucket", Addressing::PathStyle));
        assert!(!is_valid_bucket(
            "my.bucket",
            Addressing::VirtualHostedStyle
        ));
        assert!(!is_valid_bucket("ab", Addressing::PathStyle));
    }

    /// One scripted HTTP answer: status, headers and body.
    type ScriptedResponse = (u16, Vec<(String, String)>, String);

    /// One in-process HTTP/1.1 server answering scripted responses, so the
    /// client's request line, signing headers and retries are observed
    /// without any network.
    async fn scripted_server(
        responses: Vec<ScriptedResponse>,
    ) -> (Url, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, headers, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let read = socket.read(&mut chunk).await.unwrap();
                    request.extend_from_slice(&chunk[..read]);
                    if read == 0 || request.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                seen.push(String::from_utf8_lossy(&request).into_owned());
                let mut response = format!(
                    "HTTP/1.1 {status} Scripted\r\ncontent-length: {}\r\nconnection: close\r\n",
                    body.len()
                );
                for (name, value) in &headers {
                    response.push_str(&format!("{name}: {value}\r\n"));
                }
                response.push_str("\r\n");
                response.push_str(&body);
                socket.write_all(response.as_bytes()).await.unwrap();
                socket.shutdown().await.ok();
            }
            seen
        });
        (format!("http://127.0.0.1:{port}/").parse().unwrap(), handle)
    }

    #[test]
    fn directory_buckets_on_custom_aws_hosts_stay_refused() {
        let kind = |endpoint: &str, bucket: &str| {
            let mut client =
                S3DiscoveryClient::for_test(endpoint.parse().unwrap(), Some(bucket), "");
            client.aws_regional = false;
            client.bucket_kind()
        };
        let express = "https://s3express-usw2-az1.us-west-2.amazonaws.com/";
        assert_eq!(
            kind(express, "logs--usw2-az1--x-s3"),
            S3BucketKind::AwsDirectory
        );
        assert_eq!(kind(express, "logs"), S3BucketKind::Compatible);
        assert_eq!(
            kind("https://minio.example.test/", "logs--usw2-az1--x-s3"),
            S3BucketKind::Compatible
        );
    }

    #[tokio::test]
    async fn discovery_signs_every_request_and_retries_only_transient_failures() {
        let (endpoint, server) = scripted_server(vec![
            (503, vec![], String::new()),
            (
                200,
                vec![],
                "<ListAllMyBucketsResult><Buckets><Bucket><Name>b-two</Name></Bucket><Bucket><Name>a-one</Name></Bucket></Buckets></ListAllMyBucketsResult>".into(),
            ),
        ])
        .await;
        let mut client = S3DiscoveryClient::for_test(endpoint, None, "");
        client.aws_regional = false;
        let result = client.discover_buckets(None, 10, None).await.unwrap();
        assert_eq!(
            result
                .page
                .buckets
                .iter()
                .map(|bucket| bucket.name.as_str())
                .collect::<Vec<_>>(),
            ["a-one", "b-two"]
        );
        assert_eq!(result.page.paging, BucketPagingSemantics::BoundedSnapshot);
        assert!(!result.page.has_more);
        let summary = result.remote_read_summary;
        assert_eq!(
            (
                summary.logical_requests,
                summary.http_attempts,
                summary.retries,
                summary.throttling_retries
            ),
            (1, 2, 1, 1)
        );
        assert_eq!(summary.list_items, 2);
        assert_eq!(summary.cache_hit_requests + summary.cache_insertions, 0);
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("GET / HTTP/1.1"));
        assert!(
            requests[1]
                .to_ascii_lowercase()
                .contains("authorization: aws4-hmac-sha256 credential=akidexample/")
        );
        assert!(
            requests[1]
                .to_ascii_lowercase()
                .contains("x-amz-content-sha256: e3b0c442")
        );
    }

    #[tokio::test]
    async fn the_mounted_root_check_and_region_resolution_read_only_headers() {
        let (endpoint, server) = scripted_server(vec![
            (
                403,
                vec![("x-amz-bucket-region".into(), "eu-west-1".into())],
                String::new(),
            ),
            (200, vec![], String::new()),
        ])
        .await;
        let client = S3DiscoveryClient::for_test(endpoint, Some("warehouse"), "tables/");
        let resolution = client.resolve_aws_bucket_region("warehouse").await.unwrap();
        assert_eq!(resolution.region, "eu-west-1");
        assert_eq!(
            resolution.remote_read_summary.operation,
            RemoteDiscoveryOperation::BucketRegionResolution
        );
        let check = client.check_mounted_root().await.unwrap();
        assert_eq!(check.operation, RemoteDiscoveryOperation::MountedRootCheck);
        assert_eq!(check.wire_body_bytes, 0);
        let requests = server.await.unwrap();
        assert!(
            requests
                .iter()
                .all(|request| request.starts_with("HEAD /warehouse/ HTTP/1.1"))
        );
    }

    #[tokio::test]
    async fn directory_listing_names_children_relative_to_the_mounted_prefix() {
        let (endpoint, server) = scripted_server(vec![(
            200,
            vec![],
            "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>tables/orders/part-0.parquet</Key></Contents><CommonPrefixes><Prefix>tables/orders/_log/</Prefix></CommonPrefixes></ListBucketResult>".into(),
        )])
        .await;
        let client = S3DiscoveryClient::for_test(endpoint, Some("warehouse"), "tables/");
        let page = client.list_directory("orders", 100, None).await.unwrap();
        assert!(page.continuation_token.is_none());
        assert_eq!(
            page.entries,
            [
                RemoteDirectoryEntry {
                    name: "_log".into(),
                    relative_path: "orders/_log".into(),
                    kind: RemoteDirectoryEntryKind::Directory
                },
                RemoteDirectoryEntry {
                    name: "part-0.parquet".into(),
                    relative_path: "orders/part-0.parquet".into(),
                    kind: RemoteDirectoryEntryKind::File
                },
            ]
        );
        let requests = server.await.unwrap();
        let line = requests[0].lines().next().unwrap().to_owned();
        assert!(line.starts_with("GET /warehouse/?"), "{line}");
        assert!(line.contains("prefix=tables%2Forders%2F"));
        assert!(line.contains("delimiter=%2F"));
    }
}
