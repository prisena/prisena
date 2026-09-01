# Independent Apache Iceberg Java observer gate

This excluded-workspace acceptance lane closes the Iceberg result-oracle gap
without adding a second engine to Prisena's product dependencies. The
observer is the official Apache Iceberg **Java 1.6.1** implementation; Prisena
continues to use its separately pinned Iceberg Rust provider.

## Run

The gate pins Maven 3.9.11, Java 17, every direct library version, Maven plugin
version, the resolved Maven dependency graph in `dependency-tree.lock`, every
runtime JAR digest in `dependency-sha256.lock`, and the Rust side in
`prisena-gate/Cargo.lock`.

```sh
spikes/iceberg-independent-observer/run-gate.sh
```

The first run may download the exact Maven artifacts from Maven Central. After
they are cached, the same gate can prove it needs no network:

```sh
PRISENA_MAVEN_OFFLINE=1 \
  spikes/iceberg-independent-observer/run-gate.sh
```

To retain the complete, directly openable v1/v2 tables beneath the shared
fixture root, run:

```text
PRISENA_MAVEN_OFFLINE=1 test-data/materialize-table-fixtures.sh iceberg
```

The persistent observer form is accepted only at
`test-data/iceberg/materialized/observer/`. It is ignored because Iceberg local metadata
contains checkout-specific absolute file locations and must be regenerated
after moving the repository.

Do not refresh `dependency-tree.lock` merely to make a graph mismatch pass.
Review the official dependency change first, update the exact versions in
`pom.xml`, regenerate the tree with Maven dependency plugin 3.8.1, explicitly
review and regenerate the JAR digests, then rerun the whole gate.

## Tested seam

The Java side uses official Iceberg writers to create two temporary local
tables and then discards the mutable writer table. It reloads the one explicit
metadata JSON using `StaticTableOperations` and independently derives evidence
with `TableScan.planFiles()` and `IcebergGenerics`:

- v1: one Parquet data file and the literal rows `1/east`, `2/east`,
  `3/west`, `4/west`;
- v2: the same data file plus one position delete for row position 1 (`2/east`)
  and one equality delete for `id = 3`; the official reader must return only
  `1/east`, `4/west`;
- both: exact metadata SHA-256, table UUID, current Snapshot ID, selected
  schema ID, planned data/delete counts, and delete content kinds.

The Java observer checks the rows against those fixed literals before writing
`oracle.json`; this prevents a malformed fixture from becoming its own expected
answer. The Rust executable then opens that exact metadata JSON through
`prisena_iceberg::IcebergTable::open_local`, constructs the public frozen
`query_provider`, executes `SELECT id, region FROM data ORDER BY id`, validates
the post-query source audit, and requires every identity, inventory count, and
row to equal the Java evidence.

This is an integration test at the public table-module seam. The JVM artifacts
are never linked into the application, root Cargo workspace, Tauri shell, or
frontend.

## Exact limitations

- The matrix is local, unpartitioned, all-Parquet v1/v2. It does not prove
  catalogs, S3 authority, ORC/Avro members, partition/spec or schema evolution,
  encryption, v3, Puffin, or deletion vectors.
- The Java writer and Java observer are from the same official JVM release,
  while the compared Prisena implementation is the independent Rust family.
  Fixed literal rows and explicit scan-task/delete-kind assertions protect the
  gate from writer/reader agreement on an unintended fixture, but this is not
  a third implementation.
- It binds and compares the metadata file's current exact Snapshot. It does not
  claim historical-ref selection, branch/tag selection, or catalog refresh.
- It proves the leaf module's Open/Query result seam, not core Session/Run
  publication, contained-remote lifecycle, WKWebView behavior, signing,
  notarization, packaging, or production readiness.
