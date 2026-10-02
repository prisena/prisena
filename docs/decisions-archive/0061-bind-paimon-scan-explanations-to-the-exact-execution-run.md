# ADR-0061: Bind Paimon scan explanations to the exact Execution Run

- **Status:** Accepted 2026-08-22; specification only, not implemented
- **Relates to:** ADR-0007's authoritative Plan Artifacts and typed
  Projections, ADR-0011's typed Scan Bindings, ADR-0024's separate
  scan-planning axis, ADR-0027's pinned Paimon Target Binding, ADR-0050's
  complete-operation source validation, ADR-0059's Query Scan Account
  workflow, and ADR-0060's Current Revision Account identities
- **Decision owner:** Repository owner
- **Scope:** The immutable evidence contract that explains what one successful
  Execution Run pushed to Paimon, what that exact provider invocation planned,
  and which later read or pruning facts were actually observed. Presentation
  and numeric Run-evidence budget defaults are decided separately.

## Context

Prisena currently preserves four engine-native Plan Artifacts for every
successful query. It builds one physical-plan `Arc`, renders its planned form,
fully drains that exact instance, and then captures its terminal metrics. A
Paimon Run additionally carries the exact branch, Snapshot ID, and Schema ID in
its Target Binding. Those facts establish the Run and engine-plan provenance,
but they do not answer why Paimon retained or pruned a particular manifest,
partition, bucket, file, or split.

The exact pinned `paimon-datafusion` provider does compute more evidence during
`TableProvider::scan`: the DataFusion filters and projection it received, the
translated Paimon predicate, residual and limit decisions, one typed
`ScanTrace`, and the final `DataSplit` plan. The public `ScanTrace` describes
metadata planning only. The provider stores it, the pushed predicate, the
planned partitions, runtime filters, and decoder filters in
`PaimonTableScan`; except for the table and limit, the evidence-bearing
accessors needed here are private, test-only, or absent. Its display string
exposes only a lossy subset.

The Open path also creates an unfiltered provider plan while building the
provider-readable inventory. That plan belongs to the Current Revision Account
and Query-admission boundary. It has no SQL predicate and is not evidence for a
later Run. Reusing it as a query explanation would make every Run appear to
have planned the same files.

Three shortcuts would produce plausible but false evidence:

- parsing `PaimonTableScan` or Plan Artifact display text would turn
  presentation into a data contract and still lose typed counters;
- invoking `plan_with_trace` again with a reconstructed predicate would create
  a different planner invocation which may perform new metadata reads or see
  different source state; and
- calling a planned file an observed read, or an Index Manifest entry an index
  use, would infer runtime behaviour that neither `ScanTrace` nor the current
  DataFusion metrics report.

The Query Scan Account must therefore preserve several related evidence planes
without collapsing them.

## Decision

### Own one immutable aggregate Query Scan Account on the Run

Once this workflow is implemented and advertised, every successful Execution
Run whose exact physical plan contains at least one Paimon scan owns exactly one
**Query Scan Account**. It is a Paimon-specific, versioned Run-owned aggregate,
not a Structure route, Plan Artifact, event log, or mutable Session cache. The
current successful Run shape has no Account because the required typed seam is
not implemented.

One Account may contain several **Paimon Scan Instances**. A self-join,
subquery, or repeated reference to `data` keeps each actual provider scan
separate even when every instance points to the same Target Binding. Scan
identity is assigned in stable typed traversal order over the final exact
physical plan, never by asynchronous callback order, table name, path, or
display label. Candidates produced during planning but absent from the final
physical plan do not enter the Account.

The Account itself does not impose one Target Binding on all its children.
Every Scan Instance binds to its own exact immutable Run-owned Target Binding
Reference. For a Paimon binding this resolves the SQL relation name, branch,
Snapshot ID, Schema ID, Target Revision, and safe source-access projection. The
current Session-local `data` query gives every Scan Instance the same binding;
this ADR neither requires nor implements ADR-0013's future multi-binding Query
Context, but it also does not make the aggregate contract single-binding.

Neither the Account nor a Scan Instance asks the current File Tab, Session
draft, Latest Run pointer, or a later Revision what the Run used. Closing,
refreshing, or opening another File Tab cannot rewrite it.

Collection may be mutable inside the native query transaction, but no partial
collector is inspection evidence. The Account becomes visible only when a
successful Run and its permitted evidence are sealed together. A later Run gets
another Account.

### Keep five evidence planes explicit

The Account uses these labels and never promotes one plane into another:

| Plane | Authority | Permitted claim |
| --- | --- | --- |
| **Plan Artifact** | The engine-native logical or physical representation captured under ADR-0007 | What DataFusion planned as an operator graph or reports as terminal operator metrics |
| **Pushed Scan Input** | Typed values captured inside the exact `PaimonTableProvider::scan` invocation and final physical scan | Which projection, predicate, limit, residual requirement, and later physical filters reached the Paimon adapter |
| **Metadata Planning Evidence** | Typed `ScanTrace`, decision observations, and `DataSplit` values produced by that same provider invocation | Which metadata candidates were examined, retained, pruned, or formed into planned splits/files |
| **Observed Read Evidence** | A reader or guarded transport observation emitted by the exact execution instance | Which exact revision-scoped artifact was opened or read, and only the requests, bytes, rows, or ranges the observer actually reports |
| **Runtime Pruning or Index Evidence** | A format/index reader observation emitted while that exact plan executes | Which row groups, pages, stripes, blocks, positions, or index lookups were considered or eliminated, with the native stage and reason |

A planned split or file is metadata-derived intent. It is not an opened file.
Executing a DataFusion partition is not by itself proof that every assigned
file was opened. A remote operation's bounded request and byte totals are
observed transport evidence, but without a typed identity association they do
not identify which data file was read. Generic `output_rows` and elapsed-time
metrics remain Run Metrics on the executed Plan Artifact; they do not become
Paimon file-read or pruning counters.

Index evidence preserves both stage and family. A planner-reported HASH lookup
is a metadata-planning index decision. A Paimon file-index, Parquet index, ORC
index, or deletion-vector payload is runtime evidence only when its reader
reports the exact consultation or application. Index presence and coverage
remain Current Revision Account facts. A planned deletion-vector association
is not proof that its range was opened or positions applied, and applying a
deletion vector is not silently relabelled as an acceleration index hit.

### Capture pushed inputs before explaining pruning

Each Paimon Scan Instance retains the exact typed input boundary presented by
the actual provider and final physical scan:

- that Scan Instance's exact Run-owned Target Binding Reference and its
  SQL-visible relation name;
- the projected Paimon fields in order, using stable selected-Schema field IDs
  and logical types rather than display names alone;
- every DataFusion filter presented to the provider, with a bounded
  engine-native expression representation;
- the exact translated Paimon predicate as a versioned typed tree of logical
  operators, field IDs/types, and typed literals;
- whether an untranslated or inexact residual remained above or inside the
  scan, without claiming which rows it later removed;
- the requested and actually pushed limit, including a typed reason when a
  residual prevented limit pushdown;
- case-sensitivity and provider options that alter the scan interpretation;
  and
- physical runtime/decoder filters attached to the final scan after DataFusion
  pushdown, separately from the predicate used for metadata planning.

The Account does not restate SQL as if it were the pushed predicate. SQL remains
Run Input; optimizer and adapter translation may change what reaches Paimon.
An absent predicate, projection, limit, or runtime filter is genuine absence.
An input the exact producer does not expose has producer reporting
`notReported`; its value field is absent, never empty or zero. A stable failure
of an implemented optional collection observer follows the collection coverage
rules below rather than changing this reporting value. Native expression text
may remain bounded fallback evidence, but no consumer parses it to derive
fields, operators, identity, or exactness.

### Retain the exact metadata-planning funnel and decisions

Each Scan Instance retains one versioned planner-native trace from the same
invocation which produced its executable splits. The fixed-size trace projects
all fields available at the accepted Paimon pin, including:

- selected Snapshot, base/delta Manifest counts, Manifest candidates before
  and after partition pruning, and row-range-pruned Manifests;
- Manifest Entry reads and bucket, partition, level, row-range, data-stat, and
  cross-Schema-stat pruning stages;
- Entries after entry filters, after Manifest filters, after active-set merge,
  and after cross-Schema filtering;
- data-evolution groups considered or pruned;
- split candidates, limit early-stop, splits before/after limit, final splits,
  final files, and the pushed limit; and
- orthogonal stage applicability and producer-reporting values for every
  counter or decision family.

An exact counter is present only when its stage applicability is `applied` and
its producer reporting is `reported`. Its value is the non-negative integer the
exact producer emitted, including a real zero. With reporting `notReported`,
the counter value field is absent and must never default to zero. With
applicability `notApplicable` or `notReached`, the value is also absent; neither
state is a pruning count.

Native counters answer aggregate funnel questions. Differences between counters
are not attributed to a particular artifact unless the exact planner emitted
an identity-bearing decision. To answer the destination's particular-artifact
questions, the same planning pass also emits a bounded typed decision stream:

- a Manifest decision links one or more exact Manifest Occurrence References
  to `retained` or `pruned` when its stage is `applied`; a later stage whose
  prerequisite did not receive that item is `notReached` and has no decision
  outcome;
- an Entry decision links its Manifest Entry Occurrence and Paimon Data File
  Identity Reference to the native stage and outcome;
- a partition/bucket decision uses ADR-0060's Paimon Partition Identity and
  Paimon Bucket Coordinate;
- a split decision receives a Run-scoped Split Reference and preserves the
  exact typed partition, bucket, row-range, `rawConvertible`, row-count, and
  deletion-vector associations reported by `DataSplit`; and
- every planned file links by ADR-0060's Paimon Data File Identity Reference.

The Paimon Data File Identity Reference is the evidence link for all admitted
formats and layouts, including partitioned, ORC, and Avro children. A
capability-bearing File Reference may additionally be present for an admitted
drillable child, but it is not required and must not be fabricated. File name,
object key, bucket path, full path, Manifest ordinal, or equality of display
fields is never an identity join.

Every planned provider identity must resolve by its complete format-native
identity to exactly one retained Current Revision Account identity. An absent
or ambiguous match is a typed Account conflict and a whole-table Query
correctness failure; Prisena must not publish an unlinked planned file or choose
one by path. Repeated Manifest Entry Occurrences may link to one shared Data
File Identity Reference while retaining their occurrence provenance.

Active/inactive resolution is not query pruning. The Current Revision Account
explains why an ordinary ADD/DELETE identity is active. The Query Scan Account
starts from that admitted active population and explains later metadata
planning. Changelog and Index Manifest occurrences retain their separate
accounts. A planned deletion-vector association links the exact DV Declaration
from the Current Revision Account; it does not reconstruct a range from a path.

### Bind Scan Instances to Plan nodes without inventing cross-phase identity

Every Scan Instance owns a typed Scan Binding to its exact Run-owned Target
Binding Reference. The binding is attached to the Paimon scan node by
inspecting the exact native physical-plan object, not its `name()`, `DisplayAs`
output, label, path, or SQL alias.

The planned and executed physical Plan Artifacts are two distinct Artifacts and
their Projection Node References remain Artifact-scoped. Each Scan Instance's
collection of Projection Node Reference links has its own collection
availability/coverage. It may carry one explicit link to each planned/executed physical
Projection because both were built from the same preserved physical-plan
instance. Those links do not assert that arbitrary nodes have identity across
Plan Phases. Logical Projection nodes receive no Scan Binding unless DataFusion
supplies an independent typed relationship.

The link producer has the same applicability and reporting axes as other
evidence. If it reports a link collection, that collection has independent
`complete`, `truncated`, `unavailable`, or `notRetained` coverage. Projection
truncation may make link coverage `truncated`; a stable Projection build
failure may make it `unavailable`; and a policy may make it `notRetained`.
When the producer is `notReported`, the link collection is absent. None of
these outcomes removes the typed Scan Instance or Query Scan Account, and none
changes the Raw Plan Artifact's independent availability or completeness. A
missing Projection link is never reconstructed from Raw text.

Raw Plan text remains the authoritative engine-native Plan Artifact even when
it is truncated. The typed Query Scan Account is authoritative for the
Paimon-specific fields it captured. Neither is reconstructed from the other;
each carries its own producer, schema version, completeness, and warnings.

### Keep applicability, producer reporting, and collection coverage orthogonal

One versioned Run-evidence policy is frozen when the Run is accepted. The later
budget decision chooses numeric limits, but the policy must independently bound
at least Scan Instances, expression nodes/literals and bytes, decision
occurrences, planned splits, planned file links, runtime observations,
identity links, warnings, and total retained Account bytes. It is separate from
the Open Budget Policy and cannot enlarge or refill the Session's Structure
Snapshot.

Every stage or decision family carries one **stage applicability** value:

- `applied` — the exact producer reached and evaluated this stage for the Scan
  Instance;
- `notApplicable` — the stage has no semantic work for this input, such as
  limit handling when no limit exists or bucket pruning in a mode where it
  cannot apply; and
- `notReached` — a prerequisite stage or input was not reached. This value is
  legal only for that causal prerequisite condition; it does not mean
  unsupported, failed, unavailable, or zero.

Every requested scalar, counter, or decision family separately carries one
**producer reporting** value:

- `reported` — the exact same-pass producer supplied the value or a typed
  terminal collection outcome; and
- `notReported` — that producer supplied no such field at the exact dependency
  pin or execution layer. The value or collection field is absent. It must not
  be materialized as `0`, `false`, an empty collection, or `unavailable`.

Only `applied` plus `reported` may carry an exact counter value. A reported
zero is therefore a real producer value. A counter under `notApplicable`,
`notReached`, or `notReported` is absent.

Every bounded collection that was applied and reported separately carries one
**collection availability/coverage** value:

```text
status: complete | truncated | unavailable | notRetained
policyVersion
examined / retained / omitted / limit when defined below
reason/code when status is not complete
```

- `complete` means every producer-reported item is retained; `examined` and
  `retained` are exact and equal, and `omitted` is zero.
- `truncated` means the exact producer total is known and a stable bounded
  subset is retained; `examined`, `retained`, and `omitted` are exact.
- `unavailable` means an implemented optional observer reached the stage but
  failed to produce one stable collection against otherwise attributable
  inputs. It carries a stable code/reason. Any counts the producer did not
  independently report remain absent. If that failure affects whole-table
  Query correctness, no Run or Account is published; otherwise the optional
  plane may remain explicitly unavailable in a sealed Account.
- `notRetained` means the producer supplied the collection but the frozen
  Run-evidence policy deliberately retained none of its items. It names the
  policy version and limiting axis and retains exact coverage counts when the
  producer reported them.

Stage applicability values never enter the collection-coverage enum. Stable
native order is retained, and coverage decisions never change the planner
result or execution.

`examined`, `retained`, and `omitted` are exact only where the producer reports
the population. Otherwise those fields are absent rather than becoming lower
bounds labelled as totals.

Completeness is per plane and per collection. Exact scalar counters may
coexist with a truncated identity-bearing decision list. In that case the UI
may explain the complete aggregate funnel and the retained item subset, but it
must not call the omitted items explained. A complete planned-file list may
coexist with `notReported` observed-read evidence or an implemented observer's
`unavailable` collection; it still cannot claim those files were opened.

Required Run/Target identity, producer versions, validation outcomes, the three
orthogonal state axes, and collection coverage are never silently truncated.
The sealed Account aggregate is complete even when one optional collection has
explicit `truncated`, `unavailable`, or `notRetained` coverage. Explanation
evidence is optional with respect to Query correctness, but the workflow is not
accepted or advertised unless the typed planning producer reports the required
inputs, exact counters, and split/file identities on its supported cases.

### Validate the provider inventory at planning and execution boundaries

For each distinct Target Binding Reference used by its Scan Instances, the
Query Scan Account binds to that exact binding's complete provider-readable
inventory admitted by its Current Revision Account. Scan Instances which share
one exact binding may share one validation group; instances with different
bindings never share inventory results. The current `data` workflow has one
such group. The Account records only bounded validation summaries and each
inventory's revision-scoped reference/counts; it does not copy canonical local
paths, remote object keys, Version IDs, ETags, or negative object names into
IPC.

A Paimon Run applies three native validation boundaries to every distinct
Paimon Target Binding group:

1. **before planning** — validate the bound Snapshot, exact Schema, and complete
   provider-readable inventory before constructing or invoking the provider;
2. **after physical planning** — validate the same inventory immediately after
   the exact physical plan and Account candidate are produced, then seal the
   metadata-planning evidence; and
3. **after execution** — fully drain the exact physical plan, seal any terminal
   runtime observers, validate the same inventory again, and only then admit
   the immutable Account, Results, Arrow summaries, terminal runtime evidence,
   and a completed Run together.

Each validation boundary uses the same stage-applicability and
producer-reporting axes. When applicability is `applied` and reporting is
`reported`, its separate result is `matched`, `changed`, or `indeterminate`.
An after-planning or after-execution boundary is `notReached` only when its
prerequisite did not complete; it has no result field. Only a candidate with
all three boundaries `applied`, `reported`, and `matched` enters a successful
Account.

`matched` means only that the retained Revision Witness or Validated Object
Closure observations matched at that boundary. It is not proof that every
inventory subject was read. A confirmed change applies ADR-0050's monotonic
Live Read Availability rule; an indeterminate transient validation error fails
that attempt without falsely latching source drift. Failure outcomes remain
Session-local command evidence, not a partial Account.

The after-planning boundary prevents a trace assembled while metadata changed
from being attributed to the bound Revision. The after-execution boundary
prevents a partial Account, provisional Results, or runtime observations from
entering a completed Run after source drift. Validation never silently refreshes
the Snapshot or provider inventory.

### Define no-Snapshot, reporting, coverage, and failure outcomes

Every outcome uses the orthogonal states above at the narrowest truthful scope:

- **No bound Snapshot:** Query remains statically disabled. A direct command is
  rejected before a Run ID is accepted, so no Query Scan Account exists. This
  is not a zero-split plan and must never be rendered as “everything pruned.”
- **No Paimon scan in the final plan:** The Run has no Paimon Query Scan
  Account. Pure computation and scans of another adapter are not unavailable
  Paimon evidence.
- **Typed planning API unavailable:** The current query path may continue to
  publish its existing successful Run shape, but it publishes no Query Scan
  Account and the workflow remains unimplemented. The Raw Plan remains
  available under its own contract. The UI may state the exact dependency/API
  gap, but it may not synthesize an unavailable Account by parsing Raw text.
- **Planning fails before an exact physical Paimon scan exists:** No Run or
  Query Scan Account is published. Partial provider callbacks, counter defaults,
  and orphan scan candidates are discarded; the Session-local typed failure is
  returned and the prior successful Run remains unchanged.
- **Physical planning succeeds but execution fails:** No Run or Query Scan
  Account is published. The sealed planning candidate is still provisional and
  is discarded with Results, Arrow evidence, and runtime observations; the
  prior successful Run remains unchanged.
- **After-planning validation fails:** No Run or Account is published, and no
  planning candidate is attributed to the old Target Revision.
- **After-execution validation fails:** The complete provisional Account,
  Results, Arrow evidence, and runtime observations are discarded together;
  the prior successful Run remains unchanged.
- **Evidence budget is exceeded:** The query continues. Exact reported counters and
  coverage may remain while bounded details become `truncated` or
  `notRetained`; nothing is silently omitted.
- **A stage genuinely does not apply:** Stage applicability is
  `notApplicable`; its counter or decision value is absent. Examples include
  no limit, no predicate, and a bucket mode for which no bucket pruning ran.
  If a prerequisite instead did not complete, applicability is `notReached`.
  Neither state is `unavailable` or a zero count.

This preserves the current successful-Run product boundary. ADR-0013's broader
failed-Run lifecycle remains accepted-next work and is not pulled into Paimon
Deep Inspection. If that lifecycle later ships, a new decision must define
which independently sealed failure evidence it retains; this Account is not a
back door for publishing a successful-looking `QueryResult` after failure.

### Require a same-pass typed observation seam at the dependency boundary

The current immutable Paimon pin cannot provide the complete contract because
the query-specific `ScanTrace` and split/input fields are private and it emits
no identity-bearing prune-decision stream. Implementation must first obtain a
read-only same-pass typed observation seam, either upstream or through a
caller-owned adapter that receives the exact native values during the one real
provider invocation. Changing the immutable dependency pin requires the
repository's explicit dependency-policy review; this ADR alone does not
authorize a Git, path, or patched dependency.

The seam must expose, without replanning:

- the exact provider inputs and translated predicate/residual decision;
- the complete typed `ScanTrace` plus stage applicability and producer
  reporting for every counter/decision family;
- the final `DataSplit` values and per-stage identity-bearing decisions;
- an opaque native handle preserved on the final `PaimonTableScan`, so
  discarded candidates and repeated scans cannot be confused; and
- separate terminal reader observations, with their own reporting and
  collection coverage, if and only if the runtime can report them.

Until that seam is available, the Query Scan Account workflow remains
unimplemented and the existing successful Run shape contains no Account. Once
implemented, an optional reader plane which emits no evidence is
`notReported`; an implemented observer which reaches a stable per-Run failure
may expose an `unavailable` collection inside a completely sealed Account.
Prisena never falls back to display parsing, debug formatting, unsafe
private-field access, or an independently replayed planner.

### Keep module ownership explicit

`prisena-paimon` owns the Paimon provider adapter, typed predicate/trace/split
normalization, Current Revision Account identity resolution, per-plane
availability, and the immutable Account candidate. It may inspect
`PaimonTableScan` only through the accepted typed dependency seam.

`prisena-query` continues to own one physical-plan instance, complete drain,
Plan Artifacts, Plan Projections, terminal DataFusion metrics, Results, and
Arrow summaries. Its execution path must provide a narrow prepared/terminal
boundary so a compiled format contributor can inspect the same plan before and
after execution without rebuilding it. Scan Binding associations enter Plan
Projections as typed native-node attachments, never through label parsing.

`prisena-core` composes the revision-bound Paimon Session, fresh
`SessionContext`, provider adapter, three inventory validations, generic Query
execution, and atomic successful-Run publication. It is the only module which
can attach the sealed Account to the Run, and it publishes the Account,
Results, Arrow summaries, and Run together or none of them. Tauri remains a
serialization façade and the WebView only normalizes and presents the
versioned value.

This is a compiled Paimon-specific composition, not a runtime provider plugin,
universal storage trace, generic structure-node command, or reason to make the
query crate understand Manifest semantics. A later adapter earns its own typed
Run evidence rather than being forced into Paimon's vocabulary.

### Preserve local and contained-remote security boundaries

Local and contained S3-compatible Runs use the same Account schema and identity
semantics. Remote evidence may include the already-safe bounded Remote Read
Summary, but never credentials, URLs, headers, provider errors, bucket names,
object keys, ranges, Version IDs, ETags, service continuations, or raw request
logs. All remote observation remains inside `prisena-core::remote_access` under
the Run's fresh Access Lease and Validated Object Closure.

A Scan Account exposes format-native file names only where the Current Revision
Account already treats them as retained Manifest evidence. Navigation and
identity always use opaque revision-scoped references. Browser Mock values are
marked mock presentation evidence and cannot satisfy native Account acceptance.

## Acceptance

The implementation gate must prove at least:

- `partitioned_buckets` with `region = 'east' AND id = 2` records the exact
  pushed predicate, applicable Manifest/partition/bucket stages, selected
  Split References, and Data File Identity References without exposing paths;
- `pk_mor` distinguishes a primary-key lookup from a non-primary-key predicate
  for which correctness withholds unsafe file skipping, while both return the
  reference logical rows;
- `dynamic_pk` distinguishes retained HASH index presence from a
  planner-reported HASH consultation and from runtime index use whose producer
  reporting is `notReported`; an implemented observer's stable failure instead
  has `unavailable` collection coverage;
- `pk_dv` at an admitted non-empty-DV Revision links a planned deletion-vector
  association to the exact DV Declaration without claiming the range was read
  or applied;
- `schema_evo` records separate stage applicability, producer reporting,
  collection coverage, and outcome for cross-Schema stats pruning of
  `age IS NULL`;
- `orc_append` and `avro_append` retain Paimon metadata-planning evidence while
  file-format runtime pruning keeps its own reporting and collection coverage;
- a self-join creates two Scan Instances with distinct Run-scoped references
  and exact per-instance Target Binding References even when both resolve the
  same current `data` binding; serialization also accepts distinct binding
  references without claiming the multi-binding UI is implemented;
- changing every relevant display string leaves the typed Account unchanged,
  while a build without the typed observation seam produces no Account and
  cannot claim the workflow rather than parsing a fallback;
- exact counter fixtures distinguish a reported zero from `notApplicable`,
  `notReached`, and `notReported`; an unreported counter field is absent;
- deliberately small evidence policies separately exercise `truncated` and
  `notRetained` collection coverage with exact retained/omitted counts, stable
  ordering, and no change to Results;
- Plan Projection truncation and policy non-retention exercise independent link
  coverage without removing the typed Scan Account or changing Raw Plan
  availability;
- an implemented optional observer's stable failure is `unavailable`, while a
  failure that affects Query correctness publishes no Run or Account;
- mutation or disappearance before planning, during planning, and during
  execution exercises the three validation outcomes, provisional-evidence
  discard, and monotonic Live Read Availability;
- planner failure, execution failure, and either validation failure publish no
  new Run or Account and preserve the prior successful Run; no-Snapshot refusal,
  no-predicate scans, zero-result scans, no-Paimon plans, and `notReported`
  stages remain distinct;
- every planned file resolves to exactly one Current Revision Account Data File
  Identity Reference, and missing/ambiguous resolution fails closed; and
- local and remote serialization fixtures preserve the same semantic contract
  while remote output contains no forbidden locator, revision guard, request,
  or credential detail.

The gate also locks the exact dependency revision, DataFusion version, Account
schema, Plan Projection links, Rust/Tauri JSON, `src/api.ts` normalization,
frontend rendering, and browser-mock provenance together. Native local and
contained-remote acceptance remain separate from Browser Mock presentation
evidence.

## Consequences

One Run can explain the exact inputs and metadata decisions which produced its
Paimon scans without rewriting the table's retained Structure. Source Reveal
can navigate from a planned file to the same Revision's Current Revision
Account through a typed identity rather than a path search. Large traces remain
bounded and honest about omitted detail.

The implementation needs a narrow upstream or caller-owned observation seam,
an exact-plan preparation/finalization boundary, and a separate per-Run evidence
policy. Runtime read, format pruning, and index-use lanes remain `notReported`
until their owning readers emit actual observations; a stable failure of an
implemented optional observer is `unavailable`. Metadata planning must not
impersonate either outcome.

The Account is diagnostic evidence, not a performance promise. Its counters do
not prove elapsed time, bytes read, cache effectiveness, task balance, logical
row cardinality, or index benefit. The executed Plan Artifact, Results, Remote
Read Summary, and future reader-native observations remain separate authorities.

## Alternatives considered

### Parse the Paimon scan display string

Rejected. The string is lossy, presentation-oriented, and may be truncated as
part of the Plan Artifact. Parsing it would recreate precisely the invented
evidence boundary ADR-0007 forbids.

### Replan only to obtain `ScanTrace`

Rejected. A second plan is a different metadata read and cannot be called the
one which produced the executed physical plan, even when SQL and source paths
appear unchanged.

### Treat the Open-time unfiltered plan as every Run's plan

Rejected. It is Current Revision Account and admission evidence with no query
predicate. It proves the complete provider-readable inventory, not the subset
one later query planned.

### Infer reads from planned files or missing requests

Rejected. A reader can skip, cache, fail before, or partially consume a planned
file. Absence from an untyped aggregate request ledger is not an identity-bearing
runtime decision either.

### Use File Reference as every scan identity

Rejected. File Reference is a capability-bearing address for an admitted
drillable child. Partitioned, ORC, Avro, inactive, or otherwise non-drillable
identities still need pure evidence identity; overloading the capability would
either lose links or grant unintended access.

### Put scan planning under Paimon Structure routes

Rejected. The same table Revision can produce different scans for different
Run Inputs, and later Runs must not rewrite earlier evidence. The Account belongs
to the immutable Run axis established by ADR-0024 and ADR-0059.
