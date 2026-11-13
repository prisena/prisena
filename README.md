# Prisena

**A desktop data engineering workbench, starting with Parquet.**

Prisena helps data engineers understand the files behind their pipelines.
Inspect storage structure, preview records, run read-only SQL, and follow a
query from its execution plan to its Arrow output in one macOS application.

**Parquet is the only format in the default product.** ORC, Avro, CSV,
Paimon, Iceberg, Delta Lake and Hudi were removed from the tree under
[ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md);
their source is preserved on the Git branch `archive/v1-formats-20260926`. CSV, ORC, Avro OCF, Delta Lake and Iceberg have since returned as explicit development plugins
through the generic Inspection Document path, with no frontend modules of
their own. They are not part of the default product.

The native development launcher (`bun run dev`, `npm run dev` or `./run-dev.sh`)
selects all nine current plugins through
[`all-formats-development.json`](build-configs/all-formats-development.json).
An explicit `PRISENA_BUILD_CONFIG` selects a different profile. Each plugin's
supported sources, limits and recorded native acceptance still apply.

The local read-only Paimon development plugin follows [its execution plan](docs/PAIMON_PLUGIN_PLAN.md)
under [ADR-0214](docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md).
`paimon-development.json` adds retained inspection of the selected Snapshot,
exact schemas, manifest metadata, active-file identities, index declarations and
captured bytes. Metadata has [fresh scoped native acceptance](docs/research/paimon-metadata-main-integration-acceptance-20261026.md)
at `2af3261e`. Finite ordinary-append SQL has scoped component, confined Worker
and [paired native Query acceptance](docs/research/paimon-append-query-native-acceptance-20261027.md)
at `ed2a1203`; that acceptance remains bound to its append source/artifacts.
The normal entry point now implements finite primary-key MOR and the narrower
DV profile. The ordinary declaration now includes logical Preview beside metadata inspection
and read-only Query. Its [finite local native acceptance](docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
at `4719ae70` closes the listed append/PK/DV, Preview/Query and lifecycle scope,
including the512 MiB/K1 operational profile. Source-labelled Rust, wire, confined
and paired App evidence remain separate. Unlisted profiles and release
distribution are not qualified; Parquet remains the default product. The [adapter guide](plugins/formats/paimon/native/README.md)
states the exact supported profiles, refusals and qualification limits.

The local Hudi development source now declares Open, Data Preview and read-only
Query through that same plugin path ([execution plan](docs/HUDI_PLUGIN_PLAN.md)),
and draws each held base file's Parquet footer pages (`hudi.physical`; Rust,
Host and confined checks, no native acceptance yet).
Open retains bounded properties/raw metadata and, for a narrow v6 COW profile,
a frozen held-member recipe; it reads no Parquet rows. Candidate Preview and SQL
validate the latest captured schema and checked physical subset per operation.
Current c0/f7 qualification is recorded in [the source record](docs/research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](docs/research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.

Scoped native acceptance at `4fc02769` covers active
metadata only ([record](docs/research/hudi-active-metadata-native-verification-20261027.md));
the earlier properties-only `c64fb874` record remains separate. No Hudi write or
Generate capability is planned.

The explicit local read-only `duckdb-development.json` selection supports
Host-leased DuckDB catalog inspection, selected-table Preview and multi-table
SQL through the shared DataFusion executor. Whole stored base tables need
supported primitive columns and no generated expression; views remain metadata.
[ADR-0218](docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only the qualified local development native C++ funding exception;
managed values, source ownership and actual Job account-zero remain enforced.
The [verification record](docs/research/duckdb-local-readonly-development-verification-20261027.md) separates the signed ARM workflow at
`5f7b5c47`, integrated automation at `cf2f1997` and final `cf2f1997b94702d893e80ba73150305c37620d65` gates.
Native heap/RSS/read volume are unmeasured. Intel has compile/link-only evidence;
macOS 26 execution and release/product promotion remain separate. Parquet stays
the default; DuckDB writes, Generate, remote sources and arbitrary DuckDB SQL
are absent. The earlier [metadata record](docs/research/duckdb-metadata-native-verification-20261027.md)
remains bound to `b99d1001`.

> [!NOTE]
> Prisena is under active development. Current support means local Parquet
> workflows in the development application; it does not imply a production
> release. Prisena is an independent project, not an official Apache Software
> Foundation project.

## What you can do

- **Understand a Parquet file.** Explore its footer, nested schema, Row Groups,
  Column Chunks, and physical Pages. Inspect compression, encodings,
  statistics, indexes, and Bloom-filter evidence where available.
- **See how data is laid out.** The Structure overview (the Quick Look)
  draws the file's bytes to scale, region by region as its footer declares
  them, and visualizes structure and load distribution. Drill into a Row Group or column and preview a bounded window
  of its data.
- **Inspect physical details.** Opening a Page of a local file reads its
  Page detail onto its page: bounded decoded-position evidence and a preview
  of its bytes. Open them whole on the Page's Bytes page — on disk, header
  first, at Page and file offsets, and for a compressed Page its decompressed
  payload — in hexadecimal or binary with ASCII, each part in its own colour,
  read window by window as you browse or go to an offset. Click a byte, drag
  across several, or Shift- or ⌘-click another to select every byte between;
  the Selected bytes Tool reads the selection as the numbers exactly its
  length holds (one byte is never an int64), with the header field that
  holds it and what its parts decode to. A remote file's Page reads its detail when you ask.
- **Query with SQL.** Apache DataFusion executes read-only queries against the
  open file as `data`. Each accepted query gets its own numbered Run Tab: a
  succeeded Run shows its Results (its rows, or its Arrow batch summaries) in
  the bottom Panel beside its page's Plan (one plan phase, as a map or the
  engine's text) or Profile (the runtime metrics it kept while Collect
  metrics is on: its operators by
  share of time with each one's engine summaries and partitions, and every
  observation in one searchable table), with the selected Plan operator in
  the right Side Bar, and what it read and the bounds it kept to in
  Properties; a failed or canceled Run keeps its
  page, with the plans and partial metrics it left, when it left any. ⌘↩ runs,
  ⌘. cancels and ⌘1–⌘3 show a Run's Results, Plan and Profile; the **Query**
  menu offers the same commands.
- **Generate test data.** Create new TPC-H-derived Parquet datasets with
  configurable Row Groups, Pages, compression, dictionary encoding, and
  indexes. Generation never overwrites an existing output directory.
- **Keep investigations organized.** Open multiple files, arrange Tabs in
  split Panes or Editor Windows, and keep each file's revision and query
  results independent.
- **Use a high-refresh display.** Enable **Settings → Appearance → Prefer high
  refresh rate** in development or release builds, then restart Prisena. The
  saved choice applies to all windows in that launch. It requests faster
  WebKit updates where supported; the default keeps the system policy. See
  [compatibility and measurement limits](docs/BUILD.md#native-high-refresh).
- **Preview local performance evidence.** The Performance control offers 60-second
  recording, optional Job-settlement extension and Watching snapshots of the last
  30 seconds. Preview timing statistics, copy a summary or save one local JSON;
  capture is off by default and uploads nothing. Worker streams include real scopes,
  observed queue reasons, Query/Worker reservation peaks and exact executed-plan spill;
  missing ends remain partial. Native GUI/export acceptance
  remains pending; see [local acceptance](docs/LOCAL_ACCEPTANCE.md).
- **Return to your investigation.** Back/Forward follows Tab and page visits
  across one Workspace's windows and restores the latest page scroll position.
  Use the titlebar arrows, Control+- / Control+Shift+- or mouse side buttons.
  History is limited to 50 positions and never reopens a closed source or
  reruns a Query.

Opened data stays read-only. File structure is captured at Open; Preview and
a Page's detail perform bounded reads: Preview while its Tool shows a local
page, and a Page's detail when a local Page opens. A remote source reads either
only when you ask. An SFTP or FTPS file (opt-in Storage Browser) is read from
the server once, by Open Copy, and every later read uses that local copy. Query results retain a bounded
window while reporting totals from the completed execution.

## Saved credentials

Connections collect S3 credentials in a native input window (SFTP passwords and
OpenSSH keys and FTPS passwords on the opt-in Storage Browser path likewise). A shared local
SQLCipher vault uses a master password by default, requested on first use after
restart or manual lock. Local inspection needs no password. You may explicitly
skip the master password and use the public default key; anyone who obtains that
credential database can decrypt it, and the interface keeps this warning visible.
Changing or locking storage leaves already executing tasks unaffected. Forgotten
password reset archives the old database and requires credential re-entry.

Old connection names, locations and preferences remain, but Keychain, environment
and profile credential sources are retired. No developer signing identity is
required by this storage mechanism. Application distribution signing is separate.
See [credential storage and acceptance](docs/CREDENTIAL_VAULT.md).

## Format support

ORC and Avro OCF use the generic path in explicit development selections.
The [execution plan](docs/FORMAT_REINTRODUCTION_PLAN.md) separates implemented
capabilities from native acceptance. The default product remains Parquet.

| Format | Current status |
| --- | --- |
| Parquet (`.parquet`, `.pq`, or a local file with no extension and `PAR1` magic) | Inspection, Preview, Introspect, SQL, and test-data generation enabled by default |
| CSV (`.csv`, `.tsv`) | Development configuration only: Open under `csv-standard-v1`, Overview, Schema and sample rows pages, and SQL; no generation |
| ORC (`.orc`) | `orc-development.json`: bounded local inspection, Schema, Stripe/Column/Stream pages, Row Index/Bloom details, raw Stream Bytes, Preview and read-only SQL through the checked reader; no generation or remote reading |
| Avro OCF (`.avro`) | `avro-development.json`: bounded Header, Writer Schema and Data Block inspection, stored/decoded Block Bytes, Preview and read-only SQL; local only, no generation |
| Delta Lake (local table directory) | `delta-development.json`: earlier metadata has scoped native acceptance; finite ordinary Document Rows, Preview/SQL and held Parquet footer workflows have scoped native verification at f985; action/CDF declarations retain their separate coverage and limits. The full feature matrix passes by explicit source composition; final PR review/publication remains pending; [current status and limits](docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |
| Iceberg (local root and selected metadata JSON) | `iceberg-development.json`: finite current-Snapshot Complete Null/raw-Deflate metadata, logical Preview/SQL and held Parquet footer workflows have scoped native verification at f985. Delete/evolution semantics retain their separate test coverage and limits. Labelled JSON compatibility remains; the full feature matrix passes by explicit source composition; final PR review/publication remains pending. [Current status and limits](docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

Paimon (`paimon-development.json`) offers Open, Metadata Preview, finite logical
Data Preview and read-only Query through five declared Functions. Append/PK/DV
profiles and explicit refusals are owned by the [adapter guide](plugins/formats/paimon/native/README.md).
Its [current Rust and ordinary-child results](docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
are paired with [finite native acceptance](docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
of the512 MiB local development profile at `4719ae70`. Parquet remains the only default product.
To select only Parquet and Paimon, start with
`PRISENA_BUILD_CONFIG=build-configs/paimon-development.json bun run dev` and
choose **Paimon table**, then its local table root.

Nine plugins are declared under `plugins/formats/`: the default `parquet`
plugin (all five capabilities) and development `csv`, `orc`, `avro`, `delta`, `iceberg`, `paimon`, `hudi` and `duckdb` plugins.
The development plugins have no frontend modules: the Workbench presents the
Inspection Document each Worker returns. See the
[Product Map](docs/PRODUCT_MAP.md) for current scope and
[ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
for why the other formats left the tree.

The native development launcher includes all nine plugins by default. To narrow
the selection to Parquet, ORC and Avro:

```sh
PRISENA_BUILD_CONFIG=build-configs/format-development.json bun run dev
```

Choose the format on Start. Their local development acceptance and current
limits are recorded in the [execution ledger](docs/FORMAT_REINTRODUCTION_PLAN.md).
To select only Parquet and the Delta development plugin, use
`PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run dev` and
choose **Delta Lake table** on Start. The
[table migration ledger](docs/TABLE_FORMAT_PLUGIN_PLAN.md) separates delivered
earlier metadata acceptance from the scoped f985 ordinary local read-only verification and the passing feature-matrix composition; final review/publication remains pending; it records native checkpoint verification separately.
To select only Parquet and the Iceberg development plugin, use
`PRISENA_BUILD_CONFIG=build-configs/iceberg-development.json bun run dev`,
choose **Iceberg table**, then select the table root and exact metadata JSON
member. It never discovers a latest file. The normal factory source selects
Complete current-Snapshot metadata for the supported V1/V2 source-quote profiles;
that path follows only its local referenced list/manifests under the explicit
Null/raw-Deflate Complete policy and fails without a JSON fallback on bad
references or unsupported codecs. Compiled codec features do not grant admission. Unqualified V1/V2 retain labelled JSON
declarations. This ordinary-Open behavior and finite logical Preview/SQL now
have compiled components; the [table plan](docs/TABLE_FORMAT_PLUGIN_PLAN.md)
records completed f985 artifact/closed-Worker/native qualification and the passing feature-matrix composition; final review/publication remains pending.
The finite path is now [natively verified](docs/research/delta-iceberg-local-read-only-native-verification-20261027.md); row families outside the checked profile remain explicitly unavailable.
Captured-JSON windows preserve at most 8 KiB of original source as UTF-8 JSON
or explicitly labelled continuous hex (at most 16 KiB) when text cannot display
legal DEL/C1 control bytes. Source byte offsets and UTF-8 boundaries are retained.
Automated checks on main6fa21acf pass at984db983. The paired application from
305cd0f5 passes confined and functional native checks: explicit selected metadata,
paged declarations/raw bytes, System/light/dark hex, source-change handling and
File/Run/FD/normal-Quit cleanup. A separate third cohort at the same305cd0f5
pair passes native400×270 presentation and normal cleanup. A fresh build at
37454827 on main638 passes both confined commands and a new selected-member/
UTF-8-and-hex/Parquet COUNT/Plan/Profile/retained-Run/normal-Quit smoke; that
new smoke does not reassign the earlier full/minimum observations to its source.
The [scoped record](docs/research/iceberg-json-native-verification-20261024.md)
separates these selected-JSON observations and historical automated runs; they
do not accept the newer Complete factory source. Full read-only Iceberg support
now has scoped native verification of its finite ordinary local workflows.
The normal implementation connects same-Open finite row descriptors, generic
Rows, registered SQL and central-Task Preview with Some profiles and original
encoding/result ownership. The feature matrix passes by explicit source
composition; final review/publication remains open;
historical selected-JSON and dependency acceptance keep their own sources.

## Requirements

- macOS 26 or newer, with Xcode 26.4 or newer selected by `xcode-select`;
- Bun 1.4.2, pinned in `package.json`; the native launcher downloads a
  project-local copy when Bun is absent or a different version is active;
- Rust and Cargo installed through `rustup`; whole-app builds require Rust
  1.95 or newer, with tested `rust-toolchain.toml` version 1.98.1 prepared on
  first launch (see [build prerequisites](docs/BUILD.md));
- Protobuf compiler (`protoc`) compatible with the checked Worker descriptor
  set: 33.4 is the reference version and 36.2 is also verified;
- dependency registry access on the first build, or a populated local cache.

DataFusion `55.1.0` (Arrow/Parquet `59.3.0`) and the application dependency
graph are pinned by the workspace manifests and root `Cargo.lock`. No
separate DataFusion checkout is needed. Build caches can occupy several
gigabytes under `target/`.

## Quick start

From the repository root:

```bash
bun run dev
```

`npm run dev` uses the same launcher. If Bun and npm are both absent, run
`./run-dev.sh` directly; no separate frontend dependency install is needed.
The launcher checks the native prerequisites, selects Bun 1.4.2, prepares the
pinned Rust toolchain, synchronizes frontend dependencies with `bun.lock`,
and builds the Worker with all nine current format plugins, Query, Parquet
Generate and development test controls. Set `PRISENA_BUILD_CONFIG=<path>` to
choose another profile. The Tauri hook uses that same selection, then
generates the app icon and starts the frontend dev server and native Host. See
[Building Prisena](docs/BUILD.md) for what each command does and where the
Worker binary ends up.

1. Choose **Open File…** and select a Parquet file. The tracked
   [`test-data/prisena-demo.parquet`](test-data/prisena-demo.parquet) is a
   ready-to-use example. You can also add a local Workspace folder and open
   Parquet files from Explorer.
2. Use Outline, the structural Breadcrumb and the links on each page to move
   through Schema, Row Groups, Column Chunks, and Pages. The **Preview** Tool
   shows each page's rows as you open it; a Page shows its physical evidence
   as it opens, with its decoded entries in the **Physical entries** Tool.
3. Open **Query** and run SQL against `data`:

   ```sql
   SELECT COUNT(*) AS row_count FROM data;
   ```

   ```sql
   SELECT * FROM data LIMIT 100;
   ```

4. Open Results from the Run page to show its rows or batch summaries in the
   bottom Panel; its active state follows the Panel, while Plan or Profile
   stays on the page. Select a Plan operator to read it in the right Side
   Bar. The next Run opens on the address you chose last. A later query
   creates a new Run without replacing an older open Run. If you navigate away
   while it runs, completion leaves your newer browsing position in place.
5. To create sample files, choose **Data generator**, select TPC-H tables and
   Parquet settings, then choose a local output folder. Open the published
   files directly from the completed generation.

## Build and package

```bash
bun run dev         # native development app with all current format plugins
bun run dev:browser # preview the interface with labelled mock data; no native reads
bun run app:build   # release Worker sidecar + frontend + Prisena.app (unsigned)
```

The product configuration in [`build-configs/default.json`](build-configs/default.json)
selects only the full `parquet` plugin, with Query and Generate enabled. It
remains the fallback for direct Worker, frontend, browser-preview and app-bundle
builds. The native development launcher selects
[`all-formats-development.json`](build-configs/all-formats-development.json)
when `PRISENA_BUILD_CONFIG` is unset and passes that selection to the Worker,
Tauri and Vite. Set `PRISENA_BUILD_CONFIG=<path>` to override either fallback —
see [Building Prisena](docs/BUILD.md). The browser preview does not read real
files or execute DataFusion. Combining the plugins does not add native
acceptance beyond their recorded profiles.

Format contributions are declared under `plugins/formats/`; a declaration plus
one Rust adapter and, optionally, a frontend module is what a new format
needs — see the [plugin guide](docs/PLUGINS.md) for the adapter contract, the
Inspection Document, ownership and the native lifecycle. Without a frontend
module, a plugin is presented through its Inspection Document alone; `csv` is
the worked example.

## Demo Parquet file

The tracked demo contains 6,000 rows in 12 Row Groups, 15 physical leaf
columns, nested Struct/List values, Decimal and UTC Timestamp fields, ZSTD
compression, dictionary encoding, and statistics/index/Bloom-filter evidence.

Create a disposable copy without changing the tracked fixture:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

## Storage Browser selection

Local and S3 use the bounded Storage Browser. WP-L removes the old Explorer
listing, recognition, Open commands and fallback selection; `=0` no longer
selects another implementation.
`PRISENA_STORAGE_BROWSER=1` retains the explicit HDFS/SFTP/FTPS development
opt-in. The presence of `PRISENA_STORAGE_BROWSER_LEGACY`, with any value,
continues to deny that protocol opt-in for compatibility with existing launch
environments; it does not restore the old Explorer. This native protocol choice
is fixed for the process and cannot be changed by the WebView.
The [WP-F gate inventory](docs/research/storage-browser-default-path-gates-20261103.md)
retains the source-bound default-path evidence and the owner-directed
Sleep/Wake verification exception. Protocol and Reader acceptance stay separate.

## Current limitations

- macOS development builds only; there is no signed/notarized release,
  installer, updater, or compatibility promise.
- Parquet is the only default format. CSV is a development format without
  recorded native UI acceptance; the other formats removed under ADR-0155 are
  not on the current roadmap.
- Current product support is local-only. S3-compatible Connections remain a
  development capability with separate native, credential, and distribution
  acceptance gates; see [remote-reading status](docs/S3_REMOTE_READING.md).
  SFTP and FTPS Connections, browsing and **Open Copy** exist only on the
  opt-in Storage Browser path (`PRISENA_STORAGE_BROWSER=1`) and await native
  acceptance. Open Copy copies one Parquet file of at most 512 MiB into a
  temporary, unnamed copy on this Mac, which Open, Preview and SQL then read;
  there is no live remote reading, and directories, tables and larger files
  cannot be opened; see [SFTP Connections](docs/SFTP_CONNECTIONS.md) and
  [FTPS Connections](docs/FTPS_CONNECTIONS.md). FTPS is TLS only (no plaintext
  FTP or anonymous access) and each Connection trusts one explicitly
  confirmed certificate, so a renewed certificate must be confirmed again.
  HDFS configuration and native keytab import are implemented. Its opt-in
  Connection Check verifies NameNode authentication/protection only. HD-6 adds
  an opt-in Mounted Root Check and explicit/manual directory browsing, with
  fresh Kerberos acquisition for each finite operation and NameNode-reported
  coverage. Browsing native qualification is pending. An explicit
  `hdfs-development.json` selection implements metadata Open and retained
  evidence, with final source/native qualification still open; default product
  HDFS file reads, HDFS Preview/SQL and remote distribution remain unavailable.
  See [HDFS Reader](docs/HDFS_READER.md#current-implementation-boundary).
  See [HDFS Connections](docs/HDFS_CONNECTIONS.md).
- Open Tabs, Sessions, Roots and Run history are held in memory and are not
  restored after quitting. The Tool layout and its sizes, the main window's
  frame and view choices such as the Quick Look's colouring are remembered
  (ADR-0173, ADR-0174).
- Result capture retains up to 500 rows and 64 Arrow batch summaries. These
  are evidence windows, not complete result exports or a whole-app memory cap.
- Directory datasets, writes to opened files/tables, semantic comparison, and
  external query engines are outside the current product scope.
- Query results and Preview rows reach the interface as bounded Arrow IPC
  frames rendered by one shared virtualized grid; the retained window is a
  bounded evidence view, not a complete result export.

See [Security](SECURITY.md) for the known containment and delivery boundaries,
and [Local Acceptance](docs/LOCAL_ACCEPTANCE.md) for native verification status.

## Verification

```bash
bun run build
bun run test:frontend
bun run wire:check
bun run frontend-selection:check
cargo test --workspace --locked
```

Follow [Contributing](CONTRIBUTING.md) for the full Rust, frontend, and
native-smoke checklist for a given change.

## Documentation

- [Product Map](docs/PRODUCT_MAP.md) — current focus, capabilities, and
  deferred work.
- [Contributing](CONTRIBUTING.md) — setup, checks, and review workflow.
- [Building Prisena](docs/BUILD.md) — commands, selection, and the build
  identity.
- [Architecture](docs/ARCHITECTURE.md) — module boundaries and runtime contracts.
- [Format plugins](docs/PLUGINS.md) — declaration, adapter contract,
  Inspection Document, frontend contribution, native lifecycle, and how to add
  a format.
- [Domain Glossary](CONTEXT.md) — Workspace, Session, Run, and evidence terms.
- [Data Generator](docs/DATA_GENERATOR.md) — Parquet generation contract.
- [Architecture Decisions](DESIGN_DECISION.md) — current contract entry points
  and retained decisions; obsolete records have a separate historical archive.
- [Third-party Notices](THIRD_PARTY_NOTICES.md) — dependency attribution.

## Release and license

Version `0.1.0` is a development build. No license file has been selected;
redistribution and an open-source release require an explicit license decision
from the repository owner. Third-party material retains its own licenses.


The finite Delta implementation includes flat NoDV Name/Id mapping, nullable-add
and stable-ID rename through the original official provider/read plan. Compiled
components, scoped f985 native verification, passing feature-matrix composition
and pending final review/publication are separated in the
[table plan](docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27).
Captured action/CDF pages preserve original Version/ordinal and checkpoint
gaps; historical CDF payload rows remain unsupported. Held Parquet footer pages
retain declared evidence only. Table-member Page/Bytes/physical Preview and
ORC/Avro child detail remain unavailable; Delta captured-metadata Bytes and
legal standalone file inspection retain their own contracts.
