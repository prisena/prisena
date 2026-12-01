# Prisena

**English** · [简体中文](README.zh-CN.md)

**See what's really inside your Parquet files.**

Prisena is a desktop data engineering workbench for macOS. Read a file at
every level, from its schema and Row Groups down to the bytes of a single
Page, then run SQL against it and see the plan Apache DataFusion actually
executed.

**Website: [prisena.app](https://prisena.app)** ·
[Download](https://github.com/prisena/prisena/releases) ·
[User guide](docs/USER_GUIDE.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/overview-dark.webp">
  <img src="docs/assets/readme/overview-light.webp" alt="The Overview page of prisena-demo.parquet: row, Row Group and column counts, the file's byte layout drawn to scale, and a matrix of Row Groups by column coloured by stored bytes." width="100%">
</picture>

<sub>Screenshots show the interface preview, `bun run dev:browser`, which
replays responses the Worker recorded for the demo file.</sub>

> [!NOTE]
> **Status: early development.** Each release provides an unsigned build for
> Apple silicon Macs; you can also build from source. Parquet is the default
> product. The other formats and the remote storage listed below are
> development builds that you build from source. Prisena is an independent
> project, not an official Apache Software Foundation project.

## Why Prisena

Prisena helps a data engineer answer three questions about a file without
switching between command-line tools:

1. What structure and metadata does this file declare?
2. What did the query engine plan and execute for this SQL?
3. What rows and Arrow batches did that execution produce?

What you see comes from the file itself or from the engine's own output.
Where Prisena read or kept only part of something, the page says how much.

## What you can do

- **See the layout, drawn to scale.** The Structure overview draws the file's
  byte regions to scale, as its footer declares them, and shows how rows and
  bytes are spread across Row Groups and columns.
- **Walk the structure.** Move from the footer and nested schema to Row
  Groups, Column Chunks and physical Pages. Each level shows its compression,
  encodings, statistics, and index and Bloom-filter metadata where the file
  has them. Preview a window of rows for the page you are on.
- **Read a Page down to its bytes.** Open any Page to see its header, its
  decoded entries and its complete bytes in hexadecimal or binary, each part
  in its own colour. Select bytes to read them as numbers and see which
  header field holds them.
- **Run SQL and keep what it did.** Apache DataFusion runs read-only SQL
  against the open file as the table `data`, and against metadata tables such
  as `row_groups`, `column_chunks` and `pages`. Every run gets its own tab
  with its results, its plan as a map or as the engine's text, and a
  per-operator profile of the metrics it collected.
- **Generate test data.** Create TPC-H-derived Parquet datasets with
  configurable Row Groups, Pages, compression, dictionary encoding and
  indexes. Generation never overwrites an existing output directory.
- **Keep investigations side by side.** Open several files, arrange tabs in
  split panes or separate windows, and step back and forward through what you
  visited. Each file's revision and query runs stay independent.
- **Stay read-only.** Prisena never writes to the data it opens. It sends no
  telemetry and has no update channel.

The [user guide](docs/USER_GUIDE.md) describes each page, the Tools beside
it, the gestures and the keyboard shortcuts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/page-bytes-dark.webp">
  <img src="docs/assets/readme/page-bytes-light.webp" alt="A dictionary Page's Bytes page: its header and compressed payload as a hexadecimal grid with ASCII, and the Selected bytes Tool reading the first byte as the Page header's type field." width="100%">
</picture>

<sub>A dictionary Page's bytes. The Selected bytes Tool reads the first byte
as the Page header's `type` field.</sub>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/query-run-dark.webp">
  <img src="docs/assets/readme/query-run-light.webp" alt="A query Run: its executed physical plan as a map of operators with their metrics, the selected operator's attributes, and the result rows." width="100%">
</picture>

<sub>A query Run: the executed physical plan as a map, the selected operator
and the result rows.</sub>

## Formats and storage

Parquet is the default product and the only format in a default build.
`bun run dev` also compiles eight development plugins. Each one is local and
read-only, and supports a specific set of profiles; its guide records them
and what has been verified in the native app.

| Format | Opens | What you get | Build |
| --- | --- | --- | --- |
| [Parquet](plugins/formats/parquet/README.md) | `.parquet` or `.pq` file | Structure, Preview, Page detail and bytes, SQL, test-data generation | Default |
| [ORC](plugins/formats/orc/README.md) | `.orc` file | Schema, Stripes, columns and Streams, Row Index and Bloom details, Stream bytes, Preview, SQL | Development |
| [Avro](plugins/formats/avro/README.md) | `.avro` Object Container File | Header, writer schema and data Blocks, Block bytes, Preview, SQL | Development |
| [CSV](plugins/formats/csv/README.md) | `.csv` or `.tsv` file | Overview, inferred schema, sample rows, SQL | Development |
| [DuckDB](plugins/formats/duckdb/README.md) | `.duckdb` or `.ddb` file | Catalog, table Preview, multi-table SQL | Development |
| [Delta Lake](plugins/paused/delta/README.md) | Table directory | Log and checkpoint metadata, Preview, SQL, data-file footers | Paused until `deltalake-core` supports DataFusion 56 |
| [Iceberg](plugins/formats/iceberg/README.md) | Table directory | Current-snapshot metadata, Preview, SQL, data-file footers | Development |
| [Hudi](plugins/formats/hudi/README.md) | Table directory | Version 6 Copy-on-Write and Merge-on-Read tables: Preview, SQL, base-file footers | Development |
| [Paimon](plugins/formats/paimon/README.md) | Table directory | Snapshot, schema and manifest metadata, Preview, SQL | Development |

The [format catalog](docs/FORMAT_CATALOG.md) lists every declared function
and build selection.

A separate development selection adds Connections to remote storage. It
reads single Parquet files only:

| Storage | Browse | Open a Parquet file |
| --- | --- | --- |
| HDFS, SIMPLE or Kerberos | Mounted directories | Range reads: Preview, Page reads, SQL |
| S3 and compatible stores | Mounted bucket prefixes | Range reads: Preview, Page reads, SQL |
| SFTP | Mounted directories | **Open Copy**: a temporary copy of up to 512 MiB |
| FTPS | Mounted directories | **Open Copy**: a temporary copy of up to 512 MiB |

Start it with
`PRISENA_BUILD_CONFIG=build-configs/loopback-development.json bun run dev`.
Credentials are kept in a local [vault](docs/CREDENTIAL_VAULT.md) that you
can protect with a master password. See
[HDFS Connections](docs/HDFS_CONNECTIONS.md),
[HDFS reading scope](docs/HDFS_REMOTE_READING.md#reading-scope),
[S3 browsing](docs/STORAGE_BROWSER.md#s3-on-the-remote-development-selection),
[SFTP Open Copy](docs/SFTP_CONNECTIONS.md#opening-files) and
[FTPS Open Copy](docs/FTPS_CONNECTIONS.md#opening-files).

## Quick start

### Install a release

Download the Apple silicon `.dmg` from
[Releases](https://github.com/prisena/prisena/releases), open it and drag
Prisena to Applications. It needs macOS 26 or newer and contains the default
product, Parquet only.

The build is not signed with a Developer ID or notarized, so macOS blocks its
first launch. Open it once, then choose **Open Anyway** in System Settings →
Privacy & Security. Before that, check the download against `SHA256SUMS.txt`
from the same release.

### Open from Finder

In the default macOS bundle (`bun run app:build`), Control-click a `.parquet`
or `.pq` file in Finder and choose **Open With → Prisena**. To open this
file type in Prisena by double-clicking, select a file, press **⌘I**, choose
**Prisena** under **Open with**, then click **Change All**. Repeat for the
other extension if Finder treats it as a separate file type.

### Requirements

To build from source you need:

- macOS 26 or newer, with Xcode 26.4 or newer selected by `xcode-select`;
- Rust and Cargo installed through `rustup`; the tested toolchain, 1.98.1, is
  pinned in `rust-toolchain.toml` and prepared on first launch;
- the Protobuf compiler `protoc`; 33.4 is the reference version and 36.2 is
  also verified;
- network access for the first build, or a populated local dependency cache.

Bun is pinned at 1.4.2. The launcher downloads a project-local copy when Bun
is absent or a different version is active.

### Run the app

From the repository root:

```bash
bun run dev
```

`npm run dev` and `./run-dev.sh` start the same launcher, and no separate
install step is needed. The first launch downloads and compiles the whole
dependency graph, so it takes a while; build caches can occupy several
gigabytes under `target/`. To compile the Parquet plugin alone, run
`PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev`.

1. Choose **Open File…** and select a Parquet file. The tracked
   [`test-data/prisena-demo.parquet`](test-data/prisena-demo.parquet) is a
   ready-to-use example.
2. Follow the Outline, or the links on each page, from the Overview into
   Schema, Row Groups, Column Chunks and Pages. The **Preview** Tool shows
   the rows of the page you are on.
3. Open **Query** and run SQL against `data`:

   ```sql
   SELECT COUNT(*) AS row_count FROM data;
   ```

4. Read the Run's Results and Plan from its page, and its Profile when
   Collect metrics was on.
5. To create sample files, choose **Data generator**, pick TPC-H tables and
   Parquet settings, then choose a local output folder.

### Other commands

| Command | What it does |
| --- | --- |
| `bun run dev:browser` | Previews the interface with labelled mock data; it reads no files and runs no queries |
| `bun run app:build` | Builds an unsigned `Prisena.app` with the default selection, Parquet only |

[Building Prisena](docs/BUILD.md) explains build selections, the Worker
binary and every other command.

## Limitations

- **Unsigned preview builds.** Releases are early development builds for
  Apple silicon Macs. They are not signed with a Developer ID or notarized,
  have no installer or updater, and make no compatibility promise between
  versions.
- **One default format.** Parquet is the only format in the default product.
  The other eight are development plugins with limited profiles.
- **Local by default.** The default build reads local files and directories.
  Remote storage is a development selection for single Parquet files; table
  formats on remote storage are not implemented.
- **One source per query.** SQL is read-only and scoped to one opened file or
  table. Directories of loose Parquet files, catalogs and queries across
  sources are not supported.
- **Results are a window, not an export.** A run keeps 500 result rows and 64
  Arrow batch summaries by default, adjustable in Settings, while its totals
  come from the complete execution.
- **No session restore.** Open tabs and run history are held in memory and
  are not restored after quitting. The layout, the main window's frame and
  view choices are remembered.
- **One trusted local user.** Queries have no default time limit, and there
  is no whole-application memory ceiling. Do not open untrusted files on a
  sensitive machine.

The [Product Map](docs/PRODUCT_MAP.md#deferred-work-and-limits) lists
deferred work, [Security](SECURITY.md) the trust model and known risks, and
[Local Acceptance](docs/LOCAL_ACCEPTANCE.md) what has been verified in the
native app.

## Documentation

Using Prisena:

- [User guide](docs/USER_GUIDE.md) — pages, Tools, gestures and keyboard
  shortcuts.
- [Product Map](docs/PRODUCT_MAP.md) — current capabilities and deferred
  work.
- [Data Generator](docs/DATA_GENERATOR.md) — what generation writes.
- [Storage Browser](docs/STORAGE_BROWSER.md) — browsing local and remote
  directories.

Building and contributing:

- [Building Prisena](docs/BUILD.md) — commands, build selections and the
  build identity.
- [Contributing](CONTRIBUTING.md) — setup, checks and review workflow.
- [Plugin authoring](docs/PLUGIN_AUTHORING.md) and
  [Format plugins](docs/PLUGINS.md) — how to add a format and the contract
  it implements.

Design:

- [Architecture](docs/ARCHITECTURE.md) — module boundaries and runtime
  contracts.
- [Domain Glossary](CONTEXT.md) — Workspace, Session, Run and evidence terms.
- [Architecture Decisions](DESIGN_DECISION.md) — current contract entry
  points and retained decisions.
- [Third-party Notices](THIRD_PARTY_NOTICES.md) — dependency attribution.

## Contributing

[Contributing](CONTRIBUTING.md) covers the development environment, the
checks for each kind of change and the review workflow. A new format is one
declaration and one Rust crate; `bun run plugin:new <id>` writes a scaffold
that compiles.

## License

Prisena is licensed under the [Apache License, Version 2.0](LICENSE).
Copyright 2026 Prisena contributors. Third-party material keeps its own
licenses; see [Third-party Notices](THIRD_PARTY_NOTICES.md).

Apache Parquet, Apache Arrow, Apache DataFusion, Apache ORC, Apache Avro,
Apache Iceberg, Apache Hudi and Apache Paimon are trademarks of The Apache
Software Foundation. Delta Lake, DuckDB, TPC-H and other names are trademarks
of their respective owners. Prisena is not affiliated with or endorsed by any
of them.
