> **Zstandard follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes moving the shared native library to `zstd-sys`
> 2.2.0+zstd.1.6.0, which Parquet 60 requires, with `zstd-safe =7.4.2` and
> runtime 10600 for this decoder. Its static-context path, bounds and
> gates below are unchanged. Until it is accepted, the body below remains
> the selected cohort.

# ADR-0215: Use bounded Paimon metadata protocols and caller-owned static Zstandard

- **Status:** Accepted implementation direction for the owner's ongoing local
  read-only Paimon request on 2026-10-26. Component verification, native
  metadata adoption and row admission remain distinct gates.
- **Date:** 2026-10-26
- **Scope:** The metadata prerequisite for
  [ADR-0214](0214-reintroduce-local-read-only-paimon-plugin.md).

The official Rust0.4.0 core/provider requires an older engine cohort and
unconditionally includes additional physical-format packages. Its ordinary
manifest path does not establish this application's prior allocation or source
ownership. The [source probe](../../spikes/paimon-reintroduction/SOURCE_PROBE_REPORT.md)
records that evidence without claiming a compiler-qualified port. The current
official Java writer and both fixture corpora use Zstandard metadata frames
without declared content sizes, so rejecting those frames cannot deliver the
ordinary metadata target.

Implement metadata interpretation in the source-neutral `prisena-paimon` leaf:
bounded JSON v3 declarations, neutral OCF framing/schema capture, a closed
all-field binary-record scanner, explicit typed normalization, and complete
base-plus-delta file-identity reconciliation. This path constructs no Arrow
metadata and grants no existing `CompleteOcf` token. Compare selected recipes
against the official Java `FileEntry.mergeEntries` result and keep planned
DataSplits separate from complete metadata-active state. Original BinaryRow
serialization and its in-memory representation remain distinct evidence.

For the optional `metadata-zstd` component, select exact registry
`zstd-safe=7.2.4`, defaults disabled, with `std` and `experimental`, using its
`zstd_sys` re-export in one narrow unsafe module. The root lock retains the
unchanged existing published `zstd-sys2.0.16+zstd.1.5.7` and native Zstandard1.5.7. Its
runtime must report10507. These are the application's existing package
identities, with a new direct optional edge and binding feature; no source
replacement, vendor patch or engine upgrade is selected. Preserve original
archives/manifests/licenses and exact root checksums recorded in the
[source guide](../research/paimon-zstd-metadata-admission-20261026.md).

Use `ZSTD_initStaticDCtx` over caller-owned, eight-byte-aligned storage and
`ZSTD_decompressDCtx` into the actual caller-owned destination. The helper
allocates no context, supplies no dictionary and never frees a static context.
Source and output are each at most1MiB, workspace at most128KiB, frame window
at most8MiB, and internal blocks at most256. Require one ordinary exact frame
with no trailing input. A known output size above capacity refuses; unknown
size decodes under the same fixed capacity. Check interruption before native
construction, during the bounded block prepass and after the actual decode;
failed or canceled output remains unpublished scratch.

These source choices authorize only their component implementation and
qualification. Before a native factory uses them, qualify its exact bundled
source/artifact/features/C flags and allocator backend; close native heap,
stack, work and cancellation bounds; and cover source, arena, output, Rust
containers, copies, errors and aliases with original prior payment through
their real final release. No `pkg-config`, environment-selected system library,
alternate constructor or streaming decoder silently inherits this profile.
Runtime version, fixture success and context size alone are insufficient.

Metadata Open must additionally enforce capture-wide member/byte/decoded/work
ceilings, descriptor-relative source authority, exact required witnesses and
atomic retained publication. Preview/Query need their own admitted table
semantics, physical readers, original Query P/W ownership and final source
fences. This decision admits neither native Paimon metadata nor rows by itself,
and does not change existing Avro/ORC/Parquet or generic Complete OCF behavior.
