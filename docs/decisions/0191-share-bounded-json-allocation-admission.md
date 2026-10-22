# ADR-0191: Share bounded JSON allocation admission

- **Status:** Accepted on 2026-10-22 as an independent parser prerequisite of
  [ADR-0188](0188-reintroduce-local-delta-and-iceberg-generic-plugins.md).
  Implementation and verification state belong to the migration ledger.
- **Date:** 2026-10-22
- **Refines:** The shared parser boundary; the checked Avro source and selected
  reader policy of [ADR-0187](0187-adopt-an-inventoried-checked-avro-reader.md)
  remain in force.

## Context

Delta logs and Iceberg metadata can expand source JSON into trees, strings,
collections and format-owned schema indexes. A source-byte limit alone does
not admit those allocations. Avro already preflights writer-schema JSON
before building Values, but that lexical primitive is private to its format
leaf. Copying it into each table leaf would duplicate a security boundary;
reaching another format's leaf would violate plugin isolation.

## Decision

Use the shell-free `prisena-json` crate for source-neutral JSON preflight.
Its `preflight(bytes, limits, checkpoint)` interface validates one complete
UTF-8 JSON value and returns bounded syntax/work statistics before a caller
constructs a JSON tree or format object. Caller-selected finite limits cover
source bytes, nesting, allocation nodes, per-container and total entries,
raw string lengths and aggregate raw string bytes, number-token length and
scanner work. Raw string bounds also bound decoded UTF-8 storage; statistics
state decoded bytes separately. Object keys participate in allocation
accounting; duplicate keys are compared after JSON escape resolution.
`JsonError::Interrupted(E)` preserves the caller's checkpoint failure unchanged.

The scanner owns only bounded lexical state and duplicate-key scratch. It
performs no source I/O, decompression, path resolution, format recognition,
Session management or typed semantic conversion. Successful preflight grants
no source authority and proves neither numeric representability nor format
schema validity. The caller retains the exact admitted bytes, reserves later
construction storage, and admits semantic expansion before invoking builders.
Statistics are logical syntax/work counts, not allocator measurements or RSS.
Work includes scanning, string decoding, key comparison and duplicate-index
slot movement. JSON numbers are checked as source grammar without floating-
point conversion. The [crate guide](../../crates/prisena-json/README.md)
owns exact counters and interface limits.

Avro is the first application caller. Extract its existing lexical boundary
and map the current Header, JSON-node, nesting and string ceilings to the
shared limits. Keep its captured schema graph, named-reference handling,
expanded Arrow-schema admission, Open-only limitations and row policy in
`prisena-avro`. This changes no checked Arrow Avro snapshot, patch inventory,
codec selection or version policy. Full OCF datum/decompression admission is
separate from JSON preflight; Avro Open continues to skip record payloads.

Future Delta and Iceberg leaves may use the same primitive while owning their
Version/Snapshot selection, schema/default/name expansion, resource accounts
and complete format validation. Iceberg manifest/list OCF needs separate
framing, writer-schema and full-record admission. Preview/Query need their
own source, memory, cancellation/drain and Revision gates. This prerequisite
adds neither table dependency/provider adoption nor table plugin support.

Keep the format dependency gate unchanged: formats share this narrow syntax
crate, while format semantics remain in each leaf. The application lock and
existing DataFusion/Arrow, credential adapter and checked-reader policies
continue to govern their respective dependencies.

## Verification and maintenance

Cover complete syntax, UTF-8/escape/surrogate handling, decoded duplicate keys,
exact and one-smaller limits, nested aggregate counts, arithmetic overflow and
interruption during strings, numbers and whitespace. Avro regressions preserve
valid schema evidence and its existing capture/row boundaries. Run the shared
crate and Avro tests, strict Clippy and the unchanged checked-source gates.
The migration ledger records executed checks; this decision is not native or
Delta/Iceberg acceptance. Any future semantic reuse or source-policy change
requires its own reviewed boundary and evidence.
