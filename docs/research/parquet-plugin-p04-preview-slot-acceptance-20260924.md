# P04 private Preview slot: focused local acceptance (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet plugin now retains both Page Detail and data Preview in the same
Workbench-owned, producer-qualified File-Tab slot. Its compiled registration
owns validation, transitions and shared Tool projections. Other plugins and
table-owned Parquet children keep the development-format adapter.

The default macOS arm64 development application built with receipt
`4c2e25b08772e479f49412122ad50836987fd16ea05af035db1a481713e6adcd`;
staged-package verification passed. The production frontend build, generated
asset/import checks and all 15 selected frontend bundle profiles passed.
The full local Bun suite passed 2,000 tests with 0 failures, using macOS timing
permission for its build-harness test. The optional full development Worker
graph check was not repeated at roughly 4.5 GiB free disk; the default
selected Worker and application built.

After restarting that exact native WKWebView build, the repository's
`test-data/prisena-demo.parquet` opened with its Worker ready. Overview data
Preview showed 0–49 of 6,000 logical rows and advanced to 50–99. Navigation
through Row Group #0 and the `vendor_id` Column Chunk to Page #1 replaced
that Preview scope. Page Introspect showed the Physical entries Tool with 100
retained of 128 entries. Page data Preview then showed 0–49 of 128 and
advanced to 50–99. The remaining Session structural state, private File
routes, multi-Session/Editor matrix and release performance gates are tracked
separately in #455 and P09.
