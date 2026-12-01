# Format Worker native lifecycle

> The default catalog reads local filesystem sources. The opt-in development
> catalog serves stock HDFS Parquet through the Host Range Channel.
> Earlier S3 and Reader records describe the paused branch.
> [Remote range sources](#remote-range-sources)

The [format plugin guide](PLUGINS.md) links the declaration, adapter and Workbench contracts.

## Payloads across the boundary

Every payload the WebView receives is a Rust type with a `schemars` schema,
generated into `src/generated/wire/` (`bun run wire:write`; see
[Architecture](ARCHITECTURE.md#types-across-the-webview-boundary)). A plugin
that gives a private payload a Rust type defines it in its wire crate,
`plugins/formats/<id>/wire` (package `prisena-plugin-<id>-wire`), and
registers it in `crates/prisena-schemas/src/registry.rs` so its renderer can
decode it with the generated validator, as Parquet's Quick Look does with
`QuickLookSeedV1`, `QuickLookRequest` and `QuickLookAccount`
(`plugins/formats/parquet/wire/src/quick_look.rs`). The wire crate is not part
of the native crate because the schema export compiles it and compiles no
engine or format: it may depend on `prisena-model` and the plugin contract,
and `bun run format-host:check` refuses any path from the export to an engine,
a format leaf or a native crate. The Host passes private payloads through
without decoding them (it checks only that a JSON payload is JSON).

The Worker reports each plugin's private payload compatibility fingerprint in
its description and startup Hello. The fingerprint covers the plugin's
`native.privatePayloadRevision`, shared `prisena-model` sources and the
plugin's `wire/` crate when present. Both crates contribute `Cargo.toml` and
their regular, non-hidden files under `src/`. Update the revision for an
incompatible shape authored outside those crates, such as a JSON field
written directly by a native adapter. Changes to the wire source require a
matching frontend and Worker build, including regenerating the WebView types.

| Payload | Produced by | Contract |
| --- | --- | --- |
| Open result | the plugin's `open` operation | JSON `prisena-open-document-v1`: `overview` (Session id, source name, path and Revision, size, modification time, warnings, and optional `queryColumns`: the Query table's column names as SQL reads them, a struct's members as `parent.member`, at most 4,096 labels listed once; `document_support::query_columns` derives them from an Arrow schema) and `document` |
| Page | the operation a page's `load`, a descriptor or a table's `more`/`previous` names: a retained projection, or a live read the reader opened; or a page's `detail` read, which the Workbench runs when it shows the page | JSON `prisena-document-page-v1`: the whole page, under the id asked for |
| Outline listing | the retained projection an outline node's `more` names | JSON `prisena-document-outline-v1`: at most 1,024 child nodes and an optional `more` |
| Custom block account | a retained projection the producer's renderer names | the plugin's private JSON, decoded only by that renderer |
| Rows window | the live read a `rows` block or link names, requested as `{request, offset, limit}` (limit 1–100) | tabular frame with header `prisena-document-rows-v1` |
| Byte window | the producer's retained projection or live read a `bytes` block's view names, requested as `{request, window}`: the view's own request object and a window ordinal of the fixed 16 KiB grid, never an offset ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)) | JSON `prisena-document-bytes-v1`: the window, the view's length as the read found it, and exactly that window's bytes in hexadecimal |
| Query Run | the shared executor | tabular frame with header `prisena-query-run-result-v3` |
| Run Evidence segment | a Query adapter, through its Job context's evidence writer: every started Query stages one, unless the Worker's staged evidence admits nothing of it | NDJSON records `prisena-run-evidence-v1` ([the record contract](#query-plan-evidence-and-shortfalls)), fetched in 1 MiB chunks after the Results ([Results and acknowledgement](#results-and-acknowledgement)) |

A tabular frame is `[u32 big-endian header length][UTF-8 JSON header][Arrow
IPC stream]`: the header at most 16 MiB, header and stream together within the
Job's result allowance, the stream written by Arrow's `StreamWriter` with its
end marker even for zero rows (the SDK's `tabular_frame.rs`; decoded by
`src/api/tabularPayload.ts`). A Query header restates `runId`, `sql` and
`targetRevision` and carries the engine version, columns (name,
exact type label and family per Arrow field), batch summaries, observed engine
options and coverage (`totalRows`, `retainedRows`, `totalBatches`,
`retainedBatchSummaries`, `rowLimit` (default 500), `cellCharacterLimit`
(default 4,096), `truncatedCells`, `payloadLimitBytes`, `rowLimited`,
`byteLimited`). A rows header carries `offset`, `limit`, the
exact `total` or null, its `scope` (what the rows are rows of: at most 8
crumbs, outermost first, each a label and the icon of its level; empty for
the whole source), columns, captured and total columns, `retainedRows`,
`byteLimited`, `cellCharacterLimit`, `truncatedCells`, per-row `annotations`
(at most 8, one value per retained row, each with an optional `icon` naming
the level its values count in and at most 100 `targets`, each a value the
window holds and the `PageDescriptor` of the page it names, such as a Row
Group ordinal and its Row Group's page), `notes` (at most 16), warnings and,
for a scope that cannot be read as rows, `unavailable` (`code` and `message`;
it then retains no rows).
Top-level string and binary cells longer than the limit are cut in the Worker
and counted; nested values are not cut. Rows beyond the row bound are counted,
not retained, and trailing rows are trimmed to the longest prefix whose
measured encoding fits (`byteLimited`); only a header that, with the Arrow
schema and end marker, alone exceeds the allowance fails the Job
(`resultTooLarge`).

### Query Plan evidence and shortfalls

`prisena-query` captures four immutable native artifacts from typed DataFusion
objects; terminal metrics still use the exact physical-plan `Arc` that executed
and drained. They travel as the segment's four `planPhase` records. Raw text
remains authoritative; operator graph v2 is a derived, artifact-local
projection, with no cross-phase node correspondence (ADR-0007/0008); only the
Executed phase's nodes name the Operator Instance they draw. The plan limits
(`RunPlanEvidenceLimitsV1`, in the segment's head) are four artifacts; 1 MiB
Raw UTF-8 per artifact; 2,048 nodes and 4,096 edges per projection; 256-byte
kinds and 4,096-byte labels; 16 attributes per node (128-byte names,
4,096-byte values); and 16 warnings per evidence/artifact/projection scope.
These are capture/transport bounds, never execution or complete-query bounds.
No plan limit bounds a metric: every observation the engine exposed is in the
segment's metric records, bounded by the per-Run budget alone (ADR-0180
decision 14).

A captured node may additionally carry `shortfalls`: at most **8** facts, one
per closed `RunPlanNodeShortfallKindV1` (nodes, edges, attributes, kind and
label bytes, attribute name and value bytes, embedded subqueries), each of
the projection's own graph or text. Each states `limit`, positive `omitted`,
`atLeast`, and at most **16** `warningIndices` into its own projection's
retained verbatim warnings. Thus a projection carries at most 16,384 node
facts; indices never name another artifact or projection. Empty facts are
omitted from the wire. Counts come from rejected attributes and actual UTF-8
cuts. Bytes are summed by field kind and the limit still applies per
individual field. Omitted graph roots are located on their captured parent
and marked **at least**, counting
only observed pending roots (at most `maxNodes` frontier entries inspected),
never their unvisited descendants; omitted input
edges are located on the captured child. Embedded expression subqueries count
measured omitted roots, with a projection inclusion limit of zero. Arithmetic
saturation is also marked `atLeast`. A scope warning cap can leave a fact's
indices empty; it never erases that node's shortfall. Raw truncation is scoped
to the artifact, and warnings without located facts stay unlocated.

Map, its quick look and Profile present producer facts without parsing engine
text; Show in Raw, and a cut Raw text naming the operator it was cut in, only
locate an operator's line by its own label (ADR-0182, #655 Q3).
The capture summary groups exact retained warning strings across Run, Artifact
and Projection, states their occurrence count and contributing scopes, links
the actual affected operators in windows of eight, and keeps the original strings in disclosures.
The total counts retained warning entries, including copies across scopes; it
is not a unique-warning count. Compact Map
and sequence rows use their secondary line for a shortfall; the full native
label stays in title/ARIA and the quick look.

In the fill layout, the artifact is a keyboard-focusable scroll region; Map
and Raw retain at least 240 CSS pixels of surface height. The labeled
capture-warning region independently scrolls at its existing 128-pixel cap,
so original strings remain reachable without shrinking or hiding the Panel.

Profile (#655) reads every Operator Instance of the segment, whatever any
projection drew, in two views. **Operators** is the executed tree in the
segment's pre-order, children by input, an instance with two parents listed
under each; each operator carries its share of the Run's summed engine
`elapsed_compute` summaries (none without such a summary, never a 0 the
engine did not report) and its `output_rows` summary. It opens on the
operator with the highest engine Σ `elapsed_compute`, orders by that share on
request, and a search marks the operators with a match and dims the rest.
Its inspector reads the chosen operator one line per metric: the Worker's
engine summary with the rule it names (Σ, min, max, Σ each, or a ratio's own
merge strategy — Σ/Σ, Σ/set or set/Σ, where "set" is the last merged
source's value DataFusion keeps), "recorded M of N" for a time or timestamp
some of whose sources recorded none, and, for a count, gauge or time over
several partitions, a strip of one cell per partition, each a real
observation — a labelled metric's highest of that partition — with the
highest marked and named by its partition and labels, and every partition
reporting 0 said in words. Its one toggle lists all of the operator's
observations instead; a metric's name lists only that metric's, under a
chip that also reads its summary, and a labelled metric — one with more than
one label value in some partition, on one partition or many — as heat cells
(partition × label value) above them, the active cell kept in view.
**Observations** is one table of every observation: one row per metric, its
engine summary and how many of its observations are listed (`2 / 4`), or
every observation after its one toggle, virtualized, `a–b of N`, never paged
or capped: rows are laid out in at most 15 million pixels, past which a
scroll position stands for its share of them, so every row stays reachable
where an engine stops laying out (Chrome near 33.5 million pixels). A search
covers the operator's number, kind and label, the metric name, the labels
and the engine's display of the value; facets count the observations it and
the three toggles (not recorded, repeated, native only) admit, by operator,
metric, partition and label; filters change what is listed, never what a
summary covers. Orders are plan order, value (counts, gauges and times
exactly, then instants, ratios and pruning parts; what has no order last),
metric and partition; one row per metric has no partition, so it reads a
partition order as plan order and its Operator header says so. A value
reads by its type through the i18n formatters, its exact digits in its
hover, its details and the Exact column; a Time of zero and a `null`
timestamp read as not recorded, muted, with their exact value; a Custom
metric reads only as its native display and is never summed; observations
that repeat a name, partition and labels each keep their row, `1 of 2`. An
observation's details name its operator instance, its position in that
instance's MetricsSet, its ordered labels, variant, MetricType and category
and the summary it belongs to, which reads back to every observation it
merged. Each view's toggle is the Run Tab's
own state. Nothing is combined, renamed or derived beyond the share and a
cell's shade; no missing metric, ratio or timing is filled in.

Plan's quick look on the Executed phase reads only the instance's
`summary`-type engine summaries, every one, then "See all N in Profile" and
"Show in Raw". Profile's Show in Plan selects the node that draws the same
instance; an instance past the Map's node limit still reaches Plan, which
says it did not draw it. The Executed Map states how many of the Run's
operators it did not draw, and a cut Raw text states where it ends its byte
limit, its full length and, where its lines locate it, the operator it was
cut in; both point to Profile, where every operator and metric is.

The additive ADR-0181 record contract is defined in
`prisena-model/src/run_evidence.rs` and exported as
`schemas/run-evidence-record-v1.schema.json`, with generated TypeScript types
and a validator. It defines `head`, `planPhase`, `operator`, `observation`,
`summary` and `end` records, exact decimal-string values for all 17 native
metric variants, nanosecond UTC timestamps or explicit `null`, native displays,
ordered labels and Run-local identities. Every engine metric value (counts,
gauges, nanoseconds, the three pruning parts, ratio parts and totals) and
every operator's partition count is a decimal string (ADR-0181 decision 7).
Partition IDs and in-Run ordinals (instances, positions, input slots and
counts) are small integers and stay JSON numbers (#654 resolution Q7): the
schema admits them up to 2^53 − 1, and the freezer refuses a capture rather
than emit a larger partition ID. A segment holds the plan phases
`logical.unoptimized`, `logical.optimized`, `physical.planned` and
`physical.executed`, in that order (`RUN_PLAN_PHASES_V1`) — all four unless
its Run's envelope names one its Worker could not keep
(`planPhasesNotKept`) — and its `end` states how many it holds. Its
plan-only types use `prisena.operator-graph` version 2, one projection per
phase, and retain plan bounds and up to eight plan-shortfall
facts per node, without metric fields or metric shortfalls. The head and plan
phases sit outside the per-Run budget, so each of their strings and
collections has a static cap: the Results header's 256-character identities,
1 MiB SQL and 96-character engine version, 512
characters for an artifact, node or edge identity, 4,096 characters per
warning, and the plan maxima above stated as lengths. Summaries exclude
Custom values and name their engine rule and source observations.

Summaries follow DataFusion's own `MetricValue::aggregate` exactly, which is
what its EXPLAIN ANALYZE prints: counters and gauges add as the engine adds
them, and `Time::add` counts each source as at least 1 ns, so Times
[0, 0, 5] summarize to 7 ns. A time or timestamp summary states how many of
its sources recorded a value (`recorded`); the presentation reads a time
summary whose `recorded` is 0 as not recorded.

The native prerequisite `prisena-query::run_evidence` retains the actual
execution root, with every wrapper DataFusion would otherwise build and drop
during execution: the implicit coalescer of a multi-partition root and, since
DataFusion 55.1.0's `ScalarSubqueryExec` merges a multi-partition subquery
input through a temporary `CoalescePartitionsExec` that no plan reaches, one
`CoalescePartitionsExec` that preparation places over each such input before
the Planned phase is drawn. That wrapper is what executes, so both physical
phases draw it, it is the same instance in both, and its operator record is
`implicit`; a Run's Planned and Executed phases both draw it. The inventory step reads each instance's `MetricsSet` membership
as its walk reaches it, copies native operator metadata and every parent
edge and keeps the exposed handles, without directly retaining a strong plan
reference. Membership is fixed at inventory: an inventory is a registration
snapshot, not a live registry, and registrations made afterward are absent.
The caller can release the real plan and context before consuming the
inventory to read final values, including updates to existing handles during
final destruction. Releasing stops nothing by itself: dropping a plan-held
`SpawnedTask` only requests its abort, so the caller must still wait for the
producers it started (such as the Query runtime's shutdown) after release and
before freezing. Custom metric implementations may themselves own resources.
The caller must therefore establish a producer-stop proof and collection
window separately; neither inventory nor freezing establishes a Capture
Outcome. Native labels and any values synthesized by `metrics()` are taken at
inventory time; final freezing never calls the released plan again.

The freezer reads native values into detached copies once, preserves
duplicates and ordered labels, and delegates summaries to
`MetricValue::aggregate` over those frozen values. Its remaining-byte
allowance counts encoded runtime records and line endings; the future segment
owner must also account for the head and end as non-plan bytes. Its buffers
grow geometrically but never reserve past that allowance and are shrunk when
each step ends, so the frozen records' allocation is their encoded length and
the staged-evidence ledger will count `encoded_records().len()`. Any failure
discards the runtime records, without a truncated subset, and reports at
least the observations whose membership the walk had read.
`freeze_runtime_evidence` remains the combined compatibility entry point.

The standalone frontend `src/api/runEvidence.ts` accepts arbitrary UTF-8 and
record chunk boundaries under a trusted total-byte allowance, uses the
generated validator and checks request echoes, plan bounds, the identities,
order and bindings of the phases the segment keeps (every phase but those its
envelope names not kept, each in its executor place), references,
engine-summary sources and terminal counts. When the segment holds operator
records, every Executed node names an existing instance of its kind (a prefix of that kind when the
projection cut it), the projection's root draws instance 0 and each of its
edges is a parent edge of the executed graph; when it holds none (metrics off
or not kept), no node names one; Planned and logical nodes never do. The
Rust test `golden_run_evidence_segment_matches_the_tracked_fixture` compares
a synthetic Run's segment byte for byte with the tracked
`tests/fixtures/run-evidence-golden.ndjson`, which
`tests/run-evidence-golden.test.ts` decodes at 1-byte and 1 MiB chunk
boundaries; the ignored `write_golden_run_evidence_segment` test regenerates
it on purpose. The reader keeps every plan phase that arrived complete when
delivery stops before the last, and the phases its envelope names not kept
with their bounds; an envelope that states no segment leaves it nothing to
fetch. It publishes runtime collections only after full validation;
complete plan phases remain available after interruption with runtime links
unavailable.
The Worker's [terminal capture](PLUGIN_WORKER.md#query-is-a-runtime-service) takes this inventory after its
barrier, freezes it once the plan is released, and writes the records into
every Query's segment. A claim feeds the segment to `RunEvidenceReader` one
chunk at a time and checks its end record's counts, and its Capture Outcome
against its capture profile, with the Run envelope. The Workbench keeps the
result as the Run Tab's one Run Evidence and reads its metrics through
`src/workbench/runMetrics.ts`: an index per Run (each Operator Instance's
observations in MetricsSet order and its engine summaries, the summary an
observation merged into, the nodes an Executed projection draws an instance
by) and readers of one value (its exact text, its unit by variant, whether it
was recorded, and a BigInt quantity for counts, gauges and times only), pure
and cached by the immutable evidence.

The SDK's `document_support.rs` holds the adapter helpers: `encode_open_document`,
`encode_document_page` and `encode_outline_children` validate and encode,
`operation_of` names one of the plugin's own Functions, `decode_rows_request`
reads a window request, and `encode_rows_frame` retains at most `limit` rows,
cuts cells to 4,096 characters and trims to the smaller of the allowance and
2 MiB. `decode_bytes_request` reads a byte view's window request and
`encode_bytes_window` validates and encodes the window it returns. The Worker validates every document, page and listing before encoding
and fails the Job rather than emit an invalid payload.

## Native lifecycle

### Description and admission

At application start the Host locates `prisena-default-worker` beside its own
executable (never on `PATH`) and runs `--describe` once: empty environment,
`/` as working directory, at most 1 MiB of output, 10 s. The Worker prints its
`BUILD_ID`, `WORKER_PROTOCOL_VERSION` and, per compiled plugin, its id,
format, provider, target kind and shape, its declaration's `open.order`,
recognition, Functions, exact operation catalog and private payload
compatibility fingerprint. The Host admits the
description only with its own build identity and protocol version, then admits
each plugin on its own facts: a valid id with the derived provider, every
Function owned by its format, Open and recognize present, a catalog that
validates against the Host's compiled operation contract, owns exactly the
declared target and whose Query and Generate classes match their Functions, a
captured copy (`CapturedCopyRead`) declared only for a file target, and
recognition within bounds. A matching-build description must provide a
lowercase SHA-256 fingerprint for each plugin. The described plugins that open a format, refused
ones included, are that format's whole-plugin default candidates: a new
independent Open or Generate uses the Settings choice when it names one of
them, else the one with the lowest `open.order`
([Application Settings](APPLICATION_SETTINGS.md#whole-plugin-default)).

| Outcome | Published state |
| --- | --- |
| Admitted plugin | One `notStarted` entry with its verified provider, format, Functions and implementations |
| Refused plugin | `failed`/`repairRequired` with the refusal code; valid peers stay usable |
| Another build or protocol | Every plugin `failed`/`repairRequired` with `workerIdentityMismatch`, subject `worker-<worker id>-host-<host id>` |
| Binary missing, failing (including a Worker-side catalog refusal such as `manifestMismatch`, which fails the whole description), unreadable or describing more than 32 plugins | No entry; the directory root fails with `missingWorkerArtifact`, `workerLaunchFailed`, `workerProtocolFailure` or `descriptionBoundsExceeded` |

The Host logs one `prisena format worker:` line naming the binary, its build
and the admitted plugins, or the remedy. It describes only once: restart the
application after rebuilding the Worker.

### Start, Hello and epochs

The following is the implemented Format Worker startup. The separate internal
[HDFS Reader startup](HDFS_READER.md#implemented-internal-foundation), whose real
application caller and native qualification remain pending, instead parses a bounded non-secret endpoint bootstrap, confines to numeric
NN/DN TCP tuples, then proves its own role/build/nonce/epoch/bootstrap-digest
Hello before private secret delivery. Its Host-supervised lifecycle grants no
KDC/DNS/auth-file/scratch authority and does not change this Format Worker
startup or S3 profile. Historical helper runs qualify neither the role nor
its actual native library closure.

HD-12 preserves startup Hello/Stop/Stopped and adds a private Start/Profile/Grant
continuation with actual Reader import, NN/DN production and Host terminal
reporting. Its original Host debit/exporter/caller and native acceptance remain
HD-13; [HDFS Reader](HDFS_READER.md) owns the exact boundary. The separate fixed
range codec/client/SDK bridge has a distinct 492-byte native Reader descriptor
grant and authenticated ordered Job-control claim/refusal path. Its one-use
per-Job lease never enters retained `SourceAuthority`; actual runtime Job IDs
are independently bound and physical sockets are checked/closed on rejection.
The runtime refuses every supply until a genuine retained-source/readiness/
witness and original cross-role payment gate exists. The internal Reader producer does not create the still-missing Host final
receipt or Worker source admission; these transport checks grant no plugin
source authority.
The internal SDK `range_storage` now supplies exact Vec-backed storage and a
private Bytes-anchor registry using the actual original Task W/P. Its named
channel keeps body-read/validation/seal/post-fence together; concrete mutable
quarantines do not escape. It requires an opaque authenticated Host Format
partition whose constructor remains absent, so no cross-process Host loan or
application source is installed. Source drain, value/Arrow lifetime and actual
Job zero stay separate; [the source record](research/hdfs-funded-range-storage-verification-20261029.md) owns limits and checks.

Both Host and Worker must be rebuilt because these Rust contract modules enter
BUILD_ID. See the [source verification](research/hdfs-reader-foundation-verification-20261029.md).

The first authorized action for an entry, or an explicit Retry, spawns
`prisena-default-worker --plugin <id> --startup-fd 198 --operation-control-fd
199 --operation-data-fd 200 --descriptor-fd 201 --connection-epoch <n>
--scratch-fd 203 --scratch-path <private-path>` with
`posix_spawn`, its own
process group, an empty environment, `/` as working directory and `/dev/null`
standard streams by default. The confined Worker checks its environment,
working directory and inherited descriptors. The [harness CLI](PLUGIN_DIAGNOSTICS.md#run-a-plugin-from-the-terminal)
can explicitly inherit its caller's blocking stderr. Enabled diagnostics additionally supplies
`--diagnostic-fd 202 --diagnostic-generation <n>`; FD 202 remains optional and
distinct from mandatory scratch FD 203. Worker Log startup evidence uses the
optional `--worker-log-fd 204`. FD 204 is the nonblocking write end of an
anonymous pipe. A dedicated sender confirms confinement with a fixed
`ready` record, then publishes failure, panic and eligible development
records in bounded 512-byte frames. The development record versions
participate in Build Identity. Producer queue capacity is 32 records. The Host stops the
log reader on malformed frames, oversize records or more than 500 frames in
its one-second receive window. Loss affects log coverage. FD 202 remains
the separate data-free performance lane.
On the startup stream the Host sends its build
identity, protocol version, plugin id, a fresh 32-byte nonce and a process
epoch. The Worker answers with its own identity, protocol, plugin, provider
and operation catalog and echoes the nonce and epoch. A matching build and
protocol add the private payload fingerprint to the Hello. When the request
names a different build or protocol, the Worker reports its own identity in
a Hello the earlier Host can read, then exits.
The Host compares those values against the launch request and the admitted
description. A mismatch publishes `workerIdentityMismatch` and requires
repair. Changes to the build identity or private payload contract require a
paired build. A changed operation catalog requires an application restart
to read the new description. Five seconds cover spawn, Hello
and both lane handshakes: a timeout is `workerHelloTimeout`, a spawn failure
`workerLaunchFailed` (both retryable), a malformed Hello or early exit
`workerProtocolFailure`; every failure kills and reaps the process group.

Before it reads the startup request, the Worker confines itself with a
Seatbelt profile
([ADR-0167](decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md));
if it cannot, it exits (`confinementUnavailable`) and the Host sees an early
exit.
- First it loads what it can no longer reach afterwards: the system's TLS
  trust roots, for a plugin with the remote transport.
- The Host creates a unique 0700 scratch directory before spawn and passes
  its exact path and descriptor. The Worker verifies their no-follow identity,
  directory kind, uid and mode before confinement. Queries spill only there.
  The Host retains cleanup ownership until the leader is reaped and the process
  group is empty, including failed startup and SIGKILL. Cleanup traverses held
  descriptors without following links; replacement/moved roots and bounded
  failures remain reported obligations. Each attempt has 16,384 work checks,
  depth 32 and a two-second cooperative deadline. Host-crash orphan recovery
  is not implemented. [ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
  records this candidate contract and its separate native gates.
  Shutdown completion follows Worker joins and outstanding tasks, not the
  initial admission fence; concurrent shutdown callers join that completion.
  The native shell also joins synchronously on final `Exit`, since AppKit Quit
  can skip `ExitRequested` and process exit does not run Rust owner Drop.
- The profile denies by default beyond Apple's `system.sb`. Files are
  readable and writable only in the scratch directory and wherever a sandbox
  extension it holds allows.
- A plugin whose catalog declares remote reads also gets name resolution and
  outbound connections; a local-only plugin gets no network.
- Standalone sources arrive as descriptors. A table source also carries a
  read-only extension for its exact root; adapters use bounded no-follow
  descriptor-relative member operations. Generate holds its separate
  read-write output extension. Ambient paths outside these grants and scratch
  remain denied. The extension covers a subtree at process scope, so Session
  isolation and captured-inventory restrictions also need cooperative gates.

Host and Worker then speak tonic/prost gRPC over two private inherited Unix
streams: the control lane (Hello, lane watch, the
[Job channel](#the-job-channel), Session and owner release, revocation, policy,
shutdown) and the bulk lane (Hello, lane watch, staged input, result fetch,
retained projections). There is no TCP port, socket path or reconnect. The
fourth inherited descriptor is a Unix datagram socket, the descriptor lane:
immediately before submitting a local Open the Host sends the source descriptor it opened
there, as `SCM_RIGHTS` with a fresh 32-hex-digit ticket as the datagram's
only bytes, and the Open's grant names the ticket. The Worker claims it when it
authenticates the Submit, before functional admission, and keeps at most 64
unclaimed descriptors. Both source/output rights are owned by a move-only
claim guard, so every early refusal closes them. A grant whose ticket is
missing or unknown is refused. Preparation retains descriptors only in the
Host, with already minted bounded tickets; its move-only value is bound to
the original connection and is consumed by one Submit attempt. Local failures
and unsubmitted Drop leave no remote right. Ambiguous delivery/Submit failures
fence the epoch for actual supervised reap. Each
connection has its own epoch; loss of either lane, the process or a protocol
invariant fences that epoch with every Job and Session handle bound to it, and
old-epoch messages stay invalid even when a private id repeats. These checks
detect mixed builds; they are not code signing or Gatekeeper acceptance.

| Status | Meaning |
| --- | --- |
| `notStarted` | Admitted, no process; the first authorized request starts it |
| `starting` | One spawn and Hello in progress; concurrent requests join it |
| `ready` | The current epoch and both lanes accept declared work |
| `failed` | Description, launch, protocol or the epoch failed; recovery says cleanup pending, retryable or repair/restart required |
| `stopping` | Application exit fenced new work and is draining the Worker |

Rendering, hover, the Status Bar, Settings and recognition never start a
Worker. A waiting request keeps its Window, submission identity, frozen
authority and cancellation; a startup failure completes each waiter with its
typed outcome. Retry is offered only for `failed/retryable` with the exact
Entry State Revision, waits until the old process group is reaped, re-describes
nothing, and mints a fresh epoch. It restores Callability only: it never
replays Jobs, rebinds Sessions or regenerates output.

The Host publishes one bounded capability directory
(`prisena-format-capability-directory-v2`: at most 32 Workers, 512 Function
implementations, 64 diagnostics, 1 MiB; no paths or process ids) with a
monotonic revision. Every realm (main and Editor Windows) subscribes before a
full read, applies only newer revisions and rereads on gaps; a sync failure
makes Functions unavailable rather than falling back to the compiled bundle
(`src/formats/frontend/store.ts`). The Status Bar summarizes Worker
availability and opens the non-modal Retry panel.

The native directory and application-settings event callbacks are registered in
the owning Window's IPC realm. An Editor, including a warm document before its
projection connection, subscribes through its retained Owner bridge: only these
two event names are admitted, with the exact child Window authenticated and at
most five subscriptions per Editor. Three settings consumers, the directory
store and an optional Settings view fit that bound. Each child still decodes
the generated payload and owns its stores; forwarding lasts for the window,
independent of projection reconnects. Close/dispose stops forwarding and
unlistens once even if installation finishes late; cleanup rejection reaches
the existing window error surface. No new command or Tauri permission is added.

### Jobs and events

Open, live reads, Query and Generate are Worker Jobs; retained projections are
synchronous, zero-source-I/O calls with their own capacity. A Job moves
`queued` → (`awaitingCredentials`) → `running` → (`canceling`) → `succeeded`,
`failed` or `canceled`; each accepted Job freezes its policy snapshot, and
settings changes affect only later admission. One Session has at most one
unfinished Query; one Window at most one unfinished Generation Request.

Within each Operation class, pending owning Prisena Windows rotate, with FIFO
inside a Window. An Editor Window uses its Workspace's owner Window and adds
no fairness bucket. Each class keeps only its pending Windows and one bounded
last-started cursor, including across an empty queue; cancellation and release
remove empty buckets. A remote Job's credential wait takes its existing slot
and permit and counts as a start. Classes retain independent capacities and
eligibility, and policy changes do not preempt running Jobs. Rotation does
not shorten the wait behind a long running Query in the only Query slot.
The operation contract's `oldest-eligible-capacity-scheduling` semantic
revision v2 names this rule; protobuf remains v3.

Terminal `WorkerJobTiming` snapshots retain `execution_micros`,
`finalization_micros` and `private_result_bytes`, and may carry these fixed,
optional coarse phase durations. All durations use the Worker's local
monotonic clock, in saturating `uint64` microseconds. They include waiting
within the measured call; they are not engine CPU time, distributed timestamps
or a partition of the entire Job. An unentered or unavailable phase stays
absent; an observed duration below one microsecond may be zero. The first
adapter report for each closed phase wins. The fixed terminal accumulator allocates
nothing and takes no lock. Enabled streaming additionally enqueues each record,
without a lock, for the Worker's diagnostic thread, the only sender; diagnostics
never change the Job result.

| Optional field | Measured portion |
| --- | --- |
| `open_source_micros` | Descriptor attachment and source revision (`fstat`); remote source setup without local descriptor attachment |
| `open_read_micros` | Parquet footer/metadata and optional index reader calls, including source wait; CSV bounded source reading |
| `open_decode_micros` | Metadata load elapsed time minus those reader calls: Thrift decoding, metadata validation and Arrow schema/setup |
| `open_capture_micros` | Coarse Page structure capture, retained-accounting and Overview assembly; no probe in `check_live` or cancel drain |
| `open_document_micros` | Inspection Document construction and private reply encoding |
| `query_queue_wait_micros` | Runtime admission to execution slot/permit acquisition, before any credential wait |
| `query_plan_micros` | `sql_with_options` plus `create_physical_plan`; parsing and logical planning are not split |
| `query_execute_micros` | Executed-plan stream creation and draining |
| `query_encode_micros` | Arrow IPC body and JSON header/frame encoding |
| `query_metrics_micros` | Terminal metrics and bounded executed-plan evidence collection from the exact executed physical-plan `Arc` |

The Parquet metadata loader interleaves source reads and decoding, so the
read/decode split preserves its existing calls and ranges and measures the
remaining metadata work as a coarse residual, not pure Thrift CPU time.
Query metrics include the existing terminal plan formatting/projection that
collects those metrics. Completed scopes may survive a later failure or
cancellation; phases never reached remain unavailable. A Query canceled before
it acquires its permit has no queue-wait observation. Plugins lacking a phase
omit it. The development CSV plugin reports source attachment/revision,
bounded source reading and document construction; it has no Parquet metadata
decode or Page capture phase. These fields travel only on the existing bounded
terminal Job channel; they add no message, result fetch or protocol semantic
revision.

`dispatch_format_operation`, `dispatch_format_query` and
`dispatch_format_generation` take a `tauri::ipc::Channel<FormatJobEvent>`
beside the request (private payloads are nested JSON objects). The Host
submits the Job on its connection's [Job channel](#the-job-channel), which
accepts or refuses it outright. The reply is `{jobId}`, the Host Job it
submitted; a refusal is the command's error and pushes nothing. Every event
names that Job. The Host then pushes, in order:

| Event | When |
| --- | --- |
| `submitted {jobId}` | Once the Host knows the Job |
| `progress {jobId, state, phase?, completed?, total?, generation counters}` | Whenever a nonterminal reading differs from the last one pushed |
| `completed {jobId, workerTiming?}` | The Job succeeded; its result is ready to fetch |
| `failed {jobId, code, subject?, diagnostic?, detailOmitted?, workerTiming?, resultAvailable?}` | The Worker's failure and optional bounded public detail, or the Host's own failure when it can no longer follow the Job |
| `canceled {jobId, resultAvailable?}` | The Job was canceled |

An SFTP/FTPS Open Copy ([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md))
starts as a Host stage on the same Channel, before any Worker Job exists:
after `submitted`, `progress` carries the Host-only state `copyingSource`
with `completed` and `total` as exact decimal byte strings, at most four per
second. The Worker Open that follows keeps the same `jobId` and sends no
second `submitted`. A copy that fails ends in `failed` with an
`OpenCopyFailureCode` and subject `capturedCopy`; a canceled one in
`canceled`. Worker state forwarding never emits `copyingSource`.

Exactly one terminal event ends the stream. `resultAvailable` is present,
and true, only when a failed or canceled Query kept partial Run Evidence: its
result is then claimable as a completed Job's is, the Run's envelope beside
an empty Results object and its evidence segment
([Results and acknowledgement](#results-and-acknowledgement)). A Host failure
never states it. `workerTiming`
(`FormatJobWorkerTiming`) forwards the Worker's own diagnostic timing from the
terminal snapshot: `executionMicros`, `finalizationMicros`,
`privateResultBytes` and the ten optional Open/Query phases listed above,
under their camel-case names, numbers only. Each is present when the Worker reported
it within its bound (one hour per duration, 1 GiB for bytes, the plugin performance record bounds)
and omitted otherwise; with none in bounds, or from a Host failure or a
canceled Job, the field is absent. It never changes the Job's state, result or
order, and it is forwarded whether or not a diagnostics gate is on; only the
development build's Status Bar line reads it
([Shutdown and diagnostics](#shutdown-and-diagnostics)). A saturated duration
is outside the bound and omitted. The line places Query queue wait before
execution, and shows observed phases inside the execution reading; these
coarse measurements are not additive totals.

The watch (`src-tauri/src/job_events.rs`) runs one task per
Worker connection epoch. It reads its Jobs at once when one joins, whenever
the connection's Job channel pushes a snapshot, and at least every 150 ms; a
reading is the snapshot last pushed and costs no call. It answers credential
requests on the channel and pushes changed readings. The Host hands out only
the current readiness nonce, once per attempt, retaining its answered claim
even while an older pushed request is still readable. That claim is one bounded,
non-secret nonce per retained Job; pending handles stop authorizing an answer
when it completes. A new current nonce can claim a fresh attempt. Each credential
answer
(resolve, then supply) runs as a task the connection's watch owns, so a slow
resolution holds back no other Job's events: the watch answers each
readiness attempt once, settles answers in its own loop, and abandons the
answer of a Job that leaves the watch (canceled, its Window closed, its
connection lost): a resolution still pending is dropped, so nothing is
supplied for it. Every remote Job asks, one on an anonymous connection too; a
local Job never asks. A dispatch is never resubmitted. Cancellation is
`cancel_format_job`, sent on the Job's channel; the outcome is the Job's own
terminal event. A cancel asked for before the
Host names the Job is sent as soon as it does. `src/api/formatOperation.ts` is the one client
(`runFormatJob`): it validates every event and its order, resolves on
`completed` and rejects on `failed` or `canceled` with the Host's code, and
the failure states `resultAvailable`. The WebView does not read a Run's
segment yet: the Query client discards a failed or canceled Run's
evidence-only result as soon as it learns of it, so its staged evidence is
released at once rather than when it expires.

### The Job channel

[ADR-0168](decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)
carries each connection's Jobs on one ordered bidirectional stream,
`RunJobs`. It is the only way to submit a Job and to read, cancel, answer and
settle it; results, and a Query result's evidence chunks, still come from the
bulk lane's `FetchResult`. Neither side keeps a submission ledger.

- **Requests.** `JobRequest`s are numbered in increasing order: submit,
  credentials, Range Channel supply, cancel, acknowledge, discard and
  release. A request other than submit may name only a Job this channel
  submitted. For [Range Channel supply](#remote-range-sources) the
  Worker claims the SCM_RIGHTS descriptor before applying the request's
  ordering, Job ownership or supply admission checks.
- **Answers.** The Worker answers each request with one `JobAck`, in request
  order: the accepted `ControlAck`, or a rejection with its gRPC status code
  and message. A submit's answer names its new Job.
- **Snapshots.** Between answers the Worker pushes each of the channel's Jobs'
  snapshots when they change. A successful result's SHA-256 (of its exact
  bytes) and its envelope's JSON are prepared on the Worker's blocking pool
  before finalization takes the runtime's state lock; the checks against the
  Job's state (identity, policy, coverage, budget, source, cancellation,
  Session, publication) still run under it, so a cancel or source fence that
  arrives meanwhile still wins. Finalization checks the prepared envelope's
  actual byte length (at most 60 KiB) and its value/route rules without
  encoding it again. A large result therefore no longer
  holds up the channel's other answers and snapshots for its digest, and the
  reported `workerFinalize` still includes the preparation. The snapshot
  showing a Job finished with no result left to claim or discard is its last.
  A failed or canceled Query that kept partial Run Evidence finishes with that
  evidence available to claim, so its last snapshot follows the claim,
  discard or expiry. Until it is sent the Worker keeps the Job; after that it
  reaps it, and a request naming it is answered as for any unknown Job.
- **Release.** Release, and the end of the channel, give a Job up as an owner
  release does: cancel it if unfinished, discard its available result.
  Ending the persistent channel also retires the descriptor inbox, including
  unread rights, and fences the epoch. Ordinary Job refusal/cancel keeps the
  channel; a new channel does not resume a failed epoch.
- **Message budget.** Every request, answer and snapshot is one control
  message of at most 64 KiB (`CONTROL_ENCODED_MESSAGE_BYTES`), and one that
  does not fit would end the channel, so the variable fields are budgeted
  against it. The contract derives each bound from the message, and the
  contract and Worker runtime tests encode the widest message of each kind:
  - A result snapshot carries one Query Run or Generation result envelope of
    at most `MAX_RESULT_ENVELOPE_BYTES` (60 KiB): the message less a 4 KiB
    reserve (`RESULT_SNAPSHOT_RESERVE_BYTES`) for the rest of the snapshot,
    which takes under 2 KiB at its widest. The Worker validates an envelope
    against the budget before it reports it, a Generation's before its
    publication claim, and the Host fails the connection on one past it, as
    on any malformed result.
  - A submit carries its private request inline up to 32 KiB
    (`MAX_INLINE_PRIVATE_REQUEST_BYTES`); a larger one is staged on the bulk
    lane first. A Query submit also carries its settings snapshot, at most
    24 KiB (`MAX_QUERY_SETTINGS_SNAPSHOT_BYTES`): the message less the inline
    request and an 8 KiB reserve (`QUERY_SUBMIT_RESERVE_BYTES`) for the rest
    of the submit, which takes under 2 KiB at its widest. That bound is per
    field, and above the widest snapshot a declaration admits (64 settings,
    each key and choice at its bound: about 21 KiB). The whole message is a
    separate check: the Host measures each submit as the channel will send
    it and, while preparing it and before staging anything, refuses one past
    the message as `payloadTooLarge` (`job-request`); the connection stays
    live.
  - Credentials at their widest (an 8 KiB access key, a 16 KiB secret and a
    32 KiB session token) fit one message.
- **Failure.** A channel Job's reading is local and cannot time out, so the
  multi-step observation recovery of
  [ADR-0162](decisions/0162-recover-known-job-observation-timeouts.md) is gone.
  - A connection has at most one open channel.
  - Request numbers that do not increase, a wrong call context or any end of
    the persistent channel fence the Worker. Fencing is distinct from clean
    drain; active owners remain subject to process termination/reap.
  - The Host fails the connection when the channel ends while the connection
    is live, when the Worker answers out of order or reports a Job the channel
    does not report, and when a request goes unanswered for the control
    timeout.

`WorkerConnection::submit_on_channel` submits a prepared Job and returns a
`HostChannelJob` once the Job's first snapshot has arrived. The handle reads
the latest pushed snapshot, waits for the next, and sends the Job's requests;
dropping it before the Job settles releases the Job.
`PreparedHostJob::with_source_descriptor` / `with_output_descriptor` attach
the exact opened rights locally. Submit refreshes staged input and opens the
channel before delivery. A second attempt is `Conflict`; using another
connection is `PermissionDenied` before consuming or sending the original
rights. The connection holds at most 64 prepared source/output rights, shared
across its preparations; dropping each local descriptor returns that slot. This is
a retained-right bound, separate from total process FDs and source/memory
budgets. Releasing a source grant takes its FD/extension ownership away from
retained terminal Job records; already issued file holds survive until their
last Drop, while new acquisition fails.
`WorkerConnection::job_changes` changes with every pushed snapshot and when
the channel ends; the shell's watch waits on it. The Host crate's
`src/operation/job_channel/tests.rs` runs it against the real Worker runtime.
Its ignored probe measures each Job's latency and control-lane bytes on the
channel:

```sh
python3 scripts/probe-plugin-runtime.py --stages channel --output target/probes/channel.json
```

<a name="remote-range-sources-planned"></a>

### Remote range sources

**A2–A5 implemented.** The paired Worker protocol v4 carries the range scope,
readiness and supply. The Worker owns its endpoint for each reading Job and
retains the observed facts with its Open Session. The Host's range service
uses the Storage Access Layer, and Core checks the witness before publishing.
The v12 declaration, SDK and Parquet backing support loopback, stock
SIMPLE and Kerberos HDFS, and S3 files in the remote development selection. The contract comes from
[ADR-0298](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md),
[ADR-0299](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
and [D1](https://github.com/prisena/prisena/issues/1079).
[Build selection](BUILD.md#selection) · [HDFS reading](HDFS_REMOTE_READING.md)

ADR-0298 items 4 to 6 and ADR-0299 items 2 and 3 decide this much: one
remote range kind, introduced by a new declaration schema version; one Range
Channel per reading Job, with one end delivered over the existing descriptor
lane; requests that name an offset and a length of at most 8 MiB, several of
them in flight; a channel whose closing cancels the Job's reads; and Workers
that hold no remote credential and need no network. Those are the restart
plan's recommendations, which the owner accepted without reviewing them
item by item and may correct. Everything else in this section is a D1
recommendation: the version numbers, the names, the wire layout, the timing,
the build-selection flag and every rule about supply, stops and limits. The
owner has not reviewed these individually and may revise them.

**Source declaration and admission.** In
`prisena-format-plugin-source-v13`, the `sources` order is
`localFile`, `localDirectory`, `remoteRange`, `capturedCopy`.
Parquet declares both remote authorities. The captured copy follows
ADR-0242. A `remoteRange`
source requires a file target and derives
`OperationAuthorityKindV1::RemoteRangeRead` (`remoteRangeRead` on the wire)
and `SourceMode::RemoteRange` (`remoteRange`). It is an alternative to local
file authority for the declared Open, LiveRead and Query operations.
`native.fileReadLease` is unchanged: it still needs a file target whose only
source is `localFile`, so a plugin that declares `remoteRange` cannot
declare it.

The remote-range authority enters a plugin's catalog only in a build
selection that sets the optional boolean `remoteSources`, which defaults
to false. The default product and the existing development selections leave
it unset, so their catalogs stay local-only (ADR-0293, ADR-0298 item 9) and
Developer Detail remains available there. A selection that sets it can read
Parquet through the Range Channel. Condition 3 of
[ADR-0295](decisions/0295-admit-unclassified-local-development-diagnostics.md)
then withholds Developer Detail, Unclassified Detail, panic messages and
Development Notes from that Worker, for its local Jobs too. Replacing that
catalog condition with a per-Job one needs its own decision record.

`remoteSources` enables the `remote-sources` Worker and Host features.
Connections, HDFS and S3 Open, SFTP Open Copy and the A5 loopback entry
share this build flag.

A4 leaves `OperationAuthorityKindV1::RemoteRead`, `SourceMode::RemoteProxy`,
the wire value `remoteRead`, proto `RemoteSourceAuthority remote = 3` and the
credentials request in place as historical, refused shapes. The captured
copy uses the existing descriptor scope and gives the Worker one unnamed,
read-only file. The Host provides the content SHA-256 and the protocol's
observational provenance. A remote directory scope is deferred; a
[design proposal](research/remote-table-formats-design-20261125.md) describes
one for HDFS and S3 and awaits the owner's decisions.
Recognition still requires separate native admission. The sandbox uses the
existing profile without network rules.

The selected HDFS Browser offers declaration-owned extension hints and
explicit Open As for retained regular-file entries. Both resolve the
described native Open and require its `remoteRange` file mode. Core binds
the entry's native locator and observed identity before the existing range
Job starts. The Worker performs format admission through the supplied
channel. See [HDFS file Open](HDFS_REMOTE_READING.md#open-an-observed-hdfs-file).

The S3 Browser uses the same declaration-owned file hints and explicit Open
As. Open checks the retained row and the saved Mount while the native
Settings owner is held. The accepted file keeps its original Connection
Revision and literal object key. Each reading operation borrows its still-live
Binding and observes the same object before it supplies the Range Channel.
The Host closes the affected reads when the Binding is revoked. A source
revision change refuses subsequent work before success is published.

**Source scope.** Core holds the locator, Connection authority and Revision
Witness. Private protobuf `SourceAuthority.scope` includes
`RemoteRangeSourceAuthority remote_range = 5`. It has no fields. It marks
the source kind, and Open ships it with the existing
`SourceAuthority.source_reference`. Every fact that needs an observation
arrives with the supply below. The SDK exposes the supplied length,
provenance, deadline and async reads through `RangeSource`. The Parquet
`WorkerParquetReader` backs `ParquetRandomAccess` with it, including for
Open, and copies the supplied name, path, Revision and modification time
into its Open result. The shared Parquet reader joins adjacent ranges
within the smaller of the configured read ceiling and 8 MiB. Local and
remote reads charge the same `JobReadBudget` per joined read. Remote jobs
cap that budget at the supplied deadline, and remote Open uses the budget's
version-2 `parquet_open` profile. A random-access Open reads the footer,
the retained Offset Index and at most 16 KiB at each Page header, and skips
the bodies of larger Pages. Runs of Pages of at most 64 KiB, header
included, are read whole in blocks of up to 1 MiB. A Column Chunk of at
most 1 MiB still costs one request: it is read whole unless a consistent
Offset Index shows one window reaching all of its Page headers. The reader
declares the Range Channel's eight unanswered reads, so Open scans up to
eight Column Chunks at once under one shared Page allowance. A file with
1 MiB Pages costs about 1.6% of its bytes and one request per Page, so the
8,192-request Open allowance, rather than its 512 MiB, now bounds most large
files ([#1257](https://github.com/prisena/prisena/issues/1257)).

**Supply.** Submit carries no descriptor. When the Job takes its class slot
it enters `awaitingCredentials` and sends readiness in
`JobSnapshot.credential_request`. A remote-range request carries the Job, a
fresh readiness nonce and the source reference. Its Connection Revision stays
in Core. The Host validator accepts that absent field on the ready request.

The Job watch claims this request once, starts the operation clock at receipt,
and runs the [start observation](ARCHITECTURE.md#revision-witness-and-result-publication).
It drops the observation if the Job left readiness. Only a matching witness
allows the Format Plugin Host to create the socketpair and send supply.
After the HDFS Open's final source fence, its attachment carries the Host's
observed protection projection. The Workbench requires an explicit gesture
for live reads on HDFS and S3. Retained projections use the existing Worker
Session without range supply.

`JobRequest` reserves tag `8` and name `reader_range`. Its body uses
`SupplyRangeChannelRequest range_channel = 9`. The message carries these
fields, required by admission.

| Tag | Protobuf field | Binding |
| --- | --- | --- |
| 1 | `CallContext context` | Current connected Worker and epoch. |
| 2 | `JobReference job` | Exact Job submitted on this channel. |
| 3 | `string descriptor_ticket` | One-use ticket using the existing 32 lowercase hexadecimal digits. |
| 4 | `string source_reference` | Exact submitted or retained source reference. |
| 5 | `uint64 deadline_ns` | Absolute Host deadline from `CLOCK_MONOTONIC`, in nanoseconds: the arrival of the readiness request plus the envelope's deadline. |
| 6 | `string readiness_nonce` | The Job's current readiness request. |
| 7 | `RangeSourceFacts source` | What the start observation established. |

| Tag | `RangeSourceFacts` field | Content and bound |
| --- | --- | --- |
| 1 | `optional uint64 source_length` | Exact length in bytes. Zero is valid and still requires field presence. |
| 2 | `string source_name` | File name for display, 1–1,024 bytes. |
| 3 | `string source_path` | Display location, 1–8,192 bytes: the protocol scheme, the configured endpoint and the absolute path, with no user name. |
| 4 | `string source_revision` | 1–1,024 bytes: the protocol name, a hyphen and the first 24 lowercase hexadecimal digits of the SHA-256 over the Connection Revision and the canonical witness encoding. Core derives it. The Worker treats it as opaque. |
| 5 | `string modified_at` | The witness's modification time as RFC 3339 in UTC, at most 128 bytes. |

These are the bounds the remote provenance check applies. All fields exclude
control characters. HDFS file names preserve literal whitespace. A `RevisionWitness`
exposes its canonical encoding: A1 defines it for the loopback backend and
H3 for HDFS. The Worker runtime keeps an Open's supplied facts with its
Session. For a later Job of that Session it requires the supplied length and
Revision to equal them and otherwise fails the Job with `sourceChanged`,
subject `revision`.

The Host sends the descriptor via SCM_RIGHTS on the existing descriptor lane
before sending the request that names its ticket. The Host keeps its own copy of
the Worker end open until the Worker has answered that request, accepted or
rejected, or the connection is lost. Only then does it close the copy. On
macOS a socket in transit whose sender already closed its copy can lose its
receive side before the receiver claims it, and the Worker then reads EOF on
a channel the Host believes is healthy. The lane's rule that a sender may
close at once holds for files and directories only.

Once the Worker end is on the lane the Host always sends the request that
names it, even if the Job was canceled in between. The Worker claims the
descriptor before any rejection, so a rejected request closes it. Only a
transport failure of that request fails the connection epoch, as an unknown
admission outcome does today. The Worker claims the descriptor once,
requires a Unix stream socket and matches the request to the Job's readiness
nonce and remote-range authority. A rejected supply fails the Job in the
Worker with `sourceUnavailable`, subject `range-supply`. There is no second
supply for a Job.

The Worker bounds the supply wait with the Job policy's
`credentialWaitSeconds`. It rejects a late supply at admission even when
the timer has yet to run, and ends the Job with `sourceUnavailable`, subject
`range-supply`. That timer is a backstop: the
Host gives the phase before the supply one second less and then fails the
Job itself (see
[the envelope clock](ARCHITECTURE.md#operation-envelopes-and-process-limits)).
The Job watch drops a start observation whose Job has left it, as the watch
at `71f2d41a1` dropped a credential answer. Retained projections receive no
range descriptor. The Range Channel carries file bytes and fixed protocol
fields.

The paired control protocol is `prisena-worker-protocol-v4`.
The codec lives in `prisena-format-plugin-contract::range_channel`. It also
owns the failure code and limit axis numbers, and the Format Plugin Host's
range service maps a `StorageError` to them. Both the codec source and the
changed proto are inputs to [Build Identity](BUILD.md#build-identity). The
verified Hello, exact Job and source reference bind this socketpair to the
paired programs. Each range frame inherits that binding from its endpoint.

#### Range frame v2

Use a fixed 48-byte header, followed only by the data body for a successful
response. All multibyte integers are unsigned and big-endian. Offsets in
this table count from the start of the header.

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 4 | Bytes after this prefix, equal to 44 plus body length |
| 4 | 8 | ASCII `PRRANGE2` |
| 12 | 2 | Version `2` |
| 14 | 1 | Kind `1` Read, `2` Data, `3` Failed |
| 15 | 1 | Reserved, zero |
| 16 | 8 | Nonzero request ID |
| 24 | 8 | Offset in the bound file |
| 32 | 4 | Requested length in bytes |
| 36 | 8 | Frozen Job deadline from the channel supply |
| 44 | 2 | Failure code, zero except in Failed frames |
| 46 | 2 | Limit axis, nonzero only with failure code 5 |

Validate the header, frame size and kind before allocating or consuming
a body. A Read has no body. It requests 1 byte to 8 MiB at an overflow-free
offset plus length within the bound file, and it carries the supplied
deadline. The Worker's range client splits larger reads into requests and
handles an empty read without a frame. Assign IDs in stream write order,
strictly increasing without reuse. A response echoes the ID, offset, length
and deadline of the outstanding request. Data has exactly `length` body
bytes. Failed has no body, a nonzero failure code, and a limit axis that is
nonzero exactly when the code is 5. The
[Storage Access Layer](ARCHITECTURE.md#host-interface-and-dependencies)
tables list the codes and axes. Provider text and credentials have no
representation in the frame.

Several reads can be active and replies may arrive out of order. Match
by ID before admitting the response body. The Worker's range client keeps
at most 8 unanswered Reads on the wire for a Job. Further callers wait in
the client in arrival order until a slot frees, the Job is canceled or its
deadline passes. The client never refuses them. The Host enforces the
per-Job and process-wide
[range limits](ARCHITECTURE.md#operation-envelopes-and-process-limits) and
answers a request beyond them with a Failed frame that carries the limit.
That refusal ends the read, and the SDK does not retry it.

These are invalid framing and close the channel:

- a wrong prefix, magic, version or reserved byte, or an unknown kind, code
  or axis;
- a Read of length 0 or above 8 MiB, one that reaches past the bound file,
  one whose deadline differs from the supplied one, or one whose ID is not
  larger than the previous Read's;
- a duplicate or unmatched ID, or a response whose offset, length or
  deadline differ from its request;
- a failure code or limit axis on a Read or Data frame, or a Failed frame
  whose code and axis break the rule above.

A framing failure is a source protocol failure, and the side that detects
it closes the channel. Detected by the Host it is a Host failure with
`sourceProtocolError`. Detected by the Worker's range client it fails the
pending reads with that code. Keep range dispatch and writes independently
cancellable so a blocked response cannot prevent the Job from stopping.

**Abandoned reads.** The frame has no per-request cancel. A request whose
caller went away stays outstanding and keeps its slot until its reply
arrives. The client reads and discards that reply, and a Failed reply to it
has no effect. The Worker's drain before its terminal snapshot includes such
requests. The [loopback baseline](research/loopback-parquet-range-baseline-20261120.md)
includes a complete Query with a `LIMIT`. A cancel kind would be a later
frame version.

**Stops.** Core decides every stop, and the range service carries it out on
the channel. A user cancel goes first on the Job channel, as the existing
Cancel request. The Host stops range work for that Job only after the Worker
has answered, and only when the answer shows the Job is canceling or already
terminal. A cancel that arrives too late changes nothing. A read that the
stop interrupts then ends as a cancellation, and the Job takes the existing
canceled terminal. An owner release does not wait: the Host closes the
channel as it releases the Job, and nobody observes the terminal.

Every other stop is a Host failure:

- the Job's deadline, including the bound on the phase before the supply;
- a failed start or final observation, or an envelope that the final
  observation exhausts;
- revocation of the Binding, deletion of the Connection or a changed trust
  epoch, which stop range service at once with reason 11 or 12;
- a `read_range` refusal whose reason the frame cannot fully carry: 7, 15
  or 16;
- invalid framing that the Host detects.

The Host sends a Failed frame for every outstanding Read while the stream
can still carry complete frames. An interrupted partial response or a peer
that will no longer read closes the channel after bounded cleanup. The Host
joins the range work, releases the Worker Job and reports its failed terminal
with the corresponding code and subject. A snapshot the Worker reports afterwards does not
replace it, and no result of the Job survives the release. A read ended by a
close that neither a Failed frame nor a cancel explains fails in the SDK
with `sourceUnavailable`, subject `range-channel`.

An owner release also closes the Host endpoint while supply is in flight.
The Host's sending copy of the Worker endpoint stays with the supply call
until its answer or the connection's loss.

**Completion and the fence.** Worker exit or an unexpected EOF closes range
admission and stops queued and active reads. On normal completion the Worker
drains its reads, rechecks the endpoint after result preparation, sends the
terminal snapshot and then releases its endpoint. Range EOF alone conveys no terminal status. Since the two lanes
can arrive in either order, an idle EOF leaves the decision to the matched
Job snapshot and Core's
[final observation](ARCHITECTURE.md#revision-witness-and-result-publication).
A Failed reply ends only its read. The Worker decides whether that read was
fatal; the Parquet Open already treats a failed Offset Index read as a
warning. Publication is fenced by a Host failure as defined above and by the
final observation, not by a Failed reply alone. The Range Channel never
publishes a result.

### Operation failures

[ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md) adds public
detail without changing the meaning of existing failure codes or source fences.
`OperationFailureV1` carries `code`, `subject`, optional `diagnostic` and
`detailOmitted`. [ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md)
adds optional `origin`, `developerDetail` and `developerDetailOmitted`.
An origin is a first-party repository-relative source location of at most
160 ASCII bytes. A missing location stays absent, including on a Host refusal
without a Worker observation. A diagnostic has a closed `stage` (`planning`, `execution`,
`projection`), `message` and `truncated`. Its message is at most 2 KiB of UTF-8;
truncation ends at a character boundary. Controls other than tab, CR and LF
refuse detail. Omitted detail and present detail cannot coexist.

A native HDFS minimum-protection refusal can carry the Host's observed link
categories and supported DataNode cipher. ADR-0297 item 6 supplies this
public evidence through the bounded ADR-0164 diagnostic. The Host formats
the fixed protection and cipher values from its original Storage operation.
[HDFS protection boundary](ARCHITECTURE.md#storage-access-layer)

The failure-code inventory records codes, statically readable subjects,
producer crates and constructor categories. The scan follows named cross-crate
imports that resolve to a first-party failure helper. Its separate unresolved
list identifies expressions that need source review. The default product subset
follows the selected plugins, known Cargo conditions and the Tauri remote-source
selection on macOS. It includes
possible labels from value expressions whose branches cannot be distinguished
in the scan. Regenerate with `bun run failure-codes:write` after changing a producer. The check
reports a code appearing once when another code is one edit away.
[Generated failure-code inventory](../schemas/failure-codes.json)

Default product failures have actionable headlines in the shared or Parquet
English catalog. The Workbench uses the producing plugin's copy when available.
An unknown development code uses the original summary. Failure details and
their copied evidence retain the supplied Code, Subject and Origin. The
coverage test requires copy for each code in the generated default product
list. [Product copy coverage](../tests/failure-copy-coverage.test.ts)

Query detail can come from typed DataFusion SQL-parser or SchemaError leaves.
The producer unwraps at most 16 Context/Diagnostic/Shared wrappers or
singleton collections, excluding wrapper prose and backtraces. The shared
planner also supplies an optional `planningCategory` under
[ADR-0295](decisions/0295-admit-unclassified-local-development-diagnostics.md).
`unknownTable` identifies a submitted table reference absent from the
actual Query context and lists the Session's registered tables.
`readOnlyRequired` describes refusal by the read-only plan guard.
Both categories require the `planning` stage and carry bounded first-party
text. Arbitrary Plan, Execution, Internal, IO, object-store and External
strings stay outside the public diagnostic.
Unclassified planning errors and execution errors retain the existing fixed
code; the source guard's recorded failure still takes precedence. Engine text
is not translated. There is no structured SQL span or editor-range contract.

A retained projection preserves the adapter's failure in marked protobuf gRPC
status details. The Host validates it before adding `operationFailure` to the
existing `SelectedHostError`; the outer code/subject remain compatible.
Unmarked status text is not domain evidence. Malformed marked failures fence
the connection on either the initial RPC or stream; invalid Job diagnostics
are rejected by the channel's admission and also fence. A valid domain refusal
does not fence the Worker. Both the failed event and the command-error envelope
use Rust-generated frontend validators plus UTF-8/coherence checks.

Before pushing a snapshot, the Worker measures it against 64 KiB. One that
does not fit loses Developer Detail first and sets `developerDetailOmitted`.
If still oversized it removes the public diagnostic with `detailOmitted` set.
The original code, subject and observed origin stay. If it still does not fit, the channel ends with
`ResourceExhausted`; large successful envelopes are not fragmented, so a
result envelope is held to the budget that keeps its snapshots within the
message (see [the Job channel](#the-job-channel)).
The UI marks truncation and omission explicitly; performance logs carry no
diagnostic message. See [verification](research/plugin-operation-diagnostics-acceptance-20261003.md).

The Worker's compile flag and the actual source grant gate Developer Detail.
Only known local authority or a source-free Generation qualifies. The Host
independently requires a development selection and a local-only admitted
catalog, and strips the developer fields before retaining product snapshots
or projection errors. Developer Detail is bounded to 2 KiB of UTF-8.

Under [ADR-0295](decisions/0295-admit-unclassified-local-development-diagnostics.md),
Developer Detail may carry `unclassified: true`. After the build identity
matches, the Host permits this detail on the authenticated control lane
only for a development selection with a local-only admitted catalog. The
Worker also requires `developer-detail`, its own
local-only catalog and an actual known local or source-free Job. On the Job
channel the Host checks the grant it verified for that Job before retaining
the text. The formatter uses a fixed 2 KiB buffer, escapes controls and stops
at a whole UTF-8 character or escape.
It follows up to 16 causes. The Workbench and CLI label the detail and keep
its omission or truncation evidence. User-initiated export keeps that label.

Query admits typed engine causes on ordinary local source guards. It retains
public planning classifications and original source failures first. Opaque
provider errors, context prose and backtraces stay outside Unclassified
Detail. The native optimizer's regex parser errors are identified by their
exact locked `regex-syntax` type. Prepaid paths keep their static or
originally paid failure storage.

### Results and acknowledgement

Query and Generation contract validators check typed values and their route.
The Worker bounds the actual prepared envelope JSON (at most 60 KiB), and the
Host bounds the received bytes before decoding. Contract validation does not
serialize the envelope again to measure a copy. Generation also checks its
encoded envelope before claiming publication, so an oversized result cannot
publish outputs.

`fetch_format_job_result {jobId, payloadKind}` returns one raw response,
`[u32 big-endian envelope length][UTF-8 JSON envelope][payload]`: the
envelope (`FormatJobResultEnvelope`: `workerJobId`, `payloadKind`,
`payloadBytes`, `publishesSession`, optional `queryRun`/`generationResult`) at
most 1 MiB, the payload at most 64 MiB, a JSON payload checked as JSON and a
binary payload passed through untouched. `project_retained_format_evidence`
answers with the same framing. Fetch is repeatable before settlement while the
result is retained; after settlement it is unavailable. An absent one is
`formatPluginResultUnavailable`. The client then
acknowledges (`acknowledge_format_job_result`; for an Open this attaches the
Session, for a generation it installs the published binding) or discards
(`discard_format_job_result`) what its decoder refused.

A Query Run's result may have a second part, its Run Evidence segment
([ADR-0181](decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)):
the NDJSON records of [the record contract](#query-plan-evidence-and-shortfalls)
that the Worker staged when the Run ended. Its result reference states the
segment's identity, `EvidenceSegmentReference` (`encoded_bytes`, `chunks`,
`segment_sha256`), beside the Run's envelope, whose `evidenceSegment` states
the same length and chunk count — the Host refuses a result whose reference
and envelope disagree; no other class's result has one. Every started Query
stages a segment, unless its Worker's staged evidence admitted nothing of it:
a succeeded Run's result then has no segment reference and its envelope
states no byte and no chunk, every plan phase named not kept for staged
evidence.

- **Chunks.** The segment is cut into chunks of exactly 1 MiB
  (`EVIDENCE_CHUNK_BYTES`), the last one shorter: at most 528 MiB in 528
  chunks (`MAX_EVIDENCE_SEGMENT_BYTES`, the widest 512 MiB per-Run budget
  plus 16 MiB of plan phases). Chunks follow no record or UTF-8 boundary;
  only the joined chunks decode.
- **Fetch.** `FetchResultRequest.evidence_chunk` names one chunk, fetched as
  its own transfer on the bulk lane. The Worker serves each chunk once, in
  order, and only after a completed transfer of the Results object, which
  stays fetchable again; a repeated, out-of-order, out-of-range or released
  chunk is refused as a failed precondition, and the connection stays live.
- **Verification.** The Host holds each chunk to the exact length its
  reference implies and keeps a running SHA-256 of the segment. It hands each
  chunk to its owner as it arrives and keeps none of them, and it returns the
  last only once the whole segment matched the reference's length and
  digest; a Worker whose segment does not fails its connection, as any
  malformed result does. A chunk that cannot be delivered ends the delivery
  for good (every later one is `evidence-interrupted`, with no retry), and
  the Results stay claimable.
- **IPC.** `fetch_format_job_result {jobId, payloadKind: "binary",
  evidenceChunk}` returns one framed raw response: the
  `FormatJobEvidenceChunkEnvelope` (`workerJobId`, `payloadKind`,
  `payloadBytes`, `ordinal`, `offset`, `finalChunk`), then the chunk's bytes.
  A chunk asked for as `json` is `formatPluginResultRequestInvalid`; one
  asked for before the result is fetched, out of order or twice is the
  Host's refusal (`result-not-fetched`, `evidence-chunk-order`); one asked
  for after settlement is `formatPluginResultUnavailable`.
- **Settlement.** One acknowledgement or discard settles both parts. Its
  receipt names the segment, so a retried receipt for another segment is
  refused. Settling during a delivery hands nothing more out.
- **Interrupted Runs.** A failed or canceled Query that kept partial
  evidence ends with an evidence-only result: an empty Results object beside
  the segment and the Run's envelope, whose `resultPayloadBytes` is 0 (its
  timing states no `privateResultBytes`). The Worker installs it with the
  terminal state, so the terminal snapshot already shows it available and
  the Job's `failed` or `canceled` event states `resultAvailable`. A Query
  canceled by its owner's release, a revoked source or shutdown keeps
  nothing. The Host refuses a failed or canceled Job's result of any other
  shape, and evidence from any class but a Query.
- **The WebView's claim.** `claimFormatJobSegmentedResult`
  (`src/api/formatOperation.ts`) fetches the Results frame once, decodes it,
  then fetches chunks 0 to n − 1 once each, in order, and settles both parts
  with one acknowledgement; a failed or canceled Job whose event states
  `resultAvailable` is claimed the same way, its empty Results object first.
  Nothing is polled or refetched. A Results frame that does not decode is
  discarded and the Run fails as before. Once it decoded — or, for an
  evidence-only result, once the terminal event named it — a chunk the Host
  refuses or one that fails validation ends the delivery, the plan phases
  that arrived whole are kept, every observation is dropped and the capture
  is `notKept` (delivery interrupted, stating whether the Worker stopped, a
  chunk could not be fetched or one failed validation); a cancel during
  delivery is `notKept` (canceled while keeping) and reaches no Host
  command; closing the Run Tab releases the Job, fetching nothing more,
  discarding it and publishing nothing of it — the Run ends as its Worker
  reported it, a record only. The acknowledgement still decides (ADR-0163):
  a refusal, such as `permissionDenied` for a revoked Connection, or a
  disposition that does not confirm fails the claim, and the Run with it;
  only a Worker lost before it confirmed — refused as `workerEpochFailed`, or
  answered `unavailable` once the delivery met that refusal — installs the
  Run without a receipt (#654 Q5). A result that states no segment fetches
  no chunk: its acknowledgement settles the Results alone. The Plan view
  names each phase the Worker could not keep, once, with the bound it did
  not fit, apart from phases whose delivery stopped. Every other result — an
  Open, a page, a rows window, a generation — keeps the strict rule: it is
  installed only when its acknowledgement confirms (ADR-0163).
- **Staging.** The per-Run metrics budget (`runMetricsMib`, frozen with the
  Job) counts every byte of a segment but its plan phases (the head, the
  operator, observation and summary records, and the end) and refuses a
  segment whole, never a truncated part. The plan phases are bounded
  together at 16 MiB (`MAX_EVIDENCE_PLAN_SECTION_BYTES`, the bound the
  retired V2 Results header held its plan evidence to) besides each phase's
  own limits; a phase that would pass it is not kept. The Worker-wide staged
  evidence limit (`stagedEvidenceMib`) counts every byte of every segment
  waiting to be fetched — head, plan phases, metric section and end, each
  chunk at its exact length — and a segment is sealed only when the ledger
  admits all of it at once, so nothing staged passes the limit: a Run it
  refuses keeps less (its plan phases without its metrics, then fewer
  phases, then no segment), stated in its envelope (ADR-0183). Nothing is
  reserved at admission, so the limit never turns a submission away and
  never fails a Run; lowering it evicts nothing staged, and nothing more is
  admitted until enough is released. The settings constraint
  `run-metrics-fit-staged-evidence` keeps the limit at least 16 MiB above
  the per-Run budget, so a segment at its full budget always fits an empty
  pool; a Settings Document saved before that rule still reads, its Jobs
  freezing the pool less 16 MiB as their budget
  ([Application Settings](APPLICATION_SETTINGS.md#run-evidence-budgets)).
  The resource report states the staged bytes as `staged-evidence-bytes`.
  A staged segment goes with its result's acknowledgement, discard, owner
  release, revocation or unclaimed expiry.

A Window forgets a Job once nothing about it is left to settle: it finished
without a result, its result was acknowledged, discarded or attached, or the
Job's frozen `unclaimedResultSeconds` (default 600 s) have passed since the
Host read it terminal, by which time the Worker has expired the result. The
watch forgets for each Window it reads, and the acknowledge and discard
commands once they settle a result (`Workbench::forget_settled_jobs`). A
result still waiting for acknowledgement keeps its Job. Dropping the last
record of a Job that had not settled releases it on the Worker.

Successful acknowledgement transfers payload ownership to the Workbench; the
Host drops its fetched raw bytes, including Open, Preview, Query and Generate
results. Decoded pages, windows and immutable Runs keep their existing frontend
owners and remain available after Worker loss. Session source authority and the
current published-generation binding are retained separately from payloads.

To answer a retried acknowledgement or discard after the Window has forgotten
the Job, each Window keeps the exact settlement receipt for at most 120
seconds from its first settlement, bounded by 4,096 entries and 8 MiB of accounted metadata.
Eviction is FIFO and retries refresh neither order nor expiry. The cache owns
no payload or Worker connection. An old Open/Generate receipt can be returned
without recreating a Session or replacing a newer generation binding; source
revocation and owner checks still apply. An expired or evicted receipt is
unavailable, never a reason to repeat publication.

The client fetches and decodes once, then makes at most three attempts to
reconcile that Job's acknowledgement/discard only for an uncertain transport
failure or the exact native control-timeout category. Explicit refusals,
unavailable receipts and malformed replies are not retried. Native cache byte
counters describe owned encoded/structured contents, not process RSS or a
whole-application memory ceiling. See
[ADR-0163](decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md).

### Sessions

The Worker mints the Session id inside its epoch; the Host stores one
Window-owned opaque handle bound to the Worker, epoch and producer. Attaching
an Open result reserves the handle for the exact live Opening and settles at
most one attachment; a closed owner or a decode failure releases only the new
Session. Session-derived work always resolves through the Session's producer
and epoch, never the new-request default. The Workbench releases a Session
once, when the last File or Run Tab referencing it closes
(`close_format_session`); the Host drops the handle and releases in the
background, and slow release never kills a shared Worker. A read, Query or
retained projection using a released handle or a handle owned by another
Window fails at the Host with `ownerMismatch` and subject `session-handle`.
An Open that cannot admit another Session fails with `workerSessionLimit`.
Epoch loss marks every matching Session lost: pending reads are rejected,
delivered pages, windows and Runs stay as labelled last-delivered evidence, reports become
`lastReported`. Explicit Reopen and Open Latest install the retained source
under a new Opening (`reopen_session_source`) and create a fresh Session in
the same slot, keeping only the SQL draft and validated route; Retry alone
restores no File.

### Development Worker memory ceiling

The explicit [Delta memory ceiling selection](../plugins/paused/delta/build-configs/delta-memory-ceiling-development.json)
arms one Delta Worker epoch under [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md).
The startup admission frame names the policy before the first Job. Hello
echoes it and the launch keeps it for the lifetime of the epoch. The Host
passes the ceiling's fixed failure record at Worker FD 205. The two peers
map the bounded unnamed file, then close the file descriptors. The record
contains an atomic Rust refusal marker and a peak request counter. The usual
Worker Log pipe continues to carry its own bounded diagnostic stream.

The Worker binary counts outstanding Rust Layout requests from bootstrap
and arms the 64 MiB hard limit in the opted-in epoch. Its refusal publishes
the fixed record atomically before failing the allocation. This path uses
atomic accounting and an already mapped record. A fallible caller can
handle allocation failure, so the runtime and Host also fence the epoch
once the record is present. A Worker admitted without the policy discards
its bootstrap count and forwards later requests to the backing allocator.
Existing product and development builds omit the ceiling allocator.

Existing Job and payload work checkpoints honor cancellation, liveness
and any deadline before checking the active Worker’s outstanding Rust
requests. A checking operation that observes 48 MiB or more fails with
`operationMemoryLimit` and subject `rust-requests`. It settles through the
ordinary operation cleanup and keeps its Session while the epoch is live.
Concurrent operations share the reading, so each may refuse at its own
checkpoint. Growth between checkpoints can reach the allocator limit
first. Source completion and error classification keep their original
liveness checks.

The Host samples the exact supervised child's current physical footprint
with public macOS Libproc at a requested interval of 2 ms. A reading above
96 MiB requests a process-group stop and fences work while the Host reaps
the child. The footprint cause requires a requested signal and the
supervised child's SIGKILL exit status. The ordinary exit classification
applies to other statuses. Retry waits for cleanup and starts a fresh
epoch. The allocator stop and confirmed footprint stop both report `workerMemoryLimit` to affected Jobs and to the old epoch's
Worker Log. The failure retains its exact epoch if directory invalidation
arrives before the Job event. All Sessions of that epoch are lost across
Windows. A completed and delivered Run keeps its results.

Format Workers reports peak Rust requests and last observed kernel
physical-footprint peak as separate readings. Sampling can miss brief
peaks and the process can grow between readings or before its stop takes
effect. Existing source authority, result reservations and allocation
ownership govern the trial. The named selection has stage-specific scratch
exceptions for [Delta CDF](TABLE_FORMAT_PLUGIN_PLAN.md#delta-cdf-worker-memory-pilot),
[Actions](TABLE_FORMAT_PLUGIN_PLAN.md#delta-retained-actions-memory-trial),
[Preview Rows](TABLE_FORMAT_PLUGIN_PLAN.md#delta-preview-memory-trial)
and [Query filter decisions](TABLE_FORMAT_PLUGIN_PLAN.md#delta-query-memory-trial).
[Memory ceiling native smoke](LOCAL_ACCEPTANCE.md#delta-development-worker-memory-ceiling)

### Shutdown and diagnostics

Application exit enters `stopping` and fences new start, Job and Retry work.
Each started Worker's lane shutdown cancels every unfinished Job and waits up
to the largest frozen cancel-drain budget; the Host then sends Shutdown on
the startup stream, and a Worker that has not stopped cleanly within a 2 s
grace has its process group killed and the child reaped.

The Host keeps bounded Worker Log lifecycle records by launch attempt
([ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md)). A
verified start attaches the exact Worker Epoch to that attempt. The log
records launch failures, loss of process or lane, and the exit code or
signal actually reaped. It records when the Host requested a cleanup signal
before reaping. A missing status remains missing. The current and previous
attempt each retain at most 512 fixed-form records. Ended attempts are
inaccessible after 15 minutes and are released when next consulted or
replaced. Reading the log cannot delay supervision. The log has a native
snapshot interface at this stage.

Failure records preserve operation, stable code and subject, and the
observed Failure Origin. The native panic hook also reports a location and
the callback's scope when available. With the four [ADR-0295 conditions](decisions/0295-admit-unclassified-local-development-diagnostics.md)
met, it borrows string panic text while preserving the original payload and
its Drop order. The Worker Log labels the text as Unclassified Detail.
The SDK's `development_note!` macro writes a Development Note inside the
current Job or retained projection. The macro and its arguments have no
runtime cost when the Worker lacks `developer-detail`. Producers pass
a borrowed string literal or text in already funded storage.

Panic text and Notes escape controls, reserve space for the callback
identity and mark truncation at a UTF-8 boundary within one atomic
512-byte frame. A note or panic detail reaches the Host's attempt log
through a verified local or source-free Submit and its acknowledged Job,
or a verified local Session and projection transfer. Up to 32 early
observations from verified Submit grants share the 512-record attempt
limit while the Window records ownership of the acknowledged Job.
Window ownership is checked again when
reading or exporting. The optional sender is nonwaiting. The log reports
observable losses and unavailable coverage, including when its own rate
or retention bound is reached. Process exit can drop the sender's tail.

The harness CLI's inherited stderr goes straight to the caller's destination.
The Worker Log and the performance lane use their own bounded records. The
application opens all three standard streams on `/dev/null`.
[ADR-0295](decisions/0295-admit-unclassified-local-development-diagnostics.md)

`read_worker_log` returns at most 64 rows and 64 KiB of encoded JSON. A cursor
is specific to the selected launch attempt. The initial read can name the
exact Worker Epoch, including the retained previous attempt. A verified
exit may appear as a `workerExited` diagnostic beside the capability entry's
protocol failure.
Loss or Host cleanup without a prior observed exit leaves the additional
explanation unavailable. A Job or projection row is visible only to its
owning Window on the matching Worker Epoch. The Workbench keeps up to 512
failed Job correlations and 256 KiB of approved details through settlement.
In a local development selection it also keeps up to 512 correlations for
eligible Jobs so a successful Job's Development Note can be read after
settlement.
`export_worker_log` takes one authorized attempt through the native save
panel and writes at most 1 MiB. Log files are written on explicit export.

The Workbench's shared **Failure details** shows the Job, code, subject,
observed origin, and the two explanation fields when recorded. The Copy
action includes those same fields. Failed Jobs carry the Worker binding
from their original watch. A retained projection uses its owning Session's
binding. **Open Worker log** uses that exact Epoch. If the attempt ages
out, the pane offers the latest attempt as a separate choice. The Status
Bar's Format Workers panel also opens the log without a failed Job.

With the developer opt-in `PRISENA_TRACE_PLUGIN_PERF`, bounded timing records (no values, SQL or
paths) cover the WebView stages
(`dispatch`, `jobEvents`, `firstJobReading`, `terminalObserved`,
`resultBridge`, decode, `ack`, cancellation, render), the native ones
(`nativeDispatch`, `nativeWatch`, `nativeFetch`, `nativeCancel`) and the
Worker's reported `workerExecute` and `workerFinalize` timings, the optional
`workerOpenSource`, `workerOpenRead`, `workerOpenDecode`, `workerOpenCapture`,
`workerOpenDocument`, `workerQueryQueueWait`, `workerQueryPlan`,
`workerQueryExecute`, `workerQueryEncode` and `workerQueryMetrics` coarse
durations above (each present stage emitted at most once per Job), plus
per-process lane byte counters that attribute nothing to a single Job
([diagnostics record](research/plugin-performance-diagnostics-v1.md)).
The Worker carries fixed terminal timing observations as before; the
environment flag controls opt-in Host stderr emission, which remains bounded
and admits no source paths, SQL, data values or raw errors.

The WebView keeps `pluginDecode` as the producing decoder's total span.
Its opt-in subdivisions preserve the existing validation/refusal order:

| Performance stage | Observation |
| --- | --- |
| `envelopeParse` | Outer framed-response UTF-8/JSON parse after `resultBridge`, before payload claiming; `bytes` is the envelope byte length |
| `envelopeValidate` | Generated `FormatJobResultEnvelope` validator, before payload claiming; not the subsequent envelope/payload coherence checks |
| `pluginValidate` | Generated Open document or Query/Preview header validator inside `pluginDecode` |
| `pluginModel` | Post-validator model construction, request/evidence consistency checks and freezing; disjoint scopes are summed into one record, excluding separately timed Arrow work |
| `tabularDecode` | `tableFromIPC` and Arrow/header row, coverage and schema agreement checks; `bytes` is the complete private tabular frame, `calls` is its actual Arrow batch count |
| `gridFirstVisible` | Job start to a layout-effect commit with at least one delivered row intersecting a nonempty grid viewport; DOM evidence, not paint time |
| `scrollGesture` | First processed scroll event through 150 ms quiet, capped at 5 s; `calls` counts viewport updates and `safeCode` is the closed kind `runResult`, `preview` or `document` |
| `scrollGestureFrameGapMax` | Maximum local rAF gap during that gesture, with callback count in `calls`; hidden/unavailable/no-frame samples are failed observations, not zero-latency successes |

The binary header's UTF-8/JSON parse is `jsonDecode`. Model and Arrow scopes
may be disjoint so that the original refusal order remains intact; their
subtotals are not a new total or an engine CPU measurement. Each reached
decode subdivision records once for that claim, including a failed validator
or model check, without changing the result or its acknowledgement rules.
Missing diagnostic context takes no diagnostic clock readings or schedules.

Grid probes reuse the bounded render-probe lifecycle (eight pending surfaces,
10 s expiry). `renderCommit` describes the Run page's first commit of its
delivered evidence; a Run page that opens on another view than its Rows,
empty rows, a hidden grid or an unobserved realm never claims
`gridFirstVisible`. Detached Editor Window commits currently do not hand off
owner-realm grid probes; those expire as unobserved. Diagnostic visibility
inspection reads at most 64 clipping ancestors and 64 candidate rows in the
calculated visible band, retaining no geometry; deeper trees stay unobserved.
Each child layout commit rechecks the live probe before reading visibility
geometry, including child-only scrolls after completion or ten-second expiry.
Scroll sampling is local to the mounted UI realm, with at most four active
gestures and 4,096 rAF
callbacks per gesture. Unmount cancels a partial gesture.
Each mounted grid reuses its diagnostic context within one enabled period.
Off and capture-generation replacement synchronously cancel active scroll and
Job-frame samplers plus pending grid/result/feedback render probes, releasing
their rAF/timer handles without another scroll, callback, clock read or flush.
Contexts carry a non-reusable frontend lifetime token; queued old callbacks cannot
record into or expire probes in a new capture period. Unchanged enabled state and
generation preserve gesture aggregation. The development Status Bar alone does
not enable this opt-in scroll sampler. Development presentation probes newly
started while capture is already Off retain their independent enablement;
an Off/on or generation transition still retires every preceding probe.
No record includes scroll offsets or cell content. The V1 ring remains bounded; capture adds generated typed raw-segment commands
and runtime gates, with no new permission, setting persistence or upload.

A development frontend (Vite's dev server: `bun run dev`, `bun run
dev:browser`) also shows one Status Bar line in each Workbench Window
(`src/diagnostics/`), which `PRISENA_DEV_STATUS=0` and every build remove
([build](BUILD.md#development-performance-line)). Each operation's last
attempt contributes the WebView stages above that it measured (`terminalObserved`,
`resultBridge`, `jsonDecode`, `pluginDecode`, `statePublish`, `renderCommit`,
`firstFrameOpportunity`), the terminal event's `workerTiming` and the result
size; the Window's own animation frames contribute the last second's callback
count, nearest-rank p95 and longest interval, and the intervals over 16.7, 33
and 50 ms. The publishing callback belongs to this latest one-second window,
so a long stall appears on the first resumed callback. The Window retains at
most 1,024 callbacks; a window containing a dropped callback reports its
statistics as unavailable. The store retains four attempts per operation,
ordered by their original context, and late publication of a retired attempt
cannot replace the latest one. The contexts that feed it hand every observation to the opt-in log
unchanged, so `PRISENA_TRACE_PLUGIN_PERF` records and stderr output are the
same with or without the line; the line alone does not start the opt-in Job
frame sampler. It keeps numbers only, in memory, for the session.
