# Format Worker native interface

> **Archived 2026-09-28 under [ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md); superseded by [docs/PLUGINS.md](../PLUGINS.md).** This page is a historical record of the plugin contracts before that consolidation, not a current instruction. Only its relative links were rewritten for this location.

This is the implemented native contract for repository-owned, statically
compiled plugins. [ADR-0151](../decisions-archive/0151-select-complete-format-plugins-with-isolated-processes.md)
defines complete Parquet plugin ownership; the
[same-build SDK](FORMAT_PLUGIN_SDK.md) and
[ADR-0154](../decisions-archive/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
define authoring and contract identity. The default application selects only
`parquet` inspection, Query and Parquet Generate; the `csv` plugin is an
explicit development selection. Both present their Sessions as Inspection
Documents.

Each selected plugin has its own native adapter and lazily started
application-wide process, compiled into the one Worker binary
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
Windows share that plugin's process; its scheduling, retained Sessions and
resource limits are independent of other plugins. `parquet` and `csv` compile
their adapter sources through the generated factory table. Parquet-specific
Worker glue lives in `parquet_plugin_support.rs`, format-neutral machinery in
`plugin_support.rs` and the common runtime; format/query/generator leaf crates
remain reusable. Frontend plugins share the Workbench rendering environment;
backend process isolation does not imply frontend or OS sandbox isolation.

The featureless Host in `crates/prisena-core/src/host.rs` owns the application
Worker registry and Window-bound authority. Tauri exposes generic Job, Session,
capability-directory and generation commands. It contains no format parser,
query engine, writer, per-format dispatch or in-process fallback. The runtime
uses two bounded tonic/prost gRPC lanes over private inherited Unix streams.

An accepted operation freezes its selected provider before source acceptance
and lazy startup. Session-derived operations retain that provider and exact
live epoch. Schema-V5 settings hold one whole-plugin Parquet default for new
independent Open/Generate; changes never retarget accepted Jobs, Sessions or
Runs. Public Job/Run handles are Host-owned. A bounded private `workerJobId`
may correlate decoded evidence but never grants dispatch authority. Invalid
caller receipts reject without stopping a healthy Worker; Worker correlation
violations fence the affected connection.

Worker Job settings retain one committed document revision, acknowledged
independently by each registered plugin. Dispatch checks only its producer's
acknowledged revision and exact epoch. Registration performs no RPC while
holding the application registry lock. A failed or slow plugin can leave an
aggregate Settings notice pending without blocking an acknowledged sibling.

Dated migration checkpoints and early cutover receipts are preserved in the
[native/startup history](format-plugin-native-startup-history-20260926.md).
Current local acceptance and its limits are linked below.

Read this document when changing the host/Worker contract, catalog, Sessions,
Jobs, Query, generation, source/output authority, Worker loss or native
teardown. Read [Format Worker startup](FORMAT_PLUGIN_STARTUP.md) for package
admission and process lifecycle, [frontend registration](FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
for presentation, and [Application Settings](../APPLICATION_SETTINGS.md) for the
configurable Job policy.

## Modules and seams

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Tauri shell | Window-derived commands and native picker/credential-vault/Finder adapters | Own Windows, native presentation and OS integrations; contain no format, engine, writer or helper implementation. |
| `prisena-core` host | Window/Workspace registries and generic Worker dispatch | Own Connections, Settings, discovery, opaque Session/Job/output bindings and bounded display records. |
| Format Plugin contract | Protobuf descriptors, catalog schemas and exact identities | Own common native messages, fixed safety bounds and semantic revisions. |
| Format Plugin host | Package admission, supervision and the two gRPC connections | Own Worker Availability, epochs, process groups, request routing and failure fencing. |
| Format Worker runtime | Common Worker-side Job/Session/authority machinery | Own bounded scheduling, result retention, cancellation/drain and adapter dispatch without format semantics. |
| `prisena-default-worker` | Worker crate compiled separately for each complete Parquet plugin and for the selected aggregate development Worker | Own each package's Inspection Sessions, private engine dependencies, Preview/Introspect and selected Generate implementations, and the one Query executor every plugin's Query runs through (`query_engine.rs`). |

The host never owns a format arena, provider, query engine, writer, helper pipe
or universal Structure DTO. Private Open and metadata evidence is bounded
JSON: an Inspection Document payload whose Rust type in `prisena-model` is its
only definition. Query Runs and document `rows` windows (data Preview
included) are [tabular result frames](#tabular-result-frames): a closed JSON
header and an Arrow IPC stream. Either kind reaches the WebView as the payload
of one [framed raw response](#delivery-to-the-webview), passed through the
host without re-encoding and decoded once by the frontend. Common Protobuf
messages carry only identity, lifecycle, authority, policy and bounded payload
envelopes.

Every command request and reply, Channel message, framed-response envelope and
private payload that crosses the WebView boundary is a Rust type with a
`schemars` schema; `crates/prisena-schemas` exports those schemas to
`schemas/` and `scripts/generate-types.ts` renders the TypeScript types and
standalone validators under `src/generated/wire/` (`bun run wire:write`;
`bun run wire:check` fails on drift). The frontend proves each reply with its
generated validator and then checks only what a schema cannot state: UTF-8 byte
bounds, cross-references, cross-field coherence and the echo of its request
([architecture](../ARCHITECTURE.md#types-across-the-webview-boundary)).

## Compiled plugins and the fixed process contract

One Worker binary compiles every selected plugin behind its `plugin-<id>`
Cargo feature ([Building Prisena](../BUILD.md)); the Host describes that binary
once at startup and starts one process per plugin (`--plugin <id>`), proving
the shared build identity in Hello ([startup](FORMAT_PLUGIN_STARTUP.md)). The
matching frontend contributions are compiled into the application. A source
declaration supplies mandatory Open and optional metadata Preview, data
Preview, Query and Generate; compiling an engine dependency does not implicitly
enable a public capability. There is no runtime directory scan, installer,
package update or host fallback.

Worker processes expose no format adapter to the host. Each plugin's catalog
rejects duplicate format or Inspection ownership within that plugin, unresolved or
cyclic prerequisites, wrong private-profile kind/digest, common operation-
catalog mismatch, a Function without a callable operation, divergence from the
selected public Function closure and an incomplete selected closure before
Hello. A canonical digest over every private target, prerequisite, operation
and request/result/settings/evidence/editor/frontend profile identity is one of
the exact compiled-private-role values in the startup Request/Hello. The
`all-formats` remains an alias for the eight inspection features;
Paimon and Iceberg privately include Parquet/ORC/Avro, while Delta and Hudi
privately include Parquet. `bun run default-worker:check` checks those closures,
every isolated library, the production binary graph and absence of core, Tauri
or host dependencies. The Application Build Plan can stage a validated smaller
application configuration.

The host verifies the inventory, manifest, exact declared tree, platform,
executable mode/size/digest, catalogs, schemas and contract identities before a
Worker may run. Verification identifies the selected bytes; it is not an OS
sandbox and does not replace signing/notarization.

Use tonic/prost gRPC over two private inherited connected Unix streams:

- one control connection for Hello, admission, state, cancel/revoke, receipt,
  release, policy and shutdown;
- one bulk connection for bounded private input/result/projection chunks;
- no TCP port, socket-path listener, service discovery or runtime reconnect;
- one exact lane handshake binding package, catalog, contract, Worker Epoch,
  bootstrap correlation and lane identity; and
- loss of either required connection fences the epoch and retires both.

The connectors supply their inherited streams once. A new process always gets
a new epoch and connections. A library reconnect cannot attach replacement
bytes to an old epoch. Method deadlines are control/transfer budgets, not Job
execution state.

`run_native_worker_process` is the package-neutral executable boundary. Before
reading a startup Request it validates the compiled catalog, an empty ambient
environment, `/` as the working directory, the exact three distinct inherited
AF_UNIX stream descriptors and absence of any other open descriptor across the
process descriptor table. It then requires the exact artifact/catalog/format/
Function/private-role/build-group/nonce/epoch Request, echoes only that identity
as Hello, and reports Stopped only after the gRPC runtime has drained. A format
adapter never reimplements this process protocol.

<a id="exact-compatibility-and-artifact-identity"></a>

## One build identity

Since ADR-0155 there is one identity: `BUILD_ID`, computed by the contract
crate's `build.rs` from that crate's own sources and proto, compiled into the
Host and the Worker, and exchanged in `--describe` and the startup Hello
together with the Worker protocol version, the plugin id and the operation
catalog ([startup](FORMAT_PLUGIN_STARTUP.md), [build](../BUILD.md)). A mismatch
refuses the Worker with an actionable message. Private request and result
payloads carry a plain `schemaVersion` string, a constant of their Rust type's
schema that the generated validator checks; there is no public declaration
fingerprint, no per-plugin wire-profile digest and no build receipt. Changing
a payload shape means changing its Rust type (and its `schemaVersion`) and
regenerating `schemas/` and `src/generated/wire/` in the same build; there is
no mixed-build fallback or independently distributed version-compatibility
promise.
See [the SDK identity rules](FORMAT_PLUGIN_SDK.md#identity).

## Operation catalog

The immutable artifact-bound catalog declares, for each qualified operation:

- Worker and private operation identity;
- semantic Function ID and Job or retained-projection mode;
- accepted target kinds and unique Inspection ownership where applicable;
- Query engine, execution locus and source-binding requirements;
- owner/Session prerequisites and source/output authority needs;
- exact private request/result/settings/evidence/editor profile identities;
- fixed message maxima, cancellation/terminal semantics and supported Job
  policy ranges.

Semantic Function IDs remain stable product vocabulary. Operation keys are
qualified by Worker. Multiple Parquet implementations may reference one
Function; the Session route selects only its frozen Inspection owner and
never falls back by inventory order or failure.

Each Worker's internal router records the private adapter that published
each Session. Every Session-bound Job and retained projection must resolve both
its operation and Session to that same adapter instance. Session release,
Session-owner release and process-owner release remove the matching route; an
operation from a sibling adapter is a typed failure rather than a fallback.

Catalog values and validation semantics contribute to the exact operation
contract identity together with the common Protobuf descriptor set, RPC
streaming modes, lane/bootstrap rules, state/receipt/retirement semantics,
fixed wire/buffer policy, settings schema and target platform/SDK. Applied setting
values are Job snapshots, not artifact/contract identities.

Unknown common Protobuf wire fields may be ignored according to Protobuf rules.
Required presence, oneof choice, enum support, identity, ownership, length and
authority values are explicitly validated; unsupported authority never defaults
into permission. Private JSON remains strict. Common identity violations fence
the connection; valid calls with invalid parameters receive typed failures.

## Delegated source authority

The host authorizes a canonical local file, a table root, or a table root plus
explicit metadata file. A Session keeps that resolved location and its exact
Connection Revision, Credential Binding and Mount relationship for its lifetime.
The Worker receives the path/location and enforces all existing read-only,
containment, positive/negative object-closure and format-native Revision rules.
Copied paths and credentials are not technically retractable.

Each remote reading Job reserves Worker capacity, then asks the host for a
fresh Credential Generation through the Session's original binding. Correlate
the envelope by Worker epoch, Job, source reference, Connection Revision and
readiness nonce. The Worker has no ambient/default credential resolver and no
environment/profile fallback. Late, duplicate, expired, revoked or reordered
credentials cannot authorize work.

The native registry first reserves the exact retained binding, then releases
its application mutex before awaiting native credential-vault I/O.
That reservation delays credential cleanup without delaying Connection
revocation; a resolver completion after revocation is rejected.

Vault lock is a separate, reversible admission decision (ADR-0152). It prevents
subsequent vault reads; a Job or host operation that already acquired a Generation
continues. Password/mode changes and reset likewise do not cancel running Jobs.
Queued work without a Generation can receive credential-unavailable/locked.
Never implement soft lock by revoking a Connection Revision, and never send the
master password or vault encryption key to a Worker. Explicit native operations
may present the owner-Window unlock sheet before submission; the Host's Job
watch, which answers credential requests, never opens a password prompt. Local
and anonymous operations do not need vault unlock.

Connection revocation immediately fences host dispatch and late reading-job
results. The Worker acknowledges only after installing the exact revision's
read fence. Missing acknowledgement within the configured control deadline
fails the Worker epoch. Retained zero-source-I/O structure may remain readable
after acknowledged revocation; the fence does not claim to recall copied
secrets or already-sent service requests.

The common implementation is split across four narrow owners. The Protobuf
contract defines bounded source, credential and revocation records;
`prisena-core` keeps Window/Open/Session correlations and exact retained remote
bindings; `prisena-format-plugin-host::WorkerConnection` owns finite control RPCs
and epoch failure; and `prisena-format-worker-runtime` exposes only the decoded
read-attempt/completion gates to adapters. Tauri resolves credentials from the
retained native binding and drains Connection mutation fences to all selected
Workbenches. Production adapters must use these gates around every cache lookup,
request and retry before their Session cutover.

## Worker-owned Inspection Sessions

Open is a Worker Job. Complete capture, required validation, final Revision
witness/closure checks and a complete format-native Retained Account precede
the Worker-local Session Publication Point. Every supported reachable subject
has retained evidence or a terminal typed availability. Failed/canceled Opens
publish no Session.

The Worker mints the Session ID inside its epoch and owns its arena, source
state, provider and engine context. The host stores one Window-owned Host
Session Handle resolving Worker, epoch and Session plus bounded presentation
state. The renderer never chooses a Worker or routes by display path.

Host Session Attachment is result delivery, not publication permission:

1. Worker publishes and returns its Session identity plus its bounded
   Inspection Document in the Open Job Result.
2. Host checks common correlation, ownership, epoch and bytes; the frontend
   strictly decodes the document.
3. Host reserves one opaque handle for the exact live destination, then combines
   idempotent receipt and attachment behind pre/post ownership checks. An
   uncertain receipt retries with the same reservation.
4. Closed owner, absent destination or document decode failure discards/releases
   only this new Session. Receipt, attachment, close and expiry races settle at
   most one attachment.

There is no PreparedCandidate/CommitCandidate/AbortCandidate protocol, host
resource ledger or candidate commit. The Worker enforces its supported local
limits and reports the applied policy and scope-labelled use. Reports are not
RSS or independently verified host accounting.

The last File/Run Tab reference removes the host handle immediately and sends
idempotent background release. Slow ordinary release alone does not kill the
shared Worker. Epoch loss invalidates every dependent handle; explicit Reopen
creates a new Session in the same File slot with only accepted draft/navigation
intent.

## Asynchronous Worker Jobs

Open, Query, Generate, Preview and Introspect use the common Job interface.
Retained Overview/Structure/Outline projections are bounded zero-source-I/O
calls with separate capacity and no Job. Explorer recognition and native
Settings/Connection management remain host operations.

| Job state | Meaning |
| --- | --- |
| `queued` | Accepted with bounded parameters and terminal/result reservations; no adapter/source/credential work. |
| `awaitingCredentials` | Execution/result capacity is reserved and the fresh host credential response is pending. |
| `running` | Execution and its operation/source budgets have started. |
| `canceling` | Cancellation is installed; execution capacity remains occupied while work drains. |
| `succeeded`, `failed`, `canceled` | Immutable terminal outcome after adapter/helper/request work has drained. |

The common gRPC interface provides Hello and WatchLane on both lanes. The
control lane provides SubmitJob, LookupSubmission, RetireSubmissions, PollJobs,
SupplyCredentials, CancelJob, AcknowledgeResult, DiscardResult,
ReleaseSession/Owner, RevokeConnectionRevision, ApplyAdmissionPolicy and
its scope-labelled resource report, and Shutdown. The bulk lane provides
StageInput, FetchResult and ProjectRetained.
Generated method spellings may differ; these meanings, lanes and correlations
may not.

A stable monotonic submission identity plus immutable-envelope digest makes
Submit retryable after an uncertain RPC result. Duplicate identity returns the
same Job/disposition; changed bytes violate the protocol. Cancel can fence an
uncertain submission. A bounded unretired window and contiguous retirement
watermark reject old late submits without permanent tombstones or a 4,096-job
epoch exhaustion rule.

Progress is one constant-size latest snapshot, coalesced no faster than 250 ms,
with terminal/urgent control independent from progress. Do not accumulate an
event history. Input and result transfer use exact declared totals, bounded
chunks and aggregate buffering; compression cannot evade decoded-size limits.

### Delivery to the WebView

The WebView never reads a Job's state; the Host pushes it
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md),
decision 7). `dispatch_format_operation`, `dispatch_format_query` and
`dispatch_format_generation` each take a `tauri::ipc::Channel<FormatJobEvent>`
(`onEvent`) beside their request, whose private payload is a nested JSON
object the Host encodes for the Worker. The reply is the dispatch disposition
(`accepted`, `duplicate`, `fenced`, `unspecified` or `uncertain`) with the
submission sequence and, when known, the Host Job id. On the Channel the Host
pushes, in order:

| Event | Fields | When |
| --- | --- | --- |
| `submitted` | `jobId`, `submissionSequence` | Once the Host knows the Job: before the dispatch replies, or after it resolved an `uncertain` dispatch |
| `progress` | `jobId`, `state` (`queued`, `awaitingCredentials`, `running` or `canceling`), optional `phase`, `completed`, `total` and the generation counters `currentTable`, `currentFormat`, `acknowledgedRows`, `completedOutputs`, `totalOutputs` | Whenever a nonterminal reading differs from the last one pushed |
| `completed` | `jobId` | The Job succeeded; its result is ready to fetch |
| `failed` | optional `jobId`, `code`, optional `subject` | The Worker's failure code and subject (`unspecified` if it stated none), or the Host's own fixed code and subject when it can no longer follow the Job (a lost epoch, a closed Window, a fenced source, a Job it no longer tracks) |
| `canceled` | optional `jobId` | The Job, or a submission fenced before its Job existed, was canceled |

Exactly one terminal event ends the stream; the Host then drops the Channel.
A dispatch the Host refuses without a Job (`fenced` or `unspecified`)
registers no watch and pushes nothing. Progress counters are exact decimals;
phase, code and subject text keep the Worker's bounds above.

The Host owns the watching (`src-tauri/src/job_events.rs`). It keeps one watch
task per Worker connection epoch: when a Job joins, the task reads at once,
and then every 150 ms it reads every watched Job of that connection with one
batched `PollJobs` call per owning Window (`Workbench::poll_jobs`, at most 256
Job ids per call), with the same validation, source fencing and
generation-loss rules as any Host reading, and fans the readings out to the
Jobs' Channels. The Worker's `WatchLane` stream carries only lane liveness, so
this private poll stays between Host and Worker; a lost connection fails every
Job it carried with `workerEpochFailed` (a generation with `workerLost`, while
the Host records its publication as `unknown`). A reading that carries a
credential request is answered by the watch: it resolves a fresh credential
through the retained binding and supplies it, or supplies its unavailability.

An `uncertain` dispatch (the submit RPC timed out) is resolved by the watch,
not by the WebView: it looks the submission up by its sequence
(`LookupSubmission`), pushes `submitted` when the Worker knows the Job, and
otherwise ends the stream without a Job — `failed` with the Worker's `unseen`
or `retired` code, or `canceled` for a submission fenced before its Job
existed. It never resubmits. Cancellation stays a command:
`cancel_format_job` for a named Job and `cancel_format_submission` for a
submission whose Job the Host has not named yet; the Job's own terminal event
reports the outcome.

A completed Job's result is fetched with one command,
`fetch_format_job_result` `{jobId, payloadKind}` (`json` or `binary`), which
returns one raw `tauri::ipc::Response` that the WebView receives as an
`ArrayBuffer`:

```text
[u32 big-endian envelope length][UTF-8 JSON envelope][private payload bytes]
```

The envelope is `FormatJobResultEnvelope`: the verified worker-local
`workerJobId`, `payloadKind`, the exact `payloadBytes`, `publishesSession`
and the optional `queryRun` and `generationResult` envelopes. The envelope is
at most 1 MiB and the payload at most the 64 MiB private-payload bound. A
`json` payload is the Worker's UTF-8 JSON, which the Host checks is JSON
(discarding the result otherwise) and the frontend parses once; a `binary`
payload is the Worker's [tabular frame](#tabular-result-frames), passed
through untouched. Nothing is base64-encoded or wrapped as JSON text. Fetch
stays repeatable while the result is retained; an absent result is the error
`formatPluginResultUnavailable`. Acknowledgement
(`acknowledge_format_job_result`), discard (`discard_format_job_result`) and
the Host's delivered-result retention below are unchanged.
`project_retained_format_evidence` answers with the same framing: a
`RetainedProjectionEnvelope` (`payloadKind` `json`, `payloadBytes`) and the
plugin's private JSON. Both envelopes and `FormatJobEvent` are schema roots,
so the frontend proves them with generated validators and then checks the kind
it asked for, the payload length and the event order.

## Scheduling, settings and results

The complete configurable defaults, timing classes and cross-field behavior
live in [Application Settings](../APPLICATION_SETTINGS.md) and
[ADR-0142](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md).
Every accepted Job freezes a Job Policy Snapshot. Shared admission changes
affect later admission and drain down without canceling, evicting or resizing
accepted work; each RPC keeps its starting deadline.

A Job's result allowance is the smaller of its operation's declared maximum and
its frozen `resultPayloadMib`. Parquet Query operations declare the 64 MiB
contract ceiling; their effective default is 8 MiB. Other Parquet operations
declare a 2 MiB result ceiling. A Query fits its frame to the allowance: the
engine is fully drained and its totals cover the whole execution, rows beyond
the frozen `resultRows` bound (default 500) are counted but not retained
(`rowLimited`), and the retained rows are trimmed to the longest prefix whose
encoded frame fits (`byteLimited`). The Worker measures the encoded Arrow IPC
bytes rather than estimating them. Only a frame whose header alone exceeds the
allowance fails the Job with `resultTooLarge`, before a success envelope is
constructed; the Worker and Session remain usable. A data Preview window is
bounded by the smaller of its allowance and 2 MiB and trims rows the same way.

The Worker schedules the oldest eligible Job under its class, Session and
resource capacities. One Session has at most one unfinished Query; one Window
has at most one unfinished Generation Request. Credential wait and cancel drain
keep their reserved execution slots. Control and retained projection capacity
remain independent.

The typed in-memory defaults admit four concurrent retained projections, retain
at most 4,096 unretired submission/fence identities and expire unclaimed staged
input after 30 seconds. A poll carries at most 256 Job IDs. Progress phase text
is bounded to 64 ASCII bytes, and failure code/subject text to 96 ASCII bytes;
invalid adapter text is replaced rather than truncated. Configurable values are
persisted in the schema-V5 Settings document.

Post-retirement result receipt reconciliation uses a separate bounded set of
at most 4,096 lightweight records. A record carries no result bytes and is
reaped after the 35-second transfer-plus-control allowance.

Normal process shutdown first allows the default 30-second Job cancel drain
plus the 5-second control acknowledgement allowance. Only after that phase does
the separate 2-second startup-protocol stop/reap grace begin.

Terminal execution outcome is separate from result availability
(`available`, `claimed`, `discarded`, `expired`). Fetch is repeatable while
retained. The host stores the complete bounded result and any handle
responsibility before idempotent receipt. Expiry never renews on poll/fetch and
only grants a bounded in-progress transfer/receipt allowance.

An unclaimed Open expiry releases its already-published orphan Session. A
claimed Session follows Tab references. Delivered Query Runs remain individually
bounded, immutable host snapshots after Worker loss. The native Host retains
`delivered_results` and Query snapshots until owner teardown, including after the
last Session reference closes. Releasing Workbench slots therefore does not
release all native result bytes, and an individual payload bound is not a
constant-memory bound for a long-lived Window. The SDK retention diagnostics
count Workbench references separately; automatic native result eviction remains
outside this contract. Generation result expiry never deletes a filesystem
output.

### Tabular result frames

Query Runs and Inspection Document `rows` windows (data Preview included) are
delivered as one binary frame instead of JSON rows:

```text
[u32 big-endian header length][UTF-8 JSON header][Arrow IPC stream]
```

| Part | Contract |
| --- | --- |
| Header length | At most 16 MiB; the header and stream together fit the Job's result allowance, and the frontend refuses a payload over 64 MiB |
| Header | One closed JSON object: `prisena-model`'s `QueryRunResultHeaderV2` (`schemaVersion` `prisena-query-run-result-v2`) for a Query Run or `DocumentRowsHeaderV1` (`prisena-document-rows-v1`) for a document `rows` window; unknown fields fail |
| Stream | One Arrow IPC stream written by the Worker's `StreamWriter` from the retained record batches: schema, batches and end-of-stream marker, including for zero rows |

A Query header restates `runId` (the Worker Job), `sql` and `targetRevision`,
and carries `engineVersion`, `planEvidence`, `columns` (engine label and family
per Arrow field), the retained `batches` summaries, `observedEngineOptions` and
`coverage`: `totalRows`, `retainedRows`, `totalBatches`,
`retainedBatchSummaries`, `rowLimit`, `cellCharacterLimit`, `truncatedCells`,
`payloadLimitBytes`, `rowLimited` and `byteLimited`. A document `rows`
header is described [below](#inspection-document-payloads). Top-level `Utf8`,
`LargeUtf8`, `Utf8View`, `Binary`, `LargeBinary` and `BinaryView` cells longer
than the frozen `resultCellCharacters` bound (default 4,096; always 4,096 for a
`rows` window) are cut in the Worker and counted; nested values are not cut.

The host does not parse frames: a tabular frame is the `binary` payload of
the [framed result](#delivery-to-the-webview) and reaches the WebView as a view
of the same `ArrayBuffer`. `src/api/tabularPayload.ts` validates the length,
fatal UTF-8, the header against its generated validator, the IPC continuation
marker, columns against the Arrow schema and coverage against the retained
rows, and for a Query the Job, statement and source Revision it dispatched,
before building one immutable `{header, table}`. Open results, pages, listings
and custom-block accounts are the `json` payloads of the same framing.

### Inspection Document payloads

Every plugin publishes an Inspection Document
([SDK](FORMAT_PLUGIN_SDK.md#the-inspection-document),
`crates/prisena-model/src/document.rs`). Its payloads use the ordinary
operation classes and Host paths; nothing in the Host names a document:

| Payload | Operation class | Request | Result |
| --- | --- | --- | --- |
| Open | `open` | the Host's Open request | JSON `prisena-open-document-v1`: the common overview (Session id, source name, path, Revision, size, modification time, warnings) and the document |
| Page | `retainedProjection`, or `liveRead` for a page the reader opens explicitly | the page's or descriptor's `load.request`, or a table's `more`/`previous` request | JSON `prisena-document-page-v1`: the whole page |
| Outline listing | `retainedProjection` | an outline node's `more.request` | JSON `prisena-document-outline-v1`: at most 1,024 child nodes and an optional `more` |
| Custom block account | `retainedProjection` | the request the producer's renderer names | the plugin's private JSON, decoded only by that renderer (Parquet's Quick Look account is `prisena-model`'s `QuickLookAccount`, proven by its generated validator) |
| `rows` window | `liveRead` | `{request, offset, limit}` with `limit` from 1 to 100 | a tabular frame with a `prisena-document-rows-v1` header: `offset`, `limit`, exact `total` or null, `columns`, `capturedColumns`, `totalColumns`, `retainedRows`, `byteLimited`, `cellCharacterLimit`, `truncatedCells`, `annotations` (at most 8, one value per retained row), `notes` (at most 16), `warnings` |

The Worker validates every document, page and listing against the model's
bounds before encoding (`document_support.rs`) and fails the Job rather than
emit an invalid payload. A `rows` window is bounded like any rows frame: the
smaller of its result allowance and 2 MiB, top-level string and binary cells
cut to 4,096 characters, trailing rows trimmed with `byteLimited`. The
frontend resolves a document's `functionId` only to a Function of the
Session's own format with the class its directory states, and then dispatches
it like any other operation, so source authority, capability and epoch checks
are unchanged. Retained projections read no source; a live page read (such as
Parquet's Page detail, `parquet.page-introspect`) and every `rows` window
read the source again, and only on the reader's explicit action.

The Parquet adapter (`parquet_document.rs` over `parquet_adapter.rs`)
publishes the Overview, Schema and Row Groups pages, and links to Row Group,
Column Chunk, Page and Page detail pages and to schema fields; its outline
lists Row Groups, Column Chunks and Pages lazily. Its `parquet.preview` rows
windows annotate what their scope does not fix: each row's Row Group for the
file and a schema field, its Page and Page row for a Column Chunk, its Page
row for a Page; a note names the Page-to-row evidence (the Offset Index, the
Data Page header or the flat value count), and a position is never presented
as a logical row.

The `csv` plugin (a development selection) serves one local standalone file:
table members and remote sources are refused. Its Query binds a DataFusion
`ListingTable` with a `CsvFormat` of the detected dialect and the inferred
schema. The file's size and modification time are compared with the Open
Revision when the table is bound and again after execution, and before and
after every live read; a change fails with `sourceChanged`.

## Query contract

The optional diagnostic fields report Worker execution/finalization
duration and retained private-result byte count in the exact gRPC
`SubmissionSnapshot`. The Host may print those bounded values under an
explicit local trace mode, but they are not Job status, source authority,
publication evidence or a frontend result field. The descriptor identity and
the one Worker binary change together with the Host; the build identity in
Hello refuses an older Worker and no compatibility fallback accepts it. See
[plugin performance diagnostics V1](plugin-performance-diagnostics-v1.md)
for stage meanings (since phase P7 its per-poll `jobRead` and `nativePoll`
stages are `jobEvents`, one record of a Job's event count and WebView handling
time, and `nativeWatch`, one record of a Job's Host watch) and the
[SDK acceptance report](parquet-plugin-sdk-acceptance-20260926.md)
for receipt-bound native measurements and their limits.
The Host's inherited control and bulk Unix streams additionally count actual
HTTP2 transport bytes by direction. Their cumulative totals belong to one
plugin process, even when concurrent Jobs share its lanes; no Job-level byte
attribution or application-wide resource permit follows from the counters.

Query is a Worker runtime service
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md),
decision 4). A plugin that declares Query implements
`DefaultFormatAdapter::table_provider`, binding one retained Session to a
DataFusion `TableProvider` together with its source Revision and a guard
(`QueryTable`); the default refuses with `unsupported`. The Worker routes every
engine-execution operation to the shared executor in
`crates/prisena-default-worker/src/query_engine.rs`, which decodes the closed
`{sql}` request, validates and applies the frozen engine settings, builds the
`SessionContext`, registers the plugin's provider as `data`, plans under the
read-only guard (DDL, DML and statements such as `SET` are refused and only one
statement is accepted), executes one physical plan with cancellation, fully
drains it, has the plugin validate its source Revision, captures real
totals/terminal metrics from the exact executed plan and encodes the frame.
Planning refusals fail with `queryPlanningFailed`; engine failures fail with
`queryExecutionFailed` or the plugin's recorded source failure. Plugins never
see SQL. DataFusion lives only in the Worker; the host stores no provider or
engine context.

Deterministic acceptance controls exist only in a Worker compiled with the
Cargo feature `query-test-controls`, which a build configuration enables with
`testControls: true` (the `*-development.json` configurations; `default.json`
omits it, so the default build never honors them). A statement beginning with
`/* prisena-test:hold */` holds its Job after the table is bound until it is
canceled, at most 120 seconds (`queryHoldExpired`); one beginning with
`/* prisena-test:fail */` fails with `queryInjectedFailure`. Without the
feature both are ordinary SQL comments.

Every Run records Target Binding, qualified Query implementation, Worker/epoch,
engine identity, observed runtime version or explicit unavailability, execution
locus, applied frozen engine/Job settings and result/evidence coverage in its
`QueryRunEnvelopeV1`, even if no Plan exists. Client SDK version is not engine
evidence. The frontend presents every plugin's Run with the same pages and the
one Arrow grid; no plugin defines a private Run result type.

Raw, Map, Profile and metrics availability are independent. Optional missing
Plan evidence does not fail an otherwise complete Query. Same-execution metrics
remain distinct from a separate PlanOnly Explain; presentation never parses Raw
text to invent topology. Private engine evidence uses exact compiled profiles,
not a universal operator DTO.

The fixed frontend can validate bounded declared engine setting schemas while
the Worker is stopped. The Worker applies them and performs semantic/source
validation. No arbitrary engine key/SQL `SET` passthrough or host engine parser
is admitted.

## Worker-owned generation

`DelegatedOutputAuthority` is native-only and carries the exact
parent bytes and directory identity; Generate Jobs expose bounded progress and
`notPublished`/`published`/`unknown`; the Worker runtime owns identity-safe
staging cleanup and a no-replace publication claim; and the host validates the
bounded result before installing its current binding. Tauri owns the picker,
Finder command and conversion of an opaque output reference into an ordinary
fresh Open source. The lifecycle adapter and its fake writers/helpers are
non-shipping test infrastructure.

The host turns an opaque local Root/picker selection into Delegated Output
Authority for exactly one normal child name under a canonical parent. The
Worker opens/revalidates that parent, creates an exclusive hidden mode-0700
staging child, runs all selected writers, validates the exact complete output
set and publishes once by same-parent no-replace rename. Output authority grants
no opened-table write or remote credential access.

The selected writer executes inside its owning Rust Worker and obeys the generic
Job cancellation, drain, bounded result and publication rules. The default
selects only Parquet; five additional Rust writers are available through explicit
development configurations. ORC/Hudi generation and their former one-shot C++/JVM
children are absent. Test helpers do not establish a shipping capability.

Cancellation/owner release and publication compete at one Worker-local claim.
An accepted fence prevents later rename; a winning no-replace rename makes the
directory user-owned forever. Terminal output disposition is `notPublished`,
`published` or `unknown`; loss during a possible rename never triggers automatic
retry, adoption, overwrite or deletion. Forced loss can leave a hidden staging
directory and no new epoch scans for it.

A successful bounded result returns safe relative outputs. The host derives
paths under the original grant, stores one current Published Generation Binding
per Window before receipt, and supplies Finder Reveal/fresh ordinary Open. A
new batch replaces that binding; old Tabs keep immutable readings with disabled
actions. A received binding can survive Worker loss and never owns filesystem
deletion.

## Cancellation, owner loss and teardown

Explicit Cancel acknowledges only after installing the operation/publication
fence, then occupies capacity until complete drain. Credential timeout fails
only its Job. Missing cancel/revoke acknowledgement or enforced cancel drain
fails the Worker epoch and supervisor cleanup affects its other Sessions.

Tab/Window owner release removes host authority immediately and asks for
background cleanup. Slow ordinary release alone is not a Worker-kill trigger.
For generation it also fences later publication once received; an already
published tree remains. Normal application quit stops admission, applies each
Generate Job's cancel-drain budget, then begins the separate Worker shutdown
grace. Forced termination remains capable of leaving unpublished staging.

Unexpected Worker/required-connection loss fences the epoch, jobs and handles.
The host never fabricates `canceled`. Already-delivered immutable Runs and a
current received Published Generation Binding remain; Worker-only data becomes
unavailable. Manual retry revalidates the same fixed package, waits for old
process-group reap and starts a fresh epoch without replaying Jobs or Sessions.

## Fixed safety bounds

The contract keeps finite fixed parser/wire bounds independently from Settings,
including 64 KiB control messages, 256 KiB bulk chunks, bounded concurrent
streams/buffers, at most 64 MiB and 4,096 chunks per transferred object, 32
Worker entries, 512 Functions, 64 diagnostics and a 1 MiB frontend
capability-directory projection. Credential components retain their 8 KiB
access-key, 16 KiB secret and 32 KiB token ceilings. Format decoders, generation
profiles and cleanup retain their own documented safety
ceilings.

Configurable capacity/result/deadline values remain finite, typed and within
verified catalog-supported ranges. Invalid combinations reject without
clamping. A configurable payload increase uses bounded chunking and cannot
raise hidden parser/wire ceilings.

The schema-V5 Settings document's `workerJobs` section carries all 20 registered
values. `nextJob` values enter the immutable submission envelope before
readiness/queue wait; `nextAdmission` values become callable only after an
exact revision acknowledgement and reductions drain without resizing accepted
work; `nextCall` values are copied once when each control or bulk exchange
starts. The same artifact-bound catalog identity validates stored values,
host requests, Worker application and frontend controls while a Worker is
stopped. Query and Generate execution timeouts default to none.

The catalog identity covers class/call applicability and its cross-field
constraints. Native request acceptance can mint a connection-independent
policy token containing the Settings Document Revision, common Job/result
limits and the current Open/Evidence read policy; a later Worker connection may
submit that older accepted token only after acknowledging an equal or newer
admission revision. Result fetch, completion and receipt carry their own call
snapshot so an acknowledged settings edit cannot shorten an exchange already
in progress. Shutdown derives its wait from accepted Jobs' frozen cancel-drain
budgets plus the acknowledged control deadline.

## Implementation and acceptance

The native contract is implemented: dual-lane/epoch admission, independently
verified packages, source/credential/revocation fences, Session publication and
receipt/expiry, cross-Window scheduling, cancellation, selected Query/Generate,
availability/retry and owner/process teardown. Routine gates include the locked
Rust unit tests, generated/import checks and the engine-free Host dependency
graph on both macOS targets. The prepared-package conformance lane and the Rust
integration tests that started real Workers were removed on 2026-09-26. Query
and Preview frames are checked end to end without UI by the Worker crate's
`host_query_tests.rs`, which drives the real Parquet and CSV adapters through
the Host API over an in-process gRPC runtime; it spawns no Worker process.
Job delivery is checked the same way: `src-tauri/src/job_events.rs` drives
the Host's watch over the lifecycle test Worker (`src-tauri/src/test_worker.rs`)
and records the events a `tauri::ipc::Channel` receives without a WebView for
a completed, failed, canceled, uncertain, unseen, fenced and Window-closed Job,
and `src-tauri/src/host.rs` checks the framed result and projection through
the real command handlers. Build or Browser Mock evidence alone does not
establish native acceptance.

- [P09 local native acceptance](parquet-plugin-p09-native-acceptance-20260926.md)
  records the default and A+B package matrix, independent process failure/retry,
  concurrent Jobs and bounded readback.
- [SDK local acceptance](parquet-plugin-sdk-acceptance-20260926.md)
  records four rebuilt receipt-bound applications, plugin-owned conformance,
  native functional and latency checks, and Workbench/native retention evidence.
  S06 is deferred: no SDK-specific orphan ownership was demonstrated, while
  native delivered-result snapshots remain owner-lived.
- [Native/startup history](format-plugin-native-startup-history-20260926.md)
  preserves the earlier cutover, variant, rollback and focused native receipts
  with their original limits. Old all-format defaults and helper tests do not
  redefine the current Parquet product scope.

Rollback requires an exact source revert and a rebuilt prior artifact/receipt
through the build plan. It is never an in-process fallback. This local macOS
contract does not establish signing/notarization, remote-release, x86_64 native
UI, a complete repeated theme/alignment matrix, unknown-format extension proof,
independent plugin version compatibility or a release latency/footprint budget.
