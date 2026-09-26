# Prisena

**A desktop data engineering workbench, starting with Parquet.**

Prisena helps data engineers understand the files behind their pipelines.
Inspect storage structure, preview records, run read-only SQL, and follow a
query from its execution plan to its Arrow output in one macOS application.

**Parquet is the currently supported format.** ORC, Avro, CSV, Paimon,
Iceberg, Delta Lake, and Hudi are under development and are disabled in the
default build.

> [!NOTE]
> Prisena is under active development. Current support means local Parquet
> workflows in the development application; it does not imply a production
> release. Prisena is an independent project, not an official Apache Software
> Foundation project.

## What you can do

- **Understand a Parquet file.** Explore its footer, nested schema, Row Groups,
  Column Chunks, and physical Pages. Inspect compression, encodings,
  statistics, indexes, and Bloom-filter evidence where available.
- **See how data is laid out.** Quick Look visualizes structure and load
  distribution. Drill into a Row Group or column and preview a bounded window
  of its data.
- **Inspect physical details.** Explicit Page Introspect exposes bounded
  decoded-position evidence and a retained sample of stored bytes.
- **Query with SQL.** Apache DataFusion executes read-only queries against the
  open file as `data`. Each successful query gets its own Run with plans,
  metrics, results, and Arrow batch summaries.
- **Generate test data.** Create new TPC-H-derived Parquet datasets with
  configurable Row Groups, Pages, compression, dictionary encoding, and
  indexes. Generation never overwrites an existing output directory.
- **Keep investigations organized.** Open multiple files, arrange Tabs in
  split Panes or Editor Windows, and keep each file's revision and query
  results independent.

Opened data stays read-only. File structure is captured at Open; Preview and
Introspect perform explicit, bounded reads. Query results retain a bounded
window while reporting totals from the completed execution.

## Saved credentials

Connections collect S3 credentials in a native input window. A shared local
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

| Format | Current status |
| --- | --- |
| Parquet (`.parquet`, `.pq`) | Inspection, Preview, Introspect, SQL, and test-data generation enabled by default |
| ORC, Avro OCF, CSV | Under development; disabled by default |
| Apache Paimon, Apache Iceberg, Delta Lake, Apache Hudi | Under development; disabled by default |

The repository retains the other format implementations, fixtures, and tests
for continued development. Their presence is not a current product support
claim. See the [Product Map](docs/PRODUCT_MAP.md) for development scope and
[ADR-0149](docs/decisions/0149-focus-the-default-product-on-parquet.md) for the
Parquet focus.

## Requirements

- macOS 26 or newer, with Xcode 26.4 or newer selected by `xcode-select`;
- Bun 1.4.0, pinned in `package.json`;
- Rust and Cargo, selected by the pinned `rust-toolchain.toml` (1.94.0);
- Protobuf compiler (`protoc`) compatible with the checked Worker descriptor
  set: 33.4 is the reference version and 36.2 is also verified;
- dependency registry access on the first build, or a populated local cache.

DataFusion `54.1.0` and the application dependency graph are pinned by the
workspace manifests and root `Cargo.lock`. No separate DataFusion checkout
is needed. Build caches can occupy several gigabytes under `target/` and
`.scratch/`.

## Quick start

From the repository root:

```bash
bun install --frozen-lockfile
bun run dev
```

This prepares the Parquet Worker, compiles the app icon, starts the frontend,
and launches the native application. `./run-dev.sh` is the equivalent direct
entry point.

1. Choose **Open File…** and select a Parquet file. The tracked
   [`test-data/prisena-demo.parquet`](test-data/prisena-demo.parquet) is a
   ready-to-use example. You can also add a local Workspace folder and open
   Parquet files from Explorer.
2. Use Outline and the structural Breadcrumb to move through Schema,
   Row Groups, Column Chunks, and Pages. Choose **Preview data** for records
   or **Introspect** on a Page for physical evidence.
3. Open **Query** and run SQL against `data`:

   ```sql
   SELECT COUNT(*) AS row_count FROM data;
   ```

   ```sql
   SELECT * FROM data LIMIT 100;
   ```

4. Inspect the new Run's Plans, Results, and Arrow views. A later query
   creates a new Run without replacing an older open Run.
5. To create sample files, choose **Data generator**, select TPC-H tables and
   Parquet settings, then choose a local output folder. Open the published
   files directly from the completed generation.

## Build and preview

```bash
bun run prisena:plan   # Inspect the resolved application composition
bun run prisena:build  # Build the local, unsigned macOS application
bun run dev:browser   # Preview the interface with labelled mock data
```

The default configuration in [`build-configs/default.json`](build-configs/default.json)
selects only Parquet, with SQL and Parquet generation enabled. Native builds
and ordinary browser previews use that same configuration. Selection controls
the Worker Cargo features, frontend registration, and available operations.
The browser preview does not read real files or execute DataFusion.

Contributors can select an explicit development configuration under
`build-configs/` using `--config`; see the
[Application Build Plan](docs/APPLICATION_BUILD_PLAN.md). These development
variants do not expand current product support. Public Query and generation
can be disabled independently; disabling Query does not guarantee removal of
internal DataFusion dependencies.

Format contributions are declared under `plugins/formats/`; selected frontend
modules provide their pages, navigation, Outline and Breadcrumbs.

- **Parquet plugins:** complete plugins own their private File, Session, Tab
  and Run models through the typed same-build SDK. Three independent development
  plugins exercise Open-only, Query/Generate and metadata/data Preview variants.
  The [SDK local acceptance](docs/research/parquet-plugin-sdk-acceptance-20260926.md)
  records exact default and development candidates.
- **Deferred:** migration of the other formats' remaining shared state and
  private-child composition, and adding an unknown format without shared edits.
  Distribution and remote-release acceptance remain separate.

See [Format Plugin composition](docs/FORMAT_PLUGIN_COMPOSITION.md) for
implemented boundaries and remaining work.

## Demo Parquet file

The tracked demo contains 6,000 rows in 12 Row Groups, 15 physical leaf
columns, nested Struct/List values, Decimal and UTC Timestamp fields, ZSTD
compression, dictionary encoding, and statistics/index/Bloom-filter evidence.

Create a disposable copy without changing the tracked fixture:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

## Current limitations

- macOS development builds only; there is no signed/notarized release,
  installer, updater, or compatibility promise.
- Parquet is the only format enabled in the default application. Other
  formats are under development.
- Current product support is local-only. S3-compatible Connections remain a
  development capability with separate native, credential, and distribution
  acceptance gates; see [remote-reading status](docs/S3_REMOTE_READING.md).
- Workspace layout, open Sessions, and Run history are held in memory and are
  not restored after quitting.
- Result capture retains up to 500 rows and 64 Arrow batch summaries. These
  are evidence windows, not complete result exports or a whole-app memory cap.
- Directory datasets, writes to opened files/tables, semantic comparison, and
  external query engines are outside the current product scope.

See [Security](SECURITY.md) for the known containment and delivery boundaries,
and [Local Acceptance](docs/LOCAL_ACCEPTANCE.md) for native verification status.

## Verification

```bash
bun run build
bun run test:frontend
bun run frontend-selection:check
cargo test --locked -p prisena-format-plugin-build
```

The selected-bundle audit checks the default Parquet frontend and explicit
development variants. The complete repository still tests formats under
development; a workspace-wide Cargo test is not a Parquet-only application
build. Follow [Contributing](CONTRIBUTING.md) for Rust, native, and
change-specific checks.

## Documentation

- [Product Map](docs/PRODUCT_MAP.md) — current focus, development capabilities,
  and deferred work.
- [Contributing](CONTRIBUTING.md) — setup, checks, and review workflow.
- [Application Build Plan](docs/APPLICATION_BUILD_PLAN.md) — configuration,
  compilation, packaging, and verification.
- [Architecture](docs/ARCHITECTURE.md) — module boundaries and runtime contracts.
- [Format Plugin Composition](docs/FORMAT_PLUGIN_COMPOSITION.md) — frontend
  and native plugin ownership, capabilities, lifetime and remaining format scope.
- [Plugin SDK](docs/FORMAT_PLUGIN_SDK.md) — authoring, contract identities,
  generated registration and conformance.
- [Domain Glossary](CONTEXT.md) — Workspace, Session, Run, and evidence terms.
- [Data Generator](docs/DATA_GENERATOR.md) — Parquet generation and development
  writer contracts.
- [Architecture Decisions](docs/decisions/) — the decisions behind the design.
- [Third-party Notices](THIRD_PARTY_NOTICES.md) — dependency attribution.

## Release and license

Version `0.1.0` is a development build. No license file has been selected;
redistribution and an open-source release require an explicit license decision
from the repository owner. Third-party material retains its own licenses.
