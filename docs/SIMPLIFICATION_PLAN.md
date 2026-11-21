# Architecture simplification plan

Owner decision: 2026-09-26. Governing record: [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md).
This page is the execution plan and the status ledger. Each phase updates its
status row when it lands. Phases are ordered so that the tree builds and its
unit suites pass at every phase boundary.

Safety: the pre-simplification tree is preserved on the Git branch
`archive/v1-formats-20260926`. Nothing in this plan is a release claim.

Delivery: each stage lands as its own pull request and is merged before the
next one starts (owner instruction, 2026-09-27). P0–P5a merged as
[prisena/prisena#512](https://github.com/prisena/prisena/pull/512); P5b-1 merged as
[prisena/prisena#513](https://github.com/prisena/prisena/pull/513); P5b-2 merged as
[prisena/prisena#514](https://github.com/prisena/prisena/pull/514); P6 merged as
[prisena/prisena#515](https://github.com/prisena/prisena/pull/515); P7 merged as
[prisena/prisena#516](https://github.com/prisena/prisena/pull/516); P8 is the final
stage.

## Decisions this plan executes

| # | Decision | Owner answer |
| --- | --- | --- |
| 1 | Generic renderer first; custom views only when a format earns them | Accepted |
| 2 | Remove all V1 development-format integrations; no legacy kept; future formats follow the generalized plugin path | Accepted |
| 3 | Arrow IPC for tabular results to the frontend | Accepted |
| 4 | Generalize the existing V2 path on the existing host/worker runtime, not a new runtime | Accepted |
| 5 | Remove receipts, staging, inventory hashing and the three contract identities; keep a build-identity Hello and epoch fencing | Accepted ("remove all") |
| 6 | One Worker binary with all selected plugins; one process per plugin at runtime | Recommended with 5; assumed accepted |

## Target architecture

```text
plugins/formats/<id>/plugin.json      identity, formatId, targetKind, capabilities, entries
crates/prisena-default-worker/src/<id>_adapter.rs   Rust plugin: recognize / open / project / table_provider / read_rows / writer
src/formats/frontend/<id>.ts[x]       optional frontend: custom blocks, SQL defaults
```

- **Host** (`prisena-core`, `src-tauri`): engine-free. Finds
  `prisena-default-worker` beside its own executable, spawns one process per
  plugin with `--plugin <id>`, exchanges build identity + protocol version +
  plugin id + operation catalog in Hello, keeps epochs and fencing.
- **Worker runtime**: owns DataFusion `SessionContext`, read-only SQL guard,
  bounds, cancellation, Arrow IPC encoding, Inspection Document envelope.
- **Plugin adapter**: parsing, evidence, `TableProvider`, live reads, writer.
- **Frontend**: Workbench knows Session, Tab, Run, Document and Arrow table.
  One Document renderer, one Arrow grid, one Run presentation. No format names
  outside `src/formats/frontend/<id>*` and `src/components/<id>/`.
- **Types**: Rust `serde` + `schemars` structs generate TypeScript types and
  validators. Browser Mock replays recorded Worker responses.
- **Build**: `bun run dev` = Tauri CLI dev; `bun run build` = Tauri CLI build
  with the Worker as a sidecar. Selection = `build-configs/<name>.json` →
  Cargo features + Vite defines. No receipts.

## Phases

| Phase | Scope | Status |
| --- | --- | --- |
| P0 | ADR-0155, this plan, archive branch, working branch | done 2026-09-26 |
| P1 | Remove V1 development formats (frontend, Rust, fixtures, manifests, scripts) | done 2026-09-27. Rust: crates 159k → 83k lines, lockfile 844 → 664 packages, all Rust gates green, real Worker start + Hello passed. Frontend: `src/` 133.6k → 77.4k lines, `tests/` 66k → 40k lines (138 files), typecheck/build/import-boundary/marks/selection gates green, Browser Mock smoke (Open, drill-down, Preview, Introspect, Query + Plans + Arrow, Explorer, Generate, Connections) passed with no console errors |
| P2 | Replace receipts/staging/admission with build-identity Hello; one Worker binary; Tauri CLI dev/build | done 2026-09-27. `prisena-format-plugin-build` deleted (7.6k lines); host admission/secure_fs deleted, `description.rs` (`--describe`) + rewritten supervision/availability; Hello V2 carries buildId/protocolVersion/pluginId/operationCatalog; Worker `--plugin <id>`; `bun run dev` = Worker build + `tauri dev`, `bun run app:build` = Tauri bundle with the Worker sidecar; native smokes: `--describe` (build 82790df3d31bb168), `tauri dev` described the Worker, stale-binary refusal proven with a real stale binary, bundled `Prisena.app` (159.9 MiB, host + Worker in Contents/MacOS) described the Worker. `crates/` now 72.6k lines |
| P3 | Generalize the plugin path: manifest-driven `formatId`/`targetKind`, remove Parquet hard-coding, drop the three identities, simplify generated registration | done 2026-09-27. `plugin.json` v3 (`formatId`, `targetKind`, `targetShape`, `recognition`, capabilities → Function rules) is the only declaration; one Bun generator `scripts/format-plugins.ts` replaced the Rust assets binary, `plugin_source.rs`, `plugins/contracts/*`, `wire-contract.json` and the three `.mjs` identity scripts; `InspectionTargetKindV1` is a string newtype; recognition rules come from the manifest via `--describe`; the frontend registers by manifest facts (`manifests.generated.ts`). Sizes: contract 4.6k, host 6.5k, worker 7.9k, `src/types.ts` 1.7k (from 4.1k), `src/formats/frontend` 8.9k (from 18.8k), crates total 68.4k. Extension proof (disposable `csv-probe` plugin, Open-only, new format id and target kind): manifest + adapter + one `Cargo.toml` feature line → generation, type-check, `cargo build`/`clippy` and `--describe` all passed; hand-written shared edits = 1. The proof found one defect, fixed the same day: the generator accepted a camelCase `formatId` that the Rust catalog rejects; the generator now enforces the Rust rule |
| P4 | Shared Query: `table_provider()` on the plugin trait, runtime executes, Arrow IPC results, one grid and one Run presentation | done 2026-09-27. `DefaultFormatAdapter::table_provider` returns a `QueryTable` (provider + revision guard); the shared executor in `query_engine.rs` owns the `SessionContext`, read-only guard, frozen settings, row/byte bounds, cancellation and framing; `prisena-query` returns bounded `RecordBatch`es (no stringified rows); result frame = `[u32 header length][JSON header][Arrow IPC]` (`prisena-query-run-result-v2`, Preview `prisena-preview-rows-v2`); new raw-bytes Tauri command `fetch_format_job_result_payload`; frontend `apache-arrow` 21.2.0, `tabularPayload.ts`, virtualized `ArrowGrid`, one shared Run presentation, `definePluginQuery` and all private Run types deleted; test controls behind `query-test-controls` + `testControls` selection flag; Browser Mock replays 7 recorded frames from `test-data/mock/`. Gates green (425 Rust tests, 1374 Bun tests); end-to-end test opens `prisena-demo.parquet` through the Host API and asserts 5 Arrow rows. Not yet done: a WKWebView click-through of Query/Preview (needs the owner; no UI automation here) |
| P5 | Inspection Document + generic renderer; CSV re-added as the first generic-path plugin with zero shared edits | P5a done 2026-09-27: `prisena-model::document` (outline, pages, blocks keyValues/table/tree/code/badges/warnings/rows/custom, typed values, explicit bounds), generic Open envelope `prisena-open-document-v1` and page projection, `document_support.rs`, one `DocumentRenderer` with a custom-block registry, Workbench dispatch for producers without a frontend module; CSV plugin (`plugins/formats/csv`, `csv_adapter.rs`, features `plugin-csv`) with Open/Schema/Sample rows/Preview/Query selected by `build-configs/csv-development.json`; recorded mock fixtures under `test-data/mock/documents/csv`; CSV-specific edits outside the plugin: the feature line, two i18n keys, one icon binding (`target.csv-file`; `target.csv` stays tombstoned) with its colour token in `src/styles/tokens.css`, the build config and docs; none in Workbench, shared types, API layer, Host or Tauri. Gates green (440 Rust, 1415 Bun tests); Browser Mock smoke with the CSV configuration: Overview, Schema, Sample rows (Arrow grid), Query Run all rendered with no console errors. P5b runs as two stages: P5b-1 removed the non-shipping `parquet-basic`/`parquet-verifier`/`parquet-auditor` plugins (superseded by CSV and the probe procedure) on 2026-09-27: 21 files and 2.7k lines deleted, net −2.9k, `format-parquet` folded into `plugin-parquet`, `build-configs/parquet-development.json` carries `testControls`, retained multi-provider/default/hold-fail behaviors tested with synthetic plugins; gates green (440 Rust, 1407 Bun tests), P5b-2 done 2026-09-27: the `parquet` adapter publishes one Document plus deferred pages (`parquet_document.rs`: Overview with Quick Look/facts/preview rows, Schema tree with field pages, Row Groups → Row Group → Column Chunk → Page → Page detail as an explicit live read, lazy outline); the Document model gained links, page descriptors, outline continuations, tool slots and rows annotations; the Parquet frontend is 269 lines (SQL defaults + the Quick Look custom block); `src/components/parquet` deleted, `src/formats/frontend` 8.6k → 4.3k, `src/types.ts` 1.9k → 1.4k, `src/workbench` 8.5k → 6.3k, tests 42.5k → 34k; eight Host-API end-to-end tests walk the Document to Page detail and preview rows; gates green (445 Rust, 1199 Bun tests); Browser Mock walk and the orchestrator's own clean-load check passed with no console errors. Presentation simplifications accepted under Decision 1: Page detail is its own linked page, the stored payload is a hexdump block, the byte viewer's decimal/binary readouts and the Quick Look hover-to-outline highlight are gone, outline icons are generic |
| P6 | Generated TypeScript types from Rust; delete hand-written decoders, `wire-contract.json`, fixture code; recorded Browser Mock | done 2026-09-28: `crates/prisena-schemas` exports 67 roots (43 outputs, 24 inputs) to `schemas/*.schema.json`; `scripts/generate-types.ts` renders `src/generated/wire/{types,validators}.ts` (ajv 8 standalone, strict, no runtime compilation); `bun run wire:write|check`; Tauri payload types moved to `prisena-core/src/host_api.rs`, Query header/plan evidence to `prisena-model/src/query_result.rs`; `decode.ts` 1592 → 291 lines, `types.ts` 1363 → 960, `documentModel.ts` 660 → 415; recordings served only by a dev-server Vite plugin under `/__prisena-mock/` and `scripts/check-dist-assets.ts` proves `dist` carries none; bounds that JSON Schema cannot express (UTF-8 bytes, nested totals, cross-references, request echoes) stay explicit. Gates green (452 Rust, 1210 Bun tests); Browser Mock walk passed. Cost: +23 KB gzip in the main chunk for the validators |
| P7 | Transport: Tauri Channels for progress/streams, raw responses for Arrow bytes; remove polling | done 2026-09-28: the three dispatch commands take a `tauri::ipc::Channel<FormatJobEvent>` (`submitted`/`progress`/`completed`/`failed`/`canceled`); a Host-owned watch (`src-tauri/src/job_events.rs`, one task per Worker connection epoch, batched `PollJobs` per Window) pushes events and answers credential requests; the frontend interval and `poll_format_job`/`lookup_format_submission`/`fetch_format_job_result_payload` are gone; `fetch_format_job_result` and `project_retained_format_evidence` return one framed raw response `[u32 envelope length][JSON envelope][payload]` (envelope ≤ 1 MiB, payload ≤ 64 MiB), requests carry `privatePayload` as nested JSON, so no JSON-in-JSON remains; 12 uncalled commands deleted (64 → 49). Gates green (462 Rust, 1215 Bun tests); Browser Mock walk passed. Found for P8: nothing retires Host submissions, so a connection refuses dispatches after 4,096 unretired submissions in one epoch (pre-existing) |
| P8 | Governance: consolidate docs, trim AGENTS.md, ADR policy, reshape tests toward contracts | done 2026-09-28 (first pass 2026-09-27: AGENTS.md rewrite, README/CONTRIBUTING/SECURITY/CONTEXT/CHANGELOG/ARCHITECTURE/PRODUCT_MAP refresh, 18 planning documents archived). Final pass: Host submissions are retired contiguously per Window by the Job watch and by acknowledge/discard, an unclaimed result settles once the Worker's `unclaimed_result_seconds` have passed, so a long session never hits the 4,096 ceiling (pre-existing bug; four tests); one fact-checked `docs/PLUGINS.md` (772 lines, 36 corrections against the code) replaces the five plugin guides, archived under `docs/research/` with 130 links repointed; `DESIGN_DECISION.md` lists ADR-0155 and the superseded/retired records; `docs/agents/domain.md` states when a decision record is written; 33 semantic marks without a consumer removed and tombstoned (69 remain, storage namespace empty) with 19 dead CSS tokens; dead core `Workbench` methods and unsettable presentation fields removed; `tests/` 34.7k → 30.1k lines (13% below the P7 tree; the 15% target was not forced because the remaining suites are unique behavior coverage). Gates green (463 Rust, 1158 Bun tests) |

Verification at every boundary (from the repository root):

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run typecheck && bun test tests && bun run build
bun run format-plugins:check && bun run plugin-imports:check && bun run marks:check
```

plus the native smoke described in each phase.

## P1: remove V1 development formats

Goal: the tree contains Parquet (four V2 plugins) and nothing of ORC, Avro,
CSV-V1, Paimon, Iceberg, Delta or Hudi, except the `prisena-csv` and
`prisena-capture` crates kept for P5.

Two parallel work packages with disjoint ownership.

### P1-FE (frontend and tests)

Owns: `src/**` (may minimally hand-edit generated `*.generated.ts` and
`src/buildSelection.ts` so type-checking passes; P1-RS regenerates them last),
`tests/**`, `design/icon-system/**` (run `bun run marks:write`).
Must not touch: Rust, `plugins/`, `build-configs/`, `scripts/`, `docs/`,
`package.json`, Cargo files, `src-tauri/**`.

Delete:
- `src/formats/frontend/{orc,avro,csv,paimon,iceberg,delta,hudi}*`, the legacy
  module machinery (`LegacyFormatFrontendModule`, `legacySessionIO.ts`, named
  legacy adapters, the `legacyDefault` fallback in `registry.ts`) and the
  generator contributions `src/formats/generator/{avro,csv,paimon,iceberg,delta}*`.
- `src/components/{orc,avro,csv,paimon,iceberg,delta,hudi}/`.
- `src/api/{paimon,iceberg,hudi,delta}Decode.ts`, their `*BrowserFixtures.ts`,
  V1 entries in `formatBrowserFixtures.ts`, `browserFixtures.ts`,
  `browserOpenRequests.ts`, `mockData.ts`; Paimon-only parts of Quick Look.
- `src/workbench/{paimon*,iceberg*,hudi*}.ts` and the matching
  `InspectionSessionState` slots.
- Unions in `src/types.ts`: `TargetKind` becomes `"parquetFile"` only for now
  (P3 makes it manifest-driven), `FileOverview`, `FileRoute`,
  `RunTargetBinding`, `InspectorData` and every V1 DTO.
- Branches in `workspaceReducer.ts`, `useInspectionSessionIO.ts`,
  `inspectionRoute.ts`, `previewScope.ts`, `queryDraft*.ts`, `App.tsx`,
  `SessionRoute.tsx`, `PaneNavigation.tsx`, Command Center, active Tab Tools,
  Workspace Explorer, revision rows, target-kind icons.
- i18n keys in `src/i18n/en.ts` used only by removed code.
- Tests named after or exercising removed formats; trim shared tests.

Keep: everything the four Parquet plugins, Query, Generate (Parquet writer),
Workspace/Explorer, Connections, Settings, credential vault and Editor Windows
use. Keep `bun run typecheck`, `bun test tests`, `bun run build`,
`bun run plugin-imports:check`, `bun run frontend-selection:check` and
`bun run marks:check` green.

### P1-RS (Rust, manifests, fixtures, scripts)

Owns: `crates/**`, `src-tauri/**`, root `Cargo.toml`/`Cargo.lock`,
`plugins/**`, `build-configs/**`, `third_party/**`, `test-data/**`, `tools/**`,
`scripts/**`, `vite.config.ts`, `package.json` scripts only if a script must go.
Must not touch: `src/**` except by running `bun run format-plugins:write` as the
last step, `tests/**`, `docs/**`.

Delete:
- Crates `prisena-orc`, `prisena-avro`, `prisena-paimon`, `prisena-iceberg`,
  `prisena-delta`, `prisena-hudi`; `third_party/arrow-avro`,
  `third_party/hudi-rs`; workspace dependencies `orc-rust`, `arrow-avro`,
  `iceberg*`, `deltalake`, `hudi-*`, `paimon*`, `opendal` (if unused);
  workspace `exclude` entries; `rust-toolchain` note stays.
- In `prisena-default-worker`: the seven adapters, their `*_source.rs`,
  `hudi_local.rs`, all `format-*` features except `format-parquet`, `all-formats`,
  `generate-*` except `generate-parquet`; `catalog.rs` `FormatId` and
  `MAX_ADAPTERS`; `lib.rs` cfg lists and adapter vector; `remote_store.rs`
  only if unused by Parquet.
- In `prisena-generator`: all writers except Parquet and their features.
- In `prisena-format-plugin-contract`: `InspectionTargetKindV1` variants except
  `ParquetFile` (P3 replaces the enum by a string), non-Parquet entries of
  `managed_function_catalog_v1`, `managed_private_uses`,
  `managed_frontend_contracts_v1`/`frontend_contract` and their `include_bytes!`.
- In `prisena-model`, `prisena-capture`: types used only by removed formats.
- Exhaustive matches in `prisena-core/src/host.rs`,
  `prisena-format-plugin-host/src/{admission,availability,recognition}.rs`,
  `prisena-format-plugin-build/src/recognizers.rs` (keep the build crate
  compiling with minimal edits; P2 deletes it), `src-tauri/src/*.rs`.
- `plugins/formats/{orc,avro,csv,paimon,iceberg,delta,hudi}/`;
  `build-configs/paimon-inspect-only.json`; V1 handling in
  `scripts/check-selected-frontend-bundle.ts`, `scripts/check-default-worker.sh`
  (rewrite for the remaining features), `scripts/ci/*.mjs`, `vite.config.ts`
  defines for removed formats.
- `test-data/{delta,hudi,iceberg,paimon,paimon-demo}`,
  `test-data/materialize-table-fixtures.sh`, `test-data/default-worker`
  ORC/Hudi fixtures, `tools/paimon-fixtures`; update `test-data/README.md`.

Then: run `cargo check --workspace` once without `--locked` to prune
`Cargo.lock`, then `bun run format-plugins:write`, then the full Rust and
generated-file checks above.

### P1 native smoke

`bun run prisena:prepare` still exists in P1 and performs a real Worker start
and Hello; it must pass for the default configuration.

Result 2026-09-26 (P1-RS): passed for `build-configs/default.json` after the
frontend tree stopped changing (two earlier attempts failed only on the
source-stability guard while P1-FE was editing `src/`). One `plugin-parquet`
package, two real startup admissions (Worker start, Hello, both lanes,
shutdown) in 2.9 s and 0.8 s. Git-ignored artifacts that could not be recovered
from history (`test-data/paimon-demo`, materialized Hudi/Iceberg tables, the
retired `generator-runtime`/`orc-generator` helper resources, 280 MB) were moved
to `.scratch/p1-removed-untracked/` instead of being deleted.

## P2: build identity instead of receipts; one Worker binary; Tauri CLI

- Contract crate `build.rs`: deterministic `PRISENA_BUILD_ID` from the crate's
  sources and proto; `pub const BUILD_ID`.
- Worker: `--plugin <id>` argv selection among compiled factories; remove the
  `PRISENA_PLUGIN_ID` cfg mechanism, `--print-package-declaration`, the
  topology check; Hello sends build id, protocol version, plugin id and the
  `OperationCatalogV1`.
- Host: locate the Worker beside `current_exe()`; capability directory built
  from the compiled selection plus Hello catalogs; remove `inventory.json`,
  manifests, on-disk catalogs, hashing, `secure_fs`, the 30 s deadline; keep the
  availability state machine, lazy start, Retry, epochs and fencing.
- Delete `crates/prisena-format-plugin-build`, `.scratch/format-build` usage,
  `prisena:*` scripts, `run-dev.sh` orchestration, `docs/APPLICATION_BUILD_PLAN.md`
  (replace with a short build section in the plugin guide).
- Add `@tauri-apps/cli`; `tauri.conf.json` `beforeDevCommand`/`beforeBuildCommand`
  run `scripts/build-worker.ts --config <path>` (Cargo features from the
  selection; sidecar staging for `build`); `bundle.externalBin`.
- Native smoke: `bun run dev` launches, a Worker spawns lazily on first Open,
  Hello passes, a mismatched build id is refused with a readable error.

## P3: generalize the plugin path

- `plugin.json`: `formatId`, `targetKind` and recognition rules are declaration
  facts; no Rust enum, generator constant, TypeScript literal type or Vite check
  enumerates formats. Remove the Parquet checks in `plugin_source.rs`, the
  assets generator, `default-worker/src/lib.rs`, `pluginCapabilities.ts`,
  `completePluginAdapter.ts`, `vite.config.ts`.
- Replace the three identities with the build id; delete `wire-contract.json`
  binding, `plugins/contracts/*`, `plugin-sdk-contract.mjs`,
  `plugin-wire-contracts.mjs`, `frontendProfile` fields.
- Replace the Rust assets generator with a small Bun script that renders the
  frontend registration and the Rust factory file from `plugin.json`.
- Frontend registration keyed by `pluginId`; `TargetKind` is a string.

## P4: shared Query

- `FormatPlugin::table_provider(session) -> Arc<dyn TableProvider>`; the
  runtime owns `SessionContext`, guard, bounds, cancellation.
- Results as Arrow IPC; `prisena-query` returns batches and plan evidence; no
  stringified rows.
- Frontend: `apache-arrow`, one virtualized grid, one Run presentation
  (summary, plans, results, Arrow account); remove `definePluginQuery<Result>`
  private result types.

## P5: Inspection Document and CSV proof

- Document model in Rust (`prisena-model`) with block kinds; Worker envelope;
  one renderer in the Workbench; Parquet publishes its pages as Documents,
  custom block renderers only where the Account Grid cannot express the view.
- CSV plugin: adapter over `prisena-csv` + `prisena-capture`, `plugin.json`,
  no frontend file required for Open + Query. The gate is zero hand-written
  shared edits.

## P6: generated types and recorded mocks

- `schemars` schemas from Rust → TypeScript types and validators; delete
  `src/api/decode.ts` mirrors and remaining fixture code; Browser Mock replays
  recorded responses under `test-data/mock/`.

## P7: transport

- Tauri `Channel` for Job progress and streamed results; raw `ipc::Response`
  for Arrow bytes; remove `poll_format_job` and the 150 ms loop; remove the
  13 uncalled commands.

## P8: governance

- One plugin guide replaces `FORMAT_PLUGIN_{COMPOSITION,SDK,FRONTEND_INTERFACE,NATIVE_INTERFACE,STARTUP}.md`;
  archived planning inputs move to `docs/research/`; `AGENTS.md` trimmed to
  current rules; acceptance binds to commits; shell-DOM tests shrink toward
  contract tests.

## Follow-up fixes after the phases

- 2026-09-28, icons: the Document migration (P5b-2) carried no icon
  information and P8 tombstoned the marks it orphaned, so pages showed numbers
  without glyphs. Fixed by adding `icon`, `mark`, `detail` and
  `layout: metrics` slots to the Document model (Rust, regenerated wire types),
  restoring the 33 marks with identical meaning (the never-reuse rule is not
  weakened; this reverses a removal), and giving the Parquet and CSV Documents
  the pre-migration icon grammar (metric strip, card icons, repetition and
  type-family marks, page-kind marks, outline and breadcrumb icons). Lesson:
  inventory a bespoke view's icons, tones and badges before replacing it with a
  generic model, and never tombstone marks a migration temporarily orphaned.

- 2026-09-28, compressed lengths and P8 leftovers (PR #520): the Compressed
  metric tile reads "of {uncompressed} uncompressed · {ratio}×" again and the
  Column Chunks table has an Uncompressed column; `pluginDefaults` is a map
  keyed by format id, so the Host names no format; dead production code and
  the untested `ambiguousProvider` branch are closed; live reads while a
  Query runs are disabled with an explanation instead of failing silently.
  Left open: replaying a recorded Generate job in the Browser Mock needs a
  decision about how the mock Generator should behave.
- 2026-09-28, Schema page redesign: a `treeTable` Document block (hierarchy,
  sort with contiguous subtrees, filter, keyboard, frozen first column) and a
  `list` value; the Parquet Schema page is a column catalog stating, per
  column, types with marks, repetition, field id, def/rep levels, ordinal,
  codec (`mixed` when Row Groups disagree), encodings, compressed/uncompressed/
  ratio, values, nulls (absent unless every chunk reports), Row Groups and
  index coverage, all folded once per Session from the retained footer
  metadata; field pages carry a Declaration card, a Storage summary and a
  paged Storage-across-Row-Groups table linking to each Column Chunk; CSV's
  Schema uses the same table.
- 2026-09-28, the remaining icons: an inventory of every mark, glyph and
  tone-coloured indicator the pre-migration Parquet pages and Workbench
  surfaces drew found drawings the first icon fix left out. Restored: the
  sort-direction and null-placement marks (a typed `sortOrder` value), the
  compression-ratio band (a typed `compressionRatio` value and detail part),
  crumbs that name their level's icon (`{label, icon}`), a physical Page's
  kind on its subject bar (page `tags`), a `rows` window's scope trail and
  its annotation headers' level icons and tones, the one-column Data Type
  fact in the Preview rail, icons on Read and Retry, and the subdued unnamed
  codec or encoding tag. Left for an owner decision: presentation the
  inventory found that is not an icon — lead/trace rank emphasis, share and
  basis bars, the index/Bloom coverage bar and the positive "Loaded" tag,
  table column tones, the physical/logical type tag shape, the tinted hex
  payload sections and the byte viewer, the Physical value provenance chain,
  the Open progress's Row Groups reading, the "Row Groups in window" rail
  links, the Preview's "unavailable" tile and the Outline ↔ Quick Look hover
  ring. The Column Chunks table's physical → logical `flow` arrow stays
  retired: the table states the two types in separate typed columns, as the
  Schema catalog does, so each sorts and filters on its own.
- 2026-09-28, the presentation regressions: the owner asked for every
  regression that inventory found to be fixed, including the simplifications
  P5b-2 had accepted under Decision 1 (the hexdump in place of the byte
  viewer, the lost hover-to-outline highlight). The Document model gained
  presentation vocabulary, all typed and bounded, none of it format-specific:
  key-value `rank`; `of` on numbers and bytes; `coverage`, `status`, `code`,
  `hex` and `type` values; `list` joints; card `tone` and `provenance`;
  column `tone`; a warnings `scope` (the page's boundary); page `kind` and
  `actions`; a `bytes` block with tinted ranges; a `flow` key-values layout;
  rows-annotation `targets` and a rows header's `unavailable`. The renderer
  restores what each drew before; a custom renderer shares the Tab's page
  `pointer` with the Outline; `plugin.json` may declare an Open `progress`
  unit. The Column Chunks table's physical → logical `flow` pair is back (the
  owner's request reverses the retirement recorded above); the type columns
  of the Schema catalog stay separate. Not restored: the Generation progress
  card's plugin spinner, since the page's flow rail already spins on the
  current step. Lesson: the grammar a bespoke view drew is part of its
  contract; a generic model needs typed slots for ranks, shares, tones and
  pictures before it replaces one, or the replacement is a regression.

## Out of scope

Signing, notarization, remote release, x86_64 native acceptance, third-party
plugin distribution, hostile-code sandboxing.

## Earlier README archive scope

ORC, Avro, CSV,
Paimon, Iceberg, Delta Lake and Hudi were removed from the tree under
[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md);
their source is preserved on the Git branch `archive/v1-formats-20260926`. CSV, ORC, Avro OCF, Delta Lake and Iceberg have since returned as explicit development plugins
through the generic Inspection Document path, with no frontend modules of
their own. They are not part of the default product.
