# Product Map

Prisena is a macOS data engineering application under development. Its current
supported workflow is local Parquet inspection, read-only SQL and Parquet
test-data generation. This page describes the product as of 2026-09-26; the
[Architecture](ARCHITECTURE.md) page describes its implementation boundaries.

The earlier accumulated product map, historical acceptance criteria and
superseded proposals are preserved in the [pre-consolidation archive](research/product-map-pre-sdk-consolidation-20260926.md).
Dated evidence belongs to its recorded build and workflow, not every later build.

## Product focus

Help a technically experienced data engineer answer three questions without
switching between command-line tools:

1. What structure and metadata does this Parquet file declare at its bound Revision?
2. What did the Query engine plan and execute for this SQL?
3. What bounded result and Arrow evidence did that successful execution produce?

The default application uses the complete `parquet` plugin. Its native and
ordinary browser build selections agree. ORC, Avro OCF, CSV, Paimon, Iceberg,
Delta Lake and Hudi remain under development and disabled by default.
[ADR-0149](decisions/0149-focus-the-default-product-on-parquet.md) records that
scope; [build configurations](../build-configs) select development compositions.

Remote S3-compatible Connections and contained readers exist, but remote release
and distribution remain separate unaccepted gates. The product assumes one
trusted local user; it is not a multi-user service or a hostile-code sandbox.

## Current user journey

```mermaid
flowchart LR
  Open["Native file picker or Workspace Explorer"] --> File["Revision-bound File Tab"]
  File --> Structure["Overview / Schema / Row Groups / Column Chunks / Pages"]
  Structure --> Preview["Bounded data Preview"]
  Structure --> Inspect["Explicit physical Introspect"]
  File --> Query["SQL draft against data"]
  Query --> Run["Successful immutable Run Tab"]
  Run --> Evidence["Summary / offered Plans / Results / Arrow"]
  File --> Latest["Open Latest: new Session and File Tab"]
  Generate["TPC-H test-data generation"] --> Output["New local output tree"]
  Output --> Open
```

A picker-open creates an independent File Tab and Inspection Session. Ordinary
Explorer activation focuses an already-open exact Revision or opens a new one;
explicit fresh actions always open a new Session. A Workspace Root is bounded
source discovery, not a dataset or owner of the resulting Tabs. Selecting a
second local or remote path opens another owning Window or focuses its existing
owner. Closing or refreshing the Root leaves open work intact.

## Inspection and query evidence

| Surface | Current behavior | Evidence boundary |
| --- | --- | --- |
| Overview and structure | Footer/schema, Row Groups, Column Chunks and physical Page inventory with bounded navigation | Open-time captured structure; navigation does not recapture the file |
| Quick Look | Format-owned overview of retained structural measurements with typed navigation | A projection of captured evidence, not a new scan or independent lifetime |
| Data Preview | One replaceable File-Tab-owned slot for the current structural scope | Bounded live rows; no Query Run, Plan or Latest-Run fallback |
| Introspect | Explicit request for exact Page detail, shown inline; matching Physical entries appear beside Preview | Navigation alone performs no detail read; physical positions are not logical rows or inferred byte spans |
| Stored payload | Typed Page child presents the already-retained bounded prefix | No additional I/O, complete-page viewer or arbitrary byte-range input |
| Query | Read-only DataFusion SQL against the fixed table `data`, bound to the Session's exact source Revision | One unfinished Query per Session; successful execution drains the output stream |
| Run | Immutable producer-owned Summary, offered Plans, Results and Arrow views | Authoritative totals stay distinct from bounded captured rows/batches and unavailable evidence |
| Plans | Native artifacts with available Map/Profile/Raw and same-Run Phase Pair presentation | Optional evidence is labelled; raw text does not establish scan bindings or semantic comparison |

A failed or canceled Query remains an attempt on its File Tab and leaves the
previous Latest successful Run intact. Each successful execution creates its own
Run Tab; later Queries do not rewrite older Run evidence. Optional Run pages
belong to the producing plugin: verifier/auditor Runs need not offer default
Parquet Plan or Arrow pages.

Open Latest creates a new Session/File Tab. The previous Revision and Run
provenance remain unchanged. Revision witnesses are not file copies or universal
content hashes, so retained structure can stay readable when later live reads
fail because the source changed.

## Workbench and windows

A Window owns its Workspace, Tabs, Sessions, discovery Root and per-Window drafts.
File and Run Tabs sit in Pane-local groups arranged by a recursive directional
Split Tree. Moving a Tab, splitting a Pane or detaching an Editor Window is a
layout operation: it does not reread the source, create a Session or rerun SQL.
An Editor Window presents its existing owner's work; it is not another Workspace.
Closing it returns its work through the existing owner lifecycle.

Six fixed Tool Views project the active context:

- Explorer discovers sources; Outline projects the active Tab's bounded address tree.
- File context exposes Evidence and Preview; explicit matching physical detail
  additionally exposes Physical entries.
- Run context exposes Run Result from the active immutable Run snapshot.

Tool placement, region visibility, Bottom Panel alignment/maximize and Editor
layout are presentation state. Breadcrumbs and structural quick navigation remain
inside their owning Tab. Tools do not create source authority or another evidence
owner. The UI has light, dark and system appearance and currently English copy.
Workspace layout, open Tabs, Sessions and Runs remain process-local.

## Generation

The default Data generator creates new Parquet TPC-H outputs. It offers selected
tables, scale and Parquet writer controls, plus a native-authorized local
parent and new child-folder name. A remote Workspace still requires a local
output destination. Accepted work freezes its options, output intent and producer.

Each owning Window may have one unfinished Generation Request; independent
Windows/plugins can overlap subject to plugin resource capacities. The Generation
Tab shows actual phases/counters and output disposition rather than a fabricated
percentage or ETA. Closing the Tab does not cancel the task; Cancel or owner
teardown follows the cancellation/drain contract.

All selected outputs publish together only after complete validation, without
overwriting an existing destination. Failed/canceled work does not publish a
partial batch; Worker loss can leave an explicit unknown disposition. Published
files are user-owned. Open uses an ordinary new File Session; Reveal/Open actions
belong to the Window's current received output binding, so a later batch can
make an older Tab's actions unavailable without changing its retained evidence.

Avro, CSV, Paimon, Iceberg and Delta writers are development selections. ORC and
Hudi Generate and their C++/JVM helpers are retired. Generating files does not
provide write SQL, mutate an opened table or create a multi-table Query Context.
See [Data Generator](DATA_GENERATOR.md) for format controls and output semantics.

## Plugins, defaults and recovery

| Complete Parquet plugin | Capabilities | Product role |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default implementation |
| `parquet-basic` | Open | Non-shipping minimum implementation |
| `parquet-verifier` | Open, Query, Generate | Non-shipping independent Query/Generate verification |
| `parquet-auditor` | All five capabilities | Non-shipping independent Metadata/Data Preview verification |

Settings stores one whole-plugin default for new independent Open/Generate.
Changing it leaves accepted Jobs, existing Sessions, Reopen/Open Latest and Runs
with their original producer. A missing capability stays visible and explained;
the application does not silently borrow another plugin's operation.

Each selected Parquet plugin has its own application-wide backend process and
resource limits. Worker Availability shows its current state and explicit Retry.
A failed Worker makes its live File Sessions lost, while already-delivered Run
evidence remains readable. Retry starts a fresh epoch; explicit Reopen is required
to obtain a new File Session. Other plugins remain independently usable.

Plugins are repository-owned, statically compiled frontend/backend pairs using
the [same-build SDK](FORMAT_PLUGIN_SDK.md). This is not a downloadable extension
marketplace, frontend isolation boundary or independently versioned public SDK.
The seven development formats retain their aggregate Worker and named legacy
adapters; their broader migration is not complete.

## Connections, credentials and settings

Connections manages named S3-compatible service settings and saved mounted paths.
Optional bounded bucket discovery does not replace manual bucket/prefix entry.
A Session retains the exact accepted Connection Revision and source binding;
editing a Connection does not silently retarget existing work. Remote body reads
remain contained Worker operations. See [S3 remote reading](S3_REMOTE_READING.md)
for the implemented slice and its separate release gates.

Saved credentials use one application-wide SQLCipher vault. Master password is
the default. The explicit public-key mode remains labelled weak protection;
setup, unlock and secret edits use native secure sheets. Current sources are
vault-static and anonymous. Lock stops future credential acquisition while
already-issued task credentials continue; local-file inspection requires no
vault unlock. [Credential Vault](CREDENTIAL_VAULT.md) defines the exact protection,
reset and recovery behavior.

Durable non-secret settings cover appearance, Query/Open/Worker policies,
Connections/Mounts and the whole-plugin default. Accepted work keeps its frozen
policy. These settings do not save a Workspace or restore prior-process Sessions
and Runs. See [Application Settings](APPLICATION_SETTINGS.md).

## Deferred work and limits

The following are not current product capabilities or accepted guarantees:

- Runtime plugin installation, arbitrary-format extension, hot replacement or
  independent plugin version compatibility.
- Directory-backed datasets assembled from loose files, catalogs, write SQL,
  DDL/DML or mutation of opened sources.
- Independent multi-source Query Contexts and their Current Run lifecycle,
  explicit multi-table bindings and evidenced scan-to-storage navigation.
  These are accepted directions, not the current Session-local SQL model.
- Saved Session/Run history, Workspace restoration, semantic cross-Run or
  cross-Session comparison, synchronized navigation, export or collaboration.
- Paimon branch/tag choice, history/time travel, Revision Change, available
  same-pass Query Scan Account and payload-level Physical Artifact Detail.
- Complete Page binary inspection, deep Arrow buffer inspection and lossless
  paged access to arbitrarily large Plan artifacts.
- OS sandboxing, race-free local filesystem containment, a whole-application
  memory ceiling or a release performance SLA.

Cancellation and cross-Session/plugin concurrency are implemented. They remain
bounded by per-plugin policy and cooperative dependency behavior; the default
whole-Query execution timeout is absent. Closing all Workbench references can
retire its Run objects while native delivered-result snapshots remain until owner
teardown. S06 is deferred, so long-lived-owner native retention is an explicit
limitation rather than a fixed-memory promise.

## Acceptance status

The [2026-09-26 SDK report](research/parquet-plugin-sdk-acceptance-20260926.md)
records four exact rebuilt application receipts, 2,066 frontend tests, 820 Rust
passes with three ignored in the ordinary suite, real prepared-package
conformance, all 20 selected bundle profiles and both-target engine-free Host
gates. Its local WKWebView matrix exercises inspection, private plugin results,
producer defaults, concurrent work, failure/retry, Editor Windows, generation
readback and representative presentation states. Focused near-8-MiB Query latency
and retention observations are measurements with stated limits, not a release SLA.
The [P09 report](research/parquet-plugin-p09-native-acceptance-20260926.md) retains
its own earlier receipts and results.

SDK acceptance does not cover signing/notarization, remote release, x86_64 native
UI, the complete repeated theme/alignment matrix or unknown-format extension.
Browser Mock is presentation evidence; a package/RPC pass is not a native UI pass.
Earlier local/Silo development-format checks do not enable those formats in the
default product. [Security Policy](../SECURITY.md), [domain glossary](../CONTEXT.md)
and [decision records](../DESIGN_DECISION.md) retain the detailed constraints and
accepted future decisions.
