# Prisena Agent Guide

## Credential vault policy (ADR-0152, 2026-09-22)

The current credential implementation uses a process-wide, user-controlled
SQLCipher 4.19.0 vault. Master password is the default; the explicitly confirmed
public built-in key is weak protection and must remain visibly warned. All
secrets enter through native sheets, never WebView DTOs. Lock stops subsequent
credential acquisition only; already issued task credentials continue. Current
sources are vault-static and anonymous. Old Keychain/environment/profile paths
are retired; v4 settings preserve non-secret configurations but require credential
re-entry. No actual legacy Keychain items or external AWS files are touched.
Legacy Keychain/signing history is archived; ADR-0152 governs current
credential storage. Remote/distribution acceptance remains separate. See docs/CREDENTIAL_VAULT.md for current behavior and gates.
The native adapter is sourced from the public `prisena/rusqlite` fork through
an immutable root Cargo patch; preserve its pinned source/build policy and run
the credential-vault/native integration gates when changing the pin (ADR-0152).


This file applies to the standalone repository rooted at this directory and is
the complete project-specific guide. The repository lives directly under the
owner's `~/Source` directory and does not inherit instructions from an enclosing
source repository.

## Repository scope

- **Parquet complete plugins (ADR-0151, ADR-0153, map #422):** read
  `docs/FORMAT_PLUGIN_COMPOSITION.md` and
  `docs/FORMAT_PLUGIN_SDK.md` before changing any
  of the following:
  - plugin composition or Worker ownership;
  - plugin frontend state or Run presentation;
  - capability presentation or default selection.

  Each selected Parquet plugin is a statically compiled frontend/backend pair,
  with its own package, native adapter source and application-wide process.
  `build-configs/default.json` selects the full `parquet` plugin. The
  non-shipping `parquet-basic` (Open-only), `parquet-verifier`
  (Open/Query/Generate), and `parquet-auditor` (all five capabilities) plugins
  are independent implementations, selected only by development configurations.
  ADR-0154's same-build authoring SDK is documented in `docs/FORMAT_PLUGIN_SDK.md`.
  All four complete plugins use its typed interface; generated declarations own
  identity/capability rosters. Public `frontend.parquet.v2` declaration identity,
  per-plugin `.schema2` wire profiles and exact artifact receipts stay separate.

  Plugins receive Host-minted Session/Tab-scoped contexts and keep their
  private File/Session/Tab state in Workbench-owned slots. Each Run is
  published as a common envelope plus a private result that only its producer
  renders. The schema-V5 settings store one whole-plugin default for new
  independent Open/Generate; accepted Jobs, Sessions and Runs keep their
  producer. Missing capabilities stay visible and explained.

  Scope is Parquet plus shared interfaces. Development formats keep their
  aggregate Worker. They, table-owned Parquet children and producer-less
  Browser Mock/test Sessions keep named legacy adapters; the P09 cleanup
  record in `docs/research/` says why. Resource limits and task concurrency
  stay per plugin.

  The local P09 (#500) native WKWebView
  and performance matrix passed on 2026-09-26; read
  `docs/research/parquet-plugin-p09-native-acceptance-20260926.md` for exact
  receipts, raw samples and limits. No release latency budget, signing,
  notarization, remote-release or other-format acceptance follows from it.
  The subsequent SDK S00–S05/S07 local gates and four rebuilt receipts are in
  `docs/research/parquet-plugin-sdk-acceptance-20260926.md`. S06 is deferred:
  Workbench references retire, while existing native delivered-result snapshots
  remain owner-lived. Do not equate zero Workbench counters with zero native
  bytes or treat those observations as a release memory budget.
- This directory is an independent Git repository under `~/Source`.
- Run Git commands from this repository root. Before a commit, verify the root
  with `git rev-parse --show-toplevel`.
- Keep project changes inside this repository unless the user explicitly names
  another source tree.
- The Cargo workspace root is the repository root. Frontend-independent leaf
  crates remain shell-free: `prisena-model` owns shared pure contracts;
  `prisena-capture` owns bounded capture mechanics; the eight format crates own
  format-native evidence/readers; `prisena-query` owns DataFusion execution;
  and `prisena-generator` owns TPC-H rows/writers. Format crates do not call one
  another except the accepted Paimon reuse of the Parquet footer loader.
  `spikes/` stays outside the workspace so an experiment can pin its own graph.
- **Cut-over baseline and build selection:** the Application Worker Cutover (ADR-0144, #322,
  2026-09-20) landed. `prisena-core` and the Tauri package `prisena` have no
  Cargo features; `crates/prisena-core/src/host.rs` is the single Workbench
  host composition, and the static `compatibility-all` kernel, the
  `selected-worker` feature, every `embeddedMigration` provider and every
  per-format Tauri command are gone from the source tree. The host graph is
  `prisena-model`, the Format Plugin contract/host crates and generic
  HTTP/signing/serialization dependencies only; `bun run format-host:check`
  (`scripts/check-host-graph.sh`) rejects every engine, format, Worker-runtime
  and helper package on both macOS targets. The shipped application is that
  host plus the selected `parquet` package. Development configurations may add
  independent Parquet plugin packages and an aggregate development Worker. ADR-0148 selects a nonempty
  subset of the eight inspection formats, public Query, and an independent
  subset of six Rust Generator writers through a strict repository-local
  build configuration. ADR-0149 narrows the default product to Parquet
  inspection, Query and the Parquet writer; the other seven formats are under
  development and require an explicit development configuration. DataFusion
  can remain an internal Open dependency
  when public Query is disabled. ORC/Hudi Generate and their C++/JVM helpers
  were retired by ADR-0147. The composition is staged by the Application Build
  Plan (`bun run prisena:dev|build`; the
  `tauri` package script no longer exists). Open, live reads, Query and
  Generate run as Worker Jobs over the private tonic/prost gRPC lanes;
  retained projections are synchronous `project_retained_format_evidence`
  calls; the frontend routes reads by capability class from the live Format
  Capability Directory (ADR-0145) and keeps its Browser Mock branches. The
  host's only remote surface is engine-free S3 discovery
  (`crates/prisena-core/src/remote_discovery.rs`, ADR-0140); object bodies are
  read only by the Worker under delegated source authority. The current V5
  Settings document preserves all 20 `workerJobs` values introduced in V3 with frozen per-Job
  and per-call snapshots and acknowledged admission revisions. Rollback of the
  cutover is an exact source revert plus a rebuilt prior artifact/receipt,
  never an in-process fallback. Current native contracts are in
  `docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md`; receipt-bound native evidence is
  indexed by `docs/LOCAL_ACCEPTANCE.md`. Distribution remains separate.
- For changes to Worker source/output authority, Sessions, Jobs, Query,
  generation, helpers, failure or teardown, read
  `docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md`. For inventory, package verification,
  lazy start/retry, recognition or availability events, read
  `docs/FORMAT_PLUGIN_STARTUP.md`. For Function/profile registration, live
  Callability, Status Bar recovery, lost File/Run presentation or multi-realm
  state, read `docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md`.
- For new format contributions, frontend module ownership or generated
  registration, also read ADR-0150 and `docs/FORMAT_PLUGIN_COMPOSITION.md`.
  Parquet's V2 source declaration and typed capability contributions permit
  multiple Plugin Identities and mandatory Open with optional metadata/data
  Preview, Query and Generate. Generated factories, frontend registration and
  build-plan Function selection share those facts. For the other seven
  formats this is a partially implemented design: V1 Plugin Source Manifests
  generate selection, frontend imports and Open presentation. All eight selected
  formats own File rendering, typed Session-data projection, navigation,
  full Outline and Breadcrumbs through their frontend module. Delta/Hudi own
  retained root/page/raw requests and member read plans, and use the common
  scoped Parquet hydration service independently of standalone Parquet.
  Paimon/Iceberg still use temporary typed adapters over host-owned hydration.
  All six Rust writers have generated, independently selected Generator option
  contributions. Shared typed state/actions and inactive Generator draft slots,
  remaining policy switches, native/Browser Mock adapters and private-child
  composition still require migration for those formats. Twenty
  selected-bundle profiles cover default and development variants; they are
  not native acceptance. Unknown-format extension and complete other-format
  native composition proof remain pending; the Parquet SDK local pass is
  separately recorded above. Preserve the existing native
  authority/lifetime contracts and the Parquet default.
- For Application Build Plan/cache/receipt/staging work, read ADR-0144, ADR-0148, ADR-0149 and
  `docs/APPLICATION_BUILD_PLAN.md`.
  `docs/FORMAT_PLUGIN_BUILDS.md`, `docs/FORMAT_PLUGIN_MIGRATION.md` and
  `docs/FORMAT_PLUGIN_CAPABILITIES.md` are archived historical inputs: their
  selection flags, two cohorts, per-format cutovers, `embeddedMigration`,
  `available/notSelected` and selected-vs-all timing gates no longer exist in
  the source tree and are not target instructions. Reuse only their
  explicitly retained source-manifest, cache,
  receipt/report, staging, Function-identity and format-native evidence facts.
- The root workspace dependency policy selects the published crates.io
  DataFusion `54.1.0` release, and engine-facing crates inherit it. The
  workspace `Cargo.lock` at the repository root fixes the
  exact resolved application graph for all workspace crates and `src-tauri`.
  Do not replace this dependency with a local path or Git revision without an
  explicit dependency-policy decision.
- ADR-0090 retains the checked Arrow Avro base at
  `279ffeceeae212a9d795b1a61cf1b20c5da65001` in `third_party/arrow-avro` with
  narrowly audited Header/Block sync-fragment fixes. Preserve its stored-size,
  decompression and sync-validation bounds, and terminate core's reader after
  its first error. This source is distinct from the unrelated crates.io
  `arrow-avro` dependency. Source changes require the vendored verifier and the
  `prisena-avro` checked-reader unit tests.
- ADR-0022 originally accepted published `paimon` and `paimon-datafusion`
  `0.3`; remote Paimon now pins both to immutable community revision
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` (versioned `0.4.0`) for its
  caller-owned Operator and catalog-free resolved-Table interfaces. DataFusion
  remains `54.1.0`, and the crates keep their default features. The slice
  specified in `docs/PAIMON_TABLE_TARGET.md` is implemented
  behind `crates/prisena-paimon/src/lib.rs` and `src/components/paimon/`. Adoption
  remains conditional: those crates follow manifest-supplied file paths without
  confinement, so no release may claim Paimon support without the open-time
  containment gate, which is implemented and exercised by the adversarial
  fixtures under `test-data/paimon/`. Prisena additionally constructs no REST
  catalog, no REST environment, and no Paimon-owned cloud FileIO; the remote
  FileIO wraps only the aggregate development Worker's contained, read-only Operator.
  It calls no vector-search, hybrid-search, full-text, or index-build builder.
- ADR-0082 adds Iceberg, Delta Lake, and Hudi as three static sibling table-
  format modules at the existing Session seam. ADR-0083 and ADR-0084 pin exact
  unreleased upstream Delta and Iceberg revisions; ADR-0085/ADR-0086 govern the
  audited vendored Hudi snapshot and its admitted exact-Instant slice. Treat
  those dependency identities and patches as indivisible policy decisions.
  None authorizes a runtime format registry, catalog/default credential chain,
  or a universal Snapshot/Manifest/File-Slice DTO.
- The application currently targets macOS only.
- Do not commit or push unless the user explicitly requests it.

## Agent skills

### Issue tracker

Issues and PRDs are tracked in GitHub Issues for `prisena/prisena`. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the five canonical triage labels with their default names. See `docs/agents/triage-labels.md`.

### Domain docs

Use a single-context layout with `CONTEXT.md` at the repository root and architecture decisions under `docs/decisions/`. See `docs/agents/domain.md`.

## Product scope

Prisena is a macOS data engineering application under development. The default
`build-configs/default.json` selects local Parquet inspection, bounded Preview
and Introspect, read-only SQL and Parquet test-data generation. ORC, Avro, CSV,
Paimon, Iceberg, Delta Lake and Hudi remain explicit development configurations.
A workspace-wide test pass does not expand the default product claim.

Each native owner Window owns zero or one local/remote Workspace Root and an
independent Workspace. Editor Windows present that owner's Tabs and do not
create a new Workspace or source authority. File Tabs reference revision-bound
Sessions; successful Queries create immutable producer-owned Run Tabs. Moving
Tabs or changing layout performs no native source read. The six fixed Tool
identities remain Explorer, Outline, Evidence, Preview, Physical entries and
Run Result. Generation writes only new local output trees and keeps existing
files, Sessions, SQL and remote transports read-only.

Current architecture and evidence have one entry each:

- `docs/PRODUCT_MAP.md`: implemented product and development capabilities,
  accepted future directions, and explicitly deferred scope.
- `docs/ARCHITECTURE.md`: current module interfaces and lifetime/authority rules.
- `docs/LOCAL_ACCEPTANCE.md`: receipt-bound native acceptance and the current
  recheck workflow. Browser Mock proves presentation only.
- `docs/research/parquet-plugin-sdk-acceptance-20260926.md`: SDK S00–S05/S07
  local pass; S06 remains deferred. It does not establish signing,
  notarization, remote-release, x86_64 native UI or a full new visual matrix.
- `docs/CREDENTIAL_VAULT.md` and `docs/S3_REMOTE_READING.md`: current credentials
  and remote development scope, with separate exact-candidate release gates.

The earlier per-ADR implementation/test chronology is preserved in
`docs/research/agent-guide-history-20260926.md` and the original dated records.
It is not a second set of current product instructions. Do not resurrect
retired UI placement, credentials, Worker composition or old acceptance blockers
by copying that history into new work. Preserve any unmeasured gate that still
applies to the current behavior.

For Generator Activity, output authority, cancellation/publication or generated
output verification, read `docs/DATA_GENERATOR.md` and ADR-0147/ADR-0091/ADR-0089.

## Architecture and inspection rules

Before changing inspection, Query/Generate, source authority, evidence bounds
or Workbench lifecycle, read `docs/agents/inspection-contracts.md`. It preserves
the current detailed module map, containment/revision rules, native evidence
bounds and UI lifetime invariants. `docs/ARCHITECTURE.md` is the concise overview;
plugin changes also follow the SDK and native/frontend contracts named above.

## Backend conventions

- Rust edition is 2024; the minimum Rust version is 1.94, pinned in
  `rust-toolchain.toml`. ADR-0022 raised it from 1.88 to 1.91 for the `paimon`
  and `paimon-datafusion` crates; 1.94 is a further floor set by the mandatory
  transitive `paimon-vindex-core`, which uses aarch64 NEON f16 intrinsics that
  were unstable through 1.91. On x86_64 that code sits behind
  `#[cfg(target_arch = "aarch64")]` and never compiles, so a green x86_64 build
  does not prove a toolchain works on Apple Silicon.
- Format with rustfmt and treat every Clippy warning as an error.
- Tauri payload structs use `serde(rename_all = "camelCase")`.
- Return contextual, actionable errors for user-controlled inputs. Do not panic
  on malformed files or SQL.
- Use blocking workers for synchronous filesystem or footer work that could
  stall the async runtime.
- For local Parquet Open, keep the producing Worker's
  `parquet_adapter.rs` as the adapter to the leaf-owned
  `ParquetCaptureControl`. Hot loops use cheap `check_live`; publish progress
  in completed Row Group units. Cancellation drain clears live resource guards
  while preserving completed work and delivered-byte counters. A standalone
  Parquet Session uses its frozen Worker read policy and retained headroom;
  whole-table children keep their owning table's budget. Count every actual
  Page-header read-ahead byte, including payload or following-header bytes,
  toward metadata-source reads; the parser's `headerBytes` is a different count.
  When changing capture or accounting, read the 2026-09-06 follow-ups
  in [ADR-0051](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#implementation-follow-up-on-2026-09-06)
  and [ADR-0052](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#implementation-follow-up-on-2026-09-06)
  for read reservation/settlement, frozen headroom, and remaining limits. The
  retained-subject/source split and descriptor-bound local Live Reads remain
  pending; a prepared Query binding alone does not implement them.
- Preserve the exact executed physical-plan `Arc` when collecting terminal
  metrics. A separately rebuilt plan is not equivalent evidence.
- Keep Page-header scanning, inline value decoding, and Page Detail parsing
  behind the focused `parquet_inspection` module. Do not turn format-native Page
  semantics into a generic cross-format structure interface without a second
  real adapter.
- The private Page-header scanner currently uses the deprecated Parquet 58.4
  `format::PageHeader` API with `thrift 0.17`; parquet-rs plans removal in 59.
  Replace and revalidate the private scanner on upgrade without leaking its
  header representation through either command contract.
- Keep the Tauri command facade small. Move substantial new parsing or query
  behavior into focused modules rather than indefinitely growing `lib.rs`.
- Add or update Rust tests for Workspace enumeration/activation bounds,
  metadata and physical Page parsing, Page/inline-data paging and limits,
  unavailable row mapping, execution semantics, bounded capture, and
  serialization contracts.

## Frontend conventions

- Keep TypeScript strict and avoid `any`.
- Keep shared frontend contracts in `src/types.ts`; keep plugin-private DTOs and state types in the producing plugin module.
- Keep `src/mockData.ts` structurally compatible with normalized native data.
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
- New appearance behavior must work in system, light, and dark modes.
- Large tables and Raw plan text must retain paging or virtualization.
- Preserve keyboard access, visible focus, meaningful labels, and appropriate
  ARIA metadata when changing interactive controls.
- Keep Tool Dock transitions behind the pure ADR-0034/ADR-0035 layout interface. React
  adapters render its projection and dispatch its fixed intents; they must not
  recreate placement rules or route Tool moves through the Workspace reducer.
- Use the ADR-0075 Account Grid for the default format's structured evidence:
  identity, declared coverage, provenance and bounded collection windows. Query
  and Plan retain their full-bleed presentation. Complete plugins own their
  declared private File/Run pages; source-only views need not fabricate an
  Account Grid or unavailable evidence. Keep private DTOs and domain labels local.

## Standard commands

Run commands from the repository root unless the command changes directory.

Install locked frontend dependencies:

```bash
bun install --frozen-lockfile
```

Start the native development application:

```bash
bun run dev
```

Build and type-check the frontend:

```bash
bun run build
```

Validate the Semantic Mark source graph and confirm its generated outputs are
current, or regenerate them after editing `design/icon-system/`:

```bash
bun run marks:check
bun run marks:write
```

Verify Rust from the repository root. The root manifest is the authoritative
workspace-member list, including every format leaf and the `src-tauri` adapter:

```bash
cargo fmt --all -- --check
bun run icon
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Generate a disposable fixture without overwriting the tracked file:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Regenerate `test-data/prisena-demo.parquet` only when a task explicitly
changes the canonical fixture.

## Verification matrix

During rapid development the automated suite is unit-level: in-crate
`#[cfg(test)]` modules and the Bun suite under `tests/`. Rust integration-test
targets (`crates/*/tests/`, `src-tauri/tests/`), the plugin package conformance
lane, the Silo lane and the GitHub Actions workflow were removed on 2026-09-26,
and no check runs remotely. Add new coverage as unit tests unless the owner asks
for an integration lane.

| Change | Minimum verification |
| --- | --- |
| Documentation only | Check facts, commands, relative links, and `git diff --check` |
| TypeScript, React, i18n, theme, or CSS | `bun run build` and browser visual smoke test |
| Rust metadata or query code | Rust format, unit tests, and Clippy |
| Tauri command, payload, or capability | All frontend and Rust checks plus native smoke test |
| Fixture generator or tracked Parquet | Generate and smoke-query a disposable fixture; run Rust checks |
| Offline Generator | Run the Rust writer and Worker unit tests, frontend/native Generator checks, and offline `.app` smoke; verify ORC/Hudi Generate Functions and helper resources are absent while their Open/Query unit tests still pass |
| Paimon table inspection, containment, or query code | Rust format, unit tests including the containment and adversarial-fixture cases, and Clippy; native smoke test (below) before any release claims Paimon support |
| Iceberg, Delta, or Hudi table inspection/query code | Format-leaf and Worker unit tests, Rust format/locked workspace tests/Clippy, strict frontend decoder and Account Grid tests, and Browser Mock; additionally require a real S3-compatible remote gate (the Silo lane was removed on 2026-09-26), native WKWebView, signing/notarization, and shipping-exclusion gates to pass before a remote or release claim |
| Tracked fixtures under `test-data/paimon/` | Regenerate only through the reference Java Paimon/Spark pipeline in `docs/research/paimon-snapshot-correctness-verification.md`; do not hand-edit tracked Avro/ORC bytes |
| Dependency or lockfile | Locked build/tests; review manifest and lockfile together |
| Cross-stack behavior | All automated checks and the native workflow below |

The current native workflow and receipt-specific limits are in
`docs/LOCAL_ACCEPTANCE.md`. Apply the relevant default/variant cases there:
source selection and exact revision, scoped File/Run state, explicit live reads,
Query/Generate, concurrent plugins/owners, cancellation/failure/retry, Tab/window
movement, and final teardown. Use explicit development configurations for
non-default formats. Re-run native checks when bridge/backend behavior changes;
source comments and documentation alone do not create a new native acceptance.

## Git and generated artifacts

- Preserve `bun.lock` and the root `Cargo.lock`; this is an application, not a
  published library.
- Do not commit `node_modules/`, `dist/`, the root `target/`, `src-tauri/target/`,
  `src-tauri/gen/`, `src-tauri/icons/`, environment files, logs, or
  macOS metadata.
- `test-data/prisena-demo.parquet` is an intentional tracked fixture, and
  `test-data/paimon/` is an intentional tracked fixture set alongside it. The
  nine reference-written clean tables, the derived `showcase_pk_dv`, and the
  three adversarial tables are governed by `test-data/paimon/SHOWCASE.md`,
  `tools/paimon-fixtures/`, and `build-adversarial-fixtures.py`.
- Binary fixture changes must be intentional, reproducible from the tracked
  generator, and described in the change summary. The Paimon warehouse
  fixtures are reproducible only from the Java Paimon/Spark pipeline in
  `docs/research/paimon-snapshot-correctness-verification.md`, not from a
  Rust example; do not hand-edit their tracked Avro/ORC bytes.
- Do not hand-edit generated Tauri schemas or build output. The application
  icon's tracked source is `src-tauri/AppIcon.icon/`; change that document, not
  compiled files under `src-tauri/icons/`.
- `src/buildSelection.ts`,
  `src/formats/frontend/bundled.generated.ts`, and
  `src-tauri/resources/format-plugins/formatPluginStartup.generated.ts` are
  generated from the Rust contract plus `plugins/formats/*/plugin.json`.
  The same generator owns `src/formats/generator/bundled.generated.ts`,
  `src/formats/frontend/plugins.generated.ts` and
  `crates/prisena-default-worker/src/plugin_factories.generated.rs`.
  Change the declarations/contract, run `bun run format-plugins:write`, and
  commit all generated outputs together; `bun run format-plugins:check` fails
  on drift. The complete page/state/I/O module migration of the development
  formats remains pending under ADR-0150.
- `src/generated/semanticMarks.ts`, `src/generated/semanticMarks.css`,
  `design/icon-system/audit.json` and `design/icon-system/specimens.html` are
  tracked generated outputs of `scripts/semantic-marks/compile.ts`. Change the
  source graph under `design/icon-system/`, run `bun run marks:write`, and
  commit the regenerated files together; `bun run marks:check` and the
  registry test fail on drift.
- Never commit secrets or machine-specific credentials.
- Preserve unrelated user changes and keep changes focused.

## Documentation synchronization

- `README.md` owns the quick start, current capability summary, and limitations.
- `docs/PRODUCT_MAP.md` owns product scope, completed slices, deferred work, and
  milestone ordering.
- `docs/ARCHITECTURE.md` owns module interfaces, command contracts, state
  lifetime, collection/length limits, and security assumptions.
- `docs/APP_ICON_SPEC.md` owns the application icon: composition, geometry,
  layer split, appearances, palette, source and build contract, and the
  acceptance gate. It is a specification, not a description of current
  behavior.
- `docs/SEMANTIC_MARK_SYSTEM.md` owns every other mark: the source graph under
  `design/icon-system/`, the namespaces and what each may spend, Render
  Profiles, colour derivation, bindings, the compiler's rules and generated
  outputs, the product seams that read them, the gates, and the implementation
  handoff. A change to a mark's meaning, Semantic Role or Color Owner is a new
  decision record, not an edit there.
- `CONTRIBUTING.md` owns setup, checks, and review workflow.
- `SECURITY.md` owns the threat model, known risks, and release blockers.
- `docs/decisions/` contains immutable decision bodies. Supersede an accepted
  decision with a new record. A later accepted ADR may add or replace a
  prominent status/supersession preface that links the new record; preserve the
  original context, decision, consequences, alternatives, and revisit body
  verbatim. Never silently rewrite rationale or history.

Update documentation in the same change when modifying prerequisites, commands,
native payloads, table names, query semantics, data limits, supported sources,
persistence, Tauri capabilities, network reach, CSP, or fixture structure.
Always distinguish implemented behavior, mock behavior, proposed behavior, and
explicitly deferred behavior.

## Prohibited shortcuts

- Do not use the browser mock path to claim native integration is verified.
- Do not fabricate plans, metrics, index states, batch totals, or source
  revisions in the native path.
- Do not call the Paimon open-time containment gate a sandbox, and do not
  describe ORC/Avro data-file drill-in as unsupported or as Parquet-shaped;
  the implemented application preserves native hierarchy while ADR-0066's
  release gate remains a separate unpassed claim.
- Do not bypass read-only SQL restrictions or file-revision validation.
- Do not send complete unbounded datasets or Arrow buffers to the WebView.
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
