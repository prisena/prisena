# Held Delta Add range-reader mechanism

Status: test-support candidate. Source `40d080dc`, rebased over merged #732
main `41c7ac40`, passes its 40 native-crate units; its first Host run records
3 passes/1 failure. The bounded-consumption repair at `345c8cc8` passes all
four actual Host cases and selected all-target strict Clippy. At `421c69ff`,
workspace tests and full all-target strict Clippy pass; independent Standards
and Spec reviews have zero findings. The PR records final status-only
verification/publication separately.
The original base is merged #730 main `4b01f4ba58137103c069570cee36f23b8c90bd0e`.

The native logical fixture declares one small child module, `range_reader.rs`.
It accepts only the original opaque strict Open owner. `range_scope` checks the
actual callback account's Job/group/epoch, original planning owner against the
central TaskContext resources, and real Required verification of the same input.
It retains that callback's current Job context, not the old Open context. This
is an explicit fixture interface; a public account/shape check alone does not
prove arbitrary independently supplied Job/context values are paired.

Private `HeldRangeSource` and `Control` types stay behind the opaque prepared and
batch interfaces. Preparation uses original P even during execution. The actual
funded-table factory supplies W; `QueryTableReads::execution` checks the exact
original P before data access. Its control reserves reader/decoder storage from
that W, while the shared helper routes framing/footer to Metadata/P and chunks
to Data/W. The callback returns the original SDK Bytes and its lease without
copying or keeping a returned alias. The helper's assembled complete-column
buffer is a separate, simultaneously paid allocation.

`HeldRangeBatch` moves the helper batch, unchanged file-global physical row
position and exact original `RangeBatchLease`. Its fields drop payload before
lease. A borrower cloning an Arrow array/schema/buffer must retain the whole
owner until that alias is gone; there is no automatic lease attachment to stock
Arrow clones. Scope/prepared source contains no output registry back-reference.

The real Host tests use a deterministic 16,384-value Int64, two-Row-Group, Plain,
uncompressed Parquet member generated before strict Open. Metadata Host File
references stay live for source work. The same actual local Job/task creates P,
executes the SDK source (which mints W), drains producers and performs final
Required verification. A bounded pending ring retains each complete original
owner across SDK queue/prefetch and receiver handoff. The consumer checks the
received Arrow Arc identity, physical position and values, then drops each
batch before its owner. Only the last observed batch/alias remains for separate
last-lease refund, actual account zero and last opaque Session FD release while
the Worker remains live. Negative Jobs exercise
real in-place source mutation, current Host cancellation after the first genuine
checked column/batch exists on W, and early consumer Drop with producer drain.
Only the whole-file positive asserts checked EOF; consumer Drop is not EOF, and
a canceled Job must refuse a successful final source fence. Callback probes
cover exact 64 KiB, one-over/reversed/outside and scratch exact/one-less, plus
unknown Add and planning-only reader refusals. A second independently admitted P
on the same actual Task is rejected when paired with the original factory W;
the positive reader also asserts real checked EOF and multi-request chunks. A direct Metadata callback probe
is fixture instrumentation, not permission to relabel production payload I/O.

The 1-MiB bridge and 4-MiB test setup subdivisions, 32-MiB P and 64-MiB W are
explicit finite trusted mechanism payments. They are not source-derived complete
constructor/physical budgets. New bridge/control/backend Layout and the joined
artifact cohort still need qualification. Existing checked helper ceilings,
source authority, final source fences and production None/metadata-only remain.
No official Delta provider execution, native rows, Some or complete P/W is
admitted by this mechanism.

## Verification record

- Narrow rustfmt completed on the four Rust paths.
- At clean `40d080dc`/source inventory `966aa148…`, the warm `native-01`
  command passes 40/0/0 in 30.180 s, including both new boundary/Shared-identity
  units. Its result SHA256 is
  `c5133944ed61998fd595f8ba17720d6b35ae8536e97738b81382ea27bf0e683c`.
- At that same source, `host-01` executes all four actual Host cases in 36.299 s:
  source mutation, active cancellation and controlled consumer Drop pass; the
  complete positive is RED with `Limit("joint-working-bytes")`. Its result
  SHA256 is `ce4e81f9dd686d48b2a26f2dfe93d5237d56c356ff1979e2d261c31cb72d6fb2`.
  Source, input and ten preserved-pair guards pass; the first RED logs/result
  and executable (547,436,328 bytes, SHA256
  `a5f4df863de66fb0fd7a6a80d3e9c82b9d5d896fda0ccc79e3a795a834d5fe0a`)
  are preserved under `/tmp/prisena-delta-held-range-main730/host-01/`.
- At clean `345c8cc8`/source inventory `7535ff2b…`, `host-02` passes
  all four actual Host cases (4/0/0, 10.087 s). Its result SHA256 is
  `2190b080bc7a9c5589f14b522ce958df5371892e26564e594b30f6448818b21d`. At the same source, selected all-target
  strict Clippy passes in 18.145 s with result SHA256
  `af1b2ec7394961cef0298136c237a8c05405eb19a64a1fba2a07b31f30582b36`. Source, inputs and preserved-pair
  guards pass. No target/profile/flag or shared-cache override was introduced;
  these unit/Host results are not native GUI acceptance.
- At `421c69ff`/source inventory `7b8055ba…`, full workspace tests pass
  1,585/0/24 existing ignored in 191.331 s. Initial workspace strict Clippy is
  stopped by the 8-GiB disk guard, not a semantic failure; that log remains.
  After only idle ignored incremental cache is reclaimed (5,060 files,
  2,548,562,213 apparent bytes), the same-source strict rerun passes in
  48.466 s with 802 compiler-artifact events and result SHA256
  `cb00b963d9e24913d3f27410dda41ba9d1ac2a8114a1c4cad02bd7db794ffa29`.
  Cleanup excludes the protected metadata inode alias and preserves all 680
  protected original/archive file identities. The rerun independently verifies
  all 266 archived hashes, inputs, ten native pairs and fixed source.
- Workspace rustfmt, the full PR diff, generated registration and plugin-import
  boundaries pass at the same fixed source. Independent Standards at `345c8cc8`
  and Spec at `421c69ff` report zero findings; all executable/manifest paths are
  byte-equal to the repaired actual Host source. Final status-only documentation
  is checked separately. No production declaration, wire/bridge behavior or UI
  changes; a new GUI acceptance is not claimed by this test-support mechanism.
- The pull-request record owns final exact-head review/publication.

Independent draft review found the original20,000-row fixture exceeded the
helper's16,384-row ceiling before physical work. The fixture is corrected to
two8,192-row groups, with generated Parquet metadata asserting both complete
PLAIN chunks still exceed64 KiB. This is a source correction, not an executed
positive; helper limits remain unchanged.

The same independent draft review found that boxing the original SDK checkpoint
error and unwrapping the helper result could turn a normal consumer Drop into a
panic/fault. The bridge now carries that typed `DataFusionError` unchanged through
both helper interruption variants and moves it back at the real iterator
boundary. The SDK still classifies only its two exact original Shared Arc
identities; no message or arbitrary error is treated as cooperative. Other
physical/source errors retain their original cause and bridge payment.

The consumer-Drop test arms a narrow observation hook after a real first batch,
waits inside the next genuine `PhysicalControl::checkpoint`, then drops the
consumer and resumes that checkpoint. It requires the original Shared return and
a successful real final fence, and retains an extra alias of that original
already-funded SDK error until after the last batch lease drops. Original W/P
must remain reserved until the error alias drops. The `40d080dc` actual consumer-
Drop case passes this interleaving; it does not qualify a budget or Rows.

The first actual complete positive exposed a separate test-retention defect.
`Cursor::next_batch` pays a full scan-plus-group Arrow envelope per outstanding
output and `admit_retention` includes all live output leases in the existing
64-MiB joint fence. Collecting every RecordBatch and every covering owner made
those legitimate charges accumulate until refusal; the three early-stop cases
did not exercise that accumulation. No helper ceiling, file row count, batch
size or P/W allowance is raised by the repair.

The consumer now processes each received batch and releases its exact owner
before receiving the next. The fixed three-entry pending ring covers a batch
already received but not yet claimed, the one-slot SDK queue and a producer
waiting for capacity. Queued/prefetched naked aliases keep their original owners
in that ring; nothing is dropped merely because it was sent. Only the final
observed alias/owner survives through EOF/producer drain/final source fence.
The repaired tests assert 16,384 values and all 64 batches, real physical EOF,
empty pending storage after drain, and original last-alias/error payment. They
record the actual pending peak. The writer uses the supported
`set_max_row_group_row_count(Some(8_192))` API. All four repaired Host cases
pass at `345c8cc8`; this qualifies the finite mechanism tests, not full budgets
or production row admission.
