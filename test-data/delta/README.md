# Delta test-data provenance

This directory is the single repository-owned Delta fixture root. Leaf, core,
spike, JVM-oracle, Silo, and manual native checks reference these tables rather
than keeping private copies elsewhere.

The bounded `table-with-dv-small`, `table_with_column_mapping`,
`simple_table_with_checkpoint`, `simple_table_with_cdc`, and
`checkpoint-v2-table` directories
are copied unchanged from the Apache-2.0 `delta-io/delta-rs` repository at
revision `20bdf3c2c62416923fe327bd0e41976627f143ec`, under
`crates/test/tests/data/`.

- `table-with-dv-small` contains ten physical integer rows. Version 1 removes
  and re-adds the same Parquet path with a UUID-relative Deletion Vector that
  removes physical rows 0 and 9.
- `table_with_column_mapping` contains five rows, uses
  `delta.columnMapping.mode = name`, partitions by the logical
  `Company Very Short` field, and retains statistics under physical field
  names.
- `simple_table_with_checkpoint` contains versions 0–10, one V1 checkpoint at
  version 10, `_last_checkpoint`, and eleven one-row Parquet files. It exercises
  exact checkpoint reconstruction while checkpoint action occurrences remain a
  typed public-evidence terminal.
- `simple_table_with_cdc` contains a Databricks-written insert followed by an
  update with one `_change_data` Parquet file. The official delta-rs CDF
  scanner returns one insert plus the update preimage and postimage.
- `checkpoint-v2-table` contains an official V2 JSON checkpoint and Parquet
  sidecar. It is retained as a dependency-admission fixture: the exact
  delta-rs revision loads it upstream, but Prisena's frozen compatible
  `buoyant_kernel = 0.22.2` cohort rejects `V2Checkpoint`, so local Open must
  return the typed unsupported-reader-feature terminal.

The local crate tests also derive two temporary, deterministic fixtures rather
than checking generated binaries into this directory: one splits the official
V1 checkpoint into a valid two-part checkpoint, and one mirrors delta-rs's
exact-revision nested column-mapping writer contract with Apache Arrow's
Parquet writer to exercise `id` mode and nested field IDs.

Tests copy a fixture into an isolated temporary directory before adversarial
mutation. Production code never mutates these files.
