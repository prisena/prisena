# Apache Iceberg fixtures

`metadata-only/` contains the reduced official Iceberg Rust v2/v3 metadata used
by the dependency spike. Those JSON files deliberately contain inert `s3://`
locations and are not complete local tables.

They derive from the crates.io `iceberg 0.10.1` archive
`6e50fb53c7480f414911ab76b6e14c0042d54ad5c30f6ac2bf2f52a487a25716`,
under `testdata/table_metadata/`:

| Local fixture | Official source | Local SHA-256 | Reduction |
| --- | --- | --- | --- |
| `metadata-only/v2.metadata.json` | `TableMetadataV2Valid.json` | `de2986e29f5767a5a2ad54806b0500a3b6b7fc68aaf273035186bde303165e14` | JSON formatting only; semantic JSON is identical |
| `metadata-only/v3.metadata.json` | `TableMetadataV3ValidMinimal.json` | `a510ff586277b298514e313cbfc29c6f558b542892b95d21c1ca522ecd2b46b7` | Retains the v3 admission fields while reducing schema, partition, and sort-order detail |

The deterministic Rust generator creates the exact `native-v2` table used by
the native and Silo smoke (Snapshot 41, rows 1/2/3). The independent Apache
Iceberg Java 1.6.1 observer additionally generates complete v1 and v2 tables
with metadata JSON, manifest lists, Manifests, Parquet data, and v2
position/equality deletes. Materialize and independently verify all three with:

```text
PRISENA_MAVEN_OFFLINE=1 test-data/materialize-table-fixtures.sh iceberg
```

Then authorize `test-data/iceberg/materialized/native-v2`,
`observer/v1`, or `observer/v2` in the native Iceberg picker and choose that
table's latest JSON beneath `metadata/`.

`materialized/` is intentionally ignored: Iceberg local metadata and Manifests
contain absolute file locations, so a checkout move requires regeneration.
The pinned observer dependency graph and artifact hashes remain under
`spikes/iceberg-independent-observer/`.
