# Finite mixed Iceberg deletes: source composition (uncompiled)

This source checkpoint is based on clean fbf5d2b85cfedd63c91c420bde72418de00cbfe1,
including the prior finite EQ, position, raw-Deflate and Delta-tail changes. It
is source preparation for the same integration, not a new native acceptance,
Rows grant, complete P6 or a production constructor bill. All added Rust tests
remain UNRUN. The original packets and their evidence are preserved unchanged.

The official DeleteFileIndex continues to select EQ deletes with sequence
strictly greater than the data sequence and position deletes at greater-than-or-
equal sequence. Its code is unchanged. It emits EQ before position files even
when manifest-list order is reversed. The paid loader consumes that actual Task
slice in order. The data pipeline continues to apply original physical ordinals
to position filtering, then the original EQ Arrow predicate, then the original
transform/projection. It never advances ordinals by an already filtered count.

The finite native profile now composes the two V2 Parquet families in the same
Task. An EQ-bearing Task has at most16 total selected delete files, of which at
most16 can be EQ; each EQ file retains its at-most16 ACTUAL decoded row/batch
limit. Flat nullable Boolean/Int/Long/String keys, at most16 fields, NoPredicate,
empty partitions, no name mapping/default/type evolution remain the same.
Position-only admission and stock callers with no checked EQ control retain
their previous route. Other key families, partitions/evolution, DV/Puffin and
ordinary Rows activation remain pending; this is no scope reduction of P6.

## Actual source and prior payments

The existing position-loading block is moved, without replacing its parser or
index operations, to a private async helper in the already allowlisted loader.
Both old position-only loading and the new mixed loop call it. Mixed loading
constructs exactly ONE task-local DeleteFilter, already charged by before_task;
it does not call the whole old loader from the position branch or create a
second state. It creates no new list, key map, cache, executor or source grant.
EQ compilation slot count includes EQ files only. Original parser/processor/
visitor/transform algorithms and DeleteFileIndex remain byte-identical.

Each position member still goes through read_task_with_schema, actual original-P
stream Layout, before_position_batch_with_schema, original parser, before_positions
and typed checked-index merge. Those original W/P fees, receipts, raw schema and
first-error ownership remain mandatory and unchanged. Each EQ member separately
keeps before_file, before_parse, actual stream Layouts, original evolution/parser,
carrier and before_compile. No position fee is subtracted from an EQ fee. The
additional async helper's enclosing future Layout is reflected by the existing
actual before_stream mechanism; it does not allocate an unmeasured task.

before_batch reserves the EQ program fee from the ORIGINAL physical input before
position filtering. The position kernel preserves width/types and can only
remove rows and UTF-8 values; each bitmap length, filter copy size and vector
count in the later EQ stage is bounded by that raw geometry. Constant empty/None
filter branches and buffer controls remain explicitly in the existing kernel
family. This is dominance within that SAME EQ-stage family, not spare money from
position parsing/filtering or another component. The separately paid position
filter and its buffer forwarding still run unchanged on its actual input.

Existing ownership edges remain: new Task receipt -> EQ compilation -> OLD Task
receipt; original position indexes and returned buffers -> their prior position
receipts; per-batch receipts -> original raw input and new Task receipt. Private
ReaderOwner contains a Weak Task and no control/reader back-edge. A failure stops
the actual inline loop at the first cause. Position and EQ original typed causes,
schema P and W are retained through the existing owning shells; dropped unused
programs/refused prefixes release only after their own last alias. Source fence,
last raw/error alias and actual Job account-zero remain separate gates.

## Written tests, not execution evidence

One native borrowed test checks both Task orders, the unchanged single-state/key-
union task fee, allocation-free admission, total16 acceptance/17 refusal. One
independent public checked-reader fixture test calls the ORIGINAL parsers and
filters in both supplied Task orders, checks the open order, repeated Task-local
loads and wide physical positions. It uses explicitly caller-owned predecoded
fixtures, not native source/P/W or actual official planner reverse-order proof.
All old assertions and original parser/processors/test suffixes are preserved.

Two actual Host test families generate real Parquet/OCF bytes in the parent and
run cold bounded children. Seven success fixtures cover both manifest orders,
data4/5 and7 versus deletes5/7, same-file mixed deletes, duplicate/null EQ keys,
empty EQ/position/both, an entire zero-survivor old Task, two physical Row Groups,
repeated key-free SELECT/COUNT(*)/COUNT(id), residual WHERE and result windows.
An independent Option-tuple/set plus (file,physical-row) oracle yields7,10,7,10,
10,13,16 actual IDs, independent of manifest counts/native predicates/results.
The later data7 Task has no applicable EQ file, proving no old Task program leaks.
The existing private actual raw-buffer probe retains a buffer past final source
fence and checks last-Drop W release, Reader Weak, actual account retirement/FD0.

Six further Host Jobs alternate actual negative-position, wrong-physical-EQ-ID,
both-malformed and valid recovery on the SAME Host. They inspect original typed
cause address/kind/raw schema and retain two actual error aliases through source
refusal and iterator drain; last alias releases W/schema/Reader. With both bad,
the original planner's first EQ cause must win. Each failure has a succeeding
valid real mixed read, FD/account0 and admission recovery. These are written
checks only: compiler/lint, source/artifact/backend/requested-Layout qualification,
old regressions, actual new tests and native integration remain required.
