# ADR-0065: Close the Paimon Query Scan evidence ownership seam

- **Status:** Accepted design on 2026-08-22; not implemented
- **Decision owner:** Repository owner
- **Amends:** ADR-0018's native-lifetime consequence, while preserving its
  successful-only Run Tab and frontend-owned immutable Run snapshot; ADR-0061's
  dependency, contributor, availability, and ownership clauses; and ADR-0064's
  Run-evidence ownership and release clauses
- **Relates to:** ADR-0026's Session seam, ADR-0039's concern-crate dependency
  graph, ADR-0059's Query Scan Account workflow, ADR-0060's Paimon identity
  references, ADR-0062's format-leaf ownership, and ADR-0063's Window-owned
  ordered-Revision relationship
- **Dependency baseline:** `paimon` and `paimon-datafusion` `0.4.0` at
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`; DataFusion `54.1.0`
- **Scope:** The dependency path, exact-plan contributor state machine, Rust
  module direction, native Paimon Run-evidence lease, account availability,
  command and reference ownership, and frontend lifecycle required to make the
  planned Query Scan Account implementable. This record implements no product
  behavior and adds no failed-Run history, generic native Run registry,
  Comparison model, or universal format interface.

## Context

ADR-0061 correctly requires one typed explanation from the provider invocation
and physical plan which actually execute. The exact pin already computes a
query-specific `ScanTrace`, pushed predicate, residual and limit decisions,
planned `DataSplit` values, runtime filters, and decoder filters. Its public
`PaimonTableScan`, however, keeps those evidence-bearing fields private and
prints only a lossy subset. It emits no identity-bearing decision stream and no
complete terminal reader-observation account.

The assembled implementation draft left several ownership choices open or put
them in the wrong module:

- ADR-0061 allowed either an upstream seam or a caller-owned alternative,
  without selecting the dependency path which can be implemented and reviewed;
- a generic `close_execution_run` and Run-evidence registry would make native
  core own Runs even though ADR-0018 deliberately keeps the immutable Run
  snapshot in its Run Tab;
- putting every opaque reference and Paimon DTO in `prisena-model` would leak
  arena knowledge through the shared pure-types crate;
- adding a Paimon physical-structure command for Parquet would duplicate the
  one nested-Parquet command family established by ADR-0026;
- a Revision Change projection spans two Sessions and therefore is not
  `PaimonInspectorData` owned by either Session; and
- one replaceable Physical Artifact Detail is File-Tab route state, not
  immutable Session evidence. A single loading/available union would also erase
  the last committed result as soon as its replacement starts.

Those choices are hard to reverse because they determine the crate graph,
dependency policy, native process accounting, command surface, and every close
transition. They must be fixed before the specification is implementation-ready.

## Decision

### Use one dependency path: a public upstream same-pass typed observer

The only accepted path to Query Scan Account implementation is a **public,
typed, same-pass observer seam in upstream `paimon-datafusion`**, followed by a
normal repository dependency review which updates `paimon` and
`paimon-datafusion` together to one immutable upstream revision or published
release containing that seam.

The upstream seam must make the observations produced by the one real
`PaimonTableProvider::scan` invocation available from the corresponding final
`PaimonTableScan`. It must preserve one opaque scan observation identity across
the physical-plan transformations which retain that scan and expose, as typed
values rather than display text:

- the actual provider projection and DataFusion filters;
- the translated Paimon predicate, residual/exactness decision, pushed limit,
  and the case/provider settings which affect their meaning;
- the complete query-specific `ScanTrace`, including explicit applicability and
  producer-reporting information needed by ADR-0061;
- the exact final `DataSplit` values and identity-bearing planning decisions;
- the runtime and decoder filters attached to that final scan; and
- terminal reader observations only where the upstream reader actually emits
  them for that same scan identity.

The observer is read-only diagnostic access. It must not affect plan choice,
split construction, execution, reader ordering, or results. Candidate scans
removed from the final plan remain distinguishable and are discarded.

Prisena will not use a local fork, `[patch]`, path dependency, vendored copy,
private-field access, ABI trick, display/debug parser, Open-time unfiltered plan,
or caller-side replan. It will not replay `plan_with_trace` with a reconstructed
predicate. A locally maintained provider wrapper which independently rebuilds
the plan is not the upstream same-pass seam.

The current immutable pin does not meet this contract. Until an upstream change
is reviewed and pinned, the workflow has terminal `notImplemented` availability
with the exact dependency revision and `samePassObserverUnavailable` reason.
There is no fallback implementation and no partial Query Scan claim.

### Fix the crate dependency direction

The compiled contributor follows this acyclic direction:

```text
prisena-model
    ^
    |
prisena-query  <---  prisena-paimon
        \              /
         \            /
          prisena-core  <---  src-tauri
```

`prisena-query` defines the small generic exact-plan contributor interface and
owns the physical-plan type-state transitions. It depends on DataFusion and
`prisena-model`, but never on `prisena-paimon`, `paimon`, or
`paimon-datafusion` and never learns Manifest, Snapshot, or Paimon reference
semantics.

`prisena-paimon` implements that interface with one compiled
`PaimonQueryScanContributor`. It may add the one-way dependency on
`prisena-query`; it already owns the provider adapter and exact pinned Paimon
types. The implementation owns observer normalization, scan/decision identity
resolution, the provisional candidate, and the sealed immutable Query Scan
Account.

`prisena-core` depends on and composes both modules. It freezes policies,
performs source/inventory validation, chooses the Paimon or no-op contributor,
owns local/remote operation authority, admits the sealed Account, and returns
the successful Run envelope. Core never walks a physical plan, parses a Paimon
predicate, or derives a Manifest relationship.

This amends ADR-0039 only by adding a format-to-execution contributor
dependency. It adds no format-to-format call beyond Paimon's already accepted
physical-leaf dependencies, no runtime plugin, and no `prisena-query ->
prisena-paimon` edge. If implementation would require that reverse edge, the
seam has the wrong shape and must be redesigned rather than completed with a
cycle.

### Enforce one exact-plan transaction with consuming type states

The query interface is a type-state transaction. Exact Rust names may follow
repository conventions, but its externally observable ordering is fixed:

```text
before-plan validation
  -> prepare one exact physical plan and one contributor candidate
  -> after-plan validation
  -> fully drain that same physical-plan Arc
  -> seal terminal contributor observations from that same Arc
  -> after-execution validation
  -> process-admit and atomically publish, or drop everything
```

`prisena-query` provides an interface equivalent in responsibility to:

```rust
trait ExactPlanContributor: Send {
    type Prepared: Send; // not Clone, not serializable
    type Sealed: Send;   // still native and unpublished

    fn prepare(
        self,
        plan: ExactPhysicalPlanRef<'_>,
    ) -> Result<Self::Prepared, ContributorFailure>;

    fn seal_after_drain(
        prepared: Self::Prepared,
        plan: ExactPhysicalPlanRef<'_>,
    ) -> Result<Self::Sealed, ContributorFailure>;
}

prepare_datafusion_run(..., contributor)
    -> PreparedExecution<C>;       // opaque, consuming, not Clone

PreparedExecution<C>::drain(self)
    -> DrainedExecution<C>;        // consumed exactly once

DrainedExecution<C>::seal(self)
    -> SealedExecution<C::Sealed>; // consumed exactly once
```

The exact `Arc<dyn ExecutionPlan>` remains owned inside these opaque query
states. It is the same instance used for the planned Plan Artifact, contributor
traversal, `execute_stream`, full output drain, terminal metrics, executed Plan
Artifact, and terminal contributor seal. Core receives no plan Arc or downcast
surface. The Paimon candidate stays an associated private type; neither it nor
its arena crosses through `prisena-model`.

Core performs the three ADR-0061 inventory validations around those states:

1. validate before provider/physical planning;
2. call `prepare_datafusion_run`, then validate after the exact physical plan
   and provisional contributor candidate exist but before drain; and
3. drain and seal, then validate after execution before any admission or
   successful response.

Each transition consumes its predecessor. None is clonable, retryable, or
reusable for another Run. Dropping a prepared, drained, or sealed state destroys
its candidate and publishes nothing. A planning failure, contributor
correctness failure, after-plan validation failure, execution failure,
identity-resolution conflict, seal failure required for correctness, accepted
cancellation, task abort, or after-execution validation failure drops Results,
Arrow summaries, Plan evidence candidate, observations, and Account together.
The prior successful Run remains unchanged.

An implemented optional observation collection may seal as `unavailable` only
under ADR-0061's narrow rules. It never converts a correctness failure into an
optional outcome. Budget reduction occurs only after required identity,
validation, applicability, reporting, and coverage roots are sealed. No
transition replans, refetches, or refills evidence.

This state machine specifies cancellation safety but introduces no user-visible
Query-cancel command and no failed Run. Cancellation or owner teardown drains
already admitted work as required by its existing runtime, then drops the
candidate. The current successful-only Run product boundary remains intact.

### Make Account availability exhaustive on every successful Run

Every successful Run carries exactly one small
`QueryScanAccountAvailability` value:

```text
noPaimonScan

notImplemented {
  reason: samePassObserverUnavailable,
  dependencyRevision
}

available {
  accountSchemaVersion,
  policyVersion,
  paimonRunEvidenceLeaseReference,
  claimDeadlineMillis: 30_000
}

notRetained {
  policyVersion,
  phase,
  axis,
  attempted,
  limit,
  unit
}
```

The variants mean:

- `noPaimonScan` is emitted only when the exact final typed plan traversal
  proves that it contains no Paimon Scan Instance. In the current single-table
  product a non-Paimon Target Binding also proves this. A Paimon-bound Run on a
  build without the observer seam is `notImplemented`, not an inferred zero.
- `notImplemented` means the required upstream observer is absent at the exact
  dependency revision. It owns no candidate, lease, or native Account.
- `available` means one complete Account root was sealed, provisionally
  process-admitted, and stored behind the stated lease pending the fixed claim
  handshake below. `claimDeadlineMillis` is the non-configurable monotonic
  interval from native provisional publication, not a wall-clock timestamp.
  Optional child collections may still carry their own
  complete/truncated/unavailable/notRetained coverage.
- `notRetained` means Query correctness and all validations succeeded, but the
  required Account core or process pool did not fit. No Account arena or lease
  remains. It never masks a planning, identity, execution, or validation
  failure.

There is no absent/optional field and no root `unavailable` variant. Producer
`notReported` and stable optional-observer `unavailable` live at their exact
plane or collection inside an `available` Account. A failed or canceled query
publishes no successful Run and therefore no availability value.

The `QueryResult` carries only this small availability value. The root command
returns one fixed-size bounded Account projection: identity, producer/schema
versions, Scan Instance count, Target Binding summaries, plane statuses,
coverage roots, validation results, warning count, and policy evidence. Every
variable collection remains behind a typed page command capped at 500 items.
No command returns or clones the native arena, and no root/page projection is
admitted until the lease is claimed.

### Let native own only a Paimon Run-evidence lease and Account

Core adds one Window-owned **Paimon Run Evidence Lease registry**, not a Run
registry. An `available` entry contains only:

- one opaque `PaimonRunEvidenceLeaseReference`;
- the owning Session ID and Run ID used to reject mismatched requests;
- one immutable Query Scan Account arena;
- its exact Run Evidence Retained Account; and
- one RAII admission token from ADR-0064's process-wide Paimon Run-evidence
  byte/count pool.

It contains no `QueryResult`, SQL, Results, Arrow batches, Plan Artifacts,
generic Run state, Run history, or mutable Latest Run pointer. Run IDs remain
identities carried by the frontend snapshot and lease binding; they do not key
a native generic Run object.

Account publication is one native transaction. Core first completes every
correctness/validation gate, reduces optional collections under the frozen Run
policy, and seals exact retained accounting. Under the process admission lock
it either inserts one **provisional** lease and returns `available` with that
exact reference and a fixed 30-second monotonic claim interval, or inserts
nothing and returns `notRetained`. An unpublished insertion guard rolls back
the registry entry and process charge on any native error before the successful
envelope is committed. Tauri is only a serializer.

One registry entry has exactly two live states:

```text
provisional { claimDeadline, generation }
  -> claimed
  -> released

claimed
  -> released
```

Only `claim_paimon_run_evidence` can make the first transition. Claim requires
the invoking Window plus exact Session ID, Run ID, and lease reference. A first
matching claim atomically changes `provisional` to `claimed`; repeating the
same matching claim on `claimed` succeeds without another charge or owner. A
mismatched active binding fails closed. An expired or already released lease
cannot be claimed.

Provisional insertion schedules cleanup for its exact reference, generation,
and monotonic deadline. The cleanup task removes and drops the process token
only when the same entry is still provisional. Every later registry operation
also lazily sweeps expired provisional entries, so a delayed/canceled timer
cannot preserve an orphan. Claim, release, Session teardown, and Window
teardown race under the same registry transition lock; exactly one transition
drops the charge.

The claim deadline exists for response ownership, not evidence freshness. An
Account which was claimed before the deadline remains immutable and admitted
until explicit Run-Tab evidence release, Session teardown, or Window teardown.
No policy setting extends, resets, or retries a provisional deadline.

The process pool remains application-wide while each registry remains
Window-owned. A bounded root/page projection is refused for `provisional` and
is admitted only for `claimed`. It holds the registry read guard or an
equivalent lease operation guard until projection finishes; release cannot drop
the process charge while a projection still retains Account memory. New
projections are refused once release starts.

This is the narrow amendment to ADR-0018: native may retain Paimon-specific
diagnostic evidence too large for `QueryResult`, but it still does not retain a
generic Run. The immutable Run snapshot, Results, Plan Artifacts, and Run Route
remain frontend Run-Tab evidence exactly as before.

### Make the Run Tab the only frontend lease owner

The successful Run creates exactly one Run Tab under ADR-0018. That Run Tab is
the sole frontend owner of an `available` lease reference and of the mutable
root/page request state used to project its immutable native Account.

The Session's Latest successful Run value becomes a lease-free summary type.
It may retain the Run ID and existing small fields needed by Session logic, but
it cannot contain, copy, alias, or reconstruct a
`PaimonRunEvidenceLeaseReference`. `PaimonInspectorData.query`, File Tabs,
Workspace selectors, Plan projections, Source Reveal, and another Run Tab also
cannot own or copy it. Source Reveal carries a typed target/reference link, not
the lease itself.

The reducer stores mutable lease-close and page-request lifecycle beside the
Run Tab, outside the immutable `QueryResult`. Moving or reordering that Tab is
layout-only and changes no lease ownership. Starting a close invalidates its
pending Account page requests before native release; stale completions fail the
request/Tab/lease identity check and are ignored.

Receipt of an `available` successful response uses this exact handoff:

1. one reducer transition atomically inserts the Run Tab with its immutable
   `QueryResult`, stores the lease reference only on that Tab, sets the
   Tab-local lease lifecycle to `claiming`, and stores only a lease-free Latest
   Run summary on the Session;
2. only after that transition succeeds does a frontend effect invoke
   `claim_paimon_run_evidence` with the exact Session, Run, and lease;
3. a matching claim response changes only that Tab's lifecycle from `claiming`
   to `claimed`; and
4. a stale response whose Tab, Session, Run, lease, or lifecycle no longer
   matches changes nothing.

The reducer transition is the ownership point. The API adapter or effect must
not first put the reference in a mutable Session field and must not send claim
before the Run Tab exists. If the transition rejects the successful result
because its initiating Session/Tab is stale or closing, the effect immediately
calls release for the provisional lease; the native deadline remains the
fallback if that cleanup future is itself lost.

Claim is effect-idempotent. A transport error keeps the Tab in `claiming` with
the same reference. Claim is a state-driven effect: as long as that exact Tab
remains `claiming`, remount/resume or the bounded retry policy invokes the same
claim again rather than relying on one promise. If native claim succeeded but
its response was lost, the retry succeeds against the already-`claimed` entry,
even after the provisional deadline because a claimed entry no longer expires.
A typed expired result changes the Tab-local lifecycle to `claimExpired`,
invalidates pending Account projections, and presents that lifecycle failure
without changing the successful Run or fabricating a `notRetained` Account.
The frontend never decides expiry from its wall clock. Pages are never
requested while `claiming` or `claimExpired`.

Closing a non-final Run Tab follows this protocol:

1. mark that exact Tab's lease lifecycle `releasing` and retain the Tab;
2. call `release_paimon_run_evidence` for an `available` lease whether its
   prior lifecycle was `claiming`, `claimed`, or `claimExpired`;
3. on native success, including an idempotent no-op, remove the Tab; and
4. on command or transport failure, retain the Tab, its immutable Run, and its
   lease reference, restore the prior non-closing lifecycle, show one lifecycle
   error, and permit retry.

`noPaimonScan`, `notImplemented`, and `notRetained` own no lease and need no
release command. Closing a File Tab never releases evidence owned by a still-
open Run Tab.

If the closing Run Tab is the final Tab referencing its Session, the existing
final-reference `close_inspection_session` path is used instead. Session
teardown atomically removes that Session and every remaining Paimon Run
Evidence Lease bound to it, so the frontend must not first release the only
lease and then risk retaining a half-closed final Tab. A failed Session-close
command retains the Tab and lease for retry. Successful or already-completed
Session close removes the Tab.

Window teardown cannot depend on WebView cleanup. Dropping one Workbench
invalidates its Account projections, removes every Window-owned lease and
relationship, and returns every process admission token exactly once. Process
teardown does the same. Session or Window teardown never closes a Session or
lease in another Window.

### Claim and release evidence without creating a Run registry

There are exactly two new lifecycle façades:

```text
claim_paimon_run_evidence(
  sessionId,
  runId,
  paimonRunEvidenceLeaseReference
) -> claimed | alreadyClaimed | expired

release_paimon_run_evidence(
  sessionId,
  runId,
  paimonRunEvidenceLeaseReference
) -> success
```

Both derive the Workbench from the invoking WebviewWindow. Claim exposes no
Account projection and grants no new source authority; it only transfers the
already-provisional response lease to the Run Tab which now holds the exact
reference. Root/page operations remain separate and require `claimed`.

There is no `close_execution_run` command. Release behaves as follows.

The invoking WebviewWindow selects the Workbench. For a present reference, the
Window registry requires the exact Session/Run binding, prevents new
projections, waits for any admitted bounded projection to finish, removes the
entry under one lock, and drops its process token once. Release accepts either
`provisional` or `claimed`, so closing a Tab while its claim is pending cannot
orphan the candidate. A present reference with a mismatched Session or Run
fails closed and releases nothing.

Release is idempotent without an unbounded tombstone registry. Repeating a
well-formed, correctly namespaced reference after it has been removed is a
successful no-op. A forged absent reference also changes nothing and reveals
nothing; a cross-namespace or malformed reference is rejected during typed
normalization. This makes a retry safe when native release succeeded but the
IPC response was lost. No error is reported after a charge has been removed.

Account root/page commands take the invoking Window plus exact `sessionId`,
`runId`, and lease reference. They return a typed `leaseNotClaimed` error while
provisional and a released/stale request error after expiry or release, and
never fall back to the Session's Latest Run.

### Put opaque references in their owning modules

`prisena-model` owns only pure, format-neutral policy, validation, checked
resource-vector, applicability/reporting, coverage, and terminal-capacity
values needed by more than one module. It owns no Paimon arena DTO, opaque
reference constructor, registry, Session identity, Run lease, or physical
artifact cursor. This narrows ADR-0064's broader model-ownership wording.

`prisena-paimon` privately constructs and resolves every reference whose
identity exists inside one Paimon arena: Manifest occurrence/entry, Data File
Identity, Partition, Bucket Coordinate, Index Entry, DV Declaration, Paimon
Artifact, History Inventory/selector, Paimon Scan Instance, Paimon Split,
retained Paimon value, and Paimon-family detail cursor. It also owns the
Paimon-specific DTOs and Account arena. Constructors do not become public
string factories.

`prisena-core` constructs and resolves only lifecycle-composition references:
the Ordered Revision Relationship across two Window Sessions and the Paimon
Run Evidence Lease across a frontend Run Tab and native Account. Existing
Open/Session/Window identities retain their current owners.

Physical leaf modules retain their native structural references internally;
Paimon composes them without moving their arenas into model. `prisena-core`
selectively re-exports only the shell-facing request/response/reference types
needed by `src-tauri`, as ADR-0039 already permits. A narrow Rust consumer may
depend on the owning leaf directly. Selective re-export does not transfer
constructor or registry ownership.

`prisena-paimon` is also the exclusive owner of borrowed Query Scan Account
projection. Its deep interface accepts a borrowed immutable arena plus a closed
root/page request and returns one fixed-size root DTO or one bounded owned page
DTO. It alone knows collection order, reference resolution, applicability,
reporting, coverage, and which fields belong in each plane. Projection performs
no source I/O and never transfers, clones, or exposes the arena.

Core's Account command path does only four things: derive and resolve the
invoking Window; verify the exact Session/Run/lease binding and `claimed`
state; hold the lease projection guard for the complete borrowed projection;
and call the `prisena-paimon` root/page interface. Core does not page a
collection, inspect a Scan Instance, or assemble a Paimon DTO. Tauri serializes
the returned bounded DTO without adding fields. `prisena-model` owns neither
the projection interface nor its DTOs. `prisena-query` owns neither projection
nor post-publication Account access.

### Keep one nested-Parquet command path

Parquet nested under Paimon continues to use the existing Parquet command
family and implementation: Row Groups, Column Chunks, Pages, Page Detail, and
Physical File Rows Preview. The Session plus its opaque Paimon-minted subject
reference select the nested Parquet subject exactly as ADR-0026 requires.

No `get_paimon_physical_structure_page` variant may duplicate Parquet Row
Group, Column Chunk, Page, Page Detail, or Preview IPC. That command name, if
retained by the final specification, is limited to ORC, Avro, and focused
Paimon-native retained physical structures with no existing command family.
When Parquet changelog becomes admitted, the existing Parquet commands gain a
closed typed Paimon Parquet-subject reference variant; they are not copied into
a second Paimon-specific implementation. Caller paths, offsets, ranges, and
generic artifact references remain forbidden.

### Put relationship and detail state in their real frontend owners

A Paimon Ordered Revision Relationship spans two Sessions. Its native owner is
core's Window relationship registry. Its frontend owner is a Workspace
relationship registry keyed by the opaque relationship reference and carrying
the two exact endpoint Session IDs plus bounded derived-page request state. It
does not live in either Session's `PaimonInspectorData`.

The Workspace reducer is the sole durable frontend authority for relationship
admission and invalidation. Removing either endpoint Session synchronously
removes every matching frontend relationship, invalidates pending Change page
requests, and revalidates or falls back any File-Tab route which named it. The
native Session teardown performs the matching Window-registry invalidation.
Pane move, split, focus, or visibility changes do not create or destroy a
relationship.

One Physical Artifact Detail slot belongs to its exact File Tab and route
subject. It is not `PaimonInspectorData` and is represented as separate
committed and pending state:

```text
PaimonPhysicalDetailSlot {
  committed: null | { subject, requestId, result, cursorState },
  pending:   null | { subject, requestId, requestCursor },
  error:     null | typed request error
}
```

Starting a replacement retains the committed result while setting one pending
request. Only a completion whose Tab, Session, request ID, subject reference,
family, route and cursor still match may replace `committed`. Failure or
accepted cancellation clears only `pending` and preserves the prior committed
result. A stale completion changes nothing. Dismissal or navigation away from
the exact detail subject invalidates pending work and clears the route-local
committed result and cursor; Session/Tab close does the same. This preserves
ADR-0064's prior-result rule without turning detail into Session evidence or
history.

The same ownership pattern applies to the Run Tab's bounded Query Scan root and
page request caches: they are replaceable frontend projections tied to that
Tab's lease, not native Account ownership and not Session state.

## Exact amendments to earlier records

### ADR-0018

This record supersedes exactly ADR-0018's Consequences sentences which say that
native retains only the Session's Latest successful Run and that all older Run
evidence exists only in the WebView (`0018`, lines 60--63 in the accepted
file). Their replacement is:

> Native stores no generic Run, Latest Run snapshot, `QueryResult`, Results,
> Plan Artifacts, Arrow summaries, or Run history. Each open Run Tab still owns
> its immutable frontend `QueryResult`. Narrowly, every still-open Run Tab whose
> Query Scan Account availability is `available` may own one claimed
> Window-native Paimon Run Evidence Lease containing only that immutable
> Account and its process charge. A later successful Run does not remove or
> rewrite an older non-Latest Run Tab's lease. Closing that Run Tab releases its
> lease; final Session or Window teardown releases any remainder.

Every other ADR-0018 ownership decision stands. In particular, the frontend
still owns the only generic immutable Run snapshot, successful execution is the
only Run-Tab creation path, later Runs never rewrite earlier Tabs, and final Tab
close governs Session lifetime. No generic Run close command or registry is
introduced.

### ADR-0061

“Upstream or caller-owned observation seam” is replaced by the one upstream
public same-pass typed observer plus ordinary immutable-pin review selected
here. The prepared/terminal contributor becomes the consuming type-state
transaction above. Account availability is the exhaustive four-variant value,
and an available Account is provisionally retained for at most 30 seconds until
the Run Tab claims its Paimon-specific lease. The module responsibility clauses
use the fixed query <- paimon <- core direction and never pass a Paimon arena
or projection through model.

### ADR-0064

The Run Evidence policy and 256 MiB / 256-Account process pool remain
unchanged. Core accounts and releases them through Paimon Run Evidence Lease
RAII tokens rather than a generic Run registry. A process-admission miss yields
`notRetained` with no lease. `prisena-model` owns the generic policy/coverage
values only; Paimon owns its Account/reference DTOs and borrowed projections,
and core selectively re-exports them. Provisional admission is reclaimed after
the fixed claim deadline; after claim, close-time release means explicit
Run-Tab evidence release, final Session teardown, or Window teardown, never
eviction.

## Acceptance

Implementation must prove these seams before the Query Scan workflow may be
claimed:

- the workspace uses one reviewed immutable upstream revision exposing the
  public same-pass typed observer; a build at `403a2b2` emits
  `notImplemented/samePassObserverUnavailable`, and dependency-source tests
  fail if a path/patch/vendor override, text parser, or replan path appears;
- the Cargo graph has `prisena-query <- prisena-paimon <- prisena-core`, no
  reverse or cyclic edge, no Paimon type in query, and no Paimon arena/reference
  constructor in model;
- compile-time/non-Clone type states permit only prepare -> drain -> seal, and
  instrumentation proves planned Artifact, contributor traversal, execution,
  terminal metrics, and seal see the same physical-plan Arc exactly once;
- before-plan, after-plan, and after-execution validation each exercise
  matched, changed, indeterminate, and notReached outcomes at their legal
  point; every non-success path drops the candidate and preserves the prior
  successful Run;
- contributor prepare/seal failure, execution error, accepted cancellation,
  dropped future, task panic/abort, and owner teardown leak no Account, process
  charge, observer, remote ledger, or partial successful response;
- literal Rust/Tauri/TypeScript fixtures cover exactly `noPaimonScan`,
  `notImplemented`, `available`, and `notRetained`; only `available` accepts a
  lease reference and exact 30,000-ms claim interval, and unknown/impossible
  combinations fail normalization;
- `noPaimonScan` requires exact typed proof, a Paimon-bound no-seam Run is
  `notImplemented`, optional observer failure appears only inside an available
  Account, and correctness failure publishes no Run;
- the root Account projection is fixed-size and every collection page is
  bounded at 100/500/501 without cloning or serializing the arena;
- only `prisena-paimon` implements borrowed arena root/page projection; core
  resolves Window/Session/Run/claimed lease and holds its guard, Tauri only
  serializes the returned bounded DTO, and model/query contain no Paimon
  projection or Account DTO;
- native registries contain only lease binding, Account, retained account and
  admission token; tests assert that SQL, Results, Arrow batches, Plan
  Artifacts, and generic Run snapshots are absent;
- 256 MiB and 256-account process admission, exact/+1 boundaries, rollback,
  future-policy-only lowering, and no eviction remain those of ADR-0064;
- the Run Tab is the only frontend value containing the lease reference;
  Session Latest Run summaries, File Tabs, `PaimonInspectorData`, selectors,
  Source Reveal, copied state, and another Run Tab contain none;
- reducer instrumentation proves one `run/succeeded` transition atomically
  creates the Run Tab in `claiming` and strips the Session summary before the
  claim effect runs; if that transition rejects a stale result, immediate
  release or deadline cleanup removes the provisional charge;
- root/page requests are rejected before claim; first claim and matching
  repeated claim are idempotent; a claim response lost after native success
  leaves the Tab in `claiming` and a retry changes it to `claimed` without a
  second owner or charge;
- a completely lost `QueryResult`/IPC response, a dropped frontend future, a
  renderer reload before reducer insertion, and an abandoned claim each leave
  no claimed owner and are reclaimed by the exact 30-second scheduled cleanup;
  a deliberately suppressed timer is covered by lazy sweep, with exact-once
  process-account release in both cases;
- non-final Run-Tab release success removes the Tab and releases one charge;
  release failure retains the Tab/reference and retries safely; a lost response
  followed by retry is an idempotent no-op; mismatched active Session/Run or
  cross-namespace references release nothing;
- closing while `claiming` releases the provisional entry; claim/release and
  deadline/release races have one winning transition, no page admission, and
  exact-once charge return;
- final Run-Tab close uses Session teardown, and Session close, Window close,
  Window crash/drop, and process teardown return every charge exactly once even
  without a WebView release message;
- account projection racing release cannot outlive its process charge, new
  requests are refused after release starts, and stale frontend completions
  cannot repopulate a closed Tab;
- no `close_execution_run` façade or generic Run registry exists, and moving a
  Run Tab performs no native mutation;
- nested Parquet Row Group/Column Chunk/Page/Page Detail/Preview requests use
  only the existing Parquet command family; command-inventory tests reject a
  duplicate Paimon Parquet path;
- Ordered Revision Relationships live in matching native/frontend Window
  registries and disappear with either endpoint, while Pane/layout changes do
  not affect them; and
- Physical Artifact Detail is File-Tab-owned committed + pending state: start
  preserves committed, matching success replaces it, failure/cancel preserves
  it, stale completion is ignored, and dismissal/navigation/close clears the
  exact route-local slot.

Browser Mock proves only presentation and reducer behavior. Native local and
contained-remote execution, teardown, process-account, and observer evidence
must pass independently, and none of these gates is a production-readiness or
official Apache claim.

## Consequences

The selected upstream path delays Query Scan implementation until the required
typed seam is publicly available, but it makes the evidence attributable and
keeps dependency review honest. Existing successful Queries continue to work
with explicit `notImplemented` availability rather than fabricated diagnostics.

The generic query module gains one deep contributor interface and consuming
execution states, while all Paimon meaning remains local to Paimon. Core gains
one narrow lease registry and process admission owner rather than a second Run
model. The frontend pays one idempotent claim handshake and one explicit close
handshake only for an available Account; the fixed provisional deadline bounds
an orphan when no frontend owner ever materializes. The current final-Session
close behavior remains the teardown path for the final Tab.

Relationship and detail state move out of Session data, which adds focused
Workspace and File-Tab reducer state but removes ambiguous shared ownership.
Keeping Parquet on one command path also ensures future scanner and safety fixes
still have one implementation home.

## Rejected alternatives

### Maintain a local Paimon fork or path patch

Rejected because it bypasses the immutable dependency policy, creates a second
unreviewed engine graph, and turns a long-lived diagnostic contract into local
patch maintenance. The upstream seam must be reviewed and then pinned normally.

### Replan or parse display text

Rejected because either path describes a different planning invocation or a
lossy presentation. Neither can be attributed to the exact plan which executed.

### Make `prisena-query` depend on `prisena-paimon`

Rejected because it makes the generic execution module understand one format,
creates pressure for a runtime plugin interface, and risks a cycle with the
provider owner. Query owns the contributor interface; Paimon implements it.

### Put contributors and opaque references in `prisena-model`

Rejected because model would become a shallow dependency hub leaking arena,
Session and physical-plan lifecycles into every crate. Shared policy and
coverage values are sufficient.

### Keep a native generic Run registry

Rejected because ADR-0018 intentionally makes the Run Tab the immutable Run
owner. Only the separately bounded Paimon Account needs native retention; a
generic registry would duplicate QueryResult and create new history/close
semantics outside this destination.

### Treat returning `QueryResult` as lease ownership

Rejected because native cannot know that IPC serialization, delivery, effect
completion, or reducer insertion succeeded. A process-admitted Account would
then be orphaned when the response or frontend future disappeared. The bounded
provisional-and-claim protocol makes the ownership transfer explicit and
recoverable.

### Copy the lease reference into the Session's Latest Run

Rejected because it creates two frontend owners, makes Run-Tab close ambiguous,
and lets a File Tab reopen or outlive evidence which belongs to one immutable
Run Tab.

### Release an Account only when its Session closes

Rejected because closing one old Run Tab would retain its 16 MiB/account-pool
charge indefinitely while unrelated File or later Run Tabs keep the Session
alive. Explicit evidence release matches the true owner.

### Add a second Paimon Parquet command family

Rejected because it duplicates the physical scanner seam already reused by
ADR-0026 and gives every correctness, budget, and security fix two homes.

### Keep Revision Change and Physical Detail in `PaimonInspectorData`

Rejected because one spans two Sessions and the other is a replaceable
route-local Live operation. Session data cannot be the honest owner of either.
