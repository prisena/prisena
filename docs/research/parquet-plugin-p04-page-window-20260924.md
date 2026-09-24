# P04 private physical Page windows: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet producer now retains its one route-owned physical Page window and
four-window Outline cache in the owner-held private Session slot. Its shared
`metadata.pages` and `metadata.outlinePages` maps stay empty; the owner read
seam projects private evidence to existing File, Outline and scoped I/O
consumers. A Row Group reload clears both caches, while a Column Chunk
reload clears only the route window. Table-owned Parquet children retain
their table Session's shared reducer and windows.

The exact default macOS arm64 development application built with receipt
`f252290e8b80f25bb651f704d07b1965e0ea0cc6f06c1359807b90c8af02b254`;
staged-package verification passed. The production frontend build,
generated asset/import checks and all 15 selected frontend bundle profiles
passed. The full local Bun suite passed 2,008 tests with 0 failures, using
macOS timing permission for its build-harness test. The optional full
development Worker graph check was not repeated at roughly 2.4 GiB free
disk; the default selected Worker and application built.

The Mac remains locked, so native WKWebView physical Page and Outline
presentation on this exact candidate is pending. Structural request
admission and private File routes remain P04 work.
