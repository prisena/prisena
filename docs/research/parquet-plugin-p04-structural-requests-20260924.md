# P04 private structural requests: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet producer now owns the request state and transitions for Row Group,
Column Chunk and physical Page windows, including independent Outline
lanes. The plugin validates request identity and exact route before a
terminal update, bounds retained evidence, cancels route-owned Page work
after navigation, and drops pending work on Session close or Worker loss.
The complete producer rejects unrelated table metadata actions instead of
falling through to the legacy reducer. Table-owned Parquet children retain
their table Session's original adapter and request lanes.

The default macOS arm64 development application built with receipt
`fcd160672b784ada0fc916b120758573a1344eb933ade883662aa3bc9c6ea88b`;
staged-package verification passed. Production frontend build, generated
asset/import checks and all 15 selected frontend bundle profiles passed.
The full local Bun suite passed 2,013 tests with 0 failures, using macOS
timing permission for its build-harness test.

The full development-format Worker check first exposed an ORC test using a
Host Job ID at the Worker polling layer. Its isolated fix merged as #467;
all five focused ORC Worker tests passed. The next run reached a Clippy
`items_after_test_module` failure in `parquet_source.rs`. Its isolated fix
merged as #468. A full Worker script rerun after both fixes passed its
feature closures, all selected format checks, warnings-denied Clippy and
test matrix, with 60 successful test-result groups and a final graph-valid
message. GitHub Actions
checks on these PRs did not start because of the account billing/spending
limit, as shown by the run annotation.

The Mac remains locked, so native WKWebView structural-request presentation
on this exact candidate is pending. Private File routes, minimal Open payload
and the final P04/P09 native/performance matrix remain separate work.
