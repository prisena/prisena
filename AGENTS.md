# Prisena Agent Guide

This file applies to the standalone repository rooted at this directory and is
the complete project-specific guide. The repository lives directly under the
owner's `~/Source` directory and does not inherit instructions from an enclosing
source repository.

## Agent skills

### Issue tracker

Issues and PRDs are tracked in GitHub Issues for `prisena/prisena`. See
`docs/agents/issue-tracker.md`.

### Triage labels

Triage uses the five canonical labels without overrides. See
`docs/agents/triage-labels.md`.

### Domain docs

Domain documentation uses a single-context layout. See
`docs/agents/domain.md`.

## Repository scope

- This directory is an independent Git repository under `~/Source`.
- Run Git commands from this repository root. Before a commit, verify the root
  with `git rev-parse --show-toplevel`.
- Keep project changes inside this repository unless the user explicitly names
  another source tree.
- `src-tauri/Cargo.toml` targets the published crates.io DataFusion `54.1.0`
  release. `src-tauri/Cargo.lock` fixes the exact resolved application graph.
  Do not replace this dependency with a local path or Git revision without an
  explicit dependency-policy decision.
- The application currently targets macOS only.
- Do not commit or push unless the user explicitly requests it.

## Product scope

The current product is a local, single-file inspection prototype:

1. Open one local `.parquet` or `.pq` file.
2. Inspect its footer, schema, Row Groups, and Column Chunks.
3. Register it in DataFusion as the fixed read-only table `data`.
4. Fully execute one query at a time.
5. Display logical, physical, and terminal-metrics plans, a bounded result
   preview, and bounded Arrow batch summaries.

Directory datasets, remote sources, saved Run history, query cancellation,
graphical plan DAGs, packaging, signing, and settings persistence are out of
scope until a recorded product decision adds them.

Never describe the repository as production-ready or as an official Apache
project. Keep prototype limitations visible in user and developer documentation.

## Module map and seams

Use these terms consistently in architecture work: **module**, **interface**,
**implementation**, **seam**, and **adapter**.

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Workbench state | `InspectorData` and `InspectorActions` in `src/types.ts` | Own one in-memory UI session and user actions |
| Source adapter | `inspectorApi` in `src/api.ts` | Normalize either Tauri command payloads or browser mock payloads |
| Native inspection | Four registered Tauri commands in `src-tauri/src/lib.rs` | Own file access, metadata paging, query execution, and evidence capture |
| Presentation | `src/components/` | Render typed state without inventing evidence |
| Theme and language | `src/theme/` and `src/i18n/` | Own semantic appearance and static UI copy |

Keep interfaces small and put complexity behind them. Do not introduce a
production remote-source or persistence seam until a second real adapter is
being implemented. The browser mock is a visual-development adapter, not proof
that a production remote seam exists.

## Architecture invariants

- `src/api.ts` is the frontend/native seam. Native command payloads enter the
  frontend as `unknown` and are normalized there.
- Browser execution is mock-backed visual preview only. Never present it as
  evidence from a real Parquet file or DataFusion execution.
- The Tauri backend owns native file access, Parquet metadata, DataFusion
  execution, Arrow arrays, and in-memory native state.
- Do not transfer unbounded result row sets or full Arrow arrays into the
  WebView. Transfer count-limited summaries or paged windows.
- Row Groups and Column Chunks remain paged. The backend caps a requested page
  at 500 items; the UI currently requests 100.
- Query output is fully drained so total rows, total output batches, and
  terminal metrics are real.
- The WebView retains at most 500 result rows and 64 batch summaries. A cell is
  truncated to 4,096 characters. Limit changes require tests and documentation.
- Only one query executes at a time.
- SQL remains read-only. Preserve `SQLOptions` protections against DDL, DML,
  and non-query statements.
- Every metadata and query command rejects a selected file whose size or
  modification time changed after opening.
- A source revision is an identity derived from canonical path, size, and
  modification time. Do not describe it as a content digest.
- Column/Offset index and Bloom-filter contracts reserve distinct `Loaded`,
  `NotLoaded`, and `NotPresent` states. The current native implementation emits
  only `NotLoaded` or `NotPresent`; do not claim content was loaded.
- External Parquet Column Chunk files are not followed by this prototype.
- Query result rows use row- and cell-limited JSON over the Tauri interface. Do
  not label the current transport as Arrow IPC or as having a total byte cap.
- Current collection limits bound item counts and individual result cells, not
  total response bytes. Schema text, plan text, SQL, metadata strings, and
  result width still need an overall payload budget; do not claim a hard IPC
  byte bound.
- Keep the Tauri command and capability surface minimal. New commands must be
  registered explicitly and receive only the permissions they need.
- Do not add network access, shell/process execution, broad filesystem access,
  telemetry, or persistence without an explicit scope and security review.
- If external content is introduced, define and enforce a CSP before loading
  it. The current `csp: null` is a documented prototype limitation.

## Backend conventions

- Rust edition is 2024; the minimum Rust version is 1.88.
- Format with rustfmt and treat every Clippy warning as an error.
- Tauri payload structs use `serde(rename_all = "camelCase")`.
- Return contextual, actionable errors for user-controlled inputs. Do not panic
  on malformed files or SQL.
- Use blocking workers for synchronous filesystem or footer work that could
  stall the async runtime.
- Preserve the exact executed physical-plan `Arc` when collecting terminal
  metrics. A separately rebuilt plan is not equivalent evidence.
- Keep the Tauri command facade small. Move substantial new parsing or query
  behavior into focused modules rather than indefinitely growing `lib.rs`.
- Add or update Rust tests for metadata parsing, paging, execution semantics,
  bounded capture, and serialization contracts.

## Frontend conventions

- Keep TypeScript strict and avoid `any`.
- Keep shared frontend contracts in `src/types.ts`.
- Keep `src/mockData.ts` structurally compatible with normalized native data.
- Use React function components and hooks. Keep state ownership in `App.tsx`
  unless a deeper module clearly improves locality.
- Put all static React UI copy in the typed catalog under `src/i18n/`.
- Do not translate or rewrite source paths, schema values, plans, metrics,
  warnings, or backend errors that are inspection evidence.
- Format numbers, byte sizes, and durations through the i18n formatters.
- Use semantic CSS tokens. Accent colors must remain separate from success,
  warning, evidence, and coverage semantics.
- New appearance behavior must work in system, light, and dark modes.
- Large tables and plan text must retain paging or virtualization.
- Preserve keyboard access, visible focus, meaningful labels, and appropriate
  ARIA metadata when changing interactive controls.

## Standard commands

Run commands from the repository root unless the command changes directory.

Install locked frontend dependencies:

```bash
bun install --frozen-lockfile
```

Start the native development application:

```bash
./run-prototype.sh
```

Build and type-check the frontend:

```bash
bun run build
```

Verify Rust:

```bash
cd src-tauri
cargo fmt --all -- --check
cargo test --lib --locked
cargo clippy --all-targets --locked -- -D warnings
```

Generate a disposable fixture without overwriting the tracked file:

```bash
cd src-tauri
cargo run --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Regenerate `test-data/prisena-demo.parquet` only when a task explicitly
changes the canonical fixture.

## Verification matrix

| Change | Minimum verification |
| --- | --- |
| Documentation only | Check facts, commands, relative links, and `git diff --check` |
| TypeScript, React, i18n, theme, or CSS | `bun run build` and browser visual smoke test |
| Rust metadata or query code | Rust format, unit tests, and Clippy |
| Tauri command, payload, or capability | All frontend and Rust checks plus native smoke test |
| Fixture generator or tracked Parquet | Generate and smoke-query a disposable fixture; run Rust checks |
| Dependency or lockfile | Locked build/tests; review manifest and lockfile together |
| Cross-stack behavior | All automated checks and the native workflow below |

Native smoke workflow:

1. Open `test-data/prisena-demo.parquet`.
2. Visit Overview, Schema, Row Groups, and Columns.
3. Page through metadata where applicable.
4. Execute a read-only query against `data`.
5. Confirm logical, physical, and terminal-metrics plans.
6. Confirm result totals, bounded preview rows, total batch count, and Arrow
   batch summaries.
7. Check for WebView console errors.

For layout or theme changes, inspect the normal `1440 x 920` window and the
minimum `1080 x 700` window in both light and dark modes.

## Git and generated artifacts

- Preserve `bun.lock` and `src-tauri/Cargo.lock`; this is an application, not a
  published library.
- Do not commit `node_modules/`, `dist/`, `src-tauri/target/`,
  `src-tauri/gen/`, `src-tauri/icons/icon.png`, environment files, logs, or
  macOS metadata.
- `test-data/prisena-demo.parquet` is an intentional tracked fixture.
- Binary fixture changes must be intentional, reproducible from the tracked
  generator, and described in the change summary.
- Do not hand-edit generated Tauri schemas, the generated development icon, or
  build output.
- Never commit secrets or machine-specific credentials.
- Preserve unrelated user changes and keep changes focused.

## Documentation synchronization

- `README.md` owns the quick start, current capability summary, and limitations.
- `docs/PRODUCT_MAP.md` owns product scope, completed slices, deferred work, and
  milestone ordering.
- `docs/ARCHITECTURE.md` owns module interfaces, command contracts, state
  lifetime, collection/length limits, and security assumptions.
- `CONTRIBUTING.md` owns setup, checks, and review workflow.
- `SECURITY.md` owns the threat model, known risks, and release blockers.
- `docs/decisions/` contains immutable decision records. Supersede an accepted
  decision with a new record; do not silently rewrite history.

Update documentation in the same change when modifying prerequisites, commands,
native payloads, table names, query semantics, data limits, supported sources,
persistence, Tauri capabilities, network reach, CSP, or fixture structure.
Always distinguish implemented behavior, mock behavior, proposed behavior, and
explicitly deferred behavior.

## Prohibited shortcuts

- Do not use the browser mock path to claim native integration is verified.
- Do not fabricate plans, metrics, index states, batch totals, or source
  revisions in the native path.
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
