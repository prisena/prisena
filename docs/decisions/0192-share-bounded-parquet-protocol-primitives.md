# ADR-0192: Share bounded Parquet protocol primitives

- **Status:** Accepted on 2026-10-22 as a prerequisite of the approved local
  table migration. Implementation and verification belong to
  [the migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md).
- **Date:** 2026-10-22
- **Refines:** [ADR-0161](0161-upgrade-the-published-engine-and-toolchains.md)
  only where it confines the pinned raw-header parser to `prisena-parquet`.
  Its exact parser, engine, lockfile and toolchain policies remain in force.

Delta checkpoints and Iceberg table data require bounded physical Parquet
handling while each format keeps its own semantics. Reaching another declared
format's leaf would violate plugin isolation; copying its defensive protocol
would give one parsing constraint several owners. Share the narrow protocol
in `prisena-parquet-admission`, with no source authority, Host, SDK, Worker,
DataFusion or presentation ownership. Keep Parquet Page scanning, source-read
accounting, inline decoding, Page detail and the field recorder behind the
existing private `prisena-parquet` inspection interface.

The shared Page-header protocol uses the same published
`polars-parquet-format =0.1.0`, default features disabled. Its cumulative
allocation-policy formula, default 64-level unknown-field skip, binary-safe
unknown-field handling and separate caller-owned source-read ceiling remain
unchanged. Both the private Parquet facade and future checked table readers
may use it. This changes the parser's workspace ownership, not its source,
resolved version, decoder behavior or its evidence meaning. The package remains
outside Host/schema-export graphs. No Polars engine is added.

Add a separate source-neutral Compact footer preflight before later metadata
materialization. It walks complete immutable footer bytes with finite source,
depth, field/container, binary, integer and work limits, checks the selected
published reader's known wire shapes, and preserves the caller's interruption
failure. It builds no metadata tree. Unknown fields remain bounded protocol
work rather than a second interpretation of known fields. Its statistics are
protocol/count observations; they are not allocator measurements, RSS limits,
semantic schema validation or authority to read rows.

The first delivery shares the existing header protocol and supplies footer
preflight only. It enables no checkpoint decoder or new row route and changes
no existing Parquet footer materializer. Later table readers must separately
admit actual metadata/schema construction, source extents, codecs, levels,
dictionaries, expanded scalar output, batch storage and complete recipe
closure, under the current Job's resource/cancellation/Revision rules. A bounded
footer or Page header alone proves none of those. Engine/provider adoption or
an inventoried source patch still needs its own decision and source gates.

Keep the immutable root lock and the DataFusion 55.1.0 / Arrow-Parquet 59.3.0
cohort. This sharing needs no new external version, engine fork, credential
policy or native permission. Preserve the original ADR-0161 body and add only
a scope-follow-up preface pointing here.

Verification covers mechanical header equivalence, its existing field/byte
recordings, hostile lengths/counts/wire types/integers, unknown binary fields,
exact and one-smaller limits, interruption and independent scratch-allocation
regressions. Exercise real compatible footer bytes, all affected locked Rust
and Worker gates, unchanged wire/evidence and native Parquet behavior before
merging. Actual checkpoint/row admission requires its own later evidence.
