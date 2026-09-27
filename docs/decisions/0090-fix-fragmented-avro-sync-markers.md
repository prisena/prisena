# ADR-0090: Fix fragmented Avro sync markers and terminate failed readers

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the checked Arrow Avro base under `third_party/arrow-avro` and `prisena-avro` left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted and implemented 2026-09-03; source reconstruction, application-facing reader regressions and generated-output Open/Query gates pass
- **Supersedes:** ADR-0068's direct Git dependency placement, retaining its exact base source and checked-reader policy
- **Relates to:** ADR-0068, ADR-0091, ADR-0089

## Context

The advanced Generator matrix produced valid Zstandard Avro OCF files with
1 KiB Blocks. Apache Avro decoded their rows, and Prisena's Open-time framing
capture accepted them, but the normal Query reader rejected a repeated sync
marker. The same problem can occur with any codec when a 16-byte Header or
Block sync marker spans input buffers.

The checked Arrow Avro source selected by ADR-0068 calculates a fragmented
copy's destination offset from the current fragment length. That overwrites
the wrong portion of the accumulated marker. Its Reader treats errors as
fatal, but core's streaming adapter requested another item after forwarding an
error. This could leave a blocking worker making no progress and prevent Query
runtime shutdown after the failure.

Changing the Generator's codec, Block size or I/O buffer capacity cannot fix
every possible input boundary. Removing sync validation would weaken the
checked-reader contract.

## Decision

Retain the exact `hhhizzz/arrow-rs` base commit
`279ffeceeae212a9d795b1a61cf1b20c5da65001` and the Arrow Avro 58.4.0 interface in
an audited `third_party/arrow-avro` source snapshot. The workspace's existing
checked `arrow-avro` dependency uses that snapshot. Record the upstream file
identity, minimal standalone-manifest adjustments, patch and final source
inventory with a reproducible verifier.

In the Header and Block decoders, compute the next sync-copy offset as
`16 - bytes_remaining` before consuming the current fragment. Retain the
complete repeated-marker comparison, stored-size checks before reservation,
decompression bounds and short-Snappy-checksum checks from the selected source.
Published Arrow 58.4 types and DataFusion 54.1.0 remain the shared engine
interface; the unrelated crates.io `arrow-avro` dependency is not patched.
Async and object-store features of the checked reader remain disabled.

Core's Avro streaming adapter forwards the first reader error once and then
returns. It must never call the reader again after that error. Closing the
consumer also terminates the producer through the existing bounded channel.
This is error handling within the existing read-only Query adapter, not a new
query-cancellation feature or a change in source authority.

## Verification

Require Header and Block marker splits at every interior byte boundary,
fragmented invalid markers that still fail, the retained allocation and
decompression limits, and a consumer whose iterator forbids access after its
first error. Exercise the public checked leaf with fragmented input and the
real Generator's small compressed Blocks through normal core Open and Query.

The vendored source verifier and the locked workspace format/test/Clippy gates
must pass. Generator acceptance remains recorded in
[the Generator contract](../DATA_GENERATOR.md#verification-and-limits).

The application-facing leaf regressions exercise the public ReaderBuilder
under the root lock. Cargo rejects direct execution of the excluded
dependency's dev-tests through that workspace; the duplicate crate-local
tests were not separately run against another dependency graph.

## Consequences

Valid input no longer depends on an accidental read-buffer alignment, and a
malformed or failed reader cannot keep the Query worker alive by being polled
again. The project maintains a narrow source patch until a reviewed successor
contains both this correction and the checked reader's existing hardening.
Replacing the snapshot requires preserving those behaviors, passing the same
focused and application-level gates, and recording the new source identity.
