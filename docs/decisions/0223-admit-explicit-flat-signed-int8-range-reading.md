**ADR-0223: Canonical checked flat signed INT8 record identity**

> **Identity correction — 2026-10-27.** This accepted helper record was first
> written under provisional ADR-0221. Published main assigned that number to
> the HDFS keytab/token decision and reserved ADR-0223 for this helper in #783.
> ADR-0223 is the canonical identity. The complete originally accepted body below
> remains byte for byte, including its provisional heading and links. This
> correction changes no accepted decoding, dependency or resource policy.
> [PR #780](https://github.com/prisena/prisena/pull/780) remains the component
> implementation; native Paimon PK adoption is a separate required gate.

Original accepted body SHA-256: `1d8dc06289cbe61722a8da37888ca1b4f0badf29bc3d8a4af646a70ae9879076`.

---

# ADR-0221: Admit explicit flat signed INT8 range reading

- **Date:** 2026-10-26
- **Status:** Accepted for the narrow checked-helper implementation direction
  under ADR-0214. Source/component verification, application artifact adoption
  and native Paimon PK row acceptance remain separate gates.
- **Related:** [Paimon scope](0214-reintroduce-local-read-only-paimon-plugin.md),
  [explicit ranges](0197-admit-explicit-checked-column-range-source-profile.md),
  [helper contract](../../crates/prisena-parquet-admission/README.md),
  [Paimon plan](../PAIMON_PLUGIN_PLAN.md).

## Context

The independent official Paimon PK oracle observes `_VALUE_KIND` as physical
INT32 with signed logical `INTEGER(8,true)`. The checked helper's original
selected-scalar policy refuses that type. Pinned Parquet 59.3.0 constructs an
Int32 intermediate and narrows to Arrow Int8 with an unchecked `as i8`; an
out-of-domain PLAIN value can silently wrap, and an invalid unused dictionary
entry can escape a check applied only to emitted rows. The source facts and
actual Java observations remain distinct in the
[reference record](../research/paimon-pk-reference-oracle-20261026.md).

A P5 prerequisite therefore needs explicit type selection and complete payload
validation without silently changing existing captured or range callers. A
physical-file reader alone supplies neither Paimon logical rows nor table
source authority.

## Decision

Add the source-neutral method
`RangePreparedParquet::reader_with_flat_signed_int8(selected, batch_rows, control)`.
It takes the same selected leaves, batch rows and current `PhysicalControl` as
`reader`, and returns the same `RangeBatches` and explicit batch leases. There
is no public policy enum, Boolean, replacement source or alternate decoder.
`prepare_ranges`, ordinary `reader`, borrowed visits and captured-owned readers
retain their original scalar subset. Internal scalar interpretation is per
scan and cannot mutate a shared prepared source's policy.

The named method adds only a selected flat leaf whose descriptor path has one
component, physical INT32 and logical `INTEGER(8,true)`. A matching converted
annotation is allowed; legacy-only `INT_8`, unsigned8, signed16 and nested INT8
remain outside this addition. Existing footer preflight still rejects logical/
converted conflicts and a wrong physical type. Actual wire controls must show
logical-only, matching dual and legacy-only representations; do not infer
explicit wire provenance from an unverified normalized annotation. At the
selected pinned source, logical input may populate its matching converted
annotation, while legacy-only input retains logical absence.

Before any Arrow handoff for the selected Row Group, the original checked
PLAIN walker verifies the exact four-byte-per-value extent and every signed
little-endian INT32 is in `[-128,127]`. Apply the same check to every PLAIN
dictionary entry, including unused entries, before Arrow can narrow it.
Dictionary IDs keep their existing hybrid/count checks. Out-of-domain values
are malformed input, not an unsupported feature or a successful partial read.
No post-Arrow cast substitutes for this preflight.

Wire values and dictionary storage remain four bytes each. Retain the current
conservative scan/Arrow reservation, including the overlapping Int32 input and
Int8 output. Use actual scalar/leaf Layout in projection quotes, charge an
additional work step per checked value and preserve original typed interruption
and checkpoint behavior. The value check constructs no new value storage.
Every existing footer, row, schema, source-request, Page, codec, work, batch and
joint working ceiling remains unchanged. Cloning grants no extra allowance.

Reuse the original cursor, checked Pages/RowGroups and Arrow implementation.
Real validated EOF alone establishes completeness and physical counts. Retained
arrays and every downstream buffer alias still need their original explicit
range lease after reader/producer drop; narrower output does not authorize
early payment release. This decision adds no source descriptor, path lookup,
Session, Job, runtime, SDK account or provider authority.

## Alternatives and required evidence

Globally widening scalar selection would change callers that never selected
this profile. A public generic policy/Boolean would add an unnecessary
configuration contract for one narrow addition. Forking the reader would
separate bounds and ownership proofs; checking a cast result cannot recover a
wrapped original value or an unused invalid dictionary entry. A broader legacy
or nested profile needs an explicit later choice and its corresponding evidence.

Verify literal extrema and nulls, full PLAIN and dictionary domain checks,
unused dictionary poison, actual wire annotations, original-reader refusals,
every observed cancellation checkpoint, exact/one-less admission, last buffer
aliases and an independent requested-Layout peak including narrowing overlap.
An external-crate doctest must compile the named method from the ordinary
non-test library. Run both helper feature modes and strict checks with exact
source/artifact records; these checks are not whole-heap or RSS claims.

The earlier private `cfg(test)` prototype at `42e2d8f0` is predecessor evidence:
`/tmp/prisena-paimon-p5-int8-validation-20261026/summary.json`, SHA-256
`065bff5d68d48accbc1eca99b0312d23cd1976eb4a51029c8be987808955d74f`.
It does not qualify the public method; rebind the public source and executable
units separately. Preserve the original official input/Java/golden bytes and
the pinned dependency graph. This decision changes no dependency, patch,
capability, native Paimon mapping or P/W policy. The 66-column PK mapping,
merge/sequence/row-kind semantics, delete/DV application, admitted evolution,
closed Worker and native acceptance remain required by the Paimon plan.
