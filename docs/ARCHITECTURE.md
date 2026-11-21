# Architecture

> The default product uses the macOS filesystem. The opt-in development build
> uses the Host Storage Access Layer for stock SIMPLE HDFS. The earlier S3,
> SFTP, FTPS and controlled HDFS sections record the paused branch.
> [Storage Access Layer](#storage-access-layer)

Prisena is a macOS data engineering application under development. This
page maps the local and opt-in remote source architecture. The
[default build](../build-configs/default.json) selects the full `parquet`
plugin for inspection, read-only SQL and Parquet test-data generation.
[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
replaced the earlier multi-format V1/V2 plugin split, receipts and per-plugin
packages with one format-generic plugin path, a single Worker binary and
build-identity admission; the [simplification ledger](SIMPLIFICATION_PLAN.md) records the P0–P8 migration.
[Product Map](PRODUCT_MAP.md) defines the supported workflow.

Earlier redirects, superseded static-kernel diagrams, the V1/V2 plugin split
and the receipt/package admission system are preserved as historical evidence
in the [pre-consolidation archive](research/architecture-pre-sdk-consolidation-20260926.md)
and the archive branch `archive/v1-formats-20260926`. They are not an
alternative execution path.

## Composition and ownership

```mermaid
flowchart TB
  Workbench["React Workbench"] -->|"commands, Job Channel and checked replies"| Shell["Tauri shell"]
  Shell --> Core["Core Workbench and Format Plugin Host"]
  Core -->|"source authority, startup Hello, Job transport"| Runtime["Worker process and runtime"]
  Runtime -->|"declared operation, Job and policy"| Adapter["Selected native adapter"]
  Adapter -->|"Sessions, payloads and common scopes"| SDK["Plugin SDK"]
  Adapter -->|"checked parsing and reads"| Leaf["Format leaf crates"]
```

Every selected plugin is compiled into the single `prisena-default-worker`
binary behind its own `plugin-<id>` Cargo feature; the Host spawns one
application-wide, lazily started process per plugin with `--plugin <id>`. All
owning Windows share that plugin's process; a plugin's scheduling, retained
native state and resource limits remain its own. There is no per-plugin
package or artifact tree, no application-wide task scheduler, and no runtime
plugin installation.

| Component | Owns | Boundary |
| --- | --- | --- |
| Tauri shell (`src-tauri`) | Native Windows, local pickers, Finder actions and application lifecycle | No format parser, Query engine, writer or format-specific command surface |
| Native Workbench Host (`prisena-core`) | Window and Workspace registries, Settings, local discovery and opaque Session, Job and output bindings | Engine-free; does not hold format arenas or decode private evidence into a universal structure model |
| Format Plugin contract and host | Common messages, the build identity, process supervision, epochs, routing and failure fences | No per-plugin package or in-process format fallback |
| Worker runtime | Bounded scheduling, authority checks, cancellation/drain, result transfer and Session release | Common lifecycle without format semantics |
| Plugin SDK | Session stores, Open and LiveRead scopes, bounded payload helpers | Libraries called by adapters inside the Worker |
| Format leaf crates | Format parsing, checked readers and bounded evidence | Receive their inputs from the adapter |
| Plugin native adapter | Format arena, source/revision checks, the Inspection Document it publishes, Query provider and selected writer behavior | Private implementation inside that plugin's Worker process |
| Workbench frontend | Tabs, layout, focus, Tools, request correlation, the one typed Document state and renderer, and the shared Run page | One owner Workspace reducer; Editor Windows project the same owner; no shared file names a plugin's page, scope or evidence type |
| Plugin frontend (optional) | Renderers of the plugin's own `custom` block kinds and its SQL defaults | Renderers keep React state and read only through the Session's scoped `project`/`rows`/`openLink`; no Workbench state, action, route or Run page |

The common frontend renders in a shared environment. Independent backend
processes do not imply frontend process isolation or hostile-code isolation;
each Worker process confines itself with a Seatbelt profile (ADR-0167), the
frontend does not. Local presentation error boundaries contain File/Tool/Run
failures.
The [plugin guide](PLUGINS.md) states the exact declaration, adapter,
Document, frontend and native lifecycle contracts.

### Format-specific implementations and evidence

The intermediate Paimon development plugin uses its bounded leaf, the SDK's
descriptor-relative `TableInputCapture` and covered Session publication. Open
fixes a Snapshot or explicit schema-only state and exact schemas. Retained
Document projections read no source and retain no Open Job context or deadline.
Normal admission selects the finite append or PK classifier from that captured
Schema, without retrying a refused PK profile through append. Each admitted
route holds every selected data/DV member in the original capture; Open reads
metadata, not those payload bodies.
The native Query provider maps exact field IDs and manifest partition constants;
it borrows the actual Task Arc and prepays source/schema/Arrow ownership from
original P/W. Every scan uses held members and the shared final Required fence.
The [adapter guide](../plugins/formats/paimon/native/README.md) owns limits,
refusals and qualification status. Component/source-constructor and actual Host
tests pass. The [exact `ed2a1203` native record](research/paimon-append-query-native-acceptance-20261027.md)
adds bound Host/Worker/C artifacts, confined Query, native cancellation/recovery,
source refusal and FD/shutdown cleanup for this finite append profile. These
scoped checks are not universal allocator/RSS or release qualification.
The normal PK route now has a bounded version cache, typed partition grouping,
single-BIGINT user sequence, original-to-selected field-ID mapping and the
narrower standard-DV path. A fresh scan fully reads/validates selected physical
versions and required DV frames, then seals merge output before SQL filtering,
projection or LIMIT. It uses the same actual Task and original P/W. Values,
null/offset/slice aliases and schema/error owners keep their original payment;
source stop/drain, final Required validation and account-zero remain separate.
The [current source-bound record](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
records main integration,14 Rust gates by explicit `78af00ae`/`ade0edb7` source
composition, current wire checks and a fresh ordinary Worker with2 Paimon/7
shared confined checks. Ordinary Query validates the borrowed actual Job
witness before Session/source binding; Local Preview supplies None to the same
funded binder and uses its actual local context. QueryCatalog remains absent.
The five-Function ordinary declaration selects `paimon.preview.v1` with the
finite512 MiB/K1 operational profile, thread1/partition1/batch256. The later
`paimon.physical.v1` held-footer read (ADR-0233), a sixth Function, shares that
profile and admits its own P; the 4719 acceptance does not cover it. Its named
requested-Layout payment families and actual System/std-lock/C26 cohort are
bound in the [finite native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md).
Original Open/Session, central framework setup, source P/W and durable result
payments remain separate; the profile is not a whole-process/RSS bound.
Paired Preview/Query and lifecycle acceptance at `4719ae70` closes the listed
finite P4/P5/P6 scope. The engine-free wire crate owns Open, retained projection
and the closed empty Preview request; window fields remain shared.

The Hudi development source now declares Open, Data Preview and read-only
Query, and a metadata read of each held base file's Parquet footer
(`hudi.physical`, ADR-0233) on the Preview's local profile. Open retains a bounded SDK table capture and, for its narrow v6 COW
profile, an owned selected-member recipe; no Parquet rows are read during Open.
Raw 6/1, 8/2 and 9/2 inspection keeps its original metadata scope. Actual Required
descriptors, complete Discovery witnesses and an empty Required archive close
the recipe; unsupported semantics keep labelled raw evidence. The Session
retains original C and source identity/Revision, never its Open Job/runtime.

For each candidate row operation, the private binder admits source controls,
physical schema and original latest-schema comparison under the actual Task's
planning P. It exports one no-stats StreamingTable with the observed schema.
Actual funded producers receive W from that same Task/P; ranges carry Weak
operational state and pure payment. Bare buffers retain their original W lease,
and the canonical value owner retains original schema P without a source-capable
Session/Task/runtime. Required changes refuse; later ordinary commits cannot
advance the frozen recipe. `hoodie.populate.meta.fields=false` controls value
population; the observed schema may retain the exact five-field metadata prefix
or contain only user fields. User names, order, nullability and types still obey
the strict comparison. There is no schema evolution/default fill or virtual
metadata-column constructor.

The combined MOR source uses the same covered input and frozen candidate,
Query binder and factory type. One original-P attempt installs fully owned
metadata ranges/locators and same-P schema Values. Actual W admits all log bodies,
full base/eligible-Parquet records, typed deletes and complete key selection
before emitting a surviving original row. Query-wide reads share P metadata plus
two ordinary execution windows; actual P+sum(live W) use one Task pool. Each
row's exact slice+alias constructor payment follows buffers/errors; a bare schema
still requires the canonical original-P owner. No failed gate falls back to COW.
Current c0/f7 qualification is recorded in [the source record](research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.


Only Hudi Preview selects the 512 MiB local Some profile (one active
Job/thread/partition, batch size 1,024). It authenticates ordinary read_table Snapshot
origin, dispatches/polls on the same runtime and passes the original Task Arc.
The pre-existing pure ProviderPayment Arc enters the actual unwind slot before
source work. Preview retains the original P and uses two W invoices from that
same P: bounded staging of at most 100 rows/nonempty batches, then the borrowed
actual-shape encoder quote and direct encode into the real receiver's fixed
writer. The nominal payload is minted after final read admission; no legacy
output Vec conversion supplies it. Ordinary returns drop stream/plan aliases
before awaiting source cleanup/final verification; typed-empty/schema values
remain held through encoding. Unwind requests stop and uses central failure
cleanup without claiming a successful final Required fence.
Worker runtime join, owning-payload-before-slot release and authoritative
account-zero are separate central gates. Query continues through shared read-only
SQL and Run settlement. Source213 and94 scoped Worker/native checks are in
[the source record](research/hudi-cow-mor-integration-verification-20261028.md). Their completed workflows retain separate source
and artifact labels. Source94 has 34 passing Worker test selections, two strict
test-only failures and pending latest-main integration. The `4fc02769` record
qualifies metadata only. The
[native guide](../plugins/formats/hudi/native/README.md) owns finite source/read/
schema/ownership limits; the [plan](HUDI_PLUGIN_PLAN.md) keeps final stages open.

Native Delta now selects exact inventoried deltalake-core 1.1.2, defaults false,
explicit datafusion/rustls, through the root patch under ADR-0209/0211. Whole-app
and ten affected engine-dependent packages require Rust 1.95, tested 1.98.1;
[BUILD](BUILD.md) owns prerequisites, lock identity and verification sources.
The earlier accepted metadata adapter did not invoke the provider. The ordinary
Delta implementation invokes the checked binder and opts `delta.preview.v1` and
`delta.physical.v1` into actual LocalLiveRead accounts; Iceberg similarly opts
its Preview and physical callbacks. The finite local workflow has scoped
f985 native verification. The table plan owns the feature-matrix and
publication records. [Current integration status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
Hudi's candidate Some Preview path has separate pending gates below.
The SDK adds a pure source-declaration quote and admits only its two known
Notify/Semaphore native-lock Layout branches; original P/W ownership and unknown-
shape refusal remain. [PLUGINS](PLUGINS.md) owns that contract. SDK control/
allocator, standard and selected Complete results have exact source/artifact
bindings in the [verification record](research/delta-provider-dependency-adoption-verification-20261024.md).
Fresh independent core checks and new paired/confined/scoped native existing-
caller/table-metadata regression pass at46d4f28a. Final review and publication
are tracked in [#724](https://github.com/prisena/prisena/pull/724). The release SDK unit has features `[remote]`; its compiled-feature proof
is distinct from the earlier test-unit allocator witnesses and grants no rows.
Registration, wire, default-product selection and source/network permissions stay unchanged.

## Current table implementation and evidence

The finite ordinary Delta/Iceberg local read-only source has scoped native
verification at f985, including actual Some Preview/physical callbacks.
Original Task/P/C/W, held-source/final fences and source-free encoded-result
ownership remain distinct. The [current table ledger](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
records the explicit cross-source compiler checks, original 661 component reuse,
new f985 App/Worker and confined tests, and the [native workflow](research/delta-iceberg-local-read-only-native-verification-20261027.md).
The table plan records the 4d6/0bf feature-matrix composition and the
published integration. Dated source checkpoints retain their original
scope. [Integration PR #738](https://github.com/prisena/prisena/pull/738)

## Plugins and the authoring SDK

| Plugin | Declared capabilities | Selection |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default product |
| `csv` | Open, Metadata Preview, Data Preview, Query; no frontend module | Development only |

Parquet is the only product format. The path is format-generic: a new format
is one `plugins/formats/<id>/plugin.json` declaration (schema
`prisena-format-plugin-source-v12`, `id`/`formatId`/`targetKind`/`targetShape`/
`capabilities`/`functions`/`sources`/`recognition`/`open`/`native.adapter`) with
its native crate beside it, whose adapter implements the trait generated from
its Functions, one `plugin-<id>` feature line and, optionally, a frontend
module.
Nothing else the application compiles enumerates formats; as test data, the
Worker crate's operation conformance driver holds one entry per compiled
plugin ([PLUGINS.md](PLUGINS.md#how-to-add-a-format)). Every plugin, Parquet
included, is presented through the generic Inspection Document path (phases
P5a and P5b of `docs/SIMPLIFICATION_PLAN.md`), and a disposable `csv-probe`
plugin proved the path with exactly one hand-written shared edit to what the
Worker compiles, before that conformance gate existed.

`defineDocumentPlugin(declaration, frontend?, generator?)`
(`src/formats/frontend/documentPlugin.ts`) is the one same-build authoring
entry. A frontend module contributes only `custom` block renderers and SQL
defaults; Query needs nothing more, because Runs are shared (see Query below).
Missing capabilities remain visible and explained, and a read the producer
cannot serve now is explained where it would be offered, with no native call.
The Workbench owns the Document state (`src/workbench/documentState.ts`): each
Session's projected pages, deferred-page descriptors (at most 128) and outline
listings (at most 4,096 nodes), and each File Tab's route, inline rows windows
(at most eight) and one page-local Preview window, every completion fenced by
its request id. A whole-page replacement retains an inline rows slot only when
the same operation still owns its position; changed, moved or removed slots
are dropped in every File Tab of that Session, fencing their late replies.
Newly decoded blocks remount local presentation state, while unchanged block
objects retain it during ordinary renders and Editor Window projection.
The independent Preview slot remains bound to its operation. The page a reader points at in a Tab
(`src/workbench/documentPointer.ts`), which the Outline and a custom block's
picture share, is presentation outside that state: a subscribable value per
Tab on screen, never persisted, never reduced and never a read.

`VirtualTable` keeps exact scrolling in the browser viewport (with a ref
fallback) and stores only the materialized row window in React state. Pixel
movement inside that window does not reconstruct its cells; every actual
scroll still reports its exact offset to the caller. Keyboard navigation reads
the live viewport, and restoration, row-height/viewport changes and replacement
rows reproject the window. A pending first-visible probe also runs when an
already committed overscan row scrolls into view without a React commit;
completed or expired probes perform no extra visibility geometry reads.
Leading frozen header and body cells use CSS `position: sticky` in that same
viewport. Their `left` offsets are cumulative resolved column widths and
update with column resizing. Browser layout owns horizontal pinning, avoiding
per-scroll inherited custom-property writes and descendant style invalidation.

The build identity (the plugin contract crate's deterministic `BUILD_ID`) is
the only cross-process identity: it is exchanged with the protocol version,
plugin id and operation catalog in `--describe` and every startup Hello. There
is no declaration fingerprint, per-plugin wire-profile digest or build
receipt; private payloads carry the `schemaVersion` strings their own producer
writes and its decoder checks. See the [plugin guide](PLUGINS.md#how-to-add-a-format)
for authoring, generation and check instructions.

## Build and crate boundaries

The Cargo workspace root is the repository root:
`prisena-model` (shared pure contracts), `prisena-json` (bounded JSON
preflight), `prisena-parquet` (Parquet evidence/readers), `prisena-parquet-admission`
(shared bounded protocols and an optional checked physical memory reader),
`prisena-query` (DataFusion execution), `prisena-generator`
(TPC-H rows and the Parquet writer), `prisena-capture`/`prisena-csv` (bounded
capture and CSV reading for the development `csv` plugin), `prisena-orc`
(bounded ORC metadata, source-neutral preflight and checked row binding),
`prisena-ocf` (shared bounded OCF framing/schema and optional checked records),
`prisena-avro` (Avro compatibility and fixture generation), `prisena-delta`
(bounded JSON replay and optional checkpoint state reconstruction),
`prisena-hudi` (bounded Java-properties, timeline/commit declarations, owned
v6 COW declaration selection and latest-schema type arena; source-neutral inputs
and locators confer no native source/payment/row authority),
`prisena-format-plugin-contract`/`-host`/`-worker-runtime` (the plugin
contract, native admission and Worker runtime),
`prisena-credential-vault` (the SQLCipher vault), `prisena-plugin-sdk` (what a
plugin's native crate builds on) and `prisena-default-worker` (compiles every
selected plugin into one binary). Each plugin's native crate is a workspace
member at `plugins/formats/<id>/native` (`prisena-plugin-<id>`), and a
plugin's engine-free wire crate, when it has one, at
`plugins/formats/<id>/wire` (`prisena-plugin-<id>-wire`). `src-tauri` is
the Tauri package. `spikes/` stays outside the workspace.

A build configuration is `build-configs/<name>.json`
(`prisena-build-selection-v2`): the selected plugins plus whether Query and
Generate are compiled. The default is `build-configs/default.json` (the full
`parquet` plugin, Query and Generate on). Selection enters only through Vite
defines and Worker Cargo features — `scripts/build-worker.ts` builds
`cargo build -p prisena-default-worker --no-default-features --features
<list>` — so the generated frontend outputs never churn with the selected
build. `bun run dev` and `bun run app:build` run through the Tauri CLI; see
[Building Prisena](BUILD.md) for the exact commands, the Worker binary's
location beside the Host executable, and the build identity that replaces
receipts.

`bun run format-host:check` rejects format, engine, Worker-runtime and helper
dependencies from the Host's own dependency graph on both macOS targets, and
holds the schema export (`prisena-schemas`) to the same rule, allowing it only
the plugins' wire crates besides the Host's packages.
`bun run default-worker:check` verifies the Worker's feature surface and each
per-selection build. The root [Cargo manifest](../Cargo.toml) selects
published DataFusion `55.1.0` (Parquet/Arrow `59.3.0`); the root
[lockfile](../Cargo.lock) fixes the resolved graph. The credential-vault
native pin ([ADR-0152](decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md))
is a deliberate dependency policy with its own validation gate. Frontend
libraries supply presentation mechanics; Code-OSS remains a behavioral
reference, not an imported Workbench owner.

The development ORC adapter publishes the same Inspection Document through
`prisena-plugin-sdk`. Its leaf uses the inventoried `orc-rust =0.9.0` protobuf
declarations and Prost 0.13 behind its own checked metadata capture
([ADR-0186](decisions/0186-adopt-an-inventoried-checked-orc-reader.md));
legacy reader/schema/decompressor constructors are outside its production
path. Exact messages and measured tail facts form the checked row binding;
its cached schema and source-neutral reader supply incremental Preview and
fresh DataFusion scans. The SDK closes and drains each Query's blocking
producers before the final Revision fence. [The ORC and Avro adapter record](FORMAT_REINTRODUCTION_PLAN.md#plugin-guide-adapter-and-reader-checkpoints)
states the separate capture/scan allowances and supported mappings. A retained
source hold uses `LocalSource::retained_bytes` for inline/path/descriptor-Arc
storage; this conservative count may overcount shared descriptors and excludes
kernel resources and process RSS.

ORC's index Stream pages complete through a bounded LiveRead, with separate
entries/raw-vector pages using ordinary table paging. The leaf shares its
allocation-free protobuf preflight between metadata and Row Index/Bloom
messages; typed 32-bit fields are checked before Prost can narrow them.
The adapter freezes a 72 MiB reader component policy, applies the existing
LiveRead concurrency/result/authority gates, and checks the descriptor's
Revision before and after source reads and rendering. Details are ephemeral;
they add no Session cache or Query-pool loan. Positions, stored statistics and
bitmap populations do not claim row mapping, membership or usable indexes.

The optional neutral OCF Complete path
([ADR-0199](decisions/0199-admit-complete-ocf-records-through-a-neutral-guarded-path.md))
adds prior header/schema/constructor/codec admission and all-column EOF over
one immutable Arc. It shares existing capture and checked-reader machinery;
current Avro callers retain their path. Original current permits accompany the
success token or guarded failure through raw Arrow aliases, including errors
after partial delivery. Typed causes cannot be detached from their guards.
Its explicit native Deflate profile requires the actual source/artifact/backend
cohort gate; compile-time codec availability alone supplies no admission.
Callbacks and later official normalizers pay their own constructors and preserve
raw information they need. This prerequisite owns no Session/Job, source grant,
scheduler or table capability. The leaf guide and table plan separate selected
code from completed source/native acceptance.

The local Avro OCF adapter uses `prisena-avro` for bounded Header/schema/Block
capture and checked rows through the shared `prisena-ocf` implementation
([ADR-0196](decisions/0196-share-bounded-ocf-reader.md)). The same inventoried
synchronous Arrow Avro reader and codec paths remain selected. The neutral
module accepts delivered Read + Seek values; source authority, native scheduling,
Document/Preview/Query behavior and final source fences stay in the Avro adapter.
Open skips
stored payload while recording real framing/sync extents; retained projections
perform no I/O. Named references remain graph edges and recursive schemas are
metadata-only. Prefix Preview stops at its requested bound; a complete Query
fails on the scan ceiling. Both use delivered readers with source/authority
fences. SDK blocking producers reserve Query working components and drain before
the final Revision check. Block detail reads bounded stored/decoded components
and publishes 16 KiB byte windows in separate coordinate spaces, without record
positions or Session decoded caches. [The ORC and Avro adapter record](FORMAT_REINTRODUCTION_PLAN.md#plugin-guide-adapter-and-reader-checkpoints)
owns its exact source, schema, codec, batch and result ceilings.

The shared `prisena-json` primitive preflights complete JSON syntax and bounded
allocation/work counts before format construction
([ADR-0191](decisions/0191-share-bounded-json-allocation-admission.md)). Avro
uses it for writer-schema JSON under its existing capture ceilings. The caller
owns exact input bytes, later tree storage and semantic expansion; lexical
success proves neither a format schema nor an OCF record payload. Delta uses
it before JSON action, embedded schema and statistics construction, then
performs its own bounded semantic replay. The optional neutral Complete path is a separate full-record prerequisite;
official Iceberg manifest/list normalization, adoption and table row execution
remain separate stages. Existing
checked-reader sources and format dependency isolation remain unchanged.

The optional `preflight_with_rejected_keys` reuses the existing paid decoded
object key and compares it with a caller-owned borrowed list. Each list entry
first consumes one work step, including empty/duplicate entries, before the
existing metered byte/length comparison. It adds no format names, arbitrary
policy callback, second decode, key copy or heap owner. The original `preflight`
uses an empty list and preserves its counters/checkpoint schedule. A match
returns `JsonError::KeyRejected` with the original key-quote offset, independently
of `Syntax`; remaining grammar may not yet have been examined. Earlier limits
and original checkpoint failures retain their classifications and causes.

Delta's shared JSON entry rejects the exact decoded object keys
`$serde_json::private::RawValue` and `$serde_json::private::Number` before its
separate semantic allowance/Value constructor, including escaped keys at any
depth or position. These are legal JSON keys restricted by Delta's input policy,
not by neutral JSON grammar. String values and suffixed names remain ordinary
input. The restriction applies to actions, schemaString, statistics and selected
checkpoint JSON through their existing shared parser. JSON memory ceilings are
not widened; list comparison joins the original cumulative work ceiling.
The parser's borrowed-slice source field is not a measured compiler SizeDelta:
exact stack/layout and native-budget validation remain separate. The
[source proof](research/delta-json-key-policy-proof-20261024.md) binds leaf tests,
aligned shared-reader/Complete cohorts, all13 standard gates and eight paired
Worker tests. The separately built2f33c38e pair passes native Delta key refusal
and existing-format regression; retained Runs, zero source handles and normal
retirement are observed on that exact pair. Full production layout/budget/row
admission remains separate. No production serde feature, wire schema or source
authority is added.

The Parquet leaf retains raw Page-header inspection and field recording in
its private `page_header` module. The bounded protocol is shared through
`prisena-parquet-admission` with exact `polars-parquet-format 0.1.0` (default
features disabled; no Polars engine), under
[ADR-0192](decisions/0192-share-bounded-parquet-protocol-primitives.md). The
existing `parquet.pageHeaderBytes` source ceiling is
independent of the decoder's cumulative allocation-accounting ceiling:
`pageHeaderBytes × (size_of::<usize>() + size_of::<i16>()) + size_of::<i16>()`,
or 655,362 bytes for the default 64 KiB header bound on arm64. Unknown-field
skip depth is 64. Unknown binary extensions are skipped without UTF-8
validation. Actual metadata-source delivery includes bounded read-ahead;
`headerBytes` counts only parser consumption. Metadata names the stored
compression codec without inventing a writer compression level. See
[ADR-0161](decisions/0161-upgrade-the-published-engine-and-toolchains.md).

The same helper has a separate allocation-free Compact footer walk over one
complete immutable FileMetaData body. It counts bounded protocol declarations,
checks the published 59.3 reader's known field/list wire shapes and preserves
caller interruption. It supplies no metadata tree, source reader, decompressor
or row iterator. Its conservative table-metadata profile is not the existing
Parquet product's file policy. Wire depth/count bounds do not prove flattened
schema topology, name/path expansion, constructor interpretation or allocation.
In particular, later handoffs must resolve the published reader's unknown
collection-boolean skip difference before invoking that reader. Exact limits,
statistics and deferred admission gates belong to the
[helper guide](../crates/prisena-parquet-admission/README.md).

The helper's optional `physical` feature adds a source-free `prepare` /
`visit_batches` boundary. The closed footer profile rejects unknown fields
before typed construction; borrowed capture proves flattened schema, amplified
paths and complete chunk extents under reservations. Its strict header and
payload passes validate levels, dictionaries and expanded output; cross-column
Map/Struct coherence precedes Arrow construction. Only checked Page buffers
enter the public FileReader/RowGroupReader-to-Arrow route, with no serialized
reader, schema hint or file fallback. The default protocol-only caller keeps
its existing behavior and lightweight dependency closure.

The current control owns a shared ledger; metadata/capture, scanning and Arrow
scopes reserve before construction and overlap under one ceiling. The borrowed
prepared metadata retains a permit, without retaining a Job control. Each visit
is fresh, drains a Row Group before advancing and preserves original failures.
The optional owned counterpart shares immutable captured bytes/metadata and
returns source-order batches with separate retention leases. Outstanding
leases join the same ceiling before another Arrow unit is constructed; current
control and source owners remain explicit, with no path or raw-reader escape. The caller accounts retained buffer clones
and semantic copies and supplies the source Revision fences; this memory helper
performs no filesystem delivery or source-identity acquisition. Its exact
subset, atomic-unit limits and policy counters belong to the helper guide.
The optional explicit range facade supplies complete footer/column buffers to
the same checked scanner/cursor, at their actual absolute origins. Its named
source profile independently bounds extent, callback/chunk/scratch and cumulative
IO requests; every decoder ceiling remains frozen. One current ledger prepays
raw/callback/metadata/Page/Arrow storage and retained leases. Prepared clones
share one IO ledger and original owner; trusted callbacks preserve permits in
every Bytes alias and avoid Query-owner cycles. The excluded official-Delta
caller uses finite immutable fixture ranges, not application descriptors. Its
limits/authority are owned by [ADR-0197](decisions/0197-admit-explicit-checked-column-range-source-profile.md)
and the helper guide; no native row authority follows from unit tests.
The development Delta adapter uses this feature only for bounded checkpoint
metadata. Delta/Iceberg data-file row providers remain later stages of the
table migration; memory-helper tests are not native acceptance.

## Types across the WebView boundary

Rust is the only definition of every type that crosses the WebView boundary
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
decision 6, phase P6): Tauri command requests and replies, Job Channel
messages, the envelopes of framed raw responses, event payloads and Worker
private payloads. Command and event types live in `prisena-core` (`host_api`
and the modules that own them), private payloads in
`prisena-model` (`document`, `query_result`, `run_evidence`), the plugin contract crate and a
plugin's own engine-free wire crate (`plugins/formats/<id>/wire`: the Parquet
plugin's Quick Look seed, request and account). Each derives `schemars::JsonSchema` and states its bounds next
to its fields: lengths, list sizes, JSON integer ranges (capped at
2^53 − 1), patterns and constant `schemaVersion` strings.

`crates/prisena-schemas` registers the 93 root types (61 output contracts and
32 input contracts, including opt-in diagnostics) and exports them as `schemas/<root>.schema.json`
(draft-07; closed objects; tagged enums as `oneOf`; a field Rust always
serializes is required and, for an `Option`, nullable, while a field Rust skips
when absent is optional and never `null`). `scripts/generate-types.ts` renders
`src/generated/wire/types.ts` (deeply readonly TypeScript) and
`src/generated/wire/validators.ts` (standalone ajv 8 code: strict, first error
only, no runtime schema compilation, string lengths in UTF-16 code units).
Both are checked in and never edited: `bun run wire:write` regenerates them and
`bun run wire:check` fails on drift.

`run_evidence` defines the additive ADR-0181 record contract: a head, the
plan phases in executor order (`RUN_PLAN_PHASES_V1`; all four unless the
Run's envelope names one its Worker could not keep, `planPhasesNotKept`),
operator instances, observations, engine summaries and an end record that
states how many phases the segment holds.
Every engine metric value is a decimal string (ADR-0181 decision 7), as is an
operator's partition count; partition IDs and in-Run ordinals are small
integers that stay JSON numbers (#654 resolution Q7), bounded at 2^53 − 1 and
refused above. Timestamps retain nanoseconds or explicit `null`, and native
displays and ordered labels stay verbatim. Plan-only projections use
`prisena.operator-graph` version 2, one per phase, with no embedded metrics.
The head and plan phases lie outside the per-Run budget and so have a total
bound of their own: every string and collection in them has a static cap
(the Results header's identity, SQL and engine-version caps, 512-character
plan identities, 4,096-character warnings and the plan maxima as lengths).
Observations are independent of their nodes. Every started Query writes one
segment unless the Worker's staged evidence admits nothing of it, and the
Results frame (`prisena-query-run-result-v3`) carries no plan evidence: the
WebView reads every plan phase and metric of a Run from its segment.

Every reply passes its generated validator (`src/api/wire.ts`) and then the
rules a schema cannot state, at its call site: UTF-8 byte bounds,
cross-references (a link to a listed page, an implementation naming a Worker
entry), cross-field coherence (a vault state and its mode, a cursor and
`hasMore`), whole-tree node and depth totals, u64 decimal revisions and the
echo of the request it answers. Requests are typed by the generated input
types and validated by Rust deserialization. `src/types.ts` keeps only
frontend-only state and re-exports the wire types.

The native Generator validates its request at acceptance and checks incoming
progress and publication against that request. Its periodic frontend state
reads project the accepted state without decoding the fixed request again.
Document semantic checks rely on generated schemas for scalar ranges and
ASCII identifier bounds; Unicode byte limits and relationships remain explicit.

The Browser Mock replays payloads the real Worker recorded under
`test-data/mock/` (indexed by `BrowserMockDocumentIndexV1`). Only Vite's dev
server serves them, under `/__prisena-mock/`; every build defines
`__PRISENA_BROWSER_MOCK__` false, and `scripts/check-dist-assets.ts` (run by
`bun run build:bundle` and `bun run frontend-selection:check`) fails a build
output that holds a recording or names that path.

## Native transport, admission and recovery

The WebView reaches the Host through Window-owned Tauri commands (phase P7
removed the Job poll, the submission lookup, the second payload fetch and
twelve commands no WebView path called) and two push paths:
application events (capability directory, settings, Connections, vault,
native menu and window changes) and one Tauri Channel per dispatched Job. The
Host watches every dispatched Job itself and pushes `submitted`, `progress`
and one terminal event (`completed`, `failed` or `canceled`) on that Job's
Channel; nothing in the WebView polls. The Host submits each Job on its
connection's ordered Job channel, where the Worker pushes the Job's snapshots
as they change ([ADR-0168](decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)). A completed Job's result and a retained
projection each return as one framed raw response, `[u32 BE envelope
length][JSON envelope][private payload]`: JSON payloads stay UTF-8 bytes the
frontend parses once, tabular payloads stay Arrow-framed bytes, and no payload
is base64-encoded or nested as JSON text. A Query result's Run Evidence
segment, when the Worker staged one, follows its Results as further framed
raw responses, one per 1 MiB chunk, each fetched once and in order; the Host
verifies the joined segment against its reference and keeps none of it, and
one acknowledgement settles both parts
([ADR-0181](decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)).
Every started Query stages one, sealed whole within its per-Run budget, the
plan phases' 16 MiB and the Worker's staged evidence, which counts every
staged byte and is never passed
([ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)): a
Run it cannot hold whole keeps its Results and less evidence — its plan
phases without its metrics (`notKept`, staged evidence), then fewer phases,
then no segment — and its envelope names each phase not kept and the bound
it did not fit (`planPhasesNotKept`); evidence never fails a Run. The staged
evidence stays at least 16 MiB above the per-Run budget, so an empty pool
always holds one Run at its full budget. A failed or canceled
Query that kept partial evidence leaves an evidence-only result, which its
terminal event names (`resultAvailable`). Once a Query's Results decoded, a chunk refused,
expired or invalid ends the delivery, and the Run keeps its Results and the
plan phases that arrived whole but none of its observations (`notKept`,
delivery interrupted); a cancel during delivery is `notKept` (canceled while
keeping); closing the Run Tab discards the result, fetches nothing more and
publishes nothing — the Run ends as its Worker reported it, a record only.
The acknowledgement still decides, as ADR-0163 requires: a refused or
unconfirmed acknowledgement fails the Run (a revoked source fences late
results), except where the Worker was lost before it confirmed, when the
Run installs without a receipt (#654 Q5). Every other result keeps the same
strict rule: a result its decoder refused, or whose acknowledgement failed,
is not installed (ADR-0163). Requests carry
private payloads as nested JSON objects. Cancellation, acknowledgement and discard remain
commands. The event vocabulary, the watch, the framing and when a Window
forgets a settled Job are specified in the plugin guide's
[Jobs and events](PLUGINS.md#jobs-and-events) and
[results](PLUGINS.md#results-and-acknowledgement) sections.

A Job's reading is local and cannot time out; a channel request the Worker
leaves unanswered fails the connection, which replaces
[ADR-0162](decisions/0162-recover-known-job-observation-timeouts.md)'s
observation recovery. The watch never turns a read into a fabricated Worker
outcome or replays the operation.

Operation failures preserve stable code/subject and optional public diagnostics
under [ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md).
An observed Failure Origin and independent Developer Detail follow
[ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md). Developer
Detail reaches the Workbench only through the paired development policies and
known local or source-free authority. The Host projects and exports log records
against the exact Window, attempt and Job or Session identity.
The frontend normalizes validated Job events and Host refusals once into its
failure state. Opening Tabs, Document reads, Outline, Preview, Runs, and
Generation retain that state through the same request and Session fences as
their results. Editor Windows project the Workspace's same failure record.
The contract crate owns the bounded diagnostic and projection status envelope;
the shared Query executor classifies safe SQL/schema leaves, and Host admission
validates them before the generated WebView boundary. Each pushed channel
snapshot omits detail explicitly to enforce 64 KiB, or ends the channel as an
oversized base response. This does not fragment large result references or
add SQL spans. Instead the contract derives every variable field of a channel
message from that one bound: a Query Run or Generation result envelope is at
most 60 KiB, validated before it is reported (a Generation's before its
publication claim), and the Host refuses a submit that would not fit while
preparing it, as `payloadTooLarge`, so neither ends the channel. The
[plugin guide](PLUGINS.md#the-job-channel) owns the message budget and
[its failures](PLUGINS.md#operation-failures) the exact whitelist, bounds and
protocol-failure behavior.

Host and Worker communicate through two tonic/prost gRPC connections over
private inherited connected Unix streams. The control connection handles
admission, state, cancellation, revocation, release, policy and shutdown. The
bulk connection handles bounded input, results and retained projections. There
is no TCP listener, socket-path discovery or runtime reconnect. Beside the
startup stream and those two lanes the Worker inherits a Unix datagram
socket, which carries the source descriptors the Host opens for local Opens
([ADR-0165](decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)).
The supervisor also owns the native Worker Log for each launch attempt and
retains the process reaper's observed exit. The optional one-way startup log
pipe is separate from the Worker control, bulk, source and performance lanes.
See [the native lifecycle](PLUGINS.md#start-hello-and-epochs).

Prepared Jobs hold their source/output descriptors locally and bind to the
original connection. One Submit takes the rights, finishes local/staged/channel
preflight and only then sends them. An authenticated Worker claim guard owns
both rights before admission; refusal closes them. Ambiguous delivery fails
the epoch for supervised reap. Ending the persistent Job channel retires its
descriptor inbox and epoch. Source release retires the grant's descriptor owner;
active file aliases remain valid until their last Drop, while terminal records
retain no released descriptor merely for identity.

Optional native Open file-lease policy is frozen through validated selection
and deferred provider binding. A typed `FileReadLease` owns the exact read-only
source OFD plus one Host-only parent FD until Submit. The declared mode, byte
cap and at most four literal suffixes cannot be replaced by an ordinary File
or an unrelated policy/path. Final no-follow identity and ENOENT-only sibling
checks run before any right is sent under the original absolute admission
deadline, after lane-lock acquisition and before each nonblocking retry. The
full lease/parent stays owned through successful send or failure; the existing
two-second send bound also applies. Local checkpoint refusal commits no right;
transport ambiguity retains the epoch fence. File selection canonicalizes the parent and preserves the no-follow
leaf basename. The Worker independently checks received kind/mode/static cap;
its later Session Revision is distinct from Host admission metadata. The same
OFD survives transfer and aliases to last close, while the parent stays Host-only.
This opt-in selected-namespace mechanism is implemented and tested with synthetic
declarations. DuckDB metadata enables its exact policy; the
[source-bound ARM native workflow](research/duckdb-metadata-native-verification-20261027.md)
passes at `b99d1001`. Automated cohorts and proposed native resource adoption
remain separate. The mechanism grants no complete recovery or row-reader
authority.
[ADR-0217](decisions/0217-admit-declared-standalone-file-read-leases.md) owns the
boundary and separate native gates.

The Host also owns one unique 0700 Worker scratch directory through process
reap. The Worker receives its fixed FD/path pair and verifies identity/uid/mode
before confinement. After leader reap and an empty process group, Host cleanup
uses descriptor-relative no-follow traversal with 16,384 work checks, depth 32
and a two-second cooperative deadline. Replaced/moved roots and cleanup failures
are reported; Host-crash orphan recovery is not implemented.
Native exit waits for supervisor completion rather than its initial admission
fence. The shell joins on final `Exit` as well as a prevented `ExitRequested`,
because AppKit Quit can bypass the request event and process exit skips owner Drop.
[ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md) records
this implementation candidate and its independent acceptance gates.

At application start the Host runs `prisena-default-worker --describe` once
and admits the result only against its own compiled `BUILD_ID` and protocol
version. Each spawned process repeats that check in its startup Hello,
including the plugin id, a fresh nonce and epoch, and the operation catalog
and private payload fingerprint from discovery. A mismatch fences the
affected Workers with a diagnostic. The Host logs the binary, build and
admitted plugins.
[Building Prisena](BUILD.md) and [native lifecycle](PLUGINS.md#native-lifecycle)

The live capability directory projects availability and source applicability
separately. Recognition and UI capability queries do not start Workers. The
first operation can start a selected Worker lazily. Explicit Retry reuses its
admitted description and starts a fresh epoch after the old process group is
reaped. Jobs and Sessions stay bound to their original epoch.

Open, live Preview/Introspect, Query and Generate execute as Worker Jobs.
Retained projections are synchronous, bounded reads of already-captured
evidence with no source I/O. Accepted work freezes producer and policy
snapshots; later settings changes affect their declared timing boundary and do
not rewrite accepted work.

A Session has at most one unfinished Query; an owning Window has at most one
unfinished Generation Request. Eligible work can overlap across Sessions,
Windows and plugins within each plugin's capacities. Cancellation installs a
fence then retains execution capacity until drain completes.

Within each class, pending owning Windows rotate and each Window keeps FIFO;
Editor Windows retain their Workspace's owner. Running work is not preempted,
including credential wait. A single occupied Query slot still makes other
Windows wait.

Resource Settings and fixed wire/parser bounds are distinct; see [Application
Settings](APPLICATION_SETTINGS.md) and the [plugin guide](PLUGINS.md#bounds-and-authority).

Shared Query resources follow [ADR-0169](decisions/0169-share-query-resource-reservations-by-worker-cohort.md).
The assembled adapter owns one neutral reservation ledger; each Query wraps
its existing local DataFusion pool with that account. Fallible growth checks
both limits and rolls back local growth on shared refusal. Infallible growth
can overcommit and is counted honestly; overcommit gates new Query admission
and starts, and shrink wakes queued work. This is not an RSS/allocator limit.

Changes to either shared limit, including increases/null transitions, ACK the
latest target without waiting. Existing nonterminal Query Jobs drain under one
effective cohort; new Queries are rejected during the barrier. Other classes
and result claims continue. Pure terminal results do not block activation.
After finalization and zero-account cleanup, the scheduler atomically activates
the latest target. Withdrawal to effective values cancels the barrier.

Query retained values have a separate opt-in original hold
([ADR-0222](decisions/0222-retain-original-query-value-owners-through-result-encoding.md)).
The SDK guard lends an already-admitted value-only Arc before SQL/planning;
Query retention moves its hold into the result, including an empty typed schema,
and keeps it through final bounded IPC encoding or errors. Source stop/drain and
final verification still precede publication; schemas/batches release before
payment, and all value/error aliases precede original account-zero. This hold
contains no source/guard/Task/runtime and grants neither new credit nor source
or row authority. Binding borrows the one actual Task Arc and records only
Weak identity. At settlement, the source hold is established before the planned
attempt so a first-stop unwind drops plan/context values before the source's
original payment. Public bare Arrow/schema extraction needs independent covering
owners; retainer lifetime is not a buffer-attached W proof.

Weighted Query heads retain Window FIFO. The first head unable to fit receives
fixed max(P−1,0) successful-start bypass credits for the then-pending P Windows.
Later arrivals do not renew them. When credits run out, starts wait for that
head's units; other classes continue. No running Query is preempted.

Optional local LiveRead accounting follows
[ADR-0204](decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md).
Its Job account seals zero bytes/registrations after actual adapter join and
closes before either ordinary/local slot returns; leaks/stale mutation fence
the epoch. [Proposed ADR-0206](decisions/0206-lend-one-actual-local-live-read-engine-context.md)
adds one combined compiled resource-core/typed-options profile cached in the
existing selected declaration values. Worker `local_live_read.rs` authenticates
the Job/account and creates the actual runtime/pool; SDK `PreparedLocalContext`
constructs the one Session/task on those resources with the same cached config.
Its private fixed arrays strongly retain original 2/25/21 rule allocations plus
the planner. `LocalLiveReadContext::with_current_default_state` borrows/validates
current rule and resource identities without waiting; its closure must not re-enter
raw Session methods. `validate_snapshot_origin` checks the actual owning Snapshot
before immutable use. These are current identities, not a Job capability, complete
budget or arbitrary mutation-history certificate. Existing raw negative controls
remain; restoring original Arcs passes. Witness/task/Session drop precedes actual
runtime join on success/error/cancel/unwind, retaining existing alias/account
obligations. Local spill and recursive CTEs stay disabled; Query settings/cohort/
executor/Run evidence stay separate. The [scoped proof](research/delta-logical-origin-components-20261025.md)
records the test-only logical components and actual verification limits.

The actual blocking outcome may retain one already-funded original payment
through its original `Any` panic payload's last Drop. Handles hold only a Weak
slot reference and the slot holds only a Weak Account reference; the outcome is
the strong slot owner. Payload Drop precedes slot close/payment release, outside
slot/account/runtime locks, including abandoned outcomes. Duplicate install
preserves the first payment; late install fences the account/epoch. Ordinary
result/failure moves close the slot immediately, so escaped aliases must retain
their own payment. This is not automatic result funding, a new allowance or an
arbitrary-destructor guarantee. Open/LiveRead have no execution timeout; the
Tokio timeout/discard probe tests only the framework outcome. New control/handle
and selected backend Layout qualification remains separate from lifecycle
mechanism evidence. The clean 122ef existing-caller native record observes five
live Workers at source-FD0 after all tabs close while the Host retains one
Generate-parent DIR until normal Quit; it proves no native local-account zero
or installer invocation. [Proof](research/local-unwind-payment-proof-20261025.md).

The caller drops context owners and joins actual queued/running runtime work on
every outcome before Job-owned sealing/retirement. Producer stop/drain/final
Required validation and original P/W/covered-Session/Arrow/error last-alias
ownership remain separate. The pure `QueryPlanningOwner::control_bytes()` getter
creates no credit or policy allowance. Historical main638+22-path Snapshot18,
focused10 and standard13 observations retain their identities. Fresh89f3befd
on main586a724a repeats Snapshot18/focused10 and passes five-format existing-
caller native compatibility, including retained Runs, source FD0 on the same
live Workers before normal Quit and process reaping. Current-parent13 standard
gates also pass at89f; the historical638 totals are not relabelled. At that historical checkpoint all production adapters remained None; that native regression does not qualify the later ordinary Delta Some source candidate or Hudi candidate Some profile. The test-only partial quote
retains4 required evidence items and supplies no complete Preview allocation
or provider-row admission. ADR-0206 remains Proposed. The
[plugin contract](PLUGINS.md#optional-local-liveread-resource-accounts),
[source proof](research/local-live-read-context-snapshot-proof-20261024.md) and
[migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md) distinguish these gates.

## Query

The current source adopts the canonical value-only `RetainedValueOwner` from
[accepted ADR-0222](https://github.com/prisena/prisena/blob/main/docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md).
The guard lends an existing admitted Arc once, before planning; the same owner
is cloned into retention before schema measurement and held by a private bound
Job continuation until its runtime, providers and encoder consumers have gone,
including errors and unwind. Retained schema/batches drop before their hold.
This adds no source, Session, Task or runtime authority and creates no allowance.
Source shutdown/final verification remains separate and earlier. Escaped bare
Arrow or schema aliases require their own original covering payment.

The [DuckDB P5 candidate](research/duckdb-row-source-candidate-20261027.md) composes
that hold with value-only strong retirement anchors and original P/W ownership.
An invariant refusal retains all original value/payment state, so the real
Query account cannot report zero or reuse that credit. It does not retain a
source to extend value life. Its adapter and generated declaration now wire
Preview/Query and complete eligible-table hints as source candidates. The
`fe0bce50` scoped natural cohort passes 304 component tests/four ignored,
ten actual DuckDB Hosted and seven unique neutral lifecycle tests, plus
five-package all-target strict. This verifies the tested source/value/Job
fences in-process. Later source-bound signed ARM rows at `5f7b5c47` and
integrated `cf2f1997` checks are recorded in the
[development verification](research/duckdb-local-readonly-development-verification-20261027.md); final gates bind `cf2f1997b94702d893e80ba73150305c37620d65`.
The older `005e7bb8` phase retains its own qualification.
Neither declaration nor these tests establish allocation-completeness or a
whole native heap/RSS/read-volume bound.

The decoder's actual closed primitive mapping includes Null, Boolean, signed
and unsigned 8/16/32/64-bit integers, Float32/64, Utf8, Binary, Date32 and
second/millisecond/microsecond/nanosecond timestamps; timezone-aware timestamps
use microseconds/UTC. Date/timestamp infinities refuse. Every column of a stored
base table must be supported and none generated, including for projections.
Per scan, 16 MiB covers cumulative managed values/aliases, with 8,192 rows,
1 MiB copied buffers per batch and 4 KiB variable cells. Four database owners
per process and eight scan connections per database are distinct caps.
Ordinary database/connection calls serialize under each database's mutex;
independent fetched-chunk copying, returned batches and consumer waits do not
hold it. Interrupt uses its generation-checked connection slot gate. Open's
10-second, Preview/scan's 30-second and final source witness's 10-second controls
are cooperative; native lock waits/calls may exceed them. Native C++ heap/RSS
and physical-read volume remain outside these managed quotes.

The neutral SDK Query binding has two closed layouts. Existing adapters retain
`QueryTable` through the default `query_binding` hook; database adapters return
`QueryBinding::Schemas(QueryCatalog)` with bounded owned schema/table components.
The operation declaration chooses the layout before the actual Query
TaskContext exists. Schema-qualified mode disables DataFusion's virtual
`information_schema` so source relations can use that schema without being
intercepted. The private Worker `query_registration` module owns admission,
programmatic registration, the one aggregate stop/final-source guard and full
resolved registration keys. It never sends user SQL to an adapter or creates
another executor, runtime, memory account or source scope. Binding destruction
requests source stop while its providers are alive, then releases those providers
before its guard, including admission refusal and unwind. The separate original
value-only hold still spans the complete Job and encoder; field order does not
replace that hold or prove that external aliases have retired.

At most 256 relations have 1–1,024 UTF-8 byte components; duplicates and partial
or unrepresentable catalogs fail as a whole, and empty catalogs remain empty.
Run Table Bindings come from actual logical TableScans including subqueries,
intersected with catalog/schema/table keys and ordered by registration. Catalog
wire labels quote each component independently and remain opaque to the UI.
An optional Rust-owned overview `queryCatalog` supplies the same callable set,
raw bounded column-path hints and an optional explicit default. Catalog mode
has no fabricated `data` table or inferred unqualified default; absent defaults
start `SELECT 1`. The plugin guide owns exact hint/result bounds. This neutral
implementation grants no native database reader, allocation or row authority.

Query executes as a Worker Job: read-only DataFusion SQL against the Session's
declared relation layout and exact source revision, with bounded
results and one producer-owned Run Tab per accepted Run (ADR-0180). The
request is the Run Input: the SQL and its Capture Profile
(`captureProfile.runtimeMetrics`, `collect` or `off`); with `off` the executor
draws the Executed phase without runtime metrics and reads none.
In the legacy layout, beside `data` a plugin may register metadata tables its Session retained,
built only when a plan scans them and read with no source I/O. Parquet's
`row_groups`, `column_chunks` and `pages` build the columns a scan projects.
A row-admitted Delta Session's `files`, `tombstones` and `history`, a
row-admitted Paimon Session's `snapshots`, `schemas`, `manifests` and
`files`, and a row-admitted Hudi Session's `timeline`, `properties` and
`files` pay each scan's batch from the Query's original planning P before
building it, and their schemas stay paid through Results encoding
(ADR-0234). The Open names
the tables with their columns for completion, and the Run header names the
tables a statement read.
Since phase P4 of `docs/SIMPLIFICATION_PLAN.md` (2026-09-27) Query is a runtime
service: a plugin supplies its Session's `QueryBinding`
(the default hook preserves `table_provider`) and the Worker's shared executor owns
the `SessionContext`, the read-only guard (one statement, no DDL/DML), the
frozen settings, row and byte bounds, cancellation and result encoding. The
result is one framed payload, a JSON header followed by an Arrow IPC stream,
delivered as the payload of one framed raw response (`fetch_format_job_result`)
and decoded once by `src/api/tabularPayload.ts`; Data Preview rows use the
same framing. Its plan phases and metrics follow as the Run Evidence
segment, read chunk by chunk by `src/api/runEvidence.ts`. The frontend renders
every Run with one shared page whose addresses remain Results (Rows in the
virtualized `ArrowGrid`, or the retained Arrow batch summaries), Plan (one
retained phase) and Profile. Results renders through the Run Results Tool in
the bottom Panel; Plan or Profile stays in the editor beside it. The selected
Plan operator renders through the Plan operator Tool in the right Side Bar.
Plugins never see SQL and define no private Run type. Exact bounds and header
fields are documented in the plugin guide's
[payloads](PLUGINS.md#payloads-across-the-boundary) section.

Before synchronous provider binding, the Worker creates its one actual Query
runtime, SessionContext and retained TaskContext using frozen settings and the
actual Job memory account (ADR-0202). Binding borrows those resources on the
existing blocking caller; registration, SQL preparation and drain consume that
same context, with the exact TaskContext Arc. An all-outcome synchronous source
stop precedes runtime cleanup; table Drop is a fallback, and a pre-return native
binding attempt owns its own stop obligation. Stop/final validation/runtime join
and last paid value/error release remain distinct fences. No new runtime, pool,
Query weight or source/RSS account is created.
The binding request borrows the retained `Arc<TaskContext>` itself, so native
readers can capture its Weak identity before later Fn4 execution. The Worker
already owns that Arc; forwarding the borrow adds no strong copy or Task.
Ordinary funded binding also borrows the original Job/account witness after
Worker verification of the concrete pool's same ledger/account. It retains
no credential and creates no account or LocalLiveRead handle. Native admission
still checks the current Session/window/source and actual Task/P; an absent,
foreign or retired witness is refused by that funded path.

A separately prepaid immutable Query result token may cross source retirement
to actual Arrow encoding. It retains schema/value P only, never a readable
Session, Task, provider/plan or runtime. Payload fields precede the token in
stack owners so zero-column/zero-row output and unwind release values first.
This does not replace source stop/join/final validation or terminal account-zero.

SDK synchronous scans share one producer/account/drain module. The direct
`blocking_batch_source` variant admits working bytes in the supplied actual
TaskContext before its three-argument factory; `blocking_source_table` preserves
its two-argument table adapter. `SourceWorkingOwner` clones extend that same
prior memory charge, without enlarging it. The optional owned physical helper
returns checked source-order batches with explicit retention leases. An adapter
keeps each lease until all derived Arrow buffers quiesce; producer drain alone
does not release downstream storage. Caller containers and all overlapping
leases fit the same original allowance. [ADR-0195](decisions/0195-admit-owned-checked-data-handoff.md)
selects the excluded finite Delta proof, not an application row reader.

The optional funded source driver adds real planning P and actual-execution W
owners with one fixed atomic subdivision each. All W owners retain their P;
clones extend those charges without minting capacity. Prior source declaration/
drain/channel/checkpoint controls join each ledger before construction; emitted
buffer and error aliases retain original leases. Resource identity is Weak
runtime/pool/exact immutable options, explicitly distinct from full Session or
source authority. Opaque DF/Tokio task/engine wrappers and scheduler/tracing
remain owned/drained by the existing runtime, outside this source/RSS account.
The single source producer/drain and existing legacy paths are shared.
The source-only one-use `QueryEncodingScope` additionally binds a witnessed
actual Task allocation to the same original P before output encoding. Its enter
uses the original actual pool/account and zero source-driver bytes; it starts
no producer/runtime/account and does not change P's resource-only contract.
The shared closed flat Rows source quote derives W from actual schema/metadata,
<=100 rows and named original retainer/header/default IPC/FlatBuffers requests,
including four-byte UTF8 characters and original Binary truncation. Its prior
lease lasts through all temporary encoding values on return/error/unwind.
Separately paid final LiveRead receiver bytes retain no source P/W. Source
aliases, drain/final Required and native adoption remain separate; these new
shared source/tests have not been compiled or run.
An additive Fn4 funded-table entrance also borrows the exact executing
TaskContext Arc alongside the same original W. The queued/running producer
holds that Arc only through its actual cleanup, before dropping W/P and source
registrations; factory/declaration and driver quotes use their actual concrete
Layouts. It adds no second executor or owner and leaves Fn3 interfaces intact.
The pure typed `funded_source_execution_control_bytes()` exposes that same
SDK execution-control contribution before any W registration; decoder/alias/
error payloads remain separate original charges. Exact task forwarding does
not replace native Session/Job/source checks, and
no current task, runtime or deadline may enter an Inspection Session. SDK tests pass 133 units at `c387b85a` with the standalone Tokio profile and 135
at `a39b1b22` under the actual five-format Worker graph, including its selected
Tokio `parking_lot` feature. These source-bound tests do not complete native
source/allocator qualification or either format’s full P/W and row admission.
[ADR-0198](decisions/0198-fund-current-query-source-planning-and-execution.md)
owns the boundary; native held-member integration, complete planning/DV admission, alias and
source fences and native Delta/Iceberg adoption remain later integration.

The opt-in SDK `local_table::query_reads` path
([ADR-0200](decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md))
subdivides those original owners for actual held-member buffer/error storage.
It shares a Metadata/Data/total syscall ticket account across view clones while
keeping memory leases through last Bytes/Arrow/error aliases. The original input
and current Job are borrowed per read; scope identity alone keeps no naked
Session metadata/FD alive. Legacy Open CaptureRuntime accounting still uses the
same loop and its original precedence. No new store/runtime or source opening
is supplied. The optional ADR-0201 layer adds P-funded Required verification on
the same verifier, one original-input CAS slot for shared temporary FD headroom,
and register-before-schedule activity. Synchronous stop closes new work; unique
wait/final tokens require actual cleanup, settled tickets and current Required
verification. It does not replace Runtime join or actual terminal account-zero.
Safe aliases retain original payment after source quiescence. Covering native
Session retention is supplied by the optional ADR-0203 publication below;
Preview policy and table-provider/row adoption remain required. Mechanism tests
grant none of that row authority.

The frozen native table input can check a fresh delegation through the same
runtime authority matcher: both live grants, exact Source Reference/form and
selected metadata, and actual held-directory device/inode. The matcher borrows
resource-owned descriptor Arcs only for metadata checks and retains none after
return; source release still retires grant resources while stale authority
clones exist. Display labels cannot substitute for this identity; root rename-and-replacement
is rejected even when labels agree. No path,
member, grant, account or descriptor is acquired by matching. Both native test
observers forward it, preserving the #775 access observer alongside listing-only
behavior. Actual Job/Task, Session ownership, source drain and final Required
fences remain independent. The selected Paimon cohort has [source-bound shared
component results](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures)
at `30bb6e41` / `46c138f4`; these activate no format capability or native adoption.

Optional covered Session publication retains one original SessionAdmission
record through actual metadata/FD cleanup. One Arc<CoveredSession<S>> owns S
before a unique private token; lookup removal/revocation is immediate, while
credit waits for the last real covered hold. Native Delta uses this for its
metadata-only Session. Original Open capture prepays new exact wrapper/Arc/key
storage, independently remeasures and seals, then move-only publication checks
that same full sealed audit and original ledger identity. No second reservation
or per-Session lock/Arc is created. Queued readers hold the actual covered Arc
before scheduling; original paid keys drop before S/token outside store locks,
including explicit store destruction. Ledger poison remains conservative.
Source/account-zero, actual runtime join and independent value aliases remain
separate fences; this is neither a source grant nor an RSS bound. Legacy
publication keeps its existing immediate-release semantics. The
[plugin guide](PLUGINS.md#covered-session-publication) owns API/accounting details.

The frontend validates the complete frame and header bounds before Arrow
decoding. A body view whose backing offset is not aligned to eight bytes is
copied once into an aligned `Uint8Array`; aligned bodies retain their view.
This preserves Dense/Sparse Union vector metadata across variable JSON header
lengths and enclosing framed-response offsets. It changes neither the wire
format nor its payload bound.

How the Query editor page gives way in a small Pane is described with the
Tabs that show it, under [Editor Tab presentation](#editor-tab-presentation).

Each Query execute call owns its runtime through every exit and synchronous
shutdown. The shared Worker prepares a `prisena-query::PlannedRun`, which
owns the actual execution root, the first three plan artifacts and bounded
row-retention state. Its one drain attempt borrows that owner: an execution
error or a dropped drain future leaves the same root with the caller, and
neither can trigger a second execution. Planning errors have no prepared
owner; explicit stage and execution-start state distinguish them from an
interrupted attempt. The Worker handles cancellation and panic separately
around preparation and drain. A drained owner is settled outside the
runtime: with runtime metrics collected, the Query runtime is shut down first
(on a thread of its own, waited for at most 2 s after the root stream ended,
or half the cancel drain), so every task the execution spawned is gone; the
Executed phase and the metric inventory are then taken with the plan alive,
the plan, context and providers are released, and values are frozen into a
Capture Outcome (`prisena-query::terminal_capture`, ADR-0180 decisions
10–12). Off keeps the old order: plan, providers, then runtime.
Its frozen `executorThreads` defaults to 1 (current-thread);
2–16 bounds its async workers. Its nested blocking pool has a separate maximum
of 512; the calling Job thread and main-runtime finalization are additional.
Query runtime drop drains only its own tasks and joins its own worker/blocking
threads before the adapter returns on the calling Job thread, including the
barrier's thread. A reader's cancel that reaches a Query after its Results
are in leaves the Job Succeeded and stops only its capture (`notKept`,
canceled while keeping), wherever it lands — the barrier, the wait for the
runtime's last cleanup, the freeze or the segment's writing — until the
capture is kept at one Worker-local claim the cancel races; every succeeded
Run takes that claim, whatever its capture kept, and a cancel after it is
too late (`AlreadyApplied`, `kept`), as for a published Generation (the runtime records why each Job is canceling: the reader's
request, owner release or revocation). The common runtime checks the authoritative account after execute's blocking
task returns, before result preparation, even when cancellation/error/unwind changes
the outcome. It then prepares and finalizes the result as a separate step.
A retained HashJoin plan can hold a reservation; nonzero registrations/reservations or accounting faults
fail the epoch without releasing capacity or publishing a normal terminal. The
Job retains its permit through finalization; terminal publication and
permit release follow completed execution/drain and finalization. Partition
count remains an independent DataFusion setting; there is no shared executor
or complete process CPU/RSS budget. Optional per-plugin Worker Query
reservation capacity and weighted execution units are described above.

Plan metrics come from the exact executed and drained physical-plan `Arc`.
`prisena-query::run_evidence::ExecutedPlan` retains the implicit
`CoalescePartitionsExec` that DataFusion otherwise creates temporarily for a
multi-partition root. The Planned artifact still draws the planned root;
Executed evidence and spill readings use the actual execution root. A
zero-partition root keeps DataFusion's empty-stream behavior. DataFusion
55.1.0's `ScalarSubqueryExec` would likewise merge a multi-partition subquery
input (a child after its first) through a temporary `CoalescePartitionsExec`
whose metrics no plan reaches. Preparation therefore places that
`CoalescePartitionsExec` over each such input itself
(`coalesce_scalar_subquery_inputs`, beside the CrossJoin cooperation
wrapper) before the Planned artifact is drawn. The wrapper is what executes,
so it is visible in the Planned phase too, both physical phases draw the same
instance, and the freezer marks its operator record `implicit`. Subquery
inputs with one partition are left exactly as planned.
DataFusion 55's named peak-memory metrics retain their byte unit; arbitrary
operator gauges retain their native unit. A plan phase's nodes optionally
retain up to eight producer-measured shortfall kinds, each referencing at most
sixteen retained projection warnings; every kind names the projection's own
graph or text, since a Run's metrics are never cut (ADR-0180 decision 14).
Counts remain located on real artifact-local operators; unvisited subtree
roots are lower bounds. The exact executed `Arc` is unchanged. [The plugin guide](PLUGINS.md#query-plan-evidence-and-shortfalls)
states the bounds, warning-scope aggregation and how Plan and Profile read
a Run's metrics. Expanded warning evidence scrolls separately at 128 CSS
pixels; the focusable artifact scroll region preserves a 240-pixel minimum
Map/Raw surface without changing the Dock's requested region sizes. Profile
is no longer inside that region: it is the Run page's own view (#655 D6),
which keeps its own 240-pixel surface the same way.

ADR-0181's evidence path rests on two steps the Worker's terminal capture
calls. `inventory_runtime_evidence` copies one actual graph's
identity, native labels, partitions and parent edges and retains the
`MetricsSet` handles exposed at that moment, reading each instance's
membership as the walk reaches it. It directly retains no strong
execution-plan reference. After releasing engine owners, the caller consumes
the inventory to freeze values into immutable operator, observation and
engine-summary NDJSON records; this preserves updates to existing handles
made by final plan destruction. Membership is fixed at inventory, and
releasing owners stops nothing by itself: dropping a plan-held `SpawnedTask`
only requests its abort, so the caller must still wait for the producers it
started (the Query runtime's shutdown, for example) after release and before
freezing values it treats as final. A Custom metric can itself own arbitrary
resources, so absence of a direct plan reference is not a generic producer-stop
proof. The inventory is not a live registry: later registrations are absent,
and the caller must establish the collection window and stop proof separately.
Native labels and values synthesized by `metrics()` belong to the inventory
window; freezing afterward does not rerun those plan methods.
`freeze_runtime_evidence` remains a compatibility inventory-and-freeze wrapper.
The remaining runtime-record allowance excludes other non-plan bytes such as
head/end, which the segment owner must account for. Actual serialized bytes,
including escapes and line endings, are checked; budget, cancellation and
formatting failures return no partial records, and a budget failure reports
at least every observation whose membership the walk read. Record buffers
never reserve past the allowance and are shrunk when each step ends, so the
frozen runtime records' allocation is their encoded length, which the
staged-evidence ledger will count (`encoded_records().len()`). Summaries are DataFusion's
own `MetricValue::aggregate`, the arithmetic its EXPLAIN ANALYZE prints: a
Time source of 0 still adds 1 ns, so [0, 0, 5] summarizes to 7 ns, and a time
summary's `recorded` count says how many sources recorded a value.
Identity lookup applies only to the original live graph. Neither step stops
producers or establishes a terminal barrier.
`src/api/runEvidence.ts` incrementally validates the new segment against its
generated schema, frozen request echoes, plan bounds and graph/reference/count
coherence. A complete segment holds exactly the plan phases its envelope
does not name not kept, each in its executor place. With operator records, every Executed node names an instance of its
kind (a prefix when the projection cut the kind) consistent with the
executed graph's root and parent edges; without them, no node names one.
Runtime observations are published only after the entire segment
validates. Interrupted delivery may retain complete plan phases, fewer than
the segment holds, after their plan-local checks; their runtime links remain
unavailable without the complete operator records. An envelope that states
no segment leaves nothing to fetch, and the Plan view names the phases not
kept and why. A tracked Rust-emitted golden segment
(`tests/fixtures/run-evidence-golden.ndjson`) is compared byte for byte by
the Rust suite and decoded by the Bun suite. A claim feeds it chunk by chunk
(`RunEvidenceReader`), checks the end record's counts and the Capture Outcome
against the Run envelope, and keeps the result as the Run Tab's one Run
Evidence: `src/workbench/runMetrics.ts` indexes its metrics by Operator
Instance and reads each value exactly (a BigInt only for display
arithmetic), and `src/workbench/runProfile.ts` says what Profile reads.
Profile's reading model, `src/components/run/profile/profileModel.ts`, is
built once per Run's metrics and cached by them: per-observation typed-array
columns (instance, metric, name, partition, label tuple, flags, repeat rank,
value order) beside the plan-order tree, each instance's share of the Run's
summed engine `elapsed_compute` summaries, partition strips and heat cells.
A label list is numbered by its labels' names and values — one label by its
name and then its value, several by the JSON of their [name, value] pairs —
never by their `name=value` text, so no name or value holding `, `, `=`, a
quote, a control character or nothing can make two lists one, or one a
repeat of another; a facet counts an observation once per label it carries,
and a heat cell column reads its values from the labels themselves. A heat
grid keeps only its filled cells, never more than the metric's observations,
and the inspector draws only the cells in and around its view (the active
one always) under sticky label and partition heads, so thousands of label
values over 64 partitions draw about a thousand cells, not 190,000. A label
value is written over every few columns from the first (`heatHeadCadence`:
as few as the longest value needs, at most eight), a longer value cut in its
middle (`heatHeadText`), so any window's head row reads; the head the view
starts inside is drawn from the partition heads' edge, and only where its
words fit there whole. The grid's focus ring goes round its scroller, not
round the whole laid-out grid.
A search and its listing, facet counts and the three toggles are one pass
over those columns, and a sort compares precomputed keys, exactly past 2^53
on a tie; at the default budget's largest Run (about 380,000 observations)
both stay inside #656's 50 ms and 250 ms on JavaScriptCore, so they run on
the WebView's main thread (`scripts/measure-profile-reading.ts`). Its long
lists lay their rows out in at most 15 million pixels, past which a scroll
position stands for its share of them (`virtualWindow.ts`), so no engine's
layout limit caps them. It merges nothing: every figure it shows is an
engine summary or a real observation, beside each operator's share of the
summed summaries and a cell's shade against its strip's highest (#655 Q1,
Q2).

## Storage Access Layer

`prisena-storage-access` owns sessions, operation
envelopes and the non-networked loopback backend. The Host serves reading
Jobs on the [Range Channel](PLUGINS.md#remote-range-sources), and Core
verifies the source before supply and before publishing success. An
opt-in Parquet catalog uses the Range Channel for Open and later reading
Jobs. The loopback development selection fixes the picked file's parent
directory by descriptor and reads the selected name through the access
layer. The first observation checks the picked file's device and inode
against a descriptor held from the picker. An explicit Open Latest
observes the current file at that name. The default Storage Browser uses the
Local Driver. The remote development selection adds the SIMPLE HDFS Driver,
Connection and Path Checks and single-file Parquet Open, Preview, Page reads
and SQL. The automated tests use a stock Hadoop SIMPLE fixture.
[HDFS reading](HDFS_REMOTE_READING.md) ·
[Stock fixture](../spikes/hdfs-app-acceptance/README.md)

On 2026-11-19 the owner decided to target stock
HDFS clusters, to build one storage access layer before any remote protocol
resumes, and to replace byte-by-byte accounting with coarse budgets.
[ADR-0297](decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
[ADR-0298](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
and [ADR-0299](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
record those decisions.

Each group of statements below names its source:

- **An ADR item or a §9 item.** §9 is the list of eleven items in the
  [restart plan](research/remote-storage-restart-plan-20261119.md#9-按推荐接受的-11-项).
  The owner accepted the eleven with one reply, without reviewing them item
  by item. The other details of the three records are that plan's
  recommendations. The owner may correct any of them.
- **A D1 recommendation.** These are implementation contracts proposed by
  [#1079](https://github.com/prisena/prisena/issues/1079), here and in the
  [plugin guide](PLUGINS.md#remote-range-sources). The owner has not
  reviewed them individually and may revise them.

### Host interface and dependencies

**A1 implementation.** `StorageAccess` runs backend calls on two dedicated
Tokio threads and admits at most four running blocking I/O tasks. A caller
registers an authorized session key, starts an operation with a named
envelope and passes the session handle and operation ID with each request.
Finishing or canceling an operation admits no further calls. Idle expiry
drops the backend after the last operation and its I/O have ended. The
`loopback` feature provides the test and development backend. It reads
through a caller-held directory descriptor, refuses symlink traversal and
derives a file witness from descriptor identity, size and timestamps.

The layer queues range requests before dispatching backend work. A
range reply keeps its slot and buffer capacity until the caller drops it
after delivery. Deadline, cancellation and a closed session stop queued
and active calls. The caller's delivery rechecks the operation's validity
and preserves usage if it refuses a completed reply. When a blocking call is
already running, the layer joins it and records its actual usage before
releasing the slot. Source and wire
allowances cap byte I/O against the shared operation counters and return
unused capacity. The Host graph gate checks the crate on both macOS targets.

**H2 implementation.** The standalone NameNode and DataNode clients use
HDFS V2 for SIMPLE, one NameNode and stock plaintext block reads. One bounded
operation tracks RPCs, block segments, TCP attempts, decoded source bytes and
wire traffic across retries and partial packet bodies. DataNode reads require
file and protection observations from that original operation. The NameNode
decoder identifies the four refused file families and a configured
authentication-method mismatch.
[NameNode](../crates/prisena-hdfs-nn/README.md) · [DataNode](../crates/prisena-hdfs-dn/README.md)

**H3 implementation.** The `hdfs` Storage Access selection owns a reusable
NameNode client and the bounded closed-file observation decoder. The
original operation owns its NameNode connection, selected directory and
admitted read source. Only a clean finish returns the connection to its
session. Each protocol call uses the Storage Access counters immediately.
File witnesses retain ordered block identities and exclude replica addresses
and token material. A later stat observes the file again while the operation
keeps its admitted read source. HDFS range slots include fixed DataNode
transfer-buffer headroom. The layer reports unsupported Connection configuration
and encrypted transfer separately from malformed replies. The Range Channel
uses its existing `EndpointUnavailable` code for those two stage refusals.
[HDFS remote reading](HDFS_REMOTE_READING.md#stock-simple-backend)

**ADR-0298 items 3 and 7, ADR-0299 item 6 and §9 item 2.** The layer runs in
the Host, with protocol I/O on its own threads. Storage Browser Drivers
obtain a Storage Session during preparation. A Workspace Root authorizes
discovery of a scope. An explicit Open separately authorizes reading one
file with a bound Revision Witness. Local descriptor delivery is unchanged
(ADR-0298 item 6).

**D1 recommendation.** The Local Driver keeps its existing interface and
does not go through the layer. `prisena-core` and
`prisena-format-plugin-host` call `prisena-storage-access`. Its internal
HDFS backend depends on `prisena-hdfs-contract` and, when they are restored,
on `prisena-hdfs-nn`, `prisena-hdfs-dn` and the file-observation decoder; it
adds `prisena-hdfs-auth` at the Kerberos stage. Allowed shared dependencies
include the engine-free model. The Worker depends on the range codec in
`prisena-format-plugin-contract`. The non-networked loopback backend uses
the same interface in tests and in the explicit remote development
selection.

[The Host graph gate](../scripts/check-host-graph.sh) checks
`prisena-storage-access` directly on both macOS targets, excluding engines,
`prisena-core`, the Format Plugin Host, the Worker and format implementation
crates. Add the layer and each protocol package to the applicable
transitive Host allowlists when its edge lands.

Four components share the work:

| Component | Owns |
| --- | --- |
| Core | The single `StorageAccess` of the process, which it also hands to the Format Plugin Host. Each remote-range `DelegatedSource`. Freezing an operation envelope. The start and final observation calls of a reading Job, and the decision to stop one. Its reading of a Job shows the Job as running until the final observation has passed and reports success only then. |
| Job watch | Handles a remote-range Job's readiness request and success snapshot once each. The readiness handler starts the envelope clock, asks Core for the start observation, then has the supply sent. The success handler asks Core for the final observation. The watch keeps the deadline armed after an idle EOF while it waits for the Worker snapshot. |
| Format Plugin Host | The per-Job socketpair, the supply and the range service. The service turns Read frames into `read_range` calls under the `OperationId` Core passes with the Job. It also owns the Job's deadline timer, armed from the supplied deadline, so the deadline fires on an idle channel too. |
| Storage Browser Driver | `list` and `stat` calls during preparation, on the session it obtained. |

`StorageAccess` owns the session table, counters and dedicated fixed-size
Tokio runtime. It dispatches owned request and response values to the
`Backend` for the selected Storage Session. Requests share an opaque
`StorageSessionHandle` and an `OperationId` bound to the frozen envelope.
The Host closes a session or cancels an operation by handle. The layer
tracks deadline and cancellation through its own I/O context. Sockets,
provider cursors and credentials stay with the backend.

| `Backend` method | Owned request and result |
| --- | --- |
| `list` | `ListRequest` names a scoped directory and the limits for one batch, with an optional opaque continuation of that operation. `ListReply` returns bounded child observations and an optional next continuation. |
| `stat` | `StatRequest` names an authorized locator and either an entry observation or a file witness observation. `StatReply` returns typed entry facts and, for a successful file observation, the complete protocol-specific `RevisionWitness`. |
| `read_range` | `ReadRangeRequest` names a Host-bound file (locator and original witness), offset and length. Success returns exactly the requested bytes. |

Every reply and every `StorageError` carries an `OperationUsage` measured by
the layer for that call: logical requests, physical attempts, sign-ins,
source bytes and wire bytes.

`StorageError` carries a closed reason. A `Limit` also carries its exact
axis. An `UnsupportedSource` carries which of the four refused file
families was met. A `ProtectionInsufficient` carries the negotiated protection
when the link was observed (ADR-0297 items 6 and 12). Core maps the reason to the existing
`BrowserFailure` codes at the Driver. For a reading Job the Host and the SDK
report the code and subject below through `OperationFailureV1`. The numbers
are the proposed private Range Channel codes. A canceled Job uses the
existing canceled terminal.

| Code and reason | `BrowserFailure` code | Reading Job code | Subject |
| --- | --- | --- | --- |
| 1 `Canceled` | `Cancelled` | canceled terminal | |
| 2 `Deadline` | `OperationExpired` | `readDeadlineExceeded` | `source` |
| 3 `EndpointUnavailable` | `EndpointUnavailable` | `sourceUnavailable` | `source` |
| 4 `SourceChanged` | `ContinuationInvalid` for a stale observation | `sourceChanged` | `revision` |
| 5 `Limit` | `Limit` with the axis below | limit code below | axis subject below |
| 6 `PermissionDenied` | `PermissionDenied` | `sourcePermissionDenied` (new) | `source` |
| 7 `Unauthorized` | `Unauthorized` | `sourceAuthenticationFailed` (new) | `credential`, or `authentication-method` for a mismatch |
| 8 `Protocol` | `Protocol` | `sourceProtocolError` (new) | `source` |
| 9 `Internal` | `UnknownCause` | `sourceUnavailable` | `storage-access` |
| 10 `CredentialUnavailable` | `CredentialUnavailable` | `credentialUnavailable` | `credential` |
| 11 `Revoked` | `Revoked` | `connectionRevisionRevoked` | `source` |
| 12 `TrustChanged` | `TrustChanged` | `sourceTrustChanged` (new) | `source` |
| 13 `NotFound` | `NotFound` | `objectUnavailable` | `source` |
| 14 `CredentialExpired` | `Expired` | `credentialExpired` | `credential` |
| 15 `UnsupportedSource` | `UnsupportedPath` | `unsupportedSource` | `erasure-coded`, `encryption-zone`, `symlink` or `under-construction` |
| 16 `ProtectionInsufficient` | `TrustChanged` | `sourceProtectionInsufficient` (new) | `protection` |
| 17 `Throttled` | `Throttled` | `sourceUnavailable` | `throttled` |

The five codes marked new exist nowhere on `main`, and `resourceLimit` in
the next table exists only as an SDK adapter code. A3 adds these six to the
closed performance-capture vocabulary (`PluginPerformanceCode`), its schemas
and its copy; until then a capture records them as `otherFailure`. `Revoked`
reuses the code a revoked Connection Revision already produces. A refusal
under the Connection's own Minimum Protection Requirement is not a server
permission denial. It maps to `TrustChanged`, as the HDFS Driver at
`71f2d41a1` mapped a protection failure, so the Root waits for a change to
the Connection instead of a permission recheck.

| Limit axis | `BrowserLimitReason` | Reading Job code and subject |
| --- | --- | --- |
| 1 range length | `Bytes` | `readRangeLimit`, `range-length` |
| 2 logical requests | `Requests` | `readRequestLimit`, `logical-requests` |
| 3 physical attempts | `Requests` | `readRequestLimit`, `physical-attempts` |
| 4 source bytes | `Bytes` | `readByteLimit`, `source-bytes` |
| 5 wire bytes | `Bytes` | `readByteLimit`, `wire-bytes` |
| 6 Job queue | `Backpressure` | `resourceLimit`, `job-range-queue` |
| 7 process queue | `Backpressure` | `resourceLimit`, `process-range-queue` |
| 8 sign-in attempts | `Authorization` | `readRequestLimit`, `sign-in-attempts` |
| 9 directory entries | `Entries` | `resourceLimit`, `directory-entries` |
| 10 protocol input | `ProtocolInput` | `resourceLimit`, `protocol-input` |

Axis 1 answers a caller of the layer. On the Range Channel a Read above
8 MiB is invalid framing. A conforming Worker keeps at most 8 Reads on the
wire, so it cannot reach axis 6. The Worker's own `JobReadBudget` reports
its limits with subject `source`; either side can be the one that refuses.
A Failed frame carries a code and, for a limit, an axis. Reasons 7, 15 and
16 need more than that, a second subject or a carried value, and reasons 11
and 12 stop a Job at once. The Host reports those five itself (see Stops in
the [plugin guide](PLUGINS.md#range-frame-v2)).

**ADR-0297 items 6 and 7 and D1 recommendation.** A Storage Session exposes
one owned `NegotiatedProtection` value: the authentication method, the
service principal, the ticket encryption type, the NameNode protection, and
the DataNode protection and cipher. Connection Check and Session provenance
read it, and a `ProtectionInsufficient` refusal carries any observed value.
A pre-contact refusal leaves the observation absent. Neither public failure surface can show it without a
change of its own. The Storage Browser wire stays unchanged (ADR-0298 item
7), so a refused browse operation shows `TrustChanged`, whose copy speaks of
the server's identity. A reading Job's failure has a code and a subject, and
a Host-written public diagnostic would be a new producer under ADR-0164.
Until a record extends either surface, the user reads the negotiated values
in Connection Check. That is narrower than item 6 and is for the owner to
confirm.

### Storage Session lifecycle

**A1 implementation.** Overlapping instances of the same key share one
sign-in permit. Draining or closing an instance tells its backend to release
reusable credentials and idle connections. The caller's admitted operations
keep their own I/O resources until they finish or are canceled.

**ADR-0298 item 2, ADR-0297 item 8 and §9 item 3.** A Storage Session is
created on demand and closes after ten minutes idle. Each operation checks
the original Credential Binding, trust epoch and revocation before using a
connection. A connection returns to the session only after a clean
operation. Failure, cancellation or uncertain protocol state retires the
affected connection. HDFS reuses clean connections. SFTP and FTPS each keep
a connection per operation until their reuse gates pass. HDFS holds its TGT
and NameNode service ticket in Host memory. An operation keeps the
Generation it started with through its expiry. Later operations can start on
a new Generation.

**D1 recommendation.** `StorageSessionKey` consists of Connection ID and
Revision, Credential Binding ID, and the Host's current trust epoch for
that Connection. Use the same binding identity for SIMPLE, whose Binding
has no secret. A `StorageSessionHandle` also names the exact, non-reused
session instance. A stale handle cannot access a later instance of the
same key. At most one sign-in is in flight for a key; an operation that
needs the session meanwhile waits for it inside its own deadline. A
connection is lent only while the Generation that authenticated it is
valid, which applies ADR-0224's kept rule that a Generation is never
extended in place.

| State | Admission and retirement |
| --- | --- |
| Active | At most one instance for a key admits new work. It can be idle with reusable connections. A queued or active operation keeps it out of the idle timer. |
| Draining | Entered on Vault Lock, by the instance of an earlier Revision when the Connection is edited, by the instance a successful Check replaced, and by the instance of a Binding that enters `AuthPaused`. It admits no new work, drops reusable credentials and closes idle connections. A reading Job admitted earlier finishes. It keeps the NameNode connection of its start observation until its final observation and may open DataNode connections with the block tokens of its read plan. It acquires no credential, so a Job that loses that NameNode connection while draining fails with `CredentialUnavailable`. Each connection closes when its Job ends, and the instance then closes. |
| Closed | Idle expiry, the end of draining, revocation, deletion of the Connection, a changed trust epoch and application exit invalidate the instance's handles. Revocation, deletion and a changed trust epoch also stop in-flight work at once and fence late publication: the affected Jobs fail with reason 11 or 12. The next authorized operation opens a new instance for its key. |

**ADR-0298 item 2 and §9 item 4** give the Vault Lock rule of the Draining
row: reusable credentials are discarded, idle connections close, and
connections serving admitted Jobs end with those Jobs. **D1
recommendation.** The row's other triggers, and which connections a draining
Job keeps and opens, are proposed here. Editing a Connection is not
revocation (ADR-0140 and ADR-0227 item 3, both kept). It creates a new
Revision for later selections, and the earlier Revision's instance drains.
An Inspection Session keeps the Revision it opened with: its running Job
finishes, and its later Jobs open an instance for their original key while
that Binding is still live and not revoked.

**ADR-0297 item 7.** An explicit HDFS Connection Check signs in anew,
replaces the Connection's Storage Session and applies the Minimum Protection
Requirement. **D1 recommendation.** Check signs in beside the current
instance, which keeps lending until Check succeeds. On success the new
instance becomes Active and the previous one drains. A Check that is
canceled, is refused by the sign-in cap or fails for a reason other than
authentication leaves the current instance Active. A Check whose sign-in
fails authentication starts `AuthPaused`.

**ADR-0245 D-H5, kept by ADR-0297.** An authentication failure, such as a
rejected keytab or principal, puts the Binding in `AuthPaused`. No browsing
gesture signs in for it. Only an explicit Connection Check may sign in; its
success or a new Binding clears the state. ADR-0299 replaced D-H5's own
counts, so that Check counts against the sign-in cap. **D1
recommendation.** The Binding's current instance drains, a reading Job is
held to the same rule as a browsing gesture, and an operation that needs a
sign-in is refused with `Unauthorized`. SIMPLE presents no credential that
can be rejected, so this Binding-wide state begins with the Kerberos stage.
A method mismatch is refused per operation, as the configuration subsection
below says.

**K1 implementation.** The opt-in Host applies the stored Vault state before
the first Storage Session can start. A locked or unavailable Vault refuses
new work with `CredentialUnavailable` across all Storage Sessions, including
SIMPLE's credential-free Binding. Lock drains open instances and unlock
allows new instances. Admitted operations keep their original envelope.

### Revision Witness and result publication

**A3 implementation.** The process creates one Storage Access Layer when
native code first requests it. An explicit remote Opening binds the
authorized locator to its Storage Session key. Each Job resolves a session
instance for that key after readiness. A retired instance can be replaced
under the same live Binding and trust epoch. Revoking the key or invalidating
its trust fences the bound sources and retires its instances, including
instances already draining. The Job watch takes its clock
from the receipt of Worker readiness, starts the observation under the
frozen envelope, and creates the socketpair once the observation matches.
The loopback witness encodes a version tag and seven fixed-width big-endian
values. The display Revision hashes the length-prefixed Connection Revision
followed by the canonical witness.

The Job watch keeps a terminal snapshot and its result references behind
Core's publication fence until it has settled range work. Worker success
also needs the final observation. The Host keeps its own failure and
releases the Worker Job after stopping its range work. Existing Worker
failed and canceled Queries can retain Run Evidence after cleanup. Core
rechecks authority when it fetches, acknowledges or attaches a result, and
when it replays a successful receipt. A remote result needs the original
live Worker epoch at settlement, including when the bulk bytes have already
arrived.


**ADR-0297 item 10, ADR-0298 items 3–4, ADR-0226 and §9 item 7.** The Host
binds the file and its Revision Witness at Open. The HDFS witness includes
file ID, length, modification time and ordered block identity and extent.
Read requests use the admitted block IDs and generation stamps. Each Job
compares the original witness to fresh start and end observations. A
successful comparison describes observed agreement at those times. The file
can change between observations.

**D1 recommendation.** Core's remote-range `DelegatedSource` holds the
original locator, Connection Revision, Binding and trust epoch, and the
witness once an Open has bound it. An Activation Observation used to focus a
Tab cannot seed a reading Job. Core runs both observations of a reading Job
through the layer, under the Job's original authority:

1. **Start observation.** Core submits the Job without any network call. The
   Worker reports when the Job has taken its class slot (see
   [the plugin guide](PLUGINS.md#remote-range-sources)). The Job
   watch then starts the envelope clock and asks Core for the start
   observation. An Open derives its witness from it. A later Job compares it
   with the retained witness and fails with `sourceChanged` on a mismatch.
   The Format Plugin Host supplies the Range Channel only after this step,
   so no byte is served before the comparison.
2. **Final observation.** When the Worker reports success, Core's reading
   keeps showing the Job as running. The range service stops admission and
   drains, and the Job watch asks Core for the final observation inside the
   same envelope. Core's reading of the Job is the gate: the terminal event,
   result references, fetch and Open attachment all go through it.

HDFS validates the complete ordinary closed-file observation under
[ADR-0226](decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)
and compares ordered tuples of block pool, block ID, generation stamp, file
offset and length. Replica addresses and block tokens can change between
Jobs. Those fields stay in the Host's read plan and outside the content
witness. The witness comes from one `getLocatedFileInfo` reply for the whole
file, so the receive bounds that ADR-0297 keeps also bound the files that
can be observed. A larger reply is refused with limit axis 10.

Core gates the terminal event, result references, fetch and Open attachment
on the final observation and on the current owner, source and Worker epoch.
A mismatch is a failed Job with `sourceChanged`; Core releases the withheld
result and any unattached Open Session. A failed final observation uses its
specific error and also withholds all result parts, including Run Evidence.
Missing files and observed revision changes close the bound Session's
later live reads. A timeout, per-operation refusal or cancellation leaves
the original witness available for a later authorized Job. Existing
retained evidence remains attributable to the Session's original Revision.
A revised source requires a fresh Open.

**D1 recommendation.** The final observation runs for a success snapshot
only. ADR-0226 item 5 places it "At terminal success"; ADR-0297 item 10
says "at the end of each reading Job". Reading item 10 as each Job that
would publish a result is this section's choice and is for the owner to
confirm. A Job that the Worker ends as failed or canceled publishes no rows
and no document. Run Evidence that such a Query kept stays claimable as it
is for a local source: it describes the Run and makes no claim about the
source at its end. A Host failure keeps nothing, because the Host releases
the Worker Job.

### Operation envelopes and process limits

**ADR-0299 items 1 to 4.** One operation envelope caps the deadline, logical
work, attempts, source bytes and wire bytes. The layer's read service
enforces 8 active and 16 queued range requests per Job and 32 active and 64
queued per process. In-flight range buffers are limited to 64 MiB per Job
and 128 MiB per Host process. One range is at most 8 MiB. Sign-in attempts
are capped at four per Connection per 60 seconds. An active or buffer cap
queues work while there is queue space, and a full queue or an exhausted
envelope refuses with the exact limit. The limits describe the layer's work
and buffers. The owner's own decision is the move to coarse budgets; the
values are the plan's recommendations.

**D1 recommendation.** `OperationEnvelope` is the Host's frozen copy of one
row of the
[ADR-0299 operation table](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md#decision),
for loopback and for HDFS. A1 defines the rows as named constants in
`prisena-storage-access`. Core selects the row by operation class when it
accepts a native reading Job:

| Operation class | Row |
| --- | --- |
| `open` | Open |
| `liveRead` | Preview and Introspect |
| `engineExecution` | Query |

No reading Job selects the Physical detail and bytes row in the first
stage, although ADR-0299 item 1 lists it. A declaration has no attribute
that names an envelope row, and the Host does not enumerate a plugin's
functions; Parquet's Preview, Page detail and Page bytes are all `liveRead`.
Page detail and Page bytes therefore run under the Preview and Introspect
row for now. That departs from the table for those two operations and is
for the owner to confirm; a later declaration attribute can name the row.
The Worker's kept `JobReadBudget` reads the same numbers from
`RemoteReadBudgetPolicy` version 2 in `prisena-model`: `live_read` and
`query` on `main`, and `parquet_open` once A4 restores the Open purpose from
`71f2d41a1`. A4 also passes the supplied deadline to that budget as its
cap, so a Job has one deadline. That type stays the Worker-side policy and
is not widened. The Driver freezes the listing row at browse operation
preparation under the browser's own deadline; the row equals the browser's
HDFS discovery ceilings. A standalone stat or Check uses the listing row's
control ceilings and no range reads.

The row is chosen at acceptance, and its clock starts when the Worker
reports that the Job has taken its class slot. Time in the Worker's Job
queue is outside the envelope. From that report on, the start and final
observations, sign-in, retries and time in the layer's queues all consume
it. Before the supply a second bound applies. The Worker waits for its
supply for the Job policy's `credentialWaitSeconds`, 15 seconds by default.
The Host gives the wait for a sign-in in flight, the sign-in and the start
observation that long less one second, and then fails the Job itself with
`readDeadlineExceeded`. The Worker's own timer only backstops a Host that
never answers. For a browse operation the effective deadline is the earlier
of the row's deadline and the Slice's own. Both observations draw from the
same counters as the range work, and the layer refuses success if the final
observation runs out of budget. The sign-in cap is a sliding 60-second
window per Connection and counts a Check's sign-in. Each protocol counts
logical I/O and actual attempts and bytes, including retries and consumed
wire overhead, in that operation. HDFS counts logical NameNode calls and
DataNode block segments, decoded data toward source bytes and transport
bytes sent and received toward wire bytes.

The layer owns process-wide counters and semaphores. It holds each active
buffer slot through response delivery or cancellation cleanup. A refusal for
the process-wide queue fails the read it answers and, unless the plugin
tolerates that read's failure, the Job. With at most 8 Reads on the wire per
Job it needs more than 10 Jobs reading 8 MiB ranges at once, or more than 12
with ranges of 4 MiB or less. Storage Browser's
`workspace_browser/policy.rs` still owns Slice scheduling, observation work,
entry and resident limits. The Driver honors both budgets and translates
layer failures to the current observation wire contract. HDFS keeps one
directory per Slice, at most 10,000 inspected and 5,000 visible entries,
with continuation confined to that Slice (ADR-0298 item 7 and ADR-0245
D-H4).

**D1 recommendation.** A Driver takes one dispatch ticket per `list` or
`stat` call and reports the call's `OperationUsage` in the `WorkCost` fields
that have a counterpart: logical requests, physical attempts,
authentications and source bytes. In the first stage the layer makes one
physical attempt per Driver call and leaves retries to the Driver, which
tickets each attempt as it does today. The HA stage settles how failover
attempts map to tickets before it enables them. A SIMPLE HDFS Root registers
the credential acquisition `NoCredential`, so the browser core debits no
sign-in per Slice and the layer's cap is the only sign-in counter. The
Kerberos stage chooses the value for a ticket-holding session under the same
rule: the layer debits a sign-in once, and the browser core does not debit
one per Slice (ADR-0245 D-H5). If no existing value describes that, the
Kerberos stage proposes the wire change.

### HDFS Connection configuration V2

**ADR-0297 items 2, 4 to 6, 9 and 11 and §9 items 1, 6 and 9.** SIMPLE uses
a configured user name and Kerberos uses an explicit principal and a Vault
keytab. The client follows the cluster's offered protection subject to the
Connection's Minimum Protection Requirement. DataNode addresses come from
the NameNode with optional restrictions and mappings. HA uses explicit
endpoints for one nameservice. The first development stage enables SIMPLE
and one NameNode. The Kerberos, DataNode protection and HA stages enable
their supported combinations separately (restart plan §7).

**D1 recommendation.** `authentication.kind` is explicit. When the NameNode
offers the other method the operation is refused with `Unauthorized`,
subject `authentication-method`. A Connection configured for Kerberos never
proceeds unauthenticated, and one configured for SIMPLE reports that the
cluster requires Kerberos. This narrows item 2's "as the NameNode offers
it" to the configured method and is for the owner to confirm. The browser
core pauses that Root as it does for any `Unauthorized`.

H1 adds `HdfsConnectionConfigV2`, with its validation, to
`prisena-hdfs-contract` and the JSON form `HdfsConnectionSettingsV2` to
Core. H2 uses that type and does not define a second one. Retain
`access.protocol: "hdfs"` and place these fields inside `access.config`. Use
a closed object in camel case.

| Field | Shape and admission |
| --- | --- |
| `schemaVersion` | Integer `2`. |
| `authentication` | `{kind: "simple", userName}`, with 1–255 UTF-8 bytes and no control characters, or `{kind: "kerberos", realm, clientPrincipal, kdcEndpoints}`. Kerberos requires an explicit realm and principal in that realm and 1–8 ordered KDC endpoints. Use the existing bounded principal and endpoint validators. |
| `nameNodes` | Ordered 1–8 entries `{endpoint, servicePrincipal?}` for one nameservice, with unique endpoints. Each `endpoint` has `host` and a nonzero `port`. For Kerberos each entry requires a literal service principal in the configured realm. For SIMPLE the principal is absent. Multiple entries become callable at the HA stage. |
| `minimumProtection` | `followCluster` (default), `integrityRequired` or `privacyRequired`, applied to each link the operation uses. A link below the requirement refuses the operation with `ProtectionInsufficient`; on a SIMPLE cluster a requirement above `followCluster` refuses every operation. |
| `dataNodeAddressMode` | `ip` (default) or `hostname` from the advertised block location. Use bounded Host resolution under ADR-0245 D-H6. |
| `dataNodeAllowlist` | Omit for cluster-provided addresses. If present, 1–64 unique endpoint pairs restrict the effective connect endpoint before resolution. |
| `dataNodeMappings` | Optional array of at most 64 `{advertisedEndpoint, connectEndpoint}` overrides with unique advertised keys. Match the advertised address in the selected mode, apply the override, then apply the allowlist. |

Use the existing Host endpoint grammar (at most 255 bytes, explicit port).
Freeze concrete permitted addresses for the operation, honor the original
deadline, and use only those addresses for attempts. Config import can fill
the explicit fields for confirmation at the HA stage.

**D1 recommendation.** H1 adds schema 9 to the local Application Settings
Document: schema 8's shape plus HDFS V2 records. The writer stamps 9 only
while the document holds a V2 record and otherwise keeps writing 8. Every
build on an account shares one settings directory, and a build that does not
know schema 9 preserves such a document, reports it as unsupported and
refuses every local Job with `localSettingsUnavailable`. Stamping 9
unconditionally would therefore stop local work in every build without H1
at the first settings change. While a V2 record exists that effect applies,
and H1 states it in its guide and acceptance.

Preserve the existing readers for older document schemas. Retain Connection
IDs, Revisions, Bindings, Mounts, trust records and tombstones. Keep each
HDFS V1 config in its V1 shape with an update-required, unavailable status.
The user explicitly saves V2, minting a new Revision, and the same Mount IDs
can then be rebound. The old V1 controlled DataNode mapping and preset have
no automatic V2 conversion. A V2 SIMPLE Connection uses a fresh Binding
whose Credential Source is the existing credential-free `anonymous`. H1
widens that source's admission from S3 to HDFS V2 with SIMPLE
authentication; V2 Kerberos and V1 records keep `vaultStatic`. No third
source kind is added, so the two-source rule of ADR-0152 stands. Settings
loading and migration do not authenticate. A durable edit must succeed
before replacing the old record or rebinding its Mounts. The separately
versioned portable V7 format continues to carry legacy records. Export of a
V2 record requires a portable format version that can represent it.

The [HDFS authentication leaf](../crates/prisena-hdfs-auth/README.md) checks the
complete borrowed keytab for an explicit client principal. It validates AES
enctypes 17–20 at the highest matching key version and returns selection metadata
for Host login and native keytab input. The test graph exercises the checked
stock profile of the inventoried `krb5 =1.0.0` source. It binds one explicit
client and NameNode service in the same realm and admits both tickets to an
opaque Host owner. The Host adapter checks the original Credential Binding,
then uses the operation's deadline and request, attempt and wire-byte limits
for TCP exchanges to the configured KDCs in order. A complete reply fixes the
numeric peer for the rest of that login. A partial reply failure ends the login
under ADR-0245 D-H7. The provider checks the complete reply before publication.
The Host ticket owner can start a bounded GSS context for the exact client and
NameNode service, using the actual AES service-session key. The NameNode's
SASL layer selects the strongest verified offer, applies the configured minimum
and sizes protected records from the actual GSS message key. The Kerberos
NameNode client uses the negotiated stream for its correlated RPCs. It bounds
record reads and application reply reassembly under the same operation, and
retires the connection on failed authentication, invalid records or expiry.
Protected metadata and file errors require an authenticated inner reply.
The plaintext DataNode driver admits observations from the SIMPLE profile.
[Stock NameNode RPC verification](https://github.com/prisena/prisena/issues/1149)
Native keytab input and Storage Session
activation follow in [#1150](https://github.com/prisena/prisena/issues/1150) and
[#1151](https://github.com/prisena/prisena/issues/1151).

The native keytab payload uses the archived `PSHK` version 1 layout and owns
its bytes in zeroizing storage. The Settings planner prepares a fresh Vault
Binding for an explicit Kerberos import or replacement and rechecks the
original document, Connection Revision, Binding and live settings write state
before Vault staging. The same candidate rules apply to preparation and commit.
A committed replacement retains a cleanup tombstone for
the old Vault row. Retain the staged encrypted row after a write error while
either Settings mirror can reference it. [HDFS credential adapter](../crates/prisena-hdfs-auth/README.md)

## Storage Browser

### SIMPLE HDFS on the remote development selection

Selecting a saved HDFS Mount binds the owning Window's Root to its exact
Connection Revision, anonymous Binding and literal path. The HDFS Engine uses
the same observation contract and wire as the Local Engine. It registers a
`NoCredential` Root with explicit and manual-only calibration. A Slice observes
one directory and checks its HDFS File ID before listing. The Storage Access
operation borrows the Connection's session and freezes the listing envelope
with the earlier of its deadline and the Slice's own deadline. A cursor stays
inside that operation. The traversal inspects at most 10,000 entries and
projects at most 5,000.

The Driver takes one dispatch ticket per `list` or `stat` attempt. The
Storage Access backend makes at most one physical attempt per call and returns
its actual logical requests, attempts, sign-ins and source bytes. The Driver
records them in `WorkCost`. A transient connection loss can be retried with
another ticket under the original envelope and Slice. Once connected, any
redial in that operation uses the same numeric NameNode peer. Clean operations
return the connection to the session for later directory expansions.

A durable Connection Revision change enters `Rebinding(AwaitingActivation)`
and retains the Root projection for display. The next explicit browsing
gesture activates the new Binding. An admitted NameNode attempt can finish
before the original deadline while its Storage Session drains. Queued calls
lose dispatch authority and old observations cannot publish against the
rebound Root. Editing the mounted path replaces the process-local Root ID.
Deletion revokes the Connection's sessions. The Check path and
protection outcomes are documented in [HDFS Connections](HDFS_CONNECTIONS.md#check-and-browse-hdfs).

### Observation contract and earlier implementations

On the paused remote branch, HD-10's separate Host file-preparation API uses a
fresh original
Connection/Binding operation for one `getLocatedFileInfo(false)` observation.
The NN leaf retains the paid, correlated logical response; the engine-free
file-observation leaf borrows caller-paid scratch and exposes only complete
content/location views. Core owns the immutable full content witness and freezes
all referenced main/tail mapping service endpoints to numeric tuples. It reads no
DataNode body and retains no block token. The existing process-owned HDFS driver
has typed Check/Observation results under its original 32-slot mailbox, real
producer/vault drain and current publication fences. The Host's distinct
requested-layout storage contract, bounded synchronous decode on the dedicated
HDFS runtime and allocator residual are recorded in
[ADR-0248](decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md).
Its only added graph edge is Core → file-observation (ADR-0245 decision 17);
mapped-storage and DataNode transport remain excluded from the Host. HD-15 still
owns application source/Root admission, so this internal API enables no Open.

WP0 freezes definitions under `prisena-core/src/workspace_browser/{contract,wire}.rs`
and their schema roots for downstream development; modifications after merge
require a CR. Module lists in `workspace_browser/mod.rs` and `driver/mod.rs`
are outside that freeze; each source WP adds its declaration. [ADR-0235](decisions/0235-freeze-storage-browser-observation-contract.md)
is accepted (owner D1, 2026-10-29) and is amended by
[ADR-0238](decisions/0238-revise-storage-browser-contract-v2.md), the coordinator's
CR-1 v2 contract and synchronized migration. The observation core, five Drivers
and sim use that contract; S3's network-byte obligations are a qualified v1
exception described below. [ADR-0239](decisions/0239-complete-storage-browser-native-integration-seams.md)
adds coordinator-approved CR-2 integration seams. [ADR-0246](decisions/0246-retain-prepared-work-through-storage-browser-rejection.md)
adds CR-4's native rejection ownership hook; wire and resource limits are unchanged.
[ADR-0247](decisions/0247-carry-passive-layout-hints-in-browser-status.md) adds
CR-5's optional layout-hint status contract, without enabling its producer or UI.
WP-F defaults WP7's Local/S3 application path; WP-L removes the old Explorer
implementation and its fallback selection. The [gate inventory](research/storage-browser-default-path-gates-20261103.md)
retains each source-bound observation. HDFS/SFTP/FTPS keep their separate explicit
protocol opt-in, and Reader authority remains separately gated.

WP1's deterministic `sim::properties` suite now drives the real observation
core for B01/B02/B04/B05/B07–B13/B21/B22/B25/B30, judging fake-source observations
against the namespace journal and independent accounts; it supplies design
correctness only, and dirty observations remain CatchingUp/Stale until reconciled.
Run `cargo test -p prisena-core --locked workspace_browser::sim::properties`,
increase `PRISENA_SIM_SEEDS` for long runs, or use the printed
`PRISENA_SIM_SEED=<seed>` replay command with the failing test name.

Child locators come from the Driver's pure, synchronous, allocation-bounded
`child_locator`; the core retains the parent raw entry, mints the binding epoch
and carries its native-only `expected_identity`. Local dev/inode/birthtime and
HDFS fileId are checked before every operation, including probes. A replacement
found before local descriptor preparation is preserved on PreparationFailure;
there is no empty-directory substitution. Sources without object identity report
NotObservable, which never proves continuity; missing an expected identity
requires rebinding (IdentityUnverifiable). Entry observation rejects rebound
parents and independently rechecks locator depth. CapabilityFinding makes the
core re-read the directory's complete SourceTraits and apply the reported
qualifications. A different Binding is refused. Any field change, excluding
the Driver's epoch, advances the core registry epoch and retires the old Pass
and continuation. A finding delivered mid-operation that changes the epoch also
stops that operation and queues a fresh Pass of the same purpose under the
adopted epoch (WP-P): its later batches carry the old epoch, and refusing them
had paused every first Local child observation on ContinuationInvalid. This includes Local lookup/identity facts learned at prepare
on a different volume. New evidence may replace old-epoch rows; old evidence is
never relabelled. Local reports a delivered finding once, retaining the finish
fallback only when no finding was delivered. RawName exposes backing capacity.

One physical request owns one ticket. Intermediate stream cuts use
`admit_delivery` without spending another request; the final completion consumes
it. Completed local syscall read-ahead uses `admit_retained_delivery` in its new
Slice without inventing a dispatch. Stop/revoke/deadline fence both paths.
BrowserClock is shared with the core; native instances use one process origin.
Backpressure is an idle Duration starting when a Batch returns, checked on the
next next(). The core runner independently times the handoff, signals
StopHandle(Capacity) and finishes Partial(Backpressure) if polling stops. An
unsent or core-refused result requires restart and cannot transfer continuation.

Ready preparation does not prove that its grant's actor has exited. Both
`Prepared<G>` and `PreparedOperation<G>` carry a mandatory static rejection
function, `fn(G, Box<dyn RetainedOwnership>) -> Option<Box<dyn RetainedOwnership>>`.
Arithmetic refusal, effective Slice refusal and begin refusal invoke it once,
consuming the original grant and reservations. The idle helper returns `None`
only after synchronous destruction actually releases them. An actor-backed
producer requests stop and returns its real unfinished owner and original
payment in `PreparationFailure.retained`; the core charges preparation cost
once and places that owner in the existing endpoint quarantine until actual
retirement. Aggregate payment without this transfer does not make unfinished
work visible to the Scheduler. Raw Drop only provides the adapter's stop and
original-account retention fallback for a live actor; it is not an implicit
quarantine publication. The core continues driving stopped work to explicit
reject or finish and never discards an unfinished future. CR-4 supplies this
native seam; HD-5 supplies the HDFS actor implementation separately.

Driver finish returns unsettled facts and original live owners. After its
operation-specific projection and actual continuation decisions, the core
calls authority settlement exactly once and moves
remaining owners to the common paid reaper. Probe replies carry owners just like
batches; retained result/continuation payment survives finish until final Drop.
Batch omissions are deltas, End is the authoritative Pass total, and failure and
settlement expose cumulative counts; probe/retired/rebound settlement cannot
reset current enumeration totals. Cleanup calls are protocol messages, tasks
are owned-task exit waits, and bytes are bidirectional network bytes including
library traffic. Late replies use their original RequestOutcome; only extra
traffic uses cleanup credit. Local non-network close needs no ticket.

`BrowserPolicy::proposed_v1` runs in the core; each source Driver owns conversion
to its effective limits. Values are **adopted under the owner's delegated authorization (2026-10-31), revisable by measurement** (“已按 owner 授权委托采纳（2026-10-31），可由测量修正”), based on the recorded Local/S3/SFTP/FTPS measurements and existing
Root/Local baselines; the name `proposed_v1` is historical. ADR-0238 records every group and distinguishes measured
facts from chosen headroom/cadences; [WP-P](research/storage-browser-performance-20261031.md) re-measures them before the default switch. UI demand remains default 50 / maximum
500. HDFS's original aggregate ceilings and separate D3 gate remain in force.
WP-P adjusted two scheduler class rates from measurement:
`background_recognition` 16 → 256 and `background_calibration` 32 → 512
requests per 1 s interval (a 50-row window took 3–4 s to recognize, and Local
rescans cut by the class rate froze the live view through the no-progress
rule). Only a LocalVolume account (no Binding) gets these rates above the
visible-directory rate: `Scheduler::requests_per_interval` caps a remote
account at the visible rate in both background classes, and a non-gesture
Observe accepts only the visible and expanded interests (a WebView cannot
select a background or foreground class). A re-observation of an unchanged
file (same kind, identity, size, modification time and ETag, no capability
change) keeps its settled recognition (Candidates or NotTarget) instead of
returning to Unknown. PS-A repairs C1/C6/C4(a)(b) and review F6/F8 from
[WP-P](research/storage-browser-performance-20261031.md); native default-switch
acceptance remains separate.

A native ExplicitRetry may immediately attempt coverage-limited scope, without
waiting for `requalification_at`. Idle and deferred explicit refreshes use
InitialEnumeration with foreground admission, including SFTP/FTPS. The native
class and retry intent survive receipt confirmation, cached interests and
pending automatic Advance/recovery. Automatic work never receives that gesture
privilege. S3 therefore keeps a deferred foreground refresh after a cached
Visible observe, rather than rejecting it as Unauthorized under manual-only
policy. Source acquisition, foreground rate limits, original payment and finite
Slices still apply. All fallible baseline/queue/probe/acquisition checks finish
before a successful ExplicitRetry clears coverageLimited; a failed enqueue
cannot silently enable early automatic work. Automatic limited-scope calibration
still waits the existing 600 s requalification interval.

[CR-6 / ADR-0251](decisions/0251-preserve-native-explicit-retry-origin-in-preparation.md)
adds native-only `PreparationRequest.native_retry_origin`, default `None`,
with `NativeExplicitRetry` reserved for that one validated native branch after
all fallible admission/queue steps succeed. Purpose and scheduling class alone
never establish this origin. Pending and Ready preserve it; original/effective
admission refuses either direction of replacement through the existing CR-4
owner-retention path. It adds no source grant, budget or deadline and never
crosses the WebView boundary. The contract-only migration set all constructors
to `None`. Behavior adoption now has one producer: the already validated native
ExplicitRetry path after successful original funding/queue/work admission, and
only when the final request remains InitialEnumeration with ForegroundDirect.
A work item converted to Probe keeps `None`. HDFS accepts this exact triple
through its existing limited-directory preflight and rejects mismatched use;
ordinary foreground, restored, cached and automatic requests cannot infer it.
The separate RequalifyLimitedScope path and time gate remain unchanged.

No limited Driver state, previous aliases, original payments, rate/cost counters
or limits are cleared by this marker. Deferred/cached interests retain the
validated origin, while prepay/enqueue failures publish no positive origin and
keep the limited fence. A fresh HDFS Slice starts its NN listing from the
beginning; the retained UI viewport stays at the user's current position.
Existing actual-layout quotes and control limits stay in force. The
[behavior verification](research/hdfs-explicit-refresh-origin-verification-20261103.md)
records the real application/Driver regression separately from pending paired
native acceptance.

Requests is a common wire axis, not proof of shared-rate pressure. The native
authority records whether the actual dispatch refusal came from a Slice budget,
a shared request window or authentication. Only a LocalVolume shared-rate
refusal leaves progress/restart accounting unchanged and holds its next Slice
through `rate_interval`. Dirty hints cannot shorten that fence. Scheduling uses
the just-finished Slice, never a parked/sticky traversal. Slice request/attempt,
batch and input-byte bounds, and authentication quotas, keep the original B07
restart accounting. Remote Requests take at least max(rate_interval, the source
interval); SFTP/FTPS recovery remains 60/120/240 s … from the interest's floor,
and S3 keeps its normal window cadence instead of inheriting a 1 s refresh.
Exhausting a bounded S3 window refresh or a Driver/Slice request budget does not
itself pause the view: it only preserves that calibration/rate interval floor.
SharedRate/Authentication refusals and RestartOnly forward sources retain their
Requests pause and recovery. A separate pause already discovered in the same
turn keeps its original backoff; the Local shared-rate shortcut applies only
when there is no other pause.

A successful non-truncated traversal records known Local reach. Its subsequent
dirty refresh does not accumulate no-progress attempts for two or more
interruptions at the same prefix (deadline, slow consumption, resource pressure
or continuation loss). This exemption belongs only to that already-completed
Local scope; any query change or capability/verified scope change clears it.
Non-narrowing query changes do not reset the original B07 restart budget.
It does not exempt
finite Requests budgets. Every attempt still has the original finite Slice and
per-request rate/permit admission, and entries/bytes/residency/backpressure limits
still disclose coverageLimited and the 600 s automatic fence. Initial traversals
and remote RestartOnly traversals retain finite attempt/cumulative-cost bounds:
repeated finite-prefix exhaustion still becomes ProgressLimited (B07), which
neither a timer nor a dirty hint clears.

Observation leases reserve fixed binding/control state, then grow their original
payment before retaining projection, Pass baseline, hint/probe and delivery
state. They have no Pass account. Policy validates hierarchical headroom for
256 directory leases per owner/Root and two Roots in two Windows. Baseline/ACK/
staging allowances follow resident bytes (32 MiB adopted); unacknowledged
count is rows (500), event count is 128, and the 500-row snapshot uses four
chunks with two independent reset control slots. These calculations preserve
reach within actual shared byte limits; they are not new measurements.
Authenticate uses an existing grant only for the registered SFTP/FTPS profiles
and shares the adopted four-per-minute binding acquisition budget. ManualOnly
sources require a ForegroundDirect command for discovery/requalification;
automatic interests read cached projections or stay NotActivated. WP7 supplies
the native gesture provenance; retaining an interest does not permit polling.

### Large directories without an index

[ADR-0243](decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)
keeps the current projection at `ResidentWindow`. An Observe requesting
`NameWithinQualifiedIndex` returns `UnsupportedProjection` before creating a
lease or preparing source work. Ordinary navigation reports `RetainedOnly` or
`Unavailable` relocation, never an index or source-seek promise. The named
`index_projection_stays_refused_until_d9_triggers` regression exercises both
paths through the core command and delivered-status interfaces.

The following are **code-derived bounds**, not new WP13-M measurements or
guarantees that every listed item is reachable. Source response sizes, time,
permissions and the reader's paging cadence can stop a traversal earlier.

| Source | Current bounded reach and ordering |
| --- | --- |
| Local | Scan at most 10,000 native entries; the current Browser projection can retain that scanned set within its count/byte bounds. The legacy 5,000-visible-entry baseline is not an additional new-path cap. Filesystem enumeration has no global name-order promise. |
| S3 general bucket | Qualified raw-key ordering; the 20,000-row resident bound can stop forward collection if unread rows fill it. Paging while collection runs can release browsed rows, but reclaimed ranges are not source-seekable. |
| S3 compatible endpoint | Same resident bound; ordering within one returned page does not establish global ordering across pages. |
| SFTP / FTPS | Server-reported order and at most 20,000 resident rows; the generic Slice also limits 2,000 batches, 4,096 requests, 64 MiB source bytes and 45 seconds. A batch is protocol-specific, so those numbers do not promise one million reachable entries. Server truncation remains possible. |
| HDFS | Its separate discovery contract caps visible entries at 5,000 and does not continue a listing across Slices; an index cannot widen that source authority. |

The window and retained evidence are process-local; no listing or index is
persisted. Coverage, stopped-listing reasons and unavailable earlier windows
remain visible. A shown count describes retained/observed items, not an exact
whole-directory count. Resident filtering or ordering cannot establish complete
search or global ordering. [WP13-M](research/storage-browser-execution-plan-20261029.md#wp13-m-触发数据波次-4-c-线现在s)
owns fresh reach/cadence, traversal, memory and owner-workflow measurements;
historical [WP-P observations](research/storage-browser-performance-20261031.md)
retain their original source and limits. Index remedies still require their
recorded ADR-0243 trigger decision on map #912.

### Remote layout hints (WP14, ADR-0244)

WP14-1 adds optional `BrowserViewStatus.layoutHint`. Its `formats` holds
1..=64 unique `BrowserFormatCandidate` values,
strictly increasing by the format id's UTF-8 bytes; each id is nonempty and
at most 128 UTF-8 bytes. Native producers use `BrowserLayoutHint::try_new` after
funding their evidence/publication storage. The generated schema covers shape,
count and character limits; the constructor and WebView receiver additionally
reject byte overflow, duplicates and noncanonical order. They do not sort or
normalize the input, infer a format, or alter callability.

The fact belongs to the same committed view as the rest of status. It follows
Complete/Begin, Patch and standalone Status rules, including the segmented
snapshot's End commit and the standalone committed-view fence. Absence is not
a negative table claim. It is not Entry Recognition, a source grant or an Open
input. WP14-2 supplies the native producer described below; WP14-3 presentation
and WP14-4 container/native acceptance remain separate. Local, HDFS, legacy
and file-row Open behavior are unchanged.

`RecognitionCatalog::directory_layout_rules()` borrows the admitted directory
declarations without cloning their strings or marker arrays. `RemoteRecognition`
retains the existing catalog owner and version; file recognition keeps its
existing extension-only version, so marker-only changes do not reset file rows
or schedule their recognition. The application passes this metadata to the core without
issuing requests. A format whose directory rules already admit RemoteProxy is
excluded from S3 hints, including when another provider's rule has deeper
markers. CapturedCopy is file-only and does not make an SFTP/FTPS directory
callable. Eligible hint formats therefore carry native `Unsupported` callability.

`browser/layout.rs` owns a bounded marker index and evidence within each lease's
`Projection`. Only single-component admitted markers are evaluated. Names are
compared as raw bytes and kinds must match; no normalization is performed. The
S3 Driver's canonical Prefix raw key retains its terminal `/`, so its match is
the literal directory marker plus that one delimiter. The original raw key is
retained for source-range comparisons and withdrawal. Extra delimiters, literal
percent escapes, case variants, symlinks, unknown and unsupported kinds cannot
become a marker through this adaptation.

Positive evidence survives ordinary window eviction and filtering. Reconcile
withdraws it at the point a qualified range or completed server-reported scope
admits negative membership, including when the old marker row is no longer
resident. Pass membership, observation intervals, capability/directory epochs
and the original baseline cut still fence that decision. Partial or unknown
coverage makes no negative claim. Kind/uncertainty changes, capability epochs,
rebind/release and Revoked/TrustChanged fences retire the applicable evidence;
a catalog-version change recomputes only from current retained rows.

The original observation reservation pays the rule/index/evidence quote before
installation, retains bounded future raw-key replacement headroom, and prepays
the row window plus hint/status/encoding copies together before publication.
Layout payment failure drops the optional positive hint without stopping the
listing. The coordinator-approved CR-5 accounting accessor
`BrowserLayoutHint::retained_bytes()` exposes actual vector and string capacities
without changing wire fields or schemas. Delivery counts every retained view's
hint, so an ACK baseline or pending snapshot remains paid after withdrawal or
catalog replacement; only actual owner retirement releases that payment.

### Application integration candidate (WP7, 2026-10-30)

`workspace_browser/application.rs` and `application/source.rs` own a native
service per Workbench, a process-shared scheduler, typed command validation,
source preparation, bounded receipt replay and Channel subscriptions. The
facade in `src-tauri/src/host.rs` obtains the actual calling WebviewWindow's
registered Workbench. Native mints its Window identity and document epoch;
wire roots accept neither. A page-load Started callback retires the previous
document, clears its subscriptions/receipt ledger and stops its work. Old
asynchronous preparation retains its task payment and cannot publish into a
replacement document, a removed Root or a canceled preparation version.
Root removal and Window destruction fence Browser work independently of
Inspection Session/Run source ownership.

WP-L uses Storage Browser for every native Local/S3 Explorer. The old
`list_workspace_entries`, `recognize_workspace_entries`,
`accept_workspace_entry_source` and `storage_browser_enabled` commands and their
DTO roots are removed; no renderer or environment value selects an old path.
Only the protocol opt-in is process-frozen
([ADR-0253](decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)):
HDFS/SFTP/FTPS require exact `PRISENA_STORAGE_BROWSER=1` without
`PRISENA_STORAGE_BROWSER_LEGACY`. The old marker's presence continues to deny
that opt-in, even with value `0`, preserving the previous protocol refusal for
existing launch environments. `PRISENA_STORAGE_BROWSER=0`, empty or other values
leave Local/S3 Browser available and keep optional protocols disabled.
`storage_browser_opt_in_enabled` reports this narrower choice through the
Rust-defined scalar `StorageBrowserModeResponse` and generated validator.
SFTP/FTPS mutation, trust, credential, Check and Mounted Root guards, and HDFS
Check enforce opt-in independently of the Connections UI. Browser Mock supplies
a presentation-only Browser port and cannot select native authority.

`workspace_root.rs` now retains only native Root selection, presentation and
handoff: the original Local RootHandle, volume facts and bound recognizer, or
the exact mounted S3 AccessLease, plus protocol facts and HDFS activation seed.
It stores no listing, cursor or entry cache and runs no discovery operation.
Local Driver, recognition and Browser Open still share the selected descriptor;
Browser owns cancellation/drain and native row witnesses. Root removal and
Window/document retirement use the existing Browser fences. Accepted Session
and Run source owners remain independent of the Root.

Observe, gesture-observe, advance, release, ack and reset use the existing
wire roots and their validate methods. The facade receives Tauri's JSON value,
counts its encoded request without allocating another buffer, then deserializes
the bounded Browser request. This does **not** bound Tauri's earlier generic
JSON parsing allocation. Native refusals are command-return receipts; only
bridge failures reject the frontend Promise. The adapter reuses the core's
Receipts ledger across replacement of a Root's core, translating internal
request sequences without replaying an accepted command. Its additional
control/metadata reservation and Local/S3 Driver accounts use the shared
BrowserPolicy scheduler. Local Root descriptor ownership is paid separately
from the core's Slice and is attached once to the original shared handle, after
its descriptor in Drop order; reloads do not duplicate that payment and a weak
reference count never substitutes for actual descriptor closure. Native selection
opens it outside the windows lock; the browser's memory-only factory adopts it.
Directory preparation and remote client/acquisition work run in paid Slices.
Cancellation checks its captured version and leaves an already installed engine
valid. Inner request sequences advance only when the core recorded the request;
an encoding refusal cannot permanently desynchronize later commands.
`application/wake.rs` forwards Driver results unchanged and sends
a coalesced wake notification. The core's `next_deadline` supplies the next
confirmation, operation/cleanup, queue fairness/rate, credential-recovery or
automatic-calibration deadline. A live Window's pump sleeps until that deadline, capped at
5 s; with no work it backs off for 1 s. Commands notify after their state/receipt
changes, and revocation/configuration transitions do the same. The cap also
bounds missed wakes and Local suspended-clock detection. Retained-owner reaping
and joined runners whose tickets refuse retirement use the 1 s floor, preserving
payment. Reaping deadlines are scoped to the original native Window, so a peer's
retained cursor adds no 1 Hz timer. Final scheduler payment release notifies its
original Window, as well as eligible queued Windows, after releasing the scheduler
lock. Local budget payment release notifies its installed pump after releasing
the budget lock, so weak payment/output monitors can be reaped promptly.
Memory-only transfer and shared metadata release also notify eligible queued
Windows; waiting work retains a deadline fallback. These notifications do not
cover every retained monitor's transition to zero: a monitor without a payment
release notification still uses the 1 s retirement fallback. The fixed 100 ms
fallback is removed.

Root removal/switching, document replacement, Window close and fence notify after
their native state changes. A closed or fenced Window's pump keeps its original
cleanup responsibility after the engine or application adapter is dropped. It
uses the existing 1 s fallback only while that Window has retired owners; if
only task payments remain, it parks on release notifications without a timer.
An I/O task that never exits and holds only a task payment retains that payment
and a parked cleanup future, without periodic reaping turns. Fence alone also
leaves engine-owned handoffs paid until close or engine drop; it does not resume
source work. Once both task payments and retirements are gone,
the cleanup loop exits. Each payment counts its retired owners, including those
temporarily being inspected outside the scheduler lock. A concurrent collector
therefore cannot hide a live retirement or let its original pump exit early;
the Window queries traverse held payments once.

Recognition contributes a deadline only for eligible visible/pinned Unknown
candidates and their shared rate window; no idle turn spawns a speculative recognition task.
Publication invalidates the recognition scope before fallible funding, fencing
both single and batched admission until publication succeeds. Its existing
projection traversal summarizes visible, non-uncertain Unknown pins and window
rows; settled, invisible or uncertain rows alone trigger no deadline lookup.
Rate-limited recognition resumes at rate_end; resource-blocked work uses the
idle retry floor. Queue admission precedes the rate debit, so the last paid
token produces work. A locator marked Unavailable counts as progress and does
not delay the next candidate. Completion clears the in-flight flag before
notifying the next turn. The 1 s floor and 5 s sleep cap are D8: **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**.
The PS-E controlled Local tests retain event-driven pumping with an independent
120 s diagnostic watchdog. Their test-only stream backpressure budget is 240 s,
so the runner's real Tokio handoff timer cannot expire before that watchdog.
The controlled wake detector uses a frozen continuous/absolute-clock sample;
explicit injected wakes still work. Native Tracking tests retain a monotonic
clock and deadline-driven pumping. A default real-start test accepts either a
started stream or sanitized startup failure and checks teardown returns the
Local budget to its own baseline. These are test controls, not D8 changes or
new native application acceptance.
Each core runner (`settle::Launch`) also
notifies the installed pump (`StorageBrowser::set_wake`) after its Ready, Step,
Paused, Finished or PreparationFailed message is in the channel: a Driver-side
notification alone can precede the enqueue (WP-P measured S3 first windows of
~225 ms instead of ~125 ms with the former fallback). If a terminal message
arrives before its task exits, the core polls the JoinHandle with the pump's
waker; actual task exit wakes retirement, with no self-wake loop or extra polling
task (F8). An exited task with no terminal is settled as a sanitized Protocol
failure, never an expired deadline that remains perpetually ready. Outstanding
dispatch/cleanup tickets still prevent retirement and retain payment.
If panic leaves a ticket permanently in flight, the lease retains its running
slot/payment and retries retirement every 1 s; reopening the directory is needed
for new work rather than in-place retry (the existing B12 limitation).
Terminal receipt alone does not release resources. Every turn that delivers
events coalesces one immediate next wake; an idle turn does not wake itself. Each bounded turn yields,
so segmented snapshots do not wait one timer interval per event. Control,
confirmation and description commands use Tauri's async dispatch attribute:
mutex waits are off the native UI thread, as specified by the
[Tauri command threading contract](https://v2.tauri.app/develop/calling-rust/#asynchronous-commands).
There is no claimed fixed millisecond bound for all core bookkeeping; collection
and byte limits bound its work. Root I/O and Channel sends remain outside the
application state lock. A preparation task keeps its reservation until exit,
including after its caller's timeout. The owner subscription count is bounded
by `policy.projection.directories.count`; a lost receipt cannot create an
unbounded collection, and reload retires every old lease.

The frontend port is one module-level singleton per document. Each new
observation receives its own Tauri Channel; existing-lease updates retain that
sender and do not deserialize a replacement Channel. Tauri assigns an independent
transport index to each native Channel construction, so reusing one JS Channel
across observe invocations would reset indices and lose messages. The port test
uses the real Tauri JS Channel to cover this, including two leases and a passive
update. Refused/replayed new observations drop their unused sender and send the
normal terminal marker to release its callback. **The receipt precedes source
preparation and the first Channel event by construction:** after the controller
installs an observe receipt, the port calls `storage_browser_receipt_received`
with its existing BrowserViewRef. The core's idempotent receipt gate holds
initial source work and events until this actual native owner confirms it.
The port retries confirmation transport failure once. A second failure is
associated with that lease: the controller shows the translated transport
failure and Retry, retaining its ability to release. Retry releases that lease
and observes normally. Unconfirmed leases never occupy the process scheduling
queue. BrowserPolicy sets a per-owner cap of 32 and a 30-second monotonic
confirmation deadline (both D8 values, adopted 2026-10-31); expiration retires the lease,
subscription and original payments. Document reload is an additional fence. Native tests hold the confirmation and assert
zero HTTP requests/events, then release it. A frontend test asserts the lease
is already installed when confirmation runs.

The existing bounded unknown-lease buffer remains defensive: at most
`MAX_BROWSER_SNAPSHOT_ROWS + 4` events and
`MAX_BROWSER_SNAPSHOT_BYTES + 4 * MAX_BROWSER_EVENT_BYTES` bytes, from generated
envelopes, including the 42-event regression. Native sends the original
BrowserEvent through Channel with compact serde_json encoding, with no event
rewriting, JSON-text-in-JSON wrapper, extra application event queue or polling
from the WebView. Core ACK/backpressure still bounds outstanding delivery;
pending frontend releases retain their existing 64-item oldest-drop rule.

The native gesture command and a one-use native mount-gesture credit derive
ForegroundDirect and activation. The latter continues the original selection
gesture without requiring a second click or credential acquisition.
Ordinary observe rejects foreground/activation/explicit-refresh claims.
Gestures and advances pass the scheduler's foreground_direct rate gate. The
application control account's connection/endpoint/binding keys are native-Window
specific, so one Window cannot spend another's control rate or preparation quota.
Actual source credential quotas remain shared by Credential Binding.
Accepted query/pin intentions have their own measured reservation. Advance uses
those intentions to promote the existing observation through the normal observe
seam, after navigation has been validated or has met the ManualOnly authorization
gate. Invalid cursors never initiate discovery; the external receipt still replays
once, and deferred advancement keeps ForegroundDirect. After the mount credit is consumed, passive rendering only reads cached
content or shows NotActivated; Connect/refresh/expansion is explicit. Credential acquisition is charged to the real native credential Binding,
using the shared independent minute budget. WP8 enables Local budgeted calibration and lazy FSEvents on this opt-in path;
At the WP7 checkpoint S3 was ExplicitAndManualOnly; WP9 now supplies its budgeted calibration. WP10b/WP11b subsequently added opt-in SFTP/FTPS browsing, and WP12 added Open Copy. HD-3 adds opt-in HDFS Connection Check; HD-6 connects manual HDFS browsing with a separately owned native activation continuation.
The core's cursor, epoch and ACK rules remain owned by CR-1, without local
copies or modifications of those rules in this adapter.

Registry-change notifications trigger a read of the actual native registry,
never trust the event payload as configuration. A changed access revision or
Mount scope calls rebind_root, stops the old Browser generation, preserves its
projection with Rebinding(AwaitingActivation), and performs no new login.
The next gesture replaces the Root observation; old child references are
released before new parent evidence can name children. The frontend retains
one old Root projection for display until the new snapshot commits, including
a failed authorization; its old references cannot be ACKed or opened. After
reauthorization, workspace_root publishes the new native name/URI/Connection
facts as presentation. An event-driven summary read updates the heading without
changing the original Root binding or accepted Session authority. Document reload does
not bypass a pending rebind. Explicit revision fences additionally call revoke;
configuration edits do not revoke an existing Session's original AccessLease.
The SIMPLE HDFS selection uses this activation lifecycle for Connection edits.

#### Implemented CR-2 seams (ADR-0239)

- `settle::admit_preparation` preserves all identity/intent/authority fields,
  admits only componentwise narrowing of Slice/cleanup limits and reservation
  deadline, and separates changed binding (ContinuationInvalid), malformed
  intent (Protocol), increased limits/resources (Limit) and wall expiry
  (OperationExpired). The runner uses effective batch/entry bounds. Compatible
  S3 with unknown ordering admits NoGlobalOrder rows without inventing an
  ordering capability. Real S3 B23/B24 in-flight tests now dispatch and pass.
- `browser/recognition.rs` owns paid EntryWitness/RecognitionWork and
  `commit_recognition`. Its exact cache key includes directory/mount/binding,
  native row and observation evidence, capability epoch and declaration-rule
  SHA-256 rule version. Owner/view release, changed rows/bindings/epochs or rules reject
  late results. Observation space is prepaid before background work allocates
  bounded results. BackgroundRecognition uses queue/permit fairness, reserves
  resources before `admit_rate`, and resumes admission at the shared `rate_end`.
  A rejected entry witness
  becomes Unavailable until fresh rules/evidence, allowing later rows to proceed;
  it reads only current-window or pinned candidates under an explicit interest,
  never the entire resident cache, and never enumerates/acquires credentials,
  and HDFS recognition remains disabled. Results use ordinary core snapshots
  or patches; row updates/capability/rule changes reset them to Unknown.
  PS-C (WP-P card C3) processes siblings from one view/observed parent and
  structural kind in one blocking task, sharing the original task/permit
  reservation. Initial and subsequent candidates acquire their operation and
  witness resources before the single `BackgroundRecognition` debit, including
  the existing remote rate cap; resource refusal spends no token. The last
  token reaches a candidate or a deterministic locator exclusion, with no
  second queue admission after the debit. An unusable locator is Unavailable
  and counts toward batch size/progress without another worker; its publication
  joins the batch's one Patch. Completed, still-current witnesses are committed
  with that publication. The first paid candidate executes even if its
  observation changed while waiting for the blocking worker; the ordinary
  commit fence rejects late results. This preserves PS-A's last-token rule
  without a stale-start one-second retry gap. A completed or deterministically
  excluded candidate reports progress; a panicked worker releases its original
  payment and keeps PS-A's bounded retry behavior. The shared Scheduler
  supplies the exact `rate_end`, and the last reservation
  alias releases its payment before waking queued pumps. A batch
  admits at most **32 candidates**, and stops admitting another candidate after
  **20 ms**, including parent preparation. Both are D8 values: **已按 owner
  授权委托采纳（2026-10-31），WP-P 测量可修正**. The wall is checked between
  candidates using the injected monotonic `BrowserClock`; a synchronous
  filesystem call already in flight can exceed it. Constants live in
  `policy::local`. Admission traverses the current window in its displayed
  order, then off-window pins. Publication retains only the ordinary window
  IDs and invalidates the checked slots; it never scans/hashes resident rows
  for recognition. The slots and pin quote are built lazily only when a real
  recognition request needs them, then reused by siblings until invalidated.
  With no installed recognizer this work is entirely absent. Admission tests
  Unknown before other row predicates and does not scan all resident rows for
  each sibling. Batch scope checks retain lease, binding,
  observed directory, capability/rule epochs and owner authority; changing the
  first row alone does not cancel unchanged siblings. Every result still
  undergoes its own complete witness check at commit.
  Cancellation of the awaiting task, view/document retirement or Root close
  stops further work and refuses late publication. An unfinished blocking call
  retains its actual task/descriptor payments until it exits.
- Native Local selection retains one RootHandle shared with recognition and
  the Local factory. The Driver exports a bounded native DirectoryWitness
  containing the observed ancestor identities; Open checks this proof when
  opening the parent descriptor. HeldCandidate checks the original file
  identity/metadata and opens relative to that descriptor with no-follow flags.
  Accepted candidates retain the shared Root FD plus bounded ancestry, avoiding
  one extra permanent parent FD per Session. Open preparation prepays temporary
  descriptors/tasks; accepted source metadata keeps its original payment through
  every Session alias. The existing Job/FileReadLease policy funds its grant.
  Recognition reads that held candidate. `source_authority::local_held` obtains
  either the exact descriptor or FileReadLease through the held parent; the
  existing revision/size/sibling/OFD/deadline checks remain. Paths in Worker
  source descriptors are labels/bound extensions, never a replacement source
  lookup. Directory sandbox-extension issuance retains its existing identity
  checks and separate policy.
  For an offline recognition batch, `RecognitionParent` holds only the
  no-follow ancestry **below** the shared Root FD. RootHandle retains its original
  selected-Root name/identity validation; above-Root ancestors are not an extra
  recognition binding. Cached FDs and memory use the original recognition
  operation payment, with **no additional Scheduler reservation**. The existing
  6-FD file quote leaves three structural transient slots (held file plus the
  two temporary Root-validation FDs), so at most three below-Root ancestors fit;
  directory marker allowances come from the compiled LocalFd catalog. The
  marker peak is max across formats of the sum of marker path depths within
  that format: formats run sequentially, and a probe borrows its already-held
  root rather than cloning an FD. The contract still bounds four markers at
  depth four (at most 16 extra FDs), and the native runtime supplies that
  immutable, bounded quote with the rule version. Current Delta/Iceberg/Hudi/
  Paimon declarations each have one one-component directory marker, hence one
  extra marker FD and **7 = 6 + 1** total recognition FD. Root + watch + directory
  recognition + Open + Pass is **1 + 8 + 7 + 8 + 8 = 32**, preserving the Root
  ceiling. Changing compiled shapes changes the quote; a batch refuses a
  changed quote. Deeper parents use
  the original bounded directory walk at each fence, retaining one paid parent
  FD. Neither route consumes Open, Pass or watch headroom beyond the original
  recognition quote; the default single-watch/single-Pass/file-recognition/Open
  combination remains 1 + 8 + 8 + 6 + 8 = 31 of 32 FD. If a cached parent fails
  construction, walking preparation is attempted; if batch preparation also
  fails transiently, each candidate independently retries the original walking
  path instead of making the whole batch Unavailable. These candidates retain
  recognition-only isolation and individual pre/post fences.
  Each candidate has one ancestry pre-fence and one ancestry post-fence around
  the complete offline hint. Every below-Root link uses a single-component
  `fstatat(AT_SYMLINK_NOFOLLOW)` comparison; candidate opens are single-component
  `openat(O_NOFOLLOW)` and retain the observed identity, ordinary type, size and
  mtime checks. Repeated catalog opens keep independent file offsets and check
  only that leaf, without walking/rechecking ancestry again. If C is the number
  of RootHandle absolute path components (including `/`) and D is the below-Root
  depth, a cached pre/post fence each uses C + D + 1 name lookups: C Root-directory
  opens, D link stats, one leaf open. Catalog leaf reopens are additional constant
  work; there are exactly 2D below-Root link stats per candidate. Walking fallback
  each uses C + D + 2 lookups (including `.`). Parent construction and the final
  batch fence add bounded once-per-batch work. Network-volume latency still
  requires WP-P measurement.
  The final batch fence is intentionally conservative: if it observes replacement
  during an A-B-A rename interval, previously successful per-candidate results
  become Unavailable even if A is restored before publication. Fresh observation
  resets them. Recognition-only candidates cannot issue a FileReadLease or enter
  `source_authority::local_held`; successful hint validation never turns the
  temporary ancestry into Session authority. The batch drops its cache and
  original payment after actual work exits. Exclusions take effect in the engine
  immediately but normally publish with the batch; abort/panic can leave them
  pending until a later (possibly unrelated) publication.
- `prepare_open` resolves owner/view/entry; `accept_open` rechecks it after
  source preparation and immediately before installing the Opening. Final
  in-memory acceptance follows Workbench → Browser lock order, shared with
  fence/document retirement; descriptor I/O precedes both locks. Local
  and S3 use the existing Session/Run machinery. S3 uses the native row locator
  and current Binding with the existing SessionSourceAuthority path.
  SameObservedObject refuses S3's unobservable cross-operation identity.
  BrowserSourceRequest/BrowserOpenTarget carry safe selections, projections
  and Root references; Rust generates their schemas and TS. The optional
  `BrowserSourceRequest.copy: { limitBytes }` consent is required for an
  SFTP/FTPS file and must equal its current Root profile. A missing or
  mismatched consent, or any consent on Local/S3, is InvalidRequest (the
  command returns `storageBrowserInvalidRequest`) before source acceptance.
  `RemoteRootFacts.fileOpen` advertises `direct`, `copy` with `limitBytes`,
  or `none`: S3 reports `direct`, SFTP/FTPS report `copy`, Local
  has no remote facts, and HDFS mounting remains unavailable. Both copy
  limits reuse the capture policy's 512 MiB D8 cap (已按 owner 授权委托采纳
  （2026-10-31），WP-P 测量可修正). The Job wire admits `copyingSource` for
  the Host pre-submission stage only; Worker state forwarding cannot
  emit it. `OpenCopyFailureCode` exports the closed `capturedCopy` failure
  subset from `CaptureFailureCode::ALL`, plus orchestration's `vaultCanceled`;
  the extensible Job failure `code` keeps the existing operation failure
  bound of printable ASCII and 96 bytes. The Open adapter reads the
  Root-summary API separately for presentation; the Copy UI is described
  under [Explorer and Tabs](#explorer-and-tabs-wp12g).
- `application/s3_source.rs` defers HTTP-client construction and rebind-time
  acquisition to the Driver's paid prepare. Every S3 prepare also compares the
  current native registry binding/scope, so a delayed registry event cannot
  authorize another Slice under edited configuration. Initial mounting hands over its
  original AccessLease for scope/pool handoff. WP9 selects FreshPerOperation
  only for background calibration. Explicit gestures retain the valid mounted
  Generation, including after reload. Locking the vault
  does not revoke issued material. Registry changes retain old projections until a useful
  new observation, and await a real in-Root gesture before a lazy factory can
  reauthorize. The original Binding's minute quota is unchanged. Sessions
  retain their independent original Binding/Revision. The S3 subsection below
  records WP9's acquisition, window calibration and recovery behavior.

Registry read failure suspends the affected Browser Root with a bounded visible
UnknownCause issue; it never silently removes it. A failed core rebind also
suspends the old generation, preventing Open even after capacity recovers.
A stale Connection/Document revision reports ContinuationInvalid, missing
configuration NotFound, and explicit revocation Revoked. Credential acquisition
and internal settings failures remain distinct. Open preserves capacity,
revocation and changed-row codes for translated frontend recovery.

Native Root selection retains the original descriptor across Root rename;
Browser Open validates the observed ancestry. The Browser service remains lazy
per Workbench, and its registry/vault subscriptions fence the same native owner.
Candidate-directory keyboard Open uses the context-menu route (Shift+F10/menu
key, then Open); Enter and arrows continue folder disclosure.

#### Remaining parity and acceptance gates

WP-L retires the fallback after WP-F; the
[default-path gate inventory](research/storage-browser-default-path-gates-20261103.md)
retains the original default-path workflow and source/artifact identities.
Deleting the old implementation does not create another native acceptance run.
Direct file and directory Browser Open use native source-admission seams; a
plugin needing an additional metadata-file picker is conservatively refused
with translated UI text. Recognition remains a hint, with no source authority.
HDFS/SFTP/FTPS default activation, Reader file admission and release qualification
remain separate. The owner's Sleep/Wake exception stays unrun and unpassed.

D8 numbers are adopted under the owner's delegated authorization (2026-10-31), revisable by measurement. WP8 enables Local automatic
calibration and WP9 the S3 behavior below on the Local/S3 Browser path.
HDFS/SFTP/FTPS application scope remains behind explicit protocol opt-in. Owner native B20
and the Local/S3 smoke in LOCAL_ACCEPTANCE are pending. Browser Mock and Rust
component tests cannot establish that acceptance.

#### Reproducible migration comparison

Run from the worktree; fixtures, logs and child process output stay in
`target/wp7-checks/`:

```bash
cargo test -p prisena-core --locked --features storage-browser-measurements wp7_migration_comparison -- --ignored --nocapture
cargo test -p prisena-core --locked --features storage-browser-measurements review_migration_report -- --ignored --nocapture
cargo test -p prisena-core --locked review_production_pump -- --ignored --nocapture
```

The opt-in feature adds no dependency. It enables Local operation counters in
core/Host and a counting global allocator **only in the core test executable**;
it is absent from default production builds. The comparison starts six isolated
child processes: old/new Local with the same 10,000-file directory, then old/new
S3 with 500 and 5,000 keys. The HTTP fake runs in the parent, so its allocations
are excluded. Credentials, runtime and fixtures are set up before measurement;
both modes include cold Root/client construction through the first complete
50-row display. New measurements use `ApplicationBrowser::start()`, not a test
loop driving pump(). Shell/Channel transport and WebView rendering are excluded.

One debug test-environment run produced (milliseconds and bytes):

| Source | Old first 50 rows | New first 50 rows / browse phase | Old heap peak | New heap peak | New peak paid reservation | HTTP old/new |
| --- | --- | --- | --- | --- | --- | --- |
| Local 10,000 | 1.40 ms | 7.09 / 6.28 ms | 85,903 B | 468,535 B | 37,100,542 B | 0 / 0 |
| S3 500 | 346.23 ms | 355.06 / 354.92 ms | 248,351 B | 1,458,794 B | 69,860,418 B | 1 / 1 |
| S3 5,000 | 342.25 ms | 350.51 / 350.36 ms | 248,351 B | 1,821,673 B | 69,890,840 B | 1 / 2 |

The heap columns count live Rust global-allocation requested bytes, including
the reported baseline (Local old/new 53,428/53,425 B; S3 56,037/56,034 B).
They exclude allocator overhead, direct C allocations, mappings, thread stacks
and allocator-internal realloc transients: they are measured Rust heap peaks,
not RSS or whole-native heap bounds. Paid reservation is the scheduler's peak
aggregate policy ceiling, not observed heap use. The old path has no equivalent
ledger, so the comparison uses the same measured heap metric for both paths.
The instrumented allocator can affect timing; this is not native application
acceptance or a production performance guarantee.

Local counts use the same **explicit calls/entries issued or consumed by this
code** definition, including Root construction and validation:

| Mode | Directory opens | Read calls | Entries consumed | stat calls | Volume queries | Cached type queries |
| --- | --- | --- | --- | --- | --- | --- |
| Legacy | 51 | 51 | 51 | 9 | 2 | 51 |
| New, real pump | 181 | 2 | 584 | 27 | 6 | 0 |

Directory opens count explicit openat/read_dir calls; reads count ReadDir::next
or getattrlistbulk calls, and entries count consumed iterator/stream records.
Stat counts explicit symlink_metadata/File::metadata calls. fstatfs/fpathconf and
DirEntry::file_type are reported separately. These are API-operation counts,
not hidden libc/std read-ahead or canonicalize syscall totals. New traversal can
read ahead before the first display; the count includes that real work.

R6 now waits for the **full 500-row** view, not the earlier partial End. In the
recorded production-pump run it reached the final End at 31 ms, including a
partial snapshot and bounded reset; an idle-pump test proves delivery rearming
without busy waiting. All numbers are test-environment evidence. Owner native
B20 and Local/S3 acceptance remain separate.

**WP8 Local first-window re-measurement (2026-10-31, test environment).** The
same `wp7_migration_comparison` command ran five times per state, outside the
sandbox with real fseventsd, on macOS 27.0.1 (26A434), arm64, debug test build.
The WP8 WIP before this fix (`0212386d`) awaited `FSEventStreamStart` in the
first paid prepare. Temporary timing in the isolated child measured that call
alone at 192–955 ms, followed by the first window about 5–7 ms later. The
coordinator's earlier run of the same command recorded 429 ms. The fix runs
Start beside the first scan (see the WP8 subsection below):

| Local 10,000 | Old first 50 rows | New first 50 rows / browse phase | New heap peak | New peak paid reservation |
| --- | --- | --- | --- | --- |
| WP8 WIP, Start before scan | 1.05–1.52 ms | 203.04–206.08 / 202.27–205.25 ms | 437,529–497,209 B | 56,254,476–56,284,176 B |
| WP8, Start beside scan | 1.07–3.35 ms | 5.71–10.32 / 4.95–8.39 ms | 437,932–557,328 B | 56,254,476–56,468,144 B |

Ranges are over the five runs; heap baselines were 52,423/52,420 B. New-path
counts after the fix ranged over 168–194 directory opens, 1–2 reads, 292–584
entries and 25–29 stat calls, with 6 volume and 0 cached type queries.
Before, they were 182–207, 1–2, 292–584, 27–31, 6 and 0; legacy was unchanged
at 51/51/51/9/2/51. The spread follows read-ahead before the first display.
The post-start re-baseline runs after this first-window interval. S3 is not
affected by this fix (new first 50 rows: 335.06–338.61 ms for 500 keys and
335.41–342.55 ms for 5,000). Logs are
`target/wp8-checks/first-window/comparison-{before,after}-*.log`. This is not
native application acceptance.

### Local

WP4 implements the macOS `driver/local` adapter. WP7 now installs it through
the opt-in application adapter above; full UI/Open parity and native acceptance
remain pending. WP8 now enables automatic calibration on that opt-in path,
with the measured/adopted D8 limits below. The Driver adds no dependency or
wire type. Capability records keep application qualification `NotQualified`
until native acceptance.

The shared Host `root_handle` module opens one component at a time, relative to
held descriptors, and refuses symlinks. Root and intermediate directory
witnesses use device, inode and birthtime; child mtime/ctime changes do not
rebind a directory. `LocalDriver::bind_directory` compares the complete chain
and cached volume facts, obtains a fresh process-global epoch from the injected
WP2 allocator when it changes, and retires retained descendants. Weak registry
entries are bounded; `LocalDirectory` owns the paid descriptor. The public Host
export is the only preparation for WP7; existing `SecureDirectory` behavior is
unchanged. Optional stronger open flags are gated at Darwin 25/macOS 26 or
newer. Darwin rejects `O_NOFOLLOW | O_NOFOLLOW_ANY`, so the latter replaces the
former on that path; older systems retain the component-at-a-time algorithm.

`getattrlistbulk` owns a fixed 32 KiB input buffer and an independent directory
FD, with checked attribute offsets and complete raw names. The move-only
`LocalContinuation` retains the same forward stream, pass, directory, query,
payment and original read-ahead observation intervals across finite Slices.
Only an explicit `finish(Partial { restart_required: false, .. })` after a
complete successful Batch can transfer it. A Capacity/Deadline stop at that
batch boundary is a pause; Cancelled/OwnerReleased/Revoked/Rebinding stops,
failed completion admission, or any interrupted unpublished batch poison the
stream and prevent transfer. `finish(Stopped(..))` always closes it. These pause
rules are the coordinator's 2026-10-30 ruling adopted by ADR-0238.
Each refill and each later publication revalidates authority and the directory
binding. Local scan policy must allow at least the existing 10,000 scanned
entries; the core must retain the existing 5,000-visible-entry reach
(`workspace_root.rs`). Neither these baseline values nor native batch demand
establish a complete-directory snapshot or a global name order.

Exact-name probes scan actual bulk-returned spelling once for a bounded batch;
case/normalization-insensitive resolution of an old spelling is never presence
evidence for that spelling. Exhaustion, errors and truncated scans do not
produce negative findings. `fpathconf(_PC_CASE_SENSITIVE)` and `fstatfs` facts
are frozen for each directory's capability epoch, including mount crossings;
the generic layer performs no Unicode normalization. Enumeration completeness
uses `ServerReported` mirror semantics, with an explicit directory-stream-end
observation. Per-entry attribute/representation failures are skipped and counted
as client-skipped/unrepresentable omissions. Pass totals survive continuations;
nonzero omissions degrade completed coverage to `KnownTruncated`, which the
shared core reports as `Partial { UnrepresentableEntries }` when only the
client omitted names (WP11b review F2: never as a server truncation, which
needs the source's own notice). They never
invalidate the parent binding or permit an exact-name negative from an incomplete
probe scan. APFS/HFS+ local volumes have recorded identity/containment support;
other filesystem types and network volumes retain Unknown server qualification
and do not advertise DevInoBirthtime or DescriptorRelativeNoFollow as supported.

The handwritten CoreServices adapter uses a serial dispatch queue, SinceNow,
WatchRoot and file events. `subscribe` returns only after Start succeeds; the
caller must await it before starting the initial scan. One subscription per
Driver is admitted. Callback storage and pending flush requests are bounded;
overflow, RootChanged/unmount and lost event IDs coalesce to an observed-subtree
invalidation. FlushAsync followed by FlushSync runs off the callback queue and
reports only a frozen receipt, never coverage or caught-up. It is not a barrier
for an earlier write: FlushCompleted (including event ID zero) may precede that
write's event. Root callback paths match component boundaries and preserve exact
relative spelling; ordinary child changes remain Changed. Latency is an explicit
Local policy parameter (50 ms, a D8 value adopted 2026-10-31). Stop, invalidate,
dispatch fence and release precede context destruction. Non-`MNT_LOCAL` volumes
declare no hint source and use budgeted calibration. Wake handling and
periodic calibration are enabled only in the new application path; recursive
discovery and persisted checkpoints remain absent.

`LocalBudget` pays Driver-owned values; the installed core separately reserves
original process/Window/Root operation and watcher envelopes in the shared
scheduler. Neither ledger is an RSS measurement. LocalBudget pays retained
bindings, streams, buffers, callback queues and blocking work; original owners survive actual
join and continuation transfer. CoreServices internal allocations/threads are
opaque and are not a proven RSS bound. Probe results now retain their original
LocalBudget payment in DriverStep::Probe. Finish reports result/stream payment
monitors to the core; after blocking join and activity-alias release the core
fills the projection decision and settles through authority. The tests separate
Driver correctness, real OS fixtures and native application acceptance; the
latter remains WP7/8.

The ignored `apfs_volume_matrix` test creates both APFS modes under this
worktree, detaches and removes its disposable images. Run both Driver and Host
matrices (including validate/open replacement) with
`cargo test -p prisena-core -p prisena-format-plugin-host --locked apfs_volume_matrix -- --ignored --nocapture --test-threads=1`.
`native_watcher_starts_before_scan_and_flush_completes` and
`native_root_changed_is_explicit` require access to fseventsd; run them with
`cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1`.
`local_measurements` reports repeatable 10,000-entry/50-row Driver first-window
timings, reserved byte/FD peaks and a 1 ms process-FD sample. The separate native
watcher test times only a Changed hint for a uniquely named file created after
startup, and asserts its exact relative path. Earlier root hints, overflow and
FlushCompleted do not count as that event. The earlier nonempty-batch latency
measurement is invalid; this corrected measurement needs a fresh native run.
The test explicitly requests a flush and records its receipt separately, so its
Changed latency is not a measurement of natural, unflushed delivery latency.


#### WP8 Local automatic calibration (2026-10-30 candidate)

`driver/local/sync.rs` installs memory-only state; the first receipt-confirmed
paid `prepare` admits one Root/subtree watcher and returns to the initial
directory stream. Admission (its scheduler payment, LocalBudget reservations and
single-watch claim) and any stop/join of a replaced watch stay in that paid
prepare. `FSEventStreamStart` is a synchronous fseventsd IPC: in the test
environment it took 192–955 ms alone and up to 2.3 s under the parallel suite,
which had delayed the first window by the same amount. It now runs beside the
first scan, in the task that owns the original payment, handoff and real
`finish`; the pump never blocks on it. That task checks the stop and the
startup deadline both before and after Start. A watch whose owner released it,
or whose deadline passed, while its startup waited is refused before Start: it
never contacts fseventsd and returns its payment at once. A stop that arrives
during Start still holds the payment until that call and the stream teardown
return. Before this fence, the payment of a watch released while its startup
waited outlived a needless Start (one measured at 5.9 s under load) and
failed the 5 s B31 release wait. The first scan's rows are published as
ordinary observation evidence, but an ordinary Local view does not become
Observed (a tracking claim) until the started stream's post-start baseline
completes. Until then it stays CatchingUp: an internal core control flag beside
the CR-3 reason withholds Observed, with no new wire field. When Start returns
true, the observed subtree is dirtied with CheckpointExpired, as for a
replacement SinceNow stream. The pump hands that Root invalidation to the core
before releasing the flag, so only a Pass begun after it can clear the views.
That one bounded follow-up finds changes made after the first scan but before
Start returned, which SinceNow never reports. Startup failure, including the
unchanged startup-deadline fence, and network volumes keep CR-3's polling
reasons and budgeted calibration; the activated Root still makes first-screen
progress.
`application.rs` drains one paid single-slot
batch per pump turn, then the core's `local_hint` routes raw component paths to
bounded current interests (including the containing listing). This creates no
recursive source discovery. The Root/mount/native owner fence rejects retired
adapters. `RootChanged` conservatively refuses the old bindings and Open;
reselecting a displayed path never substitutes for validating the original
RootHandle. Child replacement and intermediate symlink checks retain WP4/CR-2's
identity and ancestry fences.

A watcher task owns its original scheduler payment, subscription and paid
batches through actual `finish`; a full handoff can retain one queued and one
blocked batch, while the callback queue coalesces overflow to one Root marker.
Closing the receiver and stopping the independent control wakes both waits.
One subscription serves the current Root, rather than one timer per directory.
Core automatic Local reconciliation uses BackgroundCalibration rate/permit
admission. A running watch, both Started/CatchingUp and Handed/Tracking, uses
slow visible/expanded/background fallback calibration of 60/300/600 s. An
unstarted, failed or network-volume watch uses the existing 5/15/60 s polling
cadence. The adapter exposes this watch state separately from the core's
tracking/baseline claim: a dirty CatchingUp view does not turn into polling.
Watch loss shortens the next clean fallback to the polling cadence; a feed
records loss before its terminal notification, independently of join timing.
Dirty events do not discard the current Pass or delay incremental
rows until quiescence. A follow-up is bounded by the same scan/probe, capacity,
restart and scheduler limits. Flush is requested after an accepted Local End;
its receipt never advances applied coverage or frontend ACK. Rolled-back event
IDs reset the received checkpoint with an explicit native gap, rather than
keeping an obsolete high-water ID. Dirty observations remain CatchingUp/Stale;
Observed means an observation, never an FSEvents barrier or atomic snapshot.

The Local pump compares `mach_continuous_time` (includes suspend) against
`mach_absolute_time` (excludes suspend). Bracketed reads avoid mistaking ordinary
scheduling delay for sleep. A new suspended-time offset above the adopted
100 ms tolerance injects Wake over the bounded observed subtree; the next paid
calibration revalidates it. The application pump's D8 5 s sleep cap bounds detection after system wake,
even though its uptime clock stopped during suspend; no WebView or per-directory
timer is added. Actual machine
sleep/wake remains an owner smoke gate.

#### CR-3: approved Local polling disclosure (2026-10-31)

The coordinator approved CR-3 under execution-plan §5.2 and CR-1 ruling 17.
`BrowserQualificationReason` adds exactly `LocalNetworkVolumePolling` and
`LocalWatchUnavailablePolling`, carried by the existing
`BrowserNavigation.qualification.reason`. No new wire field, source authority,
dependency or ADR is introduced; Rust schemas/types/validators are regenerated
and the generated constants are checked with them.

Non-`MNT_LOCAL` volumes (including SMB/AFP/NFS) do not start FSEvents and produce
LocalNetworkVolumePolling. An unprepared child retains Unknown locality; it does not fabricate its own
network-volume finding. The installed Root's tracking notice can still apply.
Watcher startup failure or runtime loss produces LocalWatchUnavailablePolling
and keeps budgeted calibration. An unexpectedly ended subscription task also
counts as loss. Both modes retain Unknown/NotQualified in the navigation
qualification. They neither claim complete coverage nor a source-event barrier.
The reason is persistent tracking control state, separate from a consumed dirty
hint and the row's observation evidence. The common status builder includes it
in standalone Status, Complete/segmented snapshots and patches, even after
multiple calibration rounds become Observed. The recorded network-volume
reason takes precedence for a directory on that volume.

There is no automatic watcher restart. The next accepted native activation
credits one retry, consumed by the next admissible paid prepare; a cached
activation uses the existing explicit-retry gate. Passive observations, paging
and periodic calibration cannot mint this credit or bypass quota, identity,
requalification or receipt-confirmation fences. Before a replacement stream
starts, the old control is stopped, the bounded handoff is drained and its task
is joined; original payment remains until actual exit and last retained batch
release. Only successful FSEvents startup clears the unavailable reason. Every
successful SinceNow start, first or replacement, dirties the observed subtree
with CheckpointExpired for a fresh bounded baseline; removing the notice does
not assert caught-up, and the view stays CatchingUp until that baseline ends.
A network volume remains polling when rechecked at activation. A new selection
still has to pass its original RootHandle/identity admission.

The current application registers only the `en` catalog. Its `storageBrowser.*`
copy describes periodic checks and unavailable live updates in user language;
the exhaustive reason mapping shows the explanation even for an Observed view.
No protocol names, paths, event IDs or provider handles are added to UI copy.
Real SMB/AFP/NFS behavior and native application recovery remain owner smoke
in LOCAL_ACCEPTANCE; Rust synthetic locality/failure tests do not qualify those
volumes.

#### Local D8 values and test-environment measurements

All values below are **已按 owner 授权委托采纳（2026-10-31），可由测量修正 / adopted under the owner's delegated authorization (2026-10-31), revisable by measurement**
([WP-P](research/storage-browser-performance-20261031.md)).
The new source cadence is selected locally; S3/HDFS policy is unchanged.

| Limit | Value and basis |
| --- | --- |
| Local scan/probe reach | 10,000 actual inspected entries per traversal/probe; at least 5,000 visible reach, preserving workspace_root's baseline. A retained forward directory stream and read-ahead keep their original FD/byte payment across Slices. |
| Recognition batch | 32 candidates / 20 ms between-candidate admission wall, including parent preparation; **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**. `policy::local::RECOGNITION_BATCH_ROWS` / `RECOGNITION_BATCH_WALL`; in-flight synchronous I/O can exceed the wall. |
| FSEvents latency | Keep the existing 50 ms setting from WP4; the coordinator's real WIP adapter test below measured p95 58.116 ms. The earlier raw flushed-hint timing is a different measurement. |
| Dirty follow-up | min(100 ms, the foreground scheduler's max wait), coalescing completed batches under background rate/permit limits. Basis: twice the 50 ms FSEvents setting; the coordinator's WIP adapter measurement below reached p95 58.116 ms. This is a fixture result, not a general SLA. |
| Periodic fallback | Running FSEvents during CatchingUp/Tracking: visible/expanded/background 60/300/600 s; unstarted, unavailable or network-volume watchers: CR-1's 5/15/60 s. The slower watch fallback is D8, **已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**. Existing permission/capacity/restart bounds remain; these are not measured safe network-volume cadences. |
| Wake tolerance | 100 ms suspended-clock offset, above paired-read noise and below a normal human sleep cycle; adopted heuristic, with actual sleep/wake acceptance pending. |
| Watcher/map reservation | `6 × hint_batch.bytes + binding_bytes + 16 KiB + directories.count × (2 × locator_bytes + 64 × depth + 1024)`; 8 FD / 2 tasks for startup, subscription, handoff and real cleanup. This funds fixed queue/copy/map headroom before allocation; it does not bound CoreServices internal allocations/threads. Existing process/Root limits and LocalBudget remain independently enforced. |

Reproduce from this worktree (all disposable data/logs are under
`target/wp8-checks/`):

```bash
cargo test -p prisena-core --locked --features storage-browser-measurements wp8_million_directory_memory -- --ignored --nocapture
cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1
cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1
```

The million-entry test creates real regular-file directory entries (hard-link
groups below the per-inode link limit), then measures each cohort in an isolated
child. Fixture creation is outside the counting allocator interval. The real
application `start()` pump includes cold Local installation, first 50-row
projection and the policy-limited 10,000-entry scan; it stores only the current
50-row test consumer projection. The allocator counts live Rust requested bytes
including its baseline, excluding direct C/CF/libc allocations, allocator
metadata, mappings and stacks. This is neither RSS nor a whole-native heap bound.

The pre-CR-3 WIP (`db167ede`) debug test-environment run on macOS 27.0.1
(26A434), arm64, produced (this is not a new CR-3 heap measurement):

| Directory entries | Rust heap peak (includes baseline) | Peak paid reservation | Entries consumed / bulk reads | FD reservations at scan ceiling |
| --- | --- | --- | --- | --- |
| 10,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |
| 100,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |
| 1,000,000 | 6,330,391 B | 55,427,790 B | 10,000 / 35 | 9 |

The retained set was 10,000 rows in each cohort; the test sink held only 50.
The adopted scan/resident/batch limits constrain growth independently of N;
this test does not promise a complete million-entry listing. All three children
reported `watching=false`: FSEvents startup was unavailable here, so the numbers
cover the real Local adapter and budgeted fallback plus attempted watcher
startup, not a successfully running CoreServices stream. The separate fake
handoff test verifies that queued batches retain process FD payment after a
watch task exits; successful real stream/platform evidence is recorded separately below.
Paid reservation is a policy envelope, distinct from observed heap and actual
OS descriptor counts. Logs are `target/wp8-checks/million-memory*.log`.

The ignored application latency test uses 30 uniquely named writes after the
receipt-confirmed view is tracked: its first rows can precede watcher startup,
so it waits for Observed after the post-start re-baseline. It times
write syscall through the sink's core event **before Channel delivery**, without
a per-write test flush (the normal adapter End flush remains enabled).
Channel/WebView rendering is excluded.

On **2026-10-31 the coordinator supplied these outside-sandbox WIP test results**:

| Command | Test-environment result |
| --- | --- |
| `cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1` | The three WIP tests passed: `native_wp8_fsevents_adapter_latency`, `native_wp8_root_changed_refuses_replacement`, `native_wp8_spelling_refresh`. Real FSEvents → application core event, n=30; **p95 58.116 ms**, min 48.437 ms, max 254.775 ms. This is write-to-event, includes the syscall, and uses no per-write flush. |
| `cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1` | Both Driver tests passed: `native_root_changed_is_explicit` and `native_watcher_starts_before_scan_and_flush_completes`; flush_ms=0.230. Flush completion is not coverage or a barrier. |

These are **test-environment performance and platform/library evidence, not
native application acceptance**. They replace the earlier sandbox-only absence
of p95 data. This worktree's sandbox startup failures remain historical logs;
they are not substituted for the coordinator's real-stream result. The record
applies to the supplied WIP tests, not a claim that the new CR-3 activation
recovery test or full UI latency was measured. The additional ignored
`native_wp8_activation_retries_tracking_and_clears_polling_reason` exercises
recovery with a synthetic initial failure and a real replacement stream; its
first outside-sandbox run is recorded below.

After the first-window fix, **this worktree's outside-sandbox run on 2026-10-31**
(macOS 27.0.1 (26A434), arm64, debug test build) produced:

| Command | Test-environment result |
| --- | --- |
| `cargo test -p prisena-core --locked native_wp8_ -- --ignored --nocapture --test-threads=1` | All five passed, including `native_wp8_activation_retries_tracking_and_clears_polling_reason` and the new `native_wp8_held_watcher_start_rebaselines_after_stream_start`. That test held FSEventStreamStart. The first window arrived in 6.553 ms while held, and the view stayed CatchingUp. Exactly one bounded CheckpointExpired follow-up found a file written before Start returned. Real FSEvents → core event, n=30: **p95 73.140 ms**, min 47.708 ms, max 257.137 ms (an earlier run that day: p95 63.686 ms). |
| `cargo test -p prisena-core --locked workspace_browser::driver::local::tests::native_ -- --ignored --nocapture --test-threads=1` | Both unchanged Driver tests passed; flush_ms=0.278. That capability test still subscribes before enumerating, so its first_window_ms=585.040 includes FSEventStreamStart. |
| `cargo test -p prisena-core --locked --lib`, three consecutive runs | 847 passed, 0 failed, 25 ignored each time. Under that parallel load, the WP7 regressions `review_registry_read_failure_keeps_rows_and_publishes_recovery` and `review_unconfirmed_receipts_do_not_starve_another_window` got first rows in 5.6–8.3 ms; this was measured with temporary, uncommitted timing. Before the fix, FSEventStreamStart took 225–2,344 ms in that suite (median about 1.3 s), and one run in four failed the 2 s window. |

Native sleep/wake, network volumes and the owner workflow remain in
[Local Acceptance](LOCAL_ACCEPTANCE.md#storage-browser-wp8-local-auto-calibration--owner-smoke-pending).

### S3

The native Root binding retains the original mounted AccessLease directly;
WP-L removes the old listing client/runtime and entry cache. The native-only
[`driver/s3`](../crates/prisena-core/src/workspace_browser/driver/s3/mod.rs)
NamespaceDriver owns listing and WP9 window calibration. Explicit gestures
still use the original mounted-root lease, while background calibration keeps
its separate fresh-acquisition policy. Independent Session/Run source authority
is unchanged. The shared SigV4 query canonicalizer retains raw percent-decoded
bytes instead of substituting UTF-8 replacement characters.

`S3Driver` accepts decided protocol/locator/page limits, the original directory
and Binding, a monotonic clock, and an original-account reservation callback.
The shared v1 policy is runnable and adopted under the owner's delegated authorization (2026-10-31), revisable by measurement. Preparation reserves the entire Slice,
including sparse batches' unused Vec capacity, both copies of range evidence,
parser working space and correlation copies. A checkpoint separately reserves
its actual token capacity, last key and scope before copying them; the Slice
also admits the bounded overlap of old/new checkpoints. An idle continuation
therefore retains its small original-account reservation, not the entire Slice.
Transferred batches retain their preparation reservation. When only observation
data/checkpoints remain, settlement reports `TransferredToObservation`; after
their actual final Drop it can report zero live ownership. `Released` requires
no remaining payload owner. Neither state claims pending I/O is draining.
The authority's own unfinished owner is preserved alongside these data owners.
Every attempt, including retries, obtains an `OperationAuthority` ticket and
passes the original AccessLease gate. Every outcome consumes its ticket, and
publication additionally checks WP3's `admit_completion`. Stop drains the issued
attempt and prevents another dispatch. Explicit revocation rejects late results;
natural credential expiry blocks subsequent attempts without recalling an
already dispatched result. The finite operation deadline still applies.
Retries use bounded equal jitter within the existing attempt policy; every
retry still rechecks stop, lease, budget and the original deadline.

`access::AccessLeaseSource` supports both acquisition modes. Native browsing
uses MountedRootGeneration for explicit work and FreshPerOperation only for
background calibration (D2), resolving from the original SessionAccessIntent,
never mutable current Connection settings.
The Host resolver must call `begin_reacquire_session` under its short registry
lock and await resolution outside that lock. Fresh Generations reuse the Root's
HTTP/TLS connection pool while installing new signing material and gates;
original Binding/target and transport facts must still match.
MountedRootGeneration retains the valid mount's AccessLease for gestures. The Driver exposes
`lease_acquisition()` for the existing `BrowserFreshness.lease_acquisition`
Status field. Native WP9 retains MountedRootGeneration for explicit browsing and selects
FreshPerOperation for background calibration; Status names the selected finite
operation mode. A vault lock blocks
fresh acquisition; it does not revoke already issued material. Offline tests
exercise the real AccessLease adapter with an in-memory credential store,
including access edit separately from explicit revocation. The opt-in behavior
change is also recorded in the S3 and Credential Vault guides; it does not
change independent Session/Run authority.

ListObjectsV2 always requests `encoding-type=url` and delimiter `/`. The
incremental parser uses the already selected `quick-xml` **0.39.4**, with a
bounded lexical-unit buffer and structural stack; body, element, aggregate text,
depth, collection, raw-name, metadata and token growth are checked before
application allocation. There is no response-body collect. URL decoding follows
the AWS SDK's form semantics: `+` becomes space and `%2B` becomes literal `+`,
while percent escapes retain exact bytes, including controls and non-UTF-8.
`CommonPrefixes` names retain their trailing `/`, including the raw name `/`
for an empty path segment, so batches, StartAfter and the frozen unsigned-byte
comparator agree. Size, LastModified and ETag remain optional source metadata;
ETag supplies no object identity. Invalid key encoding or names beyond the
accepted bound increment unrepresentable counts and degrade completeness.
Malformed XML, including invalid XML characters in a key, rejects the entire
200 response as `Protocol`, without publishing an empty directory.
NativeBatch reports published deltas and End reports the whole Pass total.
BrowserFailure and SettlementFacts carry cumulative omissions, including the
rejected final attempt on failure. Successful End remains authoritative, so a
retried rejected page cannot inflate published coverage. The old private
`diagnostics()` handoff is removed. Actual work still charges every attempt.
DTDs, extension entities, non-UTF-8 XML
documents and timestamps outside the frozen time representation are refused.

**WP7 parity limit:** this Driver requires an explicit `EncodingType=url`
response, including from compatible endpoints. The current Root path does not
request URL encoding. A compatible endpoint that omits the echo will therefore
fail with `Protocol` after migration. Treating that response as unencoded is
unsafe: `a+b` could mean a literal plus or an encoded space, and lowering
completeness would not prevent selecting the wrong object. Such endpoints need
an explicitly qualified decoding profile before admission; there is no implicit
fallback or qualified empty-directory result.

AWS general buckets use unsigned raw-byte ordering, bounded StartAfter windows,
and move-only native tokens bound to owner, directory, Binding, query, Pass and
policy/capability epochs. A changed scope or rejected/repeated token rebuilds the
Pass; no token becomes a UI cursor or snapshot guarantee. `IsTruncated=false`
is legal end evidence for the declared AWS general-bucket profile. An ordered
window whose upper boundary has been reached uses `BoundedResponseEnd` for that
range only. Omissions degrade either basis to `KnownTruncated`. Unqualified
compatible endpoints keep ordering and consistency Unknown and can report at
most `ServerReported`. AWS directory buckets have client `Unsupported` and
configuration `NotQualified`, distinguishing their v1 exclusion from ordinary
AWS buckets whose client/configuration are `Supported` while application
acceptance remains `NotQualified`. AWS directory buckets are refused
before credential acquisition or HTTP: their unordered listings, lack of
StartAfter and multipart-upload CommonPrefixes are not admitted as this profile.
A `--x-s3` bucket is refused as a directory bucket on AWS regional endpoints
and on custom endpoints whose host is still under `amazonaws.com`; on other
custom endpoints a similarly named bucket remains compatible/Unknown. S3 transport
facts are mapped into browser capability types inside the Driver, keeping the
discovery module independent of the browser contract.
Exact-name probes and application qualification remain separate; the Driver
does not add a body-read path.

The fake HTTP prototype separates actual attempts, native batches and UI window
consumption (B16; complete design §11). These are deterministic test observations,
**not** D8 policy values, latency targets, allocator peaks or native acceptance:

| Fixture / demand | Logical requests / actual attempts | Native batches / 50-row UI windows | Sampled parser retained capacity |
| --- | --- | --- | --- |
| 500 entries, native demand 500, one scripted 503 then success | 1 / 2 | 1 / 10; first window causes both attempts, the remaining nine reuse the batch | 90,878 bytes |
| 50 entries, native demand 25, two successful responses | 2 / 2 | 2 / 1 | 16,782 bytes |

Reproduce with `cargo test -p prisena-core --locked workspace_browser::driver::s3::tests::d8_ -- --nocapture`.
The injected transport delivers 17-byte chunks; the first fixture delivers
75,149 response-body bytes. Capacity sampling counts the parser's owned buffers,
stack, entry Vec, raw names and ETags at lexical-unit boundaries. It excludes
short-lived allocation overlap, allocator overhead and HTTP/TLS buffers; it is
not a measured allocation/RSS peak. Source-byte accounting counts delivered body
chunks, including late chunks, rather than socket/TLS/header read volume.
CR-1 applies the Slice connection budget to TCP plus TLS establishment through
reqwest's connector timeout. The browsing client explicitly receives and records
that timeout at construction; WP7 supplies the Slice `connect` policy, and
prepare refuses a client configured with a larger timeout. Each attempt keeps
its total timeout at min(ticket remaining time, `REQUEST_TIMEOUT`), so an
established connection may wait longer than `connect` for a LIST response.
Connector timeouts are EndpointUnavailable; only the Slice wall is
OperationExpired. The handshake-input ceiling and network-layer reservation are
a qualified v1 exception for S3
([ADR-0238](decisions/0238-revise-storage-browser-contract-v2.md#s3-transport-bytes-qualified-v1-exception)):
the reqwest seam does not expose socket/TLS/header bytes, which stay bounded
only by time and finite library limits, and S3 cleanup is a local close with
zero metered calls or bytes. No hard network-byte bound or application
qualification is claimed.
Local fake HTTP servers additionally exercise NativeHttp chunk delivery,
Content-Length refusal, header/body timeout mapping and keep-alive across fresh
Generations with changed signing material. A test combining real AccessLeaseSource,
S3Driver and injected HTTP proves revocation after dispatch refuses a late page.
Request, scope, omission, stop/revoke/expiry and resource tests provide Driver
design/protocol evidence for B16/B24. Live endpoint and native application
acceptance belong to WP7/WP9 and remain unclaimed.

#### Window calibration and endpoint recovery (WP9)

On the opt-in path, an activated S3 observation uses the process budget scheduler
for visible, expanded and background calibration. A retained foreground gesture
is scheduled as VisibleDirectory for automatic calibration. There is no timer
per directory and no whole-directory restart on every refresh. For AWS general
buckets the core derives a native `(after, through]` range from the current
window and its predecessor, then uses StartAfter. Raw object/prefix names share
that source ordering while their resident identities remain distinct. New
positives are inserted in the declared S3 source order. Already ordered
projections do not sort again at every publish.

Each calibration admits one logical LIST, at most three actual attempts and
one native page of at most 500 entries, independently of the 50-row default UI
window. A second bounded handoff can deliver End without another request. If
insertions or omissions prevent completing the range in that budget, only
returned observations apply: no completed-range claim or inferred whole-directory
absence follows. `lastCalibration` names only a completed scope and its actual
wall-clock display interval; scheduling/authority still use monotonic time.
This is neither a snapshot nor caught-up evidence. Compatible endpoints retain
Unknown ordering/consistency: they can refresh a bounded prefix, but cannot
automatically re-list an arbitrary later window or claim a completed key range.
An encoding echo is still required; no decoding fallback is added.

The user's forward EnumerationPass and continuation are parked during a window
calibration and restored afterwards. Published coverage continues to describe
that parked forward traversal; temporary calibration counts never replace it.
Revoke/stop/capability change restore the parked reconcile without its token,
and late calibration outcomes cannot overwrite forward coverage. If a forward
Pass has no checkpoint and requires restart (or never started), due S3 work
queues a budgeted forward restart/requalification instead of another window
refresh. Temporary endpoint failures therefore recover forward navigation
without a manual refresh. The new baseline/boundaries are prepaid
while the old baseline remains live. S3's idle token owns memory, not an I/O
permit: only after actual runner join and successful authority retirement does
the core narrow its transferred reservation to the reported memory-only owner.
The token's original payment survives until actual Drop. A later forward Slice
reserves its full envelope again under the original Pass. The Root separately
reserves one idle HTTP pool FD/socket before client construction and retains
that reservation with the source owner; the browser client caps idle connections
at one. Removing checkpoint I/O credit does not remove the pool's payment. Local/other stream
continuations retain their existing reservation rules. This avoids all Root
slots being occupied indefinitely by idle S3 checkpoints.

`EndpointHealth` shares only paid, credential-free failure state for one native
Connection Revision across its mounts/Windows. Its pure metadata has a
process-level reservation until the last Driver drops, independent of the
first Root's retirement. It never shares transport or
credentials. Three consecutive endpoint/throttle failures open the circuit;
after the bounded delay one finite probe is admitted. Other Connections can
continue, and successful HTTP/parser/completion admission clears the circuit.
429/503 respect valid Retry-After delay seconds or HTTP dates up to the backoff
cap, combined with existing equal jitter. If the wait cannot fit the frozen
Slice, the operation ends and the endpoint not-before fence remains. An
oversized fixed/chunked 429/503 body is bounded/dropped without erasing its
throttle classification or Retry-After. A refusal at the second dispatch gate
consumes its unused ticket with zero network cost; it does not increment
EndpointHealth, retry or double backoff. Stop can
interrupt a retry timer, without dropping an unfinished HTTP/acquisition future.
Every attempted request and delivered body chunk, including refused/late work,
remains chargeable; the S3 transport-byte exception above is unchanged.

D2 covers background calibration only: it uses fresh original-Binding
acquisition with no native prompt. Expansion, explicit paging/refresh and Open
retain WP7's valid mounted Generation/existing source path until it is invalid;
a new Root/rebind acquisition is separately admitted as foreground work. Vault lock pauses later acquisition as CredentialUnavailable, while
issued operations retain the original S3 completion rule. A native vault-change
hint rereads vault state and wakes credential-paused S3 interests after unlock,
subject to the original shared quota. Without a hint, bounded retry remains
possible. PermissionDenied uses the independent 300-second recheck; temporary
endpoint/throttle errors use bounded backoff. Unauthorized does not automatically
retry: without a credential change/explicit action the browser cannot discover
that authentication has recovered. Edit/rebind and revoke remain independent
fences; neither vault lock nor natural expiry retroactively revokes a dispatch.

#### S3 D8 values and test-environment measurement

All following operational values are **adopted under the owner's delegated authorization (2026-10-31), revisable by measurement**
(“已按 owner 授权委托采纳（2026-10-31），可由测量修正”). The effective S3 conversion lives in `driver/s3/refresh.rs`,
not shared BrowserPolicy fields. One LIST / three attempts / 500 native entries
uses the existing WP5 page/attempt baseline; two handoffs permit Batch + End.
The visible/expanded/background cadence floors are 30/60/120 seconds, derived
from the existing four acquisitions per Binding per 60 seconds. Cadence alone
does not reserve credit: the scheduler enforces background use at most
`credential_acquisitions_per_binding - 1` (three with the adopted value), reserving
one for foreground acquisition/rebinding. A healthy mounted gesture needs no
new acquisition. Failed preparation with zero actual authentications refunds
only its original minute/rate interval. Quota waiters wake on available credit
and retain their queue age, so a repeated early window cannot starve later
leases/classes. The quota remains shared across interests, Roots and Windows;
these intervals are not per-window freshness guarantees. The circuit
threshold reuses the three-attempt baseline; equal-jitter probe backoff starts
at 2.5–5 seconds (the common 5-second calibration baseline) and grows to the
existing 60-second cap. Retry-After shares that cap. Health records use the
existing 256-directory capacity; Retry-After parsing accepts at most 128 header
bytes (the existing reference-size envelope), independently of unmetered HTTP
header transport. One idle pool connection with one Root FD/socket reservation
uses WP5's single-connection keep-alive baseline; active operations retain their
separate envelopes.
No new dependency, handshake allowance or HDFS value changes.

The following **test-environment measurements** (2026-10-31), on macOS arm64
with the Rust debug profile and a loopback fake S3 service, use the real core,
NativeHttp and parser with a synthetic AWS-general declaration. Setup retains
one forward checkpoint per 50-row window; native pages are 500 entries. Each
quota turn advances the injected clock by 120 seconds. After the first turn,
ten UI advances cross the cached page boundary and require one explicit LIST,
without a fresh acquisition. No throttle is scripted. A fair sweep means each
interested lease completed at least one calibration; early windows may be
revisited while later ones get their first turn.

| Keys | Windows | First-turn background LISTs | Fair-sweep background LISTs | Quota turns | Explicit Next LISTs |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 1 / 2 / 4 / 6 / 8 | 1 / 2 / 3 / 3 / 3 | 1 / 2 / 6 / 6 / 9 | 1 / 1 / 2 / 2 / 3 | 1 each |
| 50,000 | 1 / 2 / 4 / 6 / 8 | 1 / 2 / 3 / 3 / 3 | 1 / 2 / 6 / 6 / 9 | 1 / 1 / 2 / 2 / 3 | 1 each |

Measured whole-scenario durations (including cached paging and the explicit
LIST) were 125.791/136.746/204.884/214.020/272.775 ms for 1,000 keys and
125.634/139.802/206.221/211.591/273.213 ms for 50,000. The shared quota clamps a
single turn to three background acquisitions; the complete sweep scales with
windows and remains independent of directory size in this fixture. These are
injected-quota-turn measurements, not a wall-clock polling or latency SLA.

Reproduce with `cargo test -p prisena-core --locked wp9_measure_window_refresh -- --ignored --nocapture`.
These are request-scaling measurements, not allocator/RSS peaks, real-provider
qualification or native application acceptance. Loopback tests separately cover
B11/B15/B16/B24, four idle checkpoints, permission/authentication recovery,
chunked oversized input, Retry-After and revocation during a retry wait. Owner
native steps remain pending in [Local acceptance](LOCAL_ACCEPTANCE.md#storage-browser-wp9--s3-owner-smoke-pending).

WP9 also repairs a WP7 application issue: a valid AWS-general End previously
became Protocol when application qualification was NotQualified. The core now
validates the original profile/scope/end first, then reports ServerReported
membership until application acceptance; it does not promote Qualified.

The shared pre-launch reservation-deadline branch affects every source: it
returns any unstarted continuation rather than poisoning its Pass, reports
OperationExpired and calls schedule_next. Budgeted sources retry a new Slice
after the recovery delay; the expired Slice is never renewed. ManualOnly
sources keep the checkpoint but still require a new explicit gesture. These
non-S3 behaviors have separate Local-declaration core tests. An unstarted work
owner remains retained through asynchronous preparation and is consumed only
by begin; preparation refusal cannot silently drop it.

### HDFS

This section records earlier controlled-cluster implementation checkpoints.
Current HDFS discovery uses Storage Access.
[HDFS Connections](HDFS_CONNECTIONS.md#check-and-browse-hdfs)

WP-H1 supplies the native `NamespaceDriver`; HD-5 adds its production
`NativeRuntime`/`NativeNameNode`. HD-6 connects them through
`workspace_browser/application/hdfs_source.rs`, an HDFS `BrowserRootSource`,
and the opt-in native Mounted Root Check/Open Root commands. The Root holds
configuration and accounting only; native browsing qualification remains open.
Host names still return `DnsNotImplemented` before vault IO (HD-9); only the
configured numeric KDC/NN endpoints can be used. No Host DN or file-source
storage dependency is added (ADR-0245 decision 17).

The Tauri registry uses an async mutex. HD-6 therefore retains only a read-only
original-Binding budget view synchronously; the paid `HdfsDiscoveryBegin`
future awaits that mutex within the original deadline. Its `begin_native`
checks the current Connection Revision, Binding, typed Mount scope and native
Window/Root epoch before any vault read. Lock contention is a bounded wait,
not a fabricated authority failure. The scheduler queries the Host budget and
debits only ordinary request rate, with `authentication=false`.

ADR-0250 gives only the NN constructor a fixed 1 MiB application receive
plaintext profile, advertised as 1,048,648 protected-token bytes. Application
frames and decoded/scratch owners retain 2 MiB and 3 MiB original Kerberos/Job
payments; all total budgets, handshake/send caps, DN's default profile and
cryptographic checks stay unchanged. Frame-bound refusals retain the protocol
input limit reason. The NN source guide owns exact geometry and source gates;
Host/Reader quote recomputation and contract BUILD_ID include the changed source.


Open Root and Root Check capture their original paid Mount scope in the same
registry critical section as the initial configuration snapshot, before native
vault unlock. The unlock future retains that opaque capture; completion checks
the same owner, and the Core checker receives it explicitly. It never mints a
new scope after the wait. A path edit, including A→B→A during unlock, therefore
refuses before HDFS keytab acquisition or KDC/NN activity. Open Root transfers
the original capture into its seed and binds the actual Root ID later.

Native Mount scope owners distinguish A→B→A from an unchanged path. The existing
1024-Mount ceiling bounds a process-paid fixed slot table; each owner, key and
typed path is paid by its original Root account. Mutations synchronously
invalidate affected owners and wake in-flight control; indeterminate commits
invalidate conservatively, while confirmed precommit failures and successful
presentation-only edits preserve the scope. The last external alias removes
its slot before releasing its original payment. No weak allocation or unbounded
history remains.

An accepted native Open Root carries a typed, paid activation seed through
`PreparedWorkspaceRoot`; presentation text is never its authority. The seed is
bound to the actual Root ID/generation. An accepted native Gesture or the first
matching Open Root observation issues a private activation continuation tied to
Window, Root generation, Mount epoch, Connection Revision/Binding and the exact
scope owner. Document replacement retires its old leases and work, then may use
that same original continuation once in the new document. It preserves the
Root account and Mount epoch but acquires fresh credentials and a fresh native
operation nonce. Saved configuration and mere Engine existence cannot issue a
continuation. Edit/rebind/revoke/removal clears it; scope equality alone cannot
restore a fenced owner.

`HdfsMountedRootCheckResponse` contains only request/Mount/Revision echoes,
literal path, observation/elapsed/retry times and a typed result. Success means
one location-free `getFileInfo` plus the first `getListing` batch, at most 4096
statuses, with `ServerReported` basis and the reported remaining count. A native
observer keeps distinct `NotDirectory`, `NotFound`, `UnresolvedPath`/direct
symlink and permission failures before generic Browser projection. The check
uses the ordinary Driver launch/settlement path, stops after its first batch,
drains and revalidates current scope before publication. Its DTO/string payment
survives Tauri serialization. It grants no directory traversal or file authority.
The sidebar separately fences historical proof on actual Connection registry
change events. Each result records the registry revision seen before its Check;
newer mutation events retire it even if refreshes coalesce past A→B→A. Delayed
older events preserve newer Checks, and appearance-only settings refreshes do
not invalidate them. This presentation barrier grants no native authority.

HDFS uses one Driver per Root. The Root fixes owner, mount and Binding; each
operation routes through its core-issued DirectoryBinding locator within that
Root, with its own frozen directory, capability/policy epoch and StopHandle.
Directory scheduling state is separately bounded and paid in the original
Root account through its last operation alias, independently of the first
visiting Slice. Its shared owner destroys Arc/mutex backing before payment
retires. Opening a directory checks its expected fileId: a changed or missing
required identity reports IdentityChanged/IdentityUnverifiable and refuses
listing. The Driver reserves an aggregate child-account channel before starting
the Slice, then charges fresh credential preparation and all subsequent work to
the original deadline. Its policy clamps to the existing 15 s, 64 batches,
192 physical attempts and 64 MiB stream-byte ceilings; connect uses 5 s from
actual connect dispatch. Every NN dispatch/completion uses the registered
authority ticket and the earlier operation/Generation deadline. Late output
is refused without refunding work. Retirement retains unresolved owners and
delivered projections' payments; it makes no remote cancellation claim.

`LeafListing` uses `prisena-hdfs-nn::ListingBatch::into_pages`, its 500-entry
public pages and consuming `ServerCursor`; the Driver neither decodes NN
protobuf nor reconstructs markers. A retained batch can supply smaller demands
without another request. Java signed-byte order applies within and across
batches. SourceTraits declares `RestartOnly`/`ForwardOnly`, `ServerReported`
evidence and `NotQualified` interval re-listing. This is the current HDFS
contract; the complete design's §§6.1/8.1 cross-operation assumptions await
HDFS owner revision. No cursor escapes a Slice. Only exhausted traversal
request/batch, entry or source-byte ceilings, or a wall deadline with actually
observed server remaining entries, limit ordinary restarts. Generation expiry,
UI backpressure, funding and projection-capacity failures do not establish an
unreachable directory: explicit retry can acquire fresh same-Revision
authorization. Limited-scope requalification can start over, and any legally
completed traversal clears the limit, including an already-admitted ordinary
operation. After delivering the retained public pages, a continuation whose
next batch (the smaller of the reported remainder and the last batch, since
the NameNode returns min(remaining, dfs.ls.limit)) would pass the Slice's
visible-entry ceiling is refused with `Entries`, retaining that coverage limit.
This avoids prefix rescans when the 5000-entry ceiling is not divisible by the
server's batch size while still listing 5000 entries at the default 1000-entry
batch; exactly 5000 remains completable. If the directory grows between
batches, the leaf's typed `VisibleEntries` limit identifies that ceiling;
inspected statuses stay charged even when the batch cannot be retained.
Remaining counts remain ServerReported evidence, not qualified absence or
snapshot evidence.
No single-name/marker probe, disk index or persisted discovery reference is
implemented.

The locations prohibition is structural: `NameNode` exposes only open/list/
retire, and the leaf fixes `getListing(needLocation=false)` and uses
location-free `getFileInfo` for its initial kind check (ADR-0245 D-H3).
HD-5 calls those exact leaf methods; a mock's constant flag does not prove
actual RPC behavior. The ignored HD-8 mixed-directory test is the coordinator's
protocol-library check; it is not application acceptance. Its `NotDirectory` result means replacement; null/missing means
absence. All special directory observations have `Unknown` completeness basis
and never establish an empty directory. `InvalidScope`/`InvalidBinding` refuse
the operation's scope, without marking the whole Binding revoked.

HD-4 separates the leaf's fixed failure reasons (ADR-0245 D-H4, B-HD8/B26).
A validated singleton empty-name file status from getListing, with no remaining
entries, is `NotDirectory`, just like the direct getFileInfo file result, and
yields `ReplacedByNonDirectory`. Contradictory file listings remain `Protocol`.
RPC UnresolvedPath/UnresolvedLink share `UnresolvedPath`; direct unsupported
kinds retain `UnsupportedEntry(kind)` and yield `RefusedPath`. Invalid child
names (empty non-file, slash/control/dot/dotdot) are `InvalidChildName` and map
to `Protocol`. Missing status stays `NotFound`. Listed unsupported kinds,
including reserved children, remain typed entries. Direct reserved paths are
refused before RPC by HdfsAbsolutePath; a nonempty direct status name remains
`Protocol`.

`Limit(reason)` preserves inspected/visible-entry counts (`Entries`), batches
and connection calls (`Requests`), connection stream/logical allowances
(`Bytes`), and retained quotes or connection resources (`ResourceCapacity`).
`Funding` also maps to `ResourceCapacity`. Per-response status counts,
frames/protobuf/private-record bounds and child name/path length or depth
bounds map to `ProtocolInput`; the frozen Browser contract has no separate
length/depth axis. These do not establish a traversal coverage limit. The
Driver never reclassifies a typed leaf reason from unrelated counters;
`NnError::Traversal` still carries independently verified caller limits.
All errors contain fixed categories without peer text, paths or identities;
the existing ceilings are unchanged.

Child entries retain nonzero fileId; the core copies it into
DirectoryBinding.expected_identity and owns every child epoch. The Driver's
pure identity finding never mutates an epoch. Replacement by a
file returns `ReplacedByNonDirectory`; unsupported/unknown targets return
`RefusedPath`. WP2/WP-H2 must retire that binding and its descendants/cursors
under the sole committer, not retain a directory identity for the replacement.
A zero/missing fileId on a directory supplies no identity-change proof.

HD-5 constructs one `begin_root` account per native Runtime/Root generation and
one `begin_discovery_operation` per Slice, after reserving an NN channel.
The aggregate's shared reservation adapter covers ordinary `begin_nn` callers
as well: background holds at most one channel across Windows, cannot take the
last free channel, and queued Activation/preparation/Reader work has priority
over foreground browsing, which has priority over background. Check takes its
Binding preparation hold before queuing at Priority, in the same order as
browsing; neither performs vault/KDC work before its channel reservation.
Reader escrow channels participate in the same
effective occupied count; they cannot hide behind a second four-channel cap.
An immediately available channel needs no queued-operation slot. The bounded
pre-Slice wait is cancelable and has the request's separate reservation deadline;
it does not consume or renew the later Slice wall clock. Root controls, request
copies, projections, the actor future/selected boxed Tokio Cell and the fixed
mailbox have original payments. Projected data can retain its original account
after NN retirement without retaining the channel. The NativeAccount monitor
reports only external projections; AccountHold reports only an untransferred
reservation. Their own control/payment bytes never keep a Scheduler owner alive.
Projection Drop decreases the monitor, so observation and quarantine owners can
reach zero and be collected without manually dropping the account.

The production Runtime queries only HD-1's `hdfs_kdc_budget` snapshots. The
private shared Check/discovery acquisition path alone debits and records the
Binding budget, after the native vault hold and NN-only AS/TGS preparation.
`AuthPaused` refuses browsing before a vault read. A bounded native preparation
hold closes the gap before private debit: it synchronizes acquisition but
spends no window attempt and contains no credential. Before a recorded success,
later Slices and accepted Checks wait before vault IO and channel reservation.
Full preparation slots use the same bounded wait. Read-only notifications wake
waiters when a hold becomes an acquisition and on settlement or cancellation;
success and AuthPaused are observed without an extra KDC request. Canceled
Checks release their preparation hold before awaiting a late vault producer,
while the producer's actual payment remains live;
`retry_at` remains the fallback for an unknown dispatched KDC outcome. Each
wait uses its own reservation deadline and reports Deadline when it expires,
while exhausted acquisition windows remain Authorization. Registry authority
and the private debit recheck every actual acquisition. One frozen Tick/Instant
start supplies the account, Driver Slice and NN attempt deadlines. `max_calls`, NN stream and
physical assignments are clamped to the original Slice's remaining allowance;
actual KDC/NN callbacks provide socket-byte costs, including errors and late work.

A genuine foreground explicit HDFS Refresh may reconsider its retained
Unauthorized issue only with the attached original Host budget matching the
lease's Connection/Revision/Binding. The queued operation rereads that budget,
and NativeRuntime still reserves/acquires under the original native gates:
AuthPaused refuses before vault/KDC work until a successful same-Binding Check.
Check alone does not restart the paused view; its first explicit Refresh retains
the original lease and activation. Vault unlock, unrelated Binding success and
a synthetic Driver without that native budget cannot recover Host AuthPaused.
Cached Revoked/TrustChanged issues receive no exception. HDFS remains manual;
this repair adds no automatic calibration or retry policy. The
[manual recovery regression record](research/hdfs-manual-first-refresh-fix-20261105.md)
separates test evidence from the new artifact's pending native smoke.

Each actor owns configuration, Control and Funding and constructs its borrowed
`NnClient` internally. Its one-slot typed command/reply exchange moves original
Directory/ServerCursor/LeafListing owners, never raw markers. A fresh native
scope nonce on every acquisition prevents cross-Slice cursor reuse, while the
Root generation stays frozen. Stop wakes the same acquisition/NN Control.
Local close sends no protocol traffic. A typed directory refusal closes NN
transport immediately but keeps projection admission until finish, so the
Driver can still pay its terminal directory observation. Retirement joins within its cleanup
allowance or returns the actual unfinished owner/payment to quarantine. The
single-use reservation releases on confirmed local client close, independently
of join/reap. An actor stopped before NN construction releases its unused
reservation before draining a late vault producer, including at its operation
deadline. Unjoined work reports actual NN socket/FD claims and stays paid. A fixed
32-slot process table (the existing queue ceiling) also retains the sole join
handle if a caller drops its future or idle Grant; it is reaped by later Runtime
queries/reservations or a retained owner's liveness check. No cleanup task is
detached and timeout never reports release. HD-6 keeps the closed
`HdfsHostRuntime` continuously driven through
`shutdown_discovery_until(deadline)` before runtime teardown; successive bounded
cleanup waits retain supervision and original payments until actual join. Tokio scheduler/timer/I/O-driver backing,
allocator overhead and last runtime-waker residence remain the ADR-0245 D-H2
residual, not an RSS, secret-erasure or native-allocation bound. The process
Check task and fixed tables remain process-paid; per-Slice actor payments retire
at confirmed join and actual owned-handle destruction.

HD-5 selects CR-4's `HdfsGrant::reject` policy for every Ready grant. Explicit
rejection, arithmetic refusal and begin refusal close the native NN locally
and return its actual Closing owner plus original reservations to the Core.
The one handoff Box is prepaid before acquisition with the original account's
control payment, never a projection payment. It remains visible in Scheduler
quarantine until actual join; its own control storage cannot keep its report
nonzero. Synchronous close returns no retained work. Successful begin releases
the unused rejection quote after its own admission/payment succeeds. This also
covers stop/expiry discovered immediately after acquisition. Raw Drop remains
only the native stop/table fallback and publishes no Scheduler settlement;
ordinary Core paths must explicitly reject or drive begin/finish.

HDFS remains `ExplicitAndManualOnly`; HD-5 refuses automatic browsing. HD-7 owns
the provisional `driver/hdfs/policy.rs` automatic interval correction and native
calibration. The old constant-space automatic count/cadence and jittered
backoff remain synthetic WP-H1 policy, not the production acquisition budget.
Native NN TrustChanged/WrongCredential/Revoked and reachability failures stop
that Slice with their exact category; they do not mutate the KDC Binding pause
or the old synthetic backoff. D-H5's authentication pause is driven only by the
private KDC outcome, and D3 admits no automatic retry. Native operation paths
therefore skip synthetic failed/succeeded state and entropy sampling. NN
permission refusal still retains its separate directory pause.
CR-1 still requires **explicit = ForegroundDirect** to come only from an
authorized native gesture; a renderer interest is no authority. NN permission
refusal retains the existing per-directory pause and explicit retry behavior.
A successful complete traversal clears that permission pause only if no newer
refusal occurred since its source request. In the synthetic policy only, Binding
recovery freezes its failure epoch; a native NN success never clears the Host's
KDC failure state. No automatic timer is enabled; native acceptance and HD-7 calibration remain
separate.

The mock tests cover B25/B26/B27/B28/B30, including charged retained remainders,
foreground contention, expiry/no new dispatch and no successful End on late
results. They provide design-correctness evidence and the inputs for a Partial
projection. The optional leaf-source fixture is ignored in ordinary test runs.
Its explicit invocation uses Cargo's public `compiler-artifact` JSON plus
`metadata` resolve graph to locate the selected dependency artifacts; it neither
reads `.fingerprint` nor guesses hashed filenames. It compiles unchanged leaf
sources and the same `leaf_pages.rs` adapter in disposable checkout-local output,
then constructs synthetic responses through the real preflight/materializer.
It exercises 4096-entry paging, one-use cursors, payment retirement and
locations-field refusal. The leaf now provides optional `test-support`
constructors for paid directories and first/continued batches from bounded
synthetic responses. They reuse the real parser, materializer, claims and
opaque one-use cursors, with no socket or credential. Leaf unit tests cover
their paging, original traversal counts/deadline and owner release. Migrating
the ignored adapter fixture to this feature remains separate; neither kind
of synthetic test supplies native qualification.
Run the optional component fixture from the repository root:

```sh
cargo build -p prisena-hdfs-nn --lib --locked --message-format=json > target/wph1-leaf-artifacts.jsonl
cargo metadata --locked --format-version=1 > target/wph1-leaf-metadata.json
PRISENA_HDFS_LEAF_ARTIFACTS="$PWD/target/wph1-leaf-artifacts.jsonl" \
PRISENA_HDFS_LEAF_METADATA="$PWD/target/wph1-leaf-metadata.json" \
cargo test -p prisena-core --locked workspace_browser::driver::hdfs::tests::leaf_fixture::leaf_listing_uses_real_synthetic_batches_and_paid_cursors -- --ignored
```

These are separate protocol-component checks, not a live authenticated
transport. Actual WP2-to-wire Partial
projection, Hadoop interoperability, NN audit/atime, no-DN native execution and
performance acceptance remain unverified here.

### SFTP

WP10b ([ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md),
[SFTP Connections](SFTP_CONNECTIONS.md)) wires the crate-private Driver on the
opt-in path only (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending.
Without explicit protocol opt-in, the owner-accepted refusal (2026-10-31,
#912) remains: SFTP rows stay read-only; every mutation touching an SFTP Connection or Mount
(`ConnectionMutationRequest::touches_sftp`) and every SFTP command refuse as
`unsupportedConnectionProtocol` through the pure gate
`connection_runtime::sftp_gate(enabled, targets_sftp)`, and opening an SFTP
Mount refuses as `{"code":"unsupportedProtocol","subject":"sftp"}`.

- **Root.** `open_mounted_root` binds `RootBinding::BrowserRemote` (summary kind
  `remoteDirectory`, transport `sshPinnedHostKey`): registry facts only, no
  client, lease or secret. `BrowserRootSource::Sftp` carries recognition
  declarations; this handoff grants no independent source authority.
- **Source.** `application/sftp_source.rs` installs one `StorageBrowser` over
  `SftpDriver<ApplicationSftpSource, RusshTransport>` per Root
  (`FreshPerOperation`, `BudgetedWhileActivated`). `ApplicationSftpSource`
  implements `SftpBindingSource`: `acquire` first runs the MountCheck (live
  Revision, Mount scope and trust epoch; a change fences the Root into
  Rebinding), then `BrowserMountAccess::acquire_sftp`, which reserves under the
  registry lock (`begin_sftp_acquisition`: exact Connection, Revision, Binding,
  epoch, and no current unresolved observation) and reads the PSSH envelope
  outside it, never prompting. `report_host_key` records natively in
  `sftp_host_key::SftpHostKeyObservations` (bounded, unpersisted, opaque
  references): one observation per Connection's current Binding, synchronized
  with the registry after every commit, import and reset; reviews (Changed,
  CertificateRefused) stay until confirmed or dismissed; stale reports change
  nothing; capacity evicts only first contacts, and a store full of reviews
  makes `begin_sftp_acquisition` refuse (`ObservationCapacity` → Limit). The
  last match is kept per (Connection, trust epoch) with a per-Connection
  throttled hint. The change hint is emitted on the async runtime, never on
  the reporting thread. The registry listener passes each Connection's trust
  epoch to `registry_configuration`; a new epoch is a configuration change
  (D4).
- **Budget.** `policy::sftp` holds calibration floors (visible 60 s, expanded
  300 s, other 600 s; D8 values) and the owner-accepted (2026-10-31, #912)
  exponential recovery `sftp_recovery_interval`: min(floor × 2^(n−1),
  max(floor, 30 min)) after n consecutive failures
  (`Lease::recovery_interval`), reset on success. The one-attempt foreground
  reserve and the Mounted Root Check's 20 s / one-batch cap are D8 values
  (adopted 2026-10-31, revisable by measurement).
  `Scheduler::admit_sftp_operation` debits only the request rate at launch;
  `Authority::admit_request` debits each connection attempt at the Driver's
  Authenticate admission, before DNS/TCP/handshake, through
  `Scheduler::admit_sftp_login`, whose non-foreground cap leaves the reserve:
  4 connection attempts per Connection per minute (owner-accepted), first
  contact, key change and failure included.
- **Check.** `check_sftp_mounted_root` runs one Driver operation through the
  core's `Launch`, `Authority`, reservation and `Reaper` outside any Window:
  a `PathResolvable` LSTAT of the mount path in its parent, or one
  OPENDIR/READDIR batch for `/`. An LSTAT/OPENDIR refusal STATUS
  (UnknownCause/PermissionDenied) is `indeterminate`; connection-phase
  failures and a refused admission are `refused`.
- **Commands.** `confirm_sftp_host_key` (native sheet with observed facts
  first and renderer-supplied name and user after them, escaped; frozen facts;
  OCC commit with epoch + 1), `clear_sftp_host_key_observation` (no trust;
  fences the Connection's Roots), `check_sftp_mounted_root` (its reply echoes
  the Mount's `absolutePath`); SFTP mutations reuse `apply_connection_mutation`
  with the native SFTP credential sheet. The frontend reads SFTP from the
  `sshPinnedHostKey` transport; recognition uses declaration hints only.
- **Open.** An SFTP Root reports `fileOpen` `copy` (512 MiB). Browser Open of
  one of its files is the explicit captured copy of
  [Captured copies](#captured-copies-wp12) (WP12, ADR-0242): only
  `CurrentNameBinding` on a regular file, never a directory, a direct read or
  live remote ranges. The Explorer offers **Open Copy** only on rows a
  `capturedCopy` plugin declares (Parquet alone).

Driver behavior, from WP10a: D6 route B
([ADR-0237](decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)):
russh 0.65.0 with only `ring` (defaults, `rsa`, compression and aws-lc off)
carries Prisena's bounded SFTP v3 browse codec (INIT, OPENDIR, READDIR, CLOSE,
LSTAT, REALPATH). Browsing never opens a file; the bounded OPEN, READ, FSTAT
and DATA codecs that WP12b added serve only the separate capture transport
([Capture kernel and transports](#capture-kernel-and-transports)).
`prepare` reserves a connection permit
and admits the Binding's vault-static material without I/O: Ed25519/ECDSA
OpenSSH keys (optional passphrase, bcrypt-pbkdf at most 128 rounds) or a
password; RSA, DSA, security-key and certificate keys are refused before any
connection. `next` opens one SSH connection per operation with explicit
algorithm lists, decides the host key against the Binding's pin (first contact
and change stop as TrustChanged and are reported for explicit confirmation),
decrypts a key on a task that stays paid until it ends, authenticates, and
browses on one channel. Replies are attributed by request id and local handle
incarnation and delivered in request order. Read-ahead is a window of request
sequence numbers: an overtaking reply frees no slot, and out-of-order replies,
decoded entries and delivered batches count against the Slice's retained bytes,
and each outstanding request reserves what its reply holds once it has arrived;
a reply is decoded only after its decoded size is measured and fits. An EOF ends
a pass only after every
earlier reply (B06) and is ServerReported, never Qualified (B21). LSTAT probes
are PathResolvable; NO_SUCH_FILE is an ambiguous Indeterminate, never absence
(B22). The SSH stream never reads past its input allowance (the Slice's handshake input limit during its connection budget,
then outstanding reply reservations plus 64 KiB of control traffic within the
Slice's source bytes); more ends the connection as ProtocolInput. A request's fixed cost is charged when it is sent. A READDIR reply split into
several batches keeps its original ticket: every cut passes the non-consuming
delivery fence and the final cut consumes completion. Probe results retain
paid owners; a finish with retained values reports TransferredToObservation. `finish` collects every reply, CLOSEs and
awaits STATUS, retires the channel EOF-first, disconnects and joins the
operation's tasks, each step under its cleanup ticket's deadline (no message
after it), calls and bytes within the Slice's cleanup allowance; the stream holds
cleanup's reads and writes together, russh's automatic replies included, to that
allowance, and is paused while no ticket is live (from the start of `finish` and
between tickets). Short of allowance, or once a bound has ended it, the
connection ends locally with nothing more sent, and work that has not exited
stays paid with the connection permit. The permit remains in one shared owner:
each unfinished work holds an exit share, and `OperationRemainder` retains one
fixed report independently of per-watch task/socket counters. The report never
moves between watches, so concurrent exits cannot omit or double-count it.
The last exit share destroys the actual owner under the report's lock before
the report becomes zero; dropping the report early does not release live work.
These reservation destructors release only local payments and permits.
No continuation crosses a Slice
(RestartOnly). Limits are prototype values pending D8. Evidence, the russh
issue list and the harness: [WP10a verification](research/storage-browser-sftp-driver-verification-20261029.md).

### FTP

WP11b ([ADR-0241](decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md),
[FTPS Connections](FTPS_CONNECTIONS.md)) wires the WP11a Driver on the opt-in
path only (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending. The
Local/S3 default keeps FTPS disabled. Following the SFTP rule the owner accepted
on 2026-10-31 (#912), FTPS rows stay read-only without protocol opt-in: every mutation touching an
FTPS Connection or Mount (`ConnectionMutationRequest::touches_ftps`) and every
FTPS command refuse as `unsupportedConnectionProtocol` through the pure gate
`connection_runtime::ftps_gate(enabled, targets_ftps)`, and opening an FTPS
Mount refuses through `remote_roots::ftps_open_gate` as
`{"code":"unsupportedProtocol","subject":"ftps"}`.

- **Root.** `open_mounted_root` binds `RootBinding::BrowserRemote` (summary kind
  `remoteDirectory`, transport `ftpsPinnedCertificate`): registry facts only,
  no client, lease or secret. `browser_source` returns
  `BrowserRootSource::Ftps` for that transport; the core's per-operation Root
  field (`remote_root`, shared with SFTP) keeps its locator through rebinding
  and routes Browser Open to the captured-copy branch
  ([Captured copies](#captured-copies-wp12)).
- **Source.** `application/ftps_source.rs` installs one `StorageBrowser` over
  `FtpDriver<ApplicationFtpsSource>` per Root (`FreshPerOperation`,
  `BudgetedWhileActivated`, at most two concurrent operations per Binding, a
  D8 value). The Driver is built per Binding with the pin of its trust
  epoch (`FtpsTrust::PinnedLeafSha256`) or, before one exists,
  `FtpsTrust::Unpinned`, which refuses every control certificate as
  TrustChanged. A pinned operation calls `ApplicationFtpsSource::acquire`: the
  MountCheck (live Revision, Mount scope, trust epoch and pin), then
  `BrowserMountAccess::acquire_ftps`, which reserves under the registry lock
  (`begin_ftps_acquisition`: exact Connection, Revision, Binding, epoch, no
  current unresolved observation, store capacity) and reads the PFTP envelope
  outside it, never prompting; the returned pin must equal the Driver's. An
  unpinned operation calls `admit_first_contact` instead
  (`BrowserMountAccess::admit_ftps_first_contact` →
  `ConnectionAuthority::admit_ftps_first_contact`: the same checks, a pin
  must not exist, no vault access), so a locked vault or a missing password
  never hides a first contact. `ApplicationFtpsReporter` (a
  `FtpsCertificateReporter`) records each control decision in
  `ftps_certificate::FtpsCertificateObservations` with the SFTP store's rules
  (one current-Binding observation per Connection, changed certificates stay
  until resolved, stale reports change nothing, capacity evicts only first
  contacts, throttled match hint emitted on the async runtime). Certificate
  facts come from the Driver's bounded, display-only DER reader
  (`driver/ftp/certificate.rs`), which emits one safe text form (printable
  ASCII, single interior spaces, `\u{…}` and RFC 4514 escapes) that the trust
  record's admission requires. The registry listener passes the certificate
  trust epoch to `registry_configuration`; a new epoch is a configuration
  change (D4).
- **Budget.** `policy::ftps` holds calibration floors (visible 60 s, expanded
  300 s, other 600 s; D8 values) and the SFTP recovery rule the owner
  accepted on 2026-10-31, `ftps_recovery_interval`: min(floor × 2^(n−1),
  max(floor, 30 min)). `Scheduler::admit_ftps_operation` debits only the
  request rate at launch; `Authority::admit_request` debits each connection
  attempt at the Driver's Authenticate admission (before DNS, TCP and TLS)
  through `Scheduler::admit_ftps_attempt`, which leaves the one-attempt
  foreground reserve (D8 value) to explicit work: 4 connection attempts per
  Connection per minute, first contact, certificate change and failure
  included. SFTP and FTPS share the scheduler's internal fresh-connection
  admission with their own reserves.
- **Check.** `check_ftps_mounted_root` runs one operation of its own Driver
  (`mlst_root_probe`, reply lines bounded like MLSD lines) through the core's
  `Launch`, `Authority`, reservation and `Reaper` outside any Window: `MLST`
  of the Mount path (`RootProbe`), then for a directory one MLSD, cut after
  one native batch plus a look-ahead name (`ftps_root_check_limits`: 20 s,
  500 + 1 names, two batch steps; D8 values). `classify_root_check` reads
  the steps plus the Driver's last sanitized failure (`FtpDriver::last_failure`)
  and probe: an End is `directory` by `completed_basis()`, omissions included
  (`serverReported`/`knownTruncated`, with `omittedNames` and
  `serverTruncated`); the check's own `Limit(Entries|Requests|Bytes)` after a
  batch is `firstBatchOnly`; a failure while listing is `interrupted`; MLST
  naming another type is `notDirectory` with its entry kind; 550/530 are
  `indeterminate`; a qualification reason is `notQualified` with the Driver's
  `FtpQualificationFinding`; everything else is `refused` with a closed
  `FtpsCheckRefusalCause` (the source's acquisition refusal, the Driver
  detail, then the code; a `Requests` limit is the attempt budget only when
  `Scheduler::fresh_connection_attempts_exhausted`).
- **Commands.** `confirm_ftps_certificate` (native sheet: server, TLS mode and
  fingerprints first, then the certificate's own fields, then the escaped
  Connection name and user; wrapped values hang at column 17 through
  `macos_trust_sheet`, shared with the SFTP host-key sheet, whose zero-size
  Escape button clicks Cancel; frozen facts; OCC commit with epoch + 1),
  `clear_ftps_certificate_observation` (no trust; fences the Connection's
  Roots), `check_ftps_mounted_root` (its reply echoes the Mount's
  `absolutePath`); FTPS mutations reuse `apply_connection_mutation` with the
  native FTPS password sheet. The frontend reads FTPS from the
  `ftpsPinnedCertificate` transport.
- **Open.** As for SFTP: an FTPS Root reports `fileOpen` `copy` (512 MiB),
  and its file rows offer **Open Copy** through the captured-copy branch
  ([Captured copies](#captured-copies-wp12)); FTPS has no live remote read
  (NotQualified, ADR-0242).

Driver behavior, from WP11a ([ADR-0236](decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md)),
with WP11b's trust seam: a hand-written client on the Host's existing tokio,
tokio-rustls and rustls (ring) identities, with no FTP library. Browsing
never retrieves a file: the `TYPE I`, `SIZE` and `RETR` commands WP12c added
serve only the capture transport
([Capture kernel and transports](#capture-kernel-and-transports)).

- **Connections.** One Driver serves one FTPS endpoint, trust decision
  (explicit roots with the configured name, a SHA-256 leaf pin, or the
  unpinned first-contact mode) and original Binding. In the leaf modes each
  operation builds its own `LeafVerifier` (`tls::operation_config`): it
  decides only in the TLS 1.2/1.3 signature callbacks, after the provider
  verified the handshake signature; its first full handshake is the control
  connection, whose Matched/FirstContact/Changed decision goes to the optional
  reporter, and every later one is a data connection that must present the
  matched pin and never reports (`DataCertificateMismatch`, a NotQualified
  finding). A signature that does not verify or a certificate webpki cannot
  use is `CertificateKeyNotProven`/`CertificateUnusable` with no report (WP11b
  review, ADR-0241). `prepare` reserves a control-plus-data permit, starts the
  Slice clock and takes vault-static material into a move-only Grant (an
  unpinned operation calls `admit_first_contact` and takes none); `begin`
  admits only a whole-directory listing from the beginning (no marker,
  continuation or probe). Each operation opens its own explicit or implicit
  TLS control connection, sends `PBSZ 0`/`PROT P` before `USER`/`PASS`, and is
  never reused: the permit returns only after both sockets close.
- **Listing.** A FEAT reply without MLST, or MLSD answered with
  500/502/504, makes the endpoint NotQualified with a bounded wire reason code and a
  CapabilityFinding; the core mints the new epoch. The storageBrowser i18n
  catalog supplies user-facing copy; LIST is
  never parsed. A configured host name resolves on a blocking task the
  operation owns. EPSV comes first, PASV only
  when EPSV is not implemented, and the data connection always dials the
  control peer. Data TLS resumes the control session through a per-operation
  cache, runs concurrently with the wait for 150, and streams MLSD through
  one fixed buffer into raw-byte entries with `NoGlobalOrder` keys,
  connection-scoped `unique` identity and file-only sizes.
- **Evidence.** One MLSD stream owns one physical dispatch ticket. Intermediate
  windows pass the non-consuming delivery fence; only the final result consumes
  completion. UI/native window counts never debit extra physical requests.
  Stop and the Slice wall are checked before each dispatch, before buffered
  lines are parsed and before publication. A window cut by the Slice's
  entry or byte limit publishes the entries read within it and then fails
  with that limit; a window whose transfer failed publishes nothing (a
  conservative choice). Data reads are capped by the remaining window quote
  and Slice source bytes, control reads by the remaining Slice bytes.
  End requires the data connection's TLS `close_notify` plus a 226/250
  reply and is ServerReported (mirror semantics) or KnownTruncated (Pure-FTPd
  notice, client skips, unrepresentable names); a bare FIN or 426/451 after
  the data end fails without End. The shared core then reports a Pass whose
  only omissions are the client's as `Partial { UnrepresentableEntries }` and
  only the server's notice as `Partial { ServerTruncation }` (WP11b review F2,
  every source). A paused stream beyond its demand's
  backpressure budget ends as a Backpressure limit.
- **Cleanup.** A stop closes the data connection, returns Stopped, and
  `finish` sends ABOR, reads replies to a 2xx/5xx and requires the NOOP
  sentinel; each step spends no more commands or reply bytes than its
  cleanup ticket and the Slice's remaining allowance permit. Socket-layer
  accounting includes TLS records, handshake input and bidirectional cleanup
  traffic, including close_notify; cleanup waits are additionally clamped to
  the configured timeout. Only an in-step
  connection gets QUIT, others are retired. A resolver task still running
  is joined within the allowance or settled as Quarantined: it takes over
  the connection permit and releases it itself as it exits, so the
  quarantine's live resources reach zero on their own. Finish returns that
  owner to authority; Driver-private post-settlement owner merging is removed.
  Delivered batches also retain monitored payment until the core releases them. Otherwise the permit
  returns once both sockets close. Protocol input limits are the
  prototype's structural ceilings narrowed by the resolved policy until D8,
  and the application qualification axis stays NotQualified until WP11b's
  native acceptance. The
  [container harness](../spikes/storage-browser-ftp/README.md) drives this
  Driver against vsftpd, Pure-FTPd and ProFTPD as protocol-library evidence.

### Captured copies (WP12)

[ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
qualifies one read profile for SFTP and FTPS files, the explicit captured
copy. The Host transfers one regular file once, sequentially, into an
unlinked local copy bounded by its Session; the Format Worker reads only that
copy's read-only descriptor, through its local descriptor path. It receives
no SFTP/FTPS credential, pin, endpoint authority or user name, and its network
profile is unchanged. Open, Preview, Page detail, Page bytes and read-only SQL
all read the same copy. Live remote ranges are not qualified: SFTP's are
deferred (ADR-0242's R4) and FTPS's are NotQualified.

What exists, and where:

| Part | Package | Owner of the detail |
| --- | --- | --- |
| Kernel, store, quota, runtime (WP12a) | `prisena-core/src/captured_copy/` | [Capture kernel and transports](#capture-kernel-and-transports) |
| SFTP and FTPS transports (WP12b, WP12c) | `workspace_browser/driver/sftp/capture.rs`, `driver/ftp/retrieve.rs` | the same subsection |
| Private `captured_copy` source (WP12d) | contract, Host, Worker runtime | [plugin guide](PLUGINS.md#bounds-and-authority) |
| Parquet copy Sessions and labels (WP12e) | `plugins/formats/parquet/` | the plugin guide |
| WebView wire (WP12f0) and Host orchestration (WP12f) | `host_api.rs`, `application/captured_open.rs`, `src-tauri` | [Host Open Copy orchestration](#host-open-copy-orchestration-wp12f) |
| Explorer, Opening and File Tabs (WP12g) | `src/` | [Explorer and Tabs](#explorer-and-tabs-wp12g) |

Everything above runs only on the opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`), where the native Host creates the copy store at
startup; the default Local/S3 mode has no SFTP/FTPS Root to copy from. Evidence so
far is design correctness (unit and in-process command tests), protocol
library (the SFTP and FTPS container harnesses) and the M1 fixture
measurement, recorded in the
[WP12 verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md).
Owner native acceptance has not been run; its checklist is
[SFTP/FTPS Open Copy](LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending).
WP-F's default-path candidate and its merge/native gates are recorded in
[the gate inventory](research/storage-browser-default-path-gates-20261103.md).
SFTP/FTPS, and Open Copy with them, stay behind explicit protocol opt-in until
their own native acceptance passes.

#### Explorer and Tabs (WP12g)

The Explorer reads each Root's native `fileOpen`. On a `copy` Root it offers
**Open Copy**, never Open, on a file row whose declared-extension candidate
belongs to a selected plugin that declares `capturedCopy` for a file target:
row action, context menu, Enter, double-click and drag to a Pane. The row says
"Copies {size} to a temporary file on this Mac, then opens the copy". A row
without a listed size, or above the Root's `limitBytes`, is disabled with its
reason ("Larger than the 512 MiB copy limit ({size} bytes)"); a file exactly at
the limit stays copyable, and directories offer nothing. The request echoes
`copy.limitBytes`; native checks it again. The Root summary says "files open as
a temporary copy on this Mac (up to 512 MiB)".

An Opening Tab shows `copyingSource` progress as exact bytes ("Copying from
{server}… {done} of {total}", then "Opening copy…" holding the last count) with
Cancel. Every `OpenCopyFailureCode` has its own sentence and an unknown code a
general one. A `focusSession` reply focuses the existing Tab without a dispatch.
File Tab, Document, Properties and Revision show "Copy · SFTP" or
"Copy · FTPS" and the copy's `sha256:<hex>` Revision only from the typed
`sourceAccess: capturedCopy`, never from path or revision text. **Copy Again**
replaces Open Latest on copy Tabs: it captures into a new Session and keeps the
old one. The Browser Mock scenario
`?storageBrowser=mock&storageBrowserScenario=openCopy` (`&openCopyProtocol=ftps`
for FTPS) replays a recorded copy Document, progress, a failure, Copy Again and
focus; it is presentation evidence only.

#### Host Open Copy orchestration (WP12f)

`application/captured_open.rs` owns the process capture service and retained
capture intentions. The native Host opens
the private store after installing the application settings registry and its
lifecycle lock, cleans leftovers, then creates the policy's two-thread capture
runtime and quota. Initialization failure emits only the fixed diagnostic
`captured-copy-initialization-unavailable` and copy admission fails closed.
An accepted file retains its original Connection, Mount, Binding, trust epoch,
raw relative locator and original metadata payment. `CurrentNameBinding` is
the only accepted intention; directories, `SameObservedObject`, unconfirmed
pins and pending trust review refuse before unlock or body reads. Local and S3
retain direct Open. The selected plugin must declare `capturedCopy` for its
file Open; otherwise admission returns `unsupportedPath` before capture.
The frozen Namespace contract is unchanged.

The dispatch sequence is:

1. Revalidate the accepted capture authority, then await the native vault
   unlock sheet inside the dispatch future. Its cancellation belongs to the
   pending Opening from acceptance onward. Closing/canceling that Opening or
   its Window drops the unlock future, dismisses its sheet and releases the
   presentation mutex. There is no capture slot or Worker Job during unlock.
   User dismissal returns `vaultCanceled` under the `capturedCopy` subject.
   Once a submitted password starts the blocking vault mutation, that producer
   owns the state notification: it still emits the completed vault state if
   the Opening's waiter is canceled.
2. Make the selected Worker epoch ready, without submitting a Worker Job,
   revalidate authority and reserve Host capture concurrency and a position
   in the release queue. A full queue returns `captureBusy` before capture,
   never after transferring the file. Mint the Host Job id and publish `submitted`.
3. Acquire an operation permit from the Driver of the currently mounted Root
   for that Binding. FTPS consumes that exact permit in its capture constructor;
   SFTP's adapter retains it through cleanup and quarantine until the work exits.
   Dispatch also checks the exact Browser mount/engine generation accepted
   before unlock. If it was removed or remounted in the meantime, the first
   capture returns `connectionChanged` and requires a new accept. Copy Again
   resolves the current Root when installing its new Opening. Permit queueing
   consumes the capture wall; insufficient remaining connect time returns
   `captureDeadline`.
4. The kernel acquires material once, debits one foreground attempt, checks
   observations, then reserves quota and disk space before accepting data.
   Host progress forwards exact decimal bytes at the capture policy's 250 ms
   interval (`copyingSource`, at most four per second).
5. After settlement, recheck cancellation, owner liveness, quota, original
   Binding/trust and Worker epoch. Inside `captured_copy`, `content.into_delivery()`
   and `CapturedCopyDelivery::seal` pair the descriptor with its witness.
   The reserved release position becomes an epoch hold before the copy is
   attached to the Opening. An unpublished-delivery guard requests owner
   release on every pre-Submit exit, including a close between registration
   and attachment; a disappeared Opening yields `canceled`. The lease stays
   with the Host Session; `DelegatedSource::captured_copy` consumes the delivery.
   Its capture fence applies only to the first Open's
   descriptor handoff, including grant preparation and Submit.
6. Submit Worker Open with the same Host Job id, release the Browser Open
   preparation reservation, and hand its Channel to the Job hub without a
   second `submitted`. Worker Open has its own deadline, starting here.

Copying occupies no Worker Job slot. The process owns the running future:
caller loss requests stop and retains settlement. Job cancellation, Window
close, explicit revocation/deletion, deadline and application exit stop capture;
late results cannot publish. Shutdown stops captures and awaits settlement
before dropping the kernel. Connection registry reads and Worker route resolution
stay outside Workbench locks; installation rechecks closed under its lock. Issued captures
may finish across Connection edits or changed trust epochs, but delivery fails
with `connectionChanged`; pending trust review yields `trustChanged`. Vault lock
stops subsequent acquisition only. Every failed Opening is closed and releases
its preparation payment; retry requires a new accept with a new `openRequestId`.
A caller must not retry dispatch on the failed Opening's id.

Published copies have no remote credential authority. Preview, Page detail,
Page bytes and SQL do not repeat the capture fence or require the vault; lock,
Connection edit/deletion/revocation, Mount deletion and pending trust review
cannot revoke published bytes. Copy Again retains only capture authority and
metadata payment, never a Driver or its permit pool. It needs current authority
and a currently mounted matching Root, then uses that Root's current Driver
for a new capture id/source reference and Session. If the Root is absent or
stale it refuses, and the UI should ask the user to open from the current Root.

Focus matching uses Connection, Mount, raw relative path and pre-observation
size/mtime (including precision); it provides observational matching, not object
identity. `accept_browser_entry_source` and `reopen_session_source` return the
Rust-defined `SourceAcceptance` union: `opening` carries `sourceReference`,
`openRequestId` and `sourceAccess` (`direct` or `capturedCopy` with protocol and
limit); `focusSession` carries the existing Session attachment, so the caller
can focus that Tab without dispatching. Explicit Copy Again always creates a
new Opening. `HostSessionAttachment.sourceAccess` and Session presentation
carry either `{ kind: "direct" }` or `{ kind: "capturedCopy", protocol,
sizeBytes, contentRevision, lengthBasis }`; the revision is `sha256:<hex>` and
length basis is `exact` or `streamEnd`. No copy path, descriptor, credential,
pin or user name enters these types. Fresh copies acquire their final facts
only at attachment; an Opening cannot state uncaptured bytes. Default Open
Latest for direct sources retains its existing unqualified reopen path; only
copy Sessions add implicit current-provider selection. An explicit operation
selection for a direct source retains its existing qualified path.

Quota is released on Worker Session/owner-release acknowledgement (including
`NotFound`) or epoch loss, once Host descriptor preparation/Submit finishes.
This is an accepted accounting approximation: release acknowledges retirement
of that source authority, while physical blocks can remain until the last
Worker descriptor alias closes. The free-space floor is independently measured
with `fstatvfs` at each capture admission. Missing acknowledgement retains the
lease even after Host references disappear. Failed/unclaimed Worker Opens
request owner release through the same queue.

The process owns one bounded release queue, with independent monitors for
Worker connection epochs. Each uses `EPOCH_MONITOR_INTERVAL` (250 ms) and
reclaims Worker handles off async threads. The existing 256-position bound
includes reserved captures and live copy records, so concurrent captures
cannot overbook a position or encounter capacity refusal after transfer.
A round drains each Worker's ready batch; the existing total queue capacity
also bounds that batch, without a separate numerical policy. A control call
runs outside the queue lock, and an unanswered Worker cannot block another
Worker's monitor. Its own retries use exponential backoff capped at 30 s;
epoch liveness is still checked every 250 ms. Missing acknowledgements retain
quota. No per-copy retry thread is created. The existing 250 ms interval,
256-position bound and 30 s backoff cap remain D8:
已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正.
The cap, byte quota, free-space floor, concurrency and runtime sizes retain
WP12a's D8 values. Capture failures expose only fixed `OpenCopyFailureCode`
values under `capturedCopy`, without diagnostic detail.

Native command tests use the core's non-default `host-test-support` feature,
enabled only by the Tauri dev-dependency. They call the actual accept and
dispatch command bodies with a Mock Tauri caller, real kernel/store, simulated
namespace/capture transport and an in-process Worker. They verify ordered
Host/Worker events, `captured_copy` descriptor scope and single failure/cancel
termination. These fixtures add no shipping entry point or wire shape and do
not qualify a protocol or native application acceptance.

#### Capture kernel and transports

- **Seam (WP12a0).**
  - `CaptureRequest` freezes the retained capture authority: Connection,
    Revision, Binding, a user-free endpoint display, a confirmed trust epoch,
    the Mount, a bounded raw target and the limits. The authority and
    admission derive from the request.
  - Each protocol implements `CaptureTransport::prepare` (local, no network)
    and `CaptureOperation::run` and `finish`.
  - `capture()` runs them once each under the wall. It skips `run` when a
    stop arrived during `prepare`, refuses late completions, and seals.
- **Authority.**
  - `CaptureAuthority` debits exactly one foreground connection attempt.
    `SchedulerAttempts` calls `admit_sftp_login` or `admit_ftps_attempt` as
    `ForegroundDirect`. The refusal is `connectionAttemptLimit` only when
    `fresh_connection_attempts_exhausted` holds, otherwise `captureBusy`.
  - It admits FTPS's one data connection, and refuses attempts and data
    connections after a stop or the wall.
  - It issues single-use cleanup tickets whose deadline is one grace after
    the run. An overrun or an unfinished ticket settles as Quarantined.
- **Sink and witness.**
  - Admission checks the profile (a regular file, a size within the cap, a
    modified time). With the store it then reserves quota, against the copy
    file and free-space measurement staged before the transport connected,
    all before any data byte.
  - Writes are accepted in any order inside the reorder window, and hashed
    and written in offset order.
  - A write counts only once its future completes with `Ok`. Dropping a
    write future earlier abandons the capture: the sink is poisoned, and
    every later write, revalidation and the seal fail with
    `captureIncomplete`. A stop ends a write's wait for its write job at
    once, so a transport awaits a write rather than dropping it.
  - SFTP revalidations must match each 64 MiB boundary inside its window.
  - The seal requires the attempt, each protocol's checks, the data
    connections, and equal before and after observations.
  - The witness is non-secret and observational. The copy's `sha256:<hex>` is
    the Session Revision.
- **Store.**
  - `CaptureStore` opens `prisena-captured-copies` under the process's
    canonical `$TMPDIR` (`CaptureStore::default_parent`) without following
    links.
  - Ownership is proven by uid, never by `fchmod`. The parent must belong to
    the effective user and have no group or other mode bits, so a shared
    `$TMPDIR` such as `/tmp` fails closed. The store directory must belong to
    the effective user, is checked before it is changed or opened, and is
    kept at mode 0700; a directory created without the owner's bits by a
    restrictive umask is repaired.
  - A directory another user created first is refused whatever ACL it
    carries. Such an ACL could grant this user `writesecurity`, which lets
    `fchmod` succeed without ownership. ACLs are not parsed: on a directory
    this user owns, only this user or root (or a process one of them granted
    `writesecurity`) can set one. That includes an inheritable entry that new
    copies would carry, so it is inside the trust model.
  - Every open holds a shared `flock` on the store directory for its life.
    Only an open that takes the exclusive lock (no other store of this user
    open anywhere, whatever its bundle identifier) removes leftover `copy-*`
    names: regular files or links, never followed. A name that cannot be
    removed is skipped and counted; the store stays usable.
  - `CaptureFile` creates each copy with `O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`
    and mode 0600, and matches a read-only twin's identity; the twin opens
    with `O_NONBLOCK`, so a name swapped for a FIFO cannot block a runtime
    thread. It unlinks the name before any byte and requires `nlink == 0`,
    so a crash leaves no name holding data. When the new descriptor cannot
    be checked, the name is removed if it still refers to the entry just
    created.
  - Sealing closes the only writable descriptor and checks the twin's length,
    on the blocking pool. `CapturedContent::into_delivery` hands over the
    read-only descriptor with its quota lease. WP12f pairs that descriptor
    with the same capture's witness through `CapturedCopyDelivery::seal`
    (WP12d), inside the capture module, and keeps the lease with the Session;
    the [plugin guide](PLUGINS.md#bounds-and-authority) states the captured
    copy's delivery rules.
  - There is no `F_PREALLOCATE`. The free-space floor and the `ENOSPC` mapping
    to `captureDiskSpace` cover the case.
- **Quota.**
  - `CaptureQuota` holds two capture slots per process and one per Binding
    (`captureBusy`), 2 GiB of live copies (`captureQuota`), and a 2 GiB
    free-space floor (`captureDiskSpace`). The floor is measured with
    `fstatvfs` and must hold beside every unsealed reservation.
  - Staging runs on the capture runtime's blocking pool before the transport
    is prepared. It measures the volume, refuses a capture with no room for
    one byte (`captureQuota` or `captureDiskSpace`) before its connection
    attempt is debited, and creates the copy file.
  - After the pre-observation, a copy reserves its exact size, or the 512 MiB
    cap for an FTPS stream end, shrunk at the seal. The floor is judged
    against the measurement staged at the capture's start.
  - A lease stays charged until it is dropped: on the Worker's source-release
    acknowledgement, or at its epoch's end (B-R21). A write job still running
    after its sink was dropped keeps the lease until it exits.
- **Runtime and memory.**
  - `CaptureKernel` spawns each capture on `CaptureRuntime`: two worker
    threads named `prisena-capture` and four blocking threads. A capture's
    blocking work runs in sequence: address lookup (SFTP resolves on this
    pool, and FTPS's resolver never runs on the async workers either), key
    decode, staging and seal, and its one write job. So each capture holds
    at most two blocking threads at once, and a lookup that never returns
    leaves its capture quarantined with its slot. Dropping the runtime never
    blocks.
  - Copy writes go through a one-deep queue on the blocking pool, in
    `pwrite`s of at most 256 KiB. Each write returns only after its bytes are
    written, so the reorder buffer and the queue hold at most 4.25 MiB
    together.
  - The capture's envelope is reserved in the Browser scheduler while the
    capture runs: 8 MiB plus a Browser Pass's envelope for the same
    transport (8 descriptors, 2 sockets, 4 tasks, 1 permit). While
    quarantined work or a copy write that outlived its sink has not exited,
    the envelope stays retained there with the capture's slot. After the
    settlement, the sealed copy's read-only descriptor lives on with its
    Session, paid by its quota lease rather than the scheduler.
  - Shutdown (WP12f) stops every capture and awaits its settlement before it
    drops the kernel. Dropping the kernel earlier would drop the captures'
    payments and slots while blocking work may still run.
- **SFTP transport (WP12b, `driver/sftp/capture.rs`).**
  - `SftpCaptureTransport` reuses the installed browsing Driver's russh
    transport and host-key decision, engine and codec, cleanup tickets and
    quarantine, but always makes a new connection: it never shares a browsing
    connection (russh R2, one busy channel stalls its connection). Its
    operation holds one of the Driver's two per-Binding connection permits
    through cleanup and quarantine.
  - `prepare` does no I/O: it admits SFTP only, a wall within
    `REKEY_SAFE_WALL` (50 min) and the original Binding's vault-static
    material, acquired once; material without a pin is refused as
    `trustChanged`, so a copy never performs first contact. Its rekey budget
    counts both directions (requests and control frames out, DATA and replies
    in, handshake, window adjustments, keepalives and cleanup) and is checked
    again after `LSTAT` with the real size and the server-narrowed chunk; the
    connection's total stays below `REKEY_SAFE_BYTES` (768 MiB), and a
    server-initiated re-key ends the capture as `protocol`.
  - `run` debits the attempt before DNS/TCP, sends `limits@openssh.com` with
    the first `LSTAT`, refuses a non-regular file before `OPEN`, opens for
    reading only and admits the `FSTAT` that must match `LSTAT`, then pipelines
    `READ`s within the 2 MiB window and the channel queue, attributed by
    request id and re-requested on short replies. Each 64 MiB boundary waits
    for its own `FSTAT`; `READ` at the size must return EOF; the final `FSTAT`,
    `CLOSE` (OK) and `LSTAT` must agree. A stop ends dispatch at once; `finish`
    collects replies (a late `HANDLE` is closed), sends `CLOSE`, retires the
    channel EOF-first and joins, each under its ticket. Secrets are dropped
    when `connect` returns.
  - D8 proposals: `ReadLimits::PROPOSED` (32 KiB reads, 32 in flight, 4
    re-requests per read and 1,024 per capture), a 4 KiB control-reply
    allowance, a 128-byte SSH packet overhead, 64 KiB of handshake output and
    the last four captures' counters kept for diagnostics.
- **FTPS transport (WP12c, `driver/ftp/retrieve.rs`).**
  - `FtpCaptureTransport::new` takes a permit from the installed browsing
    Driver's own Binding pool and refuses another pool's, so browsing and
    copying together never exceed the Binding's two operations. One control
    connection per capture, with browsing's TLS-only setup and per-operation
    leaf verifier.
  - It sends `TYPE I`, then `MLST` (a file with size and modify; `unique`
    kept as a digest when present; a missing modify is refused, with no `MDTM`
    fallback) and `SIZE` when FEAT offers it, admits the sink, opens exactly
    one EPSV data connection (no PASV) that must resume the control TLS
    session and present the pinned leaf, and sends one `RETR` from offset 0
    with no `REST`. Completion requires `close_notify`, EOF, then 226/250,
    and exactly `SIZE` bytes when `SIZE` exists; otherwise the length basis
    is the authenticated stream end, and the reservation is the 512 MiB cap
    until the seal. The final `MLST`/`SIZE` and `unique` must match.
  - Cleanup closes the data connection first, then `ABOR`, the NOOP sentinel
    and `QUIT`, or retires the control connection when it cannot be
    synchronized (ADR-0236 item 7). A stop during FEAT, TYPE, MLST or SIZE
    takes the same sentinel route.
  - D8 proposals: the 64 KiB read buffer, clamped to the 256 KiB write
    bound, and a ciphertext allowance of twice the admitted body limit plus
    the handshake allowance (`ftps.cipherBudget`, reported as `protocol`).
- **Bounds.** D8 proposals adopted under the owner's delegation
  (2026-10-31); WP-P measurement may revise them. `policy::captured_copy`
  holds:
  - 512 MiB per copy, a 2 GiB quota, two concurrent captures per process and
    one per Binding, a 2 GiB free-space floor;
  - a 10 min wall, 5 s connect, 1 MiB handshake input;
  - 256 KiB writes, a 4 MiB reorder budget, 8 MiB of paid memory, 64 MiB
    revalidation;
  - cleanup of 8 messages, 1 MiB, 4 joins and a 5 s grace. These and the
    connect and handshake values repeat the Browser Slice's proposals, and
    a test keeps them equal to `BrowserPolicy::proposed_v1`;
  - two worker and four blocking runtime threads, the envelope above, and at
    most four progress events per second.

  The module's structural bounds:
  - 4,096-byte capture paths, 256-byte identifiers and 512-byte endpoint
    displays per request;
  - a 128-byte charge per out-of-order chunk against the reorder budget
    (`PENDING_CHUNK_OVERHEAD_BYTES`);
  - eight fresh names per copy creation;
  - at most 4,096 directory entries inspected by one startup cleanup
    (`MAX_CLEANUP_ENTRIES`);
  - 200 tries, 10 ms apart, for the store's shared lock.
- **Evidence.** Design correctness: the in-memory fake transport, a real store
  in a temporary directory, child-process crash models, the real scheduler,
  the scripted SFTP server and fake FTPS server, and in-process Host/Worker
  command tests. Protocol library: the SFTP harness's 21 `capture-*` runs
  (plus its baseline) against OpenSSH 10.3p1 and the FTPS harness's 17
  capture cases against Pure-FTPd 1.0.54, ProFTPD 1.3.9c, a no-`SIZE`
  Pure-FTPd variant and vsftpd.
  Performance: SFTP throughput at 0/25/50 ms injected delay and the M1
  remote-Open read ratio. The
  [verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md)
  binds each to its commit and lists what is not measured. No native
  acceptance exists yet.

### IPC

WP7 installs the commands and lifecycle adapter described above over WP2's
native observation core in `prisena-core/src/workspace_browser/`; its
[core guide](../crates/prisena-core/src/workspace_browser/README.md) describes
WP1's injected-clock/fake-Driver API and WP7's integration seams. No new
source-read authority is installed. WP0's frozen generated
observe/advance/release/ack/reset roots are now wire v2. Rust schema metadata
also generates `src/generated/wire/constants.ts`; the frontend imports its
limits/reference pattern and renders bounded qualification reasons through i18n.

Native supplies owner/document identity. A document epoch owns a bounded
complete-payload receipt window and a constant-space request high-water mark;
retired documents cannot replay or recreate leases. Document replacement keeps
Root activation; Window destruction frees control/Root reservations and moves
unjoined operations to a separately paid retirement collection. Query changes/reset advance
the delivery epoch; independent leases and owners retain separate projections.
Child bindings come from native source resolution, never a display-path join.
D4 preserves NotActivated and Rebinding(AwaitingActivation) until a gesture.
The current window starts at the retained prefix and does not follow the scan
tail. Next pages cached rows before source work; navigation.anchor is only an
earlier retained-window position, including for unordered sources. AtAnchor
moves backward. An anchor is offered whenever the earlier window is retained
or can be relocated; relocation describes recovery after reclamation, so
RetainedOnly still permits retained navigation. Reclaimed anchors return
AnchorEvicted with that relocation. Bounded native window records register and
consume navigation capabilities once, mint fresh IDs on revisits, and filter
spent references from later events. They preserve sent cursor boundaries while
the latest target grows; no historical cursor map is kept.

Delivery retains one outstanding transaction, an acknowledged baseline and a
latest target. Slow updates coalesce against the actual ACK baseline, including
ACKs arriving after a newer target; excessive differences latch one reserved
ResetRequired. Segmented snapshots preflight totals, then emit Begin/ordered
Chunks/End or Aborted. Partial snapshots cannot be acknowledged. Status names
its committed content version; old-epoch ACKs cannot release new-epoch state.
Snapshot/reset reservation failures preserve the old projection and report
capacity. Every new delivery epoch starts with Complete/Begin. A missing-view
Status requires no ACK before that first snapshot. Reset's lastAppliedSequence
is diagnostic, and ID-less abort/gap recovery can satisfy the native latch.
Chunk ordinals start at zero and totals count compact serde_json Chunk event
bytes; WP7 must preserve that encoding and deliver receipts before first events.
UI reset does not restart a valid EnumerationPass. Wire ceilings are
encoding envelopes, not measured D8 defaults. Native input-root validators and
generated output validators remain separate from these live authority checks.

WP6 implements the WebView half, now connected to WP7's candidate native port:
`src/workbench/workspaceBrowserReducer.ts` applies one lease's events,
`storageBrowserWire.ts` proves events and receipts, `storageBrowserCommands.ts`
sends commands through an injected port, `useStorageBrowser.ts` reconciles
the Explorer's intent into them, and
`src/components/explorer/StorageBrowserTree.tsx` presents the projection.
Older epochs and consumed sequences are ignored. A new epoch opens with a
Complete/Begin snapshot, as required by the native v2 delivery contract. A Patch needs its
exact, contiguous base; a gap, base mismatch or incoherent content keeps the
view, marks it stale and latches one reset. The latch ends when a snapshot
commits in a later epoch, or when a fresh same-epoch snapshot supersedes a
latch whose request never left or was refused or failed; it is never
re-sent on its own. The reset reports the last event actually applied. A
Status applies only to the committed version it names. Begin, Chunk and a
Status during a pending or aborted snapshot are never acknowledgeable; ACKs
follow application, one in flight per lease. One monotonic request sequence
per port orders all commands, sent one at a time; a lost reply is replayed once
with the identical request, and SequenceOutOfOrder realigns once. A retry of
an observe whose reply was lost twice first re-sends it under its original
sequence; any answer but another lost reply ends that replay. An observed
receipt adopts the lease; RetryWindowExpired or PayloadConflict (the receipt
is gone, or the request never arrived and its number now holds another)
leads to a fresh observation; any other answer is that request's own outcome.
The queue holds 256 data commands (observe, update, advance) and,
reserved apart, 192 delivery-control commands (ACK, reset, release); a full
class refuses without settling, drops commands no longer needed and wakes
refused owners once room appears. A failing owner callback is reported
through the port and never stops the stream or another owner's wake-up. An
advance refused for room stays visibly busy and leaves once there is room;
it stays busy until native moves past the cursor or anchor it spent, or
refuses it. Expansion, focus and
selection are keyed by display IDs and pinned through observe updates; when
their row leaves, they close with a stated reason. Ordered sources select an
anchor plus a key range in the source's byte order; unordered windows select
only resident rows. Only a qualified traversal of the whole folder with
nothing omitted is called empty. The WebView's own retention bounds (64
observed directories, the generated-envelope receipt buffer above, 64 remembered and 64
pending releases, one unasked lease recovery in a row and eight in all) are
not D8 policy. The Browser Mock's `?storageBrowser=mock` preview remains
presentation evidence only; it does not qualify the Tauri port.

### Scheduler

WP2 provides a process-shared pure budget scheduler, independent Window/Root
operations, source-specific finite authority tickets and a single synchronous
projection writer. Direct foreground, visible, expanded, calibration and
recognition work have priority/age fairness, scoped concurrency/rate limits and
reserved foreground-read capacity. There is no cross-owner network merging.
All policy sections must be explicitly Decided; PendingD8 is not runnable.
CR-1 supplies BrowserPolicy::proposed_v1 for the core, with source-specific
effective limits derived by each Driver. These values are adopted under the owner's delegated authorization (2026-10-31), revisable by measurement;
ADR-0238 records their numeric provenance. They grant no new source capability.
HDFS uses the existing ceilings and still requires its original aggregate
subaccount and native qualification; the core grants no additional RPC scope.

Observation reservations have no Pass id. They grow before retaining actual
resident/pinned rows, bounded baselines/cursors, realized latest/acknowledged
windows, staged snapshots, serialization, controls and dirty/probe/negative
queues. Empty leases do not reserve the sum of every policy maximum. Full raw keys retain IDs only while resident or pinned;
optional metadata loss does not erase the last identity witness, and Unknown
kind is not replacement evidence. Confirmed incarnation replacement clears the
previous identity witness. Batch membership records full returned keys even
when attribute admission refuses a late positive; that cannot create absence
or revive a newer negative. Batch basis/omissions are validated before range
reconciliation. End cannot erase truncation evidence; an omission-free Unknown
End preserves contents without claiming truncation or a capacity limit.
Negative evidence uses intervals/generations, including a conservative floor
when bounded negative history is retired. CoverageLimited survives ordinary
timers; finite requalification/restart budgets prevent repeated prefix scans.
Temporary failures do not spend that traversal budget. Permission recovery uses
its independent recheck interval, and network/throttle recovery uses capped
exponential backoff for both preparation and running failures. Ordinary change
hints may make dirty work urgent but cannot shorten recovery's not-before fence.
Source receipt, native applied observation and delivery ACK advance separately.

Driver prepare/next/finish run as owned tasks outside native commit locks. A
StopHandle exists before prepare; pending futures are never aborted or dropped
for cancellation. Fully consumed Slice pauses request Partial finish with
restartRequired=false; drained Capacity/Deadline stops do likewise. Hard
cancellation/revoke/rebinding is latched and never requests continuation
transfer; a late commit refusal cannot downgrade revoke to Capacity. A Driver's
OperationExpired terminal result takes the soft-pause path and preserves the
Pass until settlement decides whether a checkpoint can transfer. S3 permits
this explicit Partial handoff after soft stops, with its hard-stop and original
completion fences still enforced. Vault Lock gates new acquisition, expiry gates new dispatch
with frozen source completion deadlines, and revoke/owner release independently
fence late projection commits. Cleanup has separate registered tickets. Tasks
and returned resource owners retain original payment through actual join/live
zero, including after a drain deadline; quarantine first pauses the affected
Connection/endpoint. Resource-owner queries and final payment release run
outside scheduler locks. Normal TransferredToObservation resources, including
S3 checkpoint payment watchers, remain paid but consume no quarantine allowance.
Outstanding dispatch/cleanup tickets still prevent this transfer classification.
Isolation caused by delayed draining clears only after actual runner exit and
successful authority retirement; resource-envelope violations remain isolated.
These are fake/scripted-HTTP design proofs; application
integration, production policy measurements and native acceptance remain WP7,
D8 and the source-specific work packages.

## Workspace, Session and Run lifetime

Quick Look's transient reading is a display-only native child panel on macOS,
owned by the invoking Window (`src-tauri/src/native_hover.rs`), using AppKit's
[nonactivating panel](https://developer.apple.com/documentation/appkit/nspanel)
without keyboard or pointer input. It may extend beyond the owner frame and
flips at the owning screen's visible edges. The generated `NativeHoverRequest`
admits show/hide only: at most 12 lines, a kind and each term at most 128 UTF-8
bytes, a label and each value at most 512 bytes, resolved light/dark appearance,
and finite CSS-local anchor coordinates from 0 to 65,536, checked again against
the invoking content view. It grants no source or window-selection authority
and adds no Tauri permission. One client per WebView coalesces pointer motion
at 40 ms and serializes commands; picture disposal, pointer/focus exit and
owner focus loss/destruction dismiss the reading. Failure restores the DOM
reading, whose portal stays above content and flips at viewport edges. Native
presentation retains the accessible DOM reading as well.

One owning Prisena Window holds one Workspace and zero or one discovery Root.
Choosing a different path opens another owner or focuses the existing owner.
Discovery uses bounded pages and opaque Root/Entry/Cursor references. A Root owns
no Session or evidence; closing or refreshing it does not close existing Tabs.
The browser ownership lock order is Host `windows` → Workbench → Root state →
operation slot. Root preparation (including local recognizer binding), filesystem
validation, listing, recognition callbacks, native window creation/focus and
iterator/client destruction run outside these state locks. `current()` and
remote Root facts are in-memory snapshots, not source liveness checks. The
Host reserves a pending owner before native window creation; duplicate opens
wait outside the ownership lock, handing off Tauri's multi-thread Tokio worker
with `block_in_place` when invoked by an async command. A pending synchronous
wait from a current-thread async runtime refuses with existing `workerFailure`
instead of blocking that runtime. After one failed pending creation a waiter
may retry binding once; another failed pending creation ends that request.
Creation revalidates the original Workbench/Root before publishing the live
owner. Retirement/shutdown refuses the pending publication and wakes its waiters.
The synchronous `get_window_workspace_root` reads that snapshot; Root removal runs
on a blocking worker and detaches the Root and its Window ownership together,
then drops its cached resources outside the locks. Window retirement also
detaches its Root before scheduling cleanup. Delayed browser commands cannot
create a Workbench for a retired Window.

Each existing Root registry serializes listing/recognition through one operation
slot. Waiting callers release all state locks and revalidate their Root identity
and requested generation after waking. The active operation retains its source,
Root ID, generation and stop token: it reserves under the Root lock, moves its
single-use continuation out, performs I/O outside the lock, then validates before
committing entries, cursors or recognition. Removal/rebinding requests stop and
wakes queued callers; it does not release the active slot. Local iteration checks
stop at entry checkpoints; S3 checks it before each HTTP attempt/retry. Already
dispatched work drains on its blocking caller, rejects late results, releases its
iterator and per-operation source reference, and only then frees the slot.
Rebinding in the same Window can install a new Root immediately, but its first
listing/recognition still waits for the old operation to drain. A slow S3 request
can therefore delay browsing the new Root for approximately one in-flight
attempt (the current attempt timeout is 30 seconds); other Windows and Root
snapshots remain responsive. This is the stop/drain limitation in §10 of the
[storage browser design](research/storage-browser-complete-design-20261029.md).
This is cooperative stop/drain, not a hard cancellation deadline or the proposed
StorageBrowser quarantine scheduler. Existing paging, sorting and cache bounds
remain unchanged.

Each remote Root lazily creates one runtime on its first blocking listing and
reuses it across pages/expansions so the HTTP pool can keep its connections.
Preparation creates no runtime. Active operations retain the shared source;
the runtime's final drop uses `shutdown_background`, which is safe even when
the last Root owner is released in an async context. Local root-path authority
is revalidated by Root ID after filesystem checks; entry/generation checks still
apply to discovered entries, but a listing refresh does not revoke the root path.

S3 publication additionally checks the retained AccessLease's `admit_completion`
under the Root commit lock, before changing discovery state. Revocation rejects
late pages and recognition without replacing the committed cache. Natural expiry
only prevents later dispatch/retry; it does not retroactively reject an issued
request. Vault Lock still prevents subsequent credential acquisition only, and
the mounted Root continues using its original lease. Access edit alone is not
revocation; Browser rebinding remains a separate migration. Removed/stopped or
stale operations use existing `ownerMismatch` errors, and revoked completion uses
`permissionDenied` through `command_error`; no wire fields or command arguments
change. Unit tests cover these interleavings; native slow-S3/multi-Window acceptance
is separate.

An Inspection Session binds one source Revision and one producer/epoch. Its
native format arena lives in the Worker. The Host exposes Window-owned handles;
the frontend retains the bounded pages and windows it delivered. A File Tab owns
its route, its rows windows and its replaceable Preview window. Moving that Tab between
Panes or Editor Windows does not read the source again or create a Session; a
Preview Tool shown where it lands reads the Tab's page's rows only when the Tab
holds no window of them, as a shown Preview Tool does anywhere (ADR-0179).
Editor Windows receive owner projections rather than running another Workspace
reducer; the current same-origin connection shares their owner's WebContent
process and does not imply payload copies proportional to window count.
During a native tear-off reveal the window briefly measures only the released
Tab's band. The React projection clamps this transient viewport to the minimum
calculated by the pure Tool Dock Layout module, retaining requested placement
and the existing Tab instead of treating the animation size as a render failure.
An Editor startup failure displays its error independently of the successful
presentation callback; only the loading explanation waits for presentation.
An owning document's full reload retires its old warm and visible Editor
presentations at the native page-load **Started** boundary. The old document's
asynchronous `beforeunload` cleanup cannot be relied on to release the one warm
slot before the replacement document connects. This cleanup is owner-scoped;
neither another Workspace's Editors nor the replacement document's new warm
window are retired at **Finished**. Opener connections belong to one document
lifetime and are not reused by the replacement document.
In the pinned Wry Cocoa adapter, **Started** is `didCommitNavigation`, so a
provisional navigation that is canceled or fails before committing does not
retire the current document's Editors.
Closing an Editor Window by hand closes its Tabs through the ordinary Tab close,
one after another, then returns to the main window only the Tabs that could not
close (a queued or running Run's Tab, which is neither asked about nor
canceled; an Open that cannot be cancelled; a failed release), as Code-OSS
closes an auxiliary window's editors and merges back only the confirming ones
(ADR-0172, ADR-0180 decision 8). A window the owner takes away (Move All Tabs Back to
Main Window, a window that never received its Tab, the owner closing) returns
every Tab.

Native application-settings and capability-directory event callbacks use that
Owner realm as well (ADR-0120). A warm or visible Editor forwards through the
retained, exact-child bridge, admitting only those two names and at most five
subscriptions. Child stores keep their generated decoding and stable listeners;
projection reconnects do not reinstall these window-lifetime subscriptions.
Close/dispose unlistens once, including late installation, and reports cleanup
failure through the existing error surface.

A Run exists from acceptance, the Job's `submitted` (ADR-0180): it gets its
Workspace-wide number and its own Run Tab at once, queued or running with its
Cancel, and the Tab keeps its outcome when it ends. A successful Run publishes a
complete immutable Run into its Tab: common identity, provenance and coverage
envelope plus the shared framed result, presented for every plugin by the
shared Run page, its Properties and the Outline (ADR-0182). Its Run Evidence
lives in one place, its Run Tab (`evidence`, the same object as the Run's):
the Run page's views, the Outline and the offered addresses read it through
`runEvidenceOf`, `offeredRunAddresses` and `runProfileReading`. A failed or
canceled Run keeps its own page, number and record, and the partial evidence
it left, when it left any: it offers Plan and Profile, and its Results say it
has no rows; a submission refused before acceptance is not a Run
and stays beside Run on the editor page. The Session's Current Run is its most
recently accepted Run, whatever its state, retained separately even when its
closed record ages out of the Runs menu; its Run Records (open Tabs and at
most 100 closed ones) are presentation state with no evidence and end with the
Session. Default-plugin changes affect only new independent Open/Generate;
existing Sessions, accepted Jobs, Reopen, Open Latest and Runs retain their
producer.

Worker loss invalidates live scopes and late replies. File Tabs retain labelled
last-delivered evidence and become lost; a queued or running Run fails as
`workerLost` on its own Run Tab, unless its claim already passed the point of
no return (its Results, or a failed or canceled Run's state, decoded): such a
Run is delivering, and its claim settles it with what arrived; delivered Runs
remain readable without live Session I/O. Retry alone restores no File. Explicit Reopen obtains a fresh
Session carrying the SQL draft, the metrics checkbox and validated route intent,
with an empty Runs menu, and links the old Session to it so the old Run pages'
Edit SQL and Use this SQL reach the new editor. Open Latest creates a new
Session/File Tab the same way, without the link, and never advances an existing
Revision in place.

A Run Tab is the only Workbench reference to its result; closing it releases the
evidence and keeps the Run's record, and the Tab is not reopened. Removing the
final Workbench reference retires that ownership, and native Session release is
logically once. A successful result acknowledgement transfers payload ownership
to those Workbench objects and releases the Host's fetched raw bytes. The Host
keeps only an exact, bounded settlement receipt after the Window forgets the
settled Job (4,096 entries, 8 MiB accounted metadata, 120 seconds from first settlement;
FIFO eviction). Replaying it creates no new Session or generation binding.
Native Session/source authority remains separate. This removes the historical
owner-lived duplicate described in the [2026-09-26 measurements](research/parquet-plugin-sdk-acceptance-20260926.md#retention-resource-observations-and-s06-decision),
without claiming a constant process footprint or evicting visible Runs
([ADR-0163](decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md)).

### Navigation history model

`navigationHistory.ts` owns a bounded sequence of at most 50 locations,
including the current anchor. `workspaceNavigation.ts` projects exact Tab,
Session/Run and Route identities from the owner state and reconciles them
through the Workspace reducer. There is one sequence across the main window
and its Editor Windows, no persistence, and no source paths, descriptors,
payloads or extra Session references in its entries.

Explicit visits merge consecutive duplicates and clear the forward branch
only when they reach a different location. Close and layout fallback reconcile
the current anchor without appending a visit or discarding the forward branch.
Permanently removed Tabs/pages are pruned; closing and lost-route refusals are
kept but unavailable. Focusing an empty main window preserves history for
Tabs still held by its Editor Windows. An unknown page must never be replayed
as the landing page by route normalization.

Opening publication maps a visited placeholder to the exact File it opened or
focused, including the atomic existing-Session resolution and Retry paths.
Mapping does not renew the Open's original display intent after later user
navigation. Query success activates its new Run only while that original
intent is still current; background success still publishes a Run, and failure
or cancellation preserves a newer File Route. Returning to the same place does
not revive an older display intent.

A Run page's readings are addresses of its Tab (ADR-0182 decision 2).
Choosing one by its evidence control (`selectRunView`, the `run/view-selected`
action, which is also the entry ⌘1–⌘3 are to call, #658), by its toggle or by
an Outline row is a visit;
choosing the view the page shows is none. A Run with no delivered evidence
has no view to choose. A Run that ends on a nearer address of its own Tab —
its Rows for Batches it retained no summaries of, its executed phase for a
phase it did not retain (`resolveRunRoute`) — corrects that Tab's positions
to the address it shows; only showing another Tab is a visit. The view the
reader last went to on a Run page — by a choice or by Back and Forward — and
the address last shown in each view carry to the next Run Tab at its
acceptance (`RunPageChoice` in `src/workbench/runPages.ts`), as Workspace
presentation that is never persisted.

The Results address still names Rows or Batches for history, the Outline and
⌘1. Arriving at that address reveals the Run Results Tool through the Dock's
`view.reveal` intent, including a delivered Run whose resolved address is
Results. Pressing Results again reveals it even when the address is unchanged.
Its active state comes from the Dock's effective visibility: an open region
and selected Panel Tool, or an expanded Side Bar View. While Results is the
address, the editor keeps that Run Tab's last Plan or Profile reading, using
its preferred retained Plan phase first, then Profile when no phase is
available. That central reading and the Plan operator projection are
Tab-scoped presentation state; neither changes Run ownership, result claims
or the Workspace reducer's authority.

`navigationController.ts` projects the same reachable targets for the buttons
and execution. It begins a fenced replay, awaits the target's current window,
rechecks identity, capability and intent, then atomically commits the exact
Tab/Route and cursor. Only the existing retained-projection loader may follow;
replay never invokes an Open, live page/Preview read, Query or Generate.
Keyboard replay focuses the target panel without moving a SQL caret; pointer
replay keeps control focus. Titlebar arrows, Control+- / Control+Shift+- and
mouse side buttons use the same owner operation. IME, handled events and open
modal/menu/popover surfaces take priority.

The owner shares `navigationScroll.ts` memory with all its window projections:
at most 50 unique keys still referenced by history, and only finite nonnegative
main-content offsets. It remembers the latest offset for a Tab/page, not each
visit's full screen. `useNavigationScroll` uses actual resize notifications to
restore after delayed layout; new input or intent cancels the restore and
reader input saves the current position even if no scroll event follows.
If a native focus intent changes while the same moved page remains mounted,
the new projection reattaches restoration from its latest shared offset.
Closed/evicted keys cannot be revived by late callbacks. Table internals, SQL
selection, Preview and Tool layout remain outside this memory.

Native focus keeps the existing Workspace ownership and hidden-spare guards.
The existing `focus_workspace_window` command accepts generated
`FocusWorkspaceWindowRequest` under `request`, with `nativeLabel` and nullable
`focusRequestId` (1–64 printable ASCII characters when present). On the AppKit
main thread, the synchronous `NSWindowDidBecomeKeyNotification` observer
captures that origin inside the focus operation's scope; the outgoing
`WorkspaceWindowEvent` optionally includes the copied ID. Delivery from the
main thread is queued asynchronously on its serial dispatch queue, preserving
capture order and avoiding re-entry into Wry's borrowed window map when AppKit
reports focus during window closure. The copy outlives its dynamic scope;
no later delivery reads the current focus request. Ordinary focus and
Closed events have no ID. Installed observers replace duplicate delayed Tao
Focused reports and are removed at window destruction. The renderer ignores
programmatic reports regardless of arrival order; only its current replay may
commit selection. It does not infer origin from a pending target or timeout,
and native realms do not also treat DOM focus as another owner report.
Legacy focus requests use a null ID and retain their behavior. The new field
is presentation correlation, not authority; permissions and owner-derived
window validation are unchanged.

The rules implement [the navigation decision](https://github.com/prisena/prisena/issues/538).
Fresh native acceptance, including any blocked cases, is recorded separately
in [the implementation checks](research/navigation-implementation-acceptance-20260930.md).

### Query keys and the Query menu

The Query work surface's keys ([#658](https://github.com/prisena/prisena/issues/658))
are decided in one pure module, `src/workbench/queryCommands.ts`: the key
table (⌘↩ Run, ⌘. Cancel Run, ⌘1–⌘3 Results/Plan/Profile, ⌘F and `/` the
current view's search), which commands the active Tab offers
(`queryCommandAvailability`, read from the same binding state its buttons
show), and what a key or a menu entry decides. Commands run through the Tab's
own `SessionActions` (`runQuery`, `cancelQuery`, `editSql`, `useRunSql`) or its
Workspace's `selectRunView`, so a key, the page's control and the menu entry
are one action with one scope. `src/workbench/runEvidenceViews.ts` is where a
key or menu entry meets a Run view: all three views are offered on a Run page
whose Run delivered evidence (`runAddresses.delivered`), and choosing one is
the same `selectRunView` the page's evidence Tabs and the Outline take.

Each window's Workbench installs one window-level, bubble-phase key listener
(`installQueryCommandInput` in `src/components/workbench/queryCommandInput.ts`),
as Back/Forward does, acting on that window's active Tab; an Editor Window has
its own. It shares `keyboardShortcutYield` with Back/Forward: IME composition
(`isComposing`, keyCode 229 or an open composition) and an event a component
already handled win, then an open overlay
(`src/components/workbench/workbenchOverlays.ts`): a dialog, menu or popover,
or the SQL editor's open completion list, the first before the second. The
overlay takes the key: ⌘. dismisses it as Escape (a modal `<dialog>` receives
its cancel, any other surface an Escape keydown at its focused element, the
completion list an Escape keydown at its own editor's content, focused or
not), ⌘↩ dismisses the completion list too, and no key acts behind either. Back/Forward yield to a dialog, menu or
popover only (#658 left them unchanged), so they keep working with the list
open; an editor they put away retains no open list. The list counts only
while its tooltip meets the viewport: with the caret scrolled out of view,
CodeMirror keeps it open but parks it at top -10000px. The SQL editor's
keymap omits CodeMirror's Mod-Enter, so ⌘↩ reaches the listener unhandled and
inserts no line: with the list open the first ⌘↩ closes it and the next runs.
Its completion sources (`withoutWordAsTyped`) never offer the word as typed —
a keyword or unquoted name ignoring case, a quoted name exactly — and a word
typed out in full as a keyword or a schema name offers only options that go
on from what is typed before the caret (`DESC`, `DESCRIBE`; `"Fare`,
`"Fare_Amount"`) or write it otherwise (a column `Open`, which unquoted SQL
reads as `open`, as `"Open"`), also while the reader types on, so a finished
word leaves no list open unless one of those remains. Ctrl-Space keeps every
option but the word as typed. ⌘F stays CodeMirror's. A
view marks its own search with `data-run-view-search` (the Plan Map's field),
and ⌘F or `/` (outside a text field) focuses the one around the focus, else the
first, in the active Run Tab's panel.

The native Query menu (`src-tauri/src/query_menu.rs`) sits before the Window
menu with Run ⌘↩, Cancel Run ⌘., Results ⌘1, Plan ⌘2, Profile ⌘3, Edit SQL and
Use this SQL. One owner per key press: the WebView listener prevents the
default of every ⌘↩, ⌘. and ⌘1–⌘3 it sees outside composition, acting or not,
so WKWebView never re-sends the key to the menu and an accelerator cannot run
a command twice; accelerators act only on a key no WebView took. Choosing an
item emits the generated `QueryMenuEvent` with `emit_to` to the frontmost
window's Workspace owner, naming the Editor Window when one was frontmost; the
owner hands it to that window's realm (the Editor Window host's
`queryMenuCommand`), whose Workbench decides it exactly as the key: an open
composition keeps it (so the accelerator of a key the input method took cannot
act) and an open overlay takes it. The owner reports the entries its focused window's active
Tab offers through `update_query_menu` (generated `QueryMenuStateRequest`, at
most seven closed entries, deduplicated and serialized by
`src/nativeQueryMenu.ts`); the shell keeps one report per owner, applies the
frontmost owner's on every report and window focus, greys every other entry
and never hides one. The command carries no source, Session or window
authority, refuses an Editor Window label and needs no Tauri permission:
application commands are allowed without a capability entry, and none was added.

### Editor Tab presentation

Each Pane's 32px Tab strip sits above its 22px Structural Breadcrumb, drawn
as Code-OSS 1.139.1's connected editor Tabs. The strip has its own colour and
no rule. The selected Tab is the route and content surface itself, from the
strip's top to its foot under a 5px cap, flaring into the route row through
5px concave shoulders; nothing outlines it, and the first Tab starts at the
strip's edge with a straight left side. Unselected Tabs are their labels on the
strip, filled only under the pointer. Keyboard focus is a separate inset ring,
and an inactive Pane retains a quieter selected Tab. The strip scrolls
horizontally when names cannot fit, keeping the current Tab reachable. Tool
Tabs are not connected; see the next section.

An accepted Run Tab opens after the last Run Tab of its file in the
submitting File Tab's Pane; when that Pane has none, it opens immediately
after the File Tab. A file's Run Tabs are those whose editor is the
submitting Session (`editorSessionFor`): its own and, after Reopen, the
replaced Session's, so the successor's first Run follows the earlier Runs
rather than landing between them and the File Tab that took the lost one's
slot. The strip stays on one line, converts vertical wheel
movement into horizontal scrolling and scrolls the active Tab into view.
Inactive Run Tabs keep the compact Run N title, with the full SQL in hover.
Such a Tab is as wide as its number, state glyph, error badge and Close or
Unpin slot need ("Run 1,234" included), at least 120px and at most the Tab
width limit, and does not shrink: a crowded strip scrolls instead. The active
Run Tab shows its number and SQL excerpt within the limit.

Only Run Tabs can be pinned. Pinning changes no placement or ownership:
`pinned` is frontend Tab state, follows Pane and Editor Window moves, ends
when the Tab closes and is never persisted. A pinned Tab's close button
becomes an Unpin button, in view at rest and dimmed like a disabled Close
while its Session closes; its menu still offers an explicit Close. Every
batch close leaves queued, running and pinned Runs.

A Run Tab's context menu keeps the Pane-wide Close, Close Others, Close to
the Right and Close All group, then adds Close Other Run Tabs, Close Run Tabs
to the Right and Close Failed and Canceled Run Tabs for that Session in that
Pane, plus Pin / Unpin, Use this SQL and Copy SQL. The editor's Runs menu ends
with Close Failed and Canceled Run Tabs and Close All Run Tabs for the whole
Session, across Panes and Editor Windows. Its list scrolls under a fixed
caption, and the two batch closes stay at its foot, after the list in
reading and focus order; the menu keeps to the height its popover has on its
side of the trigger. Run batch counts and targets come from the
menu-opening snapshot; zero-count actions stay disabled. Every batch action,
in either menu and in the Pane-wide group, names the Run Tabs in its scope
that it leaves open — queued, running, pinned, or held while the Session's
last Query settles; one whose Session is already closing is not named — as
"Kept open: Run 3, Run 5". The words are the action's hover text and, through
`aria-describedby` to a hidden element, its accessible description, so a
screen reader reaches them on a disabled zero-count action as well. Arrow keys
pass over a disabled context-menu item, as upstream's menus do. The owner
checks live eligibility before closing each selected Tab, so a newly
protected Tab stays. Long context menus retain a viewport-bounded internal
scroll area, with keyboard navigation reaching their last action in a short
Window. Batch closes ask no confirmation and cannot be undone; each closes
through the ordinary ownership path, releasing evidence and retaining its Run
Record. There is no automatic closing, limit on open Runs or warning for
opening many Runs.

`src/workbench/runTabActions.ts` owns the batch selection rules for both
menus: `runTabCloseScope` (the Run Tabs an action addresses),
`runTabCloseTargets` (those it may close) and `runTabsLeftOpen` (those it
leaves). A Run Tab's menu applies them to its Pane's Tab bindings; the Runs
menu applies them to the Session's `openRunTabs`, which the Session's Query
projection builds from the same Tab state. `closeRunTabsInTurn`
(`src/workbench/closeRunTabs.ts`) closes a menu's choice one Tab at a time,
asking `runTabCanBulkClose` against the current Workspace before each.

Tabs keep their source-provided names. When equal titles in the same strip
refer to distinct source paths, the Tab and its overflow entry show the
shortest distinguishing source context. This is display-only: the full source
path remains in the tooltip; Session/Revision identity and duplicate Session
ordinals are unchanged. Context gives space to the filename as the strip
narrows; very narrow Panes omit the inline suffix while the tooltip and overflow
menu retain it. No source path is resolved or read to construct the label.

The Query editor page, a File Tab's Query route, measures its own page with
size container queries, not the Window (#659 Q5): a Pane beside both Side
Bars, an Editor Window and a split follow one rule. Its header keeps the
metrics checkbox and Run, or Cancel while the Current Run waits or runs; its
Current Run line never wraps and never clips; and its SQL surface keeps three
visible lines, 48px inside its border with 16px lines in a page under 240px
tall. A 342×147px page fits the minimum 400×270 Window without scrolling when
the Tool Panel is closed. Only a shorter Pane scrolls the page, through the
existing `session-page-scroll` host and its route-owned scroll memory; the
header sticks to the top of that host, so Run and Cancel stay in view first,
a restored offset included (Q4).

Below 576px of page width the binding summary goes, its bindings kept in
keyboard-accessible help; Run and Cancel draw only their marks, their words
kept as accessible names beside their titles, and Cancel's mark is the stop
square (`workbench.stop`), never Close; and the Current Run line drops its
duration, its name while Go to Run N carries it (D2), and the words of SQL
changed. Below 320px the Query heading leaves the header but stays the page's
heading for assistive technology, the checkbox reads Metrics while its
accessible name stays Collect metrics, and the Runs menu's trigger shows only
its count. A band sets only the line's floor:
`src/components/query/editorGiveWay.ts` measures the line and takes further
steps in D1's order until its status fits — the idle line's explanatory
clause, the duration, the name beside Go to Run N, the words of SQL changed,
of the Runs menu and of Go to Run N (each down to its mark), the Runs count,
and last the name even without Go to Run N — so "Run 1,234 Succeeded" is
never cut in any band. The Run's state never gives way, and a name or
duration that does stays in the status's live-region words and its title.

A refused submission's full alert sits above the SQL. Below 576px, below
240px of height, or wherever the full alert would push the run line past the
page's foot, the refusal instead takes the run line's left over the Current
Run's state (Q3, Q4): one ellipsized reason, whole in its title, and a
details button after the SQL in reading order. Its one alert is announced
once; crossing between the two forms moves keyboard focus to whichever
control is drawn and closes details whose button went. The page's popovers
keep to the room Radix measures beside their triggers and scroll inside, and
a narrow Runs menu stacks each row's SQL under its facts. A lost Session's
Reopen banner flows above its retained editor, which takes the rest of a tall
Pane and never less than the 147px minimum-Window page.

A Run's page measures itself the same way (#651 layout E, #659 D1–D3, #656
scenario 37): the `.run-page` section is its own container and owns its
insets in both its flowing and its filling form, so its bands are the page's
576px, 380px, 320px and 300px of width and 240px of height in any Pane, Editor
Window or split. Its head line — the name, the status (the state's light and
word, the duration or a pending Run's clock, the Capture Outcome's word) and
the actions beside it — never wraps and never draws past its box; its inline
padding holds the light's halo. Below 576px Cancel draws only its stop mark,
its words kept as its accessible name and its title naming ⌘.; Edit SQL never
gives way. Below 320px the page's side insets narrow to 10px and its gaps
tighten. A band declares its floor as `--run-page-give-way` on the page's
layout, and `src/components/run/runPageGiveWay.ts` measures three lines and
takes further steps in order until each holds whole, as `data-give-way`, then
gives back, latest first, every earlier step the last one made room for (a
218px running page that gives way Use this SQL keeps its name): the head
gives way its duration, then the capture word, then the state's word (the
light stays), then the name, and last Use this SQL; the evidence Tabs give
way their counts (the floor below 380px, and on a short page below 576px),
then their marks (the floor below 300px), then, where the actions sit beside
them, Use this SQL; the folded SQL's line reads SQL for "SQL · metrics off".
It measures again when the page's size, its Run or its fold changes, when
fonts load, and when a pending Run's clock gains a digit. What gives way stays
reachable: the facts in the status's live-region words and its title
(`Run 3 · Succeeded · 1.84 s · metrics not kept`), the capture again on
Profile's Tab, the state and name on the Run Tab and the name as the page's
heading for assistive technology, the counts in each Tab's name and hover,
and Use this SQL in the Run Tab's menu, the Query menu and the editor's Runs
menu. Below 240px of height a page with evidence gives its head and folded
SQL to the evidence and sets its actions beside the Tabs; each view keeps its
toolbars to one compact row. A failed or canceled Run's reason does not fit
beside its views there, so that short page scrolls under one stuck row of
Tabs and actions, keyboard focus scrolled clear of it, its view keeping
100px; a page without evidence flows and scrolls with its actions first.
Profile keeps a 240px reading surface, as Plan's Map and Raw do, scrolling
inside its view on a shorter page, and an inspector shorter than its head and
bar scrolls as a whole. Below 760px, where the tree sits over the inspector,
the tree's toolbar and the inspector's bar keep one line each, the
operator's label folds to one line (keyboard focus unfolds its scrolling
three-line block, and its hover holds it whole), and the tree takes 34% of
the height and a reading 30% of the inspector's, so beside both Side Bars
the inspector's body keeps 96px or more; a resized Pane
no longer scrolls the tree back to its selection. A narrow tree row drops
whole, onto a hidden line, what its label cannot hold: its reading's rows and
summed time, then, once its name has ellipsized, the operator's id and repeat
mark, and last its share's percent beside the bar, each kept in its row's
hover; the heat cells' focus ring is drawn inside their grid. Plan's toolbar
follows its Pane, not the Window: four phases and the view's controls need
about 1,040px on one row, so below a 1,080px Plan Pane the phases take a row
of their own and the controls the next; beside the phases the controls keep
their width and the phases give the room first. Below 360px the evidence's origin is its dot, its words kept as
its name and leading its hover, and below a 410px Map its path's title gives
way, kept as the path's name and its hover. Readings that ellipsize keep
their whole words in hover: phases, coverage lines, the Map's status, the
quick look's operator and attribute names and Profile's count. The browser
regression `tests/browser/run-page-give-way.html` draws the production page
at these sizes and states and reads every word it draws.

Owner-visible assumption, correctable at acceptance under #659 D3, which lets
the values move while the order holds: the first width boundary is 576px, not
the 420px that #659 and #656 Q4 carried from the prototype, because the
English run line needs about 531px for its status, Go to Run N, SQL changed
and the Runs menu. 320px and 240px are unchanged. D3 shares the first
boundary with the Run page, whose give-way uses the same 576px: Cancel's mark,
and a short page's Tabs dropping their counts where #651 said 420px. Run and
Cancel drawn as their marks below 576px and the Runs count below 320px go
beyond #659's table; they were taken as recommendations in the review of
#669. The Run page's own measured steps, Use this SQL leaving a line that
cannot hold it (at 400×270 with the editor's SQL changed, the Tabs' marks
coming back once it has gone), its 380px and 300px Tab floors kept from
#678, and its 240px Profile surface go beyond #651's defaults by the same
rule: nothing wraps, nothing is cut, and what gives way stays reachable.

Owner-visible assumption, correctable at acceptance: where a narrow or short
page cannot hold a view's toolbar, the toolbar scrolls sideways in its own
strip rather than give way its controls — Plan's phases, its controls below
1,080px and its Map path, Profile's toolbars, facets and inspector bar, and
on a short page every view toolbar — as Plan's phases and Profile's facets
already did. A strip cuts the words at its edge at rest, so that edge fades
while more lies beyond it (a scroll-driven animation; an engine without one
draws no fade rather than a wrong one), and keyboard focus scrolls a control
clear of the fade.

### Panel Tool Tab presentation

Tool Tabs are buttons, not the Editor's connected Tabs. Their 32px row is
part of the region's card, with no strip colour or rule of its own. Each Tab is
a 32px hit target holding a 24px pill inset 2px from its sides: the selected
Tab's pill takes the list selection colour and foreground, a hovered Tab the
list hover fill, and the rest show only their icon and label in the panel
title's inactive foreground. Keyboard focus rings the pill. A Panel docked to
either side, and a tabbed side bar, use the same presentation (Code-OSS
1.139.1 pane tabs).

The default layout docks Properties and Plan operator in the Secondary Side
Bar and keeps Preview, Physical entries, Selected bytes and Run Results in
the bottom Panel; Reset Layout returns to it. Eight Tool Views are fixed:
Explorer, Outline, Properties, Preview, Physical entries, Selected bytes,
Run Results (`runResults`) and Plan operator (`planOperator`). A window starts from the remembered layout when the
layout module accepts it (`restoreWorkbenchLayout`), else the default. The
empty startup Welcome closes every Region over that request without rewriting
it (`transitionMaskedWorkbenchLayout`): the first Tab opens the remembered
Regions, and a Region the reader opens meanwhile leaves the Welcome alone. A
Workspace window hands its request back to `src/workbenchState.ts` about
400 ms after the last change. An Editor Window starts from the layout its
owner requests when the Editor Window's Workbench mounts, asked through the
opener's Editor Window host, and keeps none of its own.

The pure layout projection distinguishes unassigned regions from regions whose
assigned Tools are inapplicable to the active Tab or reader-collapsed. Explicit
region visibility and requested size remain intact (ADR-0035). The adapter
states inapplicability and offers the existing `region.toggle` visibility intent;
a genuinely empty region, and any empty region during a Tool drag, retain the
drop invitation. A Run Tab admits Explorer, Outline and Properties, plus Run
Results after delivery and Plan operator while its central single-phase Plan Map is shown.
Run Results resolves only that active Run Tab's immutable producer-bound
snapshot. Opening its Results address reveals that Tool in its current
region, and selecting a Plan operator reveals Plan operator; the Dock alone
decides their placement and effective visibility. Mounting either Tool makes
no read or refetch. Neither Tool hides a region when it becomes inapplicable.

`ToolPage` contains Preview and Physical entries on that continuous
neutral surface. Its subject uses the Document's identity grammar
(`AccountSubjectBar`): a 30px emblem tinted in the Tool's tone (data for
Preview, the Page level for Physical entries), the Tool's kind as an eyebrow,
and the subject's name as an `h2`. The name is the one the page's subject bar
gives: the file's name on its landing page, else the page's title. It never
depends on which read opened the Tool. A kind or source the name already says
is omitted, and an empty or ready page states one short line or its reads,
never an explanation (ADR-0175).

On a Run Tab the Properties Tool's subject is the Run (ADR-0182 decision 3,
`src/components/run/runProperties.tsx`): an identity line with its number
(its exact handle in hover) and, for a remote read, its access tag with the
cleartext warning, then the file it read with its Revision, access and remote
requests and bytes; the bounds that limited its Results, each marked where it
held them back, and any truncated cells; its Table Bindings, resource
reservation and engine settings; and its handle. A delivered Run states only
the target its own evidence names; a queued or running Run states what is
known so far, the file and Revision its Session reads. It repeats nothing
the page states — name, state, duration, row and metric counts, SQL,
coverage line, capture — reads the same on every view, and never follows a
selection.

The Selected bytes Tool is not a `ToolPage`: it speaks the Properties Tool's
grammar (ADR-0158), sharing its balanced list (`PropertiesList`), with an
identity line naming the view, the selection's offsets and the page, and
groups tinted in the hue of the part that holds the selection (ADR-0178). It
is offered only while the Tab shows a page's Bytes page whose page holds its
bytes, and entering that page reveals it. The selection is one byte or a
span (`ByteSelection`, an anchor and the byte the reader is at); its
readings are exactly those its length holds (`readSelectionAs`). The page
and the Tool share one presentation-only channel per Tab
(`src/workbench/documentBytesSelection.ts`): the page publishes its view, the
selection's first and last bytes and its first 64 bytes
(`MAX_SELECTION_BYTES`), `null` for a byte not read yet and none for a view
the producer cannot read; the Tool's one request, selecting a span (a header
field's bytes), is carried out by the page as the reader's own selection.
The channel holds no window and performs no read.

Loaded Preview places that subject and its controls at the top of the left
context rail, with no global header row above the work area. The right Arrow
table uses the full work area height. These split pages have a
10px top inset and no bottom inset; the rail's text sits on the Document's
15px edge, and its fact bands reach 6px past it. The work area's text starts
12px from the seam, matching the rail's trailing room. One resize separator
divides context from content. Physical entries has no rail: its subject header
sits over its accounts, which scroll inside the Tool, so the deepest account's
whole window stays reachable.

The rail's facts are a two-column ledger: muted terms in a column sized to
their words up to 36% of the rail, then values at reading size, one line each
in rows at least 24px high with alternating faint bands; a term or reading
too long for its line ends in an ellipsis, its words its tooltip (ADR-0175).
Preview states what its rows are — the page's own rows block names them, and
a read through a link to another subject names that subject by its scope
trail, cut in its middle — its columns and notes, and its range only where no
Pager states it; the Revision is the Properties Tool's. The metadata rail's
visibility and width and the metadata columns are remembered presentation
choices (ADR-0173), kept across Tab and Tool remounts, windows and restarts. A compact strip keeps the restore
control reachable and focused while the rail and separator are hidden.
The metadata choices are a segmented strip, grouped as
"Metadata display" where Preview adds Metadata columns; each toggle keeps one
accessible name and states its choice with `aria-pressed`. Below a 270px rail
they keep one line as icons. When metadata is hidden, a 40px strip keeps the
emblem, the Metadata toggle and, in Preview, Metadata columns as icons; the
context and separator disappear, and the strip remains beside the data at
narrow widths. Every table in a Tool draws a hairline between its columns, so a
value set from the start after a number set to the end never reads as one
figure.

Empty and ready `ToolPage` surfaces retain the full-width subject header, a
12px bottom inset and a 10px gap below the header. Preview's ready surface,
which offers its read, appears only for a remote source; on a local one the
Tool starts in the loading state of the window's own frame (ADR-0179). A
refused or failed window is stated in the work area in the same typography;
only a failure takes the danger colour. In the Panel, Properties takes the same 10px top and 15px side
margins and keeps its one-line Panel subject (a 22px emblem, its kind and an
`h2` name, then only a remote access tag, an exceptional provenance or a read
in flight) above its balanced list; docked in a Side Bar it keeps the Side
Bar's surface and margins. Loading remains on the page's surface, with no
raised popup or nested frame.

A short page scrolls so its header, controls and evidence remain reachable.
At Tool widths up to 460px, a visible context rail stacks above the content:
the context takes the height its readings need, the work area at least 260px,
and the stack is not stretched to the page, so the page itself scrolls rather
than a box inside it, in the Panel and in a Side Bar alike. The separator is
hidden; one section rule divides the two. Physical entries, which has no
rail, sets its subject header over its accounts at every width. Without a seam the work area's text shares the
rail's 15px edge, and bands and the table reach 6px past it on both sides. A hidden rail without a header leaves one content
track; one with a header retains the compact strip. This is internal
presentation, not a new Dock size bound. `ToolPage` owns no evidence, reads or
lifecycle state, and the fixed Tool Dock Layout interface continues to own
placement, visibility and dimensions.

## Evidence and source/output authority

Open publishes only after required capture and validation complete. Retained
structure pages, outline listings and Quick Look projections do not reread a
source; navigation projects only those. Rows windows and a live page remain
bounded live reads, run only from the reader's explicit action. A projected
page may name a detail read (ADR-0160), a bounded live read that completes
it: the Workbench runs it when a File Tab shows the page on a local source,
and only on the page's Read on a remote one, so remote structure navigation
still performs no network I/O; the retained projection stays drawn if it
fails. A physical Parquet Page reads its Page detail this way.
The Page detail states the Page's bytes whole, as stored and, for a
compressed Page, decompressed (ADR-0178): the detail read returns each view's
first 16 KiB window and the Page header's fields, which `page_header.rs`
records by decoding the header bytes that window holds a second time, and the
Page's Bytes page — the page's File Route with `view: "bytes"`, which every
Tool, the Outline and the detail read follow as the page itself, and which
fills its pane as the Query editor does, its grid the only scroller — reads
any other window through `parquet.page-bytes`, a live read the WebView addresses
by the view's Worker-minted request and a window ordinal of the fixed grid,
never by a file offset or byte range. It is not an arbitrary byte-range
reader: the Worker reads only inside the Page its retained inventory places
and refuses a window the view does not have, and the block holds at most 32
windows. A producer may instead serve a captured byte view through its
retained projection ([ADR-0193](decisions/0193-allow-retained-byte-window-projections.md)):
the same request/window validator uses one framed projection, no source I/O
or Job. Only live windows wait for a running Query; retained windows still
require the owning Tab/Session and producing Worker epoch.
Where the reader was on a Bytes page (`src/workbench/documentBytesPlace.ts`)
is presentation only: the view, the selection and the top row for the 64
most recent pages, never bytes. A Parquet Session folds every leaf
column's storage across its Row Groups (bytes, values, nulls, codecs,
encodings, index presence) from the retained footer the first time a Schema
page is projected and keeps it for the Session; the fold is bounded by the
leaf count and is not part of the Open's retained account. The target's Quick
Look projection derives the file's layout from the same retained footer with
no source read, in at most 512 byte regions (ADR-0156).

A local Session reads the file the Host opened for its Open, through the
delivered descriptor; its Revision witness is that descriptor's `fstat`
(device, inode, length and modification time), not a content hash or a byte
snapshot. A file renamed over the path leaves the Session on its object; an
in-place rewrite that restores length and modification time evades the
check. Evidence already retained remains attributable to its old Revision;
live reads fail when the object changed in place. Query fully drains execution while
retaining bounded rows and batches; its plan phases and metrics are its Run
Evidence segment's, bounded by the per-Run budget. Counts, captured collections
and unavailable/truncated evidence stay distinct.

Directory-backed local source mechanics additionally hold a source-lifetime
read-only sandbox extension for the exact accepted root (ADR-0189). The Host
couples descriptor and token preparation and checks their path/device/inode
binding around issuance. Token transport preserves the issued UTF-8 bytes
(nonempty, no NUL, at most 2,048 bytes); whitespace and non-ASCII are opaque
content, and native system consumption remains mandatory. The Worker performs
bounded no-follow member opens and complete immediate-directory listing through
the delivered FD. Directory
observations are not table Revisions: each returning table plugin must bind
its format-native Version/Snapshot and exact member closure. Recognition,
metadata selection and table adapters remain separate migration stages.
The native immediate-listing helper caps raw work at 16,384 entries including
dot entries, retained entry/name capacity at 4 MiB, UTF-8 names at 255 bytes,
relative depth at 32 and relative paths at 4,096 bytes. Callers can narrow
these fixed ceilings. It uses an independent directory offset, exact
cancellation/deadline checkpoints and before/after directory witnesses,
returning a complete listing or failure. No iterator/cursor crosses a native
or WebView boundary, and this is no table-wide or process RSS allowance.

Source paths enter through native pickers or authorized discovery. The frontend
submits scoped references and structural intent, not replacement paths, object
keys or byte offsets. The planned remote source uses the Host's
[Storage Access Layer](#storage-access-layer).
[S3 remote reading](S3_REMOTE_READING.md) records the paused implementation.

Generate receives one native create-only local output grant, its parent
delivered as the directory descriptor the Host holds (ADR-0166). The Worker
stages, validates and publishes the complete selected output set with no
overwrite, only relative to that descriptor.
Opened sources and Query remain read-only. Published output belongs to the user
and is not deleted when a Tab, result or Worker retires. Worker loss can leave an
explicit unknown publication disposition; Retry never regenerates a batch.
The Host retains one current output action binding per Window. See
[Data Generator](DATA_GENERATOR.md) for writer and publication semantics.

Directory recognition and explicit metadata selection follow
[ADR-0190](decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md). Source-v10 directory
rules use 1–4 literal file/directory markers (512 UTF-8 bytes, four components,
128 bytes per component), with no-follow positive/negative observations and no
content reads. They identify candidates; source grants and table Revisions
remain separate authority. The native `tableWithMetadata` picker accepts one
explicit contained root/metadata tuple, or resolves a live opaque Explorer
Root/Entry/generation and asks only for metadata. A canceled chooser cannot
install a late source; pending cleanup refuses prepared/dispatched Jobs.
Common Document file size/source time are optional omitted facts; Session
opening time remains a separate required publication fact.

`prisena-plugin-sdk::local_table` captures immutable descriptor-backed table
inputs without format semantics. It retains exact metadata bytes, complete
namespaces and member witnesses, with no ambient filesystem fallback. Any
capture failure poisons publication. `finish` verifies every observation;
a frozen input later verifies only required namespaces/members with a fresh
Job runtime. Discovery observations establish the Open recipe but are not
rechecked to select a newer Version. Required members may only be upgraded
from discovery. A retained byte projection performs no I/O; a bounded member
read fences the held descriptor before/after each 64 KiB quantum, accounts
actual delivered source bytes and keeps its working reservation alive through
the last returned `Bytes` clone. No frozen input retains the Open runtime,
Job context or deadline.

SDK ceilings are 64 listings, 65,536 aggregate raw entries, 512 members,
1 MiB per metadata member, 8 MiB metadata total, 4 MiB retained paths,
517 descriptors and 1 MiB per explicit read, in addition to the runtime
no-follow tree ceilings. Adapters may tighten them. Directory listing and
member-open temporary descriptors are admitted before opening; the final
retained audit independently measures the frozen input contribution.

The normal Iceberg metadata factory source now selects a finite Complete path
or labelled JSON compatibility from the same once-captured leaf inspection.
This finite ordinary-Open path has component, App and confined Worker
evidence at f985. The table plan records the tested feature composition
and published integration. [Current integration status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)

The admitted V2 flat/unpartitioned profile follows only the current Snapshot local list and
manifest metadata under the explicit `NativeZlibRsDeflateV1` Complete policy.
That policy admits Null and strict raw Deflate from the same captured Header;
Snappy/Zstandard/Bzip2/XZ remain unsupported even when compiled. The original
Open control prepays the existing codec prepass and independent checked-reader
state before construction. Schema, Values, official normalization, owning
failures and retained response aliases retain their original payments. The
recorded component reuse and f985 App chain bind this finite profile.
Other V1/V2 declarations retain the JSON path.
Complete selection never falls back after bad references, codec/constructor or
publication failure. Open holds admitted data/delete descriptors; payload bodies
are read only by their separately admitted logical Preview/Query. Both stores
share one SessionAdmission; the metadata-only retained facts contain no original
Open Job/control/deadline. The actual Open receiver owns encoded bytes before
original W drains and unchanged audit/final source fence/seal publishes.

The JSON compatibility path uses no listing. It captures one explicitly
selected regular JSON member under the Host-delivered table root, with a 64 KiB
source ceiling. `prisena-iceberg` owns bounded JSON admission and immutable
declarations; it has no filesystem or official Iceberg/provider dependency.
Lexical scratch pays 256 bytes per actual source byte and drains before semantic
construction. The semantic quote covers 2,048 bytes per admitted syntax node,
four times encoded source strings, inline inspection storage and one reusable
field-ID Vec bounded by the admitted node count; it refuses above 16 MiB.
A final independent capacity audit precedes sealing. The native 32 MiB working
ceiling is not an unconditional constructor bill; actual quotes are reserved.
The retained SDK raw Arc is counted once. Open's landing Document construction
reserves its working quote before its initial allocations. That Open quote
supplies no reservation for later retained raw projections. Original covered
admission and the metadata descriptor remain until the last covered alias.
Retained projections perform no I/O. Generic tables page 32 declarations.
Captured source windows stay at most 8 KiB with original byte offsets and UTF-8
boundaries. Representable windows retain original UTF-8 JSON. A window with
legal DEL/C1 bytes that fail Code's text policy instead uses explicitly labelled
continuous lowercase hex: two digits per source byte, at most 16 KiB. A constant
assertion binds `2 * RAW_WINDOW <= MAX_CODE_BYTES`. Each call bounds that one
String plus its fixed page/navigation and bounded serialization under the
existing 2 MiB response cap and retained-operation concurrency. These are
explicit output/temporary bounds; no new retained reservation or changed Open/
Session account is claimed. A declaration containing a parsed float
is unavailable as a parsed table projection; its original bytes remain in raw
JSON. Exact signed/unsigned integer projections retain their renderer bounds.
Locations/history remain declarations on this JSON path. The Complete path
uses an initial130-member/133-descriptor inventory,8MiB total metadata source
bytes,64KiB selected JSON and1MiB referenced OCF members; retained/working caps
remain16/32MiB. JSON Sessions also carry that inventory bookkeeping. Complete
retained pages use the actual source-free projection account through the final
encoded/framing alias. Their eight-record/512-byte windows coexist with funded
legacy32-record/raw pages. Legacy prior quotes include skipped-key clones and
full declaration serialization before truncation. No source read/old Open
control/second semantic tree funds these projections. The legacy JSON-only
projection behavior and prior source-bound acceptance remain distinct. No
latest-file discovery, data/delete body or ordinary row provider is admitted. The
[leaf guide](../crates/prisena-iceberg/README.md) owns exact syntax/known-integer
bounds and absent/null/empty semantics. Earlier automated checks remain bound
to267f430b and the corrected raw8dc8fbb6/test-onlya9ec61e9 follow-up. Checks on
main6fa21acf at984db983 pass workspace/strict/the26 Worker matrix/wire/registration/
format. The [scoped native record](research/iceberg-json-native-verification-20261024.md)
binds confined/functional native, three-theme hex, mutation/refusal/recovery,
Parquet and normal cleanup to the new305cd0f5 pair. A separate third cohort at
that same pair passes native400×270 presentation and normal cleanup. A fresh
37454827/main638 pair separately passes exact selected-member Open, raw
UTF-8/hex and Parquet COUNT/Plan/Profile/retained-Run/same-cohort-FD/normal-Quit
smoke, plus confined Parquet7/Iceberg2. Its raw screenshot is800×540 pixels,
not a new macOS geometry measurement. These checks supply no full read-only
Iceberg acceptance.

The Delta metadata adapter tightens these for one complete `_delta_log`
listing, at most 64 actual JSON tail commits, 32 checkpoint parts, 32 sidecars
and 128 captured metadata members. Open selects one complete checkpoint
instance at or below the fixed Version, then its contiguous JSON tail; without
a base it requires JSON 0..V. Exact sidecars come only from the admitted
manifest's fixed `_delta_log/_sidecars` descendants. They are captured through
SDK source authority without a whole-sidecar-directory scan or ambient stat.
Root/part captures compare the complete listing witness before reading.
The SDK's captured-member witness getter returns the held observation with
zero I/O; it does not substitute for the final verification fence.

The native input's bounded listing/selected-member scratch has an explicit
working reservation within the existing 8 MiB transient allowance. After
computing Revision it consumes itself into the remaining SDK capture, dropping
scratch before the Document's 8 MiB guard. Document encoding precedes the final
capture finish fence, combined raw/semantic/Session audit and single seal.
Revision binds root label/log-directory identity, Version, complete recipe
topology/order/roles/part/encoding and selected witnessed bytes, with no
acquisition ID or clock nonce. Discovery hints and new commits do not retarget
a published Version. Retained pages and byte windows read no source. No
data-file, deletion-vector/CDF payload or row provider is admitted here.

An internal gated strict active-data strategy
([ADR-0205](decisions/0205-bind-gated-delta-active-data-source-closure-at-open.md))
has strict in-process source verification and separate normal-factory native
regression at `fa33a003`, including File/Run release and normal Quit, recorded in
the [scoped acceptance](research/delta-held-data-native-acceptance-20261024.md).
At that historical checkpoint the factory kept metadata-only behavior; strict
test-support exercised the same Open path. Pure candidate
classification precedes active Add descriptor binding in the existing joint
128/133 profile. Original paid/audited shallow recipe/Add IDs live in the same
covered Session, and required data witnesses join the strict source revision.
Case aliases and actual metadata/hint object aliases refuse data roles. This
reads no data payload and supplies no provider/row authority; in-process strict
composition, previous confined member mechanism and current native metadata
acceptance remain separate evidence.

The private checked constructor source now admits an original contiguous JSON
recipe of1..64 logs (the unchanged ordinary leaf commit cap),32KiB aggregate raw
logs,8KiB schemaString and0..16 final active Adds. Current Protocol and same
schema/partition metadata are borrowed from real leaf Add/Remove replay. An
active Add is matched to its own original Json{version,physical line}, raw
identity and once-decoded held path; last-log/path-only guesses cannot choose
tags presence. Native and core recipe copies receive each real held log's
witness/bytes and the actual selected Version. Source-derived C prices each
original/cloned URL/ParsedLogPath Vec and each selected Add-line parser; SDK
Required work keeps its own actual source payment. Every required log and final
active file remains fenced; removed data does not acquire authority. Source is
implemented but uncompiled/unverified. Normal declarations stay metadata-only/
None; fixed NoPredicate and genuine zero-Add EmptyExec rules are unchanged.
The [source ledger](research/delta-json-tail-source-binding-20261026.md) owns
these intermediate bounds and outstanding C/P/W/source/alias/native gates.

The optional `prisena-delta/checkpoints` entry is the native adapter's one
checkpoint path. JSON and typed Parquet actions share semantic constructors
and one reducer; checkpoint state never becomes invented commit history.
A stack ledger joins cumulative semantic/source allowances with RAII
physical/lexical permits, and the current batch visitor charges copies before
allocation. The native 64 MiB semantic covering reservation is not doubled.
The [leaf guide](../crates/prisena-delta/README.md#optional-checkpoint-replay-p3b-3a)
owns exact limits and evidence; [the migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md)
records implemented and natively verified behavior separately.

## Credentials, security and persistence

One process-wide user-controlled SQLCipher 4.19.0 vault stores saved credentials.
Master password is the default; the explicitly confirmed public built-in key
is weak protection and remains visibly warned. Secret entry and unlock use native
secure sheets, never WebView DTOs. Current credential sources are vault-static
and anonymous; retired Keychain/environment/profile paths are not fallbacks.
Lock blocks subsequent credential acquisition while already-issued task
credentials continue. The immutable native adapter pin and storage/recovery gates
are specified in [Credential Vault](CREDENTIAL_VAULT.md).

Settings persist non-secret Connections/Mounts, appearance, engine/Open/Worker
policies and the whole-plugin defaults, one per format. They do not persist runtime Tabs,
Sessions, Runs, Root references or Workspace layout. Secret material belongs
only to the vault. An SFTP/FTPS captured copy is not persisted either: it is an
unlinked temporary file that lives as long as its Session
([Captured copies](#captured-copies-wp12)).

The Workbench State Document (ADR-0173, `prisena-core::workbench_state`)
remembers Workbench state, not configuration: the Tool Dock layout a Workspace
window last requested — with each stacked View's height, at most one per View
within 1..16384px (ADR-0174), over the eight fixed Views (schema 5) — and at
most 64 presentation choices keyed `<owner>.<name>` with short tokens. It is
`workbench-state.json` beside the settings mirrors: owner-only, read without
following links, bounded to 64 KiB, strict, and replaced through a synchronized
same-directory candidate without a backup mirror. A damaged document is
discarded and replaced by the next write; a newer schema's document is neither
read nor overwritten. An earlier document is read as schema 5 and the next
write replaces it. Run Results is appended to the Panel and Plan operator to
the Secondary Side Bar; a new Tool becomes active only where its Region was
empty. Existing placement, sizes, collapse and presentation choices stay.
Schema 1–3 documents first lose the retired `runResult` View, whose first
remaining Region View becomes active where it was, its size and the context
rail choice (`workbench.run-result.context`) dropped (ADR-0182). Schema 1 or
2 also gains Selected bytes after Physical entries (ADR-0178). Earlier
schemas must contain exactly their own closed Tool set before migration;
naming either new Tool, or a schema 4 document naming `runResult`, is damaged.
A build before this change reads schema 5 as newer and leaves it untouched;
the last writer wins. `read_workbench_state` returns it, `remember_workbench_layout` keeps a
Workspace window's layout (an Editor Window's Workbench never sends one: its
`invoke` arrives as its owner's) and `remember_presentation_choice` broadcasts
`prisena://workbench-state/presentation-choice-changed` to every window. It
holds no path, Root, Session, Tab, Run, evidence or secret. AppKit's frame
autosave keeps the main Workspace window's frame (`NSWindow Frame
PrisenaWorkspaceWindow`), restored before the window first draws and recentred
when no attached screen shows it; further Workspace windows open at the
default frame.

Workbench sizes have floors and no fixed ceilings (ADR-0174): a Side Bar, and
a Panel docked beside the Editor, keeps at least 170px and a bottom Panel
77px; the Editor keeps 220×70, though a bottom Panel may still leave it only
the 35px restore strip; an Editor Group keeps 220×90 and a stacked View its
28px header and 120px body, unless its Side Bar is too short for every
expanded View to; the Preview metadata rail keeps 220px beside 180px of rows;
and every window, Workspace or Editor, is at least 400×270. Each sash takes its
range from the current viewport, and a Side Bar or Panel dragged below half
its minimum closes and reopens from a sash at its edge. The pure layout
modules own these rules — `src/workbenchLayout` for the Dock and its stacked
Views, `src/workbench/layoutTree` for Editor Splits — and the remembered
layout keeps stacked Views' heights as shares of their Side Bar, never as
positions.

The trust model remains one trusted local user. The build identity, scoped
commands, read-only SQL and process separation do not revoke copied
credentials. Worker processes are confined by a Seatbelt profile (ADR-0167):
a compromised decoder reads the descriptors and currently granted read-only
table-root subtrees its Worker holds, writes only
its scratch directory and a granted output directory, and reaches the network
only in a remote-reading plugin; the Host is not confined. On the opt-in
Storage Browser path the Host also transfers, without parsing them, the body
bytes of SFTP/FTPS files for captured copies (ADR-0242). Worker source reads and
generation writes are descriptor-bound, but Workspace discovery remains
path-based and does not eliminate filesystem TOCTOU races there. Tauri
CSP is currently disabled; signing, notarization and distribution trust are
separate unfinished work. [Security Policy](../SECURITY.md) records
threat-model and release gates. Bounded wire payloads and ownership accounts
are not an aggregate RSS, disk-use, universal local scan-byte or
whole-application memory ceiling.

Read-only table extensions cover a subtree at process scope, rather than only
the format's frozen inventory or one Session. Source release explicitly drops
its extension and fences subsequent work/publication, but cannot recall an
already opened FD or copied bytes; overlapping root grants can still permit
process-wide access. The private token is redacted from native Debug and never
crosses the WebView. Path-based extension issuance retains a non-atomic rename
race despite before/after root identity checks. These limits and the confined
proof are owned by [ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md).

## What is not current

Directory-backed datasets, an unknown-format extension proof beyond the
`csv-probe` exercise, and signing/notarization/remote-release acceptance are
not implemented. `docs/SIMPLIFICATION_PLAN.md` records each phase and what it
verified. The local WKWebView path of the Channel transport was clicked
through on 2026-10-04 at `99dad8ce`
([native verification](research/plugin-platform-native-acceptance-20261004.md)):
Open, Preview, Query, Generate, cancellation, and Worker loss and recovery.
Remote sources, several Windows, detached Editor windows, Settings, the dark
theme and the release bundle were not covered, and later changes to the
bridge or backend need their own native pass; unit tests cover the Host's Job
watch and framed responses without a WebView. The
[SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
and [P09 native report](research/parquet-plugin-p09-native-acceptance-20260926.md)
remain evidence for their own recorded builds, from before ADR-0155; behavior
they covered is rechecked natively after each phase that changes bridge or
backend behavior — acceptance now binds to a Git commit, not a receipt.
[Domain glossary](../CONTEXT.md) and [decision records](decisions/) define the
vocabulary and policy history.

## Measured plugin follow-ups

The [runtime experiments](research/plugin-runtime-probes-20261002.md) compare
fixed-plan Query executors, actual retained projections, the JobEventHub watch
and default/development catalog pairing. They are debug, in-process evidence
with raw samples and reproducible ignored unit probes. Production still uses
its existing per-Job runtime and lifecycle rules. A runtime choice needs
release-profile guarded-provider, multi-Window, RSS and complete Job-drain
verification; a build behavior profile needs a separate admission decision and
spawned-process tests. The measurements alone change neither contract.
The 2026-10-04 [follow-up measurements](research/plugin-followup-runtime-measurements-20261004.md)
led to three runtime changes, each re-measured in
[its own record](research/plugin-followup-runtime-costs-20261004.md): result
digests are prepared before a Worker's Job state lock is taken, metadata tables
build only projected columns, and the Host answers credentials concurrently.
The 2026-10-05 [runtime policy record](research/plugin-followup-runtime-policy-20261005.md)
runs bounded Queries against a spawned release Worker and in-process, and
records designs for a Query executor and for cross-Window fairness and process
budgets. The subsequent [phase 5 implementation](research/plugin-followup-executor-scheduling-20261005.md)
adds configurable per-Query async threads and per-class owning-Window rotation;
shared executors and process budgets remain deferred, and defaults stay unchanged.

## Performance capture

The engine-free Host owns default-off, owner-bound recording and explicit Watching,
with a separate Frozen snapshot. Rust `performance_capture`, `performance_recorder`
and `performance_capture_file` own closed records, bounded state and the ≤16-MiB
single-JSON projection; Tauri's `performance_capture` facade owns authenticated raw
ingress, state events, native menus and NSSavePanel saving. WebView `PerformanceCaptureClient`
uses generated validators and raw typed segments; ordinary Status Bar controls
provide preview, save and prefetched Copy Summary. No diagnostic failure enters the
Workbench's Job/result authority.

The owner-scoped generated state view includes `endReason` exactly when its
`captureToken` is present, sourced from the frozen facts and removed with the
snapshot. `manual` and `watchingSnapshot` open preview automatically even when
initiated from the native Help menu; `deadline`, `jobsSettled` and `extensionLimit`
only announce readiness through a polite live region. Preview retains a scrolling
report and visible header/export controls. Closed enums have exhaustive typed UI
labels with raw names alongside them; Copy Summary keeps its original wire names.

Every WebView capture period has a non-reusable frontend lifetime signal. Off and
generation replacement synchronously cancel active gesture/Job-frame loops and
pending grid/result/feedback probes, releasing frames and timers without reading
diagnostic clocks or initiating a flush. Queued old callbacks cannot consume a
replacement probe. This lifecycle is shared by ordinary and development contexts;
development presentation probes newly created while capture is already Off keep
their independent Status Bar enablement.

[ADR-0170](decisions/0170-record-data-free-performance-captures-through-the-host.md)
and the [capture contract](research/observability-phase2-contract-20261006.md) own
commands, source/rate/capacity bounds, four timestamp clock proofs, TTL/cutoff rules,
relative identity mapping, stage classification and atomic 0600 export. Watching
and Frozen coexist; expiration cannot stop Watching. Worker terminal durations remain unplaced because their start timestamps are unavailable.
State/token and flush events explicitly target each native WebviewWindow label;
JS listens to that same target. Editors allocate callbacks in their connected
owner IPC realm and retire forwarding on reconnect/disconnect/close. Save Watching
fixes one cutoff and drains all relevant realms for at most one second using a
unique snapshot ID, reports missing finals, and keeps later observations in active
Watching. Each unaligned observation retains its original clock axis through later
calibration and is rebased in every freeze mode. Trusted Host rejections and real
client overflow are separately counted once. Checked probe offsets and serialized
control timestamps isolate concurrent generations without recorder panic.
Recording Stop/deadline conservatively mark `workerTailUnavailable` without
waiting for a Worker final flush, including when no Worker participated;
Watching snapshots do not use that marker.
Native GUI acceptance is pending; Browser Mock proves presentation only.

Storage Browser first-window timing uses the separate closed `storageBrowse`
operation. A fresh Root's initial Observe tentatively starts timing, including
`preserveActivation` when an original native Open or continuation already grants
activation. Only an accepted, observed, active, nonempty committed view can publish
its `statePublish` duration. A first explicit `notActivated` reply cancels the
candidate; a later explicit Connect starts a distinct bounded attempt, without
renewing the canceled attempt's ten seconds. Native authority and requests are
unchanged. An already observed empty or populated Root cannot time ordinary
Refresh. The same view must commit actual visible entry rows in a positive Explorer
viewport before `renderCommit`; `firstFrameOpportunity` follows
two rAF callbacks and is an opportunity, not a physical paint. Retained rows,
empty activation shells and ordinary Refresh of an already populated Root do not
qualify. Correlations retain no source identity or payload (view keys are weak),
share the existing eight-probe/ten-second limits and capture lifetime. Accepted
views may coalesce before React commits: the weak association follows the latest
accepted view while `statePublish` is recorded once. A different view accepted
after that commit cancels the unfinished frame proof instead of renewing its
deadline or joining two views. Probes also cancel when hidden, unfocused, released
or refused. Diagnostic errors cannot change
Browser commands, acknowledgements or React publication. Cross-capture cohort
quantiles require matching artifacts and fixture/actions. The
[fixed native run](research/storage-browser-first-window-native-20261104.md)
used seven predeclared batches of three attempts, with at least sixty seconds
of silence between batches and no refill; twenty-one attempts do not guarantee
twenty-one successes. Preserve
expired/canceled counts and reasons, including superseded views, and do not
automatically add samples. The UI and combined report keep p95 unavailable below
twenty successful samples.

Phase 3b's focused `src/performance/` modules add enabled foreground Event Timing,
registered-action/feedback observation, 10-Hz main-thread-delay lower bounds, bounded
refresh estimation and Editor projection correlation. A refresh estimate uses
16 focused/visible rAF timestamp intervals, with at most 65 callbacks per
sampling attempt. Backgrounding/resize invalidate the old estimate; foreground
restoration or 250 ms without another resize starts a new attempt, using at
most one extra debounce timer. This observes callback opportunities, not the
screen's refresh rate, and cannot detect every same-size cross-screen move.
Off/background cancellation
invalidates queued callbacks. Real React callbacks exist only in the explicit profiling
build; the current enabled-period monotonic anchor prevents an old render entering a
new capture even when only descendants render. The five fixed regions carry closed
region/phase codes, with actual/base elapsed rather than CPU/commit durations.

The macOS `webview_frame_policy` plugin applies the persisted
[high-refresh preference](BUILD.md#native-high-refresh) in development and
release builds. Registry installation synchronously freezes the startup choice
before any page is created; unavailable/recovery-required startup uses the
system policy. Every later Workspace/Editor, including warm Editors, uses
that same choice. Reads, mutations, import, reset and recovery never retune a
live process. A saved choice different from startup projects `restartRequired`;
saving the startup choice again cancels the requirement. Other Appearance
settings retain immediate effects. The next-launch boundary avoids WebKit's
observed live-scheduler caching, without reloading user documents.

Main-thread callbacks detect the private feature, check readback and attempt
verified rollback on failure; system policy reads fresh, unmodified preferences.
No native objects cross threads, configurations and opener authority remain
intact, and no command or permission is added. Per-view identity/attempt fences
reject stale work. Destroyed Windows retire; discarded callbacks settle as
failed. A Settings check retries the startup policy with one five-second total
wait and returns transient status plus a monotonic observation sequence, so
same-revision message order cannot regress it.

Validated initial settings and a successful policy retry invalidate the
development reference and re-sample an active Performance capture after the
existing 250-ms debounce. Saving a next-launch choice does not change the
running cadence or trigger sampling. Realm-local notifications reuse settings
delivery to owners and Editors; duplicate/stale observations add no work, and
inactive diagnostics add no frame loop or timer.

The Editor's diagnostic correlation is generated separately from Workbench props;
owner construction/send and child receipt/actual layout commit have genuine local
starts. Existing popup-to-opener IPC and native owner directory validation remain the
authority. At most eight owner/one child pending probes retain weak snapshot references
for ten seconds. Diagnostic acknowledgements cannot suppress the existing first-Tab
render acknowledgement. One bounded native environment snapshot at explicit start and
per-clock closed WebView capability/build facts survive empty Watching snapshots with
dense IDs. Physical WebContent memory and occlusion remain unavailable. Preview/report/
summary retain 512 rows, 16 KiB and 120 lines. Detailed stage definitions and limits are
in the [phase 3b contract](research/observability-phase3b-contract-20261006.md).

For a cold or reconnecting Editor, the authenticated owner connection supplies its
cached generated capture state before delivering the retained initial projection.
Child startup prepares its realm nonce and recording subscription before enabling
measurement/calibration, then asynchronously attaches target listeners and refreshes
native state. An unchanged generation preserves early first-projection records;
startup errors cannot delay delivery or suppress the business commit acknowledgement.

Performance capture coverage separates record loss, uninspected observer entries,
report-group omission and summary-group omission. Segment `skippedEntries` is a
bounded cumulative realm/generation counter with Host high-water accounting and an
explicit saturation flag; report/summary omitted row counts survive in exported
manifest coverage. UI action attempt keys have private lazy random incarnations;
Host dense ordinals keep independent realms/reloads separate while authenticated
Editor projection keys retain their intentional shared correlation. Details are
in the phase3b contract's accuracy follow-up.

## Worker diagnostic stream ownership

The engine-free `prisena-worker-diagnostics` leaf owns optional FD202 transport and
receiver lifetimes; the pure plugin contract owns fixed private wire. Host
`streaming_diagnostics` binds trusted socket provider/epoch to accepted owner/Job
mappings, then the core recorder converts proved native clocks to relative time.
[ADR-0171](decisions/0171-isolate-bounded-worker-diagnostic-streams.md) and the
[stage contract](research/observability-phase4-contract-20261006.md) specify packet,
rate, table and lifecycle bounds. Diagnostic failure closes that endpoint only.
Stop acknowledges Host receiver parking and drains queued evidence; in-flight
tails have explicit coverage. Worker-bearing snapshots retain the1-second bounded
cleanup window. Compact private scope IDs preserve the8MiB conversion arena and
16MiB export cap; generation changes isolate losses, proof tickets and associations.

Retiring a business connection atomically marks its diagnostic endpoint
unavailable. Retained Session/Run references do not enroll that closed endpoint
in a later Begin. Off drains its last records and unreported closure for the
ending generation, but an exited receiver cannot consume the WebView final
segment's1-second deadline waiting to acknowledge Off. Existing frozen closure
and missing-final coverage is preserved.
The diagnostic consumer closes the socket and wakes an Off-parked receiver
before excluding it; business retirement itself performs neither socket I/O nor
an acknowledgement wait.

Worker diagnostic producer handoff is bounded and nonwaiting: launch retains only
two genuine startup pairs, accepted Ready publishes an endpoint-owned canonical
cell, and accepted Jobs enqueue generation-tagged trusted mappings. The registry
consumer owns all receiver activation/probe/park work. Pending and registered
bindings share32 admission permits; per endpoint the pending queue and installed
mapping table each cap1,024 entries. A stale/retired cell cannot authorize a
replacement endpoint. Off revision validation and park/drain/state update are one
serialized transition; registrations racing Off stay parked. Producer loss uses
a saturating incarnation-tagged atomic record counter with bounded CAS attempts;
exhaustion closes diagnostics only. Endpoint loss is independent capture coverage,
not attached to a possibly excluded owner's first record.

Probe requests are coalesced at the endpoint and delivered only by its receiver,
so they cannot race that receiver's socket read. An unsent request has a 1-second
window with one nonblocking attempt per 10 ms; only actual sends register the
existing bounded proof tickets. Begin resets the 10-second renewal anchor before
acknowledgement, and Off/new generations discard pending delivery. Probe expiry
keeps evidence unproved and never changes business authority or a Job result.

Worker export uses a closed synthetic Worker process lane and dense owner/epoch
axes, with at most 64 nesting/crossing slots per axis and explicit projection
omissions. Genuine spans/counters/instants project as X/C/i; unplaced summaries
and terminal-only observations do not acquire invented starts. Native clock1
retains maximum proven subprocess/anchor uncertainty through Recording and empty
Watching freezes. Finalize covers preparation, state-lock wait, resource release
and actual terminal commit; an invariant fault without commit remains incomplete.
The authoritative close transaction supplies Query/cohort peak snapshots without
additional diagnostic-only ledger reads.

### Offline analysis boundary

Rust defines `PerformanceBaselineFileV1` and optional capture comparison provenance;
`prisena-schemas` generates their TypeScript validators. `scripts/perf/analyze.ts`
checks ≤16-MiB regular-file reads before allocation, UTF-8, depth≤64, strings≤16 KiB,
canonical/trace identity and clock coherence, exact/bucketed units and capture-window
bounds. Reports have ≤512 rows and CLI output≤1 MiB. Failed/malformed input errors
never echo input values. No new command, permission, persistence or network path is
introduced. The explicit runner stages ≤48 MiB of local evidence, creates files
owner-readable only and publishes after source/artifact rechecks. Provenance without
a compatible runtime/fixture/profile cannot qualify as A/B.
The [phase5 evidence](research/observability-phase5-verification-20261006.md)
preserves raw samples and validated canonical captures with hash-bound provenance.
Timing success does not conceal diagnostic loss: both warm Recording comparisons
remain unavailable, separately from the qualified Watching and cold runs.

## Caller-local JSON Value-key restrictions

Iceberg selected metadata and shared OCF schema capture each opt into a static
two-key list before actual Value construction: decoded
`$serde_json::private::RawValue` and `$serde_json::private::Number`. These legal
JSON keys are newly restricted, including escaped/later/nested occurrences;
string values and suffixed names remain admitted. Neutral defaults stay unrestricted.
Iceberg refuses before semantic funding and preserves generic caller causes.
The shared OCF entry refuses before schema funding: legacy retains String reasons;
Complete retains typed causes and prior owners, using an owning Invalid for policy refusal.
Comparisons consume existing cumulative work; ordinary work/checkpoints may increase.
Those caller-local key guards left limits, source/Raw authority, capabilities
and the then-accepted None profiles unchanged. Hudi's later source-only Some
candidate has separate pending qualification.
Complete's raw/AP exclusion remains. Existing Header.errors covers the policy
message; the failed capture acquires no Schema payment. Consumer tests and
requested-Layout checks, full standard/Worker checks and fresh affected native
regression pass at their recorded sources. The [verification record](research/value-key-guards-verification-20261024.md)
binds these stages; historical acceptance retains its original source identities.


The next Iceberg flat-evolution source checkpoint retains the original selected
schema and physical descriptor/field-ID distinction. A physical Int32 field may
feed the same-ID current Long, and a missing optional scalar without an explicit
initial default may be filled by the original RecordBatchTransformer. Its actual
per-batch output buffers receive prior original-W payment and existing immutable
last-alias receipts; the selected output Schema keeps the separate original P
escrow through real framing. Actual decoded rows remain the row carrier for
COUNT and projections containing only added fields. This source is uncompiled/
unverified and grants no normal factory Rows capability; partition/composite
delete/default and broader evolution qualification remains required.


Historical pre-f985 mapping checkpoint: the uncompiled Delta mapping source retains an original checked metadata view, original official read-plan and original per-batch normalization under the source-authenticated BatchOwner. Raw physical evidence precedes target-schema application; the existing Delta transform supplies logical names. A per-stream physical Arrow schema now survives Pending/EOF polls, with the original checkpoint on every poll. The actual new controls/metadata and first errors need source/artifact/requested-Layout requalification; previous ABI/native evidence does not qualify this implementation. See [the source record](research/delta-flat-mapping-evolution-source-20261026.md).

The source-only [ADR-0229](decisions/0229-own-local-live-read-encoded-results.md)
implementation gives actual compiled local LiveReads a distinct frozen-bound
result receiver on the existing pure payload ledger. Its prior-funded fixed
`io::Write` sink writes the existing Rows frame/Arrow IPC directly and mints only
for that real current Job/phase. Actual compiled-local returns require the
direct current-issuer payload and reject Vec/opaque Shared wrappers; arbitrary
legacy AsRef contents are not recursively inspected. A private payload owns just bytes and its nominal
result permit through framing last Drop; it retains no P/W, Task/runtime, source
or callback context. The source arrays/model still drain/drop under original
accounts before engine join and local zero/seal. Open/Query behavior, permissions,
wire and production profile selection are unchanged; new tests/native acceptance
remain unrun.

The ordinary Delta candidate preserves the executing Task/central Snapshot identity, original Direct C/P/W, stop/drain/final Required and value last-Drop. A pure LiveRead result receiver owns final encoded bytes after account-zero; actual Rows scratch has a separate same-Task original-W invoice. Open transfers its originally paid Vec into an independently paid receiver before dropping working at seal. See the [source record](research/delta-ordinary-row-factory-source-20261026.md) for exact160/165 member/descriptor and Preview100/payload2MiB caps and unrun gates.


The ordinary Iceberg row activation candidate reuses its one original Open
capture/retained publication and stores only descriptor-bound facts plus a typed
unavailable reason. Its generated SQL hook forwards the actual ordinary witness
to the existing paid provider/checked guard; its finite Local Preview uses the
same executed PlanArc and actual central Task, original physical source W and a
separately derived shared encoding W. Offset slices occur after that prior
encoding lease. The typed LiveRead result receiver owns final bytes without
source P/W; native stop/drain/final Required and original Arrow/plan/schema owners
finish before runtime join/account-zero/seal. No private engine, fixture store or
Task/runtime enters retained state. These activation sources and real factory
fixtures are uncompiled/unrun; full combined/native qualification and remaining
P6 families are not replaced by this finite candidate.
 ### Delta action and CDC evidence handoff (P7-A source candidate)

The original bounded JSON decoder records a small action occurrence before
reducer consumption: Copy kind/flags, physical line, and raw offset/length. The
containing commit supplies Version; ordinal is the occurrence Vec index.
Original Add/Remove dataChange/DV declarations survive replacements. Original
CDC typed values move into each commit without another decoder/body clone.
Original Meter prepayment covers new typed history slots, bounded Vec growth,
CDF configuration comparison and final actual semantic ownership. Checkpoints
initialize known metadata state without synthesizing earlier commits or Add
origins.

New Actions/CDF callbacks borrow the immutable retained Session only while
building. A private bounded model builder pays each requested
Vec/String/Box/JSON Map allocation before construction, through the actual
retained-projection context. Separate prior requests cover model validation and
serializer scratch. An exact fixed-output JSON Vec and its actual type-erased
Arc control are paid by that same result ledger before allocation; the encoded
owner carries only its original permit through AdapterPayload/result/framing
last alias, with no Session/source/Job back-edge. Model payments drop only after
their model. The Open navigation additions use the real unsealed Open account
and keep their model guard through the caller's existing Open encoding; they do
not borrow a sealed Open for retained callbacks. The rebased ordinary Open keeps
its adopted document working payment and owned receiver: P7 navigation is
installed before document_rows::install and complete encoding, and the existing
receiver takes prior ownership before the original Open W drains. No accepted
ordinary row, Query, source or resource interface is replaced.

Action/member windows are100 rows; raw action windows are8KiB, with continuous
hex at most16KiB if a UTF-8 boundary is split. Requests accept only typed
Version/ordinal/offset identities; no paths or latest/source discovery. CDC
declarations and historical eligibility diagnostics are not file existence,
readable CDF rows, a replacement for current `data`, or a default CDF SQL table.
All new Rust/Host cases remain UNCOMPILED_UNRUN; full source/C/P/W/Worker/native
qualification and the remaining local CDF/physical-child work are separate.


The source-only canonical Query value-owner integration follows accepted
[ADR-0222](https://github.com/prisena/prisena/blob/15c40d08269d2a141cb38794db149a01b486b794/docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
and the shared implementation incorporated by main `af712b46` (#738). Its
[historical verification](research/query-retained-value-native-verification-20261027.md)
keeps the original7393 existing-None source/artifact scope. One optional
`QueryTableGuard::retained_value_owner` hold is acquired before SQL/planning and
kept by the original RowRetainer/RetainedRows through IPC consumption, including
unpolled preparation, zero rows, trimming, writer error and unwind. Delta’s
original SchemaResultOwner and Iceberg’s original SchemaEscrow are erased from
their same pre-admitted Arcs; forwarding guards introduce no wrapper, account,
Task or source back-edge. The former late settlement/result-transport hold is
removed. Original executing Task Arc/account/pool identity, exact plan metrics,
source stop/drain/final Required and last-alias/account-zero remain required.
Local Preview keeps source-owned scratch under its original same-Task P/W and
passes only a mutable borrow of the independent fixed result writer; original
source/value retirement still precedes receiver mint and runtime seal. No
capability, permission, dependency or numeric policy changes. All combined Rust
and native qualification for this candidate remains unrun.


The source-only Iceberg held-footer metadata consumer lives in native
`footer_inspection`, private `footer_source` and `footer_document`. Its one
consumed nominal token binds exact actual Task Weak and same original P/Job/
CoveredSession; no SDK issuer, account, provider, executor or path opener is
added. QueryTableReads performs initial/final Required and synchronous Metadata
reads over the existing opaque BoundMember; ColumnChunk is refused. Borrowed
helper footer declarations are copied into an original-P bounded model and
streamed into the distinct LiveRead fixed sink, then source/model/P retire before
mint. Pages preserve occurrence, entry, role, section, group and eight-item
window identity; counters are ObservedRead and physical declarations are
SourceArtifact. At that source checkpoint whole native funding/Worker/artifact/GUI
qualification was pending; the finite f985 workflow now has the separate
source/component/App/closed/native record linked above.


## Shared result-ownership source candidate

ADR-0222's single RetainedValueOwner is acquired from the admitted common Query
binding before registration/SQL planning and follows schema/Arrow aliases through
retention and IPC. Binding provider/schema fields precede the guard in Drop order.
Main's Session Query catalog/layout/registration remains the authority boundary.
ADR-0229's separate nominal LiveRead fixed writer transfers only encoded bytes and
its original pure-result permit through AdapterPayload/Runtime/gRPC last alias;
it retains no Task, source, Scope, issuer or original P/W. One Worker payload
ledger has64MiB/64-operation Rust operational ceilings, not a source invoice.
Actual source stop/drain/final Required and local/Query account-zero remain before
terminal publication. No production format opt-in, dependency, wire DTO, source
permission or new executor is introduced. This parent slice is source-only and
selected-cohort Rust unit results remain bound to `30bb6e41` and shared
strict/projection to `46c138f4` in the [Paimon record](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures).
Current combined/native gates must still bind their actual source before acceptance.


The separate source-only encoding companion uses original P and exact TaskWeak
through a one-use QueryEncodingScope and existing W admission. Its source-derived
flat Rows invoice is paid before asking the bounded iterator; input buffers keep
their original ownership and the final fixed sink keeps a distinct pure-result
permit. This CPU path mints no source/Job/account authority or production profile.
Selected-cohort companion SDK unit results remain bound to `30bb6e41` and shared
strict/projection to `46c138f4` in the [Paimon record](research/paimon-production-pk-query-verification-20261027.md#earlier-source-bound-results-and-preserved-failures);
they do not qualify the final combined/native cohort.


### Delta source-free owning error controls (2026-10-27 source change)

Pure DV/range/file-error quotation returns only its static refusal or Layout
error; the actual caller restores the same typed native cause. Official mapping
and DV errors box only the original kernel cause. Original W receipts remain
in the outer native error, after the cause Box field, covering both payload
Drop and the subsequent Box allocation deallocation. Each mapping projection,
read-plan and batch-fixup prefix independently prepays the actual kernel-error
Box Layout. DV replaces its old native-error control term with that actual
Box Layout before official decoding. The error carries no source callback,
Task, scope or new account. `Display` and `source()` still expose the original
kernel cause; SDK checkpoint `Shared` identities and existing first-error
owners are unchanged. Native range/error wrapper quotes use their actual
resulting types. Fresh compiled Layout, unit and strict evidence is required;
prior artifact/native results do not qualify this changed owner layout.


### DuckDB local native funding boundary

ADR-0218 accepts only the named local-development native C++ coverage exception.
Native configuration/catalog/execution/decompression, native errors and fetched
C API chunks are not debited to original P/W; native heap/RSS/read volume and
hard native-call latency remain unqualified. Actual managed Rust/Arrow/control/
alias/error construction and physical retirement still use their original
payments. The canonical retained owner adds no source/runtime authority; a
retirement refusal retains original payment, causing the existing real Job
zero check to fault rather than recycling credit. Source/FD fences, stop/drain,
Worker loss/reap and scratch cleanup remain independent requirements. This
changes no other reader's source or Complete-input/funding contract. The
[verification record](research/duckdb-local-readonly-development-verification-20261027.md) owns exact source/artifact and platform scope.
