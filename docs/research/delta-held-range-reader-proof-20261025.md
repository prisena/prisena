# Held Delta Add range-reader mechanism

Status: implemented test-support candidate; Rust execution and independent review
are not yet recorded. Base: merged #730 main `4b01f4ba58137103c069570cee36f23b8c90bd0e`.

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

The real Host tests use a deterministic 20,000-value Int64, two-Row-Group, Plain,
uncompressed Parquet member generated before strict Open. Metadata Host File
references stay live for source work. The same actual local Job/task creates P,
executes the SDK source (which mints W), drains producers and performs final
Required verification. Tests retain complete batch owners through collected
aliases, then separately observe last-lease refund, actual account zero and last
opaque Session FD release while the Worker remains live. Negative Jobs exercise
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
- Rust compilation/tests/strict and broader application gates await the global
  compiler/resource queue. This dedicated worktree initially has no target;
  no target/profile/flag or shared-cache override was introduced.
- The pull-request record owns final exact-head review/publication.
