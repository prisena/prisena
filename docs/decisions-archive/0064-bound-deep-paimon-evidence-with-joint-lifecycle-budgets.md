# ADR-0064: Bound deep Paimon evidence with joint lifecycle budgets

- **Status:** Accepted design on 2026-08-22; Phase 0 and Current Revision
  budget owners are implemented, while later lifecycle consumers are not
- **Implementation:** Open Budget Policy V2 and Remote Read Budget Policy V2
  drive capture and guarded transport; Run Evidence V1 and Physical Detail V1
  exist as validated model contracts; Current Revision uses its namespaced
  retained account; and remote positive/negative closure bytes are audited
  exactly with transactional optional rollback and required final-freeze
  reserve. History capture, an available retained Query Scan Account, and a
  Physical Detail request lifecycle remain unimplemented. Paimon Query Runs
  expose only the typed `notImplemented/samePassObserverUnavailable` terminal
  until the accepted same-pass dependency seam exists
- **Decision owner:** Repository owner
- **Amends:** ADR-0052's Paimon Open policy and retained-account audit,
  ADR-0054's remote closure accounting, and ADR-0061's otherwise-unspecified
  Run-evidence policy
- **Amended by:** ADR-0066's fixed dormant ORC/Avro policy and deterministic
  family activation gates
- **Relates to:** ADR-0050's atomic publication and terminal availability,
  ADR-0051's immutable arenas and capture runtime, ADR-0059's staged
  diagnostic workflows, ADR-0060's Current Revision and Revision Change
  Accounts, ADR-0062's artifact-family depth, and ADR-0063's optional History
  Inventory and independently opened historical Sessions
- **Evidence:** [capture and projection costs](../research/paimon-deep-inspection-capture-costs.md)
  and the [fixture and observation matrix](../research/paimon-deep-inspection-fixture-matrix.md)
- **Scope:** Numeric defaults, joint relationships, retained-account
  categories, terminal outcomes, local/contained-remote parity, and
  process-admission rules for Paimon Deep Inspection. This record adds no
  settings UI, product implementation, catalog, mutation, generic storage
  interface, or remote release acceptance.

## Context

The existing Open policy was selected for one Current Revision's Snapshot,
Schema, complete Manifest graph, provider inventory, and active Parquet child
arenas. Deep Inspection adds four different costs whose lifecycles must not be
collapsed:

- Current Revision semantic relationships are immutable Session structure and
  are cheap on the reference corpus, but a fixture-ratio extrapolation reaches
  17.1 MiB at the existing 20,000-identity ceiling;
- root-only History is small on the corpus, but it adds root counts, raw and
  decoded bytes, witnesses, selector references, optional negative
  observations, and source time to the one Open Attempt;
- one Query Scan Account can multiply identity-bearing decisions by Scan
  Instances and belongs to a Run rather than to the Session Structure
  Snapshot; and
- DV positions, HASH values, samples, and similar payload evidence are
  explicit Live Source Reads whose decoded response can be much larger than
  its stored payload.

The same measurements are not strong enough to choose ORC or Avro retained-
structure defaults. The corpus has two tiny ORC files and three to four Avro
blocks, while the ORC prototype contains no decoded Stripe, type, stream,
encoding, index, Bloom, or statistic records. Those values prove fixtures and
representation shape, not a scale envelope.

The guarded remote path exposes a separate correctness gap in accounting. Its
frozen `BTreeMap<String, PaimonCapturedObject>` owns relative keys, positive
`BoundS3Object` values and their Object Revision strings, and negative absence
entries. The current `RetainedAccount` charges none of those bytes. It counts
only positive entries as opaque handles and drops negative observations from
the count. A source-derived model suggests 4--12 MiB for 32,768 positive
records, but that model is explicitly not a final-layout measurement.

This decision therefore selects conservative defaults only where evidence and
an exact lifecycle exist. Where final representation or scale evidence is
missing, the selected default is a terminal capability, not a guessed number.

## Decision

### Freeze four policies at four honest lifecycle boundaries

Paimon Deep Inspection uses four typed, versioned policies:

1. **Open Budget Policy V2** is frozen once before `bindingRevision`. It owns
   required selected-Revision capture, Current Revision semantic structure,
   optional History, optional Open-retained physical structure, final
   validation, Session admission, and the final Retained Account.
2. **Run Evidence Budget Policy V1** is frozen when an Execution Run is
   accepted. It owns only the candidate Query Scan Account and its separate
   process account. It grants no source read, cannot enlarge the Session
   Structure Snapshot, and is not DataFusion execution memory.
3. **Physical Detail Budget Policy V1** is frozen for each explicit Physical
   Artifact Detail request. It owns one replaceable Live result candidate and
   its decoder work; it is not Open structure retention.
4. **Remote Read Budget Policy V2** is additionally frozen for every remote
   Open, Run, or detail operation. It accounts actual logical requests,
   attempts, source and wire bytes, objects, list work, deadlines, concurrency,
   and cache participation. It never grants authority or substitutes fake
   request counts for local work.

The policies are independent but jointly enforced. A broader outer policy
never relaxes a narrower operation policy; the effective limit is the first
joint axis reached. Every successful or terminal evidence value records the
policy versions which governed it.

Changing a policy affects only later Open Attempts, Runs, or detail requests.
No existing Session, Run, or committed detail is resized, evicted, refilled,
or silently reclassified. Open Budget V1 is not silently interpreted as V2:
the implementation cuts internal constructors and tests to the V2 typed
shape. There is no persisted user Open policy today; a future settings
migration must be explicit.

Policy validation rejects rather than clamps contradictory values. In addition
to ADR-0052's existing relationships, V2/V1 enforce at least:

```text
currentRevision.incrementalRetainedBytes <= common.sessionRetainedBytes
history.incrementalRetainedBytes         <= common.sessionRetainedBytes
history.sourceReadBytes                  <= common.metadataSourceReadBytes
history.oneSnapshotRootBytes             <= history.allRawRootBytes
history.oneSchemaRootBytes               <= history.allRawRootBytes
history.oneTagRootBytes                  <= history.allRawRootBytes
history.branches + history.snapshots + history.tags
                                          <= history.selectorReferences
history.finalValidationReserveMillis      < common.deadlineMillis
history.captureDeadlineMillis
  <= common.deadlineMillis - history.finalValidationReserveMillis

run.requiredCoreBytes <= run.accountBytes <= run.processAccountBytes
run.scanInstances > 0

detail.defaultItems <= detail.maxItems <= 500
4 * ceil(detail.sampleBytes / 3) <= detail.serializedResponseBytes
detail.sourceBytes <= detail.workingHighWaterBytes
detail.processWorkingBytes
  >= detail.workingHighWaterBytes * detail.processOperations
remoteDetail.httpAttempts >= remoteDetail.logicalRequests
remoteDetail.sourceBytes <= remoteDetail.wireBodyBytes
```

All additions and multiplications use checked arithmetic. A Run's aggregate
decision-item limit deliberately need not be greater than any individual
collection limit or their sum: both the aggregate and the per-collection
limits are enforced, and the aggregate is allowed to bind first. The selector
relationship is structural because every retained branch, exact Snapshot, and
tag can mint one selector under ADR-0063. The default selector sum is
`64 + 128 + 256 = 448`, leaving 64 references of headroom inside 512; it is a
sum, not a cross-product. The Run aggregate limit deliberately prevents the
collection maxima from forming an unsafe cross-product.

### Preserve ADR-0052's common envelope

Open Budget V2 retains these ADR-0052 defaults unchanged:

| Common Open axis | V2 default |
| --- | ---: |
| Session retained bytes | 256 MiB |
| Open accounted high-water bytes | 512 MiB |
| Open metadata source-read bytes | 512 MiB |
| Process retained Session bytes | 1 GiB |
| Published Sessions | 32 |
| Cooperative Open deadline | 60 seconds |
| Blocking-task permits | 4 |
| Open-subject permits | 4 |
| Witnessed subjects | 32,768 |
| Provider-readable paths | 32,768 |

The current Parquet, Manifest, active-file, retained-large-value, child-arena,
and projection limits also remain unchanged unless a field below explicitly
adds a narrower Paimon Deep Inspection axis. The 256 MiB Session allowance is
one joint total, not 256 MiB for the old arena plus each new optional pool.
Likewise the 512 MiB high-water and source-read values are joint totals.

No combination of count maxima is promised to fit simultaneously. Counts,
representation bytes, source bytes, time, retained accounts, and remote work
are independent limits; the first reached axis determines the outcome.

### Retain Current Revision semantics under a 16 MiB incremental pool

Every Paimon Session retains the minimal Current Revision Account root and
section statuses. The selected Snapshot/Schema, ordinary Manifest ledger,
active-set resolution, containment, provider-inventory cross-check, and Query
gate remain governed by ADR-0050's existing closure layering: a root,
containment, coherence, or required-capacity failure can refuse publication,
while an admitted damaged descendant can remain terminally inspectable and
disable Query. This record does not convert either class into optional
semantics.

The additional explanation relationships selected by ADR-0060 use this
table-wide optional pool:

| Current Revision incremental axis | V2 default |
| --- | ---: |
| Representation-accounted incremental bytes | 16 MiB |
| Paimon Data File Identity References | 20,000 |
| Paimon Partition Identities | 20,000 |
| Paimon Bucket Coordinates | 20,000 |
| Index Entry Occurrences projected by the account | 8,192 |
| Deletion Vector Declarations | 20,000 |
| Paimon Artifact References | 20,000 |

The counts remain jointly constrained by the existing 20,000 identity,
active-file, File Reference, Manifest Entry, retained-value, common byte, and
deadline axes. Current selected Index Manifest bytes continue to charge the
existing one-artifact and aggregate Manifest byte limits; complete native
values continue to charge the one 64 MiB single-owner retained-large-value
pool. This record creates no duplicate 32 or 64 MiB copy for semantic DTOs.

The incremental byte account includes fixed records, boxed slices, strings,
typed partition/statistic projections, opaque reference registries, coverage,
provenance, and terminal outcomes introduced by the Current Revision Account.
It excludes complete native values already charged at their unique owner and
uses references to them. Seal independently recomputes both the base account
and this incremental vector; the same allocation cannot enter both totals.

Allocation is deterministic by section:

1. required Revision/Manifest/active-set/provider correctness and the minimal
   Account root;
2. identity references and membership relationships;
3. partition, bucket, layout, changelog, index, and DV explanations; and
4. their optional artifact-capability references.

An optional section which cannot be retained completely is one whole
`notRetained` section with policy version, limiting axis, attempted value, and
limit. It publishes no prefix and mints no references for omitted subjects.
Peer sections may remain available. If the underlying fact is required for
Revision coherence, containment, complete active-set resolution, or provider
correctness, the pre-existing refusal or Query-disable rule wins; an optional
projection cannot soften that failure.

The 16 MiB default deliberately does not guarantee availability at the
20,000-identity count maximum. The 17.1 MiB fixture-ratio extrapolation is a
stress target, not a reason to raise the default or a proof of final Rust
layout.

### Retain bounded root-only History after required work

History Inventory remains optional and root-only. It never recursively retains
historical Manifest graphs, active files, data children, or provider plans.
Opening one retained selector starts a new ordinary Open whose selected
Revision must fit the required Current Revision limits independently.

Each of ADR-0063's three History collections uses these V2 limits:

| History axis per Paimon Session | V2 default |
| --- | ---: |
| Branch records, including canonical `main` | 64 |
| Snapshot roots on the selected branch | 128 |
| Schema roots on the selected branch | 128 |
| Tag records on the selected branch | 256 |
| Gap intervals | 256 |
| History Selector References across all collections | 512 |
| One historical Snapshot root | 1 MiB |
| One historical Schema root | 1 MiB |
| One retained tag root | 1 MiB |
| All raw retained History root bytes | 16 MiB |
| History incremental retained representation | 16 MiB |
| History metadata source-read bytes | 16 MiB |
| Optional History capture sub-deadline | 15 seconds |
| Required final-validation time reserve | 10 seconds |

Gap intervals are compact ordered ID ranges, not one fabricated root or one
negative observation per missing integer. A range count above 256 makes the
Snapshot-history collection `notRetained`; it never expands an attacker-
chosen ID span into unbounded records.

The 512 selector limit accommodates the default sum of one latest-branch
selector per retained branch, 128 Snapshot selectors, and 256 tag selectors:
448 references with 64 references of headroom. No selector is minted for a
terminal collection.

Required selected-Revision capture and a conservative final-validation reserve
have priority. Optional Current Revision semantics are attempted next, then
History. Let `remaining` be monotonic time until the 60-second Open deadline.
A History read may start only when `remaining > 10 seconds`; equality does not
start optional work. Its absolute deadline is exactly:

```text
min(now + 15 seconds, openDeadline - 10 seconds)
```

Reaching the sub-deadline or any History count/byte allowance discards that
entire staged collection as `notRetained`; a stable transport, witness, list,
or decode failure makes it `unavailable`. Initial list, root reads, final list,
and root validation must all finish inside the same sub-attempt. Cancellation
never becomes `notRetained`.

Each collection reserves and commits its representation transactionally. A
remote Open must also reserve the shared Paimon-Open ledger for required final
closure freeze *before* any optional History request is admitted. After the
required selected closure is known, let:

```text
requiredMembers = requiredPositiveObjectRevisions
                + requiredNegativeAbsenceObservations
A = frozen Remote Read Budget maxAttemptsPerRequest

reservedLogicalRequests = requiredMembers
reservedHttpAttempts    = requiredMembers * A
reservedWireBodyBytes   = requiredMembers * A * 64 KiB
reservedSourceBytes     = 0
```

The current V2 retry value is `A = 3`. One required final validation HEAD is
reserved per member; the attempt reserve covers the policy's maximum retries,
and the wire reserve covers the fixed 64 KiB bounded error body for each
possible attempt. Successful validation HEADs admit no source payload, so the
source-byte reserve is zero. All formulas use checked arithmetic.

If those reservations do not fit the ledger's remaining logical-request,
attempt, or wire-body limits, required capture fails before optional History
starts. While History runs, every request and retry is atomically admitted
only against the corresponding frozen limit minus the still-unused required
reserve. The transport scheduler also keeps one client/process attempt lane
and one 64 KiB response-buffer lane eligible for final validation; it gives
required freeze priority rather than holding an idle network permit which
could deadlock. The ten-second monotonic time reserve is the deadline lane.
Required final validation consumes these earmarked request, attempt, wire,
time, and admission lanes. It performs no list operation and bypasses the data
range cache, so no list-page, list-item, or cache-entry reserve is invented.

The Remote Read ledger is monotonic and never rolls back. Remote History work,
including requests for a collection later discarded, remains in the safe
Remote Read Summary and consumes its unreserved allowance. Only the staged
closure is transactional: positive and negative observations for a discarded
optional collection do not enter the frozen Validated Object Closure,
Retained Account, or selector registry. This requires a staged sub-closure;
the current append-only remote capture map is not sufficient for optional
rollback.

### Keep ORC or Avro retained structure terminal until its fixed gate passes

ORC and Avro semantic evidence and whole-table Query retain their ADR-0062
contracts. Their new `retainedStructure`, `liveDetail`, and physical Preview
surfaces remain `notImplemented / prisenaOwnedPinnedFormat` until the
applicable gate below passes. The reason is `decoderAndFixtureMissing` only
while the production decoder or accepted fixture is genuinely absent; after
both exist but the gate is pending or failed, it is
`familyAdmissionGateNotPassed`. A coherent ORC- or Avro-backed table can still
Open and Query through the pinned provider; the absent inspector surface never
blocks Open.

Before either family becomes `implemented`, its final leaf arena must be
measured with exact fixed-layout accounting and generated scale fixtures at
all three population points selected by the cost report:

| Family | Required scale points | Required axes |
| --- | --- | --- |
| ORC | 1,000 / 10,000 / 100,000 aggregate normalized records under ADR-0066's single count | file/header-owner/type/Stripe/stream/encoding/statistic/index/Bloom counts, all charged to that one aggregate; footer and metadata source bytes; uniquely owned strings/samples; retained and working bytes; elapsed time |
| Avro | 1,000 / 10,000 / 100,000 blocks | file/header/metadata/block/warning counts; writer-Schema and metadata bytes; framing source bytes; retained and working bytes; elapsed time |

The gate must include long strings, maximum legal nesting, malformed declared
counts, compressed metadata, many small files, and one high-cardinality file.
It must prove bounded allocation before trusting declared counts. ADR-0066
preselects the dormant non-zero count, retained, working, source, remote-wire,
and time candidates and the exact activation rule. Passing that unchanged gate
activates the applicable family policy and capability cells without another
product decision; a failed gate leaves the family terminal while the
implementation is optimized and the same gate reruns. Changing a threshold or
gate meaning requires an explicit amendment. The report's 16/64/192 MiB bands
and linear prototypes remain evaluation inputs rather than evidence that the
fixed ADR-0066 gate has passed.

This terminal decision is intentional and implementation-ready: the first
Deep Inspection implementation emits the exhaustive ADR-0062 capability and
terminal availability for both source kinds and does not instantiate a partial
ORC or Avro arena.

### Account every positive and negative remote closure member

Open Budget V2 adds these remote-Paimon retained axes:

| Remote Paimon closure axis | V2 default |
| --- | ---: |
| Positive Object Revisions | 2,048 |
| Negative absence observations | 512 |
| Positive plus negative closure members | 2,048 |
| Representation-accounted closure bytes | 16 MiB |

Validation requires:

```text
positiveObjectRevisions <= closureMembers
negativeAbsenceObservations <= closureMembers
closureMembers <= common.witnessedSubjects
closureMembers <= remote.paimonOpen.uniqueObjects
closureRetainedBytes <= common.sessionRetainedBytes
positiveObjectRevisions + negativeAbsenceObservations <= closureMembers
```

The 2,048 combined limit matches the current guarded Paimon-Open
`uniqueObjects` ceiling. The common 32,768 witnessed-subject limit remains the
outer Open ceiling and does not imply that remote closure may admit 32,768
objects. The 512 negative ceiling is an additional shape guard, not permission
for 2,560 members. The source-derived 32,768-member cost model is not measured
remote evidence and therefore does not supersede the current transport bound.

`RetainedAudit.retainedBytes` must include the exact closure representation.
The independently recomputed formula charges, once at the owning arena:

- the fixed normalized record and map/index slot for every member;
- every owned relative-key and normalized ObjectPath byte;
- for a positive member, the fixed Object Revision discriminant, size and
  timestamp fields, Version ID and/or ETag string bytes, and any other owned
  revision-guard payload;
- for a negative member, its fixed absence record and owned key bytes;
- one closure owner, one retained Access Lease/Connection Revision binding,
  and only genuinely opaque dependency handles as count axes; and
- terminal state needed to validate later Live Reads.

Shared `Arc` owners are charged once. Arc clones, allocator headers,
fragmentation, HTTP clients, process caches, credentials, and dependency-
global state are not multiplied into the representation account. Positive
objects are no longer disguised solely as `opaqueHandles`, and negative
members can no longer disappear from both bytes and counts. Add explicit
positive, negative, combined, and closure-byte fields to the Paimon audit;
keep `opaqueHandles` for truly opaque pinned/provider/lease owners.

The exact normalized closure layout must pass a `size_of` plus owned-payload
audit before this V2 default is accepted in code. If the final arena reaches
16 MiB before a count maximum, byte admission wins; the default is not raised.

Remote Read Budget V2 retains Paimon Open's existing 2,048 `uniqueObjects`,
20,000 logical-request, 30,000-attempt, 2 GiB admitted-source, 3 GiB wire-body,
64-list-page, 32,768-list-item, five-minute purpose envelope and shared
transport/cache concurrency. It does not lift `MAX_UNIQUE_OPEN_OBJECTS` from a
local witness ceiling or a modeled record size. Initial observation plus the
reserved final validation requires at least two logical HEAD requests per
closure member before metadata GET/range work, so request, attempt, deadline,
or byte limits may still bind before the 2,048-member count. No maximum-count
cross-product is promised.

Too many negative observations produced solely by an optional History or
physical-structure section discards that whole section as `notRetained` and
rolls its observations out of the frozen closure. Too many negative members
needed to bind a selected Revision, prove containment, or complete the provider
read closure refuses Session publication. A missing active provider input
continues to disable Query or refuse Open according to ADR-0050; it is never
softened because the negative count happened to fit.

### Give Query Scan Accounts an independent Run account

Run Evidence Budget Policy V1 uses these defaults for one Query Scan Account:

| Run evidence axis per Account | V1 default |
| --- | ---: |
| Representation-accounted Account bytes | 16 MiB |
| Required core envelope | 1 MiB |
| Paimon Scan Instances | 16 |
| Pushed-expression nodes | 4,096 |
| Pushed-expression and bounded fallback bytes | 1 MiB |
| Typed literal bytes | 256 KiB |
| Optional identity-bearing decision items across all collections | 50,000 |
| Manifest decisions | 8,192 |
| Entry decisions | 20,000 |
| Partition and Bucket decisions | 20,000 |
| Split decisions | 20,000 |
| Planned-file links | 20,000 |
| Observed-read records | 20,000 |
| Runtime-pruning/index records | 20,000 |
| Plan Projection identity links | 4,096 |
| Warnings | 64 |
| Warning text bytes | 64 KiB |

The 50,000 aggregate item limit prevents the per-collection maxima from
forming an unsafe cross-product. Stable Scan Instance and producer order
select retained subsets. Optional detail allocation priority is:

1. exact required Account identity, Target Binding references, producer and
   schema versions, applicability/reporting states, exact scalar counters,
   validation outcomes, and every collection's coverage record;
2. planned Split and file identity links;
3. Manifest, Entry, Partition, and Bucket decision records;
4. typed Plan Projection links; and
5. observed-read and runtime-pruning/index records actually reported by their
   producers.

The required core is never truncated. If it exceeds 1 MiB or the complete
Account exceeds 16 MiB after all optional lists are reduced to legal coverage,
the successful Run carries one terminal `notRetained` Query Scan Account
availability with policy version and limiting axis; no partial Account is
published. The Run, Results, Arrow summaries, and Plan Artifacts still publish
if query correctness and the three inventory validations succeeded.

Optional collections may be `truncated` with exact examined/retained/omitted
coverage or `notRetained` exactly as ADR-0061 defines. Exact scalar counters
remain authoritative only when the same-pass producer reported them. No
collection is replanned, reread, or refilled under a later policy.

The process owns a second, independent admission pool:

| Process Run-evidence axis | V1 default |
| --- | ---: |
| Retained Query Scan Account bytes | 256 MiB |
| Retained Query Scan Accounts | 256 |

Core admits a sealed candidate under one process lock when the successful Run
publishes. It never charges these bytes to the Session Retained Account, evicts
an older Account, or blocks query execution merely to retain explanation. If
the byte or count pool is full, the new Run succeeds with a small terminal
`notRetained` availability stored in its ordinary bounded Run envelope and the
candidate Account is discarded. Closing the final owner of a Run releases its
Account atomically. Lowering the process policy preserves old Accounts and
affects later Runs only.

Planning failure, execution failure, exact planned-file identity conflict, or
failed before/after validation still publishes no Run and no Account. Budget
exhaustion is not allowed to hide one of those correctness failures. The exact
same physical plan supplies the Account; display parsing and replanning remain
forbidden.

Every remote Run additionally uses one fresh Remote Read Budget Query ledger
over the frozen Validated Object Closure. Scan Instances and readers share it;
neither a Scan Instance nor an Account collection obtains a fresh request
allowance. The safe Remote Read Summary remains observed transport evidence,
not a substitute for identity-bearing read records.

### Bound DV, HASH, and other implemented Live detail per request

Physical Detail Budget Policy V1 initially applies only to artifact families
whose ADR-0062 decoder and fixture gate passes. The existing Parquet Page
Detail keeps its own 64-byte stored sample and current contract; this policy
does not silently enlarge it.

| Physical Artifact Detail axis per request | V1 default |
| --- | ---: |
| Default item page | 100 |
| Maximum item page | 500 |
| Decoded typed item bytes | 256 KiB |
| Serialized response bytes | 512 KiB |
| Fixed stored-byte sample | 64 KiB |
| Admitted source bytes | 4 MiB |
| Accounted decode/working high-water | 8 MiB |
| Cooperative operation deadline | 5 seconds |
| Artifact subjects | 1 |
| Blocking decoder tasks | 1 |
| Open subjects | 1 |

DV positions and HASH values are returned only in stable native order through
an opaque Session/reference/family-bound cursor. A page stops at the first of
the requested item count, decoded-byte ceiling, or serialized-response
ceiling, always on an item boundary. It reports returned count, exact total
when the decoder knows it, and an opaque next cursor when more evidence can be
requested. This is bounded paging, not an Open-time truncated Structure
collection. Each next page is a new Live Source Read with a fresh policy and
pre/post validation.

The decoder may read only the range internally bound by the retained artifact
reference. The WebView never supplies offset, length, codec, range, path, or
object key. If decoding one valid payload requires more than 4 MiB of source or
8 MiB of working state before any page can be produced, that request is
`unavailable { code: resourceLimit }`; Open, Query, and retained structure stay
unchanged. A parser-safety violation is a non-adjustable typed failure, not an
invitation to raise capacity.

One Prisena Window admits at most two Physical Artifact Detail operations and
the process admits at most eight. The process also admits at most 64 MiB of
their aggregate working reservations. Each File Tab/artifact route owns one
replaceable detail slot. Starting a later request cancels and drains the prior
candidate; only a completion whose request identity and pre/post Revision
validation still match replaces the committed slot. A stale, failed, or
canceled completion publishes nothing and cannot erase an earlier committed
result. Dismissal clears the slot and any cursor state; there is no detail
history or process cache of decoded values.

Contained-remote detail uses a dedicated Remote Read purpose with this
stricter joint envelope:

| Remote artifact-detail axis | V2 default |
| --- | ---: |
| Logical requests | 64 |
| HTTP attempts | 96 |
| Admitted source bytes | 4 MiB |
| Wire-body bytes | 8 MiB |
| Unique objects | 1 |
| Deadline | 5 seconds |

It also inherits the existing per-Connection/process request admission,
buffer admission, revision-keyed range cache, Version ID or `If-Match` guard,
revocation, retry, and safe-summary rules. Cache hits may reduce transport cost
but never bypass reference authority, Revision validation, decoded-response
limits, or success eligibility. Local detail has the same typed response and
availability without synthetic request, retry, wire, or cache counters.

### Keep parser safety non-adjustable

No policy value authorizes a decoder to allocate from an untrusted declared
count, accept overlapping or overflowing extents, skip containment, ignore an
unknown version, bypass checksum rules, decompress without a bound, or expose a
caller-controlled byte range. Checked arithmetic, family magic/version rules,
pre-allocation validation, maximum nesting, no-follow/closure rules, and fixed
IPC protocol ceilings remain non-adjustable safety constraints.

The pinned Paimon Manifest decoder's hidden pre-allocation risk recorded by
ADR-0023/ADR-0052 remains a release blocker. The new semantic and History
limits do not cure allocations made before Prisena can reserve them.

### Use one terminal-outcome matrix

| Evidence/lifecycle | Required outcome | Optional capacity outcome | Stable source/decoder failure | Cancellation |
| --- | --- | --- | --- | --- |
| Selected Revision root, complete active graph, containment, required closure | Refuse Session publication | Refuse Session publication | Refuse, or retain affected child and disable Query only where ADR-0050 already permits | Drain and publish nothing |
| Current Revision optional semantic section | Not applicable; its minimal status root is required | Whole section `notRetained` | `unavailable` or intrinsic `conflict`; do not soften an underlying Query gate | Drain and publish no candidate section |
| One History collection | Optional | Whole collection `notRetained`; no rows/selectors/observations retained | Whole collection `unavailable` | Open Attempt is canceled, not `notRetained` |
| ORC/Avro retained structure before its scale gate | Optional | `notImplemented`, not a numeric exhaustion | `notImplemented` capability; no decoder runs | No operation exists |
| Query Scan Account | Optional to successful query, required only to claim the workflow | Optional lists `truncated`/`notRetained`; whole Account terminal `notRetained` if required core or process admission cannot fit | Optional producer collection `unavailable`; correctness/validation failure publishes no Run | No Run/Account on a canceled or failed execution |
| Physical Artifact Detail | Optional Live operation | Operation `unavailable/resourceLimit` | Operation `unavailable`; latch Live Read Availability only on confirmed drift | Drain candidate; retain prior committed detail |

`truncated` is legal only for ADR-0061's optional Run collections with exact
coverage. No Open-retained Structure or History collection is cap-truncated.
Live detail uses explicit page coverage and a cursor, not a truncated
Structure claim.

External Open failure precedence is deterministic and separate from evidence
inside a candidate Session:

1. accepted cancellation;
2. Revision/root/identity/containment/closure correctness or non-adjustable
   parser safety;
3. required Open capacity or deadline; and
4. final Session process retained-byte or count admission.

Optional section outcomes are not entries in that external precedence. They
are candidate Session evidence and become visible only if every harder Open
gate, including final process admission, succeeds. When safe, final required
validation still runs after an optional breach so an unstable Revision is not
hidden behind `notRetained`. If final Session admission fails, no Current
Revision, History, physical-detail capability outcome, selector, or optional
terminal record from the unpublished candidate becomes visible.

Run precedence is independent. Cancellation, planning/execution failure,
identity conflict, or inventory-validation failure publishes no Run. After a
successful Run has passed those gates, optional collection reduction and the
Run-evidence process pool decide whether its Query Scan Account is available
or terminal `notRetained`; pool exhaustion never rewrites success into a
failed query. Physical Artifact Detail likewise has its own request-local
precedence and cannot affect Session or Run publication.

Capacity diagnostics use policy version, phase, typed scope, axis,
attempted/observed value, limit, and unit. They expose no local canonical path
or remote locator.

### Preserve semantic parity without pretending cost parity

Local files and contained S3-compatible objects produce the same format-owned
Current Revision, History, Query Scan, Physical Detail, reference, coverage,
and availability DTOs. `prisena-paimon` owns those semantics. Local and remote
adapters independently supply Revision observations and source work; core
composes their policies and publication boundaries.

Source-specific evidence remains explicit:

- local capture retains path-based Revision Witnesses with the documented
  TOCTOU limitation;
- remote capture retains positive Object Revisions, negative absence
  observations, a safe source-access projection, and bounded Remote Read
  Summaries; and
- no local operation fabricates requests, retries, Version IDs, ETags, wire
  bytes, ranges, or cache evidence.

Semantic parity does not promise that the same high-cardinality table fits
both source budgets. A remote collection may reach request, attempt, wire,
object, or deadline limits before the equivalent warm-local capture reaches
its byte limit; its terminal outcome must name that axis. A capability is
source-specific only when the typed matrix says so. ADR-0063's current remote
no-Snapshot limitation remains explicit, and ORC/Avro retained structure is
terminal on both source kinds until its gate passes.

This decision does not change the remote product status. Remote Paimon remains
implemented but not release-accepted; ADR-0054 through ADR-0056 and the
separate remote acceptance issue continue to own deterministic provider,
adversarial, native, signed, notarized, and artifact gates.

## Implementation boundary

The implementation follows existing deep-module ownership:

- `prisena-model` owns the pure V2 Open, V1 Run-evidence, and V1 Physical
  Detail policy values, validation relationships, resource vectors, coverage,
  and terminal DTOs;
- `prisena-capture` adds namespaced Paimon audit axes and continues to own
  reservation, rollback, deadline, drain, and independent seal mechanics;
- `prisena-paimon` owns Current Revision and History arenas, optional-section
  rollback, identity/reference counts, family-specific detail decoders, and
  exact retained remeasurement;
- `prisena-query` exposes the same-plan prepared/terminal boundary but owns no
  Paimon Manifest meaning or process account;
- `prisena-core` freezes and composes policies, owns Session and Run-evidence
  process admission, remote closure ownership, Live-detail concurrency, and
  atomic Session/Run/detail publication; and
- `src-tauri` and `src/api.ts` serialize and normalize typed values without
  duplicating limits or inferring source capability.

Do not add a universal resource-axis registry, format plugin, generic artifact
reader, shell byte-range command, or frontend-owned budget constants. Policy
replacement remains an injected/native owner operation; settings presentation
and persistence are separate work.

## Acceptance

Implementation acceptance must prove every policy boundary through production
module interfaces.

### Representation and Open

- independently recompute the final Current Revision incremental vector and
  prove complete native values are charged once;
- exercise each new count and the 16 MiB section pool at limit and limit + 1,
  with whole-section terminal outcomes and no leaked references;
- exercise 64/65 branches, 128/129 Snapshots, 128/129 Schemas, 256/257 tags,
  256/257 gap intervals, 512/513 selectors, every per-root limit, and both
  16 MiB History byte limits;
- prove optional History rollback removes staged rows, selectors, positive and
  negative closure members while its remote request ledger remains truthful;
- prove History starts only with strictly more than ten seconds remaining,
  uses `min(now + 15s, openDeadline - 10s)`, and never turns cancellation or
  root drift into `notRetained`;
- re-run ADR-0052's 100,000-Page, 20,000-file, and 60 MiB retained-value gates
  under V2 so new accounting cannot displace required evidence; and
- prove invalid policy relationships and checked-arithmetic overflow are
  rejected before capture.

### Remote closure and parity

- measure the final normalized positive and negative closure records with
  `size_of` plus exact owned payload bytes and match the sealed Retained
  Account;
- exercise positive 2,048/2,049, negative 512/513, combined 2,048/2,049, and
  16 MiB/16 MiB + 1 independently while the outer witnessed-subject ceiling
  remains 32,768;
- prove positive and negative keys, guard strings, and shared owners are
  charged exactly once, and that negative members appear in counts;
- prove optional negative overflow terminally discards only its section while
  required closure overflow publishes no Session;
- prove the required-member request, maximum-attempt, bounded-error-body,
  ten-second, attempt-lane, and response-buffer reserves are computed with
  checked arithmetic before optional History; every History admission uses
  only the net ledger; discarded History work remains charged; and final
  freeze consumes the reserve without a ledger reset;
- prove one remote Open freezes exactly one Open and Remote policy, never
  resets the ledger for History or a child, and retains safe summaries for
  every limiting axis; and
- lock local/remote DTO fixtures together while forbidding paths, object keys,
  Version IDs, ETags, ranges, request logs, and credentials from IPC.

### Run evidence

- use the accepted same-pass typed producer seam; a build without it publishes
  no Account and claims no workflow;
- exercise 16/17 Scan Instances, every per-collection bound, 50,000/50,001
  aggregate decisions, the expression/literal/warning bounds, 1 MiB required
  core, and 16 MiB total;
- prove optional collection truncation has exact stable coverage and never
  changes Results or replans;
- prove 256 MiB and 256 Account process admission independently, no eviction,
  close-time release, future-policy-only lowering, and successful Runs with a
  terminal `notRetained` Account outcome after pool exhaustion;
- prove planning, execution, identity resolution, and all three validation
  failures publish no Run or Account and preserve the prior successful Run;
  and
- prove all Scan Instances share the one Run Remote Read ledger while the safe
  transport summary remains distinct from observed identity evidence.

### Physical detail and the format gate

- exercise 100/500/501 requested items, 256 KiB decoded, 512 KiB serialized,
  64 KiB sample, 4 MiB source, 8 MiB high-water, and five-second boundaries at
  exact and +1 values;
- prove two-per-Window, eight-per-process, and 64 MiB aggregate working
  admission; replacement cancellation/drain; stale completion rejection; and
  prior committed-result preservation;
- prove remote 64/96 request/attempt, 4/8 MiB source/wire, one-object,
  deadline, cache, revocation, and pre/post Revision outcomes with the same
  semantic DTO as local;
- prove caller input cannot become a path, key, offset, length, range, codec,
  checksum policy, or generic byte read; and
- keep ORC/Avro capabilities terminal until ADR-0066's fixed final-layout
  scale matrices, parser-safety adversaries, local/remote adapters, policy
  candidates, and activation rule all pass. Tiny fixture success or the
  decision harness alone must fail the capability gate.

Browser Mock tests prove only presentation. The native local and contained-
remote gates remain separate, and none of this acceptance may be described as
production readiness or official Apache support.

## Consequences

Deep state explanation and root History gain conservative, explicit Open
allowances without raising the existing Session, high-water, process, or
deadline envelope. Query explanations cannot consume Session structure
capacity or grow without process admission. Payload curiosity remains an
explicit bounded operation rather than an Open tax.

Some valid tables will retain a Current Revision section or History collection
as `notRetained`, and remote operation limits can bind earlier than local
limits. This is an honest consequence of the prototype's no-spill/no-refill
model. A user may retry a later Open, Run, or detail under a deliberately
changed validated policy; an existing artifact never silently grows.

ORC and Avro physical inspection remains visibly incomplete. That is preferable
to using a two-file measurement as a production ceiling or enabling a decoder
whose decoded collections cannot yet be reserved before allocation.

The exact remote closure charge may reduce the number of Sessions which fit
the 1 GiB process account. It closes an accounting gap rather than adding new
memory use, and the process still performs no eviction.

## Alternatives considered

### Raise the Session budget for every deep feature

Rejected. Current semantic structure, Run evidence, and Live payload detail
have different owners and lifetimes. One larger Session number would hide
cross-Run accumulation and make optional payload work control Open.

### Retain all Query decisions in the Session

Rejected. The same Revision can produce many Scan Instances and Runs. A
Session-owned trace would be mutable, overwrite old Runs, and consume Open
capacity for evidence that does not exist at Open.

### Select ORC/Avro defaults from linear fixture extrapolation

Rejected. The ORC prototype lacks the very decoded populations to be bounded,
and four Avro blocks do not exercise valid high-cardinality or compressed
metadata. A terminal capability plus an exact scale gate is the only evidence-
grounded default.

### Count remote objects as opaque handles without bytes

Rejected. The closure owns keys and revision guards for the Session lifetime,
and negative observations are equally important to its immutable semantics.
Ignoring their representation makes the Retained Account false.

### Require identical local and remote scale acceptance

Rejected. Transport request, wire, service continuation, retry, and deadline
costs have no local equivalent. Semantic and DTO parity are required; fake
cost parity or silent remote limit growth is not.

### Fail Query when explanation evidence does not fit

Rejected. Query Scan evidence is diagnostic and optional to result
correctness. Correctness and three-boundary validation still fail closed, but
evidence retention pressure produces an explicit terminal Account outcome.

### Cache or page Open structure after publication

Rejected. It would violate the Open-time Structure Snapshot and frozen remote
closure, turn `notRetained` into hidden loading, and reintroduce source drift
into structure navigation.
