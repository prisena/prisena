# P04 private Row Group window: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet producer now retains its bounded Row Group page in the owner-held
private Session slot. Its shared `metadata.rowGroups` and row-window counters
stay empty; the owner read seam projects the private page to existing File,
Outline and scoped I/O consumers. Paimon, Iceberg, Delta and Hudi child files
continue to write and read the table Session's shared window. Request
admission, Column Chunk/Page windows and their pending lanes are still in
the legacy reducer and remain P04 migration work.

The exact default macOS arm64 development application built with receipt
`8e909eb7cad1e4df30a24dda46c6660da4480d0dbedc1221f675afa53dec77ea`;
staged-package verification passed. The production frontend build,
generated asset/import checks and all 15 selected frontend bundle profiles
passed. The full local Bun suite passed 2,003 tests with 0 failures, using
macOS timing permission for its build-harness test. The optional full
development Worker graph check was not repeated at roughly 3.1 GiB free
disk; the default selected Worker and application built.

The Mac remains locked, so the native WKWebView Row Groups presentation on
this exact candidate is pending. The earlier P03 native path and P04
File/Preview paths passed on their recorded candidates; those results do
not substitute for this candidate's pending native check.
