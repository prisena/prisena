# ADR-0188: Reintroduce local read-only Delta Lake and Iceberg through generic plugins

- **Status:** Accepted on 2026-10-22 under the repository owner's request to
  plan and complete incremental PRs, with explicit approval for local read-only
  development scope and sequential merges after verification and review.
- **Date:** 2026-10-22
- **Supersedes in part:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  decision 1's continued exclusion of Delta Lake and Iceberg. Its removal of
  the V1 implementations and its generic architecture remain in force.

## Context

The archived implementations contain useful table-semantic algorithms and
regressions, but use older engine cohorts, path-opened stores and retired
presentation contracts. Current plugins use Inspection Documents, delivered
source authority, Worker-owned Sessions and the shared Query/Run runtime.
Table formats also need safe discovery of metadata members and a truthful
target summary: a directory's filesystem size is not a table's data size.

## Decision

Reintroduce `delta` and `iceberg` as local read-only development plugins, each
with its own declaration, native adapter and format-owned capture leaf. They
provide bounded inspection, Preview and read-only SQL through the current
generic path. Parquet remains the default and only product format. Remote
sources, catalogs, Generate and default inclusion are deferred.

Freeze one format-native Version or Snapshot and its exact metadata and member
observations before publishing a Session. Preview and Query must apply the
selected table's semantics, including admitted deletion and field-mapping
rules. A directory-wide Parquet scan is not an implementation of either table
format. Unsupported protocols, data encodings or semantic features fail closed
for rows with an explicit reason; retained metadata may remain inspectable.
Missing history and unknown evidence never become zero counts or a claim of
complete coverage. Open Latest creates a fresh Session.

All member reads and discovery derive from the Host-delivered local source
authority. Display paths grant no access. Establish bounded, cancellable,
no-follow directory traversal and prove it under the real confined Worker
before admitting table adapters. Any required change to the authority or
containment contract needs its own security decision and narrow tests; this
record does not weaken Seatbelt or Tauri permissions.

Keep the application's published DataFusion 55.1.0 / Arrow 59.3.0 cohort and
root lock. Probe exact candidate readers/providers outside the workspace
before adopting dependencies. An accepted dependency, immutable revision or
checked source needs a separate dependency decision and reproducible gates.
Archived pins, floating upstream branches and plain-file successes are not
compatibility or correctness evidence.

The [execution plan](../TABLE_FORMAT_PLUGIN_PLAN.md) owns the PR sequence,
local feature inventory and acceptance evidence. Shared Workbench code gains
no format-specific routes, state or DTO mirrors. Reuse shared Document/Rows,
Tools, Query resource accounting, exact executed-plan evidence and Session
retirement. Retired frontend modules, receipts and per-plugin binaries remain
historical.

## Consequences

The first slices establish dependency and source-access feasibility; they add
no application support claim. Metadata and rows can land separately, with
declarations advertising only implemented capabilities. Every adapter needs
new automated and native acceptance tied to tested commits. Historical native
reports are regression references only. Distribution remains separate.
