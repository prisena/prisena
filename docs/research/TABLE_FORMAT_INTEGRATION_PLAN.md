# Iceberg, Delta Lake, and Apache Hudi integration plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Completed integration plan — 2026-08-30
- **Started:** 2026-08-30
- **Governing decision:** [ADR-0082](../decisions-archive/0082-add-iceberg-delta-and-hudi-as-static-table-format-targets.md)
- **Scope:** Read-only, revision-bound local support first, then contained
  S3-compatible support, for Iceberg, Delta Lake, and Apache Hudi as three
  Table Format Target kinds
- **Claim boundary:** This plan does not make any new format release-supported.
  ADR-0071's native, remote, scale, signing, and artifact-exclusion gates still
  decide release admission.

## Outcome

Completion means all three table formats are real Inspection Targets, not
recognition badges or structure-only demonstrations. For every admitted format,
Prisena must:

1. discover or explicitly open an authorized target without accepting a path,
   object key, catalog response, or credential from the WebView;
2. bind one exact format-native Target Revision;
3. capture and publish one immutable, complete-or-terminal Open-time Structure
   Snapshot with a format-native Table Revision Account;
4. mint opaque references for every admitted member artifact and reuse the
   existing Parquet/ORC/Avro leaf modules where the bytes honestly use them;
5. project strict native payloads through `src/api/index.ts`, Account Grid pages,
   Structural Breadcrumb, and the independent Tab Outline;
6. Preview physical member rows without confusing them with logical table rows;
7. register the exact bound table as read-only `data`, including every required
   delete, schema-evolution, transform, or MOR rule;
8. create immutable Run Tabs with the correct format-native Target Binding;
9. fail closed for every unsupported protocol, feature, member format,
   authority, or dependency combination; and
10. pass deterministic, scale, adversarial, accounting, Browser Mock, native,
    and contained-remote gates appropriate to the claimed slice.

The Paimon implementation is the quality reference, not a DTO template.
History/Revision Change, an available same-pass Query Scan Account, and
payload-level Physical Artifact Detail are not implemented for Paimon and are
therefore later cross-format scope rather than prerequisites for the first
Current Revision slices.

## Fixed architecture

### Module map

```text
prisena-model
  pure common values and closed format-resource account envelope

prisena-capture
  cancellation, scheduling, reservation, drain, and publication mechanics

prisena-iceberg
  Iceberg Bound Snapshot, metadata/manifest arena, exact provider binding

prisena-delta
  Delta Bound Version, log/action arena, exact provider binding

prisena-hudi
  Hudi Bound Instant, timeline/file-slice/log arena, exact provider binding

prisena-parquet / prisena-orc / prisena-avro
  format-native member-file evidence and checked readers

prisena-core
  closed Session dispatch, source authority, leaf composition, Query/Run

src-tauri
  command facade and native pickers only
```

No format crate calls another format crate. `prisena-core` composes table and
file formats. There is no runtime plugin registry, universal Manifest type,
universal table tree, arbitrary byte reader, or generic storage authority.

### Shared interface and native implementations

The shared seam remains the closed Inspection Session union. Each table module
offers the same lifecycle shape but native types and method names:

```text
stage exact Open
  -> validate and seal retained target
  -> overview
  -> revision-account root
  -> bounded native account pages
  -> retained-value windows
  -> member artifact resolution
  -> exact-revision query binding
  -> independent retained-resource audit
```

The frontend shares Account Grid mechanics, coverage/provenance rendering,
request ownership, stale-completion guards, bounded raw-value projection, leaf
views, Preview, and Run views only where a second implementation proves the
seam. It keeps separate routes and decoders:

```text
src/api/icebergDecode.ts       src/components/iceberg/
src/api/deltaDecode.ts         src/components/delta/
src/api/hudiDecode.ts          src/components/hudi/
```

Every 64-bit version, sequence, count, offset, and size crossing the WebView
seam is represented as a validated canonical decimal string unless the domain
has a tighter proven JavaScript-safe bound.

## Format-native page model

| Evidence question | Iceberg | Delta Lake | Hudi |
| --- | --- | --- | --- |
| What revision is bound? | metadata authority + table UUID + ref + Snapshot ID + sequence | table ID + exact Log Version + checkpoint/replay inputs | table config/version + timeline layout + completed Timeline Instant |
| What defines schema? | selected Schema, field IDs, partition spec, sort order | Metadata schema, column mapping, partition columns, table features | schema at the selected instant, record key, partition and ordering fields |
| What metadata led here? | metadata JSON → manifest list → Manifest occurrences/artifacts → entries | checkpoint/sidecars/JSON commits → Action occurrences | active/LSM timeline → instant metadata → partition/file-group/file-slice evidence |
| Which members are current? | live data files plus equality/position delete files or admitted DVs | reconciled Add files plus Remove tombstones, CDC and attached DVs | selected File Slices: optional base file plus ordered Log Files |
| What is layout? | partition transforms/tuples, spec evolution, sort order | typed partition map and admitted clustering/domain metadata | partition → File Group → File Slice, compaction/clustering evidence |
| What is change/delete evidence? | added/existing/deleted entries, equality/position deletes, v3 DV when supported | Add/Remove, CDC, DV descriptor and association | commit/deltacommit/replace/rollback plus native delete/command log blocks |
| What can drill into a file leaf? | admitted Parquet/ORC/Avro data or delete artifact | admitted Parquet data/CDC artifact; DV remains Delta-native | admitted base file leaf; outer Hudi Log File remains Hudi-native |

An Iceberg Manifest and Paimon Manifest remain different types. Delta has no
Manifest or bucket page. A Hudi File Group is not a Paimon bucket, and a Hudi
Log Block containing Avro or Parquet payload is not a standalone Avro OCF or
Parquet file.

## Dependency gates as of 2026-08-30

Prisena fixes Rust `1.94.0`, DataFusion `54.1.0`, Arrow `58.4`,
`object_store = 0.13.2`, and OpenDAL Core `0.58.1` in the root workspace.

| Format | Candidate projects | Current evidence | Gate |
| --- | --- | --- | --- |
| Iceberg | official [`apache/iceberg-rust`](https://github.com/apache/iceberg-rust), `iceberg` and `iceberg-datafusion`, plus a test-only official Apache Iceberg Java 1.6.1 observer | released `0.10.1` provider is DataFusion 53; exact official revision `1203f2c43166fbc3c0b28114aaec8a927e2a706e` is Rust 1.94, DataFusion 54, Arrow/Parquet 58.4 and OpenDAL 0.58; the local/remote leaf seams pass, and the independent Java observer matches exact v1/v2 Snapshot/schema/task inventories and position/equality-delete-correct rows | Core composes the leaf seam from one exact `AccessLease`, owns the `icebergOpen` lifecycle, and passes deterministic, real-Silo, and local debug-bundle native functional gates; keep the JVM observer test-only; signed credential and artifact gates remain open, and selected v3 DV revisions still reject |
| Delta | official [`delta-rs`](https://github.com/delta-io/delta-rs) provider, official [`delta-kernel-rs`](https://github.com/delta-io/delta-kernel-rs) configuration oracle, and an excluded official Delta Spark JVM result oracle | exact official revision `20bdf3c2c62416923fe327bd0e41976627f143ec` plus pinned `buoyant_kernel 0.22.2` keeps DataFusion 54.1/Arrow 58/object_store 0.13 identity; local and caller-owned remote leaf seams plus deterministic and real-Silo matrices pass; Delta Spark 3.3.1/Spark 3.5.3/Java 17 independently matches exact-Version DV, name/id/nested mapping, schema evolution, and CDF rows | keep the unreleased product pin visible and replace it with a compatible published line; keep the JVM oracle test-only; the local debug-bundle native functional gate passes while signed credential and artifact gates remain open |
| Hudi | official [`apache/hudi-rs`](https://github.com/apache/hudi-rs), audited PR #698 vendor under ADR-0085 | exact audited pair is backported to DataFusion 54.1 / Arrow 58.4 / object_store 0.13.2 with caller-owned storage and default features disabled | local, deterministic contained-remote, real-Silo, and local debug-bundle native exact-Instant COW/admitted-MOR gates pass; published-upstream replacement, V2 LSM history, MDT, and signed release gates remain open |

Cargo resolving duplicate engine versions is not success. The application must
have one usable `TableProvider`, `RecordBatch`, `ObjectStore`, and OpenDAL
public-type graph. A format whose dependency gate fails stays incomplete; it is
not replaced with a reader that silently ignores required semantics.

## Delivery sequence and tracked work

### Phase 0 — decisions, resource ownership, and excluded-workspace spikes

- [x] Record the static sibling-module decision in ADR-0082.
- [x] Add format-native revision terms to `CONTEXT.md`.
- [x] Record this end-to-end implementation and acceptance plan.
- [x] Add excluded-workspace Iceberg dependency/exact-snapshot/storage spike.
- [x] Prove the exact official Iceberg DF54/Rust 1.94 static-provider revision
  in an excluded-workspace compile gate and record ADR-0084.
- [x] Add excluded-workspace Delta provider/oracle/version/DV spike.
- [x] Add excluded-workspace Hudi dependency/storage/COW-MOR spike.
- [x] Select exact dependency revisions or explicitly defer the failing route.
- [x] Replace Paimon-only capture progress/resource ownership with a closed
  tagged per-format account while preserving every serialized Paimon contract.
- [x] Verify root workspace tests, Clippy, rustfmt, frontend tests, and build
  after the shared refactor.

Exit evidence:

- each admitted Cargo spike produces a reproducible lockfile and test command;
  the excluded JVM oracle instead pins its exact POM/plugins, verifies critical
  artifact hashes, and requires an offline rerun;
- no spike is a workspace member;
- dependency choice records MSRV, license, exact engine/Arrow/object-store
  graph, caller-owned I/O, revision-freeze behavior, feature gaps, and upgrade
  policy;
- the existing Paimon wire format and behavior remain accepted.

### Phase 1 — Iceberg vertical slice

#### Native module

- [x] Add `crates/prisena-iceberg` with explicit metadata-location local Open.
- [x] Bind one Iceberg Bound Snapshot; never guess the lexicographically newest
  metadata file.
- [x] Retain raw metadata JSON, selected Schema/spec/sort order, Snapshot,
  manifest-list occurrences, unique Manifest artifacts, entries, data-file and
  delete-file identities, metrics, partition tuples, refs, and capabilities.
- [x] Validate every referenced location before minting an artifact or File
  Reference; reject unsupported or out-of-authority members.
- [x] Capture admitted Parquet/ORC/Avro leaf structure once and compose it in
  core.
- [x] Build the exact static read-only provider and independently compare its
  complete scan-task inventory with the retained account.
- [x] Query v1/v2 Parquet revisions including equality and position deletes;
  reject non-queryable member formats and selected v3 DV revisions.
- [x] Add retained audit, cancellation, drift, scale and adversarial tests.
- [x] Add an independent cross-engine observer for delete-correct result rows.
  `spikes/iceberg-independent-observer` pins official Apache Iceberg Java
  `1.6.1`, reloads explicit v1/v2 metadata through `StaticTableOperations`,
  derives exact Snapshot/schema/task/row evidence with `IcebergGenerics`, and
  compares it with Prisena's public local Open/query-provider result. Its v2
  fixture applies one position and one equality delete. The gate is local,
  unpartitioned and all-Parquet; its README records the exact non-claims.

#### Core and frontend

- [x] Add `icebergTable` to Workspace recognition/open, `InspectionSession`,
  `FileOverview`, `RunTargetBinding`, commands, and exhaustive frontend unions.
- [x] Add strict Iceberg decoders and route/request/page matching.
- [x] Render Overview, Iceberg Bound Snapshot, Schema/spec/sort order,
  Manifest ledger, current data/delete identities, layout, statistics/delete
  association, capabilities, and raw retained values in Account Grid pages.
- [x] Reuse leaf routes, Preview, Introspect, Physical entries, Query, Run Tabs,
  Breadcrumb, Outline, Command Center, icons, and i18n without inventing
  Iceberg evidence.
- [x] Add browser fixtures that pass through the production decoder plus
  malformed, stale completion, deep-route, Outline-cache and visual tests.

Exit evidence: local official-writer fixtures open at the exact Snapshot,
retained and provider inventories agree, delete-correct SQL matches an
independent official reader, every unsupported feature fails closed, and the
full existing workspace stays green.

### Phase 2 — Delta vertical slice

#### Native module

- [x] Add `crates/prisena-delta` using the dependency-policy-approved
  upstream-owned provider line.
- [x] Recognize ordinary filesystem-managed tables by bounded `_delta_log`
  evidence and reject `catalogManaged` without a Reference Provider.
- [x] Bind one Delta Bound Version and retain Protocol, Metadata, checkpoint,
  sidecar/log inputs, Action occurrences, Add identities, Remove tombstones,
  CDC, DV descriptors, partition values, statistics and table features.
- [x] Inject a guarded read-only ObjectStore and freeze the provider to the
  exact state captured at Open.
- [x] Cross-check reconciled identities/provider tasks with Delta Kernel or an
  official Delta reader; never replace the provider with a plain ListingTable.
- [x] Query DV, column-mapped, partitioned, schema-evolved and CDF fixtures
  correctly; fail closed for every unsupported feature.
- [x] Add retained audit, cancellation, drift, classic/multipart/V2 checkpoint,
  log-compaction, duplicate/conflict, scale and adversarial tests.
- [x] Add an independent full-state/result oracle. The excluded Java 17 lane
  pins official Delta Spark 3.3.1 and Spark 3.5.3, verifies critical artifact
  hashes, replays exact Versions, and compares complete bounded DV,
  name/id/nested-mapping, schema-evolution, and CDF rows with Prisena's known
  outputs. Java Delta Kernel remains a supplementary configuration/scan oracle
  because its public API does not expose row-level CDF execution.

#### Core and frontend

- [x] Add `deltaTable` across the same static Session/command/frontend seams.
- [x] Add strict Delta decoders and independent route/Outline models.
- [x] Render Bound Version, Protocol/features, Metadata/Schema, Log/Checkpoint
  ledger, Action occurrences, active/inactive/conflict files, partitions,
  statistics, CDC, DV associations, capabilities and raw retained evidence.
- [x] Reuse admitted Parquet leaf, Preview, Query and Run presentation while
  keeping physical file rows separate from logical Delta rows.
- [x] Add production-decoder browser fixtures and the complete malformed,
  navigation, Account Grid and visual matrices.

Exit evidence: exact-version queries with DVs and column mapping match an
independent official engine, direct-path catalog-managed Open rejects, no
provider refreshes to latest, and all existing format gates remain green.

### Phase 3 — Hudi vertical slice

#### Native module

- [x] Add `crates/prisena-hudi` only after the dependency and caller-owned
  storage gates pass.
- [x] Recognize `.hoodie/hoodie.properties`, admit explicit table/timeline
  versions, and bind one completed Hudi Bound Instant.
- [x] Retain table configuration, active Timeline evidence, instant
  metadata, partitions, File Groups, File Slices, base/log artifacts,
  replace/rollback/clean/compaction state and capability outcomes; fail closed
  for packaged V2 LSM history until the upstream TODO is implemented.
- [x] Add an outer Hudi Log File/Block parser with fixed safety ceilings; do
  not pass embedded payloads to standalone Avro/Parquet modules unless they are
  independently valid complete leaf files.
- [x] Query Parquet COW first, then enable only the bounded MOR combinations
  proven correct for base-only, base+log, delete and rollback cases.
- [x] Cross-check selected File Slices and query rows with official fixture SQL
  and the admitted hudi-rs reader.
- [x] Keep metadata-table/index evidence, V2 LSM history, ORC/HFile/Lance base
  paths, and other unproved index families outside the admitted slice under
  ADR-0086; their capability cells remain explicit typed terminals.

#### Core and frontend

- [x] Add `hudiTable` across model/capture/core/Tauri static Rust seams.
- [x] Add strict Hudi decoders and native Timeline/File Group/File Slice/Log
  routes, Breadcrumbs and Outline.
- [x] Render Bound Instant, table/schema contract, Timeline and instant
  metadata, current File Slices, layout/compaction, native Log Blocks,
  statistics/index capabilities and retained raw values.
- [x] Reuse the admitted Parquet base-file leaf and common Preview/Query/Run
  shell without presenting base-only rows as logical MOR rows.
- [x] Add deterministic Rust contracts for COW, admitted MOR families,
  Workspace/Open Latest/pages/raw/member/Run/drift/DML/lifetime.
- [x] Add strict decoder, route/state, Account Grid, Outline, stale-request,
  rejected-version, COW/MOR and Browser Mock tests.
- [x] Complete the matching native WKWebView interaction matrix. On 2026-08-30
  the rebuilt debug bundle opened the v6 COW fixture, retained its exact Instant,
  produced a four-row immutable Run, opened Latest as a second Session, drilled
  into its active Parquet base file, and previewed all four physical rows.

Exit evidence: all claimed COW/MOR fixtures match official Hudi results under
bounded memory, unsupported log/base/table versions fail closed, and no remote
credential or source authority is constructed inside hudi-rs.

### Phase 4 — contained S3 and integration hardening

- [x] Extend Mounted Root recognition and activation with Hudi's format-specific
  candidate outcome and no arbitrary remote path command.
- [x] Extend Mounted Root recognition and activation with the remaining
  format-specific candidate outcomes.
- [x] Implement Hudi storage only over one exact AccessLease and purpose-bound
  read operation.
- [x] Implement Iceberg's format-owned caller-supplied revision-aware store,
  frozen read-only `StorageFactory`, exact provider-inventory closure, and
  pre/post-Query source audit without giving the leaf crate credentials,
  bucket, catalog, listing, or mutation authority.
- [x] Compose Iceberg's remote leaf seam in core from one exact `AccessLease`;
  own opaque Workspace activation, conditional metadata/Manifest reads,
  cancellation/drain, atomic Session publication, Open Latest, member reads,
  and fresh-Generation Query there.
- [x] Implement Delta's guarded ObjectStore adapter.
- [x] Freeze Hudi positive Object Revisions and required negative absence
  observations for properties, Timeline, instant, base/log/provider paths.
- [x] Make the Iceberg leaf accept and exactly account caller-supplied positive
  Object Revisions plus negative absence observations for every metadata,
  Manifest, data, and delete path in the selected Snapshot; reject surplus,
  unknown, late, missing, changed, external, v3, and Puffin paths.
- [x] Build that Iceberg closure from guarded native observations in core and
  prove its authority/lifecycle behavior through the public Session seam.
- [x] Freeze Delta's positive Object Revisions and negative absence
  observations for every log, checkpoint, sidecar, delete, and member path
  that its exact provider may read.
- [x] Reject external schemes, buckets, prefixes, absolute locations, redirects,
  late objects, missing objects, and changed object revisions outside admitted
  authority.
- [x] Rebuild one exact Hudi provider per Query under a fresh Generation and
  purpose budget; accept no unknown object and no write method.
- [x] Add a backward-compatible, independently selectable `icebergOpen` Remote
  Read Budget and summary-operation vocabulary; this does not itself compose
  or execute a remote Open.
- [x] Rebuild the exact Iceberg provider per Query under a fresh Generation and
  purpose budget in core.
- [x] Rebuild the exact Delta provider per Query under a fresh Generation and
  purpose budget in core.
- [x] Add the deterministic Hudi remote matrix, endpoint-stop, revision,
  cancellation, revocation, mutation and generation-reacquisition cases.
- [x] Add the deterministic Iceberg core authority/lifecycle matrix.
- [x] Add the deterministic Delta remote matrix for DV, name mapping,
  checkpoint/nested-sidecar/CDF evidence, historical/current Versions,
  opaque Workspace activation, fresh Query/Open Latest, wrong binding,
  mutation, drift/missing/late, endpoint stop, revocation, and cancellation.
- [x] Add test-only digest-pinned Silo black-box lanes for Iceberg v2
  all-Parquet, Delta V1 plus DV, and Hudi v6 COW through public AccessLease,
  Mounted Root, opaque Workspace activation, Query, and Open Latest seams.
- [x] Execute the exact pinned Silo controller successfully for the three new
  lanes. On 2026-08-30 the reviewed arm64 child passed SigV4/request-signed discovery,
  Parquet/Paimon/Iceberg/Delta/Hudi Open/Query/Open Latest, endpoint stop, and
  post-restart recovery; ownership-labelled container/volume cleanup was empty.
- [x] Run the required-size light/dark/four-Panel-Alignment Browser matrix.
- [x] Run the local debug-bundle native WKWebView source-lifecycle and pointer checks. The
  2026-08-30 pass exercised both Iceberg pickers, Delta/Hudi directory pickers,
  Account Grid, Outline/Breadcrumb, member drill-in/Preview, Query/Run, Open
  Latest, focus, and Bottom Panel maximize/restore for all three formats.
- [x] Update architecture, product map, acceptance documents, command counts,
  supported-scope copy, and prototype/release claims from observed gates only.

Release-only follow-ups remain outside this integration-completion checklist:
a properly Apple-signed and entitled Keychain credential pass, Developer ID
signing/Notarization, clean delivered-artifact inspection, and shipping
exclusion. The local debug-bundle native pass also does not claim a clean macOS unified log:
Computer Use full-state capture emits three AppKit negative-geometry fault pairs
even for a minimal static-HTML Tauri shell, while an idle five-second window is
clean. Visible-titlebar and compact-control probes did not remove it, so no
unproved product workaround was retained.

### Completion-audit hardening

- [x] Align Delta's tagged log fingerprint and CDF File Reference namespaces
  across native wire, strict decoder, Browser fixture, Overview, and Run.
- [x] Publish a local CDF Session with one stable Data-plus-CDF child total and
  expose CDF Parquet structure, Preview, Outline, and independent Target routes.
- [x] Treat substituted log-compaction Action occurrences as a typed terminal
  instead of falsely reporting JSON-complete evidence.
- [x] Admit `icebergOpen`, `deltaOpen`, and `hudiOpen` progress so remote Open
  remains visible and cancelable.
- [x] Bind Delta/Hudi raw windows and failures to the exact current retained
  subject and tighten all three new formats' page/raw/exact-key decoders.
- [x] Fail Hudi Query closed for corrupted blocks and unsupported MOR merge
  modes; latch remote Hudi failures and preserve transport-derived typed codes.
- [x] Replace Iceberg/Delta local canonicalize-then-reopen reads with
  descriptor-relative no-follow reads and deterministic symlink-swap gates.

## Verification commands

The exact commands evolve as modules land, but completion requires at least:

```text
bun run test:frontend
bun run build
cargo test --workspace --all-targets --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Each excluded spike also records and passes its own locked `cargo test` or
`cargo check`. The additional authoritative executable gates are:

```text
PRISENA_MAVEN_OFFLINE=1 spikes/delta-integration/jvm-oracle/run-gate.sh
PRISENA_MAVEN_OFFLINE=1 spikes/iceberg-independent-observer/run-gate.sh
PRISENA_MAVEN_OFFLINE=1 test-data/materialize-table-fixtures.sh all
```

The former `scripts/ci/run-silo-integration.sh` gate was removed on 2026-09-26
with the other integration tests.

The required-size Browser matrix and native WKWebView lifecycle are dated
interaction evidence in `LOCAL_ACCEPTANCE.md`; no repository command
is presented as a substitute for those observed gates.

## Original estimate and delivered sequencing

The original estimate was 23–34 engineer-weeks for all three local MVP vertical
slices plus the shared foundation, and 46–68 engineer-weeks cumulative for
Paimon-quality Current Revision evidence and cross-format hardening. These are
engineering-effort estimates, not elapsed time; upstream wait, a whole-engine
upgrade, broad catalog products, signing, and distribution failures can extend
calendar time.

Iceberg and Delta implementation overlapped only after Phase 0 fixed their
dependency routes and shared resource ownership. Hudi implementation began
after its spike produced a real caller-owned storage seam and compatible engine
graph.

## Completion audit

The integration goal is complete only when every delivery checkbox above is
implemented and verified. The explicitly separated signing and distribution
follow-ups govern release claims rather than completion of the three format
vertical slices. A passing spike, Overview page, Browser Mock, structure-only
reader, or subset query does not complete a format. Completion evidence must
prove the exact current repository state, including all named format semantics
and gates, without relying on intent or prior test counts.
