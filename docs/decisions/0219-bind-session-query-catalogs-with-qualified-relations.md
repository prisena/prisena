> **Later scoped provider adoption on 2026-10-28:** [ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
> accepts the named local DuckDB native C++ funding exception. It changes none of
> this record's catalog/name/wire bounds, actual TaskContext, source, stop/drain,
> managed ownership or Job account-zero requirements. The neutral component's
> original acceptance and body below remain verbatim.

# ADR-0219: Bind bounded Session Query catalogs with qualified relations

- **Status:** Accepted. Current integrated automated checks, scoped browser
  presentation and fresh existing-caller native Query/retention/Quit regression
  pass at the source cohorts in the [verification record](../research/session-query-catalog-verification-20261026.md).
  This accepts the neutral catalog contract, with no DuckDB reader or row capability.
- **Date:** 2026-10-27
- **Related:** [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md),
  [ADR-0202](0202-prepare-one-actual-query-context-before-provider-binding.md),
  [ADR-0210](0210-add-local-readonly-duckdb-plugin.md). The prerequisite
  decisions remain separate: P2a descriptor/scratch ownership is
  [ADR-0216](0216-own-prepared-descriptors-and-worker-scratch.md); standalone
  file leases are [ADR-0217](0217-admit-declared-standalone-file-read-leases.md);
  native reader/resource adoption remains
  [Proposed ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md).
  This record changes none of their scope.

## Decision

Keep the shared DataFusion executor and add the closed SDK binding
`QueryBinding::{Data(QueryTable), Schemas(QueryCatalog)}`. The new adapter
`query_binding` hook defaults to the existing `table_provider` result wrapped
as `Data`; current plugins keep their Query method and metadata semantics.
Schema-qualified declarations return a complete owned relation set and one
aggregate Revision/profile/source guard. An empty catalog is valid.

The native declaration selects `QueryTableLayoutV1::{DataWithMetadata,
SchemaQualified}` before constructing the actual Query SessionContext and
TaskContext. Legacy declarations default to `DataWithMetadata`, omitted on
serialization. Manifest agreement and returned-variant admission both check
this policy. Schema-qualified mode disables DataFusion's virtual
`information_schema`: its reference resolver otherwise intercepts that source
schema even when a catalog qualifier is present. Do not change configuration
after binding or create a replacement context, runtime or account.
Apply this layout-owned option after plugin engine assignments and reserve
`datafusion.catalog.information_schema` from plugin switches at source/native
declaration validation and settings decoding, so no ignored override is exposed.

Admit at most 256 relations with 1–1,024 UTF-8 byte schema/table components,
without control characters and with unique exact pairs. Register components
programmatically; never parse dotted SQL strings, normalize source spelling,
silently truncate a catalog, replace a provider or inject a `data` alias.
Only the fresh context's known-empty default schema may be merged. Source
schemas named `public`, `datafusion`, `system` or `information_schema`, and
tables named `data`, remain ordinary source identities. SQL identifier rules
remain DataFusion's, without another engine's case-folding promise.

One private registration module owns the common binding facts/guard and
resolved catalog/schema/table keys. Run Table Bindings intersect actual
logical TableScans, including subqueries, with this bounded registered set;
aliases and self-joins deduplicate in registration order. Retain the existing
Results header's opaque `tables` labels: legacy labels stay unchanged and
database labels quote each raw component independently. The bounds are 256
labels and 4,101 UTF-8 bytes per label. This does not replace executed-plan
ownership or metric evidence with reconstructed plans or SQL-text matching.

An optional Rust-owned overview `queryCatalog` states the same callable
relations, raw column-path components and an explicit default when one exists.
It excludes legacy `queryColumns`/`queryTables`; present-empty means zero
relations. Bound column paths independently to 16 components, 4,096 total hints
and 1 MiB each for raw text and canonical encoded catalog JSON. Reject duplicate
paths, unknown defaults and unrepresentable catalogs. Completion quotes raw
components without merging unrelated page/window hints or guessing aliases,
CTEs or unqualified default columns from SQL text. An absent explicit default
starts `SELECT 1`; a declared default starts its quoted relation with LIMIT 100.

All providers retain the existing actual-TaskContext, original funding,
stop-on-error/Drop, drain, final-source and account-close obligations. The one
aggregate guard spans every provider. These neutral registration/wire bounds
mint no P/W credit, native allocation bound, source authority, Complete table
input or native reader qualification. User SQL never enters the adapter or a
second engine. Multiple relations in one Session do not implement the future
cross-Session Query Context.

## Alternatives and consequences

A uniform replacement for `QueryTable` would remove the compatibility hook
but mechanically migrate accepted native provider/funding code. Keep the
smaller compatibility seam for this slice. Treating live database relations
as retained `MetadataTable`s would violate their no-source-I/O contract;
leaked static names or a second SQL runtime likewise evade the required seam.

No repository plugin selects schema-qualified production rows in this change.
The [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md) distinguishes component tests and
test-only Host catalog aliases from later native integration and actual DuckDB
Open/Preview/Query acceptance. The default product remains Parquet.
