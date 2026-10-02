# ADR-0112: Tighten Inspection Preview contracts and navigation

- **Status:** Accepted for implementation from the owner's 2026-09-08 review
- **Amends:** ADR-0110's offset admission and total presentation; preserves its
  pinned local read, no-Run ownership, source checks and native response limits

Shared frontend Preview contracts use `InspectionPreviewScope`,
`InspectionDataPreview`, `InspectionRowsPreview` and
`InspectionPreviewSemantics`. `PreviewScopeTrail` presents their native
addresses. Column counts are `capturedColumns` and `totalColumns`; the Parquet
adapter translates its unchanged native leaf-column fields at decoding.
Parquet-only ranges, decoding and commands keep their format-specific names.

Every Paimon route explicitly chooses a Preview scope through an exhaustive
switch. Reader Support (`capabilities`) describes the capabilities of the
current build, not a population of revision-bound rows, so it has no Preview.
Manifest, Changelog, Index and DV metadata likewise do not identify a logical
row population. The existing table, Snapshot, bound Schema, Current Revision,
membership, partition and bucket mappings remain available.

Paimon logical Preview uses `try_lock` on the shared execution gate. A busy
Run or Preview returns immediately with a retry explanation; it does not wait
outside the 30-second read timeout. The guard still serializes admitted reads.
The maximum offset is **500**, ten full 50-row steps at the default window size,
with the existing 100-row per-request ceiling. These are deliberately small
reread-based inspection windows. At that offset boundary the next step closes
and names Query as the continuation for larger scans.

Native code still bounds its serialized response at 2 MiB. The frontend checks
the decoded structure (rows, columns, widths and cell lengths), without
serializing the already-parsed object again as a purported transport check.

Until the reader reaches the end, the UI prints the visible range followed by
“more rows”. The native numeric lower bound is neither an estimated total nor
a page count. A Pager with `totalIsExact: false` always uses previous/next steps,
including callers that omit `compact`. A null next offset explicitly closes
the next step; a read-limit explanation remains visible beside the control.

The request captures its scope label together with its scope and key. Loading,
successful and failed states retain that label; revisiting the same bucket
through another display ancestry does not relabel the retained Preview.
The trail resolves Partition and Bucket Coordinate through the existing
`structure.partition` and `structure.package` marks, alongside the Paimon
Target Icon. No new geometry or structural meaning is introduced.

Logical and physical row explanations share `.rows-notice` / `.rows-label`,
the same persistent title in expanded and collapsed states, and the same
title/body typography. The logical explanation is one sentence about row
semantics. Physical File Rows point to local table-level Preview for logical
rows and Query for a full scan. Reader-internal lookahead details stay out of
the product copy; closing and restoring either explanation remains independent.

Validation on 2026-09-08 passed 1,397 frontend tests, 766 Rust unit/integration
tests (8 intentionally ignored), workspace doctests, rustfmt, all-target Clippy
with warnings denied, the mark verifier and the debug application build.
The previously failing execution-gate and retained-label regressions now pass.
Native picker → table Preview returned the fixture's 12 logical rows. Browser
checks covered logical/physical note copy, close/restore, coordinate marks and
1440×920 / 1080×700 light/dark rendering with no console errors. These remain
local prototype checks, not remote or distribution acceptance.
