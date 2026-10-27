# DuckDB local read-only development plugin

[ADR-0218](../../../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact local-development native C++ funding exception after final
`cf2f1997b94702d893e80ba73150305c37620d65` gates. Open/catalog, selected-table Preview and schema-qualified
shared DataFusion Query retain actual managed P/W and source/Job/alias fences.
[The verification record](../../../../docs/research/duckdb-local-readonly-development-verification-20261027.md) binds native ARM rows to `5f7b5c47`
and integrated automation to `cf2f1997`, without relabelling either artifact as
built from a later docs commit. Heap/RSS/read volume and hard native-call
latency remain unmeasured. Intel is compile/link-only; broader release/product
promotion is separate. Default Parquet and the absence of DuckDB writes,
Generate, remote sources and arbitrary native SQL are unchanged.

The component and metadata checkpoints below remain historical at their named
sources; pending statements inside those checkpoints describe that stage.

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

The new Open path publishes `Some(queryCatalog)`, including an explicit empty
catalog when no stored base table is eligible. All columns must have supported
closed primitive types and none may be generated. The first eligible relation
is the explicit default; schema-qualified bindings provide no unqualified
`data` alias. Complete raw/encoded identifier limits refuse before publication;
the adapter never truncates a catalog into a false callable subset.

Preview uses the bounded private envelope
`{request: {table: u32}, offset: u64, limit: u64}` (at most 4 KiB encoded), where
the table ordinal belongs to the same owned Session/source. It seeks and
returns only a 1–100 row window, using at most a 2 MiB frame or the stricter Job
ceiling. Row totals stay unknown unless seeking reaches EOF; a past-EOF offset
clamps to that observed count. Its 16 MiB cumulative leaf allowance and separate
32 MiB frame/header construction quote precede allocations. Query uses actual
shared TaskContext, planning/working ownership, native projection, source drain
and final Job/source fences. User SQL is executed only by DataFusion.

Before borrowing its Session or constructing providers, Query requires the
original Worker's `OrdinaryQueryJob` witness and validates its actual Task Arc,
execution context, Session and Window. Missing or foreign identity is refused before planning
funds or providers are constructed. Existing standalone-source and Session
authority checks remain independent. The borrowed witness never enters the
Session, provider or value-only owner.

Canonical `RetainedValueOwner` keeps original value/payment state through
consumer and encoder destruction, separately from source quiescence. A refused
last-alias retirement retains the entire value-only state so the existing Job
zero-account check must fault. No new allowance, account-zero claim or native
heap bound follows from source wiring.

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
substitutes for the actual application workflow.

Clean `005e7bb8` later passed 303 component tests/four ignored and its frontend
build in the older test-only phase. The selected Worker executable linked but
was not executed in that historical phase. The fresh `fe0bce50` cohort now
passes 304 component tests/four ignored, actual Hosted10 and neutral7, with
five-package strict. Open's `Some` hints, Preview/Query, read-only bounds,
cancel/source-change/recovery and original-value/account/FD/OFD fences are
verified in-process. See the [P5 source record](../../../../docs/research/duckdb-row-source-candidate-20261027.md#scoped-automated-completion-at-fe0bce50).
Paired native rows, full matrices, platform/release, recordings and P6 remain
pending; scoped automation does not accept the complete native resource boundary.
Preview/scan controls are thirty seconds and the final native source witness
ten seconds, with stricter actual Job checks; native calls/lock waits can
exceed cooperative controls. Ordinary native database/connection calls serialize
per database, while independent fetched-chunk copying and consumer waits run
outside that mutex. Eight active scan connections per database, four database
owners per process and 128 plan/execution slots per Query are separate caps.


### Final local-development scope

The source-bound final record linked above owns current qualification and
remaining limits. The original `fe0bce50` scoped automation and `b99d1001`
metadata App records remain separate; neither is promoted to a new source or
full native memory proof. Recording/consumer publication is independent.
