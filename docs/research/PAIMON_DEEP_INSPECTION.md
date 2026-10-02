# Paimon Deep Inspection specification

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Normative implementation contract. Phase 0 and the Phase 1
  Current Revision implementation are present in the working tree; complete
  workflow acceptance and release acceptance remain pending
- **Decision date:** 2026-08-22
- **Destination:** [Specify Paimon Deep Inspection](https://github.com/prisena/prisena/issues/147)
- **Extends:** [Paimon Table Target specification](PAIMON_TABLE_TARGET.md)
- **Accepted decisions:** [ADR-0059](../decisions-archive/0059-stage-paimon-deep-inspection-by-diagnostic-workflow.md),
  [ADR-0060](../decisions-archive/0060-define-paimon-current-state-and-revision-change-evidence.md),
  [ADR-0061](../decisions-archive/0061-bind-paimon-scan-explanations-to-the-exact-execution-run.md),
  [ADR-0062](../decisions-archive/0062-bound-paimon-physical-detail-by-artifact-family.md),
  [ADR-0063](../decisions-archive/0063-open-each-paimon-history-selection-as-a-new-session.md),
  [ADR-0064](../decisions-archive/0064-bound-deep-paimon-evidence-with-joint-lifecycle-budgets.md),
  [ADR-0065](../decisions-archive/0065-close-the-paimon-query-scan-evidence-ownership-seam.md),
  and [ADR-0066](../decisions-archive/0066-admit-orc-and-avro-structure-through-fixed-scale-gates.md)
- **Evidence:** [pinned capability audit](paimon-deep-inspection-capabilities.md),
  [Paimon diagnostic vocabulary](paimon-diagnostic-surfaces.md),
  [fixture matrix](paimon-deep-inspection-fixture-matrix.md), and
  [capture-cost measurements](paimon-deep-inspection-capture-costs.md)

This document is the implementation handoff and current status record for
Paimon Deep Inspection. It is normative about the product contract, module
interfaces, limits, failure semantics, phases, and acceptance gates. The Phase
0 contracts and Phase 1 Current Revision code are implemented, but this
document is not evidence that their pending native, complete Browser Mock, or
remote release gates have passed. Accepted ADRs remain the decision authority;
this specification integrates them without changing their decisions.

## 1. Status and claim boundary

| State | Permitted claim |
| --- | --- |
| **Confirmed current baseline** | Prisena opens one local or contained S3-compatible Paimon table as a read-only, revision-bound Table Format Target; selects latest `main`; binds one Snapshot and exact Schema; retains the selected Manifest graph, active-file closure, and available active Parquet, ORC, and Avro child structure; exposes Overview, Snapshot, Schema, Manifests, one Manifest's entries, and format-native child routes; and queries the already-pinned table as `data`. |
| **Implemented in the working tree; acceptance pending** | Phase 0 supplies Open Budget V2, Run Evidence V1, Physical Detail V1, Remote Read V2, namespaced retained accounting, transactional optional sections, exact positive/negative remote-closure accounting, closed evidence/capability values, the exhaustive physical capability matrix, generators, and strict frontend decoding. Phase 1 adds one immutable Current Revision Account with occurrence/artifact/entry/identity layers, exact active/inactive/conflict semantics, typed layout/changelog/index/DV/provider evidence, bounded retained values, account/page commands, and Current Revision routes and presentation. Existing Manifest routes are thin projections over that one retained arena. Complete required-size Browser Mock and real native WKWebView acceptance remain pending, so this is an implementation status rather than a release claim. |
| **Deferred phases** | Paimon History Inventory, independently opened historical Revisions, Revision Change Account, an available same-pass Query Scan Account, and Physical Artifact Detail remain unimplemented. Every successful Run now carries the closed Query Scan availability contract, but the current implementation conservatively produces only `notImplemented/samePassObserverUnavailable` for a Paimon-bound Run; this is Phase 0 terminal infrastructure, not the Phase 2B workflow. |
| **Remote implementation status** | The guarded S3-compatible Paimon adapter exists, but remote reading is **implemented, not release accepted**. This specification preserves local/remote semantic parity and defines remote acceptance additions; it does not satisfy or replace the release gates owned by [Connection-based S3-compatible remote reading](../S3_REMOTE_READING.md) and the separate remote-acceptance issue. |
| **Product status** | Prisena remains a local inspection application under development. It is not production-ready and is not an official Apache project. Browser Mock and the navigation prototype are presentation evidence only. |

The application MUST claim a workflow only after its complete native
implementation and acceptance gates pass. A backend type, accepted ADR,
fixture, prototype, or one source kind is insufficient.

## 2. Destination and scope

Paimon Deep Inspection answers four complete read-only diagnostic questions:

1. **Current Revision Account:** What does this Session's immutable Paimon
   Revision contain, and why are its artifacts active, inactive, conflicting,
   admitted, or unavailable?
2. **Revision Change Account:** What format-native state changed between two
   independently admitted Revisions whose same-table, same-branch order is
   proven?
3. **Query Scan Account:** Why did one immutable successful Execution Run push,
   retain, or prune particular Paimon partitions, buckets, manifests, files,
   and splits, and what later read or index behavior was actually observed?
4. **Physical Artifact Inspection:** What format-native structure or bounded
   payload evidence exists inside an admitted data, changelog, deletion,
   index, sidecar, or dedicated-column artifact?

The four workflows use three related planes—Evidence, Explanation, and
Physical Detail—but those planes are not a truth ladder. Persisted metadata,
decoder output, planner decisions, observed execution, logical rows, and
physical payloads retain distinct provenance and cannot be promoted into one
another.

### 2.1 In scope

- one read-only, revision-bound Paimon Table Format Target per Inspection
  Session;
- latest-branch, exact-Snapshot, and tag selection from a complete retained
  History Inventory, each producing a new Session;
- zero-source-I/O Current Revision, History, Revision Change, and retained
  physical-structure projection;
- Run-owned same-pass scan explanation for every actual Paimon scan in one
  successful Run;
- format-native Parquet, ORC, Avro, changelog, DV, HASH, file-index-container,
  `.blob`, and explicitly terminal index/dedicated-family capability outcomes;
- bounded family-specific Live Source Reads for admitted physical detail;
- equivalent semantic DTOs for local and contained S3-compatible sources, with
  source-specific provenance and cost evidence; and
- deterministic fixtures, generated scale corpora, and local/native/remote
  acceptance.

### 2.2 Out of scope

- catalogs or catalog authority, including Hive, JDBC, and REST catalogs;
- DDL, DML, compaction, snapshot expiration, repair, metadata mutation, index
  building, vector/full-text/Hybrid Search, or any administration workflow;
- lazy history or structure reads after Session publication;
- general Comparison, cross-branch evolution, synchronized Tabs, or inferred
  relationships between independently reopened Sessions;
- loose-file directory datasets, standalone ORC/Avro/Blob/Vortex Targets, or
  other table formats;
- a runtime format/plugin registry, universal structure tree, universal
  storage interface, generic artifact reader, or arbitrary byte/range command;
- Paimon-owned S3 FileIO, a second signer, ambient credential chains, raw S3
  registration in DataFusion, or widening the Validated Object Closure;
- completing remote-release acceptance, Apple signing, notarization,
  packaging, persistence, or production-readiness work.

## 3. Non-negotiable invariants

1. Every Session binds once to one Target Revision; navigation never rebinds it.
2. A successful Open publishes one complete admitted Open-time Structure
   Snapshot and its Retained Account atomically. Structure routes perform zero
   post-publication source I/O.
3. Required Revision roots, graph coherence, containment, required closure,
   parser safety, and required capacity fail closed. Optional detail cannot
   prevent an otherwise coherent Open.
4. Whole-table correctness failures disable Query while already admitted
   structure remains inspectable where the existing outcome layering permits.
5. File names, paths, object keys, offsets, byte ranges, display labels,
   ordinals, and raw Plan text never substitute for typed opaque identities.
6. Local and remote adapters implement the same format-owned semantics without
   fabricating cost or revision evidence the source did not produce.
7. Paimon's pinned provider remains the only authority for whole-table logical
   rows. Physical File Rows and Physical Changelog Rows are never table rows.
8. Evidence is explanation-first and bounded. Raw or decoder-native authority
   remains available through bounded projections, never an unstructured dump.
9. A Query Scan Account comes only from the same real provider invocation and
   exact physical plan that executed. Display parsing and replanning are
   forbidden.
10. No implementation phase may silently drop one of the four destination
    workflows or overclaim a partially implemented one.

## 4. Evidence, provenance, capability, and availability

### 4.1 Provenance

Every evidence value MUST name its provenance class, producer/version,
coverage, and supporting typed references:

| Provenance | Authority |
| --- | --- |
| `sourceArtifact` | Exact selected Snapshot or Schema JSON retained from the bound Revision. It is what that artifact states, not a content digest or byte snapshot. |
| `decoderNative` | Values decoded from Manifest Lists, Manifests, Index Manifests, BinaryRows, statistics, or physical formats by the exact pinned dependency or named Prisena-owned pinned-format decoder. |
| `accountDerived` | Membership, typed partition/layout projections, aggregates, Revision differences, and other results computed solely from retained evidence under a versioned algorithm. |
| `providerDerived` | The exact pinned provider's unfiltered inventory or one exact Run's same-pass planning evidence. It is not persisted-artifact authority or execution telemetry. |
| `observedRead` | Evidence emitted by the exact reader or guarded transport while the exact Run or Live operation executes. It claims only what the producer actually observed. |

Source raw text and decoder-native values remain distinct. Decoder-native JSON
from Avro is not raw Avro. Remote DTOs MUST NOT expose credentials, endpoints,
URLs, headers, bucket names, object keys, Version IDs, ETags, ranges,
continuations, request logs, or raw provider errors.

### 4.2 Capability versus runtime availability

Build capability is exhaustive and independent from instance availability:

```text
PhysicalArtifactCapability {
  family,
  surface: semantic | retainedStructure | liveDetail | physicalPreview | artifactQuery,
  support: implemented | notImplemented,
  basis: pinnedDependency
       | prisenaOwnedPinnedFormat
       | dependencyFeatureDisabled
       | newerUpstreamVocabulary,
  reason: null | CapabilityReason,
  dependencyRevision
}

CapabilityReason =
    surfaceNotApplicable
  | wholeTableQueryOnly
  | productCut
  | decoderAndFixtureMissing
  | familyAdmissionGateNotPassed
  | dependencyFeatureDisabled
  | newerUpstreamVocabulary
  | unclassifiedExtraFile
```

`implemented` requires a null reason and a passed family/surface gate.
`notImplemented` requires one typed reason. Genuine absence is an absent node
or empty complete collection, never a support state.

Open-retained subjects continue to use Structure Availability. A Live detail
operation returns `available`, `unavailable { code, reason }`, or
`notImplemented { basis, reason }`. `notRetained` belongs only to Open or
Run-retention policy; invalid Session/reference/ordinal input is a request
error. Confirmed drift changes only monotonic Live Read Availability and never
rewrites retained Structure Availability.

### 4.3 Coverage axes

Required Open collections are complete or terminal and are never
cap-truncated. Optional Query Scan collections may use:

```text
complete | truncated | unavailable | notRetained
```

with policy version and exact `examined`, `retained`, `omitted`, and `limit`
only when the producer reported those populations. Stage applicability
(`applied | notApplicable | notReached`), producer reporting
(`reported | notReported`), and collection coverage are orthogonal. A reported
zero is real; an unreported or inapplicable counter has no value field.

Every successful Run always carries one exhaustive Query Scan Account
availability value:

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

`noPaimonScan` requires exact typed proof from the final plan. A Paimon-bound
Run at the current dependency pin is `notImplemented`, never an inferred zero.
Only `available` owns a native lease and Account. Producer `notReported` and an
optional observer's stable `unavailable` remain inside that available Account.
A failed or canceled query has no successful Run and therefore no availability
value.

## 5. Diagnostic workflows

### 5.1 Current Revision Account

Every published Paimon Session owns one zero-source-I/O Current Revision
Account rooted in that Session's branch, Snapshot, and exact Schema. Its
status-bearing sections are Revision roots, Manifest ledger, Paimon
Active-file Account, layout, changelog, index, DV declarations, and provider-
inventory cross-check.

The account MUST preserve these layers separately:

```text
Snapshot
  -> declaring Manifest List and role
  -> Manifest Occurrence Reference
  -> shared Paimon Manifest Artifact
  -> Paimon Manifest Entry Occurrence
  -> Paimon Data File Identity
  -> Paimon Data File Identity Reference
  -> optional File Reference or Paimon Artifact Reference
```

Only admitted base/delta occurrences participate in ordinary membership. At
the exact pinned revision, collect the complete DELETE identity set, then keep
distinct ADD identities absent from it. Each identity is `active`, `inactive`,
or intrinsic `conflict`. Any normalized non-identity `DataFileMeta` difference
for one native identity is conflict; there is no first/last/provider-wins
reconciliation and no one-to-one ADD/DELETE causal pairing.

Provider inventory independently reports `agrees`, `disagrees`, or
`unavailable`; it never changes Manifest-derived membership. Query is disabled
when the provider plan cannot resolve the exact complete admitted identity
set and read closure.

Partition Identity combines selected-Schema field IDs/types with exact raw
BinaryRow authority and an optional typed projection. Bucket Coordinate adds
bucket mode, actual bucket ID, and file-written total bucket count. Aggregates
count each unique active identity once and retain physical units; no physical
count is a logical row count or compaction-health diagnosis.

Changelog, Index, and DV declarations remain separate accounts. Index presence
is not index use. DV cardinality is physical positions, not keys or logical
deletes. Complete values stay single-owned in the native arena and are reached
through bounded Retained Value windows.

### 5.2 Paimon History Inventory and historical Open

History is an optional, root-only, complete-or-terminal section of the source
Session's Open-time Structure Snapshot. It contains:

- canonical `main` unioned with retained branch names;
- complete Snapshot roots through one fixed selected-branch head;
- complete Schema roots through one fixed upper bound; and
- the exact retained tag-name set, each linked to its observed Snapshot and
  Schema.

Each collection uses initial list/read/final list/root revalidation. Any set,
count, root, or witness change discards the whole staged collection and all of
its selectors. Routes project retained history with zero source I/O.

History Selector References are opaque and scoped to source Session, History
Inventory Identity/generation, Target Revision, policy version, and collection.
V1 selectors are `latestBranch`, `exactSnapshot`, and `tag`. The WebView never
supplies selector text or a source locator.

Every selection—even an equal Revision—starts a normal Open Attempt and
publishes a new independent Session/File Tab. Selection is branch-first,
followed by exact time travel, `has_resolved_travel_snapshot()`, and exact
Snapshot/Schema equality. There is no fallback to head, `main`, another tag,
or latest Schema.

For tag selection, an exactly equal present ordinary Snapshot is the Revision
root; later tag deletion does not affect its Live Read Availability. If the
ordinary Snapshot is absent because history expired, the exact stable tag file
is the Revision root and that absence is frozen; later tag drift invalidates
Live reads. Presence/equality races or disagreement fail Open.

The new Session copies only SQL draft text and a post-publication typed Route
Carryover Resolution. Runs, Preview, Page Detail, Physical entries, cursors,
live state, layout, and all opaque references never cross. Deep Revision-
scoped routes fall back to the nearest validated ancestor.

### 5.3 Revision Change Account

A Revision Change Account is a pure zero-source-I/O derivation between two
independently admitted Current Revision Accounts. It is legal only when a
Paimon Ordered Revision Relationship proves same target authority, same branch,
both exact Snapshot records in one retained History Inventory, and independent
successful admission of the selected Revision.

It may compare Snapshot fields; fields aligned by stable field ID; Manifest
occurrence multisets; exact full Data File Identities; compatible partition,
bucket, layout, and typed-stat facts; physical changelog evidence; and exact
Index/DV declaration multisets. Opaque references and source ordinals never
align Revisions.

It MUST NOT claim logical row history, exact compaction lineage, ADD/DELETE
pairing, DV keys/positions, index use, runtime pruning, post-Open latest state,
or byte equality. Cross-branch and independently reopened pairs require future
Comparison and cannot form this Account.

### 5.4 Query Scan Account

Every successful Run carries the exhaustive availability in section 4.3. Only
an `available` Run whose final exact physical plan contains Paimon scans owns
one immutable aggregate Query Scan Account behind its lease. Every actual scan
in that Account is a distinct Paimon Scan Instance bound to its exact Run Target
Binding Reference; self-joins remain separate. `noPaimonScan`,
`notImplemented`, and `notRetained` own no Account.

Each Scan Instance keeps five evidence planes distinct: Plan Artifact, Pushed
Scan Input, Metadata Planning Evidence, Observed Read Evidence, and Runtime
Pruning/Index Evidence. The same real provider invocation MUST supply pushed
projection/filter/typed predicate/residual/limit, planner-native trace,
DataSplits, and identity-bearing decisions. Planned files are not observed
reads and index presence is not use.

Every planned artifact links to the Current Revision Account through typed
Manifest, Entry, Data File Identity, Partition, Bucket, Split, and DV
references. Missing or ambiguous full identity resolution is a Query
correctness failure and publishes no Run. Plan Projection links have their own
coverage and never arise by parsing Raw Plan text.

For every distinct Paimon Target Binding, core validates the complete provider
inventory before planning, after physical planning, and after execution. Only
three `applied`/`reported`/`matched` validation results allow the successful
Run, Results, Arrow summaries, Account, and allowed observations to publish
together. Failure publishes none and preserves the prior successful Run.

The exact dependency pin currently hides query-specific typed trace, inputs,
and identity decisions. The only accepted implementation path is a public
upstream `paimon-datafusion` same-pass typed observer, followed by normal review
and a joint immutable `paimon` / `paimon-datafusion` pin. There is no local
fork, patch, vendor, private-field, parser, wrapper-replan, or caller-owned
fallback. Until that future pin lands, a successful Paimon-bound Run reports
`notImplemented/samePassObserverUnavailable`.

An available Account is provisionally process-admitted behind one native
Paimon Run Evidence Lease. It becomes projectable only after the newly inserted
Run Tab claims that exact lease within the fixed 30-second monotonic interval.
The Run Tab is its sole frontend owner; the Session's Latest Run remains lease-
free. Release, final Session teardown, or Window teardown returns its process
charge exactly once.

### 5.5 Physical Artifact Inspection

Physical structure is retained at Open only when the complete family arena and
its scale gate are implemented. Payload positions, values, samples, and rows
remain explicit, replaceable, bounded Live Source Reads unless already retained
as native evidence. Optional inspector failure does not block a coherent Open
or correct whole-table Query.

An active ordinary data-file identity uses File Reference. Admitted changelog,
index, sidecar, DV, and other non-active-data physical subjects use Paimon
Artifact Reference. Neither namespace exposes paths, keys, offsets, lengths,
codecs, or ranges. Every operation has a closed family-specific response; no
generic byte interface exists. Active ORC and Avro ordinary data files remain
File-Reference subjects and never gain an Artifact Reference; nested Parquet
continues through the existing Parquet command family.

## 6. Artifact families and module ownership

The capability matrices in [ADR-0062](../decisions-archive/0062-bound-paimon-physical-detail-by-artifact-family.md)
are normative. The tables below describe the target after each cell's gate
passes; they are not a statement about the current working tree.

Legend: `I/pin` is implemented from the pinned dependency, `I/owned` is
implemented by a Prisena-owned decoder for the pinned format, and `N/<basis>/<reason>`
is a typed `notImplemented` outcome.

ORC and Avro each activate their `retainedStructure`, `liveDetail`, and
`physicalPreview` cells as one indivisible three-cell bundle only after that
family passes ADR-0066's fixed 1,000/10,000/100,000 production-representation,
parser-safety, local, and deterministic contained-remote matrix. Before a
decoder or reference fixture exists, the three cells report
`N/owned/decoderAndFixtureMissing`. Once both exist while the gate is pending or
failed, they report `N/owned/familyAdmissionGateNotPassed`; product Open and
Live paths do not run the inspector decoder. Passing the already-fixed gate
activates the bundle automatically. Failure changes the implementation, not
the thresholds, and requires no later policy decision.

| Artifact family | Semantic | Retained structure | Live detail | Physical Preview | Artifact Query | Owner |
| --- | --- | --- | --- | --- | --- | --- |
| Active Parquet data | `I/pin` | `I/pin` | `I/pin` | `I/pin` | `N/pin/wholeTableQueryOnly` | `prisena-parquet` plus Paimon role |
| ORC data | `I/pin` | `I/owned` | `I/owned` | `I/owned` | `N/pin/wholeTableQueryOnly` | `prisena-orc` plus Paimon role |
| Avro data | `I/pin` | `I/owned` | `I/owned` | `I/owned` | `N/pin/wholeTableQueryOnly` | `prisena-avro` plus Paimon role |
| Parquet changelog | `I/pin` | `I/pin` | `I/pin` | `I/pin` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` + `prisena-parquet` |
| ORC changelog | `I/pin` | `I/owned` | `I/owned` | `I/owned` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` + `prisena-orc` |
| Avro changelog | `I/pin` | `I/owned` | `I/owned` | `I/owned` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` + `prisena-avro` |
| Index Manifest occurrence | `I/pin` | `I/pin` | `N/pin/surfaceNotApplicable` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| DV range/payload | `I/pin` | `N/pin/surfaceNotApplicable` | `I/owned` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| Dynamic HASH payload | `I/pin` | `N/pin/surfaceNotApplicable` | `I/owned` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| Embedded/external file-index container | `I/pin` | `I/owned` | `I/owned` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| File-index family payload | `I/pin` | `N/pin/productCut` | `N/pin/decoderAndFixtureMissing` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| Dedicated `.blob` | `I/pin` | `I/owned` | `I/owned` | `I/owned` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |
| Dedicated `.vector.vortex` | `I/pin` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | future `prisena-vortex` |
| Unclassified `extra_file` | `I/pin` | `N/pin/unclassifiedExtraFile` | `N/pin/unclassifiedExtraFile` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` | `prisena-paimon` |

The index-family matrix is independently exhaustive:

| Index family | Semantic | Retained structure | Live detail | Preview | Query |
| --- | --- | --- | --- | --- | --- |
| Primary-key dynamic HASH | `I/pin` | `N/pin/surfaceNotApplicable` | `I/owned` | `N/pin/surfaceNotApplicable` | `N/pin/wholeTableQueryOnly` |
| Primary-key vector | `I/pin` | `N/pin/decoderAndFixtureMissing` | `N/pin/productCut` | `N/pin/surfaceNotApplicable` | `N/pin/productCut` |
| Primary-key full-text | `I/pin` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` |
| Sorted Global BTree | `I/pin` | `N/pin/decoderAndFixtureMissing` | `N/pin/decoderAndFixtureMissing` | `N/pin/surfaceNotApplicable` | `N/pin/productCut` |
| Sorted Global Bitmap | `I/pin` | `N/pin/decoderAndFixtureMissing` | `N/pin/decoderAndFixtureMissing` | `N/pin/surfaceNotApplicable` | `N/pin/productCut` |
| Global vector Lumina | `I/pin` | `N/pin/decoderAndFixtureMissing` | `N/pin/productCut` | `N/pin/surfaceNotApplicable` | `N/pin/productCut` |
| Global vector IVF / `vindex` | `I/pin` | `N/pin/decoderAndFixtureMissing` | `N/pin/productCut` | `N/pin/surfaceNotApplicable` | `N/pin/productCut` |
| Global full-text | `I/pin` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` | `N/dependencyFeatureDisabled/dependencyFeatureDisabled` |
| Global Multivalue | `N/newerUpstreamVocabulary/newerUpstreamVocabulary` | `N/newerUpstreamVocabulary/newerUpstreamVocabulary` | `N/newerUpstreamVocabulary/newerUpstreamVocabulary` | `N/newerUpstreamVocabulary/newerUpstreamVocabulary` | `N/newerUpstreamVocabulary/newerUpstreamVocabulary` |

Only full-text and Vortex use `dependencyFeatureDisabled` at the exact pin.
Vector, `vindex`, Lumina, and Hybrid/build surfaces are default-compiled but
deliberately not invoked. Multivalue remains newer-upstream vocabulary. A raw
index type string may be retained without granting a typed family capability.

### 6.1 Leaf modules

- `prisena-parquet` keeps its existing complete Footer/Row Group/Column
  Chunk/Page arena, Physical File Rows Preview, explicit Page Introspect, and
  Parquet-only standalone child action.
- `prisena-orc`, when its gate passes, owns file/type/Stripe/stream/encoding/
  statistic/index/Bloom structure and bounded physical-row/detail operations.
- `prisena-avro`, when its gate passes, owns OCF magic, writer Schema,
  metadata, codec, sync evidence, complete block inventory, and bounded block
  detail/physical rows. Its inspection adapter is range-aware; it does not
  reuse the pinned provider's private whole-file query reader.
- `prisena-paimon` composes leaf arenas and owns all Paimon ancestry and
  semantics. Focused private modules inside it own DV, HASH, file-index-
  container, and `.blob` decoding because those formats have no second
  non-Paimon meaning.
- A future `prisena-vortex` is permitted only after a separate dependency-
  policy decision and accepted fixture. Merely inspecting Vortex MUST NOT
  enable vector search or index builders.

Physical leaf modules do not call one another. `prisena-paimon` is the only
composer. Similar local/random-read implementation shapes may duplicate a few
lines; they MUST NOT be factored into a public universal format, storage, or
byte interface.

### 6.2 Family depth

- ORC Open retains complete structure metadata, not data streams, complete
  postings, or Bloom bitsets. Stripe/column/stream detail is explicit Live
  work.
- Avro Open retains complete framing/block inventory, not decompressed records.
  A block detail request may return a bounded stored sample and decoded records.
- Changelog uses the selected physical leaf, but Paimon labels rows Physical
  Changelog Rows and retains producer/list/occurrence provenance. Absence is
  never “no logical change.”
- DV Open retains declarations only. Detail returns verified format/checksum
  evidence, declared/decoded cardinality agreement, and paged physical row
  positions. Positions are not keys or logical deleted rows.
- HASH Open retains shard declarations only. Detail returns signed big-endian
  `i32` hashes in stable order. Hashes are not keys, a universal routing map, or
  proof of Query use.
- File-index container Open retains version/header/columns/families/extents.
  The first slice stops at the envelope; individual payload families remain
  terminal until separately accepted. The shell never receives an offset or
  length as request authority.
- `.blob` structure retains footer/index/row-position coverage. Detail exposes
  bounded Dedicated Column Values and preserves null/placeholder distinctions;
  those values are not independent rows.

Manifest Lists, Manifests, and the Index Manifest remain Paimon-native semantic
artifacts even though their container is Avro. They do not gain a second OCF
route or extra source read.

## 7. Module interfaces and transport

The existing Session seam remains the external deep module. Format-native
interfaces stay small and typed; `prisena-core` composes them, `src-tauri`
serializes them, and presentation renders them without inventing evidence.

### 7.1 Ownership

| Module | Planned responsibility |
| --- | --- |
| `prisena-model` | Only pure format-neutral policy/validation, checked resource vectors, applicability/reporting, coverage, capability, and terminal-capacity values needed by multiple modules; no Paimon DTO, arena, reference constructor, Session/Run lease, cursor, contributor, registry, or I/O. |
| `prisena-capture` | Reservation, rollback, deadlines, bounded work/open-subject scheduling, cancellation/drain, namespaced Paimon audit axes, and independent seal; no format routes. |
| `prisena-paimon` | Every Paimon arena, arena-scoped reference and DTO, Current Revision/History/Query Scan derivation, borrowed root/page projection, selector validation, upstream-observer normalization, `PaimonQueryScanContributor`, physical-family composition, native decoders, and exact retained audit. |
| `prisena-orc` / `prisena-avro` | Deep format-native structure and Live-detail implementations behind narrow local and caller-supplied guarded-read entry points. |
| `prisena-query` | The small generic exact-plan contributor interface, consuming prepare/drain/seal type states, the one physical-plan `Arc`, Plan Artifacts/Projections, full drain, metrics, Results, and Arrow summaries; no Paimon dependency, type, arena, reference, or Manifest semantics. |
| `prisena-core` | Window-owned Session/Open lookup, policy freezing, local/remote composition, new-Session history Open, lifecycle-composition references, Ordered Revision Relationship registry, Paimon Run Evidence Lease registry, three Run validations, process admission, and atomic Session/lease/detail publication; no Paimon collection projection logic or generic Run registry. |
| `src-tauri` | Explicit command façade and invoking-Window derivation only. |
| `src/api/` | Treat native payloads as `unknown`, validate every discriminant/reference/limit relation, and assign `native` or explicit `browserMock` provenance. |
| Workspace / File / Run Tab frontend state | Workspace registry owns cross-Session Ordered Revision Relationships; each File Tab owns its route-local physical-detail committed/pending/error state; each Run Tab's immutable QueryResult is the sole lease-reference source while separate Tab state owns only lifecycle and Account root/page request state. `PaimonInspectorData` owns none of these. |
| `src/components/paimon/` | Render composed projections through the typed File/Run-owned Evidence Spine; never replay membership, parse raw text, infer identities, or own evidence. |

The dependency direction for Query Scan is exactly
`prisena-query <- prisena-paimon <- prisena-core`. Query defines the interface,
Paimon implements it, and core composes both. A reverse edge, local provider
wrapper which replans, runtime plugin, or Paimon arena passed through model is
forbidden.

### 7.2 Opaque native identities

Rust uses distinct private newtypes and serialization namespaces for at least:

```rust
PaimonDataFileIdentityReference
PaimonArtifactReference
PaimonManifestEntryReference
PaimonIndexEntryReference
DeletionVectorDeclarationReference
PaimonPartitionReference
PaimonBucketCoordinateReference
HistoryInventoryIdentity
HistorySelectorReference
OrderedRevisionRelationshipReference
PaimonRunEvidenceLeaseReference
PaimonScanInstanceReference
PaimonSplitReference
PhysicalDetailCursor
RetainedValueReference
FileReference
```

Every reference is opaque, process-local, and scoped to its exact owner
(Session/Revision, Inventory generation, Run, or detail request). Resolvers
MUST reject cross-namespace values before source dispatch. Reopening equal
evidence mints new references. No reference serializes a path, object key,
offset, length, codec, or source revision guard.

`prisena-paimon` privately constructs and resolves every arena-scoped reference
in the list except lifecycle composition. `prisena-core` alone constructs and
resolves Ordered Revision Relationship and Paimon Run Evidence Lease references
inside their Window registries. Physical leaf modules keep structural
references internal, and core selectively re-exports only shell-facing types;
re-export never transfers constructor or registry ownership.

### 7.3 Format module interfaces

Exact Rust spelling may follow repository conventions, but the public
responsibility shape is fixed:

```rust
impl PaimonSession {
    fn current_revision_root(&self) -> PaimonCurrentRevisionRoot;
    fn current_account_page(
        &self,
        request: PaimonAccountPageRequest,
    ) -> Result<PaimonAccountPage, ProjectionError>;
    fn history_page(
        &self,
        request: PaimonHistoryPageRequest,
    ) -> Result<PaimonHistoryPage, ProjectionError>;
    fn physical_structure_page(
        &self,
        request: PaimonPhysicalStructurePageRequest,
    ) -> Result<PaimonPhysicalStructurePage, ProjectionError>;
}

impl QueryScanAccountArena {
    fn root_projection(&self) -> PaimonQueryScanAccountRoot;
    fn page(
        &self,
        request: PaimonScanAccountPageRequest,
    ) -> Result<PaimonScanAccountPage, ProjectionError>;
}

impl Workbench {
    async fn open_paimon_revision(
        &self,
        source_session: SessionId,
        selector: HistorySelectorReference,
        route: Option<RouteCarryoverCandidate>,
        open_request: OpenRequestId,
    ) -> Result<PaimonRevisionOpenResponse, OpenFailure>;

    fn revision_change_page(
        &self,
        relationship: OrderedRevisionRelationshipReference,
        request: PaimonRevisionChangePageRequest,
    ) -> Result<PaimonRevisionChangePage, ProjectionError>;

    fn query_scan_account_page(
        &self,
        session: SessionId,
        run: RunId,
        lease: PaimonRunEvidenceLeaseReference,
        request: PaimonScanAccountPageRequest,
    ) -> Result<PaimonScanAccountPage, ProjectionError>;

    async fn inspect_paimon_artifact(
        &self,
        request: PaimonPhysicalDetailRequest,
    ) -> Result<PaimonPhysicalDetailResult, SessionCommandError>;
}

enum PaimonPhysicalSubject {
    DataFile(FileReference),
    Artifact(PaimonArtifactReference),
}

struct PaimonPhysicalDetailRequest {
    session: SessionId,
    subject: PaimonPhysicalSubject,
    family: PhysicalArtifactFamily,
    request: PaimonFamilyDetailRequest,
    cursor: Option<PhysicalDetailCursor>,
    request_id: RequestId,
}
```

The request/page unions are Paimon-specific closed unions, not a universal
Structure Node interface. Each variant carries only opaque references,
structural ordinals, offsets into a retained collection, bounded item limits,
or an opaque family cursor. Their results are family-specific tagged DTOs.

Root operations return fixed-size bounded owned projections. Page operations
borrow the immutable arena under its owning Session or claimed lease and return
at most 500 owned items. No command returns, clones, or serializes an arena.
Only `prisena-paimon` knows native order, reference resolution, plane fields,
applicability/reporting, and coverage. Core resolves lifecycle ownership and
holds the projection guard; it does not assemble a Paimon DTO.

Physical detail performs three checks before source dispatch: the subject must
resolve in the submitted reference namespace; its retained subject must declare
the submitted physical family; and the closed family request variant must match
that resolved family. Any mismatch is a request error and reads nothing. Active
ordinary ORC/Avro data files use `DataFile(FileReference)` and never mint a
Paimon Artifact Reference merely because their format is non-Parquet. Changelog,
index, DV, sidecar, and other non-active-data subjects use
`Artifact(PaimonArtifactReference)`. Nested Parquet remains exclusively on the
existing Parquet commands.

Query execution is one consuming type-state transaction:

```rust
trait ExactPlanContributor: Send {
    type Prepared: Send; // not Clone or serializable
    type Sealed: Send;   // native and unpublished

    fn prepare(
        self,
        plan: ExactPhysicalPlanRef<'_>,
    ) -> Result<Self::Prepared, ContributorFailure>;

    fn seal_after_drain(
        prepared: Self::Prepared,
        plan: ExactPhysicalPlanRef<'_>,
    ) -> Result<Self::Sealed, ContributorFailure>;
}

prepare_datafusion_run(..., contributor) -> PreparedExecution<C>;
PreparedExecution<C>::drain(self)       -> DrainedExecution<C>;
DrainedExecution<C>::seal(self)         -> SealedExecution<C::Sealed>;
```

The exact physical-plan `Arc` stays inside these opaque `prisena-query` states
and is the same instance used for planned Plan Artifact, contributor traversal,
execution, full drain, terminal metrics, executed Artifact, and contributor
seal. Core performs before-plan validation, prepares, performs after-plan
validation, drains and seals, performs after-execution validation, then
process-admits and atomically publishes—or drops everything. Every transition
consumes its predecessor; none clones, retries, replans, refetches, or exposes
the plan to core. `prisena-paimon` supplies the private
`PaimonQueryScanContributor` implementation over the future public upstream
observer.

Core adds one Window-owned **Paimon Run Evidence Lease registry**, never a
generic Run registry. An available entry contains only its opaque lease
reference, exact Session/Run binding, immutable Paimon Account arena, exact Run
Evidence Retained Account, and one RAII process-pool admission token. It stores
no QueryResult, SQL, Results, Arrow batches, Plan Artifacts, Latest Run, or Run
history.

Insertion is provisional for a fixed 30-second monotonic claim interval. The
only state transitions are `provisional -> claimed -> released` or
`provisional -> released`. A scheduled exact-reference/generation cleanup and
lazy sweep both reclaim an unchanged expired provisional entry. Claim, release,
deadline, Session teardown, and Window teardown race under the same lock and
return the process charge exactly once. Root/page projection requires
`claimed`, holds an operation guard through borrowed projection, and refuses
new work after release begins. A claimed lease is released only by explicit
release or Session, Window, or process teardown; its former claim deadline has
no effect.

### 7.4 Tauri command cut

Keep existing Paimon commands and add only these Paimon-specific façades:

| Command | Input | Output and contract |
| --- | --- | --- |
| `get_paimon_current_revision_account` | `sessionId` | Root account, section statuses, provenance, capability inventory, and bounded collection summaries; zero source I/O. |
| `get_paimon_account_page` | `sessionId`, closed typed page request | One bounded Current Revision collection page; limit defaults to 100 and caps at 500. |
| `get_paimon_history_page` | `sessionId`, closed collection kind, offset, limit | One retained branch/Snapshot/Schema/tag page or exact terminal section; zero source I/O. |
| `open_paimon_revision` | source `sessionId`, opaque `historySelectorReference`, `openRequestId`, optional typed `routeCarryoverCandidate` | Normal new `FileOverview`, Route Carryover Resolution, selection provenance, and optional Ordered Revision Relationship Reference. It reuses ordinary Open progress/cancellation. |
| `get_paimon_revision_change_page` | opaque relationship reference, typed section, offset, limit | Pure bounded derivation over both retained Current Revision Accounts; no source I/O. |
| `claim_paimon_run_evidence` | exact `sessionId`, `runId`, `paimonRunEvidenceLeaseReference` | `claimed | alreadyClaimed | expired`; atomically transfers a matching provisional lease to the Run Tab without adding authority or another charge. |
| `release_paimon_run_evidence` | exact `sessionId`, `runId`, `paimonRunEvidenceLeaseReference` | Idempotent success after preventing new projections and waiting for admitted bounded projection. A mismatched active binding fails closed; an absent well-formed reference reveals nothing and is a no-op. |
| `get_paimon_query_scan_account` | owning `sessionId`, `runId`, claimed `paimonRunEvidenceLeaseReference` | Fixed-size bounded root projection. Provisional returns `leaseNotClaimed`; released/expired is stale. It never falls back to current Session state. |
| `get_paimon_query_scan_page` | owning `sessionId`, `runId`, claimed lease, `scanReference`, typed plane/collection, offset, limit | Bounded Run-owned collection with exact coverage; no replanning or arena cloning. |
| `get_paimon_physical_structure_page` | `sessionId`, File/Paimon Artifact Reference, closed ORC/Avro/Paimon-native family route request | Bounded retained structure with zero source I/O. It excludes Parquet; existing Parquet commands remain the only Parquet implementation. |
| `get_paimon_physical_artifact_detail` | `sessionId`, closed subject union of `{ dataFile: FileReference }` or `{ artifact: PaimonArtifactReference }`, resolved family, matching closed family request, optional opaque cursor, `requestId` | One bounded replaceable Live result after namespace + retained-family + request-variant validation; no caller locator/range. |
| `preview_paimon_artifact_rows` | `sessionId`, Paimon Artifact Reference, offset/cursor, limit | Physical Changelog Rows for row-shaped changelog children. Ordinary data files continue through the expanded existing `preview_paimon_file_rows`. |

`QueryResult` always carries the four-state
`queryScanAccountAvailability`. Only `available` contains a
`paimonRunEvidenceLeaseReference` and fixed `claimDeadlineMillis: 30_000`. Large
Account collections remain native and paged; they are not embedded in the Run
payload. There is no `close_execution_run` façade. Only available leases use
the claim/release commands; final Run-Tab close uses Session teardown when it
is also that Session's final Tab.

Nested Parquet data and changelog subjects continue through the existing Row
Group, Column Chunk, Page, Page Detail, and Preview commands. Those commands
gain only a closed typed Paimon Parquet-subject reference variant where needed;
no Paimon physical-structure command duplicates their IPC or implementation.

All successful fields serialize camelCase. The façade derives the Workbench
from the invoking WebviewWindow and accepts no Window identity. Any command or
DTO change MUST update Rust serialization fixtures, `src/api/` normalization,
`src/types.ts`, browser fixtures, reducers, components, and this document in
one cut.

### 7.5 TypeScript contract shape

The frontend extends the existing discriminated Paimon shapes rather than
widening them with optional cross-format fields:

```ts
type PaimonTableRoute =
  | { page: "overview" }
  | { page: "snapshot" }
  | { page: "schema" }
  | { page: "current-revision" }
  | { page: "manifests" }
  | { page: "manifest"; manifestOccurrenceReference: string }
  | { page: "manifest-entry"; manifestEntryReference: string }
  | {
      page: "data-file";
      dataFileIdentityReference: string;
      fileReference: string | null;
      within: PaimonNestedPhysicalRoute | null;
    }
  | { page: "history"; collection?: "branches" | "snapshots" | "schemas" | "tags" }
  | { page: "revision-change"; relationshipReference: string }
  | { page: "layout"; partitionReference?: string; bucketReference?: string }
  | { page: "changelog"; manifestEntryReference?: string }
  | { page: "index"; indexEntryReference?: string }
  | { page: "deletion-vector"; declarationReference: string }
  | {
      page: "physical-artifact";
      subject: PaimonPhysicalSubject;
      family: PhysicalArtifactFamily;
      within: PaimonNestedPhysicalRoute;
    };

type PaimonPhysicalSubject =
  | { dataFile: string /* FileReference */ }
  | { artifact: string /* PaimonArtifactReference */ };

type PaimonNestedPhysicalRoute =
  | { kind: "parquet"; route: ParquetFileRoute }
  | PaimonNonParquetPhysicalRoute;

type PaimonNonParquetPhysicalRoute =
  | { kind: "orc"; page: "overview" }
  | { kind: "orc"; page: "stripe"; stripe: number }
  | { kind: "orc"; page: "stream"; stripe: number; stream: number }
  | { kind: "avro"; page: "overview" }
  | { kind: "avro"; page: "block"; block: number }
  | { kind: "deletionVector"; page: "overview" | "positions" }
  | { kind: "dynamicHash"; page: "overview" | "values" }
  | { kind: "fileIndexContainer"; page: "overview" | "entry"; entry?: number }
  | { kind: "blob"; page: "overview" | "values" };

type RunRoutePage =
  | "summary"
  | "plans"
  | "query-scan-account"
  | "results"
  | "arrow";

interface PaimonInspectorData {
  targetKind: "paimonTable";
  overview: PaimonTableOverview | null;
  sessionProjection: PaimonSessionProjection;
  // Existing Manifest, nested leaf, Preview, Page Detail, and lease-free
  // Latest Run summary fields remain composed here; ownership stays native
  // Session or the owning Tab/Workspace state named below.
}

interface PaimonSessionProjection {
  currentRevision: PaimonCurrentRevisionRoot | null;
  history: PaimonHistoryInventoryProjection | null;
  nonParquetPhysicalStructure:
    | PaimonNonParquetPhysicalStructureProjection
    | null;
}

interface PaimonPhysicalDetailSlot {
  committed: null | {
    subject: PaimonPhysicalSubject;
    requestId: string;
    result: PaimonPhysicalDetail;
    cursorState: PaimonDetailCursorState;
  };
  pending: null | {
    subject: PaimonPhysicalSubject;
    requestId: string;
    requestCursor?: string;
  };
  lastAttempt:
    | null
    | { requestId: string; status: "unavailable"; code: string; reason: string }
    | {
        requestId: string;
        status: "notImplemented";
        basis: CapabilityBasis;
        reason: CapabilityReason;
      }
    | { requestId: string; status: "failed"; error: InspectorError }
    | { requestId: string; status: "canceled"; reason?: string };
}

interface PaimonOrderedRevisionRelationshipBinding {
  relationshipReference: string;
  baselineSessionId: string;
  subjectSessionId: string;
  root: PaimonRevisionChangeRoot | null;
  pages: Record<string, PaimonRevisionChangePage>;
  pendingRequest: null | { requestId: string; pageKey: string };
}

type QueryScanAccountAvailability =
  | { status: "noPaimonScan" }
  | {
      status: "notImplemented";
      reason: "samePassObserverUnavailable";
      dependencyRevision: string;
    }
  | {
      status: "available";
      accountSchemaVersion: number;
      policyVersion: string;
      paimonRunEvidenceLeaseReference: string;
      claimDeadlineMillis: 30_000;
    }
  | {
      status: "notRetained";
      policyVersion: string;
      phase: string;
      axis: string;
      attempted: number;
      limit: number;
      unit: string;
    };

interface QueryResult {
  // Existing immutable Run fields remain unchanged.
  queryScanAccountAvailability: QueryScanAccountAvailability;
}

interface PaimonRunTabEvidenceState {
  lifecycle:
    | null
    | { status: "claiming" }
    | { status: "claimed" }
    | { status: "claimExpired" }
    | {
        status: "releasing";
        previous: "claiming" | "claimed" | "claimExpired";
      };
  error: InspectorError | null;
  root: PaimonQueryScanAccountRoot | null;
  pages: Record<string, PaimonScanAccountPage>;
  pending: null | {
    requestId: string;
    pageKey: { kind: "root" } | { kind: "page"; key: string };
  };
  lastError: null | {
    requestId: string;
    pageKey: { kind: "root" } | { kind: "page"; key: string };
    error: InspectorError;
  };
}
```

The Workspace reducer owns a registry of
`PaimonOrderedRevisionRelationshipBinding`; neither endpoint's
`PaimonInspectorData` owns it. Each File Tab owns one
`PaimonPhysicalDetailSlot` for its exact route subject. Starting a replacement
keeps `committed` visible while setting `pending`; matching success replaces it,
every `unavailable`, `notImplemented`, frontend-request `failed`, or `canceled`
outcome clears only pending, records the typed last attempt, and always
preserves committed. `failed` is a frontend request/transport state, not native
Live availability. Stale completion changes nothing, and dismissal/navigation/
close clears the exact route-local slot.

`PaimonSessionProjection` is only the composed frontend view of native
Session-owned Current Revision, History, and retained non-Parquet physical
structure. It owns no arena/reference constructor, Ordered Revision
Relationship, File-Tab detail slot, Run lease, or Run Account page.

One successful response is admitted in this order: the reducer atomically
inserts the sole Run Tab whose immutable `QueryResult.available` is the only
frontend fact containing the lease reference, sets that Tab's separate evidence
lifecycle to `claiming`, and writes a lease-free Latest Run summary on the
Session; only then does a state-driven effect read the reference from that
QueryResult and claim it. A lost response retries the same idempotent claim.
Pages remain unavailable until `claimed`. The reference is never duplicated in
`PaimonRunTabEvidenceState`, File Tabs, Session data, another Run Tab, Source
Reveal, or Plan state.

If reducer admission rejects a stale successful response, the effect
immediately releases its provisional lease; the native 30-second cleanup is the
fallback when that future is lost. Native `expired` moves the still-matching Tab
to `claimExpired`; the frontend never computes expiry from wall time. A stale
claim response changes nothing.

Every Account root/page completion must still match the Run Tab, the lease read
from its immutable QueryResult, request ID, and page key. Release first
invalidates `pending`; a stale completion cannot repopulate root/pages.

Closing a non-final Run Tab with an available lease keeps the Tab mounted in
`releasing`, invalidates its Account requests, and releases the QueryResult's reference
whether it was claiming, claimed, or claim-expired. Success or idempotent no-op
removes the Tab. Failure restores its prior lifecycle, immutable Run, and
QueryResult for retry. Availability states without a lease close normally.

If that Run Tab is the final Tab for its Session, the frontend calls the
existing `close_inspection_session` directly and does not release the lease
first. Session teardown atomically removes all bound leases and Window Ordered
Revision Relationships; a failed close retains the Tab and lease. Window drop
does the same without relying on WebView cleanup. Moving/reordering a Run Tab is
layout-only. There is no generic Run registry or `close_execution_run` command.

`src/api/` receives every native payload as `unknown`. It validates closed
unions, capability reason/support relationships, terminal coverage/count
relationships, reference fields, policy versions, non-negative safe integers,
and exact request/response subject identity. Unknown variants fail
normalization; they do not degrade into `unknown` display strings.

## 8. Routes and presentation

The selected presentation is Variant A, the File/Run-owned Evidence Spine.
Question language from Variant B and compact ledger rows from Variant C may be
borrowed without adopting their ownership models.

### 8.1 Evidence Spine

Every workflow landing answers, in order:

1. the diagnostic claim or question;
2. the bound Session/Run identity;
3. the evidence chain and producer provenance;
4. section/collection coverage and the frozen policy that bounded it;
5. typed links to deeper retained evidence or explicit Live detail; and
6. a visible causal-limit statement.

The landing MUST NOT become a dashboard assembled from mutable current state.
It projects the active File Tab's exact Session or the active Run Tab's exact
Run. Question-oriented empty states may guide a user to Current Revision,
History/Change, Query Scan, or Physical Detail. Large ledgers use the compact
Evidence/Value/Provenance/Coverage row treatment tested by Variant C, with
keyboard navigation, virtualization or bounded paging, and no loss of causal
limits.

### 8.2 File-owned routes

The existing Overview, Snapshot, Schema, Manifests, Manifest, data-file, and
nested Parquet routes remain valid. Deep Inspection adds these typed File-Tab
destinations:

| Route | Owner and evidence | Behavior |
| --- | --- | --- |
| Bound Revision | active Paimon Session | User-facing immutable scope over the retained Current Revision Account; groups Current state and Metadata lineage with zero source I/O. |
| Current state | Bound Revision projection | Data-file membership, Physical layout, changelog artifacts, and table indexes over shared retained identities. |
| Metadata lineage | Bound Revision projection | Snapshot metadata, bound Schema, and role-preserving Manifest List → Occurrence → Shared Artifact → Entry Occurrence evidence. |
| History | source Paimon Session | Retained complete-or-terminal Inventory and opaque Open actions; selecting a row never rebinds the Tab. |
| Revision Change | one Ordered Revision Relationship, shown from an endpoint File Tab | Pure derived Account. It disappears when either Session closes and does not create Comparison or synchronized layout. |
| Physical layout | Current state projection | Partition Identity and child Bucket Coordinate ledgers with independent populations and physical aggregates; Bucket-to-file relations Reveal the canonical Data File Identity. Physical File Rows remain in Preview. |
| Changelog artifacts | Current state/physical artifact ancestry | Changelog occurrence/artifact semantics and, where admitted, nested physical structure/detail. |
| Table indexes and DV declarations | Current state projection | Presence/coverage/declaration evidence; never query-use evidence. |
| Physical artifact | current Paimon Session plus File/Paimon Artifact Reference | Family-native retained hierarchy and explicit detail action. Paimon ancestry remains in Breadcrumb and Outline. |

Collection rows navigate by opaque reference. Breadcrumb labels may show
source-declared names, Snapshot IDs, partition values, bucket IDs, and family
labels, but those labels are never accepted back as identity.

Build-level format capability is exposed as **Paimon reader support** through
application Quick Access. It is deliberately absent from the table Outline and
is not evidence owned by one Bound Revision.

### 8.3 Run-owned route

`Query Scan Account` is one first-class Run Route beside Summary, Plans,
Results, and Arrow. It is never a Paimon Structure node or File route. The
Run page starts with its Scan Instances and exact Target Bindings, then presents
Pushed Input, Metadata Planning, Observed Read, and Runtime Pruning/Index planes
with orthogonal applicability/reporting/coverage.

A typed Source Reveal may navigate one planned identity back to the matching
Current Revision Account in the exact same Target Revision. It never searches
by path or jumps to latest. Plan-node links select their exact Artifact/
Projection nodes and retain independent link coverage.

### 8.4 Tool ownership

No new Tool View is added. The fixed six remain Explorer, active-Tab Outline,
Evidence, Preview, Physical entries, and Run Result.

- Current Revision, History, Change, layout, and physical-artifact structure/
  detail render in the File Tab's Editor. Evidence may project their exact
  contextual provenance without owning it.
- ADR-0110 additionally admits local Paimon Logical Preview at table and exact
  retained partition/bucket scopes, explicitly labelled after merge/deletes/DV
  and schema mapping. It owns no Run and leaves metadata-only routes unchanged.
- Preview remains the one replaceable File-Tab-owned home for Physical File
  Rows. ORC/Avro ordinary data rows join this contract only after their gates
  pass. Physical Changelog Rows use the same row-shaped presentation with an
  unavoidable different label.
- DV positions, HASH values, file-index internals, and Dedicated Column Values
  are family-specific Editor detail and never Preview.
- Physical entries remains exclusively the contextual Tool for a Parquet Page
  Detail admitted by Page Introspect.
- A Run Tab admits only Run Result. Query Scan Account remains in the Editor;
  Results remains the immutable Run Result Tool projection.
- Outline is a bounded, default-collapsed address projection. Disclosure may
  request already-retained pages but owns no Route, reference, or evidence and
  starts no Live read.

### 8.5 Interaction and accessibility

- Every Live detail has one explicit `Introspect` or family-specific action;
  mounting, selecting, restoring, or expanding retained structure performs no
  source I/O.
- A detail route owns one replaceable slot. Starting another matching request
  reveals its loading state; cancellation/drain and stale-request guards keep
  an older committed result until a new matching result publishes.
- Terminal availability, producer reporting, and coverage are rendered in
  text and semantics, never color alone. Static copy lives in `src/i18n/`;
  evidence strings are not translated or rewritten.
- All actions, ledger rows, Outline items, disclosure controls, and cursors
  retain visible focus, keyboard access, meaningful accessible names, and
  appropriate `aria-*` state.
- Tables remain bounded or virtualized and MUST fit 1440×920 and 1080×700 in
  system, light, and dark appearances across all four Panel Alignments.
- Browser fixtures and prototype surfaces visibly say `browserMock`; they
  cannot satisfy native, decoder, engine, or remote acceptance.

## 9. Lifecycle budgets and terminal outcomes

Open, Run evidence, Physical Detail, and Remote Read use separate frozen
versioned policies at their honest lifecycle boundaries. This section fixes
their exact defaults and relationships.

All bytes use binary units. All arithmetic is checked. A policy replacement
affects only later operations; retained evidence is never resized, evicted,
spilled, refilled, or silently reclassified.

### 9.1 Open Budget Policy V2

The common ADR-0052 envelope does not grow:

| Common axis | Default |
| --- | ---: |
| Parquet subject retained bytes | 192 MiB |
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

Existing Snapshot/Schema/Manifest, child-Parquet, retained-large-value,
Offset Index, and fixed structure-page limits remain unchanged. The 256 MiB
Session, 512 MiB high-water, 512 MiB read, and 60-second deadline are joint
totals, not a separate allowance per deep feature.

For clarity, the unchanged format-specific Open defaults that jointly bound
Deep Inspection are:

| Existing Open axis | Default |
| --- | ---: |
| Parquet Footer / Schema fields / Row Groups | 64 MiB / 8,192 / 16,384 |
| Parquet Column Chunks / aggregate Pages / one Page header | 262,144 / 500,000 / 64 KiB |
| Optional Offset Index per subject / Session | 16 MiB / 64 MiB |
| Selected Snapshot JSON / exact Schema JSON | 8 MiB / 8 MiB |
| One / all encoded Manifest Artifacts | 64 MiB / 128 MiB |
| Manifest Occurrences / unique Artifacts | 8,192 / 8,192 |
| Manifest Entry Occurrences / Data File Identities | 20,000 / 20,000 |
| Unique active files / File References | 20,000 / 20,000 |
| Complete retained large-value bytes / one window | 64 MiB / 64 KiB |
| Child Row Groups / Column Chunks / Pages | 65,536 / 262,144 / 500,000 |
| Opaque pinned-query handles | 1 |

All counts cover complete collections and share the common retained/read/time
envelopes. Required overflow refuses Open; optional Offset Index content alone
becomes `notRetained` in stable active-identity order.

Current Revision explanation adds this optional table-wide pool:

| Current Revision incremental axis | Default |
| --- | ---: |
| Incremental retained representation | 16 MiB |
| Data File Identity References | 20,000 |
| Partition Identities | 20,000 |
| Bucket Coordinates | 20,000 |
| Index Entry Occurrences | 8,192 |
| DV Declarations | 20,000 |
| Paimon Artifact References | 20,000 |

Allocation order is required account root/correctness, identity and membership,
layout/changelog/index/DV explanation, then optional artifact references. An
unfittable optional section becomes one complete `notRetained` section and
mints no omitted references. Underlying correctness gates remain harder.

History adds:

| History axis | Default |
| --- | ---: |
| Branches, including `main` | 64 |
| Snapshot roots | 128 |
| Schema roots | 128 |
| Tags | 256 |
| Gap intervals | 256 |
| Selector References | 512 |
| One Snapshot root | 1 MiB |
| One Schema root | 1 MiB |
| One tag root | 1 MiB |
| All raw History roots | 16 MiB |
| Incremental retained History representation | 16 MiB |
| History metadata source reads | 16 MiB |
| Optional History sub-deadline | 15 seconds |
| Required final-validation reserve | 10 seconds |

The selector sum is `64 + 128 + 256 = 448`, leaving 64 references of headroom
inside 512; it is not a cross-product. History may start only with strictly
more than ten seconds remaining and ends at:

```text
min(now + 15 seconds, openDeadline - 10 seconds)
```

A count/read/retention/sub-deadline breach discards the complete affected
collection as `notRetained`; a stable list/witness/transport/decode failure
makes it `unavailable`. Cancellation cancels the Open Attempt. No outcome
publishes a prefix or selector from the discarded collection.

For remote Open, optional History first preserves final closure freeze. With
`requiredMembers = requiredPositive + requiredNegative` and retry maximum
`A = 3`, reserve:

```text
logicalRequests = requiredMembers
httpAttempts    = requiredMembers * A
wireBodyBytes   = requiredMembers * A * 64 KiB
sourceBytes     = 0
```

The scheduler also preserves one request/attempt lane, one 64 KiB response
buffer lane, and the ten-second deadline lane. Optional History consumes only
the net ledger. The Remote Read ledger is monotonic even if the staged optional
closure rolls back.

Open Budget V2 also freezes the dormant shared
`PaimonPhysicalStructureBudgetV1` for every enabled ORC/Avro candidate in one
Session:

| Shared optional physical-structure axis | Fixed V1 default |
| --- | ---: |
| Final retained representation | 64 MiB |
| Capture/decode working high-water | 128 MiB |
| Metadata source-read bytes | 64 MiB |
| Contained-remote wire-body bytes | 128 MiB |
| Optional capture sub-deadline | 15 seconds |
| Required final-validation reserve | 10 seconds |

These are shared totals and per-family ceilings, never copies per subject or
family. Physical capture runs only after required work, optional Current
Revision sections, and optional History. It reserves the same required remote
final-freeze request/attempt/wire/time/worker/buffer lanes, starts only when
`remaining > 10 seconds`, and uses exactly
`min(now + 15 seconds, openDeadline - 10 seconds)`. ORC precedes Avro; subjects
use stable Data File Identity order and format-native ordinal order. The remote
ledger remains monotonic when a transactional family arena/closure rolls back.

One enabled ORC family additionally uses:

| ORC retained-structure axis | Fixed V1 default |
| --- | ---: |
| Aggregate normalized records across all unique ORC subjects | 100,000 |
| Normalized records in one subject | 100,000 |
| Logical type nodes in one subject | 8,192 |
| User-metadata entries in one subject / family | 4,096 / 16,384 |
| One owned string | 1 MiB |
| Owned string bytes in one subject / family | 8 MiB / 16 MiB |

The one aggregate 100,000 population includes every file/header-owner, type,
Stripe, stream-descriptor, column-encoding, statistic, row-index-coverage, and
Bloom-coverage record. No kind receives its own 100,000 pool. Terminal slots,
references, and lookups charge retained bytes and existing subject/reference
axes instead.

One enabled Avro family additionally uses:

| Avro retained-structure axis | Fixed V1 default |
| --- | ---: |
| OCF Blocks across all unique Avro subjects / in one subject | 100,000 / 100,000 |
| Writer-Schema nodes in one subject / family | 8,192 / 65,536 |
| Container metadata entries in one subject / family | 4,096 / 16,384 |
| Decoder warnings in one subject / family | 256 / 1,024 |
| One owned string | 1 MiB |
| Owned string bytes in one subject / family | 8 MiB / 16 MiB |

OCF file/header records and terminal slots additionally charge exact retained
bytes and existing subject/reference axes. Manifest-family Avro containers do
not enter this sub-policy.

### 9.2 Remote Paimon closure

| Retained closure axis | Default |
| --- | ---: |
| Positive Object Revisions | 2,048 |
| Negative absence observations | 512 |
| Positive plus negative members | 2,048 |
| Exact retained representation | 16 MiB |

Positive and negative members, keys, guards, fixed records, and owned payloads
are charged exactly once. They are no longer hidden as opaque handles. The
combined limit also remains within the current remote Paimon-Open 2,048 unique-
object transport envelope and the outer 32,768 witnessed-subject limit.

Remote Read Budget V2 keeps Paimon Open's existing 20,000 logical requests,
30,000 attempts, 2 GiB admitted source bytes, 3 GiB wire bytes, 64 list pages,
32,768 list items, five-minute purpose deadline, and existing shared transport/
cache admission. No count cross-product is promised to fit.

### 9.3 Run Evidence Budget Policy V1

| Query Scan Account axis | Default |
| --- | ---: |
| Account representation | 16 MiB |
| Required core envelope | 1 MiB |
| Scan Instances | 16 |
| Pushed-expression nodes | 4,096 |
| Expression/fallback bytes | 1 MiB |
| Typed literal bytes | 256 KiB |
| Aggregate optional decision items | 50,000 |
| Manifest decisions | 8,192 |
| Entry decisions | 20,000 |
| Partition/Bucket decisions | 20,000 |
| Split decisions | 20,000 |
| Planned-file links | 20,000 |
| Observed-read records | 20,000 |
| Runtime-pruning/index records | 20,000 |
| Plan Projection identity links | 4,096 |
| Warnings | 64 |
| Warning text | 64 KiB |

The 50,000 aggregate cap binds in addition to per-collection caps. Retention
priority is required identity/bindings/producer/schema/applicability/reporting/
counters/validations/coverage, then split/file links, metadata decisions, Plan
links, and observed/runtime records.

Optional lists may be `truncated` or `notRetained` with exact coverage. If the
required core exceeds 1 MiB or no legal reduction fits 16 MiB, the successful
Run carries terminal Account `notRetained`; Results and other Run evidence
remain valid after correctness gates pass.

The process separately admits 256 MiB and 256 retained Query Scan Accounts.
Pool exhaustion never fails the query and never evicts an earlier Account; the
new successful Run keeps terminal `notRetained`. Successful admission inserts
one Window provisional Paimon Run Evidence Lease and RAII charge, returned as
`available { ..., claimDeadlineMillis: 30_000 }`. Scheduled cleanup and lazy sweep
reclaim an unclaimed lease after that fixed monotonic interval. A matching Run
Tab claim makes it non-expiring; explicit evidence release, final Session
teardown, Window teardown, or process teardown returns the charge atomically. Every remote Run
additionally shares one fresh Query-purpose Remote Read ledger across all Scan
Instances and readers.

### 9.4 Physical Detail Budget Policy V1

| Per-request axis | Default |
| --- | ---: |
| Default / maximum items | 100 / 500 |
| Decoded typed items | 256 KiB |
| Serialized response | 512 KiB |
| Stored sample | 64 KiB |
| Admitted source bytes | 4 MiB |
| Decode/working high-water | 8 MiB |
| Cooperative deadline | 5 seconds |
| Subjects / tasks / open sources | 1 / 1 / 1 |

A page ends on an item boundary at the first item, decoded-byte, or serialized-
response limit. It reports an exact total when known and an opaque next cursor.
Each next page is a new pre/post-validated Live Source Read with a fresh policy.

Admission permits two operations per Window, eight process-wide, and 64 MiB of
aggregate working reservations. Each artifact route owns one replaceable slot;
canceled or stale candidates publish nothing and preserve the prior committed
result.

Remote detail also freezes:

| Remote detail axis | Default |
| --- | ---: |
| Logical requests / HTTP attempts | 64 / 96 |
| Source / wire bytes | 4 MiB / 8 MiB |
| Unique objects | 1 |
| Deadline | 5 seconds |

It inherits guarded range cache, revision conditions, revocation, retries,
request/buffer admission, and safe summaries. Local detail emits the same
semantic DTO without synthetic remote counters.

### 9.5 Policy relationships and parser safety

Policy validation MUST include every relationship in ADR-0064, notably:

```text
parquetSubjectRetainedBytes <= sessionRetainedBytes
sessionRetainedBytes <= processRetainedBytes
sessionRetainedBytes <= openAccountedHighWaterBytes
1 <= blockingTaskPermits <= 32
1 <= openSubjectPermits <= 32
currentRevision.incrementalRetainedBytes <= sessionRetainedBytes
history.incrementalRetainedBytes         <= sessionRetainedBytes
history.sourceReadBytes                  <= metadataSourceReadBytes
history.oneRootBytes                     <= history.allRawRootBytes
branches + snapshots + tags              <= selectorReferences
history.captureDeadlineMillis
  <= openDeadlineMillis - finalValidationReserveMillis
physicalStructure.retainedBytes <= sessionRetainedBytes
physicalStructure.workingHighWaterBytes <= openAccountedHighWaterBytes
physicalStructure.sourceReadBytes <= metadataSourceReadBytes
physicalStructure.captureDeadlineMillis
  <= openDeadlineMillis - finalValidationReserveMillis
run.requiredCoreBytes <= run.accountBytes <= run.processAccountBytes
run.scanInstances > 0
positiveClosureMembers + negativeClosureMembers <= closureMembers
closureMembers <= witnessedSubjects
closureMembers <= remotePaimonOpenUniqueObjects
closureRetainedBytes <= sessionRetainedBytes
detail.defaultItems <= detail.maxItems <= 500
4 * ceil(detail.sampleBytes / 3) <= detail.serializedResponseBytes
detail.sourceBytes <= detail.workingHighWaterBytes
processDetailWorkingBytes
  >= detailWorkingHighWaterBytes * processDetailOperations
remoteDetail.httpAttempts >= remoteDetail.logicalRequests
remoteDetail.sourceBytes <= remoteDetail.wireBodyBytes
```

Checked offsets/counts, magic/version, extent overlap, allocation-before-
declared-count validation, nesting, checksums, decompression ceilings,
containment, no-follow/closure rules, and fixed IPC caps are non-adjustable.
No budget value authorizes an unsafe decoder or caller-controlled byte read.
The pinned Manifest decoder's hidden preallocation/decompression risk remains
a release blocker; these budgets do not cure it.

ORC/Avro parser safety additionally fixes depth and recursion at 64, rejects
depth 65, validates every declared count/extent before allocation, rejects a
declared decompressed metadata value above 64 MiB, and keeps all simultaneous
decode/output/work state inside the 128 MiB account. These are hard rules, not
settings.

Each family remains `notImplemented`; before its decoder/reference fixture
exists the reason is `decoderAndFixtureMissing`, and afterward it is
`familyAdmissionGateNotPassed` until its optimized production module and actual
Paimon composition pass clean, worst-legal, and malformed/adversarial matrices
at 1,000, 10,000, and 100,000 population. ORC population is the single aggregate of file/header owners plus
all type, Stripe, stream, encoding, statistic, row-index, and Bloom record
kinds; Avro population is OCF Blocks. The matrix must prove exact fixed-layout
accounting, reservation-before-allocation, linear work counters, complete local
and deterministic contained-remote DTO parity, Live Detail/Preview, and every
exact/+1 terminal boundary with no prefix.

Timing uses three fresh release-profile processes, three unreported warmups and
25 samples per layout. Sorting durations as `d[0]..d[24]` fixes
`p95 = d[23]`. Every sample and the largest per-process p95 for each 100,000
clean/worst-legal layout must be **strictly less than 15,000 ms**. Passing
automatically activates that family's three cells under the already-fixed
64/128/64/128 MiB and 15-second policy. A failed gate keeps all cells dormant;
the implementation may be optimized and rerun, but no later accepted policy is
required or permitted to raise the thresholds silently.

## 10. Failure, cancellation, security, and source parity

No failure or cancellation may publish partial Session, Run, or Live-detail
evidence. Source-specific cost and revision facts remain explicit while format
semantics stay equal.

### 10.1 Lifecycle outcome matrix

| Lifecycle | Required/correctness failure | Optional capacity | Stable optional producer/decoder failure | Cancellation |
| --- | --- | --- | --- | --- |
| Selected Revision root, graph, containment, required closure | No Session | No Session | Existing ADR-0050 child layering may retain the affected child and disable Query; a root failure still refuses | Drain; no Session or optional section |
| Current Revision optional section | Underlying hard gate wins | Whole section `notRetained`; no prefix or omitted references | `unavailable` or intrinsic `conflict` | No candidate section publishes |
| One History collection | Not required for selected Revision | Whole collection `notRetained`; no rows/selectors/closure members | Whole collection `unavailable` | Open becomes canceled, never `notRetained` |
| Query Scan Account | Query correctness/identity/validation failure publishes no Run | Optional lists reduce; whole Account may be terminal `notRetained` on an otherwise successful Run | Optional producer collection `unavailable`; correctness failure publishes no Run | No Run or Account |
| Physical Artifact Detail | Does not affect Session/Run correctness | Request `unavailable/resourceLimit` | Request `unavailable`; latch only on confirmed drift | Drain candidate; preserve prior committed detail |
| ORC/Avro structure before scale gate | Not applicable | `notImplemented` with `decoderAndFixtureMissing` or `familyAdmissionGateNotPassed`, not budget exhaustion | Product decoder does not run | No operation exists |

`truncated` is legal only for optional Run collections with exact coverage.
Live detail pages are bounded pages, not truncated Structure. No Open-retained
required or optional collection publishes a prefix while calling it complete.

### 10.2 Deterministic precedence

External Open failure precedence is:

1. accepted cancellation;
2. Revision/root/identity/containment/closure correctness or parser safety;
3. required Open capacity or deadline; and
4. final process Session retained-byte or count admission.

Optional terminal outcomes exist only inside a candidate Session and become
visible only after every harder Open gate succeeds. Final required validation
runs after an optional breach when safe, so root drift cannot be hidden by
`notRetained`.

Run precedence is independent: cancellation, planning/execution failure,
planned-identity conflict, or any of the three inventory-validation failures
publishes no Run. Only afterward may reduction or process-account exhaustion
produce terminal Account `notRetained` on a successful Run. Physical detail
has its own request-local precedence and cannot affect Session or Run state.

Diagnostics carry stable code, policy version, phase, typed opaque scope, axis,
attempted/observed value, limit, and unit. They expose no locator. Concurrent
completion order MUST NOT change the chosen primary/secondary breach.

### 10.3 Cancellation and stale completion

Open uses the existing single Window foreground attempt. Accepted cancellation
wins the same atomic claim as publication, stops new scheduling, remains
`canceling`, and holds the gate until every worker, subject, reservation,
staged closure, query handle, and reference drains. Failure and cancellation
leave existing Sessions unchanged.

Run collection remains inside consuming prepare/drain/seal states until full
drain and post-execution validation. Any failure discards the Account candidate,
Results, Plan evidence, Arrow summaries, and observations together. A previous
successful Run remains the Latest successful Run. After successful provisional
lease publication, a missing reducer/claim owner before claim is reclaimed by the
30-second exact-generation cleanup or lazy sweep. Before claim, claim/release/
deadline/Session/Window/process races release the process charge once. After
claim, only explicit release or Session/Window/process teardown does so.

Every detail request carries a route-local request identity and exact subject.
Replacement keeps the prior committed result visible while its pending
candidate runs. A completion must still match
Window, File Tab, Session, Target Revision, route, reference namespace,
artifact family, request identity, cursor generation, and pre/post witness.
Matching failure/cancellation clears only pending and preserves committed;
otherwise the completion publishes nothing.

### 10.4 Revision drift

Retained Current Revision, History, Change, and physical structure never
disappear after publication. A later Live operation validates only the exact
root and subjects it uses before and after work. Confirmed drift latches
monotonic Live Read Availability at the narrowest safe scope; a transient
failure that proves no drift fails only that operation.

- A newer committed Snapshot does not invalidate the bound Session.
- Snapshot-root loss disables all later Live reads for that Session.
- One child/artifact drift disables its own Live operations and whole-table
  Query where that input participates, without disabling unchanged peers.
- A tag-selected Session follows the ordinary-root/tag-root rules in section
  5.2.
- A remote operation reads only positive members of its frozen Validated Object
  Closure and preserves frozen negative observations. Unknown objects fail
  before dispatch.

Open Latest or another explicit historical Open is the only rebinding path.

### 10.5 Security boundary

- The WebView introduces no local path, remote bucket/prefix/object, branch/tag
  text, Snapshot path, range, offset, length, codec, or credential.
- Local containment remains a validated temporal observation, not a sandbox or
  descriptor-bound/TOCTOU-safe guarantee. The existing no-follow/descriptive-
  traversal release blocker remains.
- Remote access stays entirely within `prisena-core::remote_access` under one
  Access Lease, Connection Revision, table prefix, Object Revision guards,
  operation budget, and revocation gate. No leaf decoder receives credentials
  or an unguarded remote store.
- Do not enable Paimon `storage-s3`, add a second signer/client, use ambient
  providers, stage complete objects, follow external paths, or expose mutation
  methods.
- The pinned provider implements `insert_into`; existing read-only
  `SQLOptions` remains the critical statement gate. Every relaxation touches
  the no-write guarantee and requires review.
- The application invokes no vector-search, full-text, Hybrid Search, index-
  build, dynamic-library, REST catalog, REST environment, or Paimon-owned cloud
  path for this feature.
- Source-declared rejected strings may remain labelled evidence, but resolved
  locators and security/revision guards never cross IPC.
- No telemetry, source event log, unbounded raw value, or arbitrary export is
  introduced.

### 10.6 Local and contained-remote parity

Both source adapters produce the same format-owned capability, account,
reference, coverage, terminal availability, route, and detail DTOs. Differences
remain explicit provenance:

- local uses path-based Revision Witnesses and reports no remote cost;
- remote uses Object Revisions, negative observations, safe source access, and
  bounded Remote Read Summaries; and
- remote request, attempt, wire, object, continuation, cache, or deadline limits
  may bind before an equivalent local byte/count limit.

Semantic parity does not promise scale or cost parity. A capability is source-
specific only when its typed matrix says so. The existing remote no-Snapshot
limitation remains explicit. Remote implementation and deterministic Silo
evidence do not become release acceptance through this specification.

## 11. Fixtures and verification infrastructure

Implementation uses the reference-written fixture corpus and adds only the
branch/tag and scale fixtures required by the acceptance matrix.

### 11.1 Reference writer and current corpus

Deep fixtures are generated only through
[`tools/paimon-fixtures/generate-deep-inspection-fixtures.py`](../tools/paimon-fixtures/generate-deep-inspection-fixtures.py)
and its [instructions](../tools/paimon-fixtures/README.md), using:

- `apache/spark:3.5.3@sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576`;
- `paimon-spark-3.5-1.3.1.jar` SHA-256
  `ae563a00a0746bd42c9c1fdabdb55e402f25f03efaf0b19a47a0a8b819deae4b`;
  and
- the recorded `local[2]` filesystem-catalog process.

Regeneration is semantically reproducible, not byte-identical: times and UUIDs
change. Tests pin rows, options, topology, artifact families, identities under
format rules, and expected semantic outcomes rather than generated filenames.

| Fixture | Required oracle |
| --- | --- |
| `append_only` | ordinary multi-Snapshot append state |
| `pk_mor` | primary-key merge-on-read, ADD/DELETE/inactive/level outcomes, PK and non-PK predicates |
| `pk_dv` | APPEND/COMPACT history; Snapshots 4/5 non-empty cardinality-1 DV; head empty DV |
| `orc_append` | correct whole-table ORC rows; seed bytes only for later structure scale work |
| `schema_evo` | Snapshot 1/Schema 0 versus Snapshot 2/Schema 1; field ID 2 addition; old-row NULL query semantics |
| `partitioned_buckets` | `east`/`west`, fixed buckets 0/1, seven active Parquet identities, 15 physical records, 12 logical rows |
| `pk_changelog` | three changelog lists/Avro children and exact `+I`, `+U`, `-D` audit-log oracle |
| `avro_append` | correct whole-table Avro rows and OCF framing seed |
| `dynamic_pk` | dynamic mode, actual buckets 0–3, four HASH shards, eight logical rows; no universal hash mapping claim |
| `showcase_pk_dv` | derived latest-only UI fixture at Snapshot 5; one non-empty cardinality-1 DV; Java-reference rows `(1,a1)`, `(2,b2)`, `(3,c1)` |
| three adversarial fixtures | rejected Manifest-list, Manifest-name, and data-file evidence; no partial complete account; Query disabled |

The negative postpone-bucket probe remains non-passing evidence and is not a
supported fixture.

### 11.2 Observer and harness boundary

[`observe_fixture_matrix.rs`](../crates/prisena-paimon/examples/observe_fixture_matrix.rs)
uses production `prisena-paimon` local Open/validated-walk behavior and an
independent direct-provider SQL oracle. It MUST continue to assert Arrow schema
name/type/nullability, typed JSON rows, complete Retained Value reconstruction,
unknown/duplicate selection rejection, and exact decoder failures.

The observer does not prove `prisena-core` Run publication, `SQLOptions`,
pre/post Live validation, process gates, Plan evidence, frontend transport, or
native behavior. Historical Index Manifest direct reads are decision-only and
must be replaced by admitted product interfaces in workflow tests.

[`measure_deep_inspection_costs.rs`](../crates/prisena-paimon/examples/measure_deep_inspection_costs.rs)
keeps production measurements, fixture facts, prototype serialization, and
models distinctly labelled. Prototype JSON is not final Rust layout, IPC,
heap, or RSS evidence.

### 11.3 Required new fixtures

Implementation adds:

1. one reference-written branch/tag table covering deduplicated `main`, a
   non-main branch, an empty branch, tag selection, equal ordinary/tag roots,
   expired ordinary Snapshot with tag root, mismatch, and in-Open drift;
2. generated ORC populations at 1,000/10,000/100,000 using the exact single
   aggregate of file/header-owner, type, Stripe, stream, encoding, statistic,
   row-index-coverage, and Bloom-coverage records;
3. generated Avro populations at 1,000/10,000/100,000 blocks before Avro
   structure can be enabled; and
4. family-specific reference and malformed fixtures before file-index payload,
   `.blob`, primary-key/global index, or Vortex cells change from terminal.

The scale generators include long strings, legal maximum nesting, compressed
metadata, many small files, a high-cardinality file, impossible/overflowing
declared counts, overlapping extents, unknown versions, checksum failures, and
truncated input. They MUST prove bounds before allocation, not only reject
after allocating.

No fixture can prove compaction lineage, synthesize a missing changelog, turn
metadata planning into runtime telemetry, or prove index use from presence.
Those remain causal limits.

## 12. Phased implementation and dependency gates

Implementation is staged by complete diagnostic workflow, not by backend
layer, and deletes replaced shallow paths rather than layering a second mode.

### Phase 0 — contract and admission cut

1. Add Open Budget V2, Run Evidence V1, Physical Detail V1, and Remote Read V2
   pure values/validation to `prisena-model`; freeze defaults once.
2. Add new namespaced audit axes, transactional optional-section rollback,
   exact remote positive/negative closure accounting, and independent seal to
   `prisena-capture`/core.
3. Add shared policy/coverage values to model, Paimon arena/reference/DTO types
   to `prisena-paimon`, relationship/lease references to core, capability
   matrices including `familyAdmissionGateNotPassed`, serialization fixtures,
   and frontend decoders while every unimplemented surface remains terminal.
4. Add branch/tag and scale/adversarial generators before enabling dependent
   capabilities.

Phase 0 is infrastructure only and MUST NOT be advertised as a workflow. It
passes when existing Paimon behavior remains unchanged, policy accounting is
exact, unknown variants fail, optional sections cannot displace required
capture, and local/remote safe DTOs are locked.

**Implementation status (2026-08-24):** implemented. The four model-owned
policy values, checked composition rules, namespaced capture accounting,
transactional optional-section commit/rollback, independent Paimon seal,
Remote Read V2 transport/cache/concurrency enforcement, exact positive and
negative closure audit, independent fallible Current-arena and whole-Session
publication remeasurement, typed capability/coverage contracts, exhaustive
capability serialization, and dormant history/physical fixture generators are
present. This status enables no History, same-pass Query Scan Account, or
Physical Detail workflow.

### Phase 1 — Current Revision Account

1. Normalize complete Manifest occurrence/artifact/entry/identity layers and
   retain full selected Index Manifest entries once.
2. Implement exact active/inactive/conflict semantics, pure identity
   references, provider cross-check status, typed partition/bucket/layout,
   changelog/index/DV sections, provenance, coverage, and bounded raw windows.
3. Fix partitioned Parquet child identity/reference resolution; never report
   those files as non-Parquet merely because drill-in was unavailable.
4. Add Current Revision/layout/index/changelog routes, account/page commands,
   Evidence Spine presentation, Outline addresses, and Source Reveal target.
5. Pass the complete Phase 1 automated, Browser Mock presentation, local native,
   and contained-remote semantic tests before claiming Current Revision.

**Implementation status (2026-08-24):** the end-to-end implementation is
present. One immutable account arena owns revision roots, Manifest occurrence
and shared-artifact layers, native entry occurrences, data identities,
active/inactive/conflict membership, typed partitions and buckets, changelog,
Index, DV, statistics, provider cross-check, retained-value owners, and the
complete capability inventory. Core and Tauri expose the two bounded zero-I/O
account/page commands, and the frontend owns strict decoders, stale-completion
guards, Breadcrumb/Command Center addresses, and an independent lazy retained-
page Outline lane that never replaces the Editor route page, plus Current
Revision presentation without a new Tool View. Automated Rust/frontend/build/format/
Clippy and deterministic contained-remote semantic gates pass, and focused
Browser Mock evidence exists. The complete
required-size light/dark/four-Panel-Alignment matrix, real native macOS
WKWebView workflow, and complete remote/release gates remain pending; Phase 1
therefore must not be described as release accepted.

### Phase 2A — History and Revision Change

1. Implement complete list/read/re-list/revalidate Inventory capture with the
   exact V2 policy, staged optional closure rollback, and selectors.
2. Implement branch-first exact Snapshot/tag selection, tag-root matrix, fresh
   local/remote Open, typed route carryover, and new independent Session.
3. Let core own the Window relationship registry/reference and Paimon own the
   pure Revision Change projection; let the Workspace reducer own the matching
   frontend relationship registry. Closing either endpoint invalidates only the
   relationship and its pending projections.
4. Add File-owned History and Change routes/presentation and pass branch/tag,
   expiration, concurrent-commit, capacity, local-native, and remote gates.

Phase 2A may ship independently of Phase 2B. It may not claim general
Comparison, cross-branch evolution, or lightweight historical Sessions.

### Phase 2B — Query Scan Account

This phase is blocked in code—not in product design—until a public upstream
`paimon-datafusion` same-pass typed observer lands and dependency review pins
`paimon` and `paimon-datafusion` together to one immutable upstream revision or
published release containing it. No local fork, patch, vendor, private access,
parser, wrapper-replan, or caller-owned fallback is accepted. The seam must
supply actual pushed inputs,
translated predicate/residual/limit, full typed trace with applicability and
reporting, DataSplits and identity decisions, an opaque native scan handle on
the final physical scan, and any actual reader observations without replanning.

After that gate:

1. implement the acyclic `prisena-query <- prisena-paimon <- prisena-core`
   contributor direction and consuming prepare → drain → seal exact-plan
   transaction;
2. resolve every planned native identity to the Current Revision Account;
3. perform before-plan, after-plan, and after-execution inventory validation;
4. seal/admit the Account under the separate pool, return an exhaustive Run
   availability, and implement provisional 30-second lease claim/orphan sweep;
5. make the Run Tab the sole lease owner with idempotent claim/release, final-
   Session and Window teardown, root/page guards, and lease-free Latest Run;
6. add the Run-owned route, paged planes, Plan links, Source Reveal, and exact
   applicability/reporting/coverage states; and
7. pass all fixture queries, self-join, display-string mutation, failure,
   ownership/teardown, policy, local-native, and remote gates before claiming
   Query Scan.

Without the upstream seam every successful Paimon-bound Run reports
`notImplemented/samePassObserverUnavailable`; a final typed plan with no Paimon
scan reports `noPaimonScan`. Parsing Plan text or replaying planning is not a
fallback.

### Phase 3 — Physical Artifact Inspection

Implement family cells independently only after their fixture/decoder gate,
while the workflow claim describes the exact enabled matrix:

1. DV and HASH focused decoders/detail paging over existing fixtures;
2. Parquet changelog structure and Physical Changelog Rows through existing
   Parquet implementation;
3. file-index container envelope after a real sidecar/container fixture;
4. `.blob` only after scalar/array/null/placeholder/rolling/malformed oracles;
5. ORC and Avro leaf Modules activate their respective three-cell bundles only
   after the fixed three-point ADR-0066 gate passes under the dormant
   64/128/64/128 MiB, 15-second policy; and
6. Vortex only after a separate dependency decision and fixture.

Every cell requires exact capability/availability, local and contained-remote
adapters, post-Open drift behavior, bounded Detail, and Query independence.
One passing tiny fixture MUST NOT enable a family.

### 12.1 Replace, do not layer

The implementation removes old UI-derived membership, ambiguous
`indexFileCount` labeling, partition-path format warning, duplicate semantic
copies, lazy physical-structure reads, and any string-based identity joins once
the owning workflow crosses over. It does not keep a legacy and deep semantic
mode in parallel. Existing Manifest and nested Parquet operations may remain as
thin route-specific projections over the new single retained arena.

### 12.2 Dependency and release gates

- DataFusion remains published `54.1.0` under the workspace policy.
- `paimon` and `paimon-datafusion` remain together at immutable
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` until an explicit review changes
  them to an upstream revision/release containing the observer; this
  specification authorizes no local fork, path, `[patch]`, vendor, moving
  branch, private-field trick, parser, or replanning fallback.
- Default dependency features remain unchanged. `storage-s3`, `vortex`, and
  `fulltext` are not enabled here.
- A dependency change reruns lockfile review for one signer/data plane, no
  ambient provider/REST/dynamic-load route, Rust 1.94 on Apple Silicon, locked
  workspace tests, and artifact exclusion.
- Remote workflow implementation must pass its deterministic tests and a real
  S3-compatible integration lane (the Silo lane was removed on 2026-09-26 and
  must be re-established), but remote release claims still wait for the
  separate signed/native/notarized/artifact acceptance owner.

## 13. Acceptance matrix

Automated, native local, contained-remote, and release gates remain distinct.
Every item not explicitly evidenced as passed remains pending.

### 13.1 Gate classes

| Gate | Evidence required | Current status for Deep Inspection |
| --- | --- | --- |
| Rust module contract | Public-interface unit/contract tests, exact serialized values, locked dependency graph, rustfmt, and all-target Clippy with warnings denied | **Passed for the Phase 0/1 working tree**; later workflow contracts remain pending |
| Frontend contract | Unknown-input normalization, reducer stale-completion/ownership tests, component interaction/accessibility tests, and production build | **Passed for the Phase 1 working tree**; later workflow contracts remain pending |
| Browser Mock presentation | Required-size light/dark/four-Panel-Alignment interaction matrix, clean console, no overflow, explicit mock provenance | **Focused Phase 1 evidence passed; complete matrix pending**. Browser Mock remains presentation evidence only |
| Native local | Real macOS WKWebView, reference fixtures, native pickers/Windows, actual local capture/query/detail, focus/keyboard, and source mutation/expiration | **Pending** |
| Deterministic contained remote | Injected guarded transport/adversary matrix using the public Window/Session interfaces and exact safe DTOs | **Passed for Phase 0/1**: closure/adversary contracts and the Current Revision matrix use the public Workbench/account-page interface without source I/O |
| Real remote compatibility | A real S3-compatible integration lane (the digest-pinned Silo lane was removed on 2026-09-26), endpoint-stop/restart, history/detail/query cases, no application fallback | **Pending** |
| Shipping/release | Signed/notarized clean candidate, artifact inventory/sentinel/dependency audit, exact delivered hash, native credential gate | **Pending and owned outside this specification** |

The complete working-tree gate currently passes 763 frontend tests across 82
files with 4,121 `expect()` calls, the production frontend build, 429 locked
Rust workspace tests, three explicit ignored external tests, rustfmt, and
workspace all-target Clippy with warnings denied. Nine reference-written clean
Paimon fixtures pass the observer check; the derived `showcase_pk_dv` passes an
independent pinned Java/Spark query oracle plus the public Workbench Open,
Current Revision, page, and Query contracts. These results establish the implemented Phase
0/1 contracts, but focused Browser/native or prior remote checks do not satisfy
the pending complete workflow and release gates above.

### 13.2 Cross-contract requirements

Every phase runs at minimum:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run test:frontend
bun run build
git diff --check
```

Every changed native payload has independent literal Rust JSON, Tauri command,
`src/api/` normalization, browser-fixture, and TypeScript consumer tests.
Round-trips MUST reject unknown discriminants, cross-namespace references,
invalid support/reason pairs, impossible coverage counts, unsafe integers, and
request/response subject mismatch. Tests assert that local/remote payloads
contain no forbidden locators or credentials.

### 13.3 Current Revision Account acceptance

- prove distinct occurrence/artifact/entry/identity/reference layers,
  duplicate sharing, exact pinned DELETE-set semantics, and every intrinsic
  conflict case;
- prove provider agreement/disagreement never rewrites membership and every
  disagreement disables Query without hiding retained evidence;
- lock typed partition values to raw BinaryRow + selected field IDs/types and
  fixed/dynamic/unaware/postpone bucket distinctions;
- prove active aggregates count each full identity once and never claim logical
  row count or exact compaction lineage;
- retain complete Index entries, changelog, DV declarations, statistics and
  write-Schema provenance with bounded values and exact absence/unknown/
  unavailable distinctions;
- exercise every new count and 16 MiB section bound at limit/+1, single-owner
  byte accounting, deterministic section order, whole-section `notRetained`,
  and no leaked references;
- run all nine reference-written clean fixtures, the derived
  `showcase_pk_dv`, and three adversarial fixtures, including the seven
  partitioned Parquet identities and the exact `dynamic_pk`/`pk_dv` outcomes;
  and
- in native local and contained remote UI, navigate Current Revision,
  partition/bucket, changelog/index/DV, bounded raw values, nested Parquet, and
  Query gate with zero source reads on Structure routes.

### 13.4 History and Revision Change acceptance

- exercise 64/65 branches, 128/129 Snapshots, 128/129 Schemas, 256/257 tags,
  256/257 gaps, 512/513 selectors, every 1 MiB root, both 16 MiB pools, and the
  exact strictly-more-than-ten-second/sub-deadline formula;
- prove list/read/re-list/revalidate races discard a whole collection and all
  selectors without blocking a coherent selected Revision;
- prove latest `main` default, latest bound branch, branch-first exact time
  travel, no fallback, no-head local behavior, and explicit remote no-head
  limitation;
- exercise both tag roots, equality/mismatch/drift/expiration, selector-only
  provenance, and the exact post-Open live root;
- prove every selection creates an independent full Session, copies only draft
  text and validated route result, and transfers no Run/Preview/detail/cursor/
  opaque reference/live state;
- prove ordered relationship creation only from one complete Inventory and
  independently admitted same-target/same-branch endpoints; equal, cross-
  branch, independent, different-binding, and layout-only pairs fail;
- lock every legal Revision difference and every forbidden logical/causal
  inference;
- remotely prove one Open/Remote policy, required-freeze reserves, monotonic
  discarded-work ledger, staged closure rollback, fresh Generation on the same
  Connection Revision, and unknown-object rejection; and
- natively verify History → new File Tab, focus/lifetime, Breadcrumb/Outline,
  route fallback, expiration, and Change disappearance when either endpoint
  closes; native and Workspace relationship registries must invalidate the
  same reference and pending pages, while Pane/layout changes do nothing.

### 13.5 Query Scan Account acceptance

- prove the workspace uses one reviewed immutable upstream revision containing
  the public same-pass observer; the current `403a2b2` pin returns
  `notImplemented/samePassObserverUnavailable`, and dependency tests reject a
  fork, path/patch/vendor override, private access, parser, or replan path;
- prove the Cargo direction is `prisena-query <- prisena-paimon <-
  prisena-core`, with no Paimon type/projection in query and no Paimon
  arena/reference constructor/DTO in model;
- use non-Clone consuming prepare → drain → seal states and instrument the
  planned Artifact, contributor, execution, metrics, executed Artifact, and
  seal to observe the same physical-plan `Arc` exactly once;
- exercise matched/changed/indeterminate/notReached at all three legal
  validations, plus planning, contributor prepare/seal, identity-resolution,
  execution, accepted cancellation, dropped future, task abort/panic, and
  after-execution failures; every failure publishes no Run/Account and
  preserves the prior successful Run;
- lock literal Rust/Tauri/TypeScript fixtures to exactly `noPaimonScan`,
  `notImplemented`, `available`, and `notRetained`. Only `available` accepts a
  lease and `claimDeadlineMillis: 30_000`; impossible or unknown combinations fail;
- distinguish a no-Snapshot table (Query disabled, no Run), a final typed plan
  with no Paimon scan (`noPaimonScan`), a Paimon-bound Run without the upstream
  seam (`notImplemented`), a Paimon scan with no predicate, a zero-result
  Paimon scan, a reported zero, `notApplicable`, `notReached`, `notReported`,
  and optional-observer `unavailable`. Planning/execution failure has no
  availability because it has no successful Run;
- exercise `partitioned_buckets` `region='east' AND id=2`, `pk_mor` PK and
  non-PK predicates, `dynamic_pk` HASH presence/planning/runtime distinctions,
  historical non-empty `pk_dv`, `schema_evo age IS NULL`, ORC/Avro planning
  versus reader evidence, and a self-join with distinct typed Scan Instances;
- resolve every planned identity exactly once to Current Revision evidence,
  preserve independent Plan-link coverage, and prove missing/ambiguous links
  publish no Run;
- prove the root is fixed-size and collection pages enforce 100/500/501 without
  cloning/serializing the arena; only Paimon projects the borrowed arena while
  core holds a claimed-lease projection guard and Tauri only serializes;
- prove every root/page completion matches the owning Run Tab, the lease read
  only from its immutable QueryResult, request ID, and root/page key; release
  invalidates pending first, and stale completion cannot repopulate caches;
- exercise 16/17 scans, every collection bound, 50,000/50,001 aggregate items,
  expressions/literals/warnings, 1 MiB core, 16 MiB Account, 256 MiB process,
  and 256/257 Accounts with no eviction or Result changes;
- assert native lease entries contain only Session/Run binding, immutable
  Paimon Account, retained account, and admission token—never QueryResult, SQL,
  Results, Arrow batches, Plan Artifacts, Latest Run, or generic Run state;
- prove the reducer atomically inserts the sole Run Tab in `claiming`, stores a
  lease-free Latest Run summary, then claims. The lease appears nowhere else;
  stale reducer admission immediately releases the provisional reference;
- prove root/pages reject provisional; first/repeated matching claim is
  idempotent; a lost successful claim response retries to `claimed`; native
  expiry alone produces `claimExpired`; and pages never load while claiming or
  expired;
- prove a lost QueryResult/IPC response or claim effect before ownership is
  claimed is reclaimed after the exact 30 seconds by scheduled cleanup and by
  lazy sweep when the timer is suppressed, with one process-charge release;
- prove non-final Run-Tab release retains `releasing` until success, preserves
  the Tab/reference on failure, safely retries a lost response, rejects a
  mismatched active binding, accepts well-formed absent release as a no-op, and
  races claim/deadline/projection with one winner;
- prove final Run-Tab close uses Session teardown without pre-release, and
  Session close, Window close/drop, and process teardown return every lease/
  relationship charge once without WebView cleanup;
- prove no generic Run registry or `close_execution_run` exists, Tab movement
  performs no native mutation, and nested Parquet uses only the existing
  command family; and
- prove one remote Query ledger is shared by all scans/readers, transport
  summary remains distinct from identity observations, and native presentation
  preserves immutable Run route, exact Source Reveal, Plan links, Run Result
  separation, later-Run immutability, and no File-Tab fallback.

### 13.6 Physical Artifact Inspection acceptance

Every family cell requires clean/reference and malformed fixtures, exact
format/version/checksum semantics, local and contained-remote adapters, zero-
I/O retained projection, pre/post drift discard, honest Query independence,
typed terminal capability, and proof that no input becomes a locator/range.
Contract tests exhaust the closed `{ dataFile: FileReference } | {
artifact: PaimonArtifactReference }` union and reject wrong namespace, resolved
family, or family-request variant before dispatch. Active ORC/Avro ordinary
data mints only File References; Parquet remains on its existing commands.

The shared Live gate exercises 100/500/501 items, 256 KiB decoded, 512 KiB
serialized, 64 KiB sample, 4 MiB source, 8 MiB work, five seconds, two Window/
eight process operations, 64 MiB reservations, replacement drain, stale
completion, and prior-result preservation. Remote detail additionally
exercises 64/65 requests, 96/97 attempts, 4/8 MiB source/wire exact/+1, one/
two objects, deadline, cache, revocation, and revision drift.

Family-specific gates include:

- Parquet data/changelog reuse with unchanged Page Introspect and correctly
  labelled Physical File Rows versus Physical Changelog Rows;
- DV magic/version/bounds/length/32- versus 64-bit bitmap/checksum,
  declared-decoded cardinality, stable paged positions, and no key/row claim;
- HASH four-byte alignment, signed big-endian values, declared/observed count,
  and no key/routing/use claim;
- file-index container version/header/columns/families/extents, embedded versus
  external behavior, no arbitrary `read_bytes`, and terminal payload families;
- `.blob` scalar/array/null/placeholder/rolling/malformed index behavior and
  Dedicated Column Values semantics;
- ORC 1k/10k/100k uses the single aggregate population including file/header
  owners and all record kinds, the fixed 100,000 counts and 64/128/64/128 MiB
  shared policy, exact/+1 axes, hard parser rules, and strict `d[23] < 15s`
  release-profile matrix before its three cells activate together; and
- Avro 1k/10k/100k uses Blocks plus its fixed Schema/metadata/warning/string
  axes, the same shared policy, exact/+1 parser/local/remote matrix, and strict
  `d[23] < 15s` before its three cells activate together.

File-Tab reducer tests MUST prove physical detail ownership: starting a request
preserves `committed` while adding `pending`; matching success replaces it;
native `unavailable`, native `notImplemented` with basis/reason, frontend
request `failed`, and `canceled` each preserve committed and record the exact
typed last attempt; stale completion is ignored; and dismissal, navigation,
Tab/Session close clear the exact route-local slot. Tests must prove `failed`
is frontend request state rather than native availability.
`PaimonInspectorData` must contain no detail or cross-Session Revision Change
owner and its expanded Session projection must remain a composed view only.

Vortex/full-text remain feature-disabled, Multivalue remains newer-upstream,
and default-compiled vector/Lumina/`vindex`/Hybrid/build surfaces MUST be proven
uninvoked.

### 13.7 Native presentation matrix

For every completed workflow, the native matrix covers 1440×920 and 1080×700,
system/light/dark, Left/Center/Right/Justify, normal and maximized Panel, both
Pane positions, keyboard-only traversal, VoiceOver-relevant labels, long
source-declared values, 100/500 item pages, terminal states, and clean console/
no horizontal body overflow.

It verifies one visible Evidence Spine owner, bounded default-collapsed Outline,
correct Breadcrumb ancestry, no extra Tool, Preview/Physical entries/Run Result
ownership, explicit Live actions, loading-before-terminal state, focus handoff,
and correct restoration after Tab/Pane/Session closure. Browser Mock repeats
the geometry and interaction cases with explicit mock provenance but does not
replace this matrix.

### 13.8 Remote and shipping boundary

Remote changes run the remaining deterministic contract/adversary unit tests.
The digest-pinned Silo lane (`scripts/ci/run-silo-integration.sh`) that
exercised Open, History/selection, Query Scan, each enabled Detail family,
endpoint stop/restart, object drift, request/attempt/byte/deadline/closure
limits, revocation, and no-write/unknown-object behavior through public
interfaces was removed on 2026-09-26.

A release claim still requires the separate full provider/adversarial matrix,
signed native multi-Window/WKWebView acceptance, real Keychain entitlement,
notarized artifact, shipping-exclusion audit, and delivered-hash verification.
Failure of those gates leaves remote Paimon implemented but not release
accepted and the application local-only.

### 13.9 Documentation cutover

When a phase actually implements behavior, update together:

- `README.md` for the exact current capability and limitations;
- `docs/PRODUCT_MAP.md` for completed/deferred workflows;
- `docs/ARCHITECTURE.md` for actual module interfaces, commands, lifetimes,
  and limits;
- `AGENTS.md` for current counts, invariants, module map, and native smoke;
- `SECURITY.md` for new decoders, residual parser/path risks, and release
  blockers; and
- this document's status table and passed/pending evidence.

Do not rewrite accepted ADR history. If implementation uncovers a contradictory
hard-to-reverse trade-off, record a superseding ADR before changing this
contract.
