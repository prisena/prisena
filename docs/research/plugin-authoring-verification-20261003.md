# Plugin authoring verification, 2026-10-03

Phases 3a and 3b of the [reliability plan](plugin-reliability-plan-20261002.md).
This record distinguishes automated coverage from native acceptance.

## Bounded Document helpers

Based on `f0ef1fc4` (PR #557). Parquet and development CSV now share only UTF-8
truncation and the ordered-prefix JSON row collector. Format-specific cleaning,
tree depth, parent identities, coverage and warnings remain in the adapters.
The row allowance counts encoded rows and one separator per row; it is not the
whole page/response allowance.

Five helper regressions cover Unicode boundaries and tiny bounds, escaped JSON
byte accounting, exact count/byte limits, prefix preservation after a shortfall,
and serialization refusal. `bun run default-worker:check` passed the complete
feature surface, dependency graph, selected-plugin checks/tests and strict
Clippy. `cargo fmt --all -- --check` and `git diff --check` passed. Independent
review found no blocking behavior or tree-structure regression. No declaration,
wire type, dependency, permission or canonical fixture changed.

Native follow-up is pending: the updated Worker was built and copied into the
isolated smoke bundle, but macOS locked before the UI could be opened. Earlier
phase 2b native checks predate this helper refactor and are not new acceptance
for it. Complete Schema and Preview inspection after unlocking before merging.

## Operation conformance

Built on the bounded-helper slice. The fixture table must exactly cover each
compiled callable operation key and class; Control recognition is checked
separately. Valid requests assert semantic content from Open, Schema/structure
projections, Preview, Page detail and Query. Generate writes the real SF 0.001
region table into a temporary destination and reads back five rows including
AFRICA. Requests use actual adapters, gRPC runtime and Host ownership; fetch and
decode happen before acknowledgement. There is no post-claim payload fetch.

The Host test module now also compiles without Query. Query-only cases remain
feature-gated; retained projection failure coverage still runs without Query.
This adds no production handler, registration authority, wire change, recording,
integration-test target or CI workflow. `bun run default-worker:check` passed every supported selection, including
no Query, individual plugins, Generate and test controls; rustfmt and strict
Clippy passed. The full development selection passed 72 tests with the existing
recording test ignored. These are in-process tests, not spawned-process
or WKWebView acceptance; the outstanding helper smoke remains separate.
