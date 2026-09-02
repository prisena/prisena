# Remote Paimon FileIO route spike

> **PROTOTYPE — NOT PRODUCTION**
>
> This directory is historical route evidence and is excluded from Prisena's Cargo workspace and application
> dependency graph. It must not be used as release evidence or shipped as an
> application resource.

This spike answers one narrow question: can Prisena supply a caller-owned,
table-rooted, read-only OpenDAL `Operator` to Paimon and still execute a real
DataFusion query without enabling Paimon's S3 backend or staging complete data
objects?

The answer is **yes** for the tested route.

## Tested inputs

- source: exact Git revision of `apache/paimon-rust`
- `paimon-rust` revision: `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`
- relevant upstream APIs:
  - `FileIOBuilder::with_fs_operator`, introduced by `a332ace6`
  - `Table::from_resolved_schema`, introduced by `25a04aac`
- DataFusion: `54.1.0`
- Arrow/Parquet: `58.4.0`
- OpenDAL core: `0.58.1`
- table fixture: `test-data/paimon/append_only`

The fixture is copied into an in-memory Operator before a read-only auditing
layer is installed. Paimon sees the virtual location `file:/`, so every relative
path resolves below the Operator's already-contained table root. The layer
rejects mutation methods and records every stat, list, object read, and byte
range.

## Run

The spike derives its fixture from this repository's
`test-data/paimon/append_only` and pins the same immutable Paimon revision as
the application:

```bash
cargo run --manifest-path spikes/remote-paimon-fileio/Cargo.toml
```

The successful run observed:

```text
PAIMON_SPIKE_OK
snapshot_id=2
schema_id=0
row_count=5
seeded_objects=15
audited_events=24
audited_read_paths=11
bounded_ranges=8
denied_mutations={"create_dir", "delete", "rename", "write"}
```

The 11 read objects were the selected Snapshot and Schema, four manifest
artifacts, one manifest-list pair, and four active Parquet files. Paimon also
made one table-root-contained negative existence probe for
`snapshot/snapshot-3`; the spike admits that exact probe explicitly.

## What this proves

- Paimon and `paimon-datafusion` from the local checkout resolve in Prisena's
  DataFusion/Arrow/OpenDAL dependency cohort without duplicate engine types.
- Paimon metadata reads and DataFusion data reads traverse the caller-supplied
  Operator.
- A real column query reads all five fixture rows and performs bounded Parquet
  range reads; it does not require complete-object staging.
- The Operator can be rooted at a table capability while Paimon uses a
  filesystem-shaped virtual location.
- Writes, deletes, directory creation, and rename can fail at the same native
  capability boundary even though Paimon's general `FileIO` type exposes those
  methods.
- Scheme-qualified external paths and parent traversal do not escape that
  capability.

## What this spike alone does not prove

- It does not by itself enable remote Paimon in the application. The production
  implementation now lives in `prisena-core::remote_access` and
  `crates/prisena-paimon/src/remote.rs` and pins the same community revision.
- It does not exercise Prisena's guarded S3 transport, Version ID / `If-Match`
  enforcement, remote list budgets, cancellation, or revocation.
- It does not yet prove the complete adversarial closure for external paths,
  partitioned tables, deletion vectors, indexes, schema evolution, ORC/Avro,
  or every DataFusion predicate path.
- It does not change the production dependency policy from published Paimon
  `0.3`; the spike alone uses the unreleased local `0.4.0` source.

That implementation seam has since landed: a narrow OpenDAL service inside
`prisena-core::remote_access` maps relative stat/range operations to one
`S3ObjectScope`, freezes the validated positive/negative object closure at
Open, and supplies fresh purpose budgets for Preview and Query. This spike
remains useful only as the small, transport-independent proof that selected the
route.
