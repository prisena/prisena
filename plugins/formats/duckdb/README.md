# DuckDB format plugin

Before changing the native dependency, descriptor locator, metadata, rows or
acceptance, read the [DuckDB plan](../../../docs/DUCKDB_PLUGIN_PLAN.md) and
[leaf guide](../../../crates/prisena-duckdb/README.md). The
[native adapter guide](native/README.md) records the catalog and row adapter
contracts. Follow the [dependency boundary](#required-reading-and-dependency-boundary) for bridge or source changes.

## Declared file lease qualification

The DuckDB source candidate is the first declaration to enable
this policy. Its [scoped native metadata record](../../../docs/research/duckdb-metadata-native-verification-20261027.md) qualifies the observed
application workflow, separately from row/resource acceptance.

## Local development scope and native evidence

The explicit local read-only `duckdb-development.json` selection supports
Host-leased DuckDB catalog inspection, selected-table Preview and multi-table
SQL through the shared DataFusion executor. Whole stored base tables need
supported primitive columns and no generated expression; views remain metadata.
[ADR-0218](../../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only the qualified local development native C++ funding exception;
managed values, source ownership and actual Job account-zero remain enforced.
The [verification record](../../../docs/research/duckdb-local-readonly-development-verification-20261027.md) separates the signed ARM workflow at
`5f7b5c47`, integrated automation at `cf2f1997` and final `cf2f1997b94702d893e80ba73150305c37620d65` gates.
Native heap/RSS/read volume are unmeasured. Intel has compile/link-only evidence;
macOS 26 execution and release/product promotion remain separate. Parquet stays
the default; DuckDB writes, Generate, remote sources and arbitrary DuckDB SQL
are absent. The earlier [metadata record](../../../docs/research/duckdb-metadata-native-verification-20261027.md)
remains bound to `b99d1001`.

## Product scope and recorded work

The owner-approved DuckDB development scope now includes Host-leased catalog
inspection, selected-table Preview and schema-qualified multi-table SQL in the
shared DataFusion service. [ADR-0218](../../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only its named local native C++ funding exception after final
`cf2f1997b94702d893e80ba73150305c37620d65` gates. The [source-bound record](../../../docs/research/duckdb-local-readonly-development-verification-20261027.md) distinguishes actual
`5f7b5c47` signed ARM rows/lifetimes/appearances/Quit from current `cf2f1997`
automation and the older `b99d1001` metadata run. Managed P/W, raw alias payment,
source guards and real Job account-zero remain mandatory. Whole base tables
must have supported primitive columns and no generated expression; views are
unbound metadata. Native heap/RSS/read volume, hard native-call deadlines,
Intel runtime, native macOS 26 execution and release/product promotion remain
unqualified. Parquet is the default; DuckDB writes/Generate/remote sources and
arbitrary native SQL are outside scope. The [plan](../../../docs/DUCKDB_PLUGIN_PLAN.md)
retains all historical stages and nonpasses. Recording/consumer publication is
a separate presentation slice.

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `duckdb-development.json` | `parquet` and Host-leased local read-only DuckDB catalog/selected-table Preview/schema-qualified shared Query. Final qualified scope `cf2f1997b94702d893e80ba73150305c37620d65` and source-bound ARM/native + integrated automated records are in the [verification record](../../../docs/research/duckdb-local-readonly-development-verification-20261027.md); native C++ funding exception is local-development only. No native RSS/read-volume bound or Intel runtime/release claim. Generate stays Parquet-only. |

## Required reading and dependency boundary

- **DuckDB:** before changing its native dependency, descriptor locator,
metadata/constraint bridge, adapters, rows or acceptance, read
`docs/DUCKDB_PLUGIN_PLAN.md` and `crates/prisena-duckdb/README.md`.
ADR-0218 owns the exact bundled/private-C++ selection and local-development
funding exception. It grants no native heap/RSS/read-volume or hard-call bound,
broader reader exception, writes/remote scope or release/product promotion.

## DuckDB build qualification

`build-configs/duckdb-development.json` selects Parquet plus Host-leased DuckDB
Open/Metadata Preview, selected-table Preview and schema-qualified shared Query.
Generate is Parquet-only; Query-disabled selections filter the Query operation.
[ADR-0218](../../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact native dependency/private bridges and the narrow local native
C++ funding exception, with managed/source/Job contracts preserved. The
[verification record](../../../docs/research/duckdb-local-readonly-development-verification-20261027.md) binds the signed ARM row workflow to
`5f7b5c47` and integrated workspace/frontend results to `cf2f1997`; final
acceptance binds `cf2f1997b94702d893e80ba73150305c37620d65` and its actual gate records. Artifact minimum
26.0 is not execution on macOS 26. Intel evidence is compile/link+strict only.
Historical `b99d1001`, `005e7bb8` and `fe0bce50` results retain their own sources.
Native heap/RSS/read volume and hard-call deadlines remain unmeasured;
release/distribution and product promotion are separate. Real Browser Mock
recordings/consumers are an independent presentation change, not native proof.
DataFusion 55.1.0 / Arrow 59.3.0 remain unchanged.
The historical metadata and row App evidence is not relabelled as a build
from a later integration or documentation commit.
