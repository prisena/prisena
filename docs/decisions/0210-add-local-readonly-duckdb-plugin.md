# ADR-0210: Add local read-only DuckDB through the generic plugin path

- **Status:** Scope accepted on 2026-10-26 under the owner's request to plan
  and implement DuckDB browsing and querying through incremental PRs.
- **Date:** 2026-10-26
- **Related:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md),
  [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md).

## Decision

Add a local read-only DuckDB development plugin using the existing declaration,
one Worker binary, Inspection Document, Preview and shared Query runtime.
One database owns one Inspection Session containing an admitted catalog and
table identities. Browse schemas, base tables, columns and declared constraints;
preview admitted tables and query their data with the existing DataFusion SQL
and Run presentation. Parquet remains the default and only product selection;
promotion of DuckDB requires a later scope decision and native evidence.

DuckDB is a storage reader behind guarded DataFusion providers. User SQL does
not enter a second engine execution path. Multi-table database bindings need a
bounded neutral Query contract that preserves current plugins and reports real
registered-table and executed-plan evidence. Catalog declarations do not grant
permission to evaluate views, macros, external dependencies or extension code.

The existing descriptor-only source and Worker confinement rules remain in
force. A bounded private snapshot is a candidate implementation, contingent on
proving engine-compatible locking and authoritative exclusion of all relevant
WAL/recovery siblings. Copying only a database file is not evidence that its
committed state is complete. A change to source authority or locking needs a
separate reviewed contract and verified implementation before adoption. No
display-path reopen, parent-directory grant or silent WAL omission is allowed
by this scope record.

Probe readers outside the application graph before adopting an exact dependency
and source/build policy in a separate decision. Retain DataFusion 55.1.0 and
Arrow/Parquet 59.3.0; this record pins no DuckDB version or unstable C API.
Native allocation, source/snapshot budgets, cancellation/drain, buffer lifetime
and cleanup must be explicit. An engine memory setting is not a whole-process
bound or proof that native buffers use the shared Query account.

Writes, Generate, remote databases, arbitrary ATTACH, extension loading, secret
resolution, external tables and DuckDB SQL dialect compatibility are outside
this delivery. Unsupported storage/types/objects and non-checkpointed databases
must be explicitly refused or marked unavailable; no partial data may masquerade
as a complete table. [The execution plan](../DUCKDB_PLUGIN_PLAN.md) owns stage
status, concrete implementation bounds and verification evidence.

## Consequences

Database inspection adds catalog/table selection to the generic path instead
of a DuckDB-specific Workbench or executor. The source and multi-table Query
prerequisites are separately reviewable. Metadata support, row support,
automated verification and native acceptance remain distinct milestones.

Using a snapshot can consume significant temporary disk and preserves only
the admitted source Revision. It requires finite per-source/aggregate policies
and cleanup evidence. If the source/locking proof fails, change the candidate
design rather than weakening the declared read-only or source contract.
