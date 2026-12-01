> **Arrow 60 follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes re-basing this snapshot on the published `arrow-avro-60.2.0.crate`,
> SHA-256 `ee843c3d6581309f43323ddb6a6e4a3a5e03b7318874128e3ab6eb6fda631ea3`.
> That release assembles fragmented Header and Block sync markers and rejects
> a mismatched repeated Block marker itself, so the recorded patch covers six
> files and no longer changes `src/reader/header.rs`. The checked contract
> below is otherwise unchanged. Until it is accepted, the body below remains
> the selected snapshot.

# ADR-0187: Adopt an inventoried checked Avro reader

- **Status:** Accepted on 2026-10-21 under the owner's instruction to finish
  the staged local read-only ORC/Avro reintroduction of
  [ADR-0184](0184-reintroduce-orc-and-avro-through-generic-plugins.md).
- **Date:** 2026-10-21

## Context

The published `arrow-avro =59.3.0` reader fits the application's Arrow 59.3.0 /
DataFusion 55.1.0 cohort, but the P1 probe reproduced fragmented Header sync
corruption, accepting a corrupt repeated Block marker and a short-Snappy panic.
Subsequent source review found missing allocation/work admission and semantic
checks. An ordinary roundtrip cannot admit that reader for user input. Local
OCF inspection, Preview and Query need a checked reader and a bounded capture
without reviving the archived adapter or replacing the shared engine cohort.

## Decision

Maintain the complete published `arrow-avro-59.3.0.crate` snapshot under
`third_party/arrow-avro`, selected by one root Cargo patch. Its immutable
crates.io archive SHA-256 is
`9145b685d586482102e4fe3d40349fe00086c0b219d51cae9daaead4698849ea`.
Preserve all 30 published source/package files, package name/version,
manifests, dependency declarations, original lock and Apache-2.0 LICENSE/NOTICE.
Record both original and checked file hashes and the exact seven-file source
patch. The application lock governs its resolved graph; shared Arrow and
DataFusion versions, the published engine policy and the credential adapter
pin remain unchanged.

Only the synchronous Object Container File path through `prisena-avro` is
admitted for application input. Its `Read + Seek` capture bounds Header maps,
schema JSON, names/references/attributes, Block count, declared rows, retained
storage and actual delivered metadata/framing reads before materialization.
It validates every captured extent and repeated sync marker while seeking past
payloads. Declared record totals are not decoded-row or payload-validity claims.
Schema inspection retains unions, named references and original JSON; recursive
or unsupported finite Arrow mappings remain inspectable with an explicit row
reading limitation. Expanded schema nodes and metadata bytes are admitted
before Arrow builds per-field decoders.

The checked reader limits stored and decoded Block bytes, records, nested
collection items, copied values, null padding, cumulative decoded work and
accounted batch storage. It validates complete fragmented sync markers before
decode, codec-output/workspace limits, Snappy extent/CRC, collection byte
extents, scalar representation and terminal framing/count coherence. Zero-width
records retain their counts, and dense-union offsets reset at batch boundaries.
Boolean bytes must be 0/1, decimal unscaled values must fit declared precision,
and unsigned Avro duration months/days that cannot fit Arrow's signed interval
components fail explicitly. Projection does not bypass these scalar checks or
negative-count collection work admission. One error permanently ends a producer.
An explicit Preview prefix stops record parsing at its requested row count;
framing/sync and codec validation still cover each complete required Block.

Keep default features disabled and select only Deflate, Snappy, Zstandard,
Bzip2 and XZ codecs, alongside uncompressed OCF. Async/object-store producers,
reader-schema/default resolution, single-object/Confluent/Apicurio encodings,
custom Arrow types and writer capabilities remain outside application authority.
Preserving their published source does not grant them equivalent safety or
support. The fixture generator is test scaffolding and grants no Generate
capability.

The Host supplies the source descriptor. The plugin does not reopen paths;
source authority, Revision fences, deadlines, Session retention and frozen Job
result bounds remain in the existing generic path. Each Query physical scan
constructs a fresh checked blocking producer after component-memory admission.
Its shared drain closes registration and waits for actual producers to drop
before the Query guard validates the final source Revision. Estimates are
component accounts, not RSS measurements. Source-byte and batch-work bounds do
not replace the frozen IPC/cell/result retention policy. No remote source or
default-product promotion follows from this dependency exception.

## Verification and maintenance

`bun run avro-source:check` compares the snapshot to the immutable upstream
archive, complete hashes and exact patch without network or source mutation.
The archive may come from Cargo's cache or verifier `--archive PATH`. The
snapshot's independent locked checks exercise all six codecs, exact and
one-smaller budgets, malicious windows, all fragmented marker splits,
zero-width work, schema/primitive regressions, prefix semantics and first-error
termination without an external fixture repository. Run these checks and
strict Clippy along with the application locked/selection/Host/Worker gates.
Admission also requires native Open, Preview, Query, Bytes/detail, source-change,
cancellation and Session-lifetime acceptance; this record is not that evidence.

Update the archive identity, inventory, patch and application lock together,
repeat source review and adversarial/native gates, and record a new source
policy if the origin or trust boundary changes. The repository owns this
maintained decoder surface until a published release supplies equivalent
checked seams. The plugin/build guides own current limits and tested acceptance.
