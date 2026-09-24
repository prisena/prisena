# P04 private Session slot: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet plugin now retains Quick Look accounts in a producer-qualified,
Workbench-owned private Session slot. The plugin validates the pinned
Revision and request identity, bounds typed filter accounts, preserves
delivered accounts across Worker loss, and drops unfinished accounts. The
other formats and table-owned Parquet children retain their development
adapter. Structural Row Group, Column Chunk and Page windows remain in the
shared Session metadata pending their P04 migration.

The exact default macOS arm64 development application built with receipt
`db28ec3aea64b9bce9eb9186c184d91173652b74c0e379a58171c0fab804ee09`;
the staged package verification passed. The production frontend build,
generated asset/import checks and all 15 selected frontend bundle profiles
passed. The full local Bun suite passed 2,002 tests with 0 failures, using
macOS timing permission for its build-harness test. The optional full
development Worker graph check was not repeated at roughly 3.1 GiB free
disk; the default selected Worker and application built.

Native WKWebView Quick Look presentation on this exact candidate remains to
be checked after the Mac is unlocked. The remaining private structural state,
File routes and full P04/P09 acceptance are separate gates.
