# P07 deferred heavy Parquet pages, 2026-09-25

> **Later result, 2026-09-26:** P09's [native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> measured cold/warm startup and Open, and exercised Plan, Arrow and Generate
> first use plus a separate one-shot Plan failure/Retry bundle. The unmeasured
> statement below describes this dated P07 checkpoint.

**Status:** [#492](https://github.com/prisena/prisena/issues/492) is
implemented and accepted on ordinary automated tests and build evidence. On
2026-09-25 the owner waived the native gates: the WKWebView
File/Tool/Run/Generate checks and the cold/warm startup and first-use
samples. Those samples were **not measured**. This record therefore claims no
startup or interaction speedup, only the build facts below. P08 has no
measured cost to act on and remains unstarted. P09 keeps the native matrix.

## What is deferred, and why

The P02 build facts were measured again at this change's base (`main@f5bdd64`),
using Rollup's rendered module sizes (before minification). The initial chunk
held 232,788 bytes of Plan, Run and Generator presentation code. They split
as follows:

| Subtree | Rendered bytes in initial chunk | Decision |
| --- | --- | --- |
| Plans page: `PlanPane` with Map, Profile, compare, Raw views and their models (16 modules) | 155,543 | **Deferred** |
| Generate Tab page: `GenerationTabPage` | 17,207 | **Deferred** |
| Arrow page (inside `RunAccountPages`) | about 4,000 of 15,854 | **Kept eager** |
| Generator sidebar and format options | 25,442 | Kept eager: the Generate activity's entry point, sharing format options with the sidebar |
| Plan inspector context, `planModel`, `PlanNodeInspector` | 13,589 | Kept eager: the Outline needs the synchronous Plan inspection projection |

The Arrow page is kept eager because the evidence does not support a split.
Its unique code is small, and every dependency is already shared with the
eager Run Summary and Run Result views. A separate chunk would add a request
without removing measurable startup work.

## Mechanism

- **Loader.** `deferredPresentationModule(() => import(...))` shares one
  import across every mount. The call is annotated as pure, so an unselected
  view is dropped from the bundle. `DeferredPresentation` renders a loaded
  module synchronously. Otherwise it suspends to one bounded status line: a
  role-status, busy, localized message whose spinner stops under reduced
  motion.
- **Contract.** `render` is a component type, so a deferred wrapper passes
  the unchanged synchronous validator. The default and verifier plugins
  declare `DeferredGenerationTabPage`, and the default plugin's Plans page and
  the legacy Run branch render `DeferredPlanPane`. Declarations, capability
  validation, Run-page admission and Outline Plan inspection stay
  synchronous.
- **Failure.** A failed import rejects with a fixed, value-free error and
  reaches the nearest File, Run or Tool boundary. A new Generate boundary
  gives Generate Tabs their own local failure surface. The failure is
  retained, so a re-render does not loop through new imports. Only *Retry
  display* reopens every failed import before re-rendering.
- **Scope.** The loader keeps no Workspace, Session, Tab or Run scope. A view
  closed or moved while its chunk loads publishes nothing, and a later mount
  renders only its own current props. Immutable Run evidence and producer
  binding are unchanged.
- **Preloading.** The Workbench preloads the selected deferred chunks after
  its first paint, as it already does for the SQL editor. An Editor Window
  preloads them before connecting a moved Tab. Preloading never rejects;
  failures surface only where the view renders.

## Build evidence

These are production Vite builds (minified size, gzip in parentheses) of
`main@f5bdd64` against this change. Module counts are Rollup modules in the
initial chunk.

| Profile | Initial chunk before | Initial chunk after | Deferred chunks after |
| --- | --- | --- | --- |
| Default (`parquet`) | 1,832.71 kB (490.67 kB), 366 modules | 1,751.44 kB (469.80 kB), 353 modules | `PlanPane` 73.50 kB (20.19 kB); `GenerationTabPage` 9.59 kB (2.81 kB) |
| A+B (`parquet-verifier-development.json`) | 1,842.49 kB (493.16 kB), 368 modules | 1,761.22 kB (472.28 kB), 355 modules | same two chunks |
| Preview without Query | 1,760.97 kB (471.92 kB), 351 modules | 1,687.76 kB (452.85 kB), 337 modules | `PlanPane` 74.30 kB (20.46 kB), reachable only from the development-format Run branch; no Generate chunk |

In the default and A+B builds, the initial chunk loses 81.27 kB minified and
20.9 kB gzip. In the Preview-without-Query build it loses 73.2 kB and 19.1 kB
respectively.

The selected-bundle audit now asserts two things in all 18 profiles:

- the deferred Plan and Generate modules never enter the initial chunk;
- they are still emitted whenever Query or Generate is selected.

Styles are unchanged: `plan.css` and `generator.css` remain global.

## Verification

- **Frontend tests.** `bun test tests` passed 2,048 tests across 179 files
  with 0 failures. The new `deferred-presentation` tests cover:
  - bounded pending content;
  - a shared single import;
  - that no scope is retained across a pending mount;
  - value-free failure retention;
  - explicit retry reopening the import;
  - the display boundary's retry path;
  - deferred Generate declarations.

  Server-render shell tests preload the deferred views before asserting
  loaded pages, and the P05 old-Run tests stay green.
- **Build gates.** `bun run build`, `bun run frontend-selection:check` (18
  profiles) and `bun run plugin-imports:test` passed.
- **Insertion/removal gate.** `node scripts/ci/check-parquet-plugin-insertion.mjs`
  passed with the new dynamic chunks. The default build and the build with
  the probe removed emitted identical asset inventories, including the
  deferred `PlanPane` and `GenerationTabPage` chunks.
- **Browser Mock.** Browser Mock (`bun run dev:browser`) fetched both
  deferred modules after the first paint. A seeded Run's Plans page then
  rendered, with Outline Plan inspection and Run Result rows, and no console
  error. Browser Mock is presentation evidence only.

## Not measured

- Native WKWebView File/Tool/Run/Generate checks.
- Native chunk-load failure and retry. WebKit's module-map caching of a
  failed module fetch was not exercised.
- At least 5 cold and 20 warm startup samples, first-use latency, and
  confidence intervals on the A+B candidate.

The owner waived all of these on 2026-09-25. They remain inputs to P08's
go/no-go and to P09's final native matrix.
