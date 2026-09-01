# `prisena-iceberg`

This module owns revision-bound Apache Iceberg v1/v2 evidence and the exact
DataFusion 54 static-Snapshot provider used by Prisena. It is intentionally
catalog-free and read-only.

## Local interface

Local Open starts from one explicitly selected metadata JSON below one native
authorized root. `select_current_local` reads only that file and returns an
opaque selection; `open_selected_local` rereads it, rejects Snapshot or byte
drift, follows the complete retained Manifest graph, and publishes one
immutable `IcebergTable`. Existing local callers and tests remain unchanged.

## Caller-owned remote seam

Remote Open uses three small interfaces:

1. `IcebergCurrentRemoteOpen` supplies one authorized URL prefix, the exact
   metadata object identity and bytes, the complete positive object-revision
   set, the required negative absence observations, and an
   `IcebergRemoteStore` adapter.
2. `select_current_remote` parses only those metadata bytes and returns an
   opaque `IcebergRemoteSelection`. It performs no catalog lookup, list, or
   store read.
3. `open_selected_remote` consumes that selection, rereads the metadata object,
   validates its exact revision and bytes, follows only already-admitted
   Manifest locations, and publishes the same native account projections and
   numeric remeasurement used by local Open.

When native authority does not yet know the graph closure,
`select_current_remote_stage` → `stage_remote_open` lets the format decoder
discover and decode each structural artifact once through a capture-mode
store. The caller then freezes that store and `seal_staged_remote` performs the
final revision/absence validation without reparsing before Session publication.

`remeasure_remote_closure_audit` independently accounts the positive revision
and negative absence records; the Query guard repeats that remeasurement along
with live source validation.

`IcebergRemoteStore` has only revision observation and conditional range read.
It has no catalog, credentials, default credential chain, list, write, delete,
or rename operation. Native authority is responsible for implementing it over
an exact access lease. The module wraps it in a frozen Iceberg `StorageFactory`
for Query; that wrapper denies every mutation method and every path outside the
retained provider inventory.

Open reads metadata JSON, the selected Snapshot's Manifest List, and its unique
Manifests. It validates active data/delete object revisions and declared sizes
without reading or copying their payloads. Deleted-only declarations require
an exact positive revision or an exact negative absence observation. An object
not consumed by the selected Snapshot is rejected rather than silently added
to the closure.

Query builds one cache-disabled provider over retained structural bytes and the
caller store's exact active member revisions. Before publication it compares
the provider's unfiltered scan tasks with the retained data/delete inventory.
The returned guard validates every positive and negative observation after
execution; a successful Run must not be published until
`validate_after_query` succeeds.

The remote slice rejects authority or prefix escapes, ambiguous encoded path
forms, unknown/late/missing/changed objects, changed absence observations,
external URIs, encryption, v3, statistics/Puffin sidecars, Puffin members, and
unknown member formats. Active ORC and Avro members remain inspectable physical
children but disable table Query because the admitted provider reads only
Parquet data/delete files. It never discovers or refreshes to a newer metadata
object. This module exposes no cancellation
interface; cancellation/drain remains the caller's operation-lifecycle
responsibility.

Focused verification:

```text
cargo test -p prisena-iceberg --locked
cargo fmt -p prisena-iceberg -- --check
cargo clippy -p prisena-iceberg --all-targets --locked -- -D warnings
```
