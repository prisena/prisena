# ADR-0199: Admit complete OCF records through a neutral guarded path

- **Date:** 2026-10-23
- **Status:** Accepted for the optional neutral prerequisite; scoped source/gate
  and affected native regression are recorded in the
  [acceptance](../research/complete-ocf-admission-acceptance-20261023.md).
- **Scope:** Optional complete-record admission in `prisena-ocf` and an excluded
  consumer proof. No application table format or provider is selected here.
- **Related:** ADR-0187, ADR-0196 and ADR-0198 retain their accepted bodies.

## Context

OCF Header/schema/framing inspection can seek past stored payloads. It does not
prove every datum valid or cover a later reader's constructors. Iceberg planning
needs complete metadata inputs before official normalization can discard raw
information. A Preview prefix, successful projected column or second unbounded
reader cannot supply that proof. Codec features also do not identify which
unified backend an allocation allowance actually covers.

## Decision

Add the optional `prisena_ocf::complete` module under `complete-records`, which
selects existing checked records. Its `check_complete` uses the existing shared
framing/schema and checked synchronous Arrow reader, on the exact immutable
source Arc and its already covering original owner. Keep the default crate
JSON-only and all existing Avro/public reader identities, traces and policies.
Selecting codec features alone never opts a legacy caller into Complete policy.
There is no second binary scanner, decoder, executor or source-opening path.

The constructor profile targets the audited macOS/aarch64/Rust 1.98.1
source/toolchain/cohort. Unsupported layout witnesses refuse. One public
versioned family, `AcyclicNullableMetadataV1`, permits a bounded
nested record graph, exact nullable pairs, arrays/maps, acyclic references and
the enumerated scalar/fixed/logical combinations. Defaults are first-branch
null or integer zero. Unsupported recursion, unions, kinds, attributes/defaults
or logical pairings refuse explicitly. Flat scalar profiles remain internal
test controls. This family proves neutral decoded values, not official Iceberg
semantics, reader-schema resolution or fidelity of discarded raw encodings.

A single mutable `CompleteControl` and owned checkpoint carry original typed
interruptions and prior working permits through framing, schema, constructor,
codec and all-column record work. Prior admission covers overlapping capture,
JSON/schema expansion, reader/decoder, buffer growth, output controls, retained
batch aliases and error storage. Check liveness again immediately before
constructors, including after a successful reservation can arm cancellation.
Do not derive an allowance from observed fixture peaks, a compression ratio,
row caps alone or post-construction accounting.

The synchronous Header and batch visitor callbacks see borrowed evidence and
the same current control. Caller-created containers, copies, domain structures
and dynamic errors need their own original covering permits. Complete drains
all writer columns and all blocks to actual EOF without a row limit. The
returned token records the exact family/profile and actual final row/batch/EOF
observations. It grants no future source, reparse or materializer authority.
Any later official parser or Query needs fresh constructor admission.

The first profile freezes source 1 MiB, Header 256 KiB, schema JSON 16 KiB, total 4,096
records, batch 64, expanded 256 nodes, value 64 KiB and checked batch accounted bytes
2 MiB, with the additional framing/work/collection limits in the source guide.
That batch counter is distinct from the total prior working reservation, which
also covers every retained batch and overlapping constructor/decoder allocation. These are named
finite prerequisites, not a general table-format capability or production
Query P/W policy. Widening the family or ceilings requires a new reviewed
profile and source-bound verification.

## Owners and failure

A success token or its owning failure must outlive every visitor-retained raw
Arrow alias. A naked Array/RecordBatch clone does not automatically carry a
permit. Producer EOF/drain does not release storage still needed by aliases.
A caller that publishes independent outputs must retain the original covering
token/permits through their actual last Drop; copying or wrapping them has its
own prior allocation obligation.

Failure keeps its original cause before its prior guards in drop order. The
public wrapper permits borrowed cause inspection and an original error source
chain, not a consuming operation that separates cause and guards. Cancellation,
resource refusal, invalid input and unsupported profile remain distinct. Do not
turn interruptions into String-only parser errors or let an owned error payload
escape after its covering guards disappear.

## Native Deflate identity

Add explicit `complete-native-deflate = [complete-records, deflate, dep:flate2]`
and an optional direct exact `flate2=1.1.9` edge, default features disabled,
with `zlib-rs` selected. The admitted native profile is the audited
macOS/aarch64/Rust 1.98.1 cohort using zlib-rs 0.6.6 with its Rust allocator.
This does not change the application selection or authorize arbitrary feature
graphs. Existing root package identities remain pinned by the root lock.

A source-derived low-level prepass reserves native state before construction,
uses bounded input/output/work and requires StreamEnd plus exact consumption
of each stored compressed extent. It has a separate 1 MiB/block, 4 MiB aggregate
and 8,192/32,768 call ceiling. The existing final checked reader still performs
its own complete all-column decode; its distinct prior bound includes real
stored/input/old/new/output/error overlaps and native state. Prepass counters
are labeled prepass observations, never fabricated final per-block metrics.
Trailing bytes, truncation and exhausted aggregate/work budgets refuse.

Before accepting a selected build, the dedicated actual-lock/artifact gate
must bind prepass and final reader to the same flate2 package/artifact, selected
zlib-rs backend with no C backend, audited zlib-rs allocator/std features,
JSON/Arrow features/layouts, toolchain and source snapshots. Public size guards
alone are insufficient. Gate inputs identify exact build fingerprints and a
same-round source stamp; do not infer the newest artifact or reuse stale probes.
Compiling miniz alongside zlib-rs does not make it the selected backend.

Cargo cannot expose another dependency's unified features through local cfg.
Enabling this public feature is therefore an explicit supported-cohort
precondition, backed by that accepting build gate; it is not proof for arbitrary
external feature unification. Do not substitute miniz/C or increase an allowance
silently. A different backend/target/toolchain requires its own source decision
and complete verification.

## Consequences and acceptance

Domain Header meaning, field IDs, metrics and normalization stay outside OCF.
An excluded consumer owns Iceberg-specific raw duplicate/negative/unknown-ID/
bounds checks and fixture provenance. It is a proof, not an application
Iceberg parser/provider or new format declaration. Original cached fixtures
and trusted derived fixtures keep distinct identities; the original trailing-
byte PyIceberg sample remains a strict-profile refusal. Do not copy official
Iceberg semantics into the neutral leaf.

Require legacy public/type/trace preservation; default-light, checked/null,
native and codec-unified tests and strict Clippy; inventoried reader/source
and actual cohort gates; an independent locked consumer with its ordinary
target; requested-Layout/retention/failure probes with positive controls;
preconstructor reserve-armed cancellation; all-column EOF and zero-width work;
real source/Arrow/error aliases and final release. Record exact source/input/
artifact identities and preserve failed or interrupted attempts separately.
Changes to shared capture/reader behavior also require workspace/Worker and
fresh native Avro/Parquet regression. Only completed records count as acceptance.

No SDK/runtime, filesystem/network, permission, source grant, wire, catalog,
format capability or default-product change follows. Complete official metadata
normalization, held-source/current-Query binding, metadata/DV constructor proof,
Delta/Iceberg rows and migration P7/P8 remain required.
