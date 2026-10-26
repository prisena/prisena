# Session Query catalogs: scoped verification — 2026-10-26

This verifies the neutral binding, Document and presentation candidate under
[Proposed ADR-0219](../decisions/0219-bind-session-query-catalogs-with-qualified-relations.md).
The generic executor receives bounded owned relations from one Session and
retains its actual TaskContext, original funding, aggregate source guard,
drain and final-account rules. It introduces no DuckDB declaration, dependency,
reader or row capability. The [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md) retains
the later application and native gates.

## Source cohorts

The original component `3a2b6fe4` started from `7c451f22`; its focused
SDK/Query/Worker results remain historical in the plan. Rebased source
`f21c4ee4d3c7cb9a618c8cb60b01772afa9864cd` includes merged P2a/P2b baseline
`3b216dc4` and Hudi compatibility fields. All seven native declarations retain
their absent lease policies and legacy Query layouts. Accepted ADR-0216/0217
bodies and the merged Host/source implementation are unchanged.

The subsequent UI-only source
`48f9af75fee6a601f8dabec8e2dbd3e0eb9413af` changes two files, six additions
and one deletion. The catalog modifier gives the relation-name list its own
scroll region; the caption and pager remain visible. Raw identifier values,
page sizes and legacy help semantics stay unchanged. Its source hashes are:

| File | SHA-256 |
| --- | --- |
| `QueryViews.tsx` | `845ea01b36fa76c1cf5e93a8abe3c52fb9d18de2d480cd3d17ff9d72edd1b7ec` |
| `query-run.css` | `61371ae7d9f07ce953e6ef4032568f6d5958738804821d5eaba1d22745c9ad20` |

## Automated evidence

On `f21c4ee4`, locked workspace tests pass 1,814 with 28 ignored across 71
suites; all-target strict Clippy passes. The first attempt stopped before
tests because ignored `AppIcon.png` had not been generated. Normal icon setup
preceded the successful run; that setup nonpass is preserved. The UI-only
follow-up changes no Rust source and is not described as another Rust run.

On `48f9af75`, the full frontend suite passes 2,416 tests with 37,694 assertions
across 210 files. Typecheck, import boundary, frontend bundle/no-recordings
and 17 frontend selections pass. The focused 117 tests/836 assertions are a
subset, not an additional total. The existing large-chunk advisory remains.
The rebase checks separately passed contract 50, model 67, schema 6, generator
16/298 assertions, 98 schemas/two wire outputs and 13 plugin outputs. No fresh
Rust or Worker matrix is inferred from frontend checks.

## Actual browser evidence and corrections

The original ignored fixture lacked the production workarea parent, producing
a zero-height editor. It was corrected with the real layout class and positive
height assertions. Its earlier overflow/focus-identity assertions do not
qualify visible-editor behavior. The original fixture snapshots are retained.

Actual Chrome testing at whole viewport 400×270 then found a real defect on
`f21c4ee4`: Escape followed by Enter focused Next tables at y922–948, outside
the visible dialog y51–262.5. The exact red JSON/JPEG is retained. Service and
stale-tab binding timeouts were separate tooling failures; they establish no
product or OS-lock conclusion.

After the UI correction, a fresh in-app browser passes all 12 cases:
65-relation and empty catalogs × System/Light/Dark × actual 400×270 and default
1280×720 viewports. Read-only geometry confirms viewport and positive page
sizes. Enter autofocus, Shift+Tab/Tab, visible caption/pager, 32→32→1 windows,
disabled final Next, Escape focus return and no horizontal overflow pass.
System resolves to Light under the observed preference; no OS setting or
window/media API was spoofed. The older normal Chrome viewport was 2560×1323
and is not relabelled as this in-app run.

Raw evidence is retained locally under
`.scratch/p3-query-catalog/browser-visible-focus-final/` (12 JPEGs, case JSON
and hash manifest), copied from `/private/tmp/prisena-p3-visible-focus-final/`.
Earlier red facts and corrected-fixture history stay beside it. The owned
in-app tab was closed and its viewport reset. The verified owned Vite listener
was stopped; port 1443 has no listener. No unrelated browser process was killed.

The browser fixture reads no source and executes no Query. A native
SchemaQualified DuckDB workflow belongs to P5; the observations above grant
no new native reader authority.

## Completed earlier integrated cohort

Clean source `800ff94dc312d339bc627c375fbeded57798dd49` subsequently passes
the canonical 30-selection Worker matrix: 54 suites, 2,085 passed, zero failed
and 289 ignored. All 42 Cargo test commands, graph checks and strict checks
finish successfully. The first matrix attempt stopped at its own 4 GiB disk
guard after 31 suites (630 passed, 50 ignored); that incomplete attempt remains
a nonpass. The successful retry retires only the exact executable named by a
fully successful Cargo test command, after exclusive existing Cargo locks and
an absence-of-open-process check. It uses no age/glob deletion or source,
feature or graph substitution. The exact-output cleanup ledger records 42
retirements; `.scratch/p3-matrix-800-summary.json` binds counts and log hashes.

The fresh signed native pair at that same clean source has Host SHA-256
`40c78b4e7ac892b8a34fb6ba5f364458e5199dc43ae73dbbf3396fbd49366a89`
and Worker SHA-256
`aff38624496fbcf57270bfcac6e26a9c9f6ee50875fabcfbae7c209f6483e18b`.
Actual native Open observes 6,000 rows/12 Row Groups and Preview 0–49. Queries
observe COUNT(data)=6,000 (25 ms, four plan phases/255 metric observations),
COUNT(row_groups)=12 (18 ms), four public information-schema bindings (20 ms),
and data CROSS JOIN row_groups=72,000 (19 ms) with actual tablesRead
`data,row_groups`. Closing File preserves the retained Run result; closing all
four Runs changes the same live Host/Worker's source descriptors from one to
zero. Ordinary Cmd+Q removes both processes and the exact Worker scratch
(dev 16777232, ino 537462881). Pair/process/FD and UI observations are retained
under `.scratch/p3-native-20261026/`. The earlier chooser history mismatch was
noticed before Open and corrected by verifying the intended disposable path;
it is not counted as a successful Open. Independent Standards and Spec reviews
of this cohort report zero actionable findings.

## Current Paimon coexistence integration

The candidate is now rebased onto main `2e3697e8`, which adds the independent
Paimon metadata work [#749](https://github.com/prisena/prisena/pull/749) and
[#774](https://github.com/prisena/prisena/pull/774). The Paimon plugin keeps its
metadata-only scope, absent lease policy and legacy Query layout. Its Overview
constructors explicitly omit catalog hints; its retained-overview audit also
refuses an unexpected catalog so new owned allocations cannot bypass that
audit. Official generation combines all eight native declarations and 100
Rust-owned schemas. Accepted ADR-0216/0217 bodies and the merged Host/source
implementation remain unchanged.

The completed `800ff94d` matrix/native results are historical qualification of
that source, not of this later integration. Current full workspace/strict,
34-selection Worker matrix, frontend and paired native regressions remain
required. ADR-0219 stays Proposed until those gates complete. No result in this
record establishes application DuckDB rows or a SchemaQualified native reader.
