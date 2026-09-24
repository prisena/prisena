# P04 private Column Chunk window: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet producer now retains its route-owned Column Chunk page and bounded
column-path labels in the owner-held private Session slot. The shared
`metadata.columnChunks` and `metadata.columnPaths` maps stay empty for that
producer; the owner read seam projects the private evidence to existing
File, Outline and scoped I/O consumers. Outline disclosure can add labels
without replacing the route page. A same-subject Row Group reload clears
the route page while retaining those labels. Table-owned Parquet children
continue through their table Session's shared reducer and windows.

The exact default macOS arm64 development application built with receipt
`1c37283525e775a46993147d40aafd494209b922ad2f957d51fba30ee747b1a4`;
staged-package verification passed. The production frontend build,
generated asset/import checks and all 15 selected frontend bundle profiles
passed. The full local Bun suite passed 2,005 tests with 0 failures, using
macOS timing permission for its build-harness test. The optional full
development Worker graph check was not repeated at roughly 3.0 GiB free
disk; the default selected Worker and application built.

The Mac remains locked, so native WKWebView Column Chunk/Outline presentation
on this exact candidate is pending. Physical Page windows, structural request
admission and private File routes remain P04 work.
