# Paimon Table Target specification

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Implemented, starting at commit `93761c5` (`git log --oneline
  93761c5^..`). The frontend, Rust, and adversarial-fixture gates of section 11
  pass. This document remains the record of what was specified and is not
  rewritten to narrate the implementation. Where the implementation departed
  from what is specified here, the departure is recorded as an amendment on the
  owning ADR rather than edited into this text — section 7.2's degradation rule
  is one such case, amended on ADR-0024.
- **Date:** 2026-08-07
- **Decisions assembled:** ADR-0021 through ADR-0028
- **Supporting evidence:** `docs/research/paimon-rust-crate-capabilities.md`,
  `docs/research/datafusion-upgrade-path-and-page-scanner-risk.md`,
  `docs/research/paimon-fixture-generation.md`,
  `docs/research/paimon-snapshot-correctness-verification.md`

> **Current amendment (2026-08-14):** ADR-0050 through ADR-0052 supersede
> sections 4.2, 4.3, and the old partial/budget lifecycle below. Open now
> selects one Snapshot first, loads that Snapshot's exact referenced Schema,
> retains the complete admitted Manifest graph and active-file decisions, and
> captures every unique active Parquet child's structure before atomic Session
> publication. Structure and Retained Value routes perform zero later source
> reads, even after expiration; Preview, Page Detail, Query, refresh, and a
> separate-target Open remain live. Child reads validate the bound Snapshot and
> child witness; Query checks the complete retained provider inventory — roots,
> artifacts, primary data, sidecars, active-file Schemas, deletion vectors, and
> index files — before and after execution. A versioned policy supplies
> all adjustable Open defaults and process admission for future settings UI.
> The original first-slice text remains below as historical specification.

> **Deep-inspection amendment (2026-08-24):**
> [Paimon Deep Inspection](PAIMON_DEEP_INSPECTION.md) Phase 0 and Phase 1 now
> extend this baseline in the working tree. Open Budget V2, Remote Read V2,
> typed capability/coverage contracts, and exact closure accounting are in
> place; one immutable Current Revision Account now owns the complete
> occurrence/artifact/entry/identity model, active-file membership, typed
> partition/bucket/layout, changelog, Index, DV, statistics, provider
> cross-check, and bounded retained values. The complete Browser/native/release
> acceptance is still pending. History/Revision Change, an available same-pass
> Query Scan Account, and Physical Artifact Detail remain unimplemented. Those
> facts supersede the corresponding open items in section 13 without rewriting
> this first-slice record.

This document is the single reference an implementation effort works from. Every
decision it states is already accepted; where it fixes a number that no ADR
fixed, the number is marked as a first-slice value chosen against existing
limits and open to revision under measurement.

## 1. Scope

Open a local or contained S3-compatible Apache Paimon table directory as one
revision-bound Inspection Target. Local tables enter through the native picker
or Explorer; remote tables enter only through a committed Mounted Root and
on-demand guarded recognition. Bind the Target to the latest
`main`-branch snapshot. Present Paimon-native structure down into its Parquet
data files, reusing the existing Parquet structure routes. Register it read-only
as the fixed table `data` and query it with snapshot-correct semantics.

### In scope

- One local filesystem path or one table-rooted remote object closure per Session.
- Append-only and primary-key tables, deletion vectors, and schema evolution,
  all queryable when the current amendment's complete provider closure is
  available, without a separate format-support staged gate.
- Structure evidence from snapshot through manifests to data files.
- Drill-in and inline preview for Parquet-backed data files.
- ORC-backed tables are queryable at the table level.

### Not in scope

- Catalogs of any kind and writes of any kind.
- Remote storage other than the contained S3-compatible adapter is not in
  scope. The adapter does not enable Paimon `storage-s3`; it injects Prisena's
  table-rooted, revision-guarding, read-only Operator. The automated remote
  Silo acceptance evidence as of 2026-09-08 covers exact logical rows,
  predicates and aggregates for append-only, PK merge, completed/non-empty DV,
  schema evolution and ORC fixtures, with SQL computed locally. The matching
  deterministic HTTP matrix also passes; broader provider/native coverage
  remains a release gate. See [the query acceptance plan](PAIMON_REMOTE_QUERY_PLAN.md).
- Drill-in and inline preview for ORC- and Avro-backed data files.
- Branch and tag selection, historical snapshots, snapshot-history browsing.
- Explorer auto-detection of table directories. *Implemented after this
  specification was written; see the amendment to ADR-0021.*
- Table-index and data-file-index binary content.
- Loose-file directory-backed datasets, which remain deferred product scope.

## 2. Vocabulary

Two terms in `CONTEXT.md` carry this work and must be used exactly.

**Table Format Target** — an Inspection Target whose resolved subject is a
self-describing table directory. The table, not any file beneath it, is the
subject.

**Physical File Rows** — the rows as one data file stores them, before merge,
delete-marker application, deletion-vector masking, or schema-evolution mapping,
including system columns. Evidence about the file, not the table's rows.

## 3. Dependencies

Pin `paimon` and `paimon-datafusion` together to immutable community revision
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` (version `0.4.0`) with default features.
Keep DataFusion at `54.1.0`; no engine upgrade is required. Raise the minimum
Rust version from 1.88 to 1.91. `Cargo.lock` fixes the resolved graph as usual.

Two self-imposed call constraints follow from the security review and must be
enforced by review and by test on this implemented local path:

- Construct no REST catalog, no REST environment, and no Paimon-owned cloud
  FileIO. Local tables use filesystem FileIO; remote tables wrap only the
  caller-owned Operator from `remote_access`. Every Table keeps `rest_env: None`.
- Call no vector-search, hybrid-search, full-text, or index-build builder, and
  register no user-defined table functions through the crate's SQL context.

`reqwest` and `libloading` are linked and unreachable on this path. Neither can
be removed by feature selection; `paimon-datafusion` restores default features
through Cargo's feature unification regardless of what the application declares.

The remote implementation does not relax these constraints by selecting the
dependency's cloud FileIO. Its caller-supplied FileIO freezes one contained
positive/negative object closure and refuses every unknown path and mutation.

## 4. Target identity and Session lifecycle

### 4.1 Target Revision

```
canonical table directory + branch + snapshot ID + schema ID
```

Scheme-qualified, carrying **no** directory timestamp or size stamp. A committed
snapshot is immutable, so the snapshot ID is the commit identity. This is a
composite identity, not a hash: never describe it as a content digest.

### 4.2 Open

Ordered, and each name is validated before the file it names is read:

1. Probe: the directory is a Paimon table if `schema/schema-N` exists. Otherwise
   fail with "not a Paimon table".
2. Read the latest schema through `SchemaManager::latest`.
3. Read the latest snapshot pointer and its snapshot file. A table with **no**
   snapshot opens successfully; Overview records the absence and query is
   disabled.
4. Perform the validated walk (section 5), which both enforces containment and
   produces structure evidence.
5. Pin the table with `copy_with_time_travel({"scan.snapshot-id": <id>})` and
   assert `has_resolved_travel_snapshot()`. `copy_with_time_travel` is async.
6. Retain on the Session: the pinned table, the walk result, the snapshot JSON
   text, the schema, and the containment outcome.

The open path takes an internal revision selector with exactly one implemented
variant, latest-on-`main`. Adding tags or historical snapshots later must extend
that selector without changing the Revision's shape.

### 4.3 Validation on later native calls

Check only that the bound snapshot file still exists. If it is gone, reject the
call naming snapshot expiration as the cause. Cached evidence stays visible under
its old Revision label and is never silently refreshed or relabelled. Files that
disappear after the walk surface as unavailable evidence where they are read;
they are not pre-scanned on every call.

**A concurrent writer committing new snapshots does not invalidate an open Paimon
Session.** This differs from the Parquet Session, which a concurrent change does
invalidate. State this difference in user-facing and developer documentation
rather than leaving it to be inferred.

### 4.4 Open Latest Revision

Re-resolve the latest snapshot for the stored table directory and create a **new**
Session. Copy the SQL draft. Copy a File route only after revalidating it against
the new snapshot; manifest names differ per snapshot, so the usual outcome is
Overview. Never copy the Latest Run.

### 4.5 Close

Unchanged: release only the named Session, and only after its final File or Run
Tab closes. Additionally release the pinned table and the retained walk.

## 5. Containment

The crate follows manifest-supplied paths without confinement, and physical
confinement is unavailable: `FileIO` is a concrete struct, `Storage` is an enum
fixed at build time, and the local backend's root is hardcoded. Containment is
therefore **temporal, not physical**. Do not describe this gate as a sandbox.

### 5.1 Rules

Validate by allowlist, never by blocklist. A referenced name is accepted only if
all hold:

- it is non-empty and is neither `.` nor `..`;
- it contains no `/` or `\`;
- every character is ASCII alphanumeric, `.`, `_`, or `-`;
- it resolves to the directory the snapshot's own structure predicts.

A present `_EXTERNAL_PATH` on a data file is a violation in this slice.

Names validated: manifest-list names from the snapshot, manifest names from each
list, and data, changelog, deletion-vector, and index file names from each entry.

### 5.2 Outcomes

| Condition | Structure | Query |
| --- | --- | --- |
| Walk complete, no violation | Full evidence | Enabled |
| Walk complete, violations present | Offending entries listed in an explicit rejected state, showing the rejected path verbatim | **Disabled**, with the reason |
| Walk exceeded its bound | Evidence for the entries walked, marked validated-through-N | **Disabled**, with the reason |

Excluding offending files and querying the rest is forbidden: it returns quietly
wrong results.

### 5.3 What is not defended

- **Symlinks.** A validated plain name may still be a symlink out of the subtree.
  Path-based containment is an existing documented application limitation and
  release blocker; its fix is descriptor-relative, no-follow traversal across the
  whole native layer.
- **Denial of service.** Manifest Avro decoding is unbounded in decompressed size
  and preallocates from an attacker-supplied entry count, so a malicious manifest
  can abort the process and take other open Sessions with it. Accepted, not a
  release blocker, and part of the recorded upstream report.

### 5.4 Release blocker

No release may claim Paimon support until this gate exists. That is the condition
under which ADR-0022 adopted the crates.

## 6. Contracts

### 6.1 The seam

The seam sits at the Session. The shared deep module is the Session registry and
its protocol: open, close, Revision validation, refresh, bounded paging, the
preview envelope, and containment. Format-native evidence modules stay
format-native behind it. Do not introduce a universal structure-node command.

### 6.2 Target kind

Opening returns a Session reference carrying its target kind. `FileOverview`
becomes a union discriminated by that kind. The frontend routes on the
discriminator and must never infer a target's kind from which fields are present.
`api.ts` normalizers reject unknown target kinds as they already reject unknown
entry kinds.

### 6.3 File Reference

An opaque, process-local reference resolved by the Session, identifying one
physical file within it.

- Parquet Session: absent means the Session's own file.
- Paimon Session: identifies one data file, and **can be minted only by the
  validated walk**.

The five Parquet structure commands take it as one optional parameter and reuse
their implementations unchanged. Because no other code path can produce a
reference, containment extends to drill-in by construction. A reference that did
not come from the validated walk must be rejected, and that rejection must be
tested.

### 6.4 Commands

Existing, gaining an optional File Reference: `get_row_groups`,
`get_column_chunks`, `get_parquet_pages`, `preview_parquet_data`,
`get_parquet_page_detail`.

Existing, gaining target-kind dispatch: `open_latest_revision`,
`close_inspection_session`, `run_query`.

New:

| Command | Purpose |
| --- | --- |
| `pick_paimon_table` | Native directory picker; probes, opens, walks, pins, creates the Session |
| `get_paimon_manifests` | Paged manifests of the bound snapshot with their per-manifest statistics |
| `get_paimon_manifest_entries` | Paged entries of one manifest |
| `preview_paimon_file_rows` | Physical File Rows for one data file, addressed by File Reference |

Every new command is registered explicitly and receives only the permissions it
needs. *Superseded by the amendment to ADR-0021: the Workspace entry kind gained
a Paimon table candidate, and a discovered table directory activates as a Table
Format Target while a separate control still discloses its files.*

### 6.5 Frontend types

```ts
type FileRoute =
  | { kind: "parquetFile"; page: ParquetFileRoute }
  | { kind: "paimonTable"; page: PaimonTableRoute };

// within PaimonTableRoute
//   { page: "data-file"; entry: …; within: ParquetFileRoute | null }
```

`InspectorData` and `InspectorActions` are discriminated by target kind, not
widened with optional fields. Components that render Parquet levels are reused
for the nested route.

## 7. Routes and evidence

| Root | Route | Question answered | Evidence |
| --- | --- | --- | --- |
| File | Overview | Which table, bound to which snapshot? | Table directory path, Target Revision, commit kind, record counts, options, containment status |
| File | Snapshot | What does this snapshot declare? | Every snapshot field plus the snapshot file's own JSON text |
| File | Schema | What shape does the current schema have? | Fields with field IDs, primary keys, partition keys, types |
| File | Manifests | Which manifests constitute this snapshot? | Base, delta, and changelog lists plus the index manifest; per manifest the size, added and deleted file counts, schema ID, partition statistics, and bucket and level ranges |
| File | Manifests / Manifest | Which file changes does one manifest record? | Paged entries: ADD or DELETE kind, partition, bucket, level, row count, delete row count, sequence range, schema ID |
| File | Manifest / Data file | What does one data file declare? | Every `DataFileMeta` field: min and max key, key and value statistics, sequence range, level, creation time, delete row count, embedded index, external path |
| File | Data file / Parquet levels | How is this Parquet file organised? | The existing Row Groups, Column Chunk, and Page routes, unchanged |
| Query | Query | What read-only SQL should run? | Unchanged from the Parquet path |

Partition and bucket are attributes of an entry, not route levels. One Structure
View only in this slice.

### 7.1 Evidence provenance

Snapshot and schema JSON text is the file's own and is authoritative. Manifest
records are **decoder output** at the crate's pinned version and must be labelled
as such; there is no human-meaningful raw form for Avro records, and calling
decoder output raw would misstate provenance.

`ManifestEntry::kind()` and `bucket()` are `pub(crate)`. Read them through the
type's derived serde model (`_KIND`, `_BUCKET`). Do not parse `Debug` output.

### 7.2 Degradation

A snapshot or schema whose typed parsing fails still shows its JSON text. A
manifest that fails to decode becomes an explicit unavailable state on that part
of the structure, not a failed open. Inspecting a damaged table is a purpose of
the tool. Query is unaffected by this leniency: an undecodable manifest cannot be
validated, so the whole-table refusal of section 5.2 applies.

### 7.3 Inline preview

ADR-0110 and ADR-0114 provide local and contained remote logical Preview at the table, Snapshot, bound Schema,
Current Revision, data membership and layout root, and at an exact retained
Partition or Bucket Coordinate. These scopes apply the pinned native reader's
merge/delete/DV/schema semantics. They create no Query Run. Metadata-only
Manifest, Index, Changelog and DV routes keep their own evidence surfaces.
Reader Support describes build capabilities and therefore has no row Preview.
See ADR-0110 through ADR-0114 for pagination, source validation and response bounds.
Logical Preview defaults to 50 rows, caps offsets at 500, reports a busy execution
gate immediately, and says “more rows” until the total is known. At the offset
boundary the next step closes and directs larger scans to Query.
Complete native splits are read in stable sequence, and shortened windows
return to actual visited offsets. Synchronous before/after source validation
runs off the async workers and retains the execution gate until it completes.
Remote Preview reconstructs the exact pinned table through a fresh `LiveRead`
closure Operator, validates all admitted remote objects before and after the
window, and returns safe read counters and typed failures through the existing
Preview command. The complete remote envelope shares the 2 MiB response bound.
ADR-0115 removes the repeated scope/source header above Preview. Scope remains
in Metadata with explicit Partition and Bucket labels, alongside the existing
source identity and window semantics. The close button removes the complete
Logical table rows or Physical File Rows explanation, including its title;
it leaves no collapsed label or restore control. These independent dismissal
preferences last for the current application session, and focus returns to the
data area. Actual read errors and evidence warnings remain separate.

At a data file, inline preview shows **Physical File Rows**, stated in the
window metadata and the initially visible explanation, which points at
table-level Preview for logical rows or Query for a full scan.
System columns are shown as they are and labelled as Paimon system columns.
Hiding evidence is not an option; mislabelling it is the risk, and labelling is
the answer.
The data-file landing page selects its Preview reader from that Session's
retained file identity and exact File Reference. Its absent Stripe/Header
subroute is not a Parquet format declaration. ORC and Avro use their native
file readers and retain Physical File Rows semantics; Parquet keeps its
existing file/Row Group/Column Chunk/Page scopes. Resolving an evicted identity
uses the bounded account paging seam, and navigation cancels a stale lookup
before it starts a data read.

The 2026-09-08 data-file Preview follow-up passes 1,420 frontend tests with
9,494 assertions, including reader selection at ORC/Avro/Parquet member roots
and stale-identity lookup rejection. The production frontend and native debug
bundle build pass. This restores the existing member-reader contract without
changing a backend command or storage permission. The restarted native
WKWebView reopens the same real remote ORC member in its Paimon File Tab at
Snapshot 193 / Schema 190; Preview now displays `0–49 of 749 · physical file
rows` and the Physical File Rows note instead of the prior unauthorized-subject
error. The Window remains at this successful member Preview. This is the
focused native regression check, not a new distribution claim.

### 7.4 ORC and Avro data files

An admitted ORC or Avro file shows its Manifest-derived `DataFileMeta` beside
its native file evidence. Preview reads that exact file; deeper routes retain
ORC Stripe/Stream or Avro Header/Block structure. Both local and contained
remote files keep their walk-minted File Reference and format-specific commands.
Unavailable children retain their explicit terminal capability and no invalid
reference becomes a Preview input.

### 7.5 Standalone open

Offered on admitted Parquet, ORC and Avro data-file nodes. The standalone Target and the file
reached inside the table are distinct Inspection Targets with independent
Sessions and no asserted relationship.

## 8. Query

- Fixed table name `data`. A fresh `SessionContext` per run. The provider for
  that run is built from the Session's already-pinned table with
  `PaimonTableProvider::try_new`, which is synchronous and returns a `Result`.
- **Registration accepts only a pinned table.** An unpinned provider re-resolves
  the latest snapshot on every scan, which would make the Revision label a lie.
- `SQLOptions` keeps DDL, DML, and statements disallowed. The registered provider
  **implements `insert_into`**; the statement-level policy is the only thing
  between a query and that write path. Cover it with a regression test, and treat
  any future relaxation of `SQLOptions` as touching this guarantee.
- No staged gate: append-only, primary-key, deletion-vector, and schema-evolution
  tables are all queryable.
- System columns never appear in query results and no toggle is offered.
- A containment violation disables the run control with an explicit reason rather
  than failing at execution.
- The Run's Target Binding carries the snapshot ID and schema ID.
- Run evidence is unchanged: planning, execution, plan artifacts, results, and
  Arrow summaries are already format-agnostic, so the Run Tab and its routes are
  reused without modification.
- One query at a time across the process is unchanged.

## 9. Limits

Existing Parquet, preview, and result limits apply unchanged wherever those paths
are reused. The following are first-slice values for the new paths, chosen
against the existing bounds and to be revisited under measurement.

| Limit | Value | Rationale |
| --- | --- | --- |
| Manifests page | default 100, backend cap 500 | Matches the existing metadata paging contract |
| Manifest entries page | default 100, backend cap 500 | Same |
| Validated manifest entries per Session | 20,000 | Between the existing 10,000 raw scan and 20,000 cached entry bounds |
| Total manifest bytes read per walk | 64 MiB | Bounds ordinary work; does not stop a compression bomb, see 5.3 |
| Physical File Rows preview | the existing inline-preview limits, unchanged | One preview contract, not two |
| Retained walk per Session | bounded by the entry and byte limits above | The walk is the main new per-Session memory cost |

Exceeding the entry or byte limit disables query and marks the structure
validated-through-N. It does not refuse the open.

## 10. Security posture

Add to `SECURITY.md` when implementation lands:

- An opened Paimon table's metadata is untrusted input. Reads are confined by
  open-time validation over the pinned snapshot: temporal, not physical,
  containment.
- Linked but unused remote and dynamic-loading surfaces of the dependency, with
  the self-imposed call constraints of section 3.
- Accepted denial-of-service exposure from unbounded manifest decoding.
- The existing path-based containment limitation and its release blocker apply to
  this path as well.
- The containment gate is a release blocker for any claim of Paimon support.

An upstream report for apache/paimon-rust is drafted in ADR-0023 and has not been
filed. Filing it is the repository owner's call.

## 11. Verification plan

### 11.1 Fixtures

Generate with the reference implementation: Java Paimon 1.3.1 through Spark
3.5.3, driven by the script in
`docs/research/paimon-snapshot-correctness-verification.md`. Resolve the Paimon
Spark artifact by **downloading the fat jar and passing `--jars`**; `--packages`
fails because two transitive Hive dependencies are absent from Maven Central.

Fixture matrix, each with expected rows written down before running:
`append_only`, `pk_mor`, `pk_dv`, `orc_append`, `schema_evo`. Track the generator
and the generated warehouse under `test-data/paimon/` so tests need neither a JVM
nor Docker.

Add an adversarial fixture that the correctness run did not cover: a manifest
carrying an absolute `_EXTERNAL_PATH` and one carrying a parent-segment name, so
the containment rejection paths are exercised rather than merely written.

### 11.2 Rust tests

- Probe: a directory without `schema/schema-N` is rejected; a table with no
  snapshot opens with query disabled.
- Containment: absolute external path, parent-segment traversal, separator inside
  a name, a name resolving to an unexpected directory, and the clean case.
- A File Reference not minted by the validated walk is rejected.
- Walk bounds: exceeding the entry or byte limit disables query and marks the
  structure validated-through-N without refusing the open.
- Revision: a new snapshot committed by another writer does not invalidate the
  Session; a deleted bound snapshot does, naming expiration.
- Registration refuses a table that is not pinned; DML through the registered
  provider is rejected.
- Paging bounds and serialization contracts for the new payloads.

### 11.3 Cross-stack checks

Run the standard frontend and Rust gates. Extend the native smoke workflow with
Paimon steps: open a table through the picker; walk Overview, Snapshot, Schema,
Manifests, Manifest, and Data file; drill into a Parquet data file and confirm
the Parquet routes behave as they do for a standalone file; confirm the Physical
File Rows label and the system columns on a primary-key fixture; confirm an
ORC-backed table queries while its data file reports not implemented; run a query
and confirm the Run's Target Binding names the snapshot; open the adversarial
fixture and confirm structure shows the rejected path while query is disabled.

## 12. Documentation to update at implementation time

- `README.md`: capability summary and limitations.
- `docs/PRODUCT_MAP.md`: the route table of section 7 and the scope statement.
- `docs/ARCHITECTURE.md`: module interfaces, command contracts, state lifetime,
  and the new limits.
- `AGENTS.md`: module map, architecture invariants, and the verification matrix.
- `SECURITY.md`: section 10.

## 13. Deliberately left open

Recorded on the map's fog, not in this specification: a partition- and
bucket-oriented Structure View, schema history, scan-planning evidence, branch
and tag selection, snapshot-history browsing, Explorer auto-detection and its
activation-versus-disclosure precondition, ORC and Avro drill-in, changelog-file
semantics beyond listing, system-table-style projections, and whether a
path-opened target can later be rebound to catalog authority.
