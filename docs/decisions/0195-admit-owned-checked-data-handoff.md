# ADR-0195: Admit an owned checked data handoff

- **Date:** 2026-10-22
- **Status:** Accepted on 2026-10-23; finite integrated proof and affected
  existing-caller native regression verified at `871394b9`.
- **Scope:** Shared physical-reader/SDK ownership contracts and the excluded
  Delta P4b proof. Application Delta rows and dependency adoption remain later work.
- **Related:** ADR-0192 and ADR-0194 retain their accepted bodies and obligations.

## Context

A borrowed checkpoint visitor cannot cover an Arrow batch retained by a queue,
operator or result after the visitor returns. Producer drain proves reader
cleanup, while buffers may still be alive. The stock DataFusion Parquet
push-decoder also has a different constructor/allocation path from the checked
Page/RowGroups reader; prepared bytes alone do not admit that path.

The current SDK can admit one blocking reader from the actual Query memory
pool. Reusing its producer and the existing checked consumer avoids a second
executor or a copy of official Delta semantics.

## Decision

Add an owned counterpart to the checked physical reader. It uses the same
footer/schema/Page/codec/level/dictionary/alignment admission and Page-only
RowGroups handoff. Immutable source/metadata owners are shared; each reader
has fresh consumable state. No unsafe lifetime extension, self-reference,
unadmitted raw reader or mutable metadata escape is selected.

Each yielded batch carries its actual file-order physical row base and a
separate retention lease. Prepay that lease before the Arrow constructor,
while existing working permits and every outstanding lease remain in the same
joint ledger. Row Group boundaries do not reset file/work/allocation limits.
Use validated cumulative Row Group row counts for physical positions, never a
one-group decoder's local zero or an untrusted ordinal. Empty physical
projection refuses; COUNT can read checked columns and project them away later.
The borrowed visitor keeps its current contract and ceilings.

Add SDK `blocking_batch_source`, sharing the existing producer loop, and opaque
`SourceWorkingOwner` over the **same prior Arc<MemoryReservation>**. The direct
factory receives batch size, checkpoint and this owner only after execution
has reserved its allowance. Keep `blocking_source_table`'s two-argument factory
and existing projection/filter/limit behavior compatible. Cloning the owner
extends one charge; it neither enlarges capacity nor grants source authority.

Use the excluded core's explicit factory-or-FileSource choice. A custom source
receives the actual scan Session, exact store URL, Session-derived Parquet
policy and TableSchema with distinct physical/file-ID/virtual roles. Validate
roles, order and complete schema; initially refuse installed projection/filter
and byte-range repartitioning. Custom errors have no stock reader fallback.

A source that caches planning-time TaskContext resources must validate the
actual execution context before any DeltaScanExec child work. Bind Session,
runtime, memory pool and relevant frozen settings; reject mismatches before
reader construction or reservation. This applies to the complete official
Delta plan. Separately extracting/executing its DataSource child is outside
that plan's binding contract; legacy/CDF providers do not use this seam.

Keep official DeltaScanExec, file IDs, transforms, mapping, partitions,
evolution, DVs and logical output. For non-DV files put residual predicates
before safe limits. For DVs apply no partial row predicate/limit before the
mask; only the exact official whole-file runtime predicate may keep/drop a
file. The original physical-plan Arc remains the evidence source. Residual
file filtering establishes no avoided-I/O claim.

## Lifetime and account

1. Register and reserve before factory/decoder construction on the actual
   Query runtime. The source combines consumer liveness with current Job/source
   checks and preserves original interruption errors.
2. Producer, stream and final queued batch retain working admission. Close
   wakes blocked sends; actual scheduled/running work still requires drain.
3. `SourceDrain` closes registration and awaits producer/reader Drop. EOF/drain
   does not establish death of previously emitted arrays or downstream clones.
4. An explicit batch lease must cover every corresponding live buffer alias.
   Naked RecordBatch/Array clones do not automatically carry that lease. The
   adapter conservatively retains leases in its current Query owner through
   actual downstream quiescence, including result encoding if it aliases data.
5. Source, metadata, decoder, queued/in-progress and downstream-retained buffers,
   plus caller containers, overlap in the original allowance. Query-end/final
   fence cannot release it while consumers survive. Avoid cycles and release
   the original pool charge exactly once after the final owner drops.
6. Inspection Sessions and future Queries retain no execution owner. Repeated
   or concurrent scans require their own prior execution admission.

## Excluded proof and source policy

The first proof owns complete immutable finite files: at most 64 artifacts and
8 MiB aggregate captured bytes; at most 64 file executions and 256 retained
batches per file. Each execution prepays 96 MiB in its actual pool; the physical
helper retains its existing 64 MiB joint ceiling and 16,384-row profile. These
are proof ceilings, not the production data-file profile or process RSS.

The initial adapter admits Boolean/Int32/Int64/Utf8/Binary physical scalars,
exact file-ID dictionaries and physical RowNumber. Missing nullable columns
need an explicit per-file evolution rule. Unsupported casts, views, nested
mapping and broader types refuse. Existing borrowed-helper supported types
and codecs remain unchanged. Trusted metadata replay and DV conversion in
fixtures establish routing/correctness, not their production resource admission.

Extend the cumulative exact deltalake-core 1.1.2 archive-to-current patch only
in its independent checks workspace. Preserve every published file, original
manifests/license, unpatched kernel/engine and the pinned engine cohort. Its
lock adds only 26 exact packages already identified by the application lock,
with three enumerated feature-edge expansions; verify both graphs independently.
Root application Cargo.toml/Cargo.lock, Rust floor, wire, plugin capabilities,
default selection and native permissions remain unchanged. Shared helper/SDK
code is real application workspace code and requires its regression gates.

## Consequences and alternatives

The small owned proof establishes a reusable ownership contract without
admitting a stock async/push decoder, copying table semantics or creating a
second executor. Conservative whole-Query retention simplifies the finite
proof; it is not per-unit reclamation for large files.

Range acquisition, a useful independently selected data-file profile, broader
types/codecs, the complete bounded metadata engine, exact DV/Roaring/mask
preflight, descriptor/witness closure, whole-Query producer drain and native
Preview/SQL remain required. Application core adoption must separately decide
its Rust 1.95 floor and exact root source selection. P4 and the overall
Delta/Iceberg migration remain incomplete.

## Acceptance and revisit

Require constructor/allocator overlap tests, exact/one-smaller reservation
failure, retained arrays after stream/drain, global positions across Row
Groups, real DV rows, filter-before-limit, role/mapping/evolution refusals,
no fallback, different execution contexts, fresh readers and final account
release. Preserve borrowed-helper, SDK and P4a regressions. Run source/cohort,
locked tests, strict Clippy and format gates; verify affected existing native
callers separately. Native Delta row acceptance is not supplied by this proof.

Record exact source revisions and results in the P4b proof and migration ledger.
Decoder/profile/source/ownership widening or application adoption requires
fresh acceptance and, where it changes policy, a new decision.
