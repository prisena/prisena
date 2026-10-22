# ADR-0194: Inventory Delta provider read-context source

- **Date:** 2026-10-22
- **Status:** Proposed; independent checks and review pending.
- **Scope:** Excluded P4a source/harness proof under ADR-0188. A root Cargo patch,
  application adoption, application Rust-floor change and row capability require
  a later decision.
- **Related:** ADR-0161's engine/toolchain policy, ADR-0189's local source
  authority and ADR-0192's source-neutral physical admission boundary remain.

## Context

The published provider constructs kernel metadata handlers, directly fetches DV
physical footers, and separately constructs its real Parquet scan factory.
A custom LogStore/ObjectStore cannot cover all three paths. Inline DVs bypass
stores and conversion can allocate masks before later footer/cardinality checks.
Metadata-only COUNT can use declared Add statistics without a data-reader call.

The actual DataFusion Session is available at scan; an Inspection Session/Open
runtime cannot stand in for the accepted Query's frozen settings and execution
lifetime. P3's bounded whole-member checkpoint helper is not a streaming data
reader. These facts justify a source seam proof, not production row authority.

## Decision

Retain the **complete published deltalake-core 1.1.2
package** under `third_party/deltalake-core`. Preserve normalized/original
manifests, upstream Cargo.lock, LICENSE and every other published file. Maintain
one exact read-context source patch and inventory each upstream/checked file
hash. An offline verifier checks archive identity, complete inventory, changed
file allowlist, exact patch and allowed maintenance extras.

Select the patch **only in its independent `checks/` workspace**, with that
workspace's local crates.io patch and lock. Application `Cargo.toml`/`Cargo.lock`,
plugin declarations/capabilities, generated wire, default selection and native
permissions stay unchanged. Keep registry `buoyant_kernel =0.28.1` and
`buoyant_kernel_engine =0.28.0` unpatched. Preserve the DataFusion 55.1.0 /
Arrow-Parquet 59.3.0 / object_store 0.13.2 cohort; pin the three protobuf helpers
at 55.1.0 in the independent graph.

Core requires Rust 1.95.0. Declare that floor for excluded checks; do not lower
the original manifest or change the application's 1.94 claim. Tested toolchain
1.98.1 remains. Future application adoption must decide its floor explicitly.

The source adds `DeltaReadContext` and seven existing-file modifications.
The interface covers these obligations:

1. Construct kernel engine/readers from the actual scan-time DataFusion Session
   and current Query scope. Repeated scans/self-joins use fresh consumable
   readers over immutable admitted metadata.
2. Admit full selected Add URLs and declared sizes before URL-to-path
   projection, including explicit selection and runtime pruning. Route
   **both** direct DV footer loading and real scan reader construction
   through checked hooks. Cache misses cannot fall back to DFParquetMetadata
   or default factories. Unknown/foreign/presigned identities refuse before
   backend resolution; write refusal stays an independent defense.
3. Admit the exact selected DV descriptor before kernel conversion, including
   inline DVs. Retain encoded/decoded/mask reservations while every result,
   padded mask or plan consumer still owns the allocation.
4. Preserve checked-required intent through serde but serialize no context,
   authority or Job owner. A restored checked provider must refuse before any
   read or metadata-only shortcut until explicitly re-bound. An optional
   context with `serde(skip)` alone is insufficient.
5. A checked COUNT cannot trust Add.numRecords alone: obtain physically admitted
   counts through the checked route, or disable that shortcut. This also covers
   optimizer-visible Exact row statistics after scan construction; skipping
   DeltaScanMetaExec alone is insufficient. Preserve declared stats as evidence.
6. Keep official snapshot/mapping/partition/pruning/DV semantics and the actual
   DeltaScanExec data route. Preserve its exact executed physical-plan Arc for
   terminal evidence; do not substitute MemTable/ListingTable or rebuild metrics.
7. Preserve original Job failures, cancellation, real producer/reader drain and
   final source fence. Scope ownership outlives blocking tasks; counters and
   future abortion are not drain proof. Add no executor abstraction unless the
   harness proves current runtime ownership insufficient.

Default upstream behavior remains for callers that never choose checked-required
mode. Checked callers never silently fall back. If unchanged kernel conversion
cannot be bound to the exact preflighted bytes/descriptor/reservations, stop and
require a separate checked kernel source decision.

## Consequences

This selects a reproducible source-maintenance surface and proves provider
routing. It does not select the package in the application or admit untrusted
native data. Stock handlers and immutable trusted fixtures may show routing,
default compatibility and row semantics; they prove no production allocation,
source-authority or cancellation contract.

Range-backed Page/codec/level/dictionary/Arrow admission, full DV/sparse-index
preflight, aggregate queues/reservations, Preview bridging and native Query/Run
acceptance remain P4b+. Local read authority still derives from the Host's
delegated table root, never a display path or virtual URI.

## Alternatives

- Registry core plus only a custom store misses engines, direct footers and
  inline conversion.
- Copied provider semantics or loose-Parquet scans lose table interpretation.
- Patching the shared engine/kernel first widens source maintenance before a
  core seam and public kernel traits have been shown insufficient.
- Immediate root adoption/MSRV change conflates source feasibility with
  unproved production resource authority.

## Acceptance and revisit

Accept this excluded source decision after exact inventory/patch/cohort
verification and a locked compile/test/strict-Clippy/fmt run. The independent
seam proof exercises actual positive DeltaScanNext/P1 rows, separate refusing
hooks, different frozen Sessions, repeated scans/self-join, required-context
serde failure, malformed declared COUNT, identity/write refusal and actual
owner/started-task release. Label each cleanup experiment by the producer it
covers; complete hidden-runtime/handler drain remains an application-adoption
gate, alongside streaming/DV/source admission and native integration.

Label routing assertions separately from actual admission: a refusing sentinel
does not prove a checked reader exists. If a gate fails, revise the seam before
acceptance. Package upgrades, new kernel patches, changed serde or runtime
ownership, and application adoption require fresh decisions/revalidation.
No native or full-goal acceptance follows from this record.

The exact archive SHA-256 is
`dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c`.
The [source guide](../../third_party/deltalake-core/README.prisena.md) owns
complete identity, current limits and commands; the
[migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) owns tested sources/results.
