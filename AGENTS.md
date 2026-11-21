# Prisena Agent Guide

This file applies to the standalone repository rooted at this directory and is
the complete project-specific guide. The repository lives directly under the
owner's `~/Source` directory and does not inherit instructions from an enclosing
source repository.

## Current direction

[ADR-0293](docs/decisions/0293-maintain-local-filesystem-on-main.md) keeps
`main` on native local filesystem sources until a remote stage lands.
`remote-storage-development` is the archive of the paused remote storage
implementation; do not merge it back.
The shared settings document retains saved Connection data for branch compatibility.

Remote storage restarts on `main` under three owner decisions of 2026-11-19.
See the [Storage Access Layer](docs/ARCHITECTURE.md#storage-access-layer)
for implementation status.
[ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md)
targets unmodified HDFS clusters and follows their authentication and
protection. [ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
reads remote sources through one Storage Access Layer in the Host; a Format
Worker gets a per-Job Range Channel and no remote credential.
[ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
bounds remote reads by operation envelopes and process limits. Before any
remote storage work, read the
[restart plan](docs/research/remote-storage-restart-plan-20261119.md). Restore
modules from commit `71f2d41a1`. Do not revive the Reader role, the funding
ledgers, the patched transport crates or the controlled DataNode route.

[ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
(2026-09-26) replaced the multi-format V1/V2 plugin split, receipts, staging and
per-plugin packages with one format-generic plugin path, a single Worker
binary and build-identity admission. P0–P8 are complete; the historical
execution and verification ledger is `docs/SIMPLIFICATION_PLAN.md`. Read
`docs/PLUGINS.md` and `docs/BUILD.md` for current plugin, Query, Document and
build contracts; consult the ledger when reviewing that migration.

For format extension tooling, development diagnostics and the table memory pilot, read the [stage plan](docs/FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md).

## Repository scope

- This directory is an independent Git repository under `~/Source`. Run Git
  commands from this repository root; verify it with `git rev-parse
  --show-toplevel` before a commit. Keep changes inside this repository unless
  the user names another source tree. Do not commit or push unless asked.
- The Cargo workspace root is the repository root. Shell-free leaf crates:
  `prisena-model` (pure contracts), `prisena-json` (bounded JSON preflight),
  `prisena-parquet` (Parquet evidence/readers),
  `prisena-parquet-admission` (shared bounded Page-header protocol and
  table-metadata footer preflight and optional checked memory/range readers),
  `prisena-parquet-footer-document` (a held data file's footer pages for the
  table plugins, ADR-0233),
  `prisena-query` (DataFusion execution), `prisena-generator` (TPC-H rows and
  the Parquet writer), `prisena-orc` (bounded ORC metadata/checked rows),
  `prisena-ocf` (shared bounded OCF framing/schema and optional checked records),
  `prisena-avro` (Avro compatibility surface and fixture generator),
  `prisena-iceberg` (bounded selected-JSON metadata declarations),
  `prisena-hudi` (bounded properties/timeline/COW declarations; no source/row authority),
  `prisena-duckdb` (descriptor-owned local native storage reader),
  `prisena-delta` (bounded JSON and optional checkpoint metadata replay),
  `prisena-paimon` (bounded JSON/OCF metadata protocols and file reconciliation), and
  `prisena-capture`/`prisena-csv` (bounded capture and
  CSV reading for the development `csv` plugin).
  `prisena-format-plugin-contract`/`-host`/`-worker-runtime` own the plugin
  contract, native admission and Worker runtime. `prisena-default-worker`
  compiles every selected plugin into one binary. `spikes/` stays outside the
  workspace.
- **Format plugins (ADR-0155, ADR-0153):** read `docs/PLUGINS.md`,
  the plugin contract guide, before changing plugin composition, Worker ownership,
  Inspection Document presentation, or Run presentation. Every plugin is
  presented through its
  Inspection Document. Nine `plugins/formats/<id>/plugin.json` documents
  (schema `prisena-format-plugin-source-v12`) exist: `parquet`, the default
  product, whose frontend module adds only its Quick Look block renderer and
  SQL defaults; `csv`, a development-only plugin with no frontend module
  (`build-configs/csv-development.json`); `orc`, a local read-only
  development plugin (`build-configs/orc-development.json`); `avro` is the
  corresponding local read-only OCF plugin (`build-configs/avro-development.json`);
  `delta` and `iceberg` provide finite ordinary local read-only inspection,
  Document Rows, Preview/SQL and held Parquet footer declarations through
  `build-configs/delta-development.json` / `iceberg-development.json`. Their
  scoped native workflow is verified at f985; the 122-command feature matrix
  passes by explicit source composition. Final review/publication remains
  tracked in the table plan. Read that plan and the plugin guide before
  changing activation, funding or supported source/profile boundaries.
  `paimon` provides bounded local inspection and finite logical Preview/Query
  (`build-configs/paimon-development.json`). Read `docs/PAIMON_PLUGIN_PLAN.md`
  for supported profiles and source-bound Rust, confined and native status.
  `hudi` selects bounded local Open, COW/MOR Preview and read-only Query
  (`build-configs/hudi-development.json`); implemented subsets and separate
  native qualification are recorded in `docs/HUDI_PLUGIN_PLAN.md`.
  Snapshot, Preview and Query admission remain separate.
  `duckdb` provides local catalog inspection, selected-table Preview and shared
  schema-qualified SQL (`build-configs/duckdb-development.json`). Read
  `docs/DUCKDB_PLUGIN_PLAN.md` for ADR-0218's narrow native C++ funding exception
  and source-bound qualified cohorts; original managed/source/Job ownership
  remains mandatory.
  Unit tests use synthetic declarations for capability subsets and format peers.
  A new format supplies `plugin.json` and its SDK-based `native/` crate.
  Generate its Cargo registration with `bun run format-plugins:write`.
- **DuckDB:** before changing its native dependency, descriptor locator,
  metadata/constraint bridge, adapters, rows or acceptance, read
  `docs/DUCKDB_PLUGIN_PLAN.md` and `crates/prisena-duckdb/README.md`.
  ADR-0218 owns the exact bundled/private-C++ selection and local-development
  funding exception. It grants no native heap/RSS/read-volume or hard-call bound,
  broader reader exception, writes/remote scope or release/product promotion.
- **Removed formats:** ORC, Avro, CSV (as a product format), Paimon, Iceberg,
  Delta Lake and Hudi were removed entirely under ADR-0155, preserved on the
  Git branch `archive/v1-formats-20260926` with their adoption decisions
  (ADR-0022, ADR-0066, ADR-0082 through ADR-0086, ADR-0090). Do not resurrect
  their V1 adapters, frontend, fixtures or documentation as current.
  **Hudi reintroduction:** ADR-0213 authorizes a new local read-only plugin.
  Before changing Hudi dependencies, capture, adapters or acceptance, read
  `docs/HUDI_PLUGIN_PLAN.md`; before changing leaf parsing, selection or storage
  quotes, read `crates/prisena-hudi/README.md`. The source-neutral leaf grants no
  source or row authority. Before changing Preview staging or nested frame
  funding, read `plugins/formats/hudi/native/PREVIEW_FUNDING.md` and
  `crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md`. Acceptance stays
  source-bound in the Hudi plan.
  **ORC/Avro reintroduction:** ADR-0184 authorizes new local read-only
  development plugins through the generic path. Read
  `docs/FORMAT_REINTRODUCTION_PLAN.md` before working on them; its stages
  distinguish planned scope from implemented and natively verified behavior.
  **Paimon reintroduction:** ADR-0214 authorizes a new local read-only
  development plugin. Before changing its dependencies, capture, adapters,
  Query or acceptance, read `docs/PAIMON_PLUGIN_PLAN.md`. Metadata-only and
  append-only stages are intermediate; the plan owns logical-row targets and
  source-bound acceptance. Before changing Paimon JSON, OCF, normalization,
  reconciliation or codec bounds, read `crates/prisena-paimon/README.md`.
  Pure protocols, finite append/PK Query and ordinary Preview are implemented;
  the plan owns the source-bound Rust/confined and finite paired-native
  qualification of its local development profile. Earlier metadata acceptance
  remains bound to its original source; broader profiles/release stay separate. ADR-0215 owns the existing-registry
  static-Zstandard component selection and remaining gates.
  **Delta/Iceberg migration:** ADR-0188 authorizes local read-only development
  plugins. Before changing their dependencies, directory recognition/source
  authority, adapters or acceptance, read `docs/TABLE_FORMAT_PLUGIN_PLAN.md`.
  Archived V1 code remains reference material; the plan separates approved
  scope, implementation and verified native behavior. The
  [Delta leaf guide](crates/prisena-delta/README.md) owns its optional checkpoint
  API and feature-mode checks; native Delta enables it, while isolated leaf
  tests must select checkpoints explicitly.
  Before changing Iceberg JSON admission, projections or source selection, read
  the [Iceberg leaf guide](crates/prisena-iceberg/README.md). JSON-only metadata
  does not admit manifest/data/delete reads or complete a read-only plugin;
  native acceptance is recorded separately in the table plan. Raw windows retain
  at most 8 KiB of original source as UTF-8 JSON or labelled continuous hex;
  the hex Code representation is at most 16 KiB.
- **Table-format Document presentation:** before changing the Inspection
  Document pages of `delta`, `paimon` or `hudi` (page kinds, figures, pictures,
  marks, `levels`, held data-file pages), read
  `docs/TABLE_DOCUMENT_ALIGNMENT_PLAN.md`; each format's own plan still owns
  its sources, profiles and acceptance. Held data-file footer pages come from
  `crates/prisena-parquet-footer-document` (ADR-0233); read its README before
  changing their pages, request bounds or funding contract.
- For Worker source/output authority, Sessions, Jobs and the Job channel,
  Query, generation, admission, Hello, recognition, registration and live
  Callability, read the matching section of `docs/PLUGINS.md`; for build
  selection and the build identity, read `docs/BUILD.md`. The five former
  `FORMAT_PLUGIN_*` guides are archived under `docs/research/` as history.
- **Parquet physical helper:** before changing its footer/physical preparation,
  Page/payload/Arrow handoff or budgets, read the
  [helper guide](crates/prisena-parquet-admission/README.md) and run both feature
  modes. Native checkpoint acceptance is recorded separately in the table plan.
- **Shared OCF (ADR-0196):** read `crates/prisena-ocf/README.md` before
  changing capture/schema/checked records. Avro retains its public compatibility
  surface and native authority. Run the neutral feature matrix and existing
  Avro/source/Worker gates; framing capture is not complete datum admission.
  The optional Complete path (ADR-0199) additionally needs its exact source/
  artifact/backend cohort and requested-Layout gates. Read the same leaf guide;
  Complete tokens or owning failures must cover every raw Arrow alias. It grants
  no official Iceberg normalization, source or native row authority.
- **Checked readers:** ADR-0186 and ADR-0187 select inventoried snapshots of
  `orc-rust` and `arrow-avro` through root Cargo patches. Preserve their complete
  source inventories, exact patches and upstream manifests/licenses; run
  `orc-source:check` / `avro-source:check` and each independent locked `checks/`
  harness when changing their checked APIs or leaf handoffs. Only the admitted
  synchronous paths have application authority; the source guides state limits.
- **Delta provider selection (ADR-0194/0195/0207/0209/0211):** native Delta now
  selects exact inventoried deltalake-core 1.1.2 through the root Cargo patch,
  with defaults disabled and explicit datafusion/rustls. The metadata-only path
  does not invoke it; the ordinary checked row binder does. Dependency/SDK
  adoption merged in [#724](https://github.com/prisena/prisena/pull/724). See the
  [verification record](docs/research/delta-provider-dependency-adoption-verification-20261024.md).
  Before changing this selection or its checked handoffs, read its
  [source guide](third_party/deltalake-core/README.prisena.md) and run its
  source/cohort/locked harness gates, including the optional checked-data
  feature, when changing provider routing, typed reconciled-seed import,
  NoStats policy, metadata activity or owned physical handoffs. The typed seed
  is process-only and requires complete caller admission and original payment;
  its finite fixture allowance is not a production constructor bound.
  Preserve original manifests/licenses, complete inventory and exact patch.
  The [table plan](docs/TABLE_FORMAT_PLUGIN_PLAN.md) separates dependency/SDK
  adoption from row admission. The finite ordinary local path has scoped native
  verification at f985; Preview and held-footer callbacks use actual Some
  profiles. Before changing Rows funding or result ownership, read the table
  plan and [source scope](docs/research/delta-ordinary-row-factory-source-20261026.md).
  Fixture allowances do not grant new source/profile authority.
- **Iceberg source/dependency policy (ADR-0208/0212):** root Git-source patches
  select the complete official core/provider inventories under
  `third_party/iceberg-rust` and `third_party/datafusion-iceberg`. Read their
  [source guide](third_party/iceberg-rust/README.prisena.md) before changing
  selection, checked-record normalization, inheritance or reader injection.
  Preserve exact Git archives, full source/mode inventories, original manifests/
  licenses and exact patches; run source/cohort/locked test/strict gates.
  Independent fixture results do not qualify the application feature/artifact
  cohort, Complete provenance, P/W or rows. Finite ordinary Complete capture,
  same-capture Rows/Preview/SQL and held-footer inspection have scoped native
  verification at f985. Before changing activation, source or result ownership,
  read the table plan and Query funding/source section of the plugin guide;
  preserve their exact source/artifact/closed-Worker/native bindings. The
  passing feature-matrix composition, pending final review/publication and
  unsupported families remain explicit there.
- **Query-funded table sources (ADR-0200–0203):** read the Query funding/source
  section of `docs/PLUGINS.md` before changing Required verification, original
  P/W ownership, covered Session publication, input-wide temporary FD limits
  or source activity/final fences.
  Source quiescence is separate from value last-Drop and actual Job account-zero;
  these SDK mechanisms grant no native table-provider/row authority.
- **Storage Browser (ADR-0235):** before changing the observation core, Local
  Driver or Explorer projection, read the [Storage Browser guide](docs/STORAGE_BROWSER.md)
  and ADR-0235. The local work keeps the established observation contract and
  descriptor handoff.
- DataFusion is pinned at `55.1.0` (Parquet/Arrow `59.3.0`); the root
  `Cargo.lock` fixes the exact resolved graph — do not replace it with a local
  path or Git revision without an explicit dependency-policy decision. The
  application currently targets macOS only.
- ADR-0186 selects the inventoried `third_party/orc-rust` snapshot through one
  root Cargo patch. Application rows use only its checked `bounded` API over
  the leaf's exact captured metadata and measured tail proof. Preserve the
  source inventory, original archive identity, exact patch and published
  dependency/features; run `bun run orc-source:check` and the locked reader
  harness when changing that source or handoff. The engine and credential
  adapter retain their separate pinned-source policies.

## Agent skills

- **Issue tracker:** GitHub Issues for `prisena/prisena`. See `docs/agents/issue-tracker.md`.
- **Triage labels:** the five canonical labels with their default names. See `docs/agents/triage-labels.md`.
- **Domain docs:** single-context layout, `CONTEXT.md` at the repository root plus `docs/decisions/`. See `docs/agents/domain.md`.

## Product scope

Prisena is a macOS data engineering application under development. The default
`build-configs/default.json` selects the full `parquet` plugin: local Parquet
inspection, bounded Preview and Introspect, read-only SQL and Parquet
test-data generation. Parquet is the only product format;
`build-configs/parquet-development.json` adds the Query hold/fail test
controls, and `build-configs/csv-development.json` adds the development `csv`
plugin. ORC and Avro OCF have explicit local read-only development selections
(`orc-development.json`, `avro-development.json`); `format-development.json`
selects both beside Parquet. Their completed local acceptance and remaining
limits are in `docs/FORMAT_REINTRODUCTION_PLAN.md`. Delta development has its own
`delta-development.json` selection; Iceberg uses `iceberg-development.json`.
Their finite ordinary local read-only workflow is natively verified at f985.
`docs/TABLE_FORMAT_PLUGIN_PLAN.md` owns the supported profiles, precise
unavailable families, source-bound evidence, passing matrix composition and
remaining final review/publication.
Read it before changing table admission or acceptance; Parquet stays the only
default product and remote/catalog/Generate promotion remains outside scope.
Current architecture and evidence have one entry each: `docs/PRODUCT_MAP.md`
(capabilities and deferred scope), `docs/ARCHITECTURE.md` (module interfaces
and lifetime/authority rules), `docs/LOCAL_ACCEPTANCE.md` (the native smoke
workflow with commit-bound acceptance). Before changing
inspection, Query/Generate presentation, evidence bounds or Workbench
lifecycle, also read `docs/agents/inspection-contracts.md` for the Workbench
module map, the Workspace/Tab/Tool/Run lifetime invariants and the Parquet
adapter's evidence rules; `docs/PLUGINS.md` owns the plugin, authority and
native lifecycle contracts.

## Backend conventions

- Rust edition is 2024; whole-app and affected engine packages require Rust
  1.95 (ADR-0209/0211). The tested toolchain stays pinned to 1.98.1 in
  `rust-toolchain.toml`; unaffected leaf/Host packages keep their declared floors.
  Format with rustfmt and treat every Clippy warning as
  an error. Tauri payload structs use `serde(rename_all = "camelCase")`.
- Return contextual, actionable errors for user-controlled inputs; do not
  panic on malformed files or SQL. Use blocking workers for synchronous
  filesystem or footer work that could stall the async runtime.
- For local Parquet Open, keep the Parquet plugin's native adapter
  (`plugins/formats/parquet/native/src/lib.rs`) as the adapter to the
  leaf-owned `ParquetCaptureControl`. Hot loops use cheap
  `check_live`; publish progress in completed Row Group units. Cancellation
  drain clears live resource guards while preserving completed work and
  delivered-byte counters. Count every actual Page-header read-ahead byte
  toward metadata-source reads; the parser's `headerBytes` is a different
  count. When changing capture or accounting, read the 2026-09-06 follow-ups in
  [ADR-0051](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#implementation-follow-up-on-2026-09-06)
  and [ADR-0052](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#implementation-follow-up-on-2026-09-06).
- Preserve the exact executed physical-plan `Arc` when collecting terminal
  metrics; a separately rebuilt plan is not equivalent evidence. Keep
  Page-header scanning, inline value decoding, and Page Detail parsing behind
  the focused `parquet_inspection` module rather than a generic cross-format
  structure interface.
- The private Parquet Page-header facade and field recorder stay behind
  `prisena-parquet/src/page_header.rs`. ADR-0192 shares its bounded protocol
  through `prisena-parquet-admission`, using exact `polars-parquet-format 0.1.0`
  with default features disabled. Preserve the separate source/allocation
  bounds and unknown binary-field handling; revalidate them on upgrade
  (ADR-0161/0192). Footer preflight alone admits no metadata materializer or rows;
  read `crates/prisena-parquet-admission/README.md` before changing its limits,
  wire-shape map or callers. Keep the Tauri command facade small; move
  substantial parsing or query behavior into focused modules rather than
  growing `lib.rs`.
- Add or update Rust tests for Workspace bounds, metadata/Page parsing, paging
  and limits, execution semantics, bounded capture, and serialization
  contracts. Coverage is unit-level (in-crate `#[cfg(test)]` plus the Bun suite
  under `tests/`); there is no integration-test target or CI workflow (removed
  2026-09-26). Add new coverage as unit tests unless the owner asks otherwise.

## Frontend conventions

- Keep TypeScript strict and avoid `any`.
- Every type that crosses the WebView boundary (command requests and replies,
  Job Channel messages, framed-response envelopes, event payloads, Worker
  private payloads) is defined in Rust and generated into
  `src/generated/wire/`; never hand-write its TypeScript mirror or a
  normalizer. Decode a reply with its generated validator (`src/api/wire.ts`)
  and add only the checks a schema cannot state (UTF-8 byte bounds,
  cross-references, cross-field coherence, request echoes) at the call site.
  A new field or bound is a Rust change followed by `bun run wire:write`.
- Worker Jobs go through `src/api/formatOperation.ts`: a dispatch carries a
  Tauri Channel and resolves on the Host's terminal Job event
  (`runFormatJob`), and a result or retained projection arrives as one framed
  raw response. A Query Run's result has a second part, its Run Evidence
  segment: fetched after the Results by ordinal in 1 MiB chunks, each once
  and in order, then settled with them by one acknowledgement
  (`claimFormatJobSegmentedResult`, ADR-0181). Never add a polling loop or
  refetch a payload or chunk, and never carry a payload as JSON text inside
  JSON (ADR-0155 decision 7).
- Keep frontend-only state types in `src/types.ts`, which re-exports the wire
  types; keep plugin-private state in the producing plugin module.
- Keep `src/mockData.ts` structurally compatible with decoded native data. The
  Browser Mock's recordings under `test-data/mock/` are served only by the dev
  server; never import them as build assets.
- Use React function components and hooks. Keep orchestration in `App.tsx`, but
  keep Workspace/Split Tree/Inspection Session transitions behind the focused
  reducer module under `src/workbench/` so presentation cannot recreate
  ownership rules.
- Put all static React UI copy in the typed catalog under `src/i18n/`.
- Do not translate or rewrite source paths, schema values, plans, metrics,
  warnings, or backend errors that are inspection evidence.
- Format numbers, byte sizes, and durations through the i18n formatters.
- Use semantic CSS tokens. Accent colors must remain separate from success,
  warning, evidence, and coverage semantics.
- `design/design-system/` is the living design-system reference. The
  `bun run dev:browser` server serves it at `/design/design-system/index.html`,
  and it is never built. It reads tokens, marks, copy and formatters from the
  working tree. Its token roles, specimens and prose are hand-written,
  type-checked by `tsconfig.design-system.json`, and dated by the commit in its
  header.
- New appearance behavior must work in system, light, and dark modes.
- Large tables and Raw plan text must retain paging or virtualization.
- Preserve keyboard access, visible focus, meaningful labels, and appropriate
  ARIA metadata when changing interactive controls.
- Keep Tool Dock transitions behind the pure ADR-0034/ADR-0035 layout interface.
  React adapters render its projection and dispatch its fixed intents; they
  must not recreate placement rules or route Tool moves through the Workspace
  reducer.
- Inspection Document pages retain ADR-0075 account identity, coverage,
  provenance and bounded collection windows, ordered by evidence depth.
  ADR-0156–0160 define the current spec-sheet sections, shortfall coverage,
  routed Properties Tool and Page detail reads. Query, Plan and a page's
  Bytes page (ADR-0178) retain their full-bleed presentation. A plugin adds
  presentation only through renderers of its own `custom` block kinds; keep
  their payload types and domain labels in the plugin's frontend module, and
  fabricate no absent evidence.

## Standard commands

Run commands from the repository root unless the command changes directory.

| Command | What it does |
| --- | --- |
| `bun install --frozen-lockfile` | Install locked frontend dependencies |
| `bun run dev` | Build the Worker, then `tauri dev` (native development app) |
| `bun run dev:browser` | Vite only; Browser Mock, presentation only |
| `bun run build` | Frontend type-check plus Vite bundle, then the no-recordings check of `dist/` |
| `bun run app:build` | `tauri build` with the Worker sidecar → `Prisena.app` |
| `bun run worker:build` | Build the Worker binary alone |
| `bun run format-plugins:write` / `:check` | Regenerate / verify generated plugin registration from `plugin.json` |
| `bun run wire:write` / `wire:check` | Regenerate / verify `schemas/` and `src/generated/wire/` from the Rust wire types |
| `bun run failure-codes:write` / `:check` | Regenerate / verify the failure-code inventory and default product list |
| `bun run plugin-imports:check` | Plugin import-boundary gate |
| `bun run frontend-selection:check` | Selected-bundle inclusion/exclusion gate |
| `bun run format-host:check` | Engine-free Host and schema-export dependency gate (`cargo tree`) |
| `bun run default-worker:check` | Worker feature-surface and per-selection gate |
| `bun run orc-source:check` / `avro-source:check` | Verify the inventoried checked reader source against its immutable published archive |
| `bun run marks:check` / `marks:write` | Validate / regenerate the Semantic Mark source graph |
| `bun run icon` | Compile the tracked Icon Composer document |
| `bun test tests` | Bun frontend test suite |
| `bun run typecheck` | TypeScript check only |
| `cargo fmt --all -- --check` / `cargo test --workspace --locked --features prisena-default-worker/test-support` / `cargo clippy --workspace --all-targets --locked --features prisena-default-worker/test-support -- -D warnings` | Rust format, unit tests, Clippy (warnings denied) |

Generate a disposable fixture without overwriting the tracked file:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Regenerate `test-data/prisena-demo.parquet` only when a task explicitly changes
the canonical fixture.

## Verification matrix

| Change | Minimum verification |
| --- | --- |
| Documentation only | Check facts, commands, relative links, and `git diff --check` |
| TypeScript, React, i18n, theme, or CSS | `bun run build` and browser visual smoke test |
| Rust: Parquet metadata, inspection, or Page-header code | Rust format, unit tests, and Clippy |
| Rust: Query/DataFusion code | Rust format, unit tests, and Clippy; native Query smoke |
| Tauri command, payload, or capability | All frontend and Rust checks (including `bun run wire:check`) plus native smoke test |
| Fixture generator or tracked Parquet | Generate and smoke-query a disposable fixture; run Rust checks |
| Generate (Parquet writer) | Rust writer and Worker unit tests, frontend/native Generator checks |
| Dependency or lockfile | Locked build/tests; review manifest and lockfile together |
| Cross-stack behavior | All automated checks and the native workflow in `docs/LOCAL_ACCEPTANCE.md` |

Re-run native checks when bridge/backend behavior changes; documentation alone
does not create a new native acceptance.

## Git and generated artifacts

- Preserve `bun.lock` and the root `Cargo.lock`; this is an application, not a
  published library. Do not commit `node_modules/`, `dist/`, `target/`,
  `src-tauri/target/`, `src-tauri/gen/`, `src-tauri/icons/`,
  `src-tauri/binaries/`, environment files, logs, or macOS metadata.
- `test-data/prisena-demo.parquet` is an intentional tracked fixture. Binary
  fixture changes must be intentional, reproducible from the tracked
  generator, and described in the change summary.
- Do not hand-edit generated Tauri schemas or build output. The application
  icon's tracked source is `src-tauri/AppIcon.icon/`, not compiled files under
  `src-tauri/icons/`.
- `build-configs/all-formats-development.json`, `docs/FORMAT_CATALOG.md`,
  the marked plugin blocks in
  `Cargo.toml` and
  `crates/prisena-default-worker/Cargo.toml`,
  `src/formats/frontend/manifests.generated.ts`,
  `src/formats/frontend/plugins.generated.ts`, `src/buildSelection.ts`,
  `src/formats/generator/bundled.generated.ts`, `src/i18n/plugins.generated.ts`,
  `crates/prisena-default-worker/src/plugin_factories.generated.rs`,
  `crates/prisena-default-worker/src/host_tests.generated.rs` and each
  `plugins/formats/<id>/native/src/declaration.generated.rs` come from
  `scripts/format-plugins.ts`. Run `bun run format-plugins:write` after
  changing a plugin declaration, native Cargo feature, `leaf/` crate or
  `native/host_tests/mod.rs` entry. Regenerate the catalog after changing
  versioned build configurations or adding or removing a plugin README. Commit
  the affected outputs with the change.
- `src/generated/semanticMarks.{ts,css}`, `design/icon-system/audit.json` and
  `design/icon-system/specimens.html` come from
  `scripts/semantic-marks/compile.ts` reading `design/icon-system/`; run
  `bun run marks:write` and commit them together.
- `schemas/*.schema.json` come from `crates/prisena-schemas` (the registry of
  Rust root types), and `src/generated/wire/types.ts` and
  `src/generated/wire/validators.ts` from `scripts/generate-types.ts` reading
  them; run `bun run wire:write` after changing a Rust wire type and commit all
  three with it (`wire:check` and the `prisena-schemas` tests fail on drift).
- Failure codes and subjects generate `schemas/failure-codes.json` and
  `src/generated/failureCodes.ts`. After changing a failure producer, run
  `bun run failure-codes:write` and commit both outputs with it. See
  [Operation failures](docs/PLUGINS.md#operation-failures) for scan coverage.
- `test-data/mock/documents/` holds real Worker replies recorded by the
  ignored `record_browser_mock_payloads` test; re-record rather than edit them.
  They never ship: `scripts/check-dist-assets.ts` fails a build output that
  carries one.
- Never commit secrets or machine-specific credentials; preserve unrelated
  user changes and keep changes focused.

## Documentation synchronization

- `README.md` owns the quick start, capability summary, and limitations.
- The [generated format catalog](docs/FORMAT_CATALOG.md) routes to declarations,
  Functions, build selections and each plugin's guide.
- `docs/PRODUCT_MAP.md` owns product scope, completed slices, and deferred work.
- `docs/ARCHITECTURE.md` owns module interfaces, command contracts, state
  lifetime, collection/length limits, and security assumptions.
- `docs/STORAGE_BROWSER.md` owns Storage Browser observation, Drivers, IPC and
  scheduling.
- `docs/BUILD.md` owns build/dev commands, selection, and the build identity.
- Read [Plugin authoring](docs/PLUGIN_AUTHORING.md) when adding, testing or
  diagnosing a Format Plugin.
- `docs/PLUGINS.md` owns declarations, generated outputs, Inspection Documents,
  frontend contributions and recognition. Its headings route to the matching
  [Worker adapter and resources](docs/PLUGIN_WORKER.md),
  [native lifecycle](docs/PLUGIN_NATIVE_LIFECYCLE.md) and
  [diagnostics](docs/PLUGIN_DIAGNOSTICS.md) contracts.
- `docs/APP_ICON_SPEC.md` is a specification, not current behavior.
  `docs/SEMANTIC_MARK_SYSTEM.md` owns every other mark: the source graph,
  namespaces, colour derivation, bindings and generated outputs. A change to a
  mark's meaning, Semantic Role or Color Owner is recorded there and in
  `CHANGELOG.md`.
- `CONTRIBUTING.md` owns setup, checks, and review workflow;
  `SECURITY.md` owns the threat model, known risks, and release blockers.
- `DESIGN_DECISION.md` routes to current contracts and retained immutable
  bodies under `docs/decisions/`. Use `docs/decisions-archive/` only for history
  or migration audits; numbered navigation notices are not decision bodies.
  Read `docs/agents/domain.md` before writing or archiving an ADR.
  Write a new record only for an irreversible choice
  (dependency pin, security boundary, product scope, cross-cutting contract);
  UI, copy and presentation choices go to `CHANGELOG.md` and the owning
  document (`docs/agents/domain.md#when-to-write-a-decision-record`).
  Supersede an accepted decision with a new record; a later ADR may add a
  status/supersession preface linking it, but must preserve the original body
  verbatim.

Update documentation in the same change when modifying prerequisites, commands,
native payloads, table names, query semantics, data limits, supported sources,
persistence, Tauri capabilities, network reach, CSP, or fixture structure.
Always distinguish implemented, mock, proposed, and explicitly deferred behavior.

## Prohibited shortcuts

- Do not use the browser mock path to claim native integration is verified.
- Do not fabricate plans, metrics, index states, batch totals, or source
  revisions in the native path.
- Do not bypass read-only SQL restrictions or file-revision validation.
- Do not send complete unbounded datasets to the WebView; tabular payloads
  stay within the Job's frozen result bounds (Arrow IPC included).
- Do not broaden Tauri permissions as a workaround.
- Do not edit sibling DataFusion, Arrow, or other workspace repositories without
  an explicit task targeting them.
- Do not introduce remote or Kubernetes operations under the authority of a
  local UI task.

## Definition of Done

A change is complete only when:

- it matches documented scope or records an approved scope change;
- frontend and Rust contracts agree;
- evidence remains real and correctly labeled, and every implemented
  collection/length limit remains explicit;
- relevant automated checks pass;
- native integration is smoke-tested when the bridge or backend changes;
- light/dark and minimum-window behavior are checked for visual changes;
- security and Tauri capability implications are reviewed;
- tests cover new limits, failure behavior, or evidence semantics;
- affected documentation is updated; and
- the diff contains no unintended generated output, secrets, or unrelated
  changes.
