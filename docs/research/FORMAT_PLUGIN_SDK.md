# Format plugin authoring

> **Archived 2026-09-28 under [ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md); superseded by [docs/PLUGINS.md](../PLUGINS.md).** This page is a historical record of the plugin contracts before that consolidation, not a current instruction. Only its relative links were rewritten for this location.

A format plugin is repository-owned and statically compiled
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)). It
has three parts, and nothing else in the repository names it:

```text
plugins/formats/<id>/plugin.json                   the declaration (this page)
crates/prisena-default-worker/src/<adapter>.rs     the Rust adapter
src/formats/frontend/<module>.ts[x]                an optional frontend module
```

plus one `plugin-<id> = [...]` feature line in
`crates/prisena-default-worker/Cargo.toml`, and, for a plugin that declares
Generate, its Generator options under `src/formats/generator/`. Every plugin is
presented the same way: the Workbench draws its Open, pages, rows and Query
from the [Inspection Document](#the-inspection-document) its Worker returns,
and an optional [frontend module](#the-frontend-module) adds only renderers
for its own `custom` blocks and its SQL defaults. The application is rebuilt
when a plugin changes. [Building Prisena](../BUILD.md) describes selection and the build
identity; [composition](FORMAT_PLUGIN_COMPOSITION.md) describes how the parts
meet at runtime.

## The declaration

`plugins/formats/<id>/plugin.json` is a closed
`prisena-format-plugin-source-v3` document; unknown fields fail. The plugin
directory holds nothing else.

| Field | Rule |
| --- | --- |
| `schemaVersion` | `prisena-format-plugin-source-v3` |
| `id` | Lowercase kebab-case, at most 64 bytes, equal to the directory name |
| `formatId` | Lowercase alphanumeric identifier (`parquet`, `csvprobe`); it prefixes Function ids and `<function>.vN` operation keys, which are lowercase wire identifiers; several plugins may share one format |
| `targetKind` | Lower-camel Inspection target (`parquetFile`); plugins of one format declare the same target, and a target belongs to one format |
| `targetShape` | `file` or `directory`: whether the target and a generated output are one file or one directory tree |
| `capabilities` | Unique subset of `open`, `metadataPreview`, `dataPreview`, `query`, `generate`; `open` is mandatory |
| `functions` | Sorted, unique `<formatId>.<kebab-name>` public Functions |
| `recognition` | `extensions` (1–16, such as `.parquet`) and optional `magic.start` / `magic.end`: printable ASCII (`PAR1`) or `0x`-prefixed lowercase hex, at most 64 bytes each |
| `open` | `label`, `hint` (existing message keys), `icon` (a Workbench icon), `order` (unique), `picker` (`file` or `directory`), optional `start` (`label`, `help`) |
| `frontend` | Optional `{entry, moduleExport}` under `src/formats/frontend/`: a [frontend module](#the-frontend-module) with custom block renderers and SQL defaults |
| `generator` | `{entry, moduleExport}` under `src/formats/generator/`: the plugin's Generator options, required exactly when it declares `generate`; one Generator per format |
| `native.adapter` | `{entry, factory}`: a `.rs` file directly under `crates/prisena-default-worker/src/` defining `struct <factory>` |

Capabilities and Functions agree: `open` requires `<formatId>.open` and
`<formatId>.recognize`; `query`, `generate` and `dataPreview` require
`<formatId>.query`, `<formatId>.generate` and `<formatId>.preview`, and those
three names require their capability. Every other Function is a metadata read
and requires `metadataPreview`, which in turn needs at least one of them.

Some facts are derived rather than declared: the Worker provider identity is
`prisena.plugin.<id>.v1`, and the Worker features are `plugin-<id>`, `query` and
`generate`. `open.picker` chooses the native dialog; `targetShape` decides how a
picked or generated source is accepted, so a directory target may still be
picked through a file.

For example, the `csv` declaration, which needs no frontend module:

```json
{
  "schemaVersion": "prisena-format-plugin-source-v3",
  "id": "csv",
  "formatId": "csv",
  "targetKind": "csvFile",
  "targetShape": "file",
  "capabilities": ["open", "metadataPreview", "dataPreview", "query"],
  "functions": ["csv.open", "csv.preview", "csv.query", "csv.recognize", "csv.schema"],
  "recognition": { "extensions": [".csv", ".tsv"] },
  "open": { "label": "app.csvFile", "hint": "app.csvExtensions", "icon": "csvFile", "order": 20, "picker": "file" },
  "native": { "adapter": { "entry": "crates/prisena-default-worker/src/csv_adapter.rs", "factory": "CsvAdapter" } }
}
```

`plugins/formats/parquet/plugin.json` shows the other shape: magic
recognition (`PAR1` at both ends), an Open `start` action, all five
capabilities, a `frontend` entry (its Quick Look block renderer and SQL
defaults) and a `generator` entry.

## Generation

```sh
bun run format-plugins:write
bun run format-plugins:check
```

`scripts/format-plugins.ts` reads every declaration, validates the rules above
and the facts they name (entry files exist and literally export their symbol,
the adapter file defines its factory struct, the message keys exist, the
Worker `Cargo.toml` declares `plugin-<id>`), then renders:

| Output | Content |
| --- | --- |
| `src/formats/frontend/manifests.generated.ts` | One frozen fact object per plugin (identity, provider, format, target and shape, capabilities, Functions, Open presentation, entry points), `PLUGIN_MANIFESTS` and the derived types `PluginId`, `FormatId`, `TargetKind`, `TargetShape`, `FormatFunctionId` |
| `src/buildSelection.ts` | `PLUGIN_SELECTED_<ID>`, `BUILD_QUERY`, `BUILD_GENERATE`, `BUILD_GENERATOR` and the selected manifests, formats and target kinds |
| `src/formats/frontend/plugins.generated.ts` | `BUNDLED_PLUGINS`: each selected plugin registered as `defineDocumentPlugin(declaration, frontend?, generator?)` |
| `src/formats/generator/bundled.generated.ts` | One Generator contribution per format with a selected Generate plugin |
| `crates/prisena-default-worker/src/plugin_factories.generated.rs` | Each adapter behind `#[cfg(feature = "plugin-<id>")]` with the manifest facts the Worker describes |

It evaluates no plugin code and reads no build configuration: selection enters
through Vite defines and Cargo features, so tracked outputs do not change with
the selected build. Without Vite defines (Bun tests) each format's first plugin
by `open.order` is selected with Query and Generate. `check` renders to memory
and fails on any difference; there is nothing to repair by hand.

## The Rust adapter

An adapter module defines `struct <factory>` with
`fn new(admission: Arc<SessionAdmission>) -> Self` and implements
`DefaultFormatAdapter` (`crates/prisena-default-worker/src/adapter.rs`):
`contribution` declares the format, the owned target kinds, the Functions with
their prerequisites and one operation per callable entry point, and `execute`,
`project_retained` and the release hooks serve Jobs through the shared Worker
runtime. Each operation declares its class, required source or output
authority, request and response bounds, cancellation and execution permit;
engine-backed operations add their Query declaration and profiles
(`plugin_support::production_operation` names the `settings.datafusion.<format>.v1`
and `evidence.datafusion.<kind>.<format>.v1` profiles). These declarations are
the only definition of Function semantics: they become the operation catalog
that `--describe` and the startup Hello carry.

Parsing, format-native evidence and the private request objects its document
operations carry belong to the adapter; so does the payload of a `custom`
block, with its own `schemaVersion`, decoded only by the plugin's renderer.
What crosses to the Workbench otherwise is shared: the Inspection Document
payloads below, and binary frames with shared headers for Query Runs and rows
windows (`tabular_frame.rs`, decoded by `src/api/tabularPayload.ts`). A
plugin that gives its `custom` payload a Rust type registers it in
`crates/prisena-schemas/src/registry.rs` and runs `bun run wire:write`; its
renderer then decodes with the generated validator, as Parquet's Quick Look
does with `QuickLookSeedV1` and `QuickLookAccount`. Shared leaf crates
(`prisena-parquet`, `prisena-query`, `prisena-generator`) remain available. A
plugin whose adapter is one module needs nothing more; further support modules
are declared in the Worker's `lib.rs` behind the plugin's own `plugin-<id>`
feature (the Parquet plugin's `parquet_plugin_support.rs`, `parquet_source.rs`
and `remote_store.rs`).

### Query is a runtime service

A plugin that declares Query writes no Query handler. It implements

```rust
fn table_provider(&self, session_id: &str, request: QueryTableRequest)
    -> Result<QueryTable, AdapterFailure>;
```

binding one of its retained Sessions to a DataFusion `TableProvider`.
`QueryTable` carries the provider, the Session's source Revision (restated by
the Run), the bound table profile and a `QueryTableGuard` that validates the
Revision after execution and explains an engine failure by the source failure
it recorded; `UnguardedTable` is for sources with nothing to validate. The
default implementation refuses with `unsupported`, and a Query operation is
routed to the shared executor in `query_engine.rs` rather than to `execute`.

The executor decodes the closed `{sql}` request, applies the frozen engine
settings, builds the `SessionContext`, registers the provider as `data`, plans
under the read-only guard (no DDL, DML or statements such as `SET`; one
statement), executes and drains one physical plan with cancellation, and
encodes the frame within the Job's row, cell and byte bounds. Planning refusals
fail with `queryPlanningFailed`, engine failures with `queryExecutionFailed`.
Plugins never see SQL and define no Run result type.

A build configuration with `testControls: true` compiles the Worker feature
`query-test-controls`: a statement beginning with `/* prisena-test:hold */`
holds until canceled (at most 120 s) and one beginning with
`/* prisena-test:fail */` fails with `queryInjectedFailure`. The development
configurations set it; `default.json` omits it, and without the feature the
directives are ordinary comments.

At assembly the Worker keeps only the declared Functions whose features are
compiled (`<formatId>.query` needs `query`, `<formatId>.generate` needs
`generate`) and refuses to describe an adapter that disagrees with its
declaration: another format, another target, a missing or extra Function, an
uncallable Function or a prerequisite cycle. The Host then admits each
described plugin on its own facts; see [startup](FORMAT_PLUGIN_STARTUP.md).

## The Inspection Document

Every plugin is presented through a format-neutral **Inspection Document**
(ADR-0155 decision 5): its Open, metadata pages, data rows and Query need no
frontend code. The `csv` plugin (`csv_adapter.rs`) is the smallest worked
example; the Parquet plugin (`parquet_document.rs`) is the complete one, with
deferred pages, links, lazily listed outline nodes, Tool placement and a
custom block.

The model is `crates/prisena-model/src/document.rs` (serde and JSON Schema; it
is the only definition). Its TypeScript types and validators are generated
into `src/generated/wire/` (`bun run wire:write`), and
`src/formats/frontend/documentModel.ts` decodes with those validators plus the
rules a schema cannot state (UTF-8 byte bounds, whole-tree node and depth
totals, table shape, Tool admission, links to listed pages):

| Element | Shape |
| --- | --- |
| `InspectionDocumentV1` | `schemaVersion` `prisena-inspection-document-v1`, `title`, `outline`, `pages`; the first page is the landing page |
| `OutlineNode` | `id`, `label`, then `pageId` (a listed page) or `deferredPage` (a `PageDescriptor`), never both; optional `count`, `children`, and `more`: a retained projection listing further children on request |
| `Page` | `id`, `title`, `breadcrumbs` (outermost first, ending with the page's own crumb), then either `blocks` or a `load` operation that projects the whole page later |
| `PageDescriptor` | A page the document does not list: `id`, `title`, `breadcrumbs` and the `load` operation returning it whole, a retained projection or a live read |
| `Block`, tagged `type` | `keyValues`; `table` (typed columns, rows, optional `offset` and `total`, and the `more` and `previous` operations returning the page with the next or previous window); `tree`; `code` (`language`, text); `badges` (tone `neutral`, `info`, `success`, `warning` or `danger`); `warnings`; `rows` (an operation and an optional `columnsHint`); `custom` (`kind`, bounded payload) |
| Block `tool` | Which Tool presents the block: `evidence` (the page and the Evidence Tool; the default for `keyValues`), `preview` (the Preview Tool instead of the page; the default for `rows`), `physical` (the Physical entries Tool instead of the page) or `none` (the page only). `rows` blocks admit only `preview` and `none`, and only they admit `preview` |
| `Value`, tagged `kind` | `text`, `number`, `bytes`, `duration`, `timestamp`, `boolean`, `path`, `revision`; `link` (a `label` and a target: `page` by id, `deferredPage` by descriptor, or `rows` by operation); or `absent` with the reason the value is not stated |
| `OperationRef` | `functionId`, one of the plugin's own `<formatId>.<name>` Functions, and a private `request` object |

Every collection and string is bounded, and `validate()` refuses a payload
before it leaves the Worker; the frontend decoder refuses the same violations
and any undeclared field. Byte bounds count UTF-8 bytes. A new field or bound
is a change to the Rust type followed by `bun run wire:write`; nothing on the
frontend restates it.

| Bound | Limit |
| --- | --- |
| Pages; blocks per page | 256; 64 |
| Table rows; table columns; key-value rows | 4,096; 64; 256 |
| Outline nodes (per document and per listing) and depth; tree nodes and depth | 1,024 and 8; 4,096 and 32 |
| Badges; warnings; breadcrumbs; `columnsHint` | 32; 64; 8; 4,096 |
| Identifier; label; text; code | 128; 256; 4,096; 16,384 bytes |
| Operation request; custom payload | 4 KiB; 64 KiB of encoded JSON |
| A `rows` window | 100 rows, 1,024 columns, 8 annotations, 16 notes |
| Integers | exact, up to 2^53 − 1 |

Four payloads cross the wire, each behind the Host's usual source, capability
and epoch checks. The Function's directory class decides what calling it
costs: a `retainedProjection` reads no source, a `liveRead` does.

| Payload | Produced by | Contract |
| --- | --- | --- |
| Open result | the plugin's `open` operation | `prisena-open-document-v1`: `overview` (Session id, source name, path and Revision, size, modification time, warnings) and `document` |
| Page | the operation a page's `load` or a descriptor names | `prisena-document-page-v1`: the whole page, under the id that was asked for |
| Outline listing | the retained projection an outline node's `more` names | `prisena-document-outline-v1`: at most 1,024 child nodes, and a `more` of its own when children remain |
| Rows window | the live read a `rows` block or link names, requested as `{request, offset, limit}` | a tabular frame whose header is `prisena-document-rows-v1`: offset, limit, exact total or null, columns, captured and total columns, retained rows, byte-limit flag, cell bound, truncated cells, per-row `annotations` (one value per row, absent where unproven), `notes` and warnings |

`crates/prisena-default-worker/src/document_support.rs` holds the adapter
helpers: `encode_open_document`, `encode_document_page` and
`encode_outline_children` validate and encode, `operation_of` names one of the
plugin's own Functions, `decode_rows_request` reads a window request, and
`encode_rows_frame` retains at most `limit` rows, cuts cells to 4,096
characters and trims trailing rows to the smaller of the Job's result
allowance and 2 MiB. Query is the usual `table_provider`.

The Workbench side is `src/formats/frontend/documentPlugin.ts`,
`src/components/document/`, `src/workbench/documentState.ts` and
`src/workbench/useInspectionSessionIO.ts`. The Workbench knows Sessions,
Tabs, Runs, Documents and Arrow tables, never a format's pages:

- The landing page is the target's overview route; every other page is the
  File Route `document/<pageId>`. A route to a page the Session does not know
  lands on the overview.
- The Outline follows `outline`, showing a stated count as `label · count`.
  A node with `more` lists its children when the reader expands it, and
  offers "load more" while its listing has a continuation; a Session keeps at
  most 4,096 listed nodes. Breadcrumbs follow the page's `breadcrumbs`; a
  crumb that names a page the Session knows is a way back to it.
- Each block is one Account Grid card, ordered by the depth of what it states
  (facts, then fields, collections, bytes and raw text, then pointers).
  Numbers, byte counts, durations and timestamps go through the i18n
  formatters; text, paths and revisions are shown as the plugin wrote them.
- A link to a listed page navigates. A link to a deferred page records its
  descriptor for the Session (at most 128; the oldest a Tab is not showing
  goes first) and opens it. Navigation (the Outline, breadcrumbs, quick
  navigation, a restored route) projects a page only when its `load` is a
  retained projection; a live read runs only from an explicit reader action,
  the link that opens the page or the page's own Read, and a Query in the same
  Session holds it back. A failure keeps its reason and a Retry.
- A table with `more` or `previous` pages through the plugin's own windows.
- A `rows` block with `tool: "none"` reads on its card's explicit Read rows
  action: one window of 50 rows, paged, held by the File Tab (at most eight
  windows). A `preview` block leaves a pointer card and is read into the fixed
  Preview Tool, as is a `rows` link; the Tool keeps one page-local window
  whose annotations are metadata columns and whose notes and bounds are its
  rail. Positions a plugin states are annotations, never logical rows.
- `physical` blocks are drawn only by the Physical entries Tool, offered while
  the current page has any; `evidence` blocks are restated by the Evidence
  Tool beside the page.
- A read the Session's producer cannot serve now (its Function undeclared or
  not requestable) is explained on its card instead of offered.
- Query needs nothing: the draft starts as `SELECT * FROM data LIMIT 100`
  unless the frontend module writes its own, and completion offers the
  document's column hints and the columns of loaded windows.
- A `custom` block draws only through the renderer its producer's frontend
  module declares for its `kind`; any other kind shows an explained
  placeholder instead of its payload.
- A lost Session keeps its delivered pages and windows and offers no read.

The Browser Mock replays recorded Worker responses, never hand-written ones:
`test-data/mock/documents/<plugin-id>/` holds the Open result, every page,
outline listing and custom-block projection a walk reaches, the first window
of every rows read and one Query frame, named by `index.json` (the Rust
`BrowserMockDocumentIndexV1`) together with each Function's directory class.
Only Vite's dev server serves them, and a production build carries none
([Building Prisena](../BUILD.md#browser-mock-recordings)). The Worker crate's
ignored `record_browser_mock_payloads` test re-records them from a copy under
`/tmp/prisena-browser-mock/`, so no checkout path enters a fixture:

```sh
cargo test -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query record_browser_mock_payloads -- --ignored
cargo test -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query record_browser_mock_payloads -- --ignored
```

A plugin without a recording opens nothing in the Browser Mock, and a mock
Open of any entry replays its format's one recording.

## The frontend module

A frontend module contributes only what a document cannot say and what only
its plugin knows: renderers for its own `custom` block kinds, and its SQL
defaults. It exports one `DocumentPluginFrontend` object, named by the
declaration's `frontend` entry:

```tsx
import { documentCompletionFields, type DocumentPluginFrontend } from "./documentPlugin";

export const myFrontend: DocumentPluginFrontend = /* @__PURE__ */ Object.freeze({
  blockRenderers: Object.freeze({
    // `MyGauge` decodes its own payload and keeps its state as React state.
    "myformat.gauge": ({ payload, blockKey, project, live }) => (
      <MyGauge key={blockKey} seed={payload} project={project} live={live} />
    ),
  }),
  query: Object.freeze({
    defaultQuery: (overview) => `SELECT * FROM data -- ${overview.sourceName}`,
    queryCompletionFields: (view) => documentCompletionFields(view),
  }),
});
```

Generated registration calls
`defineDocumentPlugin(pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE), frontend, generator)`
from `documentPlugin.ts`. `pluginDeclaration` removes Query or Generate from
the declared capabilities and Functions when the build compiles them out;
`defineDocumentPlugin` requires Open, requires Generator options exactly when
Generate is declared, checks every renderer kind is `<formatId>.<name>`, and
supplies the generic SQL defaults to a plugin that declares Query without its
own. The registry then checks the module against its declaration before the
Workbench mounts it.

A block renderer (`src/components/document/documentBlockRenderer.ts`)
receives the block's bounded payload, a `blockKey` stable while its page is
shown, whether the Session is `live`, and three scoped reads: `project` (one
retained projection of one of the producer's own Functions, as private JSON),
`rows` (one Arrow window of one of its live reads) and `openLink` (follow a
link exactly as a page link would). It keeps its own UI state as React state
and adds no Workbench state or action; the Host's authority checks apply to
every read it makes. `parquet.ts` and `parquetQuickLook.tsx` are the worked
example: the Quick Look picture draws from its seed payload and projects its
accounts through `project`, and its drills open the same deferred pages the
Worker's links name. `tests/sourceOnlyPlugin.ts` builds Open-only and
Query-declaring plugins under synthetic identities with the same constructor.

Every Run is one shared `QueryRun`. The shared decoder rejects a frame for
another Job, SQL statement or source Revision, and the Workbench admits a Run
only for the Session's frozen producer when that producer declares Query. The
Summary, Plans, Arrow and Results pages, the Run Result Tool (the one
virtualized `ArrowGrid`), Evidence and Outline present it; a Run offers Plans
and Arrow only when it retained them. Run presentation stays available after
Worker or Session loss and acquires no live Session lease. A missing
capability stays visible and explained without a native call.

The `@__PURE__` annotation belongs on side-effect-free frontend constructors.
Omitting it can retain an unselected module through a barrel export; the
selected-bundle gate tests actual removal. Do not annotate effectful code as
pure.

Static UI copy belongs in typed i18n catalogs. A plugin-only catalog may live
at `src/i18n/plugins/<plugin-id>.ts`; its producer imports it directly, and the
import and selected-bundle gates reject foreign ownership or inclusion when
unselected. Use the existing formatters for counts and durations and leave
source values verbatim.

`tests/plugin-sdk.typecheck.ts` is the compiler contract: a private File page,
route projection or Run presentation, constant SQL defaults, a non-function
renderer, a renderer reaching for Workspace state or dispatch, a Generator
contribution that is not typed options, and a declaration naming another
target, format or Function fail TypeScript. Runtime negative tests remain
necessary too.

## Identity

One identity guards a build: the contract crate's `BUILD_ID`, exchanged with
the protocol version, plugin and operation catalog in `--describe` and the
startup Hello ([Building Prisena](../BUILD.md)). There is no declaration
fingerprint, no per-plugin wire profile digest and no build receipt. Private
payloads carry the `schemaVersion` strings their producer writes, a constant
of their Rust type's schema that the generated validator checks; change the
Rust type (and the string, when a payload's meaning changes) and regenerate
with `bun run wire:write`. No independently distributed version range is
promised.

## Checks

```sh
bun run format-plugins:check
bun run wire:check
bun run typecheck
bun run plugin-imports:check
bun run frontend-selection:check
bun run default-worker:check
```

together with the unit tests of the crates and frontend modules a plugin
touches (`tests/format-plugins-generator.test.ts` covers the declaration
rules; `tests/inspection-document.test.tsx` covers the document decoder,
renderer and state; `tests/wire-validators.test.ts` holds every recorded
Worker payload to its generated validator; `tests/inspection-session-io.test.ts`
walks the recorded Parquet document from Open to Page detail and rows, counting
every read). Nothing automated executes a plugin's private requests against a built
Worker or reads back generated output; exercise a changed capability natively.

## Retention and diagnostics

With the native `PRISENA_TRACE_PLUGIN_PERF` developer opt-in, lifecycle
transitions record bounded ownership readings. `retained*` stages use `calls`
for counts and `retainedEncodedBytes` for the sum of the binary frame sizes of
unique retained Runs, an encoded-size equivalent rather than live heap size.
Unknown sizes and partial scans stay labelled; no private values, SQL or paths
enter these records.

Latest Run and a Run Tab may point to one object. Closing the latest Run's Tab
can therefore retain the result legitimately; replacing Latest or removing its
last reference retires it. Worker loss retires active leases but preserves
already-delivered Runs and evidence. Native release is logically once and
tolerates idempotent transport retries.

These counts describe Workbench ownership. The native Host separately retains
delivered-result snapshots until owner teardown, including after the last
Session reference; zero Workbench counts do not mean zero native result bytes.
Changing native retention or adding eviction is outside this guide.

Editor Windows receive owner projections through the same-origin host
connection and share their owner's WebContent process. Moving a Tab neither
copies its payload nor creates another Workspace. Logical ownership, JS object
references, native handles and OS physical footprint are distinct quantities.

## Supported and internal surfaces

The declaration schema, the Worker adapter trait, the Inspection Document
model, and `defineDocumentPlugin`, `DocumentPluginFrontend` and
`DocumentBlockRenderer` (`documentPlugin.ts`, `documentBlockRenderer.ts`) are
the documented same-build surface. `tests/sourceOnlyPlugin.ts` is synthetic
fixture support and never ships. Dynamic installation,
third-party plugins, new Tool identities and a global scheduler are outside
this guide.

## Diagnose authoring failures

| Failure | Action |
| --- | --- |
| `format-plugins:check` reports stale outputs | Run `format-plugins:write` and review the complete generated diff |
| `wire:check` reports a stale schema or generated file | A Rust wire type changed: run `bun run wire:write` and review `schemas/` and `src/generated/wire/` together |
| `format-plugins` names a declaration rule | Fix the declaration; the message names the plugin and field |
| `--describe` fails with `manifestMismatch` | The adapter's contribution disagrees with its declaration (format, target or Functions) |
| A plugin entry is `repairRequired` at startup | Read the `prisena format worker:` log line; rebuild after changing the Worker |
| Default frontend appears in an Open-only bundle | Check private-import violations and side-effect-free constructor annotations; rerun the selected-bundle gate |
| Worker Retry succeeds but File remains lost | Explicitly Reopen the File; Retry changes the Worker epoch and does not replay work or rebind old Sessions |
