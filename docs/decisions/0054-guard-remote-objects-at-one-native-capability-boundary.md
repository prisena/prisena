# ADR-0054: Guard remote objects at one native capability boundary

- **Status:** Accepted; guarded remote Parquet and Paimon paths implemented
  through the native Root/Session seam, remaining cutover gates pending
- **Date:** 2026-08-15
- **Decision owners:** Repository owner and prototype maintainers
- **Amends:** ADR-0023/ADR-0024 remote containment and evidence provenance,
  ADR-0028 remote revision binding, and ADR-0039's `prisena-core` composition
  responsibilities
- **Preserves:** format-native Parquet/Paimon interfaces, the Session seam,
  read-only SQL, bounded evidence, and the complete Open-time Structure
  Snapshot contract
- **Normative detail:** [#134](https://github.com/prisena/prisena/issues/134#issuecomment-5296329565),
  [#135](https://github.com/prisena/prisena/issues/135#issuecomment-5296644641),
  [#136](https://github.com/prisena/prisena/issues/136#issuecomment-5296813489),
  [#137](https://github.com/prisena/prisena/issues/137#issuecomment-5297220579),
  and [the implementation specification](../S3_REMOTE_READING.md)

## Context

The locked libraries can issue S3 ranges, but stock parquet-rs/DataFusion
readers do not preserve a Session's Version ID or `If-Match`, and unmodified
Paimon S3 FileIO creates a second client, accepts broad/external locations,
exposes writes, and drops object revisions. Registering a raw store or checking
a prefix after reads would therefore make revision and containment claims
false.

At the same time, Parquet and Paimon have different native storage needs. A
universal storage tree or plugin API would spread endpoint, credential, path,
and evidence concerns rather than concentrating them.

## Decision

Create one concrete S3-specific deep module at
`prisena-core::remote_access`. A lease-owned `S3ConnectionClient` creates
bucket/prefix-contained `S3ObjectScope` capabilities. A scope can observe a
relative key and bind the result into a `BoundS3Object`; every later read on
that handle is bounded, version-qualified or ETag-conditioned, revision-
validated, budgeted, revocation-checked, and accounted. There is no unguarded
read method.

Use the locked `object_store 0.13.2` AWS implementation as signer and data
plane. The Connection supplies explicit endpoint, addressing, region, system-
TLS or cleartext-HTTP policy, and exactly one provider/no-signing mode. Never
use `from_env`, the default provider chain, `aws-sdk-s3`, another signer, or raw
`AmazonS3` registration in DataFusion.

Prefer a non-null provider Version ID. Otherwise require an ETag-conditioned
observation with size and Last-Modified consistency evidence. Literal null
versions use the weaker tier. Missing/ignored conditions or inconsistent
identity fail closed; ETag is never called a digest.

Expose two format-owned seams with two real production adapters each:

- `prisena-parquet` owns immutable asynchronous random reads for one Parquet
  subject, implemented by the authorized local file and `BoundS3Object`;
- `prisena-paimon` owns relative stat/list/input-only table storage,
  implemented by local storage and the contained S3 scope.

Pin the immutable community revision that accepts a caller-supplied Operator
and catalog-free resolved Table. Do not enable `storage-s3`, stage complete
data objects, or admit output/delete/rename/commit. Prisena's adapter freezes
the positive Object Revisions and negative absence observations reached during
Open; later Operators can read only that closure under a fresh purpose budget.

One frozen Remote Read Budget Policy and ledger owns retries, deadlines,
request/source/wire bytes, list bounds, scheduling, buffer admission, cache,
and safe summaries across inspection, Paimon, DataFusion, Bucket Discovery,
and Root Check. Format modules do not add network retry/cache layers.

## Consequences

Every remote byte used by Open, Preview, Page Detail, query, or separate-target
Open crosses the same authority, revision, containment, budget, and evidence
boundary. Cache hits can change cost evidence but never authorization or
success eligibility. Parquet remains range-native; ignored Range/full-body
responses fail rather than becoming a staging fallback.

Remote Paimon containment is capability confinement over one Connection
Revision, endpoint/region/addressing policy, bucket, canonical prefix, and
complete Validated Object Closure. It is not string-prefix URL validation or a
sandbox. Unknown/latest/external objects cannot be read or queried.

The ETag tier remains observational. A malicious or nonconforming service can
defeat it by ignoring conditions or reusing ETag, size, and time. That residual
risk is documented and projected rather than hidden behind a “versioned” claim.

## Rejected alternatives

- universal Storage/plugin/multi-cloud interfaces;
- a pass-through storage crate or shell-visible byte source;
- raw DataFusion S3 registration;
- Paimon `storage-s3` or a second OpenDAL/Reqsign client;
- full-object temporary staging;
- `aws-sdk-s3` solely for ListBuckets; and
- compatibility fallbacks that weaken range, condition, credential, redirect,
  or containment policy.

## Implementation and acceptance

The guarded boundary is implemented behind `prisena-core::remote_access`.
It consumes only an exact native `AccessLease`, contains `object_store 0.13.2`
inside one S3-specific module, disables its implicit retries, constructs a
no-redirect/no-ambient-proxy HTTP client, observes one contained key, and
permits only budgeted non-empty ranges on a bound Object Revision. The
format-owned `ParquetRandomAccess` seam now captures a complete subject and the
existing Session seam composes guarded Preview/Page Detail and a private
DataFusion reader. The same boundary owns a bounded revision-keyed range cache.

Deterministic unit and loopback adversary/contract suites cover signed version-
qualified ranges, the ETag fallback, missing revision guards, ignored ranges,
changed response identity, traversal rejection, explicit revocation, redirect
rejection without forwarding, exact-miss single flight, cache authorization,
monotonic live-read invalidation, complete Parquet structure/live routes, and
guarded Query, remote Root activation, safe summaries, and typed terminal
failures. A private monotonic-time/full-jitter seam also proves exactly three
retryable attempts, separate transient/throttling backoff bases, and the
definitive 400/401/403/404/409/412/416/501 matrix without timing sleeps. Direct
list-control responses additionally prove bounded delta-seconds and HTTP-date
`Retry-After` precedence without wall-clock sleeps, both list paths stop at the
64-KiB sanitized error-body ceiling without waiting for EOF, and failed read
summaries identify byte limits. ListBuckets additionally proves fixed 500-item
service requests, local UI paging before native continuation, 1,024-byte/20-page
token bounds, and bounded XML depth/events/names; ListObjects proves its
independent 4-KiB/64-page bounds. Direct object HEAD now stays inside the same
signer/connector/admission/retry/ledger boundary, preserves `Retry-After`,
accounts any exposed error body up to 64 KiB without waiting for EOF, maps
definitive bodyless statuses, and performs final Version ID or `If-Match`
validation. A generated 100,000-Page fixture additionally proves both the
format-native block scanner and the complete guarded remote Open stay below
the frozen request envelope instead of issuing one request per Page.
Stable-Connection FIFO admission is exercised at the external HTTP seam by
placing Discovery ahead of later Query-purpose reads behind eight occupied
slots. Conflicting transport diagnostics likewise have a frozen safe
classification/retry precedence and never enter the returned error or summary.
Remote Open cancellation is exercised through the public Workspace/Workbench
seam while its post-probe object request is paused: cancellation drops the
transport future, publishes no Session, retains terminal progress, and leaves
the candidate available for a clean later Open.
The frontend consumes only the coalesced safe snapshot at a fixed 250 ms pull
interval. Its reducer gates progress and cancel completion by the current
`openRequestId`; an empty Editor renders exact phase/counters, while an existing
Editor remains mounted under a compact non-modal status row. Neither surface
derives a percentage or ETA, and cancellation stays unavailable until a native
attempt has actually been observed.
The guarded DataFusion path separately proves request, source-byte, wire-byte,
deadline, revision, revocation, and transport Query failures all return typed
terminal evidence without publishing a successful or partial Run; budget
failures identify the exact exhausted axis and leave retained structure intact.
The exact digest-pinned Silo lane additionally passes its compatible
round-trip, endpoint-stop, and restart scenarios. This remains development
evidence, not a release-accepted remote product claim.

Remote Root composition and fresh-lease Latest are implemented through opaque
native identity accepted only by the original Connection Authority and exact
retained binding. The remaining #135–#138 adversary matrix, signed native and
artifact gates remain separate admission gates. Remote Paimon now passes its
injected-Operator, closure/write-rejection, retained-structure, Preview, Query,
replacement-failure, Workspace activation, and digest-pinned Silo round trips;
that implementation evidence is not distribution acceptance.
The lockfile must continue to prove one signer/data plane and no Paimon S3
feature, ambient provider, process/SSO/ECS/IMDS path, or unexpected writer.
