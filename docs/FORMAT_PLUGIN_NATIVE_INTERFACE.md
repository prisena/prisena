# Native Format Plugin interface

Status: accepted design under [ADR-0133](decisions/0133-run-each-format-behind-a-supervised-worker-interface.md),
as amended by ADR-0136's startup inventory, worker-group and local-descriptor
decisions. The common operation contract, host connection and first-party
worker runtime are implemented by #271; no production format adapter or
Open/Query/Generator route uses them yet.
ADR-0138 and the [migration handoff](FORMAT_PLUGIN_MIGRATION.md) now fix the
shared-foundation and eight-format implementation order.
The current local inspection prototype and its existing acceptance limits still
apply. This is the artifact for [Choose the host and native Format Plugin
interfaces for inspection, Query, and generation](https://github.com/prisena/prisena/issues/246).

## Ownership and process lifetime

One selected worker-group package starts one long-lived worker during
application startup. Its verified descriptor may own one or more top-level
formats, and all Windows and Sessions using those formats share that worker.
Each operation, source grant, retained subject and result still belongs to its
own Window/Session owner. The startup inventory maps each selected top-level
format to exactly one provider and launches each group once. A package contains
the matching frontend identities, native worker, private schemas and only its
selected helper/writer resources. ADR-0135 keeps presentation in one frontend
build; process topology is not exposed to the renderer snapshot.

| Host owns | Worker owns |
| --- | --- |
| Window, Opening Tab, Session and operation identities | Private parser and format-native operation dispatch |
| Source grants, paths/object locations, credentials, revocation and revision observations | Native target interpretation and exact-revision provider |
| Open queue, active-or-draining admission and frozen policy | Required capture work, immutable format arena and internal child arenas |
| Authoritative reservation ledger and final admission | Independent fallible arena/whole-worker-subject measurements |
| Process-wide execution permit and frozen Query settings | DataFusion context/RuntimeEnv, exact executed physical plan and drain |
| Successful Run publication to the current frontend contract | Bounded same-execution Plan, Results and Arrow evidence |
| Generation ownership, staging authority and terminal publication | Selected TPC-H rows, format writer and writer options |
| Supervision and ownership-labelled helper launch/reap | Worker-local job queues and tracked decoding/writer tasks |

Workers never communicate directly. No native Rust pointer, trait, Arc,
future, error object, provider, plan or RecordBatch crosses the process seam.
The host's orchestration is one module; a worker adapter hides transport and
protocol bookkeeping behind its interface.

A worker crash affects that whole worker group's epoch, including Sessions for
every format it owns in other Windows. It does not justify killing peer worker
groups. A Session close
affects only that Session and its owned work; closing one Window does not stop
a shared worker while other Windows still use it.

Startup connects and verifies the admitted workers without opening a target,
starting a Query/Generation or launching a writer helper. Source access and
large job-owned allocations begin only under a dispatched host transaction.

## Host-local interface and transport

The host adapter has three conceptual operations:

```text
connect(VerifiedWorkerGroup, HostPorts) -> WorkerConnection
call(WorkerConnection, HostTransaction, TypedRequest) -> bounded events/outcome
shutdown(WorkerConnection) -> drained/reaped terminal report
```

These are host-local calls, not an exported Rust ABI. A connected Unix socket
pair is inherited directly by the child; there is no listening network port,
worker discovery via PATH, or renderer-selected executable. Launch passes only
the admitted package identity and required non-secret configuration. It clears
ambient credential/provider variables and closes unrelated inherited handles.

The connection multiplexes asynchronous requests. A stalled read cannot block
cancellation, accounting settlement or another operation's response. Independent
limits apply to concurrent operations, queued requests, in-flight read bytes,
outbound evidence and control traffic. OS socket buffers are not the application
budget. Reserve control capacity so a saturated data lane cannot prevent drain.

The wire SDK defines versioned length-delimited frames, strict typed metadata
and separate raw-byte chunks. A frame carries a connection epoch, operation ID,
message kind and declared length, validated before allocation or decoding.
JSON metadata uses a strict schema; source/binary chunks are bytes, not
base64-wrapped unbounded objects. Protocol limits and chunk sizes are fixed
versioned SDK policy and must be frozen in the native prototype; they cannot
weaken existing operation limits or be chosen by a plugin message.

### Implemented operation foundation

`prisena-format-plugin-contract` now derives a platform-specific Operation
Contract Identity from the closed schema, the exact 40-byte `PFO1` big-endian
frame layout, semantic revisions and fixed policy. A separately digested
operation catalog binds each private operation key to one Function ID, class,
request/response schema digest, byte limits, cancellation policy and exact
grant closure. Reordering declarations or grants does not change that catalog
identity; changing a private schema does. This identity is deliberately
separate from the narrower startup identity and from package Artifact Identity.

`prisena-format-plugin-host::WorkerConnection` and
`prisena-format-worker-runtime::WorkerRuntime` perform a second, exact
artifact/launch/process/connection-correlated handshake over caller-supplied
Unix sockets. They use physically separate control and data lanes. The fixed
V1 limits are a 256 KiB catalog, 64 KiB control frame, 256 KiB data chunk,
8 MiB private request or response, 16 MiB aggregate in-flight data, eight
running operations, 64 queued operations, 128 host-port requests per operation,
4,096 retained terminal identities, a 30 second operation deadline ceiling and
a 5 second drain deadline. Progress is coalesced at a 250 ms interval while an
exact terminal update may pass immediately. Reaching terminal capacity refuses
another operation for that worker epoch; identities are never reused.

The runtime owns bounded dispatch, private adapter invocation, cancellation,
reservation cleanup, candidates and shutdown. The host derives authority from
the admitted catalog, transfers only a read-only local file descriptor, keeps
directory traversal behind an allowlisted descriptor-relative `openat` walk,
and proxies bounded remote range/list, staging-output, spill and exact-helper
requests. Revocation signals remote/helper owners and host completion waits for
their in-flight calls before reporting worker drain. Candidate commit is exact
and idempotent for one operation/audit/claim/reserved-Session identity; abort
and subject release retain that operation correlation.

This is the production-shaped connection primitive, exercised with a private
test adapter. #272 adds the separate format-neutral `prisena-core`/Tauri
composition: a native worker registry accepts `WorkerConnection`, derives the
operation class and owner, materializes grants, keeps private payloads opaque,
and owns generic candidate publication and release commands. The one frontend
decodes a prepared private Open before requesting commit and compensates a
rejected Run payload through its host-minted release identity.

#273 completes the shared lifecycle. Every worker package used by this path
contains one verified `worker.operation-catalog` private-schema artifact. The
supervisor passes separate startup, operation-control, and operation-data Unix
sockets to the fixed executable, completes both correlated handshakes, and
registers that same `WorkerConnection` in the selected Workbench before Ready.
Candidate commit now binds the preallocated host Session identity to the opaque
worker subject, so later Session calls resolve the exact committed arena and a
forged or stale Session fails before adapter dispatch. A catalog declaration
marks only engine-backed logical Preview as requiring the shared execution
permit; ordinary physical live reads remain independent. The process scheduler
retains two Open readers, one Query/logical-Preview execution, and one
Generation across all Windows. Window and application shutdown fence new work,
cancel only cancellable classes, wait for drain, release subjects, then stop and
reap the worker group. No production format catalog/provider is shipped through
this path yet.

Each registered operation key has one immutable host-known class:

| Class | Required host transaction |
| --- | --- |
| Open | Accepted source grant, queued then admitted Open Attempt |
| Retained projection | Session/epoch validation; no live source operation |
| Live read | Fresh purpose-scoped source operation and matching live budget; a catalog flag adds the execution permit only for engine-backed logical Preview |
| Engine execution | Global execution permit plus exact source/settings binding |
| Generation | Owned output transaction and global generation permit |
| Control | Correlation-bound cancel, audit, commit, abort, release or shutdown |

A plugin-private key names a bounded format-specific request/response schema.
The admission descriptor fixes its class, schema and limits before any renderer
can call it. The renderer never supplies an operation class or authority.
Unknown keys, schema mismatches and owner/epoch mismatches fail before dispatch.

ADR-0134 makes bounded recognition an independently selectable function, but
ordinary recognition is host execution rather than a worker operation. A
verified package declares bounded extension, start/end magic and directory
marker rules. The host applies those rules under the existing Root/entry/
generation lifecycle and discovery budget; listing N entries does not issue
N×worker RPCs. Iceberg metadata JSON retains a separate bounded host validator.
Recognition cannot borrow a Session source grant or start an Open Attempt.
Already accepted Open source grants retain their existing lifetime.

Common events are progress, host-port request, prepared candidate, acknowledged
commit, bounded result, failure and drained. Every host-port reply identifies the
exact request it settles; duplicates cannot consume a second reservation or
perform I/O twice. There is no retry/replay of an uncertain Open commit, Query
or writer call as a new operation.

Progress remains bounded and coalesced to the existing frontend polling
contract. Worker event frequency cannot increase the host's 4 Hz UI projection
or introduce estimated percentages.

## Exact compatibility and artifact identity

**Format Plugin Contract Identity** describes what interoperates. **Artifact
Identity** describes the actual package being loaded. They are deliberately
independent.

ADR-0136 first implements a narrower **Format Plugin Startup Contract
Identity** for inventory, package, catalog, Hello/Shutdown, recognition and
startup failure. Matching it permits launch and startup correlation only. A
worker operation remains unavailable until the complete identity below covers
that operation's framing, authority, accounting, cancellation and publication
semantics.

The contract digest is SHA-256 over a versioned, deterministic manifest of
common framing/envelope schemas, typed source/output/accounting/control
semantics, error/availability vocabulary, common Run evidence contracts,
target platform/architecture and contract SDK inputs. Every entry has a stable
name and content digest; ordering and byte encoding are defined once by the
contract generator. Checked semantic revisions cover behavior that a schema
alone cannot express. This includes reservation settlement, publication and
source revocation, not just method signatures.

Contract inputs exclude unrelated host UI/implementation code, build
timestamps and repository HEAD. Format-private request schemas and their
matching frontend are checked within that package; a private format view change
does not force every plugin's common digest to change. Changing shared contract
meaning requires a new exact digest and matching host/selected-worker cohort.

The host's admitted descriptor and the worker handshake must agree on that
exact digest, format/capability descriptor and artifact identity. The host also
matches a fresh process epoch and launch nonce so a stale worker cannot attach.
The artifact identity covers executable, frontend, private schemas, resources,
notices and provenance. A self-reported manifest or handshake does not replace
host-side artifact verification before execution.

DataFusion, Arrow and provider source identities remain pinned by repository
policy and recorded in package provenance. They are worker-private dependency
identities, not cross-process Rust ABI compatibility. An engine update needs
its existing policy decision and worker correctness gates; it changes the
common contract only if observable shared semantics also change.

ADR-0136's startup implementation owns discovery locations, duplicate-package
and missing/corrupt-package presentation, exact inventory layout and identity
encoding. Its generated equality rule changes only for named contract and
frontend semantic inputs, not every unrelated Git commit.

## Source and accounting ports

A host transaction binds a source port to its Window, operation, Session if
published, exact revision observations, purpose, frozen budget and cancellation/
revocation state. An opaque token sent to a worker is looked up against that
whole binding; possession of an arbitrary ID or message field is not authority.

Remote inspection access stays behind this port. For a local source, the host
may instead open the exact purpose-bound object read-only and transfer that
descriptor with `SCM_RIGHTS`. The worker receives no authority to open a path;
its source label is display-only, unrelated descriptors are closed at exec, and
the transferred descriptor is bound to the same operation/revision/cancellation
record as a proxied source. No raw Connection, credential, endpoint/bucket
locator or arbitrary host filesystem access command crosses the seam. A clean
worker process and descriptor transfer do not constitute OS filesystem
isolation; only reviewed first-party code is admitted.

During Open, the source port can observe an authorized object, enumerate bounded
pages where the format requires discovery, resolve a declared relative member,
read a bounded range, and finalize revision observations. Format code checks
format-native naming rules first; the host independently checks containment,
source-grant scope and supported path syntax. Source text needed as evidence
may be returned as a bounded display value; it never authorizes a later read.

A published Session's Live Source Read receives fresh purpose-bound access.
Remote reads reacquire a Credential Generation through the retained exact
Connection Revision/Mount binding as required today. They cannot adopt mutable
current settings or the worker environment's credentials. Query uses only the
provider-qualified frozen closure, including required negative observations.

Source bytes returned through IPC carry the existing source and operation
ledger identity. For proxied reads, reserve before I/O and settle requested
versus actually delivered bytes exactly once, including short/failed reads and
reads that finish after cancellation; the host performs that I/O and owns
settlement. For a transferred local descriptor, the host reserves the frozen
source allowance before transfer and the worker reports monotonic actual read
requests/completions for independent closeout. Host and worker accounts must
agree before publication. Descriptor counters do not claim to measure physical
disk traffic or make the worker a security boundary. Cancellation never blocks
settlement, rollback or cleanup. IPC buffers have bounded working reservations
distinct from source-byte counters; their lifetime does not create a second
charge for the same source read. Local requested metadata bytes and remote
received bytes retain their different UI meanings.

The worker requests reservations before tasks, decoders or retained values
consume their accounted allowance. It uses the same frozen Open/resource
policy and namespace-specific axes as the current capture lifecycle. Optional
sections remain isolated transactions; they cannot consume required closing
reserve or evict required retained structure. A worker progress total cannot
replace the host reservation ledger.

Retained projections receive no source port, so source requests are rejected.
Ordinary source drift only blocks subsequent live operations: a healthy worker
continues serving its immutable retained structure without I/O.

## Open candidate, audit and publication

This is a process-local two-stage protocol, not a durable database transaction.
Worker commitment alone never creates a visible Session.

1. **Accept and queue.** The host retains the request's source grant and display
   hints. Root refresh/removal does not revoke an already accepted grant.
   Waiting owns no reader and consumes no capture deadline.
2. **Dispatch.** Host admission freezes Open policy/deadline and obtains one of
   the existing two process-wide active-or-draining reader permits. Worker
   startup and plugin count do not multiply these permits.
3. **Capture.** Worker creates an opaque Candidate; it captures required native
   evidence and children through the host ports under the same attempt. Nothing
   is published. Optional sub-deadline or optional resource exhaustion can
   roll back that section to typed notRetained. Accepted cancellation of the
   Open always cancels the entire attempt, drains all work and publishes nothing;
   it cannot be downgraded into omission of an optional section.
4. **Drain and measure.** All capture tasks, source requests, temporary buffers
   and optional reservations settle. Two separate fallible walks remeasure the
   final Current/native arena and the entire worker-owned Session representation.
   The latter includes child arenas, aliases/shared buffers, provider retention
   and indexes actually held in memory, counted at their real owner.
5. **Host closeout.** Host independently measures its own source binding,
   positive/negative closure, reference directory and other retained pieces.
   It composes these with the worker audits, checks every namespaced axis
   against the ledger/policy and performs final source/provider-closure checks.
   It seals the Retained Account and reserves aggregate process admission.
   Publication storage and commit-handle capacity are prepared before the claim;
   neither side holds a host registry lock while waiting for IPC.
6. **Claim.** Cancellation and publication compete at one host-owned transition.
   If cancellation already won, no CommitCandidate is sent. If publication
   wins, subsequent cancel requests report too-late; the Session is still
   invisible. Budget sealing is not this claim.
7. **Commit acknowledgement.** Host sends CommitCandidate for the exact
   candidate identity/audit digest, epoch, operation, claim and preallocated
   host Session identity. Worker promotes only that frozen candidate,
   without new source I/O, arena growth or decoder work, and acknowledges the
   exact handle. Repeated control delivery can acknowledge the same decision;
   it cannot create another Session.
8. **Publish.** Under the same host coordinator that handles epoch failure,
   revocation/owner closure and stale completions, the host validates the
   acknowledgement and atomically inserts Session, source binding and Retained
   Account. No await or fallible source work sits between those insertions.
   Host/source guards remain valid through this step. Success replaces only
   the matching Opening Tab slot.

These guards retain the existing local witness and remote closure semantics.
The protocol does not establish a stronger filesystem snapshot or remove the
current concurrent path-replacement limitations.

Unknown or lost acknowledgement is not success. The host fences the candidate,
attempts an exact abort/release, and supervises drain. If worker state cannot be
established, it fences that epoch and reaps the worker before releasing charges.
No retry opens a replacement Session silently. A post-claim transport/worker
failure is an Open failure, not an accepted cancellation and not a partial
publication. An acknowledgement received after epoch failure is stale.

A published Session whose last Tab/Window disappeared before the completion
arrives is released through normal close semantics. IDs are never reused.
Session ownership does not transfer to the worker merely because the worker
retains the arena.

The worker audits are independent code paths over frozen representations, not
echoes of requested reservations. They remain first-party measurement, not a
proof against a malicious process. Host RSS or a child exit status is never
substituted for an audited Retained Account.

## Query, logical Preview and Run evidence

The worker keeps provider, SessionContext, RuntimeEnv, Arrow batches and the
exact executed physical-plan Arc together. It applies the pinned read-only
SQL policy, frozen engine memory/spill settings, and explicit source adapters.
There is no default cloud/file provider fallback around the source port.

The host execution permit applies across every worker, Window and target. It
also covers existing provider-backed logical Preview paths such as Paimon
logical Preview; these remain Preview and create no Run. Existing Window
Open/Query arbitration remains: a Query is refused during that Window's
active/draining Open, whereas a newly accepted Open queues behind its Query.
This design introduces no Query queue or user-visible Query cancellation.

For a Query, the host issues one permit with a fresh purpose-bound read
operation and frozen settings. Worker registers only the exact bound provider
as `data`, plans and executes once, drains all output and obtains original
Plan Artifacts and terminal metrics from that same execution. Any permitted
spill uses a separate host-owned temporary-output grant; it never broadens
inspection source access.

Only bounded retained Results, Arrow summaries, Plan Artifacts/projections and
honest availability outcomes cross the connection. The complete dataset does
not stream into the host or WebView merely to compute counts there. Existing
caps and semantics remain; Paimon's unavailable same-pass Query Scan Account
does not become available through this refactor.

Worker completion is provisional until host source post-validation and owner/
epoch checks pass. A failed or uncertain execution publishes no Run and leaves
previous successful Runs untouched. The existing frontend Run Tab owns the
immutable delivered snapshot; this design adds no generic native Run-history
registry. Closing a Session or Window waits for its already admitted Query to
finish/drain under current semantics and fences late publication to a closed
owner. It does not terminate a worker serving other Windows.

## Table children and Generator

Paimon owns Snapshot/Schema/Manifest selection, exact membership, native
statistics and provider inventory. Its worker includes the required
Parquet/ORC/Avro implementations statically. One parent Open captures admitted
children with native hierarchies and namespaces under that same attempt.
Shared physical children are charged once; they do not become independent
Sessions or receive standalone local-headroom allowances.

Retained child navigation, Preview/Introspect and whole-table Query remain
in the Paimon worker. The selected provider's merge/delete/evolution semantics
are not reimplemented by a cross-worker scan proxy. The same principle applies
to each sibling table format's actual admitted member dependencies.

Open as a standalone target is different: the parent worker resolves only its
walk-minted member token; the host checks the exact parent binding and witness,
retains a native grant for the prepared member, and submits an independent
Open Request to the file format's worker. No filesystem path from the renderer
or unvalidated metadata becomes a source grant.

Generator, when selected, lives in the owning worker group and has its own
operation class. It receives a frozen format specification and the host's
new-output transaction, never an Inspection Session source port. The host owns
the global generation permit, Window/job binding, exclusive staging tree,
cancellation claim, identity-checked cleanup and no-replace final rename.

The worker constructs bounded TPC-H rows and invokes its selected writer.
Existing upstream writers may need the staging path/descriptor and the known
final-location hint for embedded metadata. These are granted only by the
output transaction; the hint itself permits no writes to the final path or
existing output. This preserves the existing path-based writer limitations,
rather than claiming descriptor confinement that is not implemented.

ORC/Hudi helper launch is brokered by the host against the admitted package's
fixed resource identity. Every helper, pipe, task and output belongs to the
Generation Attempt as well as the worker epoch. A worker exit does not prove a
helper or outstanding write stopped. Host supervision closes inputs, terminates
when necessary, reaps and drains helpers before cleanup or publication.
Resource preparation/copy verification remains an explicit selected capability
requirement, with offline application use.

The worker returns a prepared bounded output inventory. The host validates
the owned tree and uses the existing cancellation/publication race before
publishing the complete batch and minting output references. If the existing
native batch interface selects several formats, the host coordinates disjoint
staging children with one global generation attempt and publishes only their
complete batch; the current UI still selects one format. No partial tree is
published when any participating worker fails.

Once the host's no-replace rename succeeds, output is user-owned. A later worker
failure cannot roll it back or delete it; cleanup is confined to the
identity-verified unpublished staging tree.

Excluding Generator must actually exclude its unrelated writers/TPC-H/helper
inputs. [ADR-0134](decisions/0134-select-format-native-functions-with-complete-open-capture.md)
and the [capability contract](FORMAT_PLUGIN_CAPABILITIES.md) refine this design
with selectable format-native functions, complete mandatory Open capture,
static child-function closures and independent Generator.

## Failure, close and teardown

A bounded failure distinguishes incompatible contract/artifact, unsupported
operation/capability, malformed frame/schema, wrong owner/epoch/handle,
source rejection/revocation/drift, resource/deadline failure, format/provider
failure, cancellation state, output conflict and worker loss. Exact enum
spellings belong to the wire SDK; errors contain no credentials or raw ambient
configuration. Host diagnostics remain usable without loading plugin UI.

Normal close fences new calls for that owner, cancels only operation kinds
that already admit cancellation, drains outstanding work and releases the
worker subject before host source/account ownership. Releasing a child or
Session reference cannot invalidate another Window's live ownership.

A transport failure fences the epoch immediately but does not release its
permits. Host source calls, worker tasks and helper processes must drain, or
the worker must be reaped with its tracked descendants stopped, before the
associated reservations can be released. Timeout is not evidence of drain.
A forced worker termination is an exceptional worker-group-wide failure, not a new
per-query cancellation feature.

Worker death destroys its private arenas. Already delivered bounded evidence
and immutable Run Tab snapshots remain visible with their original revision;
new projections, Preview and Query fail explicitly for that epoch. Host
releases destroyed native retention only after confirmed drain/reap and keeps
enough terminal handle/owner state to reject stale requests. No silent reread,
automatic arena reconstruction or automatic successful retry is allowed.
The first cut does not restart a failed worker within that application process;
restarting the application can load the admitted set again. A durable recovery
scheme is outside this design.

Application shutdown stops new operation and source-grant admission, drains
admitted operation kinds according to their existing semantics, then shuts down
workers and owned helpers. Normal Query drain permits subsequent source requests
under its existing grant until completion; this does not admit a new operation.
Exceptional termination rejects the pending result.
Deadlines used by supervision must be explicit fixed policy and tested in the
prototype. Worker count does not multiply global limits.

## Build scope, verification and remaining decisions

Fine Function IDs select startup/runtime availability; they are not Cargo
features. First-party packaging maps them onto coarse
`format × {inspect, query, generate}` build groups. Private parser, arena,
provider or writer changes rebuild each selected worker group that contains the
affected coarse group and its real dependencies. A child-reader change rebuilds
every worker group that embeds it. A common Query library change rebuilds the
query-capable groups that use it. Shared contract changes require the host and
selected worker cohort to move together. Host-only implementation changes that
preserve the contract need not recompile worker binaries. A compiled coarse
group may contain sibling functions that remain unadvertised at runtime.

The host must remove unconditional format and all-writer Generator dependencies.
The [baseline](research/format-plugin-build-baseline.md) is 621 packages for the
app and 481 for Generator; those numbers do not predict savings. Workers may
duplicate engine code and increase all-format startup, memory and artifact
cost. Measure full host-plus-selected-worker readiness and first branch change
with the exact baseline commands/cache labels, plus source-port throughput and
the complete distribution cost.

Required native proof includes:

- Parquet Open, retained zero-read paging, Preview/Introspect and exact Query.
- Paimon with real mixed children, containment rejection, provider closure and
  independent member Open.
- Independent Current-arena, whole-worker-subject and host retention audits,
  required/optional separation and late read settlement.
- Cancellation before/after claim, lost/delayed commit acknowledgement, worker
  death at each publication stage and closed-owner stale completion.
- Global Open/Query/logical-Preview/Generator gates across multiple workers and
  Windows, including one Window closing while another keeps using a worker.
- Original same-execution plan text/metrics, complete drain and bounded Run
  outputs; no replan or unsupported Query Scan claim.
- ORC/Hudi helper ownership, worker/helper crash, cancellation versus final
  rename, and complete copied resource verification.
- Contract mismatch and a private plugin rebuild accepted by an unchanged
  host, with a common semantic change rejected by the old host.

The common framing/runtime subset above now has automated contract, saturation,
fd/directory/remote/output/helper, accounting, cancellation/drain, candidate,
epoch and worker-loss coverage. #273 adds automated shared multi-owner,
publication-race, process-arbitration and teardown coverage with the
non-shipping worker. The listed production-format, native UI, real format
helper-process and performance gates remain assigned to later migration issues.
This document fixes the native ownership and operation semantics on which those
decisions depend.
