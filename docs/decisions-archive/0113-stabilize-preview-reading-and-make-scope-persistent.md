# ADR-0113: Stabilize Preview reading and make scope persistent

- **Status:** Accepted for implementation following the owner's 2026-09-08
  request to address the independent architecture, correctness and UI review
- **Amends:** ADR-0110 and ADR-0112; preserves local-only logical Preview,
  complete merge populations, source validation, bounded windows and no Run

Sorting a scan plan does not order its output: the pinned Paimon reader can
combine raw and KV streams by readiness. Preview now orders complete splits by
partition, bucket, written bucket count, first filename and complete native
split encoding, then starts and exhausts one split at a time. It never reorders
files inside a split or detaches DVs from their files. Later split readers stay
unstarted until needed; their read errors are reported when reached. One
successful Preview window therefore does not certify a full-table scan.

The leaf's `prepare_preview_read` owns retained-coordinate resolution and native
stream construction. Core validates the complete source inventory before that
preparation and after consuming a window. Synchronous witness checks run on
blocking workers. The request and each such worker share ownership of the
execution-gate guard, so timeout or cancellation can stop waiting but cannot
release the gate while its filesystem checks still run. This is a guarantee
about these owned validation workers, not a new guarantee that every upstream
reader's background operation is drained on stream drop.

The frontend shares a rows/columns/window envelope. Position evidence is a
closed union: `none` or `parquet`. Logical Paimon rows admit only `none`, and
Column Chunk/Page previews require Parquet positions. Native wire contracts
remain format-owned; decoders translate them using one common bounded cell,
row, column and window validator without first inventing physical positions.

One File Tab retains at most **256 successful navigation offsets**, not previous
rows or responses. A shortened byte-limited window advances by its actual row
count and returns to the previous visited offset. Backtracking truncates the
forward trail, failed/stale reads add nothing, scope changes clear it, and
Preview from offset zero restarts it. When the bounded trail has no earlier
entry, Previous is unavailable; the ordinary Preview action can restart at zero.

Paimon display ancestry is captured as `scopeDisplay` (partition label and
bucket ID), separate from its opaque authority. The Preview surface keeps the
scope outside the scrolling metadata rail, including while loading or showing
an error. Text explicitly identifies Partition and Bucket; physical scopes
include their member filename and native levels.

`RowsNotice` owns the shared title/body, collapse/restore and focus handoff.
Logical and physical explanations keep independent preferences in the existing
presentation owner. A small disclosure glyph makes the collapsed explanation
recognizably interactive without restoring a large notice.

## Validation — 2026-09-08

The frontend gate passes 1,415 tests across 128 files with 9,463 assertions.
The serialized, locked offline Rust workspace gate passes 772 tests with eight
ignored, including documentation tests. Workspace all-target Clippy with
warnings denied, rustfmt, semantic-mark checks and the production frontend
build pass. The latest macOS debug app bundle also builds successfully.

Focused Browser Mock checks pass at 1440 × 920 and 1080 × 700 in light and dark
themes with the default 220-pixel Panel: table/Partition/Bucket and physical
member/Page scopes, notice dismissal/restoration and focus, hidden metadata,
paging and long-label truncation. The fixed scope remains visible without
document overflow; full truncated labels remain available in tooltips.

A freshly restarted native debug bundle opens the local `partitioned_buckets`
fixture through the native picker. Table, east Partition and Bucket #1 Preview
return 12, six and three logical rows respectively. The physical Parquet member
returns three rows with its six native columns, including Paimon system columns.
Scope stays above the metadata rail, including when the rail is hidden; notice
dismissal/restoration transfers focus to the corresponding control. These are
focused functional checks, not the complete four-Panel-Alignment matrix or
distribution acceptance.
