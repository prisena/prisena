# P04 structural read seam

This checkpoint prepares the single-owner move of standalone Parquet's Row
Group, Column Chunk and Page windows. Before the move, Workbench consumers
read `InspectionSessionState.metadata` and its three pending lanes directly.
The same fields also serve Paimon, Iceberg, Delta and Hudi child files, so
changing the storage first would risk letting the standalone plugin claim a
table-owned child.

`readSessionStructure` is now the owner-side read seam. Session I/O admission,
the scoped Parquet reader's bounded snapshot, File/Outline projection,
metadata busy indicators, navigation and pending-activity checks consume that
one projection. It currently returns the existing fields by reference; it
does not create a second evidence owner or change native authority. The
shared reducer cases remain the development-format write adapter. A later
P04 slice can route a standalone Parquet producer to its private Session
slot while table-owned children continue to read their table Session's
legacy structure.

The focused TypeScript, plugin import, Workspace/Parquet lifetime and Paimon
child-Outline tests pass. The full frontend and selected-bundle gates are
recorded with this slice's PR. Native behavior is unchanged by this read-only
seam; the focused native Quick Look check from the preceding Session-slot
slice is still pending while the Mac is locked.
