> **Arrow 60 follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes re-basing these inventories on official core
> `90e454aa51863afd0ad70dd92cf0a2aed1995e07` and provider
> `ef8b51f958f66cd62ca939cb9fe4328e6abdbfac`. The checked normalizer and
> execution-bound metadata-reader injection decided below are re-applied to
> the new sources, and the P1 lock/cohort probe is re-run at the new
> revisions. Until it is accepted, the body below remains the selected
> snapshot.

# ADR-0208: Normalize checked Iceberg records through inventoried official sources

- **Date:** 2026-10-24
- **Status:** Accepted for the inventoried excluded sources and compiled proof.
  Complete OCF bridging, production admission and native adoption remain
  separate gates.
- **Scope:** Complete exact upstream Iceberg core/provider inventories, a narrow
  checked-record normalizer and actual execution-bound metadata-reader injection.
  No application dependency, source capability or row admission.
- **Related:** ADR-0188, ADR-0196 and ADR-0198–0207 remain intact.

> **Publication context — main-based candidate, 2026-10-24.** The accepted
> finite excluded decision below is preserved verbatim from the private proof.
> Source 7f647ac4 is based directly on actual merged B1 #716 at 60a5a67c;
> all 583 source files/modes equal historical 4dc795c0. Fresh 22 tests (zero
> ignored), strict, source/cohort/refusal/format and actual host metadata/artifact
> gates pass at code head 7f647ac4 on this actual parent, with all five 588-entry
> source pre/post snapshots equal. Independent Standards and Spec reviews at
> 04232785 each report 0 actionable findings; PR #717 publication remains
> pending. Related runtime/source-closure and actual-context work remains
> separate and is neither adopted nor required by
> this independent source mechanism. Complete OCF bridging, application dependency
> adoption and native plugin/source/row authority remain separate gates.

## Context

Complete bounded OCF decoding does not itself provide official Iceberg schema
resolution, partition projection, manifest defaults or sequence inheritance.
The selected public raw-byte readers start another Apache Avro reader and hide
their normalization types. Reimplementing these semantics in a format adapter,
or converting logical Arrow values through JSON, would duplicate or lose the
rules that the official provider must use.

The real provider planning path uses a concrete metadata cache. Implementing an
unused public cache trait cannot route that work through the current Query's
admitted metadata. A checked normalizer alone would still permit a second raw
reader unless the actual execution/planning path receives its checked reader.

## Decision

Preserve complete official source workspaces at exact Git identities: Iceberg
core0.10.1 `5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` and provider0.12.0
`b641e5ebe9e92967499ae7e440ba10d7797712df`. Retain original manifests, property
macro, fixtures, notices, licenses and inward symlinks. Verify original Git
archives, complete source sets/modes, selected modifications and canonical exact
patches. Use independent checks over the P1 lock/cohort; root application
dependencies and its Rust floor remain unchanged.

Add one focused checked-record namespace inside official core. Its initial
PrimitiveValuesV1 input is already checked Apache Avro Value plus the exact
frozen writer schema, with a documented restricted representation profile.
It is not an Apache binary reader, an Arrow re-encoder or a proof that any
arbitrary Value came from complete bounded OCF decoding. Refuse unsupported
decimal/UUID/recognized logical-value/Fixed/Enum/Map/Ref/general-union and V3
representations. Iceberg's metrics array carrying logicalType:"map" remains an
ordered Schema::Array/ListArray of KV records, retaining duplicate observations;
it is distinct from Apache Schema::Map and does not admit that lossy map form.
Primitive Bytes preserve original width.

Require the exact decoded writer shape: complete writer fields in their original
order, real nullable-union discriminator and exact primitive variants. A value
validator that accepts omitted nullable fields or naked union branches is
insufficient. Absence in the writer schema remains distinct from an omitted
decoded field. Reuse the official canonical V1 reader-schema resolution, private
DTOs, Resolved deserializer, partition projection and try_into conversions.
Factor parent inheritance once and apply it per actual manifest occurrence.
Preserve existing legacy behavior, including its V1 nullable-snapshot limitation;
do not infer V3 support from the source namespace.

Before lossy official metric maps, check duplicate IDs, invalid counts and known
typed bounds. Unknown IDs may represent legal schema evolution: validate their
raw shape while preserving official handling, rather than labeling all of them
corrupt. Preserve genuine counts, nulls and sequence values; missing optional
evidence is not a fabricated zero.

Inject a checked metadata reader through the actual TableScanBuilder and both
planning contexts. Some selects only the injected route; missing/error never
falls back to cache, FileIO or another Apache reader. None retains the existing
legacy path. The static provider's actual DataSource::open invokes a factory
with the original execution Arc<TaskContext> before scan metadata work, and
passes that reader into the real planning route. Repeated physical executions
obtain the current reader again; clones retain this requirement. Preserve
original owning errors through the checked route without changing legacy error
encoding. No catalog, mutation or physical data/delete reader is newly admitted.

## Trust and verification boundaries

The source mechanism is not a complete OCF-to-Value bridge or a production
allocation allowance. Before native use, prove exact writer schema, field
presence/order, null branch and raw representation from the existing checked
reader. Add no second binary scanner or canonical re-encoding of lost data.

Original P must precede every schema/resolver/default/DTO/RawLiteral/partition/
metric/Datum/container/error constructor and overlapping reallocation. W covers
actual execution. A reader, Manifest or Snapshot Arc does not automatically
cover independently cloned nested/Arrow/Bytes/error values; retain original
covering owners until their actual last Drop. A positive owning-error test is
not a general allocation proof. Register and join actual asynchronous metadata,
delete/index and physical work, cancel/stop on every outcome and validate final
Required source independently of account zero. These are later native gates.

Run exact source/patch/set/mode verification, real tamper/extra-source/outward-link
refusals, complete P1 cohort and application-engine identity checks, locked
independent tests/strict checks and focused source format. Differential tests
use trusted public raw readers as the fixture oracle, then exercise the real
provider with original task identity, repeated scans, warmed-cache isolation,
missing inputs, typed error last Drop, parent occurrences and empty/historical
snapshots. Uncompiled tests supply no passing evidence.

Root adoption requires an explicit dependency/Rust-floor decision, complete
constructor and source/task admission, the checked physical/delete route and
confined/native Preview/SQL acceptance. Application Rust1.94 remains unchanged;
these independent sources require1.95. Iceberg P5/P6, Delta and the migration
closeout are not completed by this source prerequisite.
