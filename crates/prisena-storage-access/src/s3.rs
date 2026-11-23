//! S3 Storage Access for the Host.

mod encoding;
mod listing;
mod location;
mod range;
mod request;
#[cfg(test)]
mod tests;
mod wire;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Utc};
use reqwest::header::{self, HeaderMap, HeaderName};
use reqwest::{Client, Method, Request, Response, StatusCode};
use zeroize::Zeroizing;

use crate::{
    Backend, BackendFuture, DirectoryBatch, EntryKind, EntryStat, IoContext, JOB_ACTIVE_RANGES,
    LimitAxis, ListRequest, ReadRangeRequest, RequestScope, RevisionWitness, StatKind, StatRequest,
    StorageAccess, StorageError, StorageFailure, StorageSessionHandle, StorageSessionKey, lock,
};

use listing::{MAX_LIST_BODY_BYTES, MAX_LIST_ITEMS, MAX_TOKEN_BYTES};
use range::{ObjectRange, decimal};
use request::{Endpoint, new_request, set_query};
use wire::{HttpWire, ResponseBody};

pub use location::{MAX_PREFIX_BYTES, S3Location, S3ObjectWitness};

const CONTROL_TIMEOUT: Duration = Duration::from_secs(15);
const RANGE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CREDENTIAL_BYTES: usize = 64 * 1024;
const MAX_ACCESS_KEY_BYTES: usize = 8 * 1024;
/// Browser admission ceiling for one LIST, including the bounded request,
/// response head, chunk estimates and interrupted read-ahead.
pub const S3_LIST_WIRE_CEILING: u64 = 10 * 1024 * 1024;

impl StorageAccess {
    pub fn install_s3_credential_source(
        &self,
        source: Arc<dyn S3CredentialSource>,
    ) -> Result<(), StorageFailure> {
        self.s3_credentials
            .set(source)
            .map_err(|_| StorageFailure::Internal)
    }

    pub fn s3_session(
        &self,
        key: StorageSessionKey,
        endpoint: S3Endpoint,
        transport: S3Transport,
        addressing: S3Addressing,
        use_vault: bool,
    ) -> Result<StorageSessionHandle, StorageError> {
        let source = self
            .s3_credentials
            .get()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let authentication = if use_vault {
            S3Authentication::Static(Arc::clone(source))
        } else {
            S3Authentication::SavedAnonymous(Arc::clone(source))
        };
        let backend = S3Backend::new(endpoint, transport, addressing, authentication)?;
        self.session(key, || backend)
    }

    /// Recheck the saved identity before a browse operation binds a
    /// Generation or issues any HTTP request. A static credential belongs
    /// to this Storage Operation.
    pub async fn prepare_s3_operation(
        &self,
        scope: RequestScope,
        use_vault: bool,
    ) -> Result<Option<SystemTime>, StorageError> {
        self.prepare_s3_authority(scope, use_vault, RevisionCheck::Current)
            .await
    }

    /// For a file bound by the native Open owner. Later reading operations
    /// retain the opened Revision and borrow the same still-live Binding.
    pub async fn prepare_opened_s3_source(
        &self,
        scope: RequestScope,
        use_vault: bool,
    ) -> Result<(), StorageError> {
        self.prepare_s3_authority(scope, use_vault, RevisionCheck::OpenedSource)
            .await
            .map(|_| ())
    }

    async fn prepare_s3_authority(
        &self,
        scope: RequestScope,
        use_vault: bool,
        revision_check: RevisionCheck,
    ) -> Result<Option<SystemTime>, StorageError> {
        let operation = self.sessions.operation(scope)?;
        let source = self
            .s3_credentials
            .get()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let source = Arc::clone(source);
        let reply = self
            .dispatch(operation, None, move |_, io| async move {
                crate::execute_call(&io, async {
                    let credential = io
                        .s3_state()
                        .authorize(&io, &source, use_vault, Some(revision_check))
                        .await?;
                    if let Some(credential) = credential {
                        credential.check_expiry()?;
                        Ok(credential.expires_at)
                    } else {
                        Ok(None)
                    }
                })
                .await
            })
            .await;
        if reply
            .as_ref()
            .is_err_and(|error| error.reason == StorageFailure::Revoked)
        {
            match revision_check {
                RevisionCheck::Current => {
                    // A superseded browse must retire without revoking a
                    // file already opened under the original live Binding.
                    self.drain_session(scope.session);
                    self.cancel_operation(scope.operation);
                }
                RevisionCheck::OpenedSource => self.revoke_session(scope.session),
            }
        }
        Ok(reply?.value)
    }
}

pub enum S3Endpoint {
    AwsRegional,
    Custom {
        base_url: String,
        signing_region: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3Transport {
    HttpsSystemTrust,
    HttpCleartext,
}

impl S3Transport {
    fn scheme(self) -> &'static str {
        match self {
            Self::HttpsSystemTrust => "https",
            Self::HttpCleartext => "http",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3Addressing {
    PathStyle,
    VirtualHostedStyle,
}

pub enum S3Authentication {
    Anonymous,
    SavedAnonymous(Arc<dyn S3CredentialSource>),
    Static(Arc<dyn S3CredentialSource>),
}

/// The native Settings owner resolves the original Binding and trust epoch
/// once per S3 operation on the bounded blocking pool.
pub trait S3CredentialSource: Send + Sync + 'static {
    fn authorize_anonymous_s3(&self, _key: &StorageSessionKey) -> Result<(), StorageFailure> {
        Err(StorageFailure::CredentialUnavailable)
    }

    fn read_s3_credentials(
        &self,
        key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure>;

    fn authorize_opened_anonymous_s3(
        &self,
        _key: &StorageSessionKey,
    ) -> Result<(), StorageFailure> {
        Err(StorageFailure::Revoked)
    }

    fn read_opened_s3_credentials(
        &self,
        _key: &StorageSessionKey,
    ) -> Result<S3StaticCredential, StorageFailure> {
        Err(StorageFailure::Revoked)
    }
}

pub struct S3StaticCredential {
    binding_id: String,
    access_key_id: Zeroizing<String>,
    secret_access_key: Zeroizing<String>,
    session_token: Option<Zeroizing<String>>,
    expires_at: Option<SystemTime>,
    expiry_deadline: Option<Instant>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RevisionCheck {
    Current,
    OpenedSource,
}

struct S3OperationAuthority {
    revision_check: RevisionCheck,
    credential: Option<S3StaticCredential>,
}

impl S3StaticCredential {
    pub fn new(
        binding_id: String,
        access_key_id: Zeroizing<String>,
        secret_access_key: Zeroizing<String>,
        session_token: Option<Zeroizing<String>>,
    ) -> Result<Self, StorageFailure> {
        if binding_id.is_empty()
            || access_key_id.is_empty()
            || access_key_id.len() > MAX_ACCESS_KEY_BYTES
            || !access_key_id
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'/' | b','))
            || secret_access_key.is_empty()
            || secret_access_key.len() > MAX_CREDENTIAL_BYTES
            || session_token.as_ref().is_some_and(|token| {
                token.is_empty()
                    || token.len() > MAX_CREDENTIAL_BYTES
                    || !token.bytes().all(|b| b.is_ascii_graphic())
            })
        {
            return Err(StorageFailure::CredentialUnavailable);
        }
        Ok(Self {
            binding_id,
            access_key_id,
            secret_access_key,
            session_token,
            expires_at: None,
            expiry_deadline: None,
        })
    }

    pub fn with_expiry(mut self, expires_at: Option<SystemTime>) -> Self {
        self.expires_at = expires_at;
        self.expiry_deadline = expires_at.and_then(|expiry| {
            Instant::now().checked_add(expiry.duration_since(SystemTime::now()).unwrap_or_default())
        });
        self
    }

    fn check_expiry(&self) -> Result<(), StorageFailure> {
        if self
            .expires_at
            .is_some_and(|expiry| SystemTime::now() >= expiry)
            || self
                .expiry_deadline
                .is_some_and(|expiry| Instant::now() >= expiry)
        {
            Err(StorageFailure::CredentialExpired)
        } else {
            Ok(())
        }
    }
}

/// One backend for an authorized Connection Revision. Each operation acquires
/// its own credential and keeps any clean HTTP connections inside that scope.
pub struct S3Backend {
    endpoint: Endpoint,
    transport: S3Transport,
    addressing: S3Addressing,
    authentication: S3Authentication,
    #[cfg(test)]
    before_client: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
pub(crate) struct OperationState {
    authorized: OnceLock<Result<S3OperationAuthority, StorageFailure>>,
    acquisition: Mutex<()>,
    clients: Mutex<Vec<OriginClient>>,
    file: tokio::sync::Mutex<Option<S3ObjectWitness>>,
}

struct OriginClient {
    origin: String,
    http: Client,
}

impl S3Backend {
    pub fn new(
        endpoint: S3Endpoint,
        transport: S3Transport,
        addressing: S3Addressing,
        authentication: S3Authentication,
    ) -> Result<Self, StorageFailure> {
        Ok(Self {
            endpoint: Endpoint::new(endpoint, transport)?,
            transport,
            addressing,
            authentication,
            #[cfg(test)]
            before_client: None,
        })
    }

    async fn execute(
        &self,
        io: &IoContext,
        location: &S3Location,
        mut request: Request,
        body: ResponseBody,
    ) -> Result<(OriginClient, Response, HttpWire), StorageFailure> {
        let state = io.s3_state();
        let credential = match &self.authentication {
            S3Authentication::Anonymous => None,
            S3Authentication::SavedAnonymous(source) => {
                state.authorize(io, source, false, None).await?
            }
            S3Authentication::Static(source) => state.authorize(io, source, true, None).await?,
        };
        // An exclusive client loan prevents a second call taking a connection
        // before the first call has validated the complete exchange.
        let origin = request.url().origin().ascii_serialization();
        let idle = {
            let mut clients = lock(&state.clients);
            clients
                .iter()
                .position(|client| client.origin == origin)
                .map(|index| clients.swap_remove(index))
        };
        let client = match idle {
            Some(client) => client,
            None => {
                let transport = self.transport;
                #[cfg(test)]
                let before_client = self.before_client.clone();
                let http = io
                    .run_blocking(move |_| {
                        #[cfg(test)]
                        if let Some(before_client) = before_client {
                            before_client();
                        }
                        request::client(transport)
                    })
                    .await?;
                OriginClient { origin, http }
            }
        };
        if let Some(credential) = credential {
            io.checkpoint()?;
            credential.check_expiry()?;
            request::sign(
                &mut request,
                credential,
                self.endpoint.signing_region(location),
                &Utc::now().format("%Y%m%dT%H%M%SZ").to_string(),
            )?;
        }
        let mut wire = HttpWire::reserve(io, &request, body)?;
        io.request()?;
        if let Some(credential) = credential {
            credential.check_expiry()?;
        }
        io.attempt()?;
        wire.dispatched()?;
        let response = client
            .http
            .execute(request)
            .await
            .map_err(|_| StorageFailure::EndpointUnavailable)?;
        wire.received_head(&response)?;
        Ok((client, response, wire))
    }

    async fn list_page(
        &self,
        request: ListRequest,
        io: &IoContext,
    ) -> Result<DirectoryBatch, StorageFailure> {
        let directory = request
            .directory
            .as_s3()
            .ok_or(StorageFailure::PermissionDenied)?;
        let prefix = directory.prefix().ok_or(StorageFailure::NotDirectory)?;
        let mut url = self
            .endpoint
            .url(directory, self.addressing, self.transport)?;
        let max_items = request.max_entries.min(MAX_LIST_ITEMS);
        let max_keys = max_items.to_string();
        let mut query = vec![
            ("list-type", b"2".as_slice()),
            ("encoding-type", b"url"),
            ("delimiter", b"/"),
            ("max-keys", max_keys.as_bytes()),
            ("prefix", prefix),
        ];
        if let Some(continuation) = &request.continuation {
            let cursor = continuation.cursor();
            if cursor.len() > MAX_TOKEN_BYTES {
                return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
            }
            query.push(("continuation-token", cursor));
        }
        set_query(&mut url, &query)?;
        let call = new_request(Method::GET, url, CONTROL_TIMEOUT)?;
        let (client, mut response, mut wire) = self
            .execute(io, directory, call, ResponseBody::List)
            .await?;
        require_status(&response, StatusCode::OK, false)?;
        identity_encoding(response.headers())?;
        let chunked = match field(response.headers(), header::TRANSFER_ENCODING)? {
            None => false,
            Some(value) if value.eq_ignore_ascii_case("chunked") => {
                wire.start_chunked()?;
                true
            }
            Some(_) => return Err(StorageFailure::Protocol),
        };
        if response
            .content_length()
            .is_some_and(|size| size > MAX_LIST_BODY_BYTES as u64)
        {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        let mut body = Vec::with_capacity(response.content_length().unwrap_or_default() as usize);
        while let Some(chunk) = response.chunk().await.map_err(body_failure)? {
            wire.received_body(chunk.len(), chunked)?;
            let remaining = MAX_LIST_BODY_BYTES - body.len();
            if chunk.len() > remaining {
                return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
            }
            let new_len = body.len() + chunk.len();
            if new_len > body.capacity() {
                let capacity = new_len.max(body.capacity() * 2).min(MAX_LIST_BODY_BYTES);
                body.reserve_exact(capacity - body.len());
            }
            body.extend_from_slice(&chunk);
        }
        wire.settle();
        let prefix = prefix.to_vec();
        let batch = io
            .run_blocking(move |_| listing::parse(&body, &request, &prefix, max_items))
            .await?;
        io.s3_state().recycle(client, io)?;
        Ok(batch)
    }

    async fn observe(
        &self,
        request: StatRequest,
        io: &IoContext,
    ) -> Result<EntryStat, StorageFailure> {
        let location = request
            .locator
            .as_s3()
            .ok_or(StorageFailure::PermissionDenied)?;
        if let Some(prefix) = location.prefix() {
            if request.kind == StatKind::FileWitness {
                return Err(StorageFailure::NotFile);
            }
            return self
                .stat_prefix(request.scope, location.clone(), prefix.is_empty(), io)
                .await;
        }

        let witness = match request.kind {
            StatKind::Entry => self.head(location, false, io).await?,
            StatKind::FileWitness => {
                let mut retained = io.s3_state().file.lock().await;
                if retained
                    .as_ref()
                    .is_some_and(|original| original.location() != location)
                {
                    return Err(StorageFailure::PermissionDenied);
                }
                let witness = self.head(location, true, io).await?;
                if retained.is_none() && io.can_read_source() {
                    *retained = witness.clone();
                }
                witness
            }
        };
        Ok(EntryStat {
            kind: EntryKind::File,
            witness: witness.map(RevisionWitness::S3),
            hdfs: None,
            attributes: None,
        })
    }

    async fn stat_prefix(
        &self,
        scope: RequestScope,
        location: S3Location,
        bucket_root: bool,
        io: &IoContext,
    ) -> Result<EntryStat, StorageFailure> {
        let directory = ListRequest {
            scope,
            directory: location.into(),
            max_entries: 1,
            continuation: None,
        };
        let batch = self.list_page(directory, io).await?;
        if !bucket_root && batch.inspected_entries == 0 {
            return Err(StorageFailure::NotFound);
        }
        Ok(EntryStat {
            kind: EntryKind::Directory,
            witness: None,
            hdfs: None,
            attributes: None,
        })
    }

    async fn head(
        &self,
        location: &S3Location,
        capture: bool,
        io: &IoContext,
    ) -> Result<Option<S3ObjectWitness>, StorageFailure> {
        let url = self
            .endpoint
            .url(location, self.addressing, self.transport)?;
        let call = new_request(Method::HEAD, url, CONTROL_TIMEOUT)?;
        let (client, response, mut wire) =
            self.execute(io, location, call, ResponseBody::Head).await?;
        require_status(&response, StatusCode::OK, false)?;
        let headers = response.headers();
        if field(headers, HeaderName::from_static("x-amz-delete-marker"))? == Some("true") {
            return Err(StorageFailure::NotFound);
        }
        let witness = if capture {
            identity_encoding(headers)?;
            if field(headers, header::CONTENT_RANGE)?.is_some() {
                return Err(StorageFailure::Protocol);
            }
            let length = decimal(required(headers, header::CONTENT_LENGTH)?)?;
            Some(object_witness(headers, location, length)?)
        } else {
            None
        };
        drop(response);
        wire.settle();
        io.s3_state().recycle(client, io)?;
        Ok(witness)
    }

    async fn read(
        &self,
        request: ReadRangeRequest,
        io: &IoContext,
    ) -> Result<Box<[u8]>, StorageFailure> {
        let RevisionWitness::S3(witness) = &request.file.witness else {
            return Err(StorageFailure::PermissionDenied);
        };
        let location = witness.location();
        if request.file.locator.as_s3() != Some(location) {
            return Err(StorageFailure::PermissionDenied);
        }
        {
            let retained = io.s3_state().file.lock().await;
            if retained.as_ref().map(S3ObjectWitness::location) != Some(location) {
                return Err(StorageFailure::PermissionDenied);
            }
            if retained.as_ref() != Some(witness) {
                return Err(StorageFailure::SourceChanged);
            }
        }

        let range = ObjectRange::new(request.offset, request.length, witness.file_len())?;
        let mut url = self
            .endpoint
            .url(location, self.addressing, self.transport)?;
        if let Some(version) = witness.version() {
            set_query(&mut url, &[("versionId", version.as_bytes())])?;
        }
        let mut call = new_request(Method::GET, url, RANGE_TIMEOUT)?;
        call.headers_mut().insert(
            header::RANGE,
            request::value(&range.request_header(), false)?,
        );
        call.headers_mut()
            .insert(header::IF_MATCH, request::value(witness.etag(), false)?);
        let mut source = io.source_io(u64::from(request.length))?;
        let (client, mut response, mut wire) = self
            .execute(io, location, call, ResponseBody::Range(request.length))
            .await?;
        require_status(&response, StatusCode::PARTIAL_CONTENT, true)?;
        let headers = response.headers();
        identity_encoding(headers)?;
        if field(headers, header::TRANSFER_ENCODING)?.is_some() {
            return Err(StorageFailure::Protocol);
        }
        range.validate_headers(
            required(headers, header::CONTENT_RANGE)?,
            required(headers, header::CONTENT_LENGTH)?,
        )?;
        if &object_witness(headers, location, witness.file_len())? != witness {
            return Err(StorageFailure::SourceChanged);
        }

        let mut bytes = vec![0_u8; request.length as usize].into_boxed_slice();
        let mut filled = 0;
        while let Some(chunk) = response.chunk().await.map_err(body_failure)? {
            source.consumed((chunk.len() as u64).min(source.remaining()))?;
            wire.received_body(chunk.len(), false)?;
            let end = filled + chunk.len();
            let out = bytes.get_mut(filled..end).ok_or(StorageFailure::Protocol)?;
            out.copy_from_slice(&chunk);
            filled = end;
        }
        wire.settle();
        if filled != bytes.len() {
            return Err(StorageFailure::Protocol);
        }
        io.s3_state().recycle(client, io)?;
        Ok(bytes)
    }
}

impl OperationState {
    async fn authorize(
        &self,
        io: &IoContext,
        source: &Arc<dyn S3CredentialSource>,
        use_vault: bool,
        revision_check: Option<RevisionCheck>,
    ) -> Result<Option<&S3StaticCredential>, StorageFailure> {
        if self.authorized.get().is_none() {
            let source = Arc::clone(source);
            let check = revision_check.unwrap_or(RevisionCheck::Current);
            io.run_blocking(move |io| {
                io.s3_state()
                    .load_authority(&io, source.as_ref(), use_vault, check)
            })
            .await?;
        }
        let result = self
            .authorized
            .get()
            .ok_or(StorageFailure::Internal)?
            .as_ref()
            .map_err(Clone::clone)?;
        if result.credential.is_some() != use_vault
            || revision_check.is_some_and(|check| check != result.revision_check)
        {
            return Err(StorageFailure::PermissionDenied);
        }
        Ok(result.credential.as_ref())
    }

    fn load_authority(
        &self,
        io: &IoContext,
        source: &dyn S3CredentialSource,
        use_vault: bool,
        revision_check: RevisionCheck,
    ) -> Result<(), StorageFailure> {
        // The blocking task finishes the one acquisition even when its caller
        // drops the future. The session gate is never held over a Vault read.
        let _acquisition = lock(&self.acquisition);
        if self.authorized.get().is_some() {
            return Ok(());
        }
        let read = io.authorize_s3_credential(|| Ok(())).and_then(|()| {
            let key = io.session_key();
            let credential = match (use_vault, revision_check) {
                (false, RevisionCheck::Current) => {
                    source.authorize_anonymous_s3(key)?;
                    None
                }
                (false, RevisionCheck::OpenedSource) => {
                    source.authorize_opened_anonymous_s3(key)?;
                    None
                }
                (true, RevisionCheck::Current) => Some(source.read_s3_credentials(key)?),
                (true, RevisionCheck::OpenedSource) => {
                    Some(source.read_opened_s3_credentials(key)?)
                }
            };
            if credential
                .as_ref()
                .is_some_and(|value| value.binding_id != key.credential_binding)
            {
                return Err(StorageFailure::CredentialUnavailable);
            }
            Ok(S3OperationAuthority {
                revision_check,
                credential,
            })
        });
        let publish = io.authorize_s3_credential(|| {
            self.authorized
                .set(read)
                .map_err(|_| StorageFailure::Internal)
        });
        if let Err(reason) = publish {
            self.authorized
                .set(Err(reason))
                .map_err(|_| StorageFailure::Internal)?;
        }
        Ok(())
    }

    fn recycle(&self, client: OriginClient, io: &IoContext) -> Result<(), StorageFailure> {
        io.checkpoint()?;
        let mut idle = lock(&self.clients);
        if idle.len() < JOB_ACTIVE_RANGES {
            idle.push(client);
        }
        Ok(())
    }
}

impl Backend for S3Backend {
    fn list(&self, request: ListRequest, io: IoContext) -> BackendFuture<'_, DirectoryBatch> {
        Box::pin(async move { self.list_page(request, &io).await })
    }

    fn stat(&self, request: StatRequest, io: IoContext) -> BackendFuture<'_, EntryStat> {
        Box::pin(async move { self.observe(request, &io).await })
    }

    fn read_range(&self, request: ReadRangeRequest, io: IoContext) -> BackendFuture<'_, Box<[u8]>> {
        Box::pin(async move { self.read(request, &io).await })
    }
}

fn require_status(
    response: &Response,
    expected: StatusCode,
    bound: bool,
) -> Result<(), StorageFailure> {
    let status = response.status();
    if status == expected {
        return Ok(());
    }
    Err(match status {
        StatusCode::PRECONDITION_FAILED
        | StatusCode::NOT_FOUND
        | StatusCode::RANGE_NOT_SATISFIABLE
            if bound =>
        {
            StorageFailure::SourceChanged
        }
        StatusCode::NOT_FOUND => StorageFailure::NotFound,
        StatusCode::UNAUTHORIZED => StorageFailure::Unauthorized {
            method_mismatch: false,
        },
        StatusCode::FORBIDDEN => StorageFailure::PermissionDenied,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            StorageFailure::Throttled
        }
        status if status.is_server_error() => StorageFailure::EndpointUnavailable,
        _ => StorageFailure::Protocol,
    })
}

fn object_witness(
    headers: &HeaderMap,
    location: &S3Location,
    size: u64,
) -> Result<S3ObjectWitness, StorageFailure> {
    let etag = required(headers, header::ETAG)?;
    let version = field(headers, HeaderName::from_static("x-amz-version-id"))?;
    let modified = required(headers, header::LAST_MODIFIED)?;
    if modified.len() > 128 {
        return Err(StorageFailure::Protocol);
    }
    let modified = DateTime::parse_from_rfc2822(modified).map_err(|_| StorageFailure::Protocol)?;
    if modified.timestamp_subsec_nanos() != 0 {
        return Err(StorageFailure::Protocol);
    }
    S3ObjectWitness::new(location.clone(), etag, version, size, modified.timestamp())
}

fn field(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, StorageFailure> {
    let values = headers.get_all(name);
    let mut values = values.iter();
    let value = values
        .next()
        .map(|value| value.to_str())
        .transpose()
        .map_err(|_| StorageFailure::Protocol)?;
    if values.next().is_some() {
        return Err(StorageFailure::Protocol);
    }
    Ok(value)
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<&str, StorageFailure> {
    field(headers, name)?.ok_or(StorageFailure::Protocol)
}

fn identity_encoding(headers: &HeaderMap) -> Result<(), StorageFailure> {
    if field(headers, header::CONTENT_ENCODING)?
        .is_some_and(|value| !value.eq_ignore_ascii_case("identity"))
    {
        return Err(StorageFailure::Protocol);
    }
    Ok(())
}

fn body_failure(error: reqwest::Error) -> StorageFailure {
    if error.is_timeout() {
        StorageFailure::EndpointUnavailable
    } else {
        StorageFailure::Protocol
    }
}

/// File metadata returned by ListObjectsV2. It carries no authority to read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct S3EntryFacts {
    pub length: Option<u64>,
    pub modified: Option<S3ModifiedTime>,
    pub etag: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct S3ModifiedTime {
    pub unix_seconds: i64,
    pub nanoseconds: u32,
    pub fractional_digits: u8,
}
