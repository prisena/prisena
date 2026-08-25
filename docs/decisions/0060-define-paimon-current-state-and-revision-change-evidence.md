# ADR-0060: Define Paimon current-state and revision-change evidence

- **Status:** Accepted 2026-08-22
- **Implementation:** The Current Revision Account half is implemented in the
  working tree as one immutable retained arena with bounded root/page
  projections and frontend routes. Root schema V2 reports Partition Identity
  and Bucket Coordinate populations independently. Revision Change, History selection, and
  their cross-Session relationship are not implemented. Full native and
  required-size Browser acceptance for Current Revision remains pending
- **Relates to:** ADR-0024's source and decoder provenance, ADR-0025's
  Paimon-native route hierarchy, ADR-0050's atomic Open-time Structure
  Snapshot, ADR-0051's immutable format-native arenas and reference
  namespaces, ADR-0052's complete-closure admission, and ADR-0059's Current
  Revision Account and Revision Change Account workflows
- **Decision owner:** Repository owner
- **Scope:** The revision-bound evidence identities, provenance, membership
  semantics, bounded projections, and legal change derivations for Paimon
  table state. History selection and Session ownership, Query scan evidence,
  physical-artifact depth, numeric retention budgets, and final presentation
  are decided separately.
- **Evidence:** [Pinned capability audit](../research/paimon-deep-inspection-capabilities.md),
  [upstream diagnostic vocabulary](../research/paimon-diagnostic-surfaces.md),
  and the [reference-written fixture matrix](../research/paimon-deep-inspection-fixture-matrix.md)

## Context

The first Paimon slice retains a selected Snapshot and Schema, decoded Manifest
entries, a merged active-file set, provider-readable witnesses, and selected
Parquet child structure. Its presentation still collapses several different
questions. An entry's `drillIn` outcome currently stands in for whether the
entry is active, `indexFileCount` counts Index Manifest occurrences rather than
provider-visible indexes, partition bytes have no typed identity, and complete
decoder-native values have no explanation surface.

The real fixture corpus makes those collapses observable. At the head of
`pk_dv`, retained ADD and DELETE occurrences describe several inactive
identities while two identities remain active; the unavailable drill-in text is
not their membership. `partitioned_buckets` contains seven real Parquet data
files under two partitions and two fixed buckets, but the current slice reports
that no Parquet drill-in exists because it cannot yet resolve partition paths.
`dynamic_pk` stores `bucket=-1` in Schema options while its selected Revision
contains four actual buckets and four HASH Index Manifest entries. `pk_dv`
contains a cardinality-one deletion-vector declaration at Snapshots 4 and 5 but
an empty declaration at the head. `pk_changelog` proves that a changelog artifact
can exist independently from ordinary live data, while absence of such an
artifact would not prove absence of logical changes.

The state model therefore needs to preserve source occurrences, shared decoded
artifacts, format-native identities, semantic membership, child capability,
and query-readability as separate facts. It must also say exactly what a later
Revision Change Account can derive without inventing logical row history,
compaction lineage, or post-Open current state.

## Decision

### Make one Current Revision Account the state root

Every successfully published Paimon Inspection Session owns one **Current
Revision Account**. “Current” means current for that Session's bound Target
Revision: table target, branch, selected Snapshot ID, and exact Schema ID. It
never means wall-clock latest. A later commit changes no retained account;
Open Latest Revision is the operation that may produce another account.

The account is a zero-source-I/O projection of the admitted Open-time Structure
Snapshot. It contains these related but non-interchangeable sections:

| Section | What it establishes | What it does not establish |
| --- | --- | --- |
| Revision roots | The selected Snapshot and exact referenced Schema | A content digest, a byte snapshot, or a still-latest claim |
| Manifest ledger | Which base, delta, and changelog list occurrences reference which decoded Manifest Artifacts and entry occurrences | The ordinary active-file set by itself |
| Paimon Active-file Account | The exact pinned reader's membership result over admitted ordinary base/delta occurrences | Logical table rows, source readability, or child drill-in capability |
| Layout account | Partition identities, bucket coordinates, file-written bucket counts, levels, and physical aggregates over unique active identities | Logical row counts, task balance, or compaction health |
| Changelog account | Which changelog occurrences and physical artifacts were produced for the selected Snapshot | A synthesized row changelog or proof that no logical change occurred |
| Index account | Every selected Index Manifest entry and the ADD entries visible to the pinned provider | Index use, acceleration, result completeness, or payload contents |
| Deletion-vector declarations | Declared range, length, optional cardinality, and any exact association to an active data-file identity | Decoded positions, logical keys, logical deletes, or observed filtering |
| Provider-inventory cross-check | Whether the pinned provider's unfiltered selected-Revision inventory agrees with the Manifest-derived active identities and admitted read closure | A Query Run plan or execution observation |

A section is `available` only when its required retained evidence is complete.
An undecodable Manifest branch, containment rejection, unknown change kind,
or contradictory identity claim remains visible and makes the affected
Manifest-derived section `unavailable` or intrinsic `conflict`. A provider
failure or disagreement leaves those membership outcomes unchanged, gives only
the provider-inventory cross-check an `unavailable` or `disagrees` result, and
disables Query. The product must not present a surviving subset as the complete
current state. Genuine absence is an empty collection or absent optional
field, not `notImplemented`.

The existing Open and Query gates remain unchanged. Missing Snapshot/Schema,
coherence, complete-closure, containment, or required-capacity evidence can
refuse publication. A damaged optional branch or whole-table correctness
conflict may leave the retained structure inspectable while Query is disabled.

### Preserve occurrence, artifact, and identity as separate layers

The ordinary and changelog Manifest graph has this relationship:

```text
selected Snapshot
  -> one declaring Manifest List name and role
  -> Manifest Occurrence Reference (one source-list ordinal)
  -> Paimon Manifest Artifact (one shared decoded file)
  -> Paimon Manifest Entry Occurrence (one source-entry ordinal)
  -> Paimon Data File Identity (one interned native identity)
  -> Paimon Data File Identity Reference (one pure evidence address)
```

- A Manifest Occurrence Reference preserves its declaring list, base/delta/
  changelog role, source-list ordinal, complete `ManifestFileMeta`, and shared
  Artifact relationship. Repeated occurrences never collapse even when they
  reference the same Artifact.
- A Paimon Manifest Artifact is decoded once and shared. Its identity is scoped
  to the retained Target Revision and source observation; it is not a content
  digest. Across Revisions it has a same-Artifact comparison key only when both
  accounts belong to the same table and branch, the format-native file name is
  equal, and their exact artifact witnesses are comparable and equal. Its
  entries preserve decoder order.
- A Paimon Manifest Entry Occurrence is identified by its Artifact and source
  ordinal. It retains its ADD or DELETE kind, role, complete decoder-native
  value, and link to one native identity when containment admitted that claim.
  Repeated or netted-out occurrences remain evidence.
- A Paimon Data File Identity is exactly the pinned format identity: partition
  bytes, bucket, level, file name, extra files, embedded index, and external
  path. File size, row count, statistics, write Schema, and timestamps remain
  evidence about an occurrence; they do not silently widen identity.
- For one native identity, remove only occurrence provenance and source
  ordinal, then compare every complete normalized decoder-native
  `DataFileMeta`. Any non-identity difference is intrinsic `conflict`;
  Prisena performs no reconciliation and never chooses first, last, or
  provider-visible occurrence as truth.

Every contained retained Paimon Data File Identity receives one opaque,
process-local, Session- and Revision-scoped **Paimon Data File Identity
Reference**. It is a pure evidence address shared by every occurrence of that
identity. It authorizes no source I/O and accepts no path, object key, or byte
range.

This new reference is deliberately distinct from a File Reference. A File
Reference remains the capability-bearing address for a validated active child
whose selected physical-detail slice admitted a nested subject. An active
partitioned, ORC, Avro, changelog, or otherwise deliberately non-drillable file
can therefore have a Paimon Data File Identity Reference without a File
Reference. Query scan evidence must link to the former; physical drill-in uses
the latter. DELETE, inactive, rejected, and conflicting identities never gain
child authority merely because they have evidence identity.

Artifact, entry-occurrence, data-identity, partition, bucket, index-entry, and
deletion-vector references use distinct opaque namespaces. None resolves as
another kind. Source ordinal, display row, filename, path, and paging offset
are never substitutes for a reference.

### Define the Paimon Active-file Account with the exact pinned semantics

Only admitted **base** and **delta** Manifest Entry Occurrences participate in
the ordinary Paimon Active-file Account. Changelog entries and Index Manifest entries
remain separate evidence planes.

For the exact pinned `paimon` `0.4.0` revision, the membership algorithm is:

1. collect the complete set of valid native identities claimed by DELETE
   occurrences;
2. collect distinct valid identities claimed by ADD occurrences; and
3. retain as active only ADD identities absent from the DELETE set.

The algorithm is order-independent at this pin. Duplicate active ADD
occurrences share one identity result, evidence reference, and—where admitted—
File Reference only when their complete normalized non-identity
`DataFileMeta` agrees. Otherwise the identity is intrinsic `conflict`. A
matching DELETE nets out every ADD occurrence of that exact identity. The
account never invents a one-to-one “this DELETE canceled this ADD” pairing.

Each admitted ordinary identity has one membership outcome:

| Outcome | Meaning |
| --- | --- |
| `active` | At least one ADD claim exists, no matching DELETE identity exists, and the complete Manifest ledger contains no intrinsic identity/metadata/path contradiction. |
| `inactive` | A matching DELETE identity removes the identity from the selected Revision's ordinary active set; DELETE-only identities are retained with the same outcome. |
| `conflict` | An unknown kind, any complete normalized non-identity `DataFileMeta` difference for one native identity, or distinct active identities resolving to one physical path prevents an unambiguous Manifest-ledger result. |

Occurrence kind and identity membership stay visible together. A DELETE entry
is a retained DELETE claim linked to an inactive identity; it is not relabelled
as an active file. An inactive ADD is not `notImplemented`. `notImplemented`
is reserved for a deliberate product capability cut such as missing physical
drill-in, and Structure Availability remains separate from membership.

The exact pinned provider independently inventories its unfiltered selected
Revision. Its identity set and provider-readable closure are cross-check
evidence, not the source of Manifest membership. Agreement yields an explicit
`agrees` result. Failure to plan, an unmatched provider-only or Manifest-only
identity, missing input, or rejected path yields `unavailable` or `disagrees`,
names bounded identity references where possible, and disables Query. It never
changes a Manifest-ledger identity's `active`, `inactive`, or intrinsic
`conflict` outcome and must not replace that result with whichever side
happened to be readable.

### Give partitions and buckets revision-scoped semantic identities

A **Paimon Partition Identity** consists of the exact retained partition
`BinaryRow`, the selected Schema's ordered partition field IDs and types, and
the typed tuple when decoding succeeds. Raw bytes remain authority; typed
values are decoder-derived. Human directory spelling and a provider bucket
path are not the identity, and a remote object key never crosses IPC.

Typed partition decoding carries its own disposition. A decoding failure or
missing compatible Schema preserves the raw BinaryRow and reports typed values
as unavailable; it does not substitute a path string. Cross-Revision partition
alignment is exact only when stable field IDs and types are compatible. Raw
byte equality without proven Schema compatibility is insufficient.

A **Paimon Bucket Coordinate** is revision-scoped and combines the Partition
Identity, effective bucket mode, actual bucket ID, and the entry's
file-written `totalBuckets`. The bucket ID is not the bucket count. Fixed,
dynamic, postpone, and unaware-bucket append modes remain distinct:

- fixed mode comes from the persisted Schema options and reports its actual
  bucket IDs and file-written totals;
- dynamic mode requires primary-key table semantics plus `bucket=-1`; HASH
  Index Manifest evidence may describe routing coverage but is not itself the
  bucket mode;
- append-table `bucket=-1` is unaware-bucket layout, not dynamic primary-key
  mode; and
- postpone mode remains unavailable unless a coherent admitted Revision and
  logical-row oracle exist. The failed fixture probe is not positive evidence.

Partition, bucket, level, file, byte, physical-record, delete-record, and
sequence aggregates count each unique active Paimon Data File Identity once.
They retain their units and coverage. Snapshot `totalRecordCount`, file
`rowCount`, and these aggregates are physical, pre-merge facts and must never be
labelled as logical table row counts.

LSM level and `file_source` are physical layout evidence. Current state may
show per-file levels, level histograms, sequence/key ranges, delete-record
counts, and `rawConvertible` provider derivation where it was actually
retained. It may not turn a high L0 count into a stalled-compaction diagnosis or
ETA.

Typed value/key statistics bind to stable field IDs and the file's exact write
Schema. `schema_evo` demonstrates why the selected Schema alone is not enough.
If that historical Schema is not admitted, a typed bound is `unknown` or
`unavailable`; `None` is never presented as a proven absence of min/max.
Complete raw `BinaryRow`/null-count evidence remains available under its own
provenance and bounded projection.

### Keep changelog, index, and deletion evidence separate

Changelog Manifest occurrences reuse the Manifest Artifact, Entry Occurrence,
and Data File Identity model, but they never participate in the ordinary
Paimon Active-file Account. They form a **Paimon Changelog Account** for physical change
artifacts produced by the selected Snapshot. Counts and ADD/DELETE kinds remain
physical artifact evidence. No changelog artifact means only that none was
declared for that Snapshot; it does not mean no logical row changed.

The Snapshot's `indexManifest` identifies one Paimon Index Manifest Artifact
whose retained entries form the **Paimon Index Account**.
Each decoded source position is one **Paimon Index Entry Occurrence** with a
separate opaque reference, ADD/DELETE kind, partition, bucket, version, index
type, index-file metadata, declared DV ranges, and global-index metadata. The
complete decoder order and all occurrences are retained.

At the pinned revision, provider-visible index entries are exactly the ADD
occurrences selected by the provider for the relevant consumer. Prisena
therefore reports occurrence count and provider-visible ADD count separately;
it does not call the current `indexFileCount` an active-index count, does not
deduplicate or replay DELETE entries under an invented algorithm, and does not
infer use from visibility.

A **Deletion Vector Declaration** is one decoded range occurrence within an
Index Entry Occurrence: index artifact and entry reference, range ordinal,
declared data-file name, offset, length, optional cardinality, and—only when the
provider plan proves it—an exact Paimon Data File Identity Reference. A
filename-only match is insufficient when several retained identities could
share that name. Ambiguous association is `conflict`, not a guessed link.

The declaration proves metadata only. Payload positions require the separately
selected physical decoder and guarded source read or Open capture. Cardinality
counts physical positions, not primary keys or logical deleted rows. An empty
range list is real empty declared state, not unavailable capability. HASH,
deletion-vector, global-index, and future index-type strings retain their native
type and coverage; presence does not prove a Query used them.

### Label raw, decoder-native, and derived provenance

Every evidence item declares one of these provenance classes and links to its
supporting references:

| Provenance | Authority and required label |
| --- | --- |
| Source artifact | Exact selected Snapshot or Schema JSON bytes from the bound Revision. Authoritative for what that file states; still not a content digest or byte snapshot. |
| Decoder-native | Manifest List, Manifest, Index Manifest, `BinaryRow`, statistics, or other values produced by the exact pinned decoder. Label crate version and immutable source revision. Decoder-native JSON is not source-raw Avro. |
| Account-derived | Active/inactive/conflict membership, typed partition values, aggregates, and Revision differences computed only from retained evidence. Label algorithm/projection version, coverage, and supporting references. |
| Provider-derived | The exact pinned provider's unfiltered inventory or later Run-owned planning evidence. It is a Paimon interpretation, not persisted artifact authority or execution telemetry. |

Selected Snapshot and Schema JSON, complete decoder-native Manifest and Index
entry values, raw partition/statistic bytes, and other large retained values
stay complete in the native arena. Ordinary DTOs carry a bounded preview,
complete length, truncation state, and an opaque Retained Value Reference.
Additional windows use the existing retained-value projection and perform zero
source I/O. The WebView never receives an unbounded fallback.

Source-declared names and rejected metadata remain evidence under the existing
containment decision, but a projection never adds a resolved canonical path,
bucket/prefix/object key, provider bucket path, Object Revision, signed address,
or source byte range. Complete native retention does not relax the guarded
remote boundary.

Raw Avro container bytes are not required to make decoded Manifest semantics
authoritative at the labelled decoder revision. If Physical Artifact
Inspection later retains an Avro container, that is separate container evidence
and never replaces the decoder-native semantic account.

### Page complete retained collections without making position identity

Manifest occurrences, Manifest Artifacts, Manifest Entry Occurrences, Data
File Identities, partitions, bucket coordinates, Index Entry Occurrences, DV
declarations, and Revision differences are complete retained collections or a
terminal typed outcome. None is cap-truncated and shown as complete.

Use the existing bounded Paimon structure-page contract: a caller requests an
offset and bounded limit, the native projection caps one page at 500 items, and
the response carries status, effective offset/limit, total, items, and coverage
or terminal reason. The numeric retained-value window remains governed by the
frozen Open Budget Policy. A later budget decision may add axes but may not
change these semantics.

Ordering is deterministic:

- Manifest occurrences use Snapshot list role and source-list ordinal;
- Artifact entries and Index Manifest entries use decoder source ordinal;
- identity and layout summaries use the complete native binary identity order;
  and
- Revision differences use their explicit semantic alignment key.

Paging offset and source ordinal are presentation coordinates, not durable
identity. Every cross-page or cross-workflow link resolves an opaque typed
reference. References are stable only for the immutable Session and Target
Revision that minted them; reopening an equal Revision mints independent
references.

### Derive a Revision Change Account only from two admitted accounts

A **Revision Change Account** is a pure, zero-source-I/O derivation over an
explicit baseline Current Revision Account and subject Current Revision
Account. The history-selection decision owns how those accounts are obtained
and whether they use separate Sessions or a future Comparison relationship.
This ADR requires both to be independently admitted and forbids the diff from
silently reading historical files.

Each difference section carries baseline and subject Target Revisions,
alignment rule, provenance, completeness, and unavailable/conflict coverage.
An unavailable section does not substitute zero. The following derivations are
legal:

| Difference | Alignment and legal claim |
| --- | --- |
| Snapshot declaration | Compare exact typed fields and raw-authority links; record physical counts with units. Snapshot ID ordering is revision order on the proven branch, not business version or transaction count. |
| Schema evolution | Align fields by stable field ID; report add/remove/rename/type/nullability/description changes, key definitions, and persisted option changes. Same name with a different field ID is remove plus add. |
| Manifest evidence | Compare same-Artifact observations only by the exact Artifact comparison key, then compare occurrence multisets by role, normalized complete `ManifestFileMeta`, Artifact comparison key, and multiplicity. Opaque references and ordinals never align across Revisions. |
| Data-file membership | Align exact full Paimon Data File Identities and report active/inactive/conflict transitions plus added/removed/unchanged identity sets. File Reference and paging ordinal never align Revisions. |
| Layout | Align compatible Partition Identities and Bucket Coordinates; report physical files/bytes/records, bucket totals, level histograms, sequence ranges, and declared delete-record deltas with coverage. |
| Compaction evidence | Report Snapshot commit kind, active identity additions/removals, level and `file_source` distributions, and exact same-name observations only as contextual evidence. Do not pair inputs with outputs. |
| Changelog evidence | Report declared changelog list/artifact/occurrence additions and physical counts. Logical row-kind changes require separately retained changelog rows. |
| Index and DV evidence | Compare exact normalized decoder-native Index Entry multisets and DV declarations under the exact keys below. Report declared range/cardinality transitions without claiming payload contents or use. |
| Typed statistics | Align by stable field ID only when both exact write Schemas and compatible types are retained; otherwise report unknown/unavailable, never a fabricated bound. |

Cross-Revision alignment obeys these exact rules:

- A Manifest or Index Manifest Artifact comparison key is same Table Format
  Target, same branch, equal format-native file name, and comparable equal
  exact artifact witnesses. Witnesses are comparable only when their schemes
  and source scopes make equality meaningful. A different name, unequal
  witness, or incomparable witness does not establish the same Artifact; file
  name alone is never enough.
- Manifest occurrences compare as a multiset of `(role, normalized complete
  ManifestFileMeta, Artifact comparison key)` plus exact multiplicity. Source
  ordinal and Manifest Occurrence Reference remain Revision-local and never
  enter the key. If the Artifact key is unavailable, that occurrence is
  unavailable for exact alignment rather than guessed equal.
- An Index Entry comparison key is its comparable Index Manifest Artifact key
  plus its complete normalized decoder-native value, including every
  index-file metadata field. Entries compare as an exact multiset of that key
  with exact multiplicity. Index Entry references and ordinals never align
  across Revisions.
- DV declarations compare only within parent Index Entry multisets already
  aligned by that complete key and multiplicity. Within one aligned parent,
  the DV comparison key is the resolved full Paimon Data File Identity plus
  the exact `(offset, length, optional cardinality)` range tuple, and the
  declarations again compare as a multiset with exact multiplicity; native
  index type and all other index-file metadata are already part of the parent
  key. When metadata provides only a declared data-file name, that is weak
  context: no exact DV alignment exists until it resolves uniquely to the full
  identity. A collision, multiple possible identities, unequal duplicate
  value, unavailable parent comparison, or multiplicity difference is
  `conflict` or `unavailable`, never last-wins.
- No opaque Session reference—Manifest Occurrence Reference, identity
  reference, File Reference, Index Entry reference, or retained-value
  reference—participates in cross-Revision alignment.

Equal Paimon Data File Identities across accounts establish equality under the
format-native identity model, not byte-content equality. If non-identity
metadata differs for an equal identity, the result is `conflict`. A level
change changes the native identity and therefore appears as removal plus
addition; a same filename may be shown as a weak observation but never as
compaction lineage.

Calling the result “evolution” additionally requires a proven same-table,
ordered Revision relationship supplied by the history-selection contract.
Otherwise the same derived shape is only a structural difference and belongs
to a future explicit Comparison relationship.

### Keep unsupported conclusions explicit

Neither a Current Revision Account nor a Revision Change Account may infer:

- post-Open latest state, wall-clock current state, or source bytes remaining
  readable;
- logical table row count from Snapshot/file physical counts;
- which physical record wins a primary-key merge from summaries alone;
- row before/after changes when no changelog rows were retained;
- a one-to-one ADD/DELETE pairing or exact compaction input/output lineage;
- compaction job identity, queue state, debt severity, progress, or ETA;
- logical deleted keys from delete-record counts or DV cardinality;
- DV positions without decoding the declared payload;
- index use, pruning, coverage completeness, or query acceleration from index
  presence;
- Query-specific planned files, actual opened files, runtime pruning, bytes,
  rows, timing, or cache behavior;
- ORC, Avro, changelog, index, or DV payload structure that was not actually
  retained or read; or
- byte/content equality from a path, name, Target Revision, or Revision
  Witness.

These are terminal causal limits, not fixture gaps to fill with heuristics.

## Fixture consequences

The implementation specification must lock the model against the tracked
reference-written fixtures:

- `schema_evo` Snapshot 1 binds Schema 0 and Snapshot 2 binds Schema 1; field
  ID 2 (`age`) is an addition. Old-file typed statistics require Schema 0.
  Logical NULL synthesis belongs to Query evidence, not the state account.
- `partitioned_buckets` has typed partition values `east` and `west`, fixed
  bucket IDs 0 and 1 under each, seven active Parquet identities, 15 physical
  records at the head, and 12 logical rows. Missing partition-path drill-in is
  `notImplemented`; it may not relabel the files as non-Parquet or inactive.
- `dynamic_pk` combines a primary key, persisted `bucket=-1`, actual buckets
  0–3, and four provider-visible HASH Index Entry Occurrences. Append-table
  unaware-bucket `-1` remains a different mode, and HASH presence is not use.
- `pk_dv` Snapshots 4/5 declare one DV range with cardinality 1, while the
  selected head's successor Index Manifest contains an empty range list. A
  Revision change may report that declaration transition but not a logical row
  restoration or observed mask.
- `pk_changelog` Snapshot 3 names a Changelog Manifest List and one Avro
  changelog child. The reference `$audit_log` oracle proves `+I`, `+U`, and
  `-D`, but those row kinds become product evidence only if the exact rows are
  admitted; metadata alone proves only the produced artifact.
- `pk_dv` and the primary-key fixtures exercise duplicate, ADD, DELETE,
  inactive, level, and active identity outcomes without a causal pairing.
- adversarial Manifest-list, Manifest-name, and data-file fixtures must retain
  their rejected/unavailable evidence, disable Query as required, and never
  project the admitted remainder as a complete Paimon Active-file Account.

## Consequences

The Current Revision Account becomes a deep format-native module interface:
presentation can ask what the selected Revision contains without reconstructing
membership, partition meaning, index state, or provenance. Query Scan Account
can link every planned ordinary file to a Paimon Data File Identity Reference,
including partitioned, ORC, and Avro files, while retaining File Reference as a
separate child capability.

The cost is additional retained references, complete Index Manifest entries,
typed partition/stat projections, status-bearing accounts, and per-section
coverage. Those bytes and counts must be measured and admitted by the later
budget ticket; this ADR chooses no new numeric default. The final specification
must preserve local and contained S3-compatible semantics, never exposing
remote object addresses.

History selection remains responsible for obtaining immutable accounts. Query
scan explanation remains Run-owned. Physical-detail decisions remain
responsible for ORC/Avro/changelog/index/DV payload decoders. Presentation may
choose navigation and density, but it cannot collapse the identities or status
planes fixed here.

## Alternatives considered

### Treat each Manifest row as a current file

Rejected. Occurrences are claims, duplicates and DELETEs remain evidence, and
the active set exists only after the exact pinned merge semantics run.

### Use File Reference as every file identity

Rejected. It would grant or imply child capability for partitioned,
non-Parquet, inactive, and conflicting evidence and would leave Query planning
unable to link non-drillable active files honestly. Pure evidence identity and
source capability are separate references.

### Use filenames or resolved paths as stable identities

Rejected. Full Paimon identity includes partition, bucket, level, sidecars,
embedded index, and external path; distinct identities may resolve to one path.
Remote paths must also remain native-only.

### Present provider inventory as the active-file authority

Rejected. It is an independent Paimon-owned cross-check and query-readability
input. Replacing the Manifest ledger with it would erase occurrence provenance
and make disagreement invisible.

### Show one generic index count and one delete count

Rejected. Occurrences, provider-visible ADD entries, file delete records, DV
cardinality, manifest DELETEs, and changelog delete rows answer different
questions.

### Compute logical row or compaction lineage diffs from metadata

Rejected. The persisted evidence does not encode those conclusions. A useful
physical Revision Change Account is preferable to a confident but fabricated
business-history account.
