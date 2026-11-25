# Prisena

**A desktop data engineering workbench, starting with Parquet.**

Prisena helps data engineers understand the files behind their pipelines.
Inspect storage structure, preview records, run read-only SQL, and follow a
query from its execution plan to its Arrow output in one macOS application.

**Parquet is the only format in the default product.** The [format catalog](docs/FORMAT_CATALOG.md) links development selections and supported profiles.

The native development launcher (`bun run dev`, `npm run dev` or `./run-dev.sh`)
selects all declared plugins through
[`all-formats-development.json`](build-configs/all-formats-development.json).
An explicit `PRISENA_BUILD_CONFIG` selects a different profile. Each plugin's
supported sources, limits and recorded native acceptance still apply.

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
page, and a Page's detail when a local Page opens. Query results retain a
bounded window while reporting totals from the completed execution.

## Format support

The [generated format catalog](docs/FORMAT_CATALOG.md) lists declarations,
Functions, build selections and each plugin's guide. The Workbench presents
the Inspection Document each Worker returns. The
[Product Map](docs/PRODUCT_MAP.md) owns current product scope.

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
and builds the Worker with all declared format plugins, Query, Parquet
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

## Storage Browser

The Explorer uses the bounded Storage Browser for directories selected through
the macOS filesystem picker. The opt-in `loopback-development.json` selection
also supports SIMPLE and Kerberos HDFS with ordered NameNodes, including stock
protected DataNode transfer. Add a
Connection and mounted path, check and browse the directory, then use **Open**
or **Open As** on an ordinary replicated Parquet file. It supports Preview,
Page detail, Page bytes and single-file read-only SQL. The automated fixture
uses stock Hadoop 3.5.0. Paired native acceptance is tracked in the run-sheet.
[HDFS Connections](docs/HDFS_CONNECTIONS.md) ·
[Native run-sheets](docs/LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-native-file-acceptance)

The same development selection supports SFTP mounted directory browsing.
Save credentials in the native Vault and use Check Path to see the presented
host key. Verify its fingerprint before browsing in Explorer.
Use **Open Copy** on a Parquet file to capture up to 512 MiB for inspection,
Preview and SQL.
[SFTP browsing and Open Copy](docs/STORAGE_BROWSER.md#sftp-on-the-remote-development-selection)

The remote development selection supports explicit and implicit FTPS
Connections, mounted path checks and read-only Explorer browsing. Confirm
the server certificate and activate a saved path to browse its directories.
Use **Open Copy** to inspect or query a temporary Parquet copy of up to
512 MiB.
[FTPS Connections and Open Copy](docs/FTPS_CONNECTIONS.md#opening-files)

## Current limitations

- macOS development builds only; there is no signed/notarized release,
  installer, updater, or compatibility promise.
- Parquet is the only default format. CSV is a development format without
  recorded native UI acceptance; the other formats removed under ADR-0155 are
  not on the current roadmap.
- The default build uses local files and directories. HDFS HA, other remote
  protocols and remote table formats are
  deferred. [Remote reading scope](docs/HDFS_REMOTE_READING.md#reading-scope)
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
cargo test --workspace --locked --features prisena-default-worker/test-support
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
