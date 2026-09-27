# Format plugin authoring

A format plugin is repository-owned and statically compiled
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)). It
has three parts, and nothing else in the repository names it:

```text
plugins/formats/<id>/plugin.json                   the declaration (this page)
crates/prisena-default-worker/src/<adapter>.rs     the Rust adapter
src/formats/frontend/<module>.ts[x]                an optional frontend module
```

plus one `plugin-<id> = [...]` feature line in
`crates/prisena-default-worker/Cargo.toml`. A plugin without a frontend module
is a [document plugin](#document-plugins): the Workbench presents its Open,
pages, rows and Query from an Inspection Document the Worker returns. The
application is rebuilt when a plugin changes. [Building Prisena](BUILD.md) describes selection and the build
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
| `frontend`, `frontendCapabilities` | Optional, together: `{entry, moduleExport}` under `src/formats/frontend/`; without them the plugin is a [document plugin](#document-plugins) |
| `generator` | `{entry, moduleExport}` under `src/formats/generator/`; required exactly when a plugin with a frontend declares `generate`; a document plugin cannot declare `generate`; one Generator per format |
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

For example, the `csv` declaration, a [document plugin](#document-plugins):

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
capabilities, and the `frontend`, `frontendCapabilities` and `generator`
entries of a plugin that presents bespoke pages.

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
| `src/formats/frontend/plugins.generated.ts` | `BUNDLED_PLUGINS`: each selected plugin registered with its declaration, through its frontend module or, without one, through `defineDocumentPlugin` |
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

Parsing, evidence, private Open/metadata request and result DTOs and their
`schemaVersion` strings belong to the adapter and its frontend decoder.
Tabular results do not: Query Runs and data Preview windows are binary frames
with shared headers (`tabular_frame.rs`, decoded by `src/api/tabularPayload.ts`). Shared leaf crates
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

## Document plugins

A plugin whose declaration names no `frontend` is presented by the Workbench
through a format-neutral **Inspection Document** (ADR-0155 decision 5): Open,
metadata pages, data rows and Query with no frontend code. The `csv` plugin
(`plugins/formats/csv/plugin.json` and `csv_adapter.rs`) is the worked
example. A document plugin cannot declare `generate`, because Generate options
need a frontend module.

The model is `crates/prisena-model/src/document.rs` (serde and JSON Schema; it
is authoritative) and its strict frontend decoder
`src/formats/frontend/documentModel.ts`:

| Element | Shape |
| --- | --- |
| `InspectionDocumentV1` | `schemaVersion` `prisena-inspection-document-v1`, `title`, `outline`, `pages`; the first page is the landing page |
| `OutlineNode` | `id`, `label`, optional `pageId` (a grouping node opens none), optional `count`, `children` |
| `Page` | `id`, `title`, `breadcrumbs` (outermost first, ending with the page's own crumb), then either `blocks` or a `load` operation that projects the whole page later |
| `Block`, tagged `type` | `keyValues`; `table` (typed columns, rows, optional `total` and a `more` continuation); `tree`; `code` (`language`, text); `badges` (tone `neutral`, `info`, `success`, `warning` or `danger`); `warnings`; `rows` (an operation and an optional `columnsHint`); `custom` (`kind`, bounded payload) |
| `Value`, tagged `kind` | `text`, `number`, `bytes`, `duration`, `timestamp`, `boolean`, `path`, `revision`, or `absent` with the reason the value is not stated |
| `OperationRef` | `functionId`, one of the plugin's own `<formatId>.<name>` Functions, and a private `request` object |

Every collection and string is bounded, and `validate()` refuses a payload
before it leaves the Worker; the frontend decoder refuses the same violations
and any undeclared field. Byte bounds count UTF-8 bytes.

| Bound | Limit |
| --- | --- |
| Pages; blocks per page | 256; 64 |
| Table rows; table columns; key-value rows | 4,096; 64; 256 |
| Outline nodes and depth; tree nodes and depth | 1,024 and 8; 4,096 and 32 |
| Badges; warnings; breadcrumbs; `columnsHint` | 32; 64; 8; 4,096 |
| Identifier; label; text; code | 128; 256; 4,096; 16,384 bytes |
| Operation request; custom payload | 4 KiB; 64 KiB of encoded JSON |
| A `rows` window | 100 rows, 1,024 columns |
| Integers | exact, up to 2^53 − 1 |

Three payloads cross the wire, each behind the Host's usual source, capability
and epoch checks:

| Payload | Produced by | Contract |
| --- | --- | --- |
| Open result | the plugin's `open` operation | `prisena-open-document-v1`: `overview` (Session id, source name, path and Revision, size, modification time, warnings) and `document` |
| Deferred page | the retained projection a page's `load` names | `prisena-document-page-v1`: the whole page, under the id that was asked for |
| Rows window | the live read a `rows` block names, requested as `{request, offset, limit}` | a tabular frame whose header is `prisena-document-rows-v1`: offset, limit, exact total or null, columns, captured and total columns, retained rows, byte-limit flag, cell bound, truncated cells, warnings |

`crates/prisena-default-worker/src/document_support.rs` holds the adapter
helpers: `encode_open_document` and `encode_document_page` validate and encode,
`operation_of` names one of the plugin's own Functions, `decode_rows_request`
reads a window request, and `encode_rows_frame` retains at most `limit` rows,
cuts cells to 4,096 characters and trims trailing rows to the smaller of the
Job's result allowance and 2 MiB. Query is the usual `table_provider`.

The Workbench side is `src/formats/frontend/documentPlugin.ts` and
`src/components/document/`:

- The landing page is the target's overview route; every other page is the
  File Route `document/<pageId>`; an undeclared page id lands on the overview.
- The Outline and quick navigation follow `outline`, showing a stated count as
  `label · count`; breadcrumbs follow the page's `breadcrumbs`.
- Each block is one Account Grid card. Numbers, byte counts, durations and
  timestamps go through the i18n formatters; text, paths and revisions are
  shown as the plugin wrote them.
- A deferred page is projected when its route opens, with no source read, and
  kept for the Session; a failure is shown with a Retry action.
- A `rows` block reads only on an explicit Read rows action: one window of 50
  rows, paged, held by the File Tab and drawn by the one `ArrowGrid`. The fixed
  Preview Tool offers no action on a document page.
- Query needs nothing: the draft starts as `SELECT * FROM data LIMIT 100` and
  completion offers the `columnsHint` and loaded window columns.
- A `custom` block draws only through a renderer registered with
  `registerDocumentBlockRenderer("<formatId>.<name>", render)` in
  `src/components/document/documentBlockRegistry.ts`; an unregistered kind
  shows an explained placeholder instead of its payload.
- A lost Session keeps its delivered pages and windows and offers no read.

The Browser Mock replays recorded Worker responses, never hand-written ones:
`test-data/mock/documents/<plugin-id>/` holds the Open result, every deferred
page and the first window of every `rows` block, named by `index.json`. The
Worker crate's ignored `record_browser_mock_payloads` test re-records them
from a copy under `/tmp/prisena-browser-mock/`, so no checkout path enters a
fixture:

```sh
cargo test -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query record_browser_mock_payloads -- --ignored
```

A plugin without a recording opens nothing in the Browser Mock.

## The frontend module

A plugin that presents bespoke pages instead of a document exports the two
symbols its declaration names. The SDK in
`src/formats/frontend/completePlugin.ts` supplies the constructors;
registration attaches the declaration, so authors never repeat an identity or
Function roster:

```tsx
import { defineCompleteFrontend, renderCompleteFile } from "./completePlugin";

export const myFrontend = /* @__PURE__ */ defineCompleteFrontend({
  file: {
    view: {
      kind: "source",
      render: ({ source }) => <p>{source.sourceName} · {source.sourceRevision}</p>,
    },
  },
});

// The declaration names this export as `frontendCapabilities`.
export const myCapabilities = {
  open: {
    decode: decodeMyBoundedOpenSummary,
    resultSchemaVersion: "prisena-my-plugin-open-result-v1",
    render: input => renderCompleteFile(myFrontend, input),
    renderLoading: MyOpenProgress,
  },
};
```

The decoder and progress renderer are plugin-owned, not SDK functions; the
decoder validates the bounded private Open response and produces the common
Session, source and Revision summary. `parquet.ts` and `parquetCapabilities.tsx`
are the worked example of a frontend module with all five capabilities;
`tests/sourceOnlyPlugin.ts` builds a minimum-Open plugin (a `source` view, a
private File page and private state, with Query optional) from the same
constructors under synthetic identities. A plugin that needs no bespoke pages
omits the module entirely and becomes a [document plugin](#document-plugins),
as `csv` does.

The generated registration calls
`definePlugin(pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE), frontend, contributions)`
from `pluginCapabilities.ts`. `pluginDeclaration` removes Query or Generate
from the declared capabilities and Functions when the build compiles them out;
`definePlugin` checks the definition against the contributions, and the
registry checks the contributions and Functions against the declaration
before the Workbench mounts the module.

The `@__PURE__` annotation belongs on side-effect-free frontend and Query
constructors. Omitting it can retain an unselected module through a barrel
export; the selected-bundle gate tests actual removal. Do not annotate
effectful code as pure.

Static UI copy belongs in typed i18n catalogs. A plugin-only catalog may live
at `src/i18n/plugins/<plugin-id>.ts`; its producer imports it directly, and the
import and selected-bundle gates reject foreign ownership or inclusion when
unselected. Use the existing formatters for counts and durations and leave
source values verbatim.

### Optional behavior and private types

`defineCompleteFrontend<SessionState, FileState>` associates create/transition
hooks with their own state types. The Workbench owns the slots, scope validity
and release; the internal registration adapter performs the single state type
erasure without copying slot contents or creating another store.

A `source` view receives a bounded source summary, route and navigation. A
plugin that presents format-native metadata may choose its format's metadata
view and bounded File presentation input. Neither view receives Workspace
state or dispatch, or native invocation authority.

| Contribution | What the plugin implements |
| --- | --- |
| `sessionState`, `fileState` | Optional typed state and transitions; no placeholder state is required |
| `file` | Source/metadata view, optional private route admission and navigation |
| `metadata` | Metadata projection and any scoped structural reads, Quick Look or physical detail actually needed |
| `preview` | Route applicability and one already-bound `readRows` operation |
| `query` | SQL defaults and completion for its own Session |
| Data Preview capability | Its window presentation and loading renderer; rows arrive as a decoded Arrow table |
| Query capability | Nothing: the shared executor runs it and the Workbench presents every Run |
| Generate capability | Options, validation and presentation over shared create-only publication |

A plugin without metadata or Preview implements no empty evidence arrays,
empty loaders or unrelated actions; framework defaults express absence. The
Host keeps the real capability, source and epoch checks.

Every Run is one shared `QueryRun`. The shared decoder rejects a frame for
another Job, SQL statement or source Revision, and the Workbench admits a Run
only for the Session's frozen producer when that producer declares Query. The
Summary, Plans, Arrow and Results pages, the Run Result Tool (the one
virtualized `ArrowGrid`), Evidence and Outline present it; a Run offers Plans
and Arrow only when it retained them. Run presentation stays available after
Worker or Session loss and acquires no live Session lease.
`definePluginCapabilities` checks literal capability sets during authoring and
rejects a `query` contribution; the declaration stays authoritative after
build-time pruning, and a missing capability stays visible and explained
without a native call.

`tests/plugin-sdk.typecheck.ts` is the compiler contract: wrong Session/File
transitions, a private Query/Run contribution, a declared capability without
its contribution, undeclared capabilities, a handwritten identity roster and
global Workspace access fail TypeScript. Runtime negative tests remain necessary too.

## Identity

One identity guards a build: the contract crate's `BUILD_ID`, exchanged with
the protocol version, plugin and operation catalog in `--describe` and the
startup Hello ([Building Prisena](BUILD.md)). There is no declaration
fingerprint, no per-plugin wire profile digest and no build receipt. Private
payloads carry the `schemaVersion` strings their producer writes and its
decoder checks; change them, and the decoder, when a payload's meaning
changes. No independently distributed version range is promised.

## Checks

```sh
bun run format-plugins:check
bun run typecheck
bun run plugin-imports:check
bun run frontend-selection:check
bun run default-worker:check
```

together with the unit tests of the crates and frontend modules a plugin
touches (`tests/format-plugins-generator.test.ts` covers the declaration
rules; `tests/inspection-document.test.tsx` covers the document decoder,
renderer, navigation and Session I/O against the recorded fixtures). Nothing automated executes a plugin's private requests against a built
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

The declaration schema, the Worker adapter trait and the constructors and
types in `completePlugin.ts` are the documented same-build surface.
`completePluginAdapter.ts` is internal Workbench mounting; plugins cannot
import it. `tests/completePluginTestAdapter.ts` and `tests/sourceOnlyPlugin.ts`
are synthetic fixture support and never ship. Dynamic installation,
third-party plugins, new Tool identities and a global scheduler are outside
this guide.

## Diagnose authoring failures

| Failure | Action |
| --- | --- |
| `format-plugins:check` reports stale outputs | Run `format-plugins:write` and review the complete generated diff |
| `format-plugins` names a declaration rule | Fix the declaration; the message names the plugin and field |
| `--describe` fails with `manifestMismatch` | The adapter's contribution disagrees with its declaration (format, target or Functions) |
| A plugin entry is `repairRequired` at startup | Read the `prisena format worker:` log line; rebuild after changing the Worker |
| Default frontend appears in an Open-only bundle | Check private-import violations and side-effect-free constructor annotations; rerun the selected-bundle gate |
| Worker Retry succeeds but File remains lost | Explicitly Reopen the File; Retry changes the Worker epoch and does not replay work or rebind old Sessions |
