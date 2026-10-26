# ADR-0213: Reintroduce local read-only Hudi through the generic plugin path

- **Status:** Accepted scope on 2026-10-26 under the repository owner's request
  to plan, establish a goal and implement opening, inspection and Query through
  incremental PRs. Implementation and native acceptance remain separate.
- **Date:** 2026-10-26
- **Supersedes in part:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  decision 1's continued exclusion of Hudi. Its removal of V1 and its generic
  architecture remain in force. This record adopts no dependency or source pin.

## Context

Hudi was removed with the former multi-format architecture. The current
repository has a generic Inspection Document/Worker/Query path and bounded
local table-source mechanisms. Archived Hudi adapters used retired contracts
and an older engine cohort. Hudi snapshot correctness additionally depends on
timeline, file-slice and, for Merge-on-Read, log/merge/delete semantics; scanning
the Parquet files in a directory cannot establish that correctness.

## Decision

Add a repository-owned local read-only `hudi` development plugin, with its own
declaration, native adapter and source-neutral bounded leaf. Deliver Open,
inspection, bounded Preview and shared read-only Query. Parquet remains the
default and only product format. Writes, Generate, maintenance, remote stores,
catalogs and default inclusion are deferred. Do not reintroduce Java/JVM helpers,
V1 routes, receipts or per-plugin Worker binaries.

Implement Copy-on-Write first and Merge-on-Read snapshot semantics next.
Freeze one actual completed instant and the complete required file-slice/member
recipe under the Host-delivered local authority. Refuse unsupported row
semantics with an explicit reason; bounded metadata can remain inspectable.
Never call a MOR base-file-only result a snapshot. New commits do not advance
an existing Session, and incomplete discovery does not establish absence.

Reuse no-follow descriptor-relative source capture, covered Session ownership,
current Query Task/resource funding, checked physical readers, read-only SQL,
actual producer drain and final source fences. Grant no new Tauri permissions,
ambient path-opened store or table mutation authority. Retained projections
remain source-free, bounded and labelled by actual evidence.

Preserve the published DataFusion 55.1.0 / Arrow-Parquet 59.3.0 engine cohort
and application lockfiles. Probe exact official sources outside the workspace
before dependency adoption. Any selected external pin, vendored patch or shared
feature change needs a separate dependency decision and reproducible gates;
neither archived choices nor this scope decision approves one.

The [execution plan](../HUDI_PLUGIN_PLAN.md) owns stage/PR sequencing, the
historical capability reconciliation, finite support matrix and fresh automated
and native evidence. Only accepted capabilities appear in the declaration;
metadata-only intermediate delivery does not finish the read-only goal.

## Consequences

The current default application does not change when this decision lands.
Hudi is delivered incrementally and needs its own source, semantic, resource,
confined Worker and native qualification. Current generic contracts can be
reused without claiming the unaccepted Delta/Iceberg row implementations as
Hudi authority. The implementation may explicitly reject finite unsupported
profiles; those restrictions remain visible and tested.

The owner requested opening PRs; automatic merging is not authorized by this
decision. Distribution acceptance remains separate from local development.
