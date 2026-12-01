# Format plugins

> The default catalog reads local filesystem sources. The opt-in development
> catalog also serves stock HDFS Parquet through the Host Range Channel. The
> earlier remote plugin and Reader records describe the paused branch.
> [Remote range sources](#remote-range-sources)

This guide owns the declaration, Inspection Document, frontend contribution,
recognition and authoring workflow. The [Worker contract](PLUGIN_WORKER.md)
covers the adapter and resource policy. The [native lifecycle](PLUGIN_NATIVE_LIFECYCLE.md)
covers Host admission, Jobs, payloads, Sessions and recovery.
[Plugin diagnostics](PLUGIN_DIAGNOSTICS.md) covers failure analysis and recording.
[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
governs the plugin path. [Building Prisena](BUILD.md) owns build commands, selection and
the build identity; [Architecture](ARCHITECTURE.md) owns the module map and
lifetime rules; [Application Settings](APPLICATION_SETTINGS.md) owns the
configurable Job policy. It replaces the five `FORMAT_PLUGIN_*` guides, archived
under [research](research/) on 2026-09-28.

Start with the walkthrough when authoring or diagnosing a plugin.
[Plugin authoring](PLUGIN_AUTHORING.md)

Everything below describes the implemented source tree unless it says
**deferred** or **not verified**. Browser Mock evidence proves presentation
only; native behavior needs the native checks in
[Local Acceptance](LOCAL_ACCEPTANCE.md).

## What a plugin is

A plugin is repository-owned and statically compiled. Its own sources are:

```text
plugins/formats/<id>/plugin.json                  the declaration
plugins/formats/<id>/native/                      the native crate (`prisena-plugin-<id>`): the Rust adapter
plugins/formats/<id>/leaf/                        optional format leaf crate
plugins/formats/<id>/wire/                        optional engine-free crate of its payload types (`prisena-plugin-<id>-wire`)
plugins/formats/<id>/frontend/                    optional frontend module, its components and stylesheets
plugins/formats/<id>/generator/                   Generator options, exactly when it declares Generate
plugins/formats/<id>/i18n/en.ts                   optional catalog of its own messages
```

The generator registers each native crate and its `plugin-<id>` feature in
`crates/prisena-default-worker/Cargo.toml`. A native crate builds on
`crates/prisena-plugin-sdk` and its own leaf crates. Every selected plugin is compiled
into the one Worker binary, `prisena-default-worker`, behind that feature; the
Host runs one application-wide, lazily started process per plugin
(`--plugin <id>`), shared by every owner Window. The Workbench presents every
plugin the same way: from the Inspection Document its Worker returns. An
optional frontend module adds only renderers for its own `custom` blocks and
its SQL defaults. Build selection and startup admission govern adapter-only
Retry and paired rebuilds. [Start, Hello and epochs](#start-hello-and-epochs)

The default product selects Parquet. Build configurations also select
development plugins. The build configuration and plugin declarations own
selection and compile-time capabilities.
[Build selection](BUILD.md#selection)

The [format catalog](FORMAT_CATALOG.md) links each plugin to its supported profiles and acceptance.

The historical Reader role belongs to the paused remote-storage branch.
[HDFS Reader record](research/HDFS_READER.md)

Capability subsets and several plugins of one format are covered by synthetic
declarations in the frontend and Worker catalog tests.

| Owner | Owns |
| --- | --- |
| Declaration | Plugin, format and target identity, target shape, capabilities, Functions, recognition, Open presentation, entry points |
| `scripts/format-plugins.ts` | Validation of every declaration and the generated frontend facts, registration, selection constants, Generator registration, Worker factory table and each native crate's declaration |
| Build configuration | Which plugins, Query and Generate are compiled, as Vite defines and Cargo features ([Building Prisena](BUILD.md#selection)) |
| Native adapter (`plugins/formats/<id>/native`) | Parsing, bounded evidence and live reads, the Inspection Document, the Session's DataFusion table, generation |
| Plugin SDK (`prisena-plugin-sdk`) | Declared facts and the operation catalog they imply, Session retention, source helpers, Document and `rows` encoding |
| Worker runtime | Jobs, scheduling, authority gates, cancellation and drain, result transfer, the one Query executor |
| Host (`prisena-core`, `prisena-format-plugin-host`, `src-tauri`) | Description and admission, recognition, source and output authority, supervision, epochs, Job events, result delivery; engine-free (`bun run format-host:check`) |
| Workbench | Windows, Tabs, layout, one typed Document state, one Document renderer, one Arrow grid, the shared Run page |
| Frontend module (optional) | Renderers of its own `custom` block kinds, SQL defaults and completion |

Frontend modules share the Workbench's WebView. Process isolation is backend
isolation: each Worker process is confined by a Seatbelt profile
([ADR-0167](decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md)),
and the frontend is not.

## The declaration

`plugins/formats/<id>/plugin.json` is a closed `prisena-format-plugin-source-v13`
document of at most 1 MiB with a closed set of fields. The plugin directory
holds its native crate, its optional `leaf/` and `wire/` crates, and its
optional `frontend/`, `generator/` and `i18n/` sources. A plugin may
also include a `README.md` with its own authoring and verification notes.

| Field | Rule |
| --- | --- |
| `schemaVersion` | `prisena-format-plugin-source-v13` |
| `id` | Lowercase kebab-case, at most 64 bytes, equal to the directory name |
| `formatId` | Lowercase alphanumeric, at most 64 bytes (`parquet`, `csv`); it prefixes Function ids and operation keys. Several plugins may share a format |
| `targetKind` | Lower-camel Inspection target (`parquetFile`). Plugins of one format declare the same target and shape; a target belongs to one format |
| `targetShape` | `file` or `directory`: whether a target, and a generated output, is one file or one directory tree |
| `capabilities` | Unique subset of `open`, `metadataPreview`, `dataPreview`, `query`, `generate`; `open` is mandatory |
| `functions` | An object from each Function id to its class, at most 128 entries in sorted order. Ids are `<formatId>.<kebab-name>` of at most 96 bytes whose snake-case form is not a Rust keyword or a `PluginSessions` method |
| `sources` | At least one source for Open, LiveRead and Query. Declaration order is `localFile`, `localDirectory`, `remoteRange`, `capturedCopy`. The two remote authorities require a file target and an [opt-in build](#remote-range-sources). |
| `recognition` | File: `extensions` (1–16 unique lowercase extensions, at most 24 bytes each) plus optional `magic.start`/`magic.end` (printable ASCII or lowercase hex, 1–64 bytes) and `magic.extensionless`. Directory: only `directory.markers`, 1–4 literal `{path, kind: "file" \| "directory"}` predicates, all required; see Recognition below |
| `open` | `label` and `hint` use the application or declared plugin catalog. `icon` is a Workbench icon, `order` is unique (0–65535), and `picker` is `file`, `directory` or `tableWithMetadata`. Optional `start` gives a label and help. Optional `progress` names the metadata capture unit with a label, detail and icon. |
| `frontend` | Optional `{entry, moduleExport}`: a `.ts`/`.tsx` file under the plugin's `frontend/`, named relative to the plugin directory (`frontend/parquet.ts`), that exports it |
| `generator` | `{entry, moduleExport}`: a `.ts` file under the plugin's `generator/` (`generator/parquet.ts`), present exactly when `generate` is declared; one Generator per format |
| `messages` | Optional `{entry, moduleExport}`: a `.ts` file under the plugin's `i18n/` (`i18n/en.ts`) exporting the plugin's own message catalog, merged into the application's when the plugin is selected; the declaration's own keys (`open.label` and the rest) may be in it |
| `querySettings` | Optional, requires `query`: 1–16 switches the plugin adds to the Query Engine domain, each `{key, kind: "boolean", displayName, default, label, description, note?, engineKeys}`. `key` is a lower-camel identifier the engine does not own (`memoryLimitMib`, `diskSpill`, `executorThreads`, `targetPartitions`, `batchSize`), stored as `queryEngine.<key>`; `displayName` is the English name its Query declaration states; the message keys are the application's or the plugin's own; `engineKeys` are 1–8 DataFusion configuration keys (`datafusion.execution.parquet.pushdown_filters`) the shared executor assigns the value. Plugins that declare one key declare it identically |
| `queryTableLayout` | Optional closed native layout: `dataWithMetadata` (default) or `schemaQualified` (requires `query`). The latter generates a `QueryBinding` callback and disables the engine's virtual `information_schema` before constructing the actual Query context |
| `levels` | Optional, 1–4 structural levels of the plugin's documents in palette-slot order, each `{id, icons}`: a lower-camel `id` a table column's `level` names, and 1–32 bound Workbench icons the level's pages, cards, crumbs and Outline rows name. The first level is drawn in the slot `level-1` (`--level-1`), and so on; the target's `open.icon` is the file and no level's. Across plugins an id or an icon takes one slot. Parquet declares `rowGroup`, `columnChunk` and `page`; the four table plugins declare the same three for a held data file's footer and `tableDataFile`, their table's data file, in slot 4 |
| `native.adapter` | The adapter struct at the root of the native crate `native/` (package `prisena-plugin-<id>`), whose `src/lib.rs` defines it and includes the generated `declaration.generated.rs` |
| `native.privatePayloadRevision` | Optional positive 32-bit revision, default `1`. Increase it when an incompatible private request or reply shape changes outside the plugin's wire crate. |
| `native.sessionStore` | Optional Boolean, default `false`. With `true`, the native declaration provides `impl_session_store!` for an adapter whose `sessions` field is an SDK `SessionStore`. |

Capabilities and Functions agree: `open` requires `<formatId>.open` and
`<formatId>.recognize`; `dataPreview`, `query` and `generate` require
`<formatId>.preview`, `.query` and `.generate`, and those names require their
capability. Every other Function is a metadata read: it requires
`metadataPreview`, which in turn needs at least one of them.

A Function's class is how its operation runs. The capability Functions have
fixed classes: `open` is `open`, `recognize` is `control` (the Host recognizes
from the declared rules; it never runs as a Job), `preview` is `liveRead`,
`query` is `engineExecution` and `generate` is `generation`. A metadata
Function is a `retainedProjection` (no source read) or a `liveRead`.

Derived, never written in `plugin.json`: the provider identity
`prisena.plugin.<id>.v1`, each Function's operation key `<function>.v1` and
the authority it requires (an Open, live read or Query requires the declared
`sources`, a generation the output transaction, a projection or control
nothing), the Query profiles of the engine-backed Function, and the Worker
features a build enables (`plugin-<id>`, `query`, `generate`). `open.picker`
chooses the native dialog intent independently of `targetShape`: file targets
use `file`, directory targets use `directory` or `tableWithMetadata`. The latter
authorizes one explicitly chosen root plus one contained metadata file.
`targetShape` still decides the generated target shape. See
[ADR-0190](decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md).

An optional native-only `native.fileReadLease` declares an Open admission policy
for a file target whose only source is `localFile`. Its closed fields are
`mode: "sharedOfdWholeFile"`, a nonnegative safe-integer `maximumSourceBytes`,
and `absentSuffixes`: zero to four unique literal suffixes sorted by UTF-8 bytes,
each nonempty, at most 32 UTF-8 bytes and containing no NUL, `/` or `\`.
The generator emits `DeclaredFileReadLease` into the native manifest; the SDK
puts its typed policy only on Open's `OperationDeclarationV1`. Native catalog
validation additionally caps source bytes at `i64::MAX`. The policy is retained
by validated operation selection and deferred Opening routes. It introduces no
WebView request flag and no source path or FD number. The eight earlier
repository plugins omit it. DuckDB declares the exact three WAL suffixes and
16 GiB cap. Its first actual application source-admission/metadata workflow is
[verified at b99d1001](research/duckdb-metadata-native-verification-20261027.md);
rows/resource adoption remains separate. Synthetic declarations retain their
generic mechanism scope.
[ADR-0217](decisions/0217-admit-declared-standalone-file-read-leases.md) and the
[DuckDB plan](DUCKDB_PLUGIN_PLAN.md) separate implementation from native adoption.

The `csv` declaration needs no frontend module:

```json
{
  "schemaVersion": "prisena-format-plugin-source-v13",
  "id": "csv",
  "formatId": "csv",
  "targetKind": "csvFile",
  "targetShape": "file",
  "capabilities": ["open", "metadataPreview", "dataPreview", "query"],
  "functions": {
    "csv.open": "open",
    "csv.preview": "liveRead",
    "csv.query": "engineExecution",
    "csv.recognize": "control",
    "csv.schema": "retainedProjection"
  },
  "sources": ["localFile"],
  "recognition": { "extensions": [".csv", ".tsv"] },
  "open": { "label": "app.csvFile", "hint": "app.csvExtensions", "icon": "csvFile", "order": 20, "picker": "file" },
  "messages": { "entry": "i18n/en.ts", "moduleExport": "csvMessages" },
  "native": { "adapter": "CsvAdapter" }
}
```

`plugins/formats/parquet/plugin.json` shows the rest: `PAR1` magic at both
ends, an Open `start` action, an Open `progress` unit (its capture counts Row
Groups), all five capabilities, metadata Functions of both classes, local and
remote `sources`, a `frontend` entry, a `generator` entry and one Query
switch, filter pushdown.

### Generated outputs

```sh
bun run format-plugins:write   # validate and rewrite the generated outputs
bun run format-plugins:check   # validate, render to memory, fail on any difference
```

`scripts/format-plugins.ts` validates every declaration, the rules across them
(unique `open.order`, one target per format, one Generator per format) and the
facts they name: entry files exist, are not symlinks and literally export
their symbol, the native crate is the package `prisena-plugin-<id>` whose
`src/lib.rs` defines the adapter struct and includes its declaration, a wire
crate, when there is one, is the package `prisena-plugin-<id>-wire`, the
message keys and the icon name exist. A declared Generate capability requires
the native Cargo `generate` feature. The generator produces these outputs.

| Output | Content |
| --- | --- |
| `build-configs/all-formats-development.json` | Every declared plugin in Open order with capability-derived Query and Generate, test controls and Developer Detail |
| [`docs/FORMAT_CATALOG.md`](FORMAT_CATALOG.md) | Targets, capabilities and Functions in Open order, with linked guides and named build configurations |
| Marked block in `Cargo.toml` | The `plugins/formats/*/leaf` workspace member glob when a plugin supplies a leaf crate. Cargo treats an unmatched member glob as a literal path. |
| Marked blocks in `crates/prisena-default-worker/Cargo.toml` | Sorted `plugin-<id>` features and optional native dependencies, plus weak forwarding for declared Generate and native `test-support` features |
| `src/formats/frontend/manifests.generated.ts` | One frozen fact object per plugin (`PLUGIN_MANIFEST_<ID>`), `PLUGIN_MANIFESTS` and the derived types `PluginManifest`, `PluginId`, `FormatId`, `TargetKind`, `TargetShape`, `FormatFunctionId` |
| `src/buildSelection.ts` | `PLUGIN_SELECTED_<ID>`, `BUILD_QUERY`, `BUILD_GENERATE`, `BUILD_GENERATOR`, `SELECTED_PLUGIN_MANIFESTS` and the built plugin ids, formats and target kinds (`BUILT_PLUGIN_IDS`, `BUILT_FORMAT_IDS`, `BUILT_TARGET_KINDS`) |
| `src/formats/frontend/plugins.generated.ts` | `BUNDLED_PLUGINS`: `defineDocumentPlugin(pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE), frontend?, generator?)` per selected plugin |
| `src/formats/generator/bundled.generated.ts` | `BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS`: one Generator contribution per format with a selected Generate plugin |
| `src/i18n/plugins.generated.ts` | `PluginMessages`, every declared plugin's keys for `MessageKey`; `PluginMessagesAreDisjoint`, which fails to compile when two catalogs (the application's included) share a key; `SELECTED_PLUGIN_MESSAGES`, the selected plugins' messages the catalog merges |
| `crates/prisena-default-worker/src/plugin_factories.generated.rs` | `COMPILED`: each plugin behind `#[cfg(feature = "plugin-<id>")]` with its native crate's `MANIFEST` and `create` |
| `crates/prisena-default-worker/src/host_tests.generated.rs` | Worker test modules and conformance drivers from `native/host_tests/mod.rs` entries, plus the guard requiring `test-support` for the native crates that declare it |
| `plugins/formats/<id>/native/src/declaration.generated.rs` | The plugin's manifest facts (`MANIFEST`), the trait of its declared Functions (`<Plugin>Functions`), the wrapper that serves an implementation as its operations (`<Plugin>Plugin`) and `create`, the adapter the Worker serves |

The generator inventories the versioned build configurations for the
format catalog. The active build selection enters through Vite defines and Cargo
features. Without Vite defines (Bun tests) each format's first plugin by
`open.order` is selected, with Query and Generate. Commit changed inputs and
the regenerated outputs together.

## The Worker adapter

[Worker adapter](PLUGIN_WORKER.md#the-worker-adapter)

### Bounds and authority

[Bounds and authority](PLUGIN_WORKER.md#bounds-and-authority)

### Covered Session publication

[Covered Session publication](PLUGIN_WORKER.md#covered-session-publication)

### Query is a runtime service

[Query is a runtime service](PLUGIN_WORKER.md#query-is-a-runtime-service)

### Generation

[Generation](PLUGIN_WORKER.md#generation)

## Payloads across the boundary

[Payloads across the boundary](PLUGIN_NATIVE_LIFECYCLE.md#payloads-across-the-boundary)

### Query Plan evidence and shortfalls

[Query Plan evidence and shortfalls](PLUGIN_NATIVE_LIFECYCLE.md#query-plan-evidence-and-shortfalls)

## The Inspection Document

`crates/prisena-model/src/document.rs` is the only definition.
`src/formats/frontend/documentModel.ts` decodes with the generated validators
plus what a schema cannot state: UTF-8 byte bounds, whole-tree node and depth
totals, table shape, a tree-table's row identity, parent order and depth, a
list or a page's tags holding only scalar values, a page's actions holding
only links, a compression ratio that is not negative, a `flow`'s stage bound,
a byte view's ranges (in order, apart and inside it) and their facts (each
a scalar or an absent value), its fields (in order, apart, each inside one
range, depth 1–8, each value a scalar), its first window and its read, one
`bytes` block to a page (a custom block's fallbacks counted), Tool
admission and links to listed pages.

| Element | Shape |
| --- | --- |
| `InspectionDocumentV1` | `schemaVersion` `prisena-inspection-document-v1`, `title`, `outline`, `pages`; the first page is the landing page |
| `OutlineNode` | `id`, `label`, optional `icon`, then `pageId` (a listed page) or `deferredPage` (a `PageDescriptor`), never both, or neither for a grouping node (a lazily listed node never names `pageId`); optional `count`, `children` and `more` (a retained projection listing further children) |
| `Page` | `id`, `title`, optional `icon`, `breadcrumbs` (outermost first, ending with its own crumb; each a `label` and an optional `icon` naming its level, so a crumb whose page the Session has not opened still draws that level), optional `tags` (at most 4 scalar values drawn on the page's subject bar beside its title, such as a physical Page's marked kind), optional `kind` (what the page is about, the subject bar's eyebrow, such as `Row group`), optional `actions` (at most 4 `link` values, the reads the page offers from its subject bar, such as Preview data), then `blocks` or a `load` operation that projects the whole page later; a page with `blocks` may name a `detail` operation, its detail read ([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)): a live read returning the same page whole, completed with what only the source holds, which names no `detail` of its own |
| `PageDescriptor` | A page the document does not list: `id`, `title`, optional `icon` and `kind`, `breadcrumbs` (as a page's) and its `load` operation (retained projection or live read) |
| `Block`, tagged `type` | `keyValues` (rows of `label`, `value`, optional `icon`, optional `rank` — `lead`, the reading a reader reaches for first, or `trace`, one reached for only when something looks wrong — and a detail line: `detail`, words as written, or `detailParts`, never both: parts tagged `kind` — `text` words, `number`, `bytes`, `duration` or `compressionRatio` readings the Workbench formats — joined with nothing between them, such as Parquet's `of <bytes> uncompressed · <compressionRatio>`, the ratio drawn beside its band; optional `layout`: `facts`, the default, `metrics`, `flow`: at most 16 rows as the stages of one path, each label a caption over its value, arrows between them, each `detail` a line under the path, or `bars` and `series`, the page's picture ([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)): at least one row, each value a `number` or `bytes` count of one kind that is never negative, or `absent`, its `of` the whole its bar is drawn against, drawn on the page and never by a Tool; only a row of these two layouts may name a `link`, its bar's way in); `table` (typed columns, each with an optional `tone` — `metadata`, `encoded` or `derived` — tinting it as metadata, encoded or derived, or instead an optional `level`, the id of one of the plugin's declared `levels`, tinting it in that level's palette slot; rows, and optional `offset`/`total`, `more`/`previous` operations for the next or previous window; each column is its own cell, in the order `columns` lists them, the row's way in first ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)), and a table that names column `groups` is refused); `treeTable` (a table whose rows nest: typed columns, rows of `id`, optional `parentId`, `depth`, one cell per column, optional `link` and `icon`, listed in tree order — a parent before its children, a root at depth 1, a child at its parent's depth plus one, ids unique; `expanded`: `{kind: "all"}`, `{kind: "depth", depth}` or `{kind: "none"}`; `filterable`; optional `total` and `more`); `tree` (nodes of `label`, optional `icon` and `value`, `children`); `code` (`language`, text); `bytes` (a subject's bytes, browsed whole ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)), at most one to a page: 1–4 `views` of the same subject, such as as stored and decompressed, each its `label`, `offsetLabel` (what its own offsets count, such as `Page offset`), `length`, optional `fileOffset` (the source position of its first byte, only for the source's own bytes in order), at most 16 `ranges` — each a `label`, `offset`, `length` and `tone`: `header`, `structure`, `presence`, `values`, `dictionary` or `opaque`, and at most 8 `facts`, each a `label` and a scalar or absent `value` stating what the producer decoded the whole range to — in order, apart and inside it, optional `fields` — at most 64 fields of a structure the producer's decoder read from the view, each a `label`, `depth` (1–8), `offset`, `length` (at least one byte) and, when it holds one, a scalar `value`, at exactly the bytes the decoder consumed, in order, apart and each inside one range, never a decoded value's share of a stream — and then either its `firstWindow` (hexadecimal of its first window of the fixed 16 KiB grid, exactly that window) beside a `read`, the producer's declared retained projection or live read returning any other window, or all of itself in `firstWindow`, or an `unavailable` reason with no bytes and no read); `badges` (tone `neutral`, `info`, `success`, `warning`, `danger`); `warnings` (with an optional `scope`, the read that produced them, which makes them the page's boundary account); `rows` (an operation and optional `columnsHint`); `custom` (`kind`, bounded payload, and an optional `fallback` of at most 8 `keyValues`, `table`, `tree`, `code`, `bytes`, `badges` or `warnings` blocks that name no Tool, drawn in its place when no renderer draws it or the renderer fails; their links follow the page's link rules). Every block may name the `icon` of its card, its `tone` when not its icon's level's (`file`, `data`, `schema`) and its `provenance` when not its kind's default (`decoderNative`, `observedRead`, `sourceArtifact`) |
| Block `tool` | Where it appears instead of its page ([ADR-0156](decisions/0156-draw-inspection-documents-as-a-spec-sheet.md), [ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)): `properties` (the Properties Tool, which states the page's own facts about its subject — the landing page's are the target's; any page's `keyValues`, `badges` and `warnings` blocks may name it, no other kind), `preview` (the Preview Tool; default for `rows`), `physical` (the Physical entries Tool) or `none` (the page; default for every other block). Only `rows` blocks admit `preview`, and they admit only `preview` and `none`; a page holds at most one `preview` block |
| `Value`, tagged `kind` | `text` (optional `mark`), `number` and `bytes` (each with an optional `of`, the whole it is a part of, which the Workbench draws as a share), `duration`, `timestamp`, `boolean`, `path`, `revision`; `coverage` (a share from 0 to 1, a bar and its percentage); `status` (a `label` and `tone`: `positive` or `warning` draw a tag, `neutral` the plain words); `code` (a literal of the source, verbatim in the monospace face, with an optional `note` saying where it comes from); `hex` (stored bytes, at most 1,024, with an optional byte `tone`); `type` (a data type label, its `family` and its `layer`, `physical` or `logical`, which the tag's shape tells apart); `link` (label, a target: `page` by id, `deferredPage` by descriptor, `rows` by operation, and an optional `icon` or `mark`, never both); `compressionRatio` (uncompressed over stored bytes, finite and not negative, read as a factor, `3.21×`, beside its observational band: below one, low, moderate, elevated, high); `sortOrder` (1–16 `keys`, most significant first, each a `column` label, a `direction` — `ascending` or `descending` — and an optional `nulls` — `first` or `last` — drawn as the column beside its direction and null-placement marks, the SQL notation its accessible name); `list` (1–16 scalar `items`, each drawn as itself — a text beside its own mark — and never a list, link, sort order or absent value; an optional `joint`: `flow`, each item becoming the next with an arrow between them, or `dot`, one summary); `absent` with the reason it is not stated |
| `OperationRef` | `functionId`, one of the plugin's own `<formatId>.<name>` Functions, and a private `request` object |
| Drawn slots | An `icon` is a Workbench icon name (`ICON_NAME_PATTERN`, camelCase) that `design/icon-system/bindings/workbench.json` binds, such as `rowGroup`; a `mark` is a Semantic Mark ID (`MARK_ID_PATTERN`) of the registry, such as `storage.data-type.number`, `storage.value-encoding.dictionary`, `storage.compression-codec.lz77`, `structure.data-page-v1` or `workbench.field-optional`, which the adapter classified the value into ([Semantic Mark System](SEMANTIC_MARK_SYSTEM.md)). Both are presentation: the decoder checks only their pattern and length, and a name or id this build does not bind draws the kind's default |

| Bound | Limit |
| --- | --- |
| Pages; blocks per page | 256; 64 |
| Table and tree-table rows; their columns; key-value rows; parts of one composed detail | 4,096; 64; 256; 8 |
| Outline nodes (per document and per listing) and depth; tree nodes and depth; tree-table depth | 1,024 and 8; 4,096 and 32; 32 |
| Items of one `list` value; keys of one `sortOrder` value; tags and actions of one page; stages of one `flow` | 16; 16; 4 each; 16 |
| A `hex` value; named ranges of one byte view; views of one `bytes` block; one byte-view window | 1,024 bytes; 16; 4; 16 KiB |
| Fields of one byte view and their depth; facts of one byte range | 64 and 8; 8 |
| Badges; warnings; breadcrumbs; `columnsHint` | 32; 64; 8; 4,096 |
| Identifier; label (and `detail`, and the words of `detailParts` together); text; code (UTF-8 bytes) | 128; 256; 4,096; 16,384 |
| Icon name; mark id (bytes) | 64; 128 |
| Operation request; custom payload (encoded JSON); fallback blocks of one custom block | 4 KiB; 64 KiB; 8 |
| A `rows` window | 100 rows, 1,024 columns, 8 annotations (each naming at most 100 target pages), 16 notes |
| Integers | exact, up to 2^53 − 1 |

A new field or bound is a change to the Rust type followed by
`bun run wire:write`. The frontend mirrors every bound in `DOCUMENT_BOUNDS`
(`documentModel.ts`), which `tests/inspection-document.test.tsx` holds equal to
the Rust constants, so a new bound or a rule a schema cannot state is also
added there. The `csv` adapter (`plugins/formats/csv/native/src/lib.rs`) is
the smallest worked example; its Schema page is a flat `treeTable` of the
inferred columns. The Parquet adapter (`plugins/formats/parquet/native`,
whose Functions return the pages its `document.rs` builds) is the complete one: an
Overview with the file's metric strip (its Compressed tile's `detailParts`
state the uncompressed size and ratio) and the Quick Look `custom` block
(titled "Structure overview", which draws the file's layout above the
target's matrix: at most 512 byte regions derived from the retained footer,
a longer file's Row Groups folded into ranges, and a footer whose
declarations overlap or pass the end of the file drawing no layout and
saying why; above the matrix the reader chooses what colours it (Colour
by), how far the ramp reaches (Range) and whether every cell prints its
number (Numbers), which widens every column to the number's width so a
picture of many columns scrolls sideways; the card has no footer, ADR-0157),
whose Source, Format, Storage, Encoding and
indexes, Open account (the structure it retained) and any Open Attempt
caveats (what this file's footer leaves unsettled: no Bloom filter declared,
external Column Chunk files) are `properties` blocks, a
Schema column catalog with field pages (below),
Row Groups → Row Group → Column Chunk → Page, each physical Page completed
by its Page detail read (below), every layer page opening with its figures
and one picture of its parts before its details (below), lazily listed
outline children, and rows
windows that state their scope (a Row Group, its Column Chunk by path and its
Page, or a schema field) and
whose annotations name what their scope does not fix (a row's Row Group
`rowGroup`, each ordinal a target naming its Row Group's page; a Column
Chunk's Page `page`, the row's position in the chunk `columnChunkRow` and its
Page row `range`); an absent annotation means no trustworthy Page-to-row
mapping, never a guessed one, and a Page that holds no rows (a Dictionary
Page) is `unavailable`, never an empty window. Each page states its `kind` and
offers its reads from its subject bar (Preview data); facts carry their `lead`/`trace` ranks, stored bytes their share
of the uncompressed bytes, index and Bloom filter coverage its bar, an index
the Session holds a positive `Loaded` tag, and the Column Chunks table each
chunk's physical type flowing into its logical type. A physical Page's
retained projection names its detail read, the live read
`parquet.page-introspect`
([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)), which
returns the Page's page completed with its Page detail: the header's and
storage's facts join the Page's properties, each stated once (the physical
type, the levels and their encodings, a dictionary's sort flag, the declared
CRC and the codec); the page gains the Page's bytes whole as its **Bytes**
`bytes` block ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)),
each section's first bytes as tinted `hex`, the value's decoding path as a
`flow` (level streams, the value stream, a dictionary-encoded stream's index
width, the physical type it decodes to), and its decoded entries, with the
dictionary index each present value consumed where the value stream holds
them, and their capture with a warning for each bound reached, in the
Physical entries Tool. There is no Page detail page and no Introspect action.
The block's **On disk** view runs from the Page header's first byte through
the stored payload's last, in Page offsets and file offsets: the header one
range, a payload stored as it decodes tinted by the codec-decoded section each
byte belongs to, and a payload a codec compressed one opaque range under its
codec (a Data Page V2's level streams, which the format stores uncompressed,
keep their tints). Where a codec was applied a **Decompressed** view holds the
codec-decoded payload in payload offsets, with no file offset, tinted by its
sections, or states why Page Detail did not decode it (past the 8 MiB limit,
an Index or unknown Page, a decoding failure). Each range states what Page
Detail decoded it to: the header its Page kind, length and field count, a
compressed payload its codec, stored bytes and compression ratio, a level
stream its encoding and maximum level, a value stream its encoding, physical
type and declared values (and a Data Page V2's declared nulls and a
dictionary-encoded stream's index bit width), a dictionary
its encoding, physical type, entries and sort flag, and payload bytes no
section covers that they are in none. The On disk view's fields are the Page
header's, where the decoder read them: `page_header.rs` decodes the header
bytes the first window holds a second time, counting what each field
consumes, and names each by its Thrift name (an enum by name and number, a
binary by its length, a field the format does not define as
`Unknown field {id} ({wire type})`, each structure's stop byte as its end).
The fields are not stated, and the header's `Fields` fact says why, when the
header runs past the first window, the decoder's reads were not the ones
followed, a wire type is not its field's or there are more than 64; window
bytes that are not the header the read checked fail the read as a changed
Page. The detail read returns each
view's first 16 KiB window; the live read `parquet.page-bytes`
(`{rowGroup, column, page, view}` beside a window ordinal) returns any other,
refusing a window the view does not have (`invalidByteWindow`) before it
reads. A decoded window decodes the payload again within the limit and keeps
nothing; a Page past the limit is read only as its header and first window by
Page Detail, never whole.
Both draw in the registry's grammar: each level's icon on its pages, crumbs,
Outline rows, cards and the links that open it (the Parquet file `parquet`,
`schema`, `rowGroup`, `columnChunk`, `page`, a Page's payload `pageData`;
the CSV file `csvFile`), a type label marked with its Data Type family
(`DataTypeFamily::mark_id`), a codec or encoding token with its storage mark
(`prisena_model::storage_mark`), a Page kind with its Structure mark (and as
the physical Page's subject-bar tag) and a repetition with
its cardinality companion. Its Row Groups, Column Chunks, Physical Pages, Storage across Row Groups
and payload layout tables list one reading per column in the order a row is
read: the row's way in, then what it holds, its stored size beside its
uncompressed size and ratio, its range, indexes and offsets (Column Chunks:
column, ordinal, types, values, sizes, ratio, codec, range, index, data
offset). Its figures caption only what their label and number do not
(a stored size's whole and ratio, the schema's declared nodes, a field's share
of nulls), and no page draws a Location the breadcrumb states
([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
Every compression ratio is a `compressionRatio`
value, and a Row Group's declared `sorting_columns` a `sortOrder` (the Row
Groups table and the Row Group's Structure facts); an order longer than 16
keys is stated as its SQL notation text.

The Parquet Schema page (`parquet.schema {}`, a retained projection) is the
worked example of a `treeTable`. Its metric strip states the schema's shape
(top-level fields of its declared nodes, leaf columns, nested groups, maximum
depth); the file's stored bytes are the Overview's figure. Its Columns table has one row per schema node, every group
expanded and a filter: the name after its group (`workbench.schema`) or leaf
(`structure.symbol-field`) mark with its repetition's companion as the row
icon; logical and physical type beside their Data Type family marks
(`GROUP` for a group), repetition, field id, a leaf's maximum
definition / repetition levels and column ordinal (`#n`, a group its run
`#a–#b`); then what the leaves store across every Row Group — codec (`mixed`
when the Row Groups disagree), every encoding as a `list` of marked tokens,
compressed, uncompressed, ratio, values, nulls (summed only when every
Column Chunk reports a null count, else `absent`), Row Groups, and whether
all, some or none of the chunks declare a Column Index, Offset Index and
Bloom filter. A group rolls up its leaves. Every row opens its field page.
The storage comes from `prisena_parquet::leaf_column_storage`, which folds
the retained footer's Column Chunk facts once per Session (O(Row Groups ×
columns), no source read; page counts are not folded, they need a Page
scan). A field page (`parquet.schema {fieldPath}`) opens with the field's
Compressed, Values, Nulls (with its share when known) and Row Groups tiles,
states its Declaration (types, repetition, field id, levels, ordinal, parent
group) and a storage summary, then for a leaf a **Storage across Row Groups**
table — one row per Row Group, windowed by `offset`/`limit` with
`more`/`previous`, linking the Row Group and the Column Chunk page — and for a
group its **Members** (its subtree as a `treeTable` with the same columns),
with warnings for missing statistics and the field's rows. The rows of one
table stop at the table bound and at 1.5 MiB of encoded rows, with a warning,
so a page stays inside a retained projection's 2 MiB response.

Every Parquet layer page reads as the Overview does
([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)):
its figures, then one picture of its subject's parts, then its details, each
projected from the retained structure with no source read. The Row Groups
listing states how its Row Groups are sized — the median rows and median
stored bytes of a Row Group, each captioned with the least and the most, the
share of the file's Column Chunks its page indexes cover and how many Row
Groups declare a sort order — and draws every Row Group's stored bytes in
file order as a `series`, each against its decoded size and opening its page.
A Row Group states its rows, Column Chunks, retained physical Pages (with its
dictionaries) and stored bytes, and a Column Chunk its values, nulls,
physical Pages (and its dictionary) and stored bytes; their picture is their
Structure overview. A physical Page states its rows over its logical row
range, its values, nulls and stored bytes, and its `bars` picture is where
its bytes go: its header and stored payload, then its decoded payload — one
bar until the detail read lays the payload out, then one per codec-decoded
section, each against the whole decoded payload. The Schema page draws each
leaf's stored bytes largest first, a leaf field page its Column Chunk in
every Row Group as a `series` and a group's page its member leaves largest
first, each bar opening the field or Column Chunk it stands for. A ranked
picture names its 23 largest parts and folds the rest into one bar that says
how many it stands for; a series past 256 Row Groups draws runs of consecutive
Row Groups, each the mean of the members it states.

### How the Workbench presents a Document

The Document path is `src/formats/frontend/documentPlugin.ts`,
`src/components/document/`, `src/workbench/documentState.ts` and
`src/workbench/useInspectionSessionIO.ts`. The Workbench knows Sessions, Tabs,
Runs, Documents and Arrow tables, never a format's pages:

- The landing page is the target's `overview` route; every other page is the
  File Route `document/<pageId>`. An unknown page id lands on the overview.
- A Document's `title` names its source, as a file's name does: the table
  plugins title theirs by the table directory's name through
  `document_support::source_title`, which keeps a valid label. Its Open's
  caveats (`overview.warnings`) appear only as the landing page's `warnings`
  block, scoped "Open Attempt" and routed to the Properties Tool
  (`document_support::open_caveats`); the Workbench draws no other surface
  for them. A table plugin that withholds Preview or Query states why first
  (`withheld_caveat`), and its landing page's Rows card states the same
  reason as its absent value.
- The Outline follows `outline` (`label · count` when a count is stated) and
  lists a node's `more` children on expansion, with "load more" while a
  listing continues; a Session keeps at most 4,096 listed nodes and 128
  opened deferred-page descriptors (the oldest a Tab is not showing goes
  first). Breadcrumbs, Quick Navigation and the Outline read the same pages.
  Following a page reached directly also opens its collapsed ancestors and
  lists the missing path. The page's delivered breadcrumb trail identifies
  the unique deepest known ancestor; only that branch's retained listings
  are followed, one at a time and within the Session bound, until its current
  row can be selected and scrolled into view. Failed, truncated, ambiguous
  or repeated listing steps and reader input in the tree stop the reveal.
  Breadcrumb targets include retained Outline descriptors even when their
  pages have never been opened. A delivered page's trail takes precedence,
  then the document or Outline's real descriptor before an opening
  placeholder; a full breadcrumb prefix must identify exactly one page.
  Clicking an Outline-only parent opens its real deferred descriptor through
  the normal document-link action. Missing ancestors use the same bounded
  path-listing helper even when the Outline is hidden, stopping once all
  intermediate targets are known. Ambiguous or unavailable targets remain
  inert, and no format-specific id or operation is fabricated.
- Each block is one account on the page's spec sheet
  ([ADR-0156](decisions/0156-draw-inspection-documents-as-a-spec-sheet.md)),
  ordered by the depth of what it states.
  - A facts account is one spec line: its head (icon, title, coverage), its
    facts as name–value pairs across the width, then any exceptional provenance.
    The default `decoderNative` origin is stated nowhere, on a page or in the
    Properties Tool (ADR-0175). Below 820px of page
    width the head and exceptional provenance sit over the facts.
  - An account's coverage is a chip only where it falls short of the whole —
    a window, a sample, a reason, a wait, or a complete account drawn from a
    larger population; a plain complete account draws none, on a page or in
    the Properties Tool
    ([ADR-0157](decisions/0157-state-coverage-only-where-it-falls-short.md)).
  - A picture, listing, byte view or pointer takes the width under a slim
    head.
  - One rule opens each section and each run of lines, above its head, and
    lines alternate a faint band; nothing underlines a head. The rule is the
    section hairline (`--border-section`), and every section ends in the
    same 16px of space before the next one.

  Numbers, bytes, durations and timestamps go through the i18n formatters;
  text, paths and revisions appear as the plugin wrote them.
- A `bars` or `series` block is the page's picture
  ([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)),
  drawn wide under a slim head between the figures and the page's other
  accounts, its bars in the tone of its icon's level on the scale of the
  largest bar or whole. `bars` draws a line a row in the order the rows list
  them: the row's icon and label (one line, an ellipsis with the whole label
  as its tooltip), its bar over a lighter track for its value's `of`, its
  reading through the formatters and its detail, a compression ratio that
  closes it drawn beside its band. `series` draws a column a row along the
  subject's own order, at most 40px wide and closer together past 64, under
  the scale its top line stands for, its first and last row's labels on its
  axis and the pointed or focused column's readings on the scale's line. A
  row's `link` makes its bar a button named by its readings and described by
  where it leads; it waits with the page's other links while the Session's
  Query holds its lane, and a lost Session draws the bars inert. The bars are
  one stop of the Tab order, walked with the arrow keys along the picture's
  axis, Home and End. An absent value draws no bar and states its reason.
- A card draws the icon its block names, in the tone of the level that icon
  stands for (the file, its data, schema, Row Group, Column Chunk, Page), else
  its kind's own. A `keyValues` block in the `metrics` layout is the page's
  figures, above its accounts. Each row becomes one figure:
  - its label under the row's icon (else the block's);
  - its value through the formatters, at figure size;
  - a supporting caption on every figure: its scope, meaning, range or
    stated whole, authored by the producer as `detail` or `detailParts`
    (each reading through the formatters). Existing ranges, percentages and
    compression evidence take precedence over a general scope description;
    the shared renderer never manufactures a denominator or source fact;
  - a 2px edge in its level's colour behind it.

  A link value is the figure's way in, its number underlined in that colour
  (the Physical entries Tool draws a physical strip inside its card).
  Figures share the width in columns of at least 140px: four to a row beside
  both side bars, fewer as the Pane narrows. A figure is at most three
  one-line rows (label, value and its caption), with the bottom caption line
  reserved on every page, including wrapped rows. Figures keep one height
  at any width: a caption's words give way to an
  ellipsis, with the whole caption as its tooltip and accessible name. A compression ratio that closes
  the caption stays as a badge at the end of that bottom line at every
  width, and the ` · ` that only joined it to the words is left out.
- A text value's mark and a link's icon or mark draw before the words, a
  key-value row's or tree node's icon beside its label; a crumb draws the icon
  of the page it leads to, the subject bar the page's own, and an Outline row
  its node's icon, else the icon of the page it opens. Every glyph is
  `aria-hidden` and the words stay the accessible name; a name or id this
  build does not bind draws the kind's default and never fails.
- The evidence grammar: a `lead` row reads first and a `trace` row subdued; a
  number or byte count that names its whole draws its share (a bar against
  the whole), a `coverage` its bar and percentage, a judged `status` a tag in
  its tone, a `code` literal the monospace face with its note as tooltip, a
  `type` a tag after its family's mark, square for a physical type and
  rounded for a logical one, a `flow` list an arrow between its items and a
  `dot` list pills; a link into another page ends in the drill chevron. An
  account's provenance other than the default `decoderNative` is its chip; a scoped
  `warnings` block is the page's boundary account at its foot; a page's
  `kind` is its subject bar's eyebrow (else the descriptor's), left out when
  the title already says it — the whole title, or the kind and its ordinal
  ("Row group" over "Row Group #0") — its `tags` sit on the title's line, and its
  `actions` are the `link` values the bar offers as its reads. After the
  page's own data reads the bar
  offers the Workbench's reads, which no document states: **Physical entries**,
  while the page has `physical` blocks (it reveals their Tool and reads no
  source), **Query**, where
  the build includes Query and the producer's Query Function is requestable
  now (it opens the Tab's Query page), and **Properties**, which shows the
  Properties Tool wherever the reader docked it through the Tool Dock's
  `view.reveal`
  ([ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)).
  The pages the page opens come last, so a physical Page reads Preview
  data, Physical entries, Query, Properties. The
  landing page's bar names the file itself, under the page's `kind`
  (`Parquet file`), with its remote-access tags; its path and Revision are
  the Properties Tool's. A read the producer
  cannot serve now is drawn disabled with the reason rather than offered, as
  one that waits for the running Query is. A `preview` rows block leaves no
  pointer on any page: the subject bar and Preview Tool offer its read, and
  the block still names what the Preview Tool
  reads and the columns Query completion knows. Each is named by the verb it shows,
  described by where it leads, and drawn as the page's actions are on every
  page (the Query page's Run, a generation's controls): one row at the bar's
  end of separate control buttons (`.control-row`), each apart from the next
  and every one the width of the widest, its icon in the colour of what it
  reads — the data tone for rows, the level's tone for a page — and its words
  neutral, with no edge of its own, so the reads never pass for a row of
  figures. Where the bar cannot hold the name beside them, they wrap under
  the name and start on the page's text edge. A row wider than the bar then
  shrinks to it, still one row of one width, and a label that no longer fits
  elides; under a 500px Pane each keeps its icon and clips its words, which
  stay its accessible name. A read inside
  a section (a pointer's, or a rows account's) stays a link behind a 2px edge
  in the colour of what it reads. The crumbs above
  the bar are the page's address; the bar does not repeat them, and no page
  draws a Location pointer. Nothing on a page explains itself: a page states
  readings and offers its reads, and a reason stays only where something is
  unavailable, partial or refused
  ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
  A spec line's facts wrap between pairs, never inside a reading: a reading
  longer than a readable measure ends in an ellipsis, its words its tooltip.
  On a page a listing is drawn in its level's colour: a tinted head, rows in
  alternating bands with no rule between them, a hairline between columns,
  head and body, each cell's words 11px from it, and the row's identity link
  in that colour. Each column is its own one-line cell, under its own head
  and sorted by its own values, the leading column frozen while the table
  scrolls sideways; rows are one fixed height, so the table stays
  virtualised, and a reading too long for its column ends in an ellipsis with
  its whole words as its tooltip (a selection copies all of it). A path gives
  way in its middle (`PathText`): its directories shrink to an ellipsis while
  its last segment keeps its width. A
  column set against the end edge ends its head's words on the same edge, its
  sort mark leading them; every other head's sort mark follows its words. A
  toned column keeps its tone in its head's words; in a Tool, only an Arrow
  window's metadata columns tint their cells too. Every table scrolls in one
  body that owns both axes, so its vertical scrollbar stays on the visible
  edge however wide the columns run; the head is sticky inside it. A `bytes` block
  ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md))
  is a **preview** on its page: a line naming each part of its first view
  by its mark, with its size and marked facts, a line for each other view,
  and the first view's first 64 bytes under the Bytes page's head, sixteen
  to a row (eight when narrow), hexadecimal and ASCII, each byte flat in its
  part's tone, a header's fields in alternate shades, its chip
  `First 64 B of n` when the view is longer. It reads nothing. In a
  Tab its chevron, a part and a byte open the page's **Bytes page** — with
  the part or the byte selected — as does the Workbench's
  Bytes read on the page's subject bar. The Bytes page is the page's route
  with one level more (`view: "bytes"`, `… › Bytes` in the breadcrumb), an
  instrument that fills its pane as the Query editor does, drawn as every
  page is, with no frame of its own: the page's own identity bar (the bytes
  mark in the page's tone, `Bytes · On disk` as its eyebrow, the page's name
  and kind) with a Selected bytes read after it, then one section opening on
  the section rule — a toolbar of
  captioned choices (the view, Hex or Binary, the view's or the file's
  offsets) and an offset field taking a decimal offset or a hexadecimal one
  after `0x`, a strip and legend of the view's parts — each entry the part's
  mark in its tone (`byteHeader`, `fieldRepeated`, `fieldOptional`,
  `byteValues`, `byteDictionary`, or `bytes` for bytes no decoder tells
  apart), its words and extent, and the range's facts that carry a Storage
  mark as tags, each entry selecting its part whole — the grid in the rest
  of the pane, drawn as a listing under a head band in the page's tone —
  one offset column, the bytes, ASCII, as many bytes to a row as the width
  allows (hexadecimal 16, 8 or 4 in groups of eight, binary 8 or 4 in groups
  of four), each byte a flat tint of its part's tone, hovering a field
  outlining it — and a status strip that ends in the view's coverage and
  provenance chips. The reader
  selects one byte or a span by pressing bytes: a click, then Shift or ⌘
  with a click for every byte from where the selection began (Control-click
  stays the secondary click); a press dragged past five pixels, sweeping
  every byte from where the selection began through the one the pointer
  reaches and scrolling the grid when held past its top or bottom, while a
  pointer moved with no button held selects nothing; Shift with a key to
  extend, Escape to keep one byte, the platform's modifier with A for the
  whole view. The Workbench's **Selected bytes** Tool, offered on that page
  and revealed when it opens, states the selection in the Properties
  grammar: its offsets, length and parts, one byte in each base or a span's
  hexadecimal and UTF-8 text, the little-endian numbers exactly its length
  holds (int8/uint8 for one byte; int16, uint16, float16 for two; int32,
  uint32, float32 for four; int64, uint64, float64 for eight; a ULEB128
  varint and its zigzag only when the selection is exactly one — the
  reader's readings, never structure; a reading of bytes not read yet is a
  dash that says why), and what decoded it — the path, value and bytes of
  the field that holds it with every field, each selecting its bytes whole,
  or its parts' facts and, for levels and values, a way to the page's
  Physical entries. A producer states none of it: the Tool reads only the
  page's own `bytes` block and the bytes the page holds.
  Arrow keys, Page Up and Down, Home and End move the byte the reader is at;
  with the platform's modifier Home and End reach the view's ends. Only the rows in
  sight are drawn, and a view past what a browser draws scrolls on a scale
  that still reaches every row. A byte not read yet is drawn as dots, never
  as a value. The block reads one window at a time through its view's read,
  the reader's byte's first, then a short selection's ends, then the rest in
  sight once scrolling rests,
  holds at most 32 windows (512 KiB) and lets go of the least recently read
  windows out of sight; its coverage chip reads `n of m loaded` while part of
  the view is held (exactly, in bytes, where rounding would hide the
  shortfall), and a view that cannot be read states its reason. A view the
  source stores in order keeps the block's provenance; a derived view is the
  decoder's. How bytes are drawn and whose offsets are remembered choices;
  where the reader was is kept per page for the Tab.
  A `hex` value is its bytes on one line in its range's tone. A `flow` card draws its stages, each a caption over its
  value, arrows between them, and the stages' details under the path.
  [ADR-0193](decisions/0193-allow-retained-byte-window-projections.md) permits
  a view's declared read to be a retained projection or live read. Retained
  windows use one framed projection with no source I/O; live windows keep
  the Job/result protocol. Both use the same fixed-window schema and
  coherence checks, owning Tab/Session and producing Worker epoch. Captured
  member bytes survive later source changes as retained evidence.

- Navigation projects a page only when its `load` is a retained projection. A
  live read runs only from an explicit reader action (the link that opens the
  page, its Read, a Read rows action, browsing a `bytes` block to a window),
  except a page's detail read and the Preview Tool's read of its page's rows,
  and does
  not start while the Session's own Query holds its Worker lane: every
  live-read action (Read rows, Read into Preview, a live page's Read, a
  detail read's Read, a table's paging when it is a live read, a `rows` link
  and a link to an undelivered live page) is then drawn
  disabled with "Waits for the running Query on this Session", on the page
  and in the Preview Tool, while retained projections still run; a `bytes`
  block with a live read reads no new window and says the same under rows it
  has not read; retained byte projections continue. A read that
  still arrives is refused without a native call and never dropped: its
  block, page or Preview window records the typed refusal (`queryRunning`)
  and says it was not read, and a custom renderer's `rows` read rejects with
  an error whose `refusal` is `queryRunning` (the Workbench's
  `DocumentReadRefusedError`, which a plugin module recognizes by that field,
  not by import). Once the Query ends a refusal is moot and the read is
  offered again. A failure keeps its reason and a Retry.
- A page's detail read
  ([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)) runs
  once a File Tab shows its projection: on its own when the Session reads a
  local source, and on the page's Read ("Read detail") when it reads a
  remote one, since structure navigation there performs no network I/O. A
  detail read that is a retained projection runs on its own on any source.
  One the Session's Query refused runs when the page is next shown; a failed
  one waits for its Retry; a page the reader left before its projection
  landed reads nothing until it is shown again. The projection stays drawn,
  and its facts stay in the Properties Tool, while the read runs and if it
  fails; one "Detail from the source" card says it is reading, failed, waits
  for the Query or runs on Read. The page the read returns replaces the
  projection. It returns one fixed page, so a page with a detail read keeps
  its tables whole rather than paged.
- The Preview Tool reads the page its File Tab shows
  ([ADR-0179](decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md))
  while the reader sees it — its region is open and it is the Panel's
  selected Tool or an expanded Side Bar View; a mounted, hidden Tool reads
  nothing — and the Tab holds no window of that page: the first window of
  the page's `preview` block, on its own when the Session reads a local
  source, and on the Tool's Read ("Read" and the block's title) when it reads
  a remote one. On its own the Tool goes straight to its loading state and
  draws no action. While the Session's Query runs it asks nothing and says
  the read waits, then reads once the Query ends; a window the Query refused
  before any row arrived is read again the same way, through the block or
  link the reader chose; a failed window waits for its Retry. The Tool has
  no Close: hiding it or leaving the page ends a window. The subject bar's
  Preview data, a `rows` link and paging still read on the reader's action.
- A `rows` block with `tool: "none"` reads windows of 50 rows on its card,
  held by the File Tab (at most eight). A `preview` block reads into the fixed
  Preview Tool, as a `rows` link does, and draws no pointer section on the
  page; the Preview window
  is page-local and its annotations are metadata columns, never data, each
  headed by its level's icon and tinted in its tone. Each data Tool names its
  subject in the Document's identity grammar: an emblem in the Tool's tone,
  the Tool's kind as an eyebrow ("Data preview", "Physical entries") and the
  name the page's subject bar gives (the file's name on its landing page,
  else the page's title), whichever read opened the Tool. The Preview Tool's rail states what the window's rows
  are: the page's own rows block names them (read from the block or from the
  subject bar's read of the same rows), and a read through a link to another
  subject names that subject by the window's `scope` trail, cut in its middle
  so its last level stays read. It states the window's range only where no
  Pager does (a loading, failed or unreadable window), its columns and, for a
  one-column window, the column and its type after its Data Type family mark,
  the pages an
  annotation's values name ("Row Groups in this window", each a way into its
  page), a byte-bounded window's Capture as a warning tag and its warnings
  behind their own disclosure; in the grid, an annotation value that names a
  page opens it. A scope the plugin marks `unavailable` is a tile stating its
  reason under its code. The Physical entries Tool draws no rail: its page is
  the Tool's name and the breadcrumb's last crumb, and its Revision the
  Properties Tool's. Its content uses the same spec-sheet accounts and depth
  order as the Document, and scrolls inside the Tool so the whole window stays
  reachable.
  Preview and Physical entries share one contained `ToolPage` inside the
  Dock's outer frame, continuing the selected Tab's workbench surface around
  its context and evidence. A loaded Preview's subject and controls head the
  context rail, leaving the right Arrow table the full work area height;
  Physical entries' subject heads its accounts. The metadata choices are one segmented
  strip whose toggles keep their names and state their choice with
  `aria-pressed`; in Preview, hiding metadata leaves a compact strip with
  the emblem, the Metadata toggle and Metadata columns, beside the data
  without a context separator. The rail's facts read as the Document's fact lines do:
  muted terms, one line a fact — a term or a reading too long for the rail
  ends in an ellipsis, its words its tooltip — one row rhythm and
  alternating faint bands. A capture that falls
  short says so in its facts; a complete one states no bound
  ([ADR-0157](decisions/0157-state-coverage-only-where-it-falls-short.md)).
  Empty and ready pages retain their full-width header; loading remains inside
  the same page, with no raised popup. In the Panel, Properties follows the
  same margins. Short pages scroll and narrow layouts stack a visible context
  rail above the content within the page
  ([presentation dimensions](ARCHITECTURE.md#panel-tool-tab-presentation));
  Tool ownership and Dock bounds remain unchanged. An empty Dock has no inner
  dashed frame, and its note fills the region rather than the Tab strip's
  track; keyboard focus remains visible. The tables share the
  Document's tinted headers, alternating bands and column hairlines; an Arrow
  value too long for its column ends in an ellipsis with its whole text as
  its tooltip; only an Arrow window's metadata columns keep their level tint,
  and the physical listings carry no column fills, as on the page.
  Arrow column headers keep the native type label after its family mark.
  `physical` blocks are drawn only by the Physical entries Tool, offered while
  the page has any, and leave no pointer section on the page. A page's
  `properties` blocks are drawn only by the
  Properties Tool (formerly the File Tool), which states the routed page's
  subject
  ([ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)).
  The Parquet adapter leaves each page's own facts about its subject to it:
  the file's on the landing page; a Row Group's structure, physical layout
  and auxiliary structures; a Column Chunk's identity and encoding,
  statistics and indexes and physical layout; a physical Page's identity,
  physical layout, row evidence and inline preview, joined once its detail
  read has run by its stored payload and levels (ADR-0160); a schema field's
  declaration and storage summary. Figures, flows, listings, pictures, byte
  samples and rows stay on the page.
  - **Subject.** A route whose page states no properties of its own (Schema,
    Row Groups, Revision, Query) states the file's, under the file's name and
    without a sentence saying so. While the routed page is still being read
    the Tool says that, rather than stating another level's properties. A
    page left with nothing of its own retains its subject bar and actions
    without adding an empty pointer account.
  - **Subject line.** The subject's emblem in a box tinted with its level's
    colour, its kind (left out when the name already says it, as on the
    page) and its name, then only what nothing else on screen says — a
    provenance every group shares when it is not the decoder's own default
    (said once rather than on each group) and a read in flight; a ready
    Session says nothing — and a remote source's access tag, a security
    reading it states even beside the landing page's bar. Where the tags would
    leave the name no room they wrap under it
    ([ADR-0175](decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
    The file's path and Revision are its Source facts, where a subject sits
    is the breadcrumb's, and the Revision page is reached from its Outline
    leaf and breadcrumb. The page's Properties read takes the page's own
    colour.
  - **One balanced list.** A `keyValues` or `badges` block is a group, its
    own listing: its head, then its facts, a 22px row each. In a column a
    12px gap sets each group apart from the one above it. The list is packed
    into as many columns of at least 280px as the Tool's width holds, at
    most 1.6 times that wide (`propertiesLattice.ts`). The packing costs each
    candidate by its height, the blank under columns that end short of the
    tallest, its breaks, and any fact a break strands alone or group it
    breaks twice, so the columns end within a row or two of one another.
  - **Breaks.** A group breaks across columns only where it must, under a
    "continued" head. A head never ends a column, a break leaves at least
    two facts before it, and a group of two facts or fewer never breaks.
  - **Colour.** Each group is a listing in the colour of the level its icon
    names, or of its `tone`: a head tinted at 16% with its words in the
    colour, its rows alternating 7% bands as a page listing's do, and no
    rules.
  - **Readings.** A reading sits at its column's end, one row each: one too
    long for it ends in an ellipsis, its words the row's tooltip, and a path
    gives way in its middle so its file's name stays read. A share of a
    declared whole is a 36px gauge in the group's colour before it, the share
    in words for assistive technology.
  - **Caveats.** A `warnings` block is a note under the list, in the
    warning grammar, titled by its scope.
  - **Side bar.** Docked there, the Tool is one column.
- A read the producer cannot serve now (Function undeclared or not
  requestable) is explained where it would be offered, with no native call.
  A lost Session keeps its delivered pages and windows and offers no read.
- A `treeTable` (`DocumentTreeTable.tsx`, over the one virtualised table and
  the pure rules of `documentTreeTableModel.ts`) is a `treegrid`: each row at
  its `aria-level`, indented by depth, a group with a disclosure
  (`aria-expanded`), the row's icon and its first cell's words, which open
  the row's `link`. Up and Down move, Right opens a group or moves into it,
  Left closes it or moves to its parent, Enter or Space follows the link (or
  toggles a group without one); Expand all and Collapse all act on every
  group. A sort orders siblings and keeps every subtree under its parent. A
  `filterable` table's filter keeps the rows whose words (text cells, link
  labels, list items; never numbers) contain it, case-insensitively, with
  every ancestor of a match opened, announces how many match, and restores
  the expansion it began from when cleared. The rows scroll in the card's own
  viewport (at most sixteen rows tall) under a fixed header, the tree column
  stays in view while the table scrolls sideways, and each column starts as
  wide as what it holds. `more`, when served, offers the next window.
- A `custom` block draws only through its producer's renderer. Where no
  renderer draws its kind, its `fallback` blocks stand in, else an explained
  placeholder. The renderer runs in its own child under a per-block error
  boundary, so one that throws while drawing is replaced by the same stand-in
  and the page's other accounts stay; a replacement block mounts a fresh
  boundary. The outermost account the renderer draws is
  a section of the page however the renderer wraps it: it takes the section
  rule, a head with no underline and a provenance with no rule of its own.
- One Tab points at one page at a time (`src/workbench/documentPointer.ts`,
  presentation only, never Workspace state): an Outline row points at the
  page its node opens while the pointer is on it, and a custom renderer
  points at the page its rested node opens. The Outline rings the row of the
  pointed page, and the renderer lights its node for it, so the Quick Look
  (a Row Group's regions of the file's layout included) and the Outline
  light one page. Each surface clears only its own pointing.
- Legacy Query needs nothing: unless the frontend module writes its own
  draft, the draft lists the top-level columns the Open's `queryColumns`
  state, leaving out the struct members listed as `parent.member` after their
  parent, as Parquet's draft lists its file's. An Open that states none starts
  from `SELECT * FROM data LIMIT 100`. Completion offers the Open's
  `queryColumns`, the document's column hints and loaded windows' columns.
  The Open's `queryTables` are completed too, each table's columns after its
  name and a dot. Unqualified columns complete from the one Session table
  the draft reads after `FROM` or `JOIN` (`data` when it reads several or
  none). The Query editor lists them under the `data` binding, and a Run's
  Properties names the tables it read as its Table Bindings.
  A schema-qualified overview instead supplies its bounded `queryCatalog`;
  completion/help/defaults retain those exact identities and never fabricate a
  `data` binding. An absent explicit catalog default starts `SELECT 1`.
  Every Run is one shared
  `QueryRun`, admitted only for the Session's frozen producer when it declares
  Query, and presented by the shared Run page and its Tools: Results (Rows
  in the `ArrowGrid`, or the batch summaries it retained) in the bottom Panel,
  Plan (one retained phase, Map or Raw) or Profile in the editor, the selected
  single-phase Map operator's quick look in the right Side Bar, its Outline
  of those addresses (ADR-0182), and its Properties — the
  file it read, the bounds that held its Results back, its Table Bindings,
  resource reservation and engine settings. Results reveals its Tool, with
  its active state following the Dock's visibility while Plan or Profile
  stays central. The Tools project only the active Run Tab's producer-bound
  retained evidence and make no read or refetch. A Run
  offers Batches, a plan phase and Profile only where it retained them, and
  stays readable after Worker or Session loss. A plugin adds nothing to a Run
  page: its frontend module contributes only its Document's `custom` block
  renderers and its SQL defaults.

## The frontend contribution

A frontend module exports one `DocumentPluginFrontend`, named by the
declaration's `frontend` entry (`plugins/formats/myformat/frontend/myformat.tsx`):

```tsx
import type { DocumentBlockRenderInput } from "../../../../src/components/document/documentBlockRenderer";
import type { DocumentOverview, DocumentSessionView } from "../../../../src/types";
import {
  documentCompletionFields,
  type DocumentPluginFrontend,
} from "../../../../src/formats/frontend/documentPlugin";

// `Object.freeze` passes no contextual type to its argument, so parameters are
// annotated, as in `parquet.ts`.
export const myFrontend: DocumentPluginFrontend = /* @__PURE__ */ Object.freeze({
  blockRenderers: Object.freeze({
    // `MyGauge` decodes its own payload and keeps its state as React state.
    "myformat.gauge": ({ payload, blockKey, project, live }: DocumentBlockRenderInput) => (
      <MyGauge key={blockKey} seed={payload} project={project} live={live} />
    ),
  }),
  query: Object.freeze({
    defaultQuery: (overview: DocumentOverview) => `SELECT * FROM data -- ${overview.sourceName}`,
    queryCompletionFields: (view: DocumentSessionView) => documentCompletionFields(view),
  }),
});
```

`defineDocumentPlugin(declaration, frontend?, generator?)` requires Open,
requires Generator options exactly when Generate is declared, checks that
every renderer kind is `<formatId>.<name>` and a function, and supplies the
generic SQL defaults to a Query plugin without its own. `pluginDeclaration`
removes Query or Generate from the capabilities and Functions when the build
compiles them out. The registry (`registry.ts`) then checks each module
against its declaration (identity, Function roster, capability rules), keeps
modules per target kind, selects by producer, and rejects duplicate plugin or
provider identities; it never invokes a renderer.

A block renderer (`src/components/document/documentBlockRenderer.ts`) receives
the bounded `payload`, a `blockKey` stable for that decoded block, whether the
Session is `live`, three scoped reads: `project` (one retained projection
of one of the producer's own Functions), `rows` (one Arrow window of one of
its live reads) and `openLink` (follow a link as a page link would), and the
Tab's `pointer` (the page the reader points at, shared with the Outline; it
reads nothing), and `memory`: the reader's remembered choices for its kind's
own controls (ADR-0173), scoped by the Workbench so a renderer reads and writes
only `<kind>.<name>`. A choice is a short token the renderer checks against its
own closed set — `usePresentationChoice(memory, name, choices, default)` in
`src/shared/presentationMemory.ts` reads a token it does not offer as its
default — and it survives Tabs, windows and restarts; the Quick Look keeps its
colour, range and numbers this way. It keeps every other UI state as React
state and adds no Workbench state or action; the Host's authority checks apply
to every read.
`plugins/formats/parquet/frontend/` (`parquet.ts`, `parquetQuickLook.tsx`) is
the worked example. A replacement page delivers new block presentation
identities and remounts their local state. Its inline rows slots survive only
where the same operation still owns the same position; moving, replacing or
removing a block drops its settled and pending window in every File Tab of the
Session, so a late reply cannot become another block's evidence. The separate
Preview slot keeps its existing operation binding.

- **Copy and icons.** `open.label`, `open.hint`, `open.start` and the
  `open.progress` label and detail are keys of the typed catalog: the
  application's `src/i18n/en.ts` or the plugin's own `i18n/en.ts`, which its
  declaration names as `messages`. Copy only the plugin uses belongs in its
  own catalog (Parquet's holds its Open labels, writer options and every Quick
  Look word). `src/i18n` merges the selected plugins' catalogs (`messages`),
  `MessageKey` covers every declared plugin's keys, and a key two catalogs
  share fails to compile.
  `open.icon` and `open.progress.icon` name Workbench icons from
  `design/icon-system/bindings/workbench.json`; a new target mark is a mark
  plus a binding in the registry ([Semantic Mark System](SEMANTIC_MARK_SYSTEM.md)),
  and its identity colour is one `--icon-*` alias and `.workbench-icon--<name>`
  rule in `src/styles/tokens.css`. Source values stay verbatim.
- **Bundles.** Vite resolves an unselected plugin's frontend and Generator
  imports from the generated registry to empty stubs; mark side-effect-free
  constructors `/* @__PURE__ */` so unused values drop out too.
  `frontend-selection:check` proves removal: no module of an unselected
  plugin's directory is rendered. `plugin-imports:check` works by plugin
  directory. A plugin's sources may import their own directory, its own
  `src/components/<id>/`, the public contract modules and the shared
  presentation directories. It rejects imports of another plugin's directory,
  framework internals of `src/formats/`, Workspace state, dispatch, Workbench
  modules or raw native APIs, including bare `@tauri-apps/api` and
  `@tauri-apps/plugin-*` imports, exports, type imports and literal dynamic
  imports. Reachable shared presentation barrels are checked for direct
  native API forwarding; host-owned presentation dependencies keep their
  existing authority. In the other direction, no source under `src/` imports
  a plugin's directory except the generated registrations. This is dependency
  hygiene, not a WebView sandbox.
- **Compiler contract.** `tests/plugin-sdk.typecheck.ts` makes a private page,
  route or Run contribution, constant SQL defaults, a non-function renderer, a
  renderer reaching for Workspace state or dispatch, a Generator page instead
  of typed options, and a declaration naming another target or format or an
  undeclared Function fail TypeScript.

### Browser Mock recordings

The Browser Mock replays recorded Worker responses, never hand-written ones.
`test-data/mock/documents/<plugin-id>/` holds the Open result, every page,
listing and custom-block projection a bounded crawl reaches, the first
50-row window of every `rows` block it meets (and of up to four `rows`
links) and, with Query, two Runs of one statement — metrics collected and
metrics off — each its Results frame, its framed-result envelope and its Run
Evidence segment (`RecordedQuery`), named by `index.json` (the Rust
`BrowserMockDocumentIndexV1`) with each recorded Function's operation class,
so a live read waits for the same explicit action. A recording may also hold
a Run of each of two statements of their own, for the Capture Outcomes the
first two Runs cannot show: one that fails part way through its execution
(`partial`: its terminal `failed` event, its evidence-only envelope and its
segment) and one whose metrics exceed the smallest per-Run metrics budget
(`notKept`, run after the recorder applies that budget as a new revision of
the Worker's settings); the Parquet recording holds both. A page's detail
read is recorded with the page it completes, and each byte view's first
window rides in that page; no other byte window is recorded, and the Browser
Mock says so rather than read one. A Run is replayed through the production
decoders a native claim uses, the segment fed to the reader in 1 MiB chunks.
A statement with a Run of its own, run with metrics collected, replays that
Run — the failed one rejects as native's claim does, with its Worker's
failure and the evidence it left — and any other statement the recorded
statement's Run; a mock cancel, and any other failure, leaves no evidence, as
the recording holds none. A development page opened with
`?seedRuns=recorded` seeds its Session with every recorded Run after the
first. Only Vite's dev server and
the `bun test` preload serve them (under `/__prisena-mock/`);
`scripts/check-dist-assets.ts` fails a build that carries one
([Building Prisena](BUILD.md#browser-mock-recordings)). A plugin
without a recording opens nothing in the Browser Mock. The Worker crate's
ignored `record_browser_mock_payloads` test re-records them from a copy under
`/tmp/prisena-browser-mock/`, which gives the fixture a checkout-independent
source path.

A plugin owns its custom recording in `native/host_tests/recording.rs`.
Its `native/host_tests/mod.rs` exposes `recorder() -> Option<RecordingEntry>`, with
`None` for a target where that recorder cannot run. Run
`bun run format-plugins:write` after adding or removing the entry. The
generated Host test registry dispatches the compiled plugin's recorder.
All nine existing recorders use this entry.
With only a conformance Driver, the default recorder opens its primary
fixture with the Driver's Open request. It records the primary fixture's
retained projection requests and the first window of each Rows request.
A Query case on that fixture supplies the count statement. Use
`COUNT_DATA_SQL` for a bound `data` table or a count with the Driver's
qualified table names.
Conformance runs companion cases on their own Sessions.
Standalone fixtures use `record_document_payloads`. A directory fixture
passes its opened Session to `record_open_document_payloads`.
Parquet's failed Open mode claims the invocation when
`PRISENA_RECORD_FAILED_OPEN_ONLY=1`.
The recorded partial Query event names the same Worker Job as its result
envelope. The recorder uses the Host handle for the live result transfer
and acknowledgement. Browser Mock assigns its own replay Run identity.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query,test-support record_browser_mock_payloads -- --ignored
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,test-support record_browser_mock_payloads -- --ignored
```

## Native lifecycle

[Native lifecycle](PLUGIN_NATIVE_LIFECYCLE.md#native-lifecycle)

### Description and admission

[Description and admission](PLUGIN_NATIVE_LIFECYCLE.md#description-and-admission)

### Start, Hello and epochs

[Start, Hello and epochs](PLUGIN_NATIVE_LIFECYCLE.md#start-hello-and-epochs)

### Jobs and events

[Jobs and events](PLUGIN_NATIVE_LIFECYCLE.md#jobs-and-events)

### The Job channel

[Job channel](PLUGIN_NATIVE_LIFECYCLE.md#the-job-channel)

<a name="remote-range-sources-planned"></a>

### Remote range sources

[Remote range sources](PLUGIN_NATIVE_LIFECYCLE.md#remote-range-sources)

#### Range frame v2

[Range frame v2](PLUGIN_NATIVE_LIFECYCLE.md#range-frame-v2)

### Operation failures

[Operation failures](PLUGIN_NATIVE_LIFECYCLE.md#operation-failures)

### Results and acknowledgement

[Results and acknowledgement](PLUGIN_NATIVE_LIFECYCLE.md#results-and-acknowledgement)

### Sessions

[Sessions](PLUGIN_NATIVE_LIFECYCLE.md#sessions)

### Development Worker memory ceiling

[Epoch policy, cooperative checkpoints, allocator refusal and Host supervision](PLUGIN_NATIVE_LIFECYCLE.md#development-worker-memory-ceiling)

### Shutdown and diagnostics

[Shutdown and diagnostics](PLUGIN_NATIVE_LIFECYCLE.md#shutdown-and-diagnostics)

## Optional target facts

`DocumentOverviewV1.fileSize` and `modifiedAt` are optional omitted output
facts. A known empty file reports zero bytes; unknown or inapplicable facts
are absent and the File/Run tooltip omits their rows. Directory st_size,
selected metadata-file bytes and commit/Snapshot time do not stand in for
whole-table file facts. A plugin can publish separately labelled, measured or
declared facts with their provenance in its Document. Session `openedAt`
records publication time independently of source modification time. Existing
file adapters continue emitting the same known facts and JSON shape.

## Recognition

Directory rules contain no file extensions or magic. Every marker is a literal
normal relative UTF-8 path of at most 512 bytes, four components and 128 bytes
per component. Duplicate paths, empty/dot/parent components, absolute paths,
colon, backslash and control text fail admission. All 1–4 markers must match;
there are at most 16 component probes per plugin and no enumeration or payload
reads. The Host retains no-follow descriptors/witnesses for candidates,
intermediates and observed markers, rechecking positive and negative results.
Only ENOENT means missing. An opposite ordinary kind does not match; symlinks,
special files and other I/O failures refuse recognition. This is a bounded,
non-atomic hint, not a table Revision. Local eligibility derives from actual
Open source authority; remote-only formats cause no local probes.

The native catalog derives `max_marker_fds()` from its compiled LocalFd rules:
the maximum, over formats, of the sum of marker component depths. Each format's
probes release before the next format; probes borrow the held candidate root
instead of cloning it. The bounded contract still allows at most 16 component
FDs. Browser directory recognition adds this actual marker peak to its existing
6-FD base quote, and retains that quote with the work/rule cohort. Current
Delta, Iceberg, Hudi and Paimon markers each require one component, hence 7 FD;
Root/watch/recognition/Open/Pass fit 1 + 8 + 7 + 8 + 8 = 32 without raising a cap.
This is a resource quote, not source or row authority; rule changes alter the
quote and still undergo normal admission and witness fences.

For Storage Browser S3 (general/compatible), SFTP and FTPS observations,
`RecognitionCatalog::directory_layout_rules()` exposes borrowed directory
declarations under the same admitted catalog version. WP14-2 evaluates only
single-component marker rules from rows the directory's own lease already
observed. A format eligible for directory recognition on that source is excluded
from hints; multiple matching hint-only formats remain explicit. Prefix matching
accounts for the S3 Driver's retained terminal `/` without changing its raw key,
case or Unicode spelling. Hints issue no probe/read/acquisition and do not enter
`next_recognition`, candidate selection, Open or a Session. Current directory
formats are `Unsupported` on those remote sources; a captured copy grants only
a file source and does not change that fact. The bounded evidence, withdrawal
and original-reservation payment are described in
[Storage Browser architecture](STORAGE_BROWSER.md#remote-layout-hints-wp14-adr-0244).
Local and HDFS scope, table-provider source policies and legacy behavior remain
unchanged; presentation and source-bound native acceptance are separate.

`tableWithMetadata` opens one qualified directory-format implementation. Native
code chooses a root and then a contained regular metadata file, revalidating
the held root identity; it performs no latest-file search. WP-L removes the old
Explorer Entry/generation shortcut into this picker. A Browser selection that
requires an additional metadata-file chooser remains unavailable; the explicit
native picker still chooses both paths. An explicitly
chosen nonconventional layout need not match directory markers. No chooser
path becomes a WebView-supplied authority. The same cancellation guard covers chooser, Browser selection, Open Latest
and published-output source acceptance, disposing only undispatched tuples; a prepared Job retains normal Job cancel
and drain. Directory Opens are fresh; file focus reuse remains unchanged.
Native selection state is bounded to 64 active, 64 early-canceled and 64
recent completed IDs. Each OpenRequestId is used for one native invocation;
completed history is not permanent anti-replay. An unconsumed early fence is
not evicted. An early cancellation beyond capacity latches new unmatched
selection refusal until application restart (complete Host shutdown); owner
retirement and slot reuse cannot erase that refusal. Existing cleanup and Job
cancellation remain available.
No current repository declaration uses a directory picker yet.

The native File menu's **Open File…** uses one file picker with the qualified
Open operations of the current requestable local-file producers. Static
`sources` in the generated frontend manifest filters presentation only; the
Host still recognizes the selected object and validates the chosen operation's
real source authority. A failed or remote-only format is omitted without
substituting another producer for that format. Native default/identity changes
that cannot be validated refuse the request; no fallback reader is tried.
The recognized format and returned target determine the published File Tab.
Explicit format/Start commands keep their one-format picker; directory and
`tableWithMetadata` selection are unchanged. Browser Mock has no real picker
and replays one recorded local-file target, which supplies no native proof.

Recognition rules come from each plugin's declaration, reach the Host through
`--describe`, and are compiled at admission (`recognition.rs`). A file
candidate matches when its name ends with a declared extension (ASCII
case-insensitive) and every declared magic matches at its start or end. A
plugin that declares `magic.extensionless` also matches a local file whose name
has no `.` (Hive writes `000000_0`, for example) on its magic alone, so Explorer
and Open File accept such files; a name with any other extension never matches
that way. The
Host reads at most the declared magic bytes within Workspace discovery bounds,
with no Worker RPC, so a rule stays usable while its Worker is not started,
starting or failed. A refused plugin publishes no rule. How a recognized
source can be opened follows the authority the plugin's Open operations
declare: local descriptors and, for remote reads, the S3 Mount proxy, where
object-store discovery recognizes by extension without reading bytes, so
extensionless objects are not recognized there. Two
formats matching one candidate is `Ambiguous`; symlinks, I/O failures, changed
candidates and enumeration limits reject. Recognition names a candidate
format; it is not Open, validation or a Session promise. Parquet declares
`.parquet`/`.pq` with `PAR1` at both ends and recognizes extensionless files by
that magic; CSV declares `.csv`/`.tsv`.

## How to add a format

Run `bun run plugin:new <id>` to create a local source adapter, plugin
messages, conformance Driver and sample. Its templates live under
`scripts/templates/plugin/`. The command applies the normal plugin
registration writer and updates the resolved lockfile. Follow the
generated README to Open the fixture and run the selected checks.
[Start with a scaffold](PLUGIN_AUTHORING.md#start-with-a-scaffold)

Add the following sources and generate their registration.

1. **`plugins/formats/<id>/plugin.json`** holds the declaration above.
2. **`plugins/formats/<id>/native/`** holds the native crate
   `prisena-plugin-<id>` (a workspace member by its path), depending on
   `prisena-plugin-sdk` and its own leaf crates. Its `src/lib.rs` includes
   `declaration.generated.rs` (`#[path = "declaration.generated.rs"] mod
   declaration;`, re-exporting `MANIFEST` and `create`) and defines the
   adapter struct, implementing the `<Plugin>Functions` trait step 3 renders
   (Open and metadata reads encode the Document with the SDK's
   `document_support.rs`) and `PluginSessions` over a `SessionStore`. A new
   leaf crate can live at `plugins/formats/<id>/leaf/` with locked
   dependencies under the dependency policy.
3. **Generated outputs** come from `bun run format-plugins:write`. Commit the
   rendered registration and the resolved lockfile when adding a crate.
4. **A build selection** selects it. Use `--plugins <id>` for the Worker or
   CLI, or a named `prisena-build-selection-v2` configuration for paired app
   builds.
5. **Conformance fixtures** live in `plugins/formats/<id>/native/host_tests/`.
   The entry's `driver()` names a fixture under `test-data/`, its row count,
   the Open operation and request, the tables beside `data` and a case with
   request data for each other callable operation. An Open-only plugin supplies
   the driver with an empty case list. `default-worker:check` checks each
   compiled catalog. [Host-path tests](#host-path-tests-in-a-plugin)

Before the first request, the driver checks operation keys, classes, fixed
requests and resolver declarations against the compiled catalogs. The same
request data feeds each case's semantic assertions.
Open, retained projections, live reads and selected Query/Generate capabilities
run through the real adapter/runtime/Host path; recognition is checked
separately as Control. Decode results before acknowledging them. A shared case
states only what every plugin's operation of that class does (`query_count`
counts `data` and each table the Open stated); a format's own assertions are
its own case, as `parquet_query_count` adds what Parquet's structure tables
state of its rows.

Optional, when the plugin needs them:

- its own Open copy: keys in `src/i18n/en.ts` (reusing existing keys needs
  none) and an icon: a mark and binding in `design/icon-system/` followed by
  `bun run marks:write`, plus its colour rule in `src/styles/tokens.css`;
- icons in its Document: name the Workbench icons the registry binds on
  pages, descriptors, outline nodes, cards, rows, tree nodes and links, a
  `metrics` strip for the page's headline readings, and classified marks on
  values (a Data Type family's `DataTypeFamily::mark_id`, a codec or encoding
  token's `prisena_model::storage_mark`); a concept nothing draws yet needs a
  mark and binding first, and an adapter test that every name and id it
  publishes resolves (`document_support::drawn`, below);
- a frontend module under the plugin's `frontend/` for `custom` block
  renderers or SQL defaults, with its payload types in the plugin's `wire/`
  crate, registered in `crates/prisena-schemas/src/registry.rs` and generated
  by `bun run wire:write`;
- Generator options under the plugin's `generator/` when it declares Generate;
- Host-path tests beyond conformance in the same plugin test directory;
- a plugin-owned `native/host_tests/recording.rs` entry using the shared
  `record_document_payloads` helper for a standalone fixture.
  [Browser Mock recordings](#browser-mock-recordings)

The SDK's `test-support` feature, which both native crates and the Worker
crate enable in `[dev-dependencies]`, adds what tests check results with; none
is part of the SDK a production build compiles:

- `document_support::drawn` (also compiled in the SDK's own tests): the
  Workbench icon names and registry mark ids a Document's pieces name, for the
  test that each resolves; both native crates use it;
- `tabular_frame::decode_frame` and `tabular_frame::QUERY_RUN_RESULT_SCHEMA`
  (likewise): a frame split into its JSON header and Arrow batches, and the
  Query Run header's schema version; the Worker crate's Host-path and
  conformance tests use them;
- `LocalSource::for_tests` (only with the feature): a source over an open
  file as though a grant had delivered it; the CSV crate's tests use it.

Shared test fixtures stay with their owners. The contract's `#[doc(hidden)]`
`lifecycle_test_operation_catalog_v1` is the one catalog the Host, runtime and
shell unit tests share, without adding engine or Worker code to the Host's
graph. Each crate that serves a Worker in-process keeps its own few lines of
wiring: the Host's crates reach the Worker runtime only through their tests
(`format-host:check`), and the Worker crate reaches the Host only through its
tests (`default-worker:check`), so neither side's library can hold a helper
that joins the two. The conformance driver stays in the Worker crate, beside
the Worker assembly and the Query engine it drives.

The `csv` plugin is the worked example: `plugins/formats/csv/plugin.json`,
its native crate `plugins/formats/csv/native` over the `prisena-csv` leaf
crate (which captures through `prisena-capture`), its generated `plugin-csv`
feature, two Open messages in `plugins/formats/csv/i18n/en.ts` and one icon (`csvFile` →
`target.csv-file`, coloured by `.workbench-icon--csvFile` in
`src/styles/tokens.css`), `build-configs/csv-development.json`,
`test-data/csv-standard-v1.csv`, its `csv_documents` tests and
`test-data/mock/documents/csv/`. It changed nothing in the Workbench, shared
types, the API layer, the Host or Tauri.

## Checks

```sh
bun run format-plugins:check && bun run wire:check && bun run typecheck
bun run plugin-imports:check && bun run frontend-selection:check && bun run default-worker:check
```

Run `bun run extension-probe:check` for changes to new-format scaffolding
or its registration and selection gates. It builds and opens a real
scaffold and audits the changed paths for shared handwritten changes.
[Extension Probe](BUILD.md#extension-probe)

plus the unit tests of what a plugin touches. `tests/format-plugins-generator.test.ts`
covers the declaration rules; `tests/inspection-document.test.tsx` the
decoder, renderer and Document state; `tests/document-icons.test.tsx` that
every icon name and mark id the recorded Documents name resolves to a
registry binding, and how the renderer draws and falls back;
`tests/wire-validators.test.ts` holds
every recorded payload to its generated validator;
`tests/inspection-session-io.test.ts` walks the recorded Parquet document from
Open to a Page completed by its detail read and rows, counting every read; `tests/format-operation-api.test.ts`
and `tests/native-inspector-api.test.ts` cover the Job client over a
Channel-emulating host fake. On the Rust side, the host, runtime and contract
crates unit-test description admission, Hello refusals, launch and Retry
rules; `src-tauri/src/job_events.rs` drives the watch over the lifecycle test
Worker (event order, a refused dispatch, forgetting each settled Job in a long
session, unacknowledged results held); and `host_query_tests.rs` and the
registered plugin test modules drive compiled adapters through the Host API
over an in-process gRPC runtime. They exercise Open, Page detail reads, rows
windows and Query frames, with shared fixture request coverage, source
revisions, Rows window bounds, cancellation, Session ownership and limits,
and standalone-file fixture mutations.
`default-worker:check` exercises Query test controls in the combined
development selection. Each native crate's Document pages,
budgets and guards, and the SDK, have their own tests. The gate runs them with
and without each crate's features (one pass for a crate with no features).
These feature checks supplement the standard workspace tests and Clippy in
[Local Acceptance](LOCAL_ACCEPTANCE.md#automated-gate); the Host graph gate
only inspects dependency graphs:

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-csv,query,generate,test-support
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-csv,query,generate,query-test-controls,test-support
cargo test -p prisena-plugin-sdk --all-features
cargo test -p prisena-plugin-parquet --all-features
cargo test -p prisena-plugin-csv
```

For changes within one plugin's native sources or Host tests, run
`bun run default-worker:check --plugin <id>` during development. Its four
Worker selections exercise the plugin with and without Query and Generate.
Use the [full matrix](BUILD.md#worker-checks-for-one-plugin) for integration,
including the combined Developer Detail configuration.

### Host-path tests in a plugin

Put Worker-assembled tests in the plugin's `native/host_tests/` directory.
An entry at `native/host_tests/mod.rs` exposes `driver() -> Option<Driver>`
for conformance and owns its test modules. An entry can return `None` on an
unsupported target and gate its fixture modules to the supported target.
The coverage check still requires a driver for every plugin in the compiled
catalog.
Run `bun run format-plugins:write`
after adding or removing an entry. Adding cases inside the module only
changes the plugin's test sources. The Worker test target preflights all
compiled catalogs before opening a fixture. Each callable operation needs
one case of its declared class and request data of the corresponding kind.
Preflight checks the encoded bounds of fixed inputs. Requests derived from
retained evidence are bounded when resolved for their owning Session.

Every applicable shared check runs by default. A driver can declare an
inapplicable property by adding a `ConformanceException` to its
`exceptions` slice. Use the corresponding `ConformanceCheck` and a
nonblank reason. Preflight rejects repeated entries for one check and
continues to require a valid case and request for every callable operation.
The shared runner reports the plugin, skipped check and reason with
`--nocapture`. Record each exception and its reason in the format's guide.
All nine repository plugins run every applicable property.

| Check | Property |
| --- | --- |
| `SourceRevision` | LiveRead and Query handle in-place changes and rename-over |
| `OpenCancellation` | Canceling Open releases its private Session and returns its slot |
| `LiveReadCancellation` | Canceling a LiveRead produces no result and preserves the owning Session |
| `SessionOwnership` | Session operations refuse a foreign or released handle |
| `SessionCapacity` | Full Session capacity refuses publication and release returns capacity |
| `RowWindows` | Rows honor offsets, limits and known totals |
| `SeededMutations` | A standalone file's Open and Session operations handle deterministic mutations |

The shared file revision test replays each compiled standalone-file
LiveRead and Query case in a fresh Session on a disposable copy. An in-place
change to the opened inode must fail with `sourceChanged`. A separate
rename-over check swaps in a companion file when the driver supplies one,
or a byte sentinel. It compares successful evidence with the original
read and checks that a refusal carries no result rows. Use
`with_file_fixture` when a case needs a companion file. Both checks open
that file through the driver's Open operation.

Directory LiveRead and Query cases use the same assertions on a held
member of a disposable table. Use `with_parquet_revision_member` to name
its relative path, or `with_resolved_parquet_revision_member` to resolve it
from the actual Session. The test appends one byte to the held inode in
one Open. In another Open it renames a valid Parquet file with the same
schema and fewer rows over the member. It checks `sourceChanged` for the
in-place change and identical evidence or a refusal without rows after
the rename.

The shared LiveRead test checks that the actual reply agrees with its
fixture request shape. For `DocumentRowsRequestV1` it requests a one-row
first window and empty windows at the fixture's exact end and one row
beyond it. The header must give the expected offset and limit, the Arrow
row count must match the header, and every reported total must agree
with the fixture. Use `with_expected_rows` when a case has a different
population from its primary fixture. Use `with_end_row_total` when a case
reports an exact count after reaching the end, as DuckDB does.

The shared cancellation test pauses each compiled Open after the native
adapter returns a private Session. It cancels the running Job through the
Host, checks that no Session attaches or result becomes available, observes
the Worker's release of the unpublished Session, and opens the same source
with a one-Session policy to verify that the slot was returned. It cancels
each compiled LiveRead before the adapter reads, checks that no result
becomes available, and reruns the case on its owning Session. Both checks
require the adapter to observe the Job's cancellation token.

The shared ownership test resolves each LiveRead, Query and retained
projection using its actual Open, then tries the request from another
Window and from the original Window after the Session is released. Both
calls must fail before dispatch. A separate Open test fills a one-Session
policy, checks refusal of the next Open, and reopens after the real Worker
release.

Use `with_table_fixture` when a table's primary Open lacks the evidence a
case needs. Supply the existing fixture writer and keep its directory alive
until the harness has released the Session. This lets the semantic,
cancellation and ownership tests use the same valid table and request.

The explicit support imports are under
`crate::host_query_tests::plugin_test_support`. They supply assembled
`HostedPlugin` operations, repository fixtures, result helpers and
`Driver`/`case` declarations. Supply a JSON object for Open, projections,
live reads and Generate, and SQL for engine execution. A projection or live
read can supply a resolver for a request that needs the Session's retained
identifiers or the Open's Revision. Run it against the case's actual Session
and Open document.
Use `feature = "query"` or
`feature = "generate"` for cases that require those Worker features.
Probes that need private Worker assembly or callback internals live with
the Worker's tests.

Select Worker `test-support` for Host-path tests and fixture recording.
It forwards `test-support` to selected native crates with feature-gated
fixtures. A native crate can re-export the needed leaf fixtures from that
feature. The test target rejects a selection missing required fixture support.
[Worker checks](BUILD.md#worker-checks-for-one-plugin)

Parquet's Document, Page Bytes, metadata Query and operation conformance
cases use its generated Worker test entry. The shared Worker suite owns the
Query preparation, resource, shutdown and result transport probes.
[Parquet Host-path tests](../plugins/formats/parquet/native/host_tests/)

DuckDB's entry owns the macOS fixtures, catalog, lease, Preview and
conformance cases. Its native-capacity test mutex also serializes the Worker
row probes that inject or inspect runtime behavior.
[DuckDB Host-path tests](../plugins/formats/duckdb/native/host_tests/)

Paimon's ordinary Open, file Preview, held-footer, Query and conformance
cases share fixture and receipt helpers with the Worker probes. The plugin
cases include SDK adapter callback observers and can inspect the ordinary
assembly's actual Query ledger. Tests that instrument the private Worker
runtime or supervise confined processes live with the Worker.
[Paimon Host-path tests](../plugins/formats/paimon/native/host_tests/)

Hudi's generated entry owns its ordinary Host tests and the actual local
callback observations for Preview and held footers. The Worker suite keeps
the compiled-factory probe and the supervised process tests.
[Hudi Host-path tests](../plugins/formats/hudi/native/host_tests/)

Delta's generated entry owns its Document, Checkpoint, strict source,
held-footer, ordinary Rows and conformance tests. The Worker owns the
post-seal cancellation probe, the confined Supervisor tests and the shared
Snapshot tree. The two suites use the same disposable writers and Host
helpers.
[Delta Host-path tests](../plugins/formats/delta/native/host_tests/README.md)

Iceberg's generated entry owns its selected JSON, Complete capture, ordinary
Rows, held-footer and conformance tests. The Worker keeps the private
ReadyRead assembly, shared allocator observations and confined Supervisor
tests. Every repository plugin's conformance driver now uses the generated
test entry.
[Iceberg Host-path tests](../plugins/formats/iceberg/native/host_tests/README.md)

`prisena-plugin-harness` serves the assembled runtime adapter over real
control, bulk and descriptor lanes in-process. The default Worker composes
the catalog, shared Query service and funded callbacks before handing the
adapter and catalog to the harness. An in-process owner can stop both lanes
if the Host rejects the connection before Hello.

A plugin's native crate can use the development dependency with a built
Worker. The harness starts the explicitly selected plugin through the
artifact's `--describe`, Host supervisor, startup Hello and confinement.
The shared Workbench path grants the file or table root descriptor, prepares
Jobs and routes retained projections. Give the harness the format's private
payload decoder. A successful claim decodes the result before committing
the receipt. Query also fetches Run Evidence, chunk by chunk, before its
single acknowledgement. A refused decoder discards the result. A terminal
failure includes its snapshot and Host Job id. Dropping the harness fences
the Window and closes the runtime or reaps the supervised Worker.

The Parquet native test uses the checked-in demo file. It rejects one
decoded reply, then opens the file, checks the attached Session and
releases it through the same Host API:

```sh
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-plugin-parquet --lib \
  spawned_host::open_through_confined_worker -- --ignored --exact
```

The independent test uses the compiled artifact's real adapter. For
assembly-dependent in-process probes, use the Worker crate's test selection.
Host and Worker production dependency graphs exclude the harness.

`default-worker:check` does not run a format leaf crate's own tests
(`prisena-parquet`, `prisena-csv`, `prisena-capture`), where a format's
parsing, inventory and retained tables live; `cargo test --workspace` does.

Under [ADR-0293](decisions/0293-maintain-local-filesystem-on-main.md), the
main Parquet selection verifies that valid SFTP and FTPS Captured Copy
provenance is refused before descriptor delivery, then opens a local Parquet
file on the same Host connection. The positive copy tests for nested
Preview, the operation matrix, table-member refusal and byte-limited
Preview retain their implementation on
[`remote-storage-development` at `4b1d1a6a`](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/crates/prisena-default-worker/src/host_query_tests.rs).
That branch owns `PRISENA_RECORD_CAPTURED_COPY_ONLY=1`. The supplemental
Captured Copy recording still exercises schema validation on main.

By what a change touches:

| Change | Run |
| --- | --- |
| A format leaf crate | its `cargo test -p prisena-<format>`, then `default-worker:check` |
| A native crate or the SDK | `default-worker:check` (each with and without its features) |
| An Open Document, a page, a rows window, a retained table or a Query frame | also re-record the [Browser Mock](#browser-mock-recordings) and review the diff: a Query frame's plan evidence carries timings and metrics that differ on every run; its rows and columns, and the Open's `query_tables`, must not |
| The Host, a Host crate's dependencies, the Worker runtime or the protocol | `format-host:check` and the ignored `spawned_worker` tests below |
| Anything a user sees | native acceptance by [Local Acceptance](LOCAL_ACCEPTANCE.md); the Browser Mock is no substitute |

Seeded mutation tests hold a plugin's parsers to malformed input. They mutate
a tracked fixture deterministically, one mutant per seed, and require each
read to return a value or a failure: no panic, no hang. The Parquet crate's
`mutation_tests.rs` covers Open (from a file and from a random-access
source) with every retained projection on the subject it opens, Page detail,
a Page's decoded byte window and Preview. The CSV plugin's covers Open through the document and Schema
page. A seed that once broke a decoder stays in its test's list. Each test
runs 256 or 512 seeds by default. `PRISENA_MUTATION_CASES` sets another count,
and `PRISENA_MUTATION_TRACE` prints each seed before it runs, which names the
mutant when one aborts the process:

```sh
PRISENA_MUTATION_CASES=10000 cargo test -p prisena-parquet --lib mutation_tests
PRISENA_MUTATION_CASES=20000 cargo test -p prisena-plugin-csv --lib mutation_tests
```

The shared Host mutation test uses 256 seeds per standalone driver fixture,
including any companion file. It opens each private mutant through the
Host. Each accepted Open exercises every declared retained projection,
LiveRead and compiled Query with its bounded driver request. A request
that needs identifiers from an Open is resolved on its original successful
fixture before replay. The resulting request must be reusable across Sessions.
Successful replies are decoded and settled. Refusals
must carry an operation failure. The runner releases each Session and
checks a final valid Open under the same one-Session policy.

Each corpus runs in an isolated test process. The watchdog gives each seed
20 seconds and reaps the process before freeing its disposable directory.
A Rust panic, connection loss or missed deadline reports the fixture
and seed.

The catalog identifies where mutation applies. A `Directory` target needs
its consistent table recipe and has the separate held-member revision tests.
`Control` recognition operates before a Session. `Generation` receives an
output destination and does not read the source fixture. These operations
keep their own conformance tests.

parquet-rs and arrow-rs assert some facts of the bytes they decode instead of
returning an error: a bit width that fits its value type, an embedded Arrow
schema that names only known types. So every `prisena-parquet` entry point
that decodes source bytes runs under `contained.rs`. Such a file fails that
one read (`previewFailed`, `pageIntrospectionFailed`, `parquetCaptureFailed`)
instead of failing the Job as `adapterPanic`. The Query executor does the same
for the engine: a panic in a scan fails the Query `queryExecutionFailed`.

The ignored `spawned_worker` tests run the built binary through the Host's own
supervision instead of an in-process runtime: `--describe`, `posix_spawn` with
the inherited startup and lane streams and the descriptor lane, a Worker
confined by its profile with Host-owned scratch removed after actual reap, the
startup Hello, Open, a retained projection, a Preview window, a Query, an Open
on the Job channel whose result settles there, a Query after
another file was renamed over the opened path (it still reads the opened
file), a Generate written beneath the delivered output directory and
published, Shutdown with process-group reaping,
and a `SIGKILL`ed Worker whose epoch is fenced, whose Session turns lost and
whose Retry starts a new process that rebinds nothing. Run them after a change
to the Host, the Worker runtime or the protocol (`PRISENA_SMOKE_WORKER` names
another binary; it must compile `parquet` with Query and Generate):

```sh
bun run worker:build
cargo test --locked -p prisena-default-worker --lib --features test-support \
  spawned_worker -- --ignored
```

The ignored runtime-policy probe (`host_query_tests::policy_probes`) uses the
same seam to time bounded Queries, cancellation and two Windows' waits against
a release Worker and in-process, with the Worker's CPU, footprint and threads.
Run it through `scripts/probe-plugin-runtime.py --stages spawned`
([Runtime experiments](BUILD.md#runtime-experiments)), which builds that
Worker in a target of its own.

**Not verified automatically:** concurrent first use across Windows,
cancellation during every startup phase, the multi-realm directory UI, both
macOS architectures, and a WKWebView click-through of the Channel transport.
The spawned tests drive the Workbench directly, not the Tauri Job watch.
These stay native checks after bridge or backend changes.
Signing, notarization, distribution, third-party or dynamically installed
plugins, independent plugin versioning and hostile-code sandboxing are out of
scope.

## Diagnose a failing operation

[Diagnose a failing operation](PLUGIN_DIAGNOSTICS.md#diagnose-a-failing-operation)

### Find the producer of a failed Open

[Find the producer of a failed Open](PLUGIN_DIAGNOSTICS.md#find-the-producer-of-a-failed-open)

### Preserve the cause at the mapping site

[Preserve the cause at the mapping site](PLUGIN_DIAGNOSTICS.md#preserve-the-cause-at-the-mapping-site)

### Run a plugin from the terminal

[Run a plugin from the terminal](PLUGIN_DIAGNOSTICS.md#run-a-plugin-from-the-terminal)

### Build and startup symptoms

[Build and startup symptoms](PLUGIN_DIAGNOSTICS.md#build-and-startup-symptoms)

## Optional local LiveRead resource accounts

[Optional local LiveRead resource accounts](PLUGIN_WORKER.md#optional-local-liveread-resource-accounts)

## Shared Query resource policy

[Shared Query resource policy](PLUGIN_WORKER.md#shared-query-resource-policy)

## Local performance recording and export

[Local performance recording and export](PLUGIN_DIAGNOSTICS.md#local-performance-recording-and-export)

### Optional Worker performance streams

[Optional Worker performance streams](PLUGIN_DIAGNOSTICS.md#optional-worker-performance-streams)

### Capture analysis and V1 compatibility

[Capture analysis and V1 compatibility](PLUGIN_DIAGNOSTICS.md#capture-analysis-and-v1-compatibility)

## Caller-local JSON Value-key restrictions

Iceberg selected JSON and shared OCF writer-schema capture reject decoded
`$serde_json::private::RawValue` and `$serde_json::private::Number` before actual
Value construction and semantic/schema funding. Escaped, later and nested keys
are included; string values and suffixed names remain admitted. These are new
caller-local restrictions on legal JSON; neutral defaults remain unrestricted.
Comparisons use existing cumulative work and may increase work/checkpoints or
reach the existing limit earlier. Original caller errors/Complete typed causes
and prior owners remain covered. Complete still excludes raw/AP.
[Value-key compatibility checkpoint](research/value-key-guards-verification-20261024.md#plugin-guide-compatibility-checkpoint) records the source-bound verification.
This follow-up grants no native table-row authority.

## Historical integration checkpoints

- [Historical whole-file source composition](../plugins/formats/delta/README.md#historical-whole-file-source-composition)
- [Historical pre-f985 evolution source checkpoint](../plugins/formats/iceberg/README.md#historical-pre-f985-evolution-source-checkpoint)
- [Historical mapped source and encoding checkpoint](../plugins/formats/delta/README.md#historical-mapped-source-and-encoding-checkpoint)
- <a name="historical-ordinary-iceberg-rows-source-checkpoint--not-verified"></a> [Historical ordinary Iceberg rows source checkpoint — not verified](../plugins/formats/iceberg/README.md#historical-ordinary-iceberg-rows-source-checkpoint--not-verified)
- <a name="delta-p7-a-retained-actioncdf-projections-source-only"></a> [Delta P7-A retained action/CDF projections (source only)](../plugins/formats/delta/README.md#delta-p7-a-retained-actioncdf-projections-source-only)
- [Historical held footer source checkpoint](../plugins/formats/iceberg/README.md#historical-held-footer-source-checkpoint)
- <a name="shared-encoded-result-and-canonical-value-owner-source-candidate"></a> [Shared encoded-result and canonical value-owner source candidate](research/worker-resource-integration-checkpoints-20261027.md#shared-encoded-result-and-canonical-value-owner-source-candidate)
- <a name="shared-original-account-encoding-companion-source-only"></a> [Shared original-account encoding companion (source-only)](research/worker-resource-integration-checkpoints-20261027.md#shared-original-account-encoding-companion-source-only)
