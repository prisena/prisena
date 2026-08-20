# Optional S3 `ListBuckets` capability

Date: 2026-08-14

> **Post-research decision:** the exploratory `100e2e57` source snapshot below
> established the legacy-response behavior, but it is not the integration
> service pin. [#139's Resolution](https://github.com/prisena/prisena/issues/139#issuecomment-5297944018)
> selects release `RELEASE.2026-08-06T00-00-00Z`, source commit
> `3be10fcc1a44f6620ded0bd303461f9d688cca23`, and OCI index digest
> `sha256:29a498b24669cae1fed11c1a2fb2b3d73c68829a0a9c0b14e71b386671d38fac`.
> That release preserves the same audited legacy ListBuckets boundary. The
> final durable schema spells the first two region alternatives `fixed` and
> `connectionDefault`; `resolveAws` remains only a Mount-task state that must
> resolve to `fixed` before Apply.

## Recommendation

Support account-level `ListBuckets` as an **optional discovery capability of an
S3 Connection**, not as a prerequisite for saving the Connection, manually
creating a bucket/prefix Mounted Root, checking that Root, or opening data
through it.

Implement the one narrow REST operation inside the same native
`S3ConnectionClient` that creates bucket-bound `object_store::aws::AmazonS3`
instances. Enable the `aws` feature of the already selected
`object_store 0.13.2`, share one `AwsCredentialProvider`, and inject one shared
HTTP connector into every bucket client. Use the same provider and HTTP client
to sign and send `GET /` for `ListBuckets`. Do not add `aws-sdk-s3` only for
discovery and do not use OpenDAL/reqsign as a second credential or transport
stack.

This keeps the interface deep: endpoint validation, TLS/HTTP policy, redirect
policy, timeouts, credential resolution, SigV4, bounded response parsing,
pagination, and error normalization remain behind the Connection client. The
WebView receives only typed bucket candidates and opaque cursors; it never
receives credentials, AWS continuation tokens, raw XML, or arbitrary URLs.

## What the locked graph actually contains

Prisena's lock selects `object_store 0.13.2`, but its recorded dependency list
contains only the currently enabled non-cloud dependencies; in particular it
does not contain `reqwest`, XML, or signing dependencies under that package.
The active features reported by `cargo tree --locked --offline -e features -i
object_store@0.13.2` are `fs`, `tokio`, and `walkdir`, not `aws` or `cloud`.
See the repository [lock entry](../../Cargo.lock#L4016-L4040) and
`object_store`'s [feature definitions at tag v0.13.2](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/Cargo.toml#L76-L83).

The lock also contains `opendal-core 0.58.1`, its reqwest transport, and only
the `fs` and Aliyun `oss` service crates. It contains `reqsign-core 3.2.1` and
`reqsign-aliyun-oss 3.1.3`, but **not** `opendal-service-s3` or
`reqsign-aws-v4`; see [OpenDAL packages](../../Cargo.lock#L4048-L4117) and
[reqsign packages](../../Cargo.lock#L5109-L5156). This follows Paimon's default
features (`storage-memory`, `storage-fs`, and `storage-oss`); Paimon's
`storage-s3` is a separate optional feature.

### `object_store 0.13.2`

`object_store` has no first-class account-level `list_buckets` method. Its
`AmazonS3Builder` requires a bucket and its `ObjectStore::list` methods enumerate
objects within that already selected bucket. That is the correct data-plane
abstraction, but not an account catalog.

It does, however, publish enough low-level pieces to implement this single
control-plane request without a second signer or credential provider:

- `AwsCredentialProvider`, `AwsCredential`, and `AwsAuthorizer` are public, and
  `AwsAuthorizer::authorize` signs a public `HttpRequest` with SigV4; see
  [`aws/mod.rs`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/mod.rs#L69-L97)
  and
  [`aws/credential.rs`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/credential.rs#L105-L174).
- `AmazonS3::credentials()` exposes the provider, while the builder accepts an
  explicitly owned provider with `with_credentials`; see
  [`AmazonS3::credentials`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/mod.rs#L93-L98)
  and
  [`AmazonS3Builder::with_credentials`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/builder.rs#L873-L878).
- `HttpRequest`, `HttpRequestBody`, `HttpResponse`, `HttpClient`, `HttpService`,
  and `HttpConnector` are public. The builder accepts a custom connector with
  `with_http_connector`; see
  [`connection.rs`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/client/http/connection.rs#L139-L159),
  [`HttpConnector`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/client/http/connection.rs#L282-L299), and
  [`with_http_connector`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/builder.rs#L1068-L1074).

Therefore the native module can construct one policy-controlled
`reqwest::Client`, wrap it in a cloneable `HttpConnector`, inject that connector
and one provider into all bucket-bound stores, and also use the same client and
provider for the signed root request. The module must own bounded retries for
this raw request because `object_store`'s internal retry builder is not public.
It must also disable generic cross-origin redirects and derive AWS regional
endpoints itself, so credentials are never replayed to an unapproved host.

### OpenDAL and the AWS SDK

OpenDAL's S3 service is also bucket-bound: its S3 configuration requires a
bucket, and its listers implement `ListObjects`/`ListObjectsV2`, not
account-level `ListBuckets` ([OpenDAL 0.58.1 S3 source](https://github.com/apache/opendal/blob/v0.58.1/core/services/s3/src/docs.md#L72-L105)).
Adding `opendal-service-s3` plus `reqsign-aws-v4` would therefore add a second
stack without supplying the missing high-level operation.

The official AWS SDK for Rust does expose `client.list_buckets()` and a
paginator ([AWS's Rust example](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/rust_s3_code_examples.html#rust_s3_code_examples_actions_list_buckets)).
It is a sound alternative only if Prisena deliberately adopts that SDK as the
single S3 connection/client stack. Adding it solely for this button would make
credential resolution, endpoints, transport policy, retries, and errors drift
from the `object_store` data path, so it is not recommended here.

## AWS protocol semantics that the contract must preserve

AWS defines `ListBuckets` as `GET /`. It returns general-purpose buckets owned
by the authenticated sender, requires `s3:ListAllMyBuckets`, and does not support
directory buckets. The request supports `max-buckets` (1 through 10,000),
`continuation-token`, `prefix`, and `bucket-region`. AWS strongly recommends
pagination and rejects unpaginated requests for accounts whose approved bucket
quota exceeds 10,000. A `bucket-region` filter is valid only when the request is
sent to the matching Regional endpoint. The response may contain bucket name,
creation date, ARN, region, and an opaque continuation token. See the official
[ListBuckets API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListBuckets.html)
and [user guide](https://docs.aws.amazon.com/AmazonS3/latest/userguide/list-buckets.html).

Consequences:

1. Always send `max-buckets`; use 500 to match Prisena's existing native
   metadata-page ceiling. Never retry a failed AWS request by silently removing
   pagination.
2. Treat the AWS continuation token as native secret-adjacent protocol state.
   Store it only behind a process-local, Connection-Revision-bound opaque cursor
   with the original filter and page size.
3. Do not call `GetBucketLocation` for every result. Paginated AWS responses
   already include `BucketRegion`. For a manually entered AWS bucket with no
   known region, use `HeadBucket`; AWS documents that its response carries
   `x-amz-bucket-region` even when access is denied, and recommends it over
   `GetBucketLocation` ([HeadBucket API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_HeadBucket.html)).
4. `AccessDenied` from `ListBuckets` means discovery is unavailable, not that
   the credentials or a manually named bucket are unusable. `s3:ListBucket` on
   one bucket and `s3:ListAllMyBuckets` are distinct permissions.

## Pagination and S3-compatible fallback

Send one paginated-shaped request (`max-buckets=500`, plus optional filters) to
both AWS and compatible endpoints. Normalize two response shapes:

- If a continuation token is present, retain it behind the opaque cursor and
  issue the next signed request with identical filters.
- If no continuation token is present, the response is complete for protocol
  purposes. A compatible server may have ignored `max-buckets`, `prefix`, and
  region parameters, so parse under an 8 MiB body ceiling and 10,000-item
  ceiling, apply the requested name prefix again locally, retain the bounded
  result as a revision-bound in-memory snapshot, and expose UI-sized pages via
  local opaque cursors. Exceeding either ceiling is `responseTooLarge`, never a
  silently truncated success.

Do not infer permanent capability from one response and do not persist a
server dialect flag. A later request can be retried normally, and manual mount
is always available.

### Evidence from PGSTY Silo

Silo is useful for the compatible/legacy branch, but not for AWS pagination.
At pinned source commit
[`100e2e57`](https://github.com/pgsty/silo/tree/100e2e57a799781d23f134acaf47ce454a468be6):

- the root router sends every ordinary `GET /` to `ListBucketsHandler`
  ([router](https://github.com/pgsty/silo/blob/100e2e57a799781d23f134acaf47ce454a468be6/cmd/api-router.go#L602-L615));
- the handler authenticates `ListAllMyBucketsAction`, lists all buckets, and
  never reads `max-buckets`, `continuation-token`, `prefix`, or
  `bucket-region`
  ([handler](https://github.com/pgsty/silo/blob/100e2e57a799781d23f134acaf47ce454a468be6/cmd/bucket-handlers.go#L279-L382)); and
- its `ListBucketsResponse` contains only `Owner` and nested `Buckets`, with no
  continuation, prefix, or region fields
  ([response type](https://github.com/pgsty/silo/blob/100e2e57a799781d23f134acaf47ce454a468be6/cmd/api-response.go#L224-L234)).

Thus Silo currently ignores AWS's newer pagination/filter parameters rather
than rejecting them. A test with more than one requested UI page can verify
Prisena's bounded local-snapshot fallback. It cannot prove AWS continuation
handling, `BucketRegion`, Regional endpoint matching, or AWS IAM behavior; use
an injected HTTP service and AWS XML fixtures for those. Silo also deliberately
filters visible buckets using bucket-level permissions when
`ListAllMyBucketsAction` is denied, which is compatible-server behavior and
must not be generalized to AWS.

## Recommended native contract

```rust
pub struct BucketDiscoveryRequest {
    pub connection_id: ConnectionId,
    pub expected_connection_revision: ConnectionRevision,
    pub name_prefix: Option<String>,
    pub region_filter: Option<String>,
    pub cursor: Option<BucketDiscoveryCursor>,
}

pub struct BucketDiscoveryPage {
    pub connection_revision: ConnectionRevision,
    pub buckets: Vec<BucketCandidate>,
    pub next_cursor: Option<BucketDiscoveryCursor>,
    pub paging: BucketPagingSemantics, // serviceContinuation | boundedSnapshot
}

pub struct BucketCandidate {
    pub name: String,
    pub region: Option<String>,
}

pub enum BucketDiscoveryErrorKind {
    CredentialUnavailable,
    AuthenticationFailed,
    PermissionDenied,
    Unsupported,
    EndpointUnavailable,
    TlsRejected,
    Timeout,
    InvalidResponse,
    ResponseTooLarge,
    InvalidContinuation,
    StaleConnectionRevision,
    Cancelled,
}
```

The error may carry a bounded, sanitized display message and `retryable` flag,
but never raw XML, endpoint credentials/query data, access-key IDs, tokens, or
AWS continuation tokens. Map recognized S3 XML codes before HTTP status alone:
for example `AccessDenied` to `PermissionDenied`, credential/signature/token
codes to `AuthenticationFailed`, and `NotImplemented` to `Unsupported`.

Project a separate ephemeral capability status for the UI:

```text
notChecked | available | permissionDenied | unsupported | failed(retryable)
```

Bind it to the exact Connection Revision and do not persist it. In particular,
`permissionDenied` and `unsupported` leave the Connection and every manual
bucket/prefix form enabled.

## `BucketRegion` and Mounted Root storage

Region is bucket-specific on AWS, so an account-level Connection must not force
all discovered buckets into the Connection's discovery/signing region. Add a
non-secret, explicit binding to each Mounted Root Specification:

```json
"regionBinding": { "mode": "bucket", "region": "us-west-2" }
```

The typed alternatives should be:

- `bucket(region)`: supplied by an AWS `BucketRegion` result or explicit user
  input and used for that Root's data-plane endpoint and SigV4 scope;
- `connection`: use the Connection's configured region for a custom/Silo-like
  endpoint whose legacy response has no per-bucket region; and
- `resolveAws`: valid for manual AWS mounting without `ListBuckets`; an explicit
  Check performs `HeadBucket`, fills the form with a concrete bucket region,
  and Apply persists `bucket(region)`.

Changing bucket, prefix, or `regionBinding` preserves `MountId` but invalidates
and recreates every process-local Root/generation/entry/cursor/cache derived
from the old specification. It does not create a new Connection Revision;
changing the Connection's default/discovery signing region still does.

This schema lets a bucket selected from discovery work after restart without
rerunning `ListBuckets`, while preserving a completely independent manual path.

## Verification gates

1. Unit tests with an injected `HttpConnector`/`HttpService`: capture the
   signed request; verify session-token signing, exact endpoint, page/filter
   continuity, opaque stale-cursor rejection, XML/error normalization, byte and
   item caps, cancellation, and secret-free `Debug`/errors.
2. AWS fixture tests: multiple continuation pages, repeated/looping token,
   region-filter endpoint mismatch, malformed/oversized XML, and a final page
   without a token.
3. Final #139-pinned Silo integration: create several buckets, request a name prefix that
   selects only some of them, prove the server returns its legacy unfiltered
   all-buckets response, and prove Prisena filters it and exposes smaller local
   pages from one bounded snapshot. Also test a principal that lacks
   account-wide discovery while a manually named allowed bucket still passes
   its own Root check.
4. Security tests: no HTTP unless explicitly allowed for that Connection; no
   invalid-certificate mode in release policy; no cross-origin redirect; no
   secret, access-key ID, session token, raw continuation token, or signed URL
   in IPC/logs/errors.
