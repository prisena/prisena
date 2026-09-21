# Local test data

All reusable local reproduction inputs live beneath this directory. Tests may
copy or mutate them only in an isolated temporary directory; product code never
rewrites these sources.

The default application supports only Parquet. Other fixtures are retained
for formats under development; opening them requires an explicit development
build that selects their format. The table below describes fixture readiness
for those builds, not default product support.

| Format | Canonical input | Directly openable |
| --- | --- | --- |
| Parquet / ORC / Avro / CSV | Root files and the admitted Paimon members | Yes |
| Paimon | `paimon/` | Yes |
| Delta Lake | `delta/` | Yes |
| Apache Hudi | `hudi/*.zip.fixture` | Run the materializer first |
| Apache Iceberg | `iceberg/metadata-only/` plus the official observer generator | Run the materializer first |

From the repository root, prepare every table-format fixture used for manual
native testing:

```text
PRISENA_MAVEN_OFFLINE=1 test-data/materialize-table-fixtures.sh all
```

Omit `PRISENA_MAVEN_OFFLINE=1` when the pinned Maven artifacts are not already
cached. The resulting Hudi and Iceberg table directories stay under
`test-data/*/materialized/` so the native pickers can open them directly. Those
directories are ignored because Hudi already has byte-identified canonical ZIP
archives and Iceberg metadata embeds checkout-specific absolute local paths.

Use `delta`, `hudi`, or `iceberg` instead of `all` to prepare one family.
