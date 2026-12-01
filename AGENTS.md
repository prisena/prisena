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
For SFTP and FTPS captured copies, read the
[capture contract](docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md).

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
- The Cargo workspace lives at the repository root. [Crate boundaries](docs/ARCHITECTURE.md#build-and-crate-boundaries)
  describe the shell-free leaves, the plugin contract, Host and Worker runtime.
  `prisena-default-worker` compiles the selected plugins into one binary.
  `spikes/` stays outside the workspace.
- **Format plugins (ADR-0155, ADR-0153):** before changing composition,
  Worker ownership, Inspection Documents or Run presentation, read
  [the plugin contracts](docs/PLUGINS.md). Find the owning guide in the
  [generated format catalog](docs/FORMAT_CATALOG.md) before changing a
  format's dependencies, leaf, adapter, sources, funding or acceptance.
  Follow the guides' required reading for the affected format. Unit tests
  use synthetic declarations for capability subsets and format peers.
  A new format supplies `plugin.json` and its SDK-based `native/` crate.
  Regenerate registration with `bun run format-plugins:write`.
- **Archived V1 formats:** [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
  preserves earlier adapters, frontend code, fixtures and adoption decisions
  on `archive/v1-formats-20260926`. Use this material solely as historical
  reference and keep current work on the generic plugin path.
- **Paused Delta (ADR-0301):** the Delta plugin is parked under
  `plugins/paused/delta` until `deltalake-core` publishes a DataFusion 56
  release; nothing builds it meanwhile. Restore it only by the steps in its
  README, not piecemeal.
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
- DataFusion is pinned at `56.0.0` (Parquet/Arrow `60.2.0`); the root
  `Cargo.lock` fixes the exact resolved graph — do not replace it with a local
  path or Git revision without an explicit dependency-policy decision. The
  application currently targets macOS only.
## Agent skills

- **Issue tracker:** GitHub Issues for `prisena/prisena`. See `docs/agents/issue-tracker.md`.
- **Triage labels:** the five canonical labels with their default names. See `docs/agents/triage-labels.md`.
- **Domain docs:** single-context layout, `CONTEXT.md` at the repository root plus `docs/decisions/`. See `docs/agents/domain.md`.

## Product scope

Prisena is a macOS data engineering application under development. Parquet is
the default product format, with local inspection, Preview, Introspect,
read-only SQL and test-data generation. The [format catalog](docs/FORMAT_CATALOG.md)
links development selections and their owning guides.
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
| `bun run docs:check` | Check maintained Markdown links and the Architecture and Plugins line budgets |
| `bun run readme:screenshots` | Re-capture the README screenshots from the Browser Mock; needs Google Chrome |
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
| Documentation only | Check facts, commands and changed links outside the automated guide scope. Run `bun run docs:check` and `git diff --check` |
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
- `docs/assets/readme/*.webp` are the README screenshots, captured from the
  Browser Mock by `scripts/capture-readme-screenshots.ts`. Run
  `bun run readme:screenshots` after a visible change to the Overview, a
  Page's Bytes page or the Run page, and commit the images with the change.
  They are presentation, never native evidence.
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
  `README.zh-CN.md` is its Simplified Chinese edition; change both in the
  same commit.
- `docs/USER_GUIDE.md` owns the usage walkthrough: pages, Tools, gestures,
  keyboard shortcuts and user-facing settings.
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
