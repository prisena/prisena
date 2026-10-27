# DuckDB metadata development plugin

`duckdb-development.json` selects this candidate beside Parquet. The default
product is unchanged. Open and Metadata Preview are the only declared
capabilities; Preview, Query, writes, Generate, remote sources and arbitrary
DuckDB SQL are absent. A signed ARM pair at `b99d1001` passes the
[scoped native metadata workflow](../../../../docs/research/duckdb-metadata-native-verification-20261027.md).
That source-bound result does not accept P5 rows or the proposed complete
native resource boundary; automated cohorts remain separately recorded.

The current picker recognizes `.duckdb` and `.ddb`; the native reader validates
the actual file. The declaration supplies no extensionless magic rule. The FD
locator itself accepts the original held descriptor independently of its name,
including numeric names and subsequent renames.

The generated native declaration requires the exact standalone Host policy:
read-only regular file, one hard link, whole-file shared OFD lease, 16 GiB cap
and no-follow ENOENT observations of `.wal`, `.wal.checkpoint`, `.wal.recovery`
in the selected pinned-parent/basename namespace. The Worker bootstrap checks
the received RO kind and cap. The adapter is reachable only through that
admitted declaration; neither `LocalSource`, `Arc<File>` nor the native leaf
manufactures this Host proof. Historical alias WAL recovery remains unsupported.

Open observes the original SDK Revision, forwards actual Job/source admission
at leaf cooperative checkpoints, and checks SDK and native source witnesses
before covered Session publication. The Session retains the source and native
database; native state closes before the original descriptor and original
retained admission return. Retained projections use immutable metadata only;
they keep the covered Session during construction and encoding, perform no
source I/O and accept no path, SQL or byte offset.

The generic Document lists schemas, persisted base tables and unbound views.
Each metadata table has a 16-row window. Deferred pages use Session-local
ordinals, independently validated against the retained catalog. Complete native
names remain in cells; bounded navigation labels do not replace name evidence.
Views explicitly have uncollected columns/constraints. Row counts are unknown;
no storage estimate or catalog presence is treated as observed data. C API type
families and generated/default-presence flags are stated without inventing a
full unsupported type or expression. Declared constraints are normalized parsed
metadata, with grouped associations; they do not establish data validity or
bind/evaluate CHECK expressions. Raw physical extents are not supplied.

The leaf's cumulative managed account is narrowed to at most 32 MiB and current
Session headroom. The adapter prepays construction under that same Open's
capture allowance, measures actual retained leaf/caller storage and publishes
through `CoveredSession`. Document construction has an independent prior 8 MiB
component for a closed 16-row/8-cell window, <=1 KiB identifiers, <=4 KiB fields,
sixfold JSON escaping and overlapping model/encoder storage. Encoded projections
are capped at 2 MiB. Framework registry/bootstrap storage and already admitted
Job result storage keep their existing boundaries. Native C++ heap, RSS,
temporary native metadata strings and physical read volume are explicitly
unqualified; the capture's unused positive source-read ceiling is not exported
as a native byte counter. Open's caller deadline and leaf ten-second ceiling
are cooperative; native calls can overrun checkpoints.

The [leaf guide](../../../../crates/prisena-duckdb/README.md) and proposed
[ADR-0218](../../../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
own the exact bundled source, private C++ metadata/FD-locator boundary and
unqualified native allocation risk. The closed locator prevents ambient scratch
or directory grants from normalizing `/dev/fd/N` into a different basename/FD.

Scoped locked checks now pass: leaf 31 tests plus its ignored child helper,
plugin eight tests plus its ignored fixture writer, and five DuckDB-only
in-process Hosted tests, with all-target strict Clippy. Their separate graphs,
exact source/build identities and limitations are recorded in the
[verification record](../../../../docs/research/duckdb-metadata-plugin-source-verification-20261026.md).
The Hosted harness uses production typed admission and SCM_RIGHTS; it omits
process spawning/startup confinement and creates no GUI acceptance.

The later `b99d1001` pair completes native metadata Open/navigation, refused
sources and recovery, held-original/Open Latest, last-owner cleanup,
minimum-window/appearances and Worker-loss/Retry/ordinary Quit. The record
above binds those observations. Full selection/source/cohort and broad
automated checks retain their own evidence; no Browser Mock or leaf-only test
substitutes for the actual application workflow. P5 must deliver
admitted Preview and shared-DataFusion Query before their capabilities are added.
