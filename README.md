# Prisena

Prisena is a local-first macOS data-engineering workbench for examining a
Parquet file, executing read-only SQL with Apache DataFusion, and inspecting
the resulting plans and Arrow batch summaries.

> [!IMPORTANT]
> This repository is an experimental, single-user prototype. It is not a
> production release and is not an official Apache Software Foundation
> project.

## Visual direction

![Prisena optical-layer brand foundation](docs/assets/prisena-optical-layer-concept.png)

Prisena is organized around successive inspection layers—from a local file and
its metadata to query plans and a focused result. The editable visual asset is
available at [docs/assets/prisena-optical-layer-concept.blend](docs/assets/prisena-optical-layer-concept.blend);
the image is the 1024px rendered brand foundation.

## Project status

| Area | Current state |
| --- | --- |
| Platform | macOS development build |
| Sources | One local `.parquet` or `.pq` file |
| Parquet inspection | Footer overview, nested schema, paged Row Groups, paged Column Chunks |
| DataFusion | Read-only SQL against the fixed table name `data` |
| Plans | Unoptimized/optimized logical, physical, and terminal-metrics text |
| Results | Fully drained execution with a bounded 500-row preview |
| Arrow | Total output batch count and up to 64 batch summaries |
| Persistence | In-memory session only |
| Distribution | No packaged, signed, or notarized application |

See [Product Map](docs/PRODUCT_MAP.md) for the complete current/deferred
capability map and [Architecture](docs/ARCHITECTURE.md) for runtime contracts.

## Why this exists

The prototype tests whether a dense, native-feeling workbench is an effective
way to move through this investigation path:

```text
local Parquet file
  -> footer and schema
  -> Row Group and Column Chunk metadata
  -> DataFusion SQL and plans
  -> limited result preview and Arrow batch evidence
```

The Rust backend owns file access, Parquet parsing, DataFusion execution, and
Arrow arrays. The WebView receives count-bounded metadata pages, row- and
cell-bounded result previews, and count-bounded batch descriptors. Complete
schema and plan text also cross this interface and do not yet have a total-byte
ceiling. A normal browser build uses mock data for visual development; only the
Tauri application reads real files and runs DataFusion.

## Requirements

- macOS with Xcode Command Line Tools;
- [Bun](https://bun.sh/) 1.x;
- Rust and Cargo compatible with the crate's minimum Rust version, 1.88;
- network access to the JavaScript and crates.io registries on the first build,
  or an already populated local dependency cache.

The Rust manifest targets the published crates.io DataFusion `54.1.0` release.
Because this is an application, the committed `Cargo.lock` fixes the resolved
DataFusion and transitive Arrow/Parquet versions for reproducible builds. No
sibling DataFusion source checkout is required.

The first build downloads JavaScript and Rust dependencies and may create
several gigabytes of debug output under `src-tauri/target/`.

## Quick start

From the repository root:

```bash
./run-prototype.sh
```

The script verifies Bun and Cargo, installs frontend dependencies when the
local Tauri CLI is absent, and starts `bun run tauri dev`.

To install exactly the locked frontend dependencies before starting:

```bash
bun install --frozen-lockfile
bun run tauri dev
```

## Use the workbench

1. Select **Open Parquet…**.
2. Choose one local `.parquet` or `.pq` file.
3. Inspect Overview, Schema, Row Groups, and Columns.
4. Query the file using the fixed table name `data`.
5. Inspect logical, physical, and terminal-metrics plans.
6. Inspect the bounded result window and Arrow batch summaries.

Queries are fully drained so `totalRows`, `totalBatches`, and terminal metrics
describe the completed output stream. Only one query runs at a time. If the
selected file's size or modification time changes, subsequent inspection and
query commands fail until the file is reopened.

## Demo Parquet file

The tracked fixture is
`test-data/prisena-demo.parquet`. It contains:

- 6,000 rows in 12 Row Groups;
- 15 physical leaf columns;
- nested Struct and List values;
- Decimal and UTC Timestamp fields;
- ZSTD compression and dictionary encoding;
- page statistics, Column/Offset indexes, and Bloom filters.

Regenerate a disposable copy without changing the tracked fixture:

```bash
cd src-tauri
cargo run --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

## Verification

Run the complete automated verification set from the repository root:

```bash
bun run build

cd src-tauri
cargo fmt --all -- --check
cargo test --lib --locked
cargo clippy --all-targets --locked -- -D warnings
```

Current automated coverage includes real Parquet metadata, DataFusion execution
through terminal metrics, and metadata paging boundaries. There are no
frontend unit tests, automated accessibility tests, or CI workflow yet. Native
file selection and the WebView bridge therefore still require a manual smoke
test; see [Contributing](CONTRIBUTING.md#verification-matrix).

## Appearance and language

The title-bar appearance menu provides system, light, and dark color modes plus
blue, cyan, violet, and amber accents. Theme state is session-only. Semantic
status and evidence colors are intentionally separate from accent colors.

All static UI copy comes from the typed English catalog. The i18n module owns
interpolation, document language, and locale-aware number, byte, and duration
formatting. English is the only catalog today. Raw source paths, Parquet values,
plans, metrics, warnings, and backend errors remain untranslated evidence.

## Current limitations

- Directory datasets and remote sources are not implemented.
- Run history, settings persistence, query cancellation, and timeouts are not
  implemented.
- Column/Offset indexes and Bloom filters report footer-declared availability;
  their contents and individual Data Pages are not decoded.
- Plans are virtualized text, not a structured or graphical DAG.
- Arrow inspection is batch-level; Array and Buffer trees are not exposed.
- Query rows cross the Tauri interface as JSON with row and cell limits, not
  Arrow IPC. Result width and total response bytes are not capped yet.
- Complete schema and plan payloads have no total response-byte ceiling.
- External Parquet Column Chunk files are reported but not followed.
- The source revision guard uses canonical path, file size, and modification
  time; it is not a content hash.
- Tauri bundling is disabled and the development configuration has no CSP.

These limitations are intentional prototype boundaries, not supported behavior
waiting behind hidden flags.

## Repository layout

```text
.
|-- src/                         React/TypeScript WebView
|   |-- api.ts                   frontend/native adapter seam
|   |-- types.ts                 shared frontend contracts
|   |-- components/              workbench views and virtualization
|   |-- i18n/                    typed English catalog and formatters
|   `-- theme/                   mode and accent state
|-- src-tauri/
|   |-- src/lib.rs               Tauri commands and native implementation
|   |-- examples/                reproducible Parquet fixture generator
|   `-- capabilities/            minimal Tauri permissions
|-- test-data/                   tracked reproducible fixture
|-- docs/assets/                visual concept reference and editable design asset
|-- docs/                        architecture, product map, and decisions
|-- AGENTS.md                    project instructions for coding agents
|-- CONTRIBUTING.md              development and review workflow
|-- SECURITY.md                  prototype threat model and reporting
`-- CHANGELOG.md                 notable changes by release
```

## Documentation

- [Product Map](docs/PRODUCT_MAP.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Architecture decision records](DESIGN_DECISION.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [Agent guide](AGENTS.md)

## Release and license

Version `0.1.0` is a development prototype. There is no compatibility promise,
installer, updater, code signature, notarization, or supported release channel.

No license file has been selected. Do not redistribute or present this project
as open source until the repository owner explicitly chooses and adds a
license.
