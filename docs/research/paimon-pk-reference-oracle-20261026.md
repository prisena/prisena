# Paimon PK reference oracle — 2026-10-26

This is the first P5 oracle prerequisite, prepared on
`codex/paimon-p5-pk-oracle` from `c65417161e23f15f414cdfe0a0ad28ba0badf51d`
for a dependency PR above the append prerequisite [#768](https://github.com/prisena/prisena/pull/768).
It changes reference tooling, golden JSON and documentation only. No INT8
helper, dependency/lock, ABI, plugin declaration, Query capability or native
implementation changes. No Cargo, target build or native workflow was run.
The [Paimon plan](../PAIMON_PLUGIN_PLAN.md) retains P5's required MOR, DV,
sequence/row-kind/delete, partition and admitted-evolution target; P5/P6 remain
incomplete.

## Implemented observer and actual replay

The [Python runner](../../scripts/paimon-pk-oracle.py) compiles the new
[Java observer](../../spikes/paimon-reintroduction/java-writer/src/main/java/org/prisena/spike/PaimonPkOracleObserver.java)
only into a fresh `/tmp` directory with JDK17 and the existing pinned nine JARs.
It uses no Maven, Cargo, downloads or table writer. Its output is bounded and
exclusive; input reference reads reject links, hardlinks, unknown members and
changed hashes. This tool is a finite reference replay, not the application's
source-admission or complete allocation boundary.

The [new corpus](../../test-data/paimon-pk-oracle-v1/README.md) preserves the raw
actual JSON report and source/runtime provenance. It records:

- Eight existing official PK Parquets,14 physical rows, actual footer field
  IDs/order/types/nullability and official group materialization of all values.
- Two real Bitmap32 DV bodies. Associations are read again through official
  selected Snapshot/index-manifest APIs, then official `DeletionVector.read`
  decodes the original body. The old METADATA_ORACLE summary is not an input.
- Thirty-two actual official SortMergeReader/Deduplicate runs: eight literal
  two-reader inputs × two sort engines × both reader orders. Input keys,
  sequence, row kind, values and level are recorded beside algorithm/options
  and observed output, including unstable unequal-add ties.

The original77 table files /88,880 bytes remain unchanged. Reading all eight
inventory-listed PK files includes historical inactive data and is explicitly
trusted fixture exploration; this does not prescribe a production directory
scan or active-file selection. The new corpus contains no copied Parquet or DV
file and generates no new table bytes.

The first observer-source run at
`/private/tmp/prisena-paimon-pk-oracle-m7o7u1m8` produced the frozen golden. Fresh
replays at `/private/tmp/prisena-paimon-pk-oracle-zknjwirg` and
`/private/tmp/prisena-paimon-pk-oracle-zjai67ea` matched it byte-for-byte. Each
run reverified48 exact upstream source blobs, all nine runtime JARs and14
loaded API resource hashes against actual bundle ZIP entries. The third replay
also proves removal of invalid ambient Java agent/options/classpath settings.
These three observations used the earlier runner. Independent review exposed
its inherited `JDK_JAVAC_OPTIONS`; the actual RED remains at
`/private/tmp/prisena-p5-review-javac-env-14we09px/run`. The minimal fix adds that
variable to the environment filter. A fresh fixed-runner replay at
`/private/tmp/prisena-p5-javac-env-fix-lg16040o/run` poisons all five Java compiler/
runtime/classpath variables simultaneously and matches the unchanged golden.
That historical compiler-environment runner SHA is
`82ed011a6a9b8cb95426ca0315f704fb2f619c35f51ecb62d53a88ed3da49bc2`;
equal source fences and the fresh verification bind this source independently
of the earlier runner hash. It is not used to qualify the subsequent input fix.
The final-member `O_RDONLY` open could block on a FIFO before `fstat`; standards
review reproduced and terminated that2-second wait. The minimal input fix adds
`O_NONBLOCK` while retaining the ordinary-file check. The current runner SHA is
`0fb253c5415b56736cb9a54a9c6f6b4b3bc2d2678dc18e596239637e0c0606a8`.
Fresh `/private/tmp/prisena-p5-fifo-fix-3zisexo9/canonical` and `poisoned` runs
both match the unchanged golden and have equal before/after source fences;
the latter poisons all five Java compiler/runtime/classpath variables.
The actual JDK is Oracle17.0.12+8-LTS-286; all five compiled observer class
hashes are recorded, without claiming a source-to-published-JAR rebuild.

Fifteen refusal cases are preserved in
`/private/tmp/prisena-paimon-pk-oracle-safety-5zu4gw5v/verification.json` for the current runner:
file/parent links, hardlinks, input one-over, traversal, existing/repository
output, parent alias to the repository, unknown/changed/linked input members,
wrong runtime/source hashes, direct Java report replacement and FIFO preflight.
The FIFO case at `/private/tmp/prisena-p5-fifo-fix-3zisexo9/fifo-regression.json`
repeats32 direct refusals (maximum0.000172 seconds), plus two real CLI attempts
that exit1 in0.049/0.048 seconds under a2-second deadline. Parent FDs remain
exactly0/1/2, both child PIDs are reaped and absent, no fresh output is created
and existing report/sentinel hashes are preserved. Python byte-compilation writes only `/tmp`.
Protected application paths remain unchanged and no target directory exists in
this isolated worktree. Full commands, logs and SHA-256 identities are indexed
by [provenance](../../test-data/paimon-pk-oracle-v1/PROVENANCE.json).

## Source facts versus JAR observations

Source reference is official Java/spec commit
`3a5ffe7870697e2c2605e63413fb5ac5800aae7e`. The
[source manifest](../../test-data/paimon-pk-oracle-v1/source-identity.json)
retains48 immutable paths /420,130 bytes, each validated against the commit
tree's Git blob ID and SHA-256. Source acquisition used official GitHub Git
blob APIs; a full source archive was not used. These are reference identities,
not an application source pin or proof that the published bundle was rebuilt
from them. The actual bundle2.1.0 is independently pinned at SHA-256
`2ca87657bdb960ee8a8cba7392eba677911abff96a61633446600ea58a6bb03c`.

| Subject | Fixed source fact | Actual published-JAR observation here |
| --- | --- | --- |
| Physical keys | Trimmed PK fields get `_KEY_` names and original ID+1073741823; sequence/kind precede values | All eight schemas show `_KEY_id`1073741823, sequence2147483646, kind2147483645, id0, value1 |
| Hidden kind | `_VALUE_KIND` is TINYINT NOT NULL | Footer reports physical INT32, `INTEGER(8,true)`, REQUIRED; values include INSERT0 and DELETE3 |
| Row kinds | INSERT0/UPDATE_AFTER2 add; UPDATE_BEFORE1/DELETE3 retract | Physical file values cover0/3; synthetic official sorter inputs additionally cover1/2 |
| Deduplicate | Last sorted KV wins; configured ignore-delete skips retracts | All32 official component outputs are recorded with literal inputs |
| Effective sort | User sequence, internal sequence, then add-vs-retract; no level/filename tie-break in either comparator | User ordering overrides internal sequence; equal-sequence add beats retract |
| Equal add tie | Comparator equality does not establish a unique value winner | Different payload wins with different engine/reader order; explicit finite-profile Unsupported annotation |
| Bitmap32 body | Returned length excludes4-byte prefix and4-byte CRC | Original31/33-byte files prove full spans `offset+length+8`, with decoded positions and CRC |

Primary sources:
[key-field transformation](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/table/PrimaryKeyTableUtils.java#L48),
[physical field order](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/KeyValue.java#L135),
[reserved fields](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-api/src/main/java/org/apache/paimon/table/SpecialFields.java#L74),
[RowKind](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-api/src/main/java/org/apache/paimon/types/RowKind.java#L31),
[deduplicate](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/mergetree/compact/DeduplicateMergeFunction.java#L48),
[min-heap comparator](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/mergetree/compact/SortMergeReaderWithMinHeap.java#L55),
[loser-tree comparator](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/mergetree/compact/SortMergeReaderWithLoserTree.java#L54),
[Bitmap32 serialization](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/BitmapDeletionVector.java#L115),
[DV read](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/DeletionVector.java#L98),
[physical-position application](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/ApplyDeletionFileRecordIterator.java#L74).

`sourceSelections` bind the first DV body to Snapshot4 and the second to
Snapshots6/8, with actual index-manifest names, partition wire and bucket.
`declaredIndexRows=1` means one indexed data-file mask, not a logical table row
or two deleted rows. Both masks target
`data-a664373c-7ddc-4316-9b3b-10b960ce47bf-0.parquet`: physical ordinals1/2 are
old id2/id3. Frame1 deletes[1], frame2 deletes[1,2]. The report includes original
index/frame hex and actual unsigned stored/computed CRC32, preserving enough
evidence for later checked-body span tests. No generic DV-variant extent formula
or checked Roaring allocation promise is inferred from these two frames.

## Tie policy and remaining admission

For equal key/internal sequence and unequal add payloads, the actual result is:

| Engine | Reader order A,B | Reader order B,A |
| --- | --- | --- |
| MIN_HEAP | B | A |
| LOSER_TREE | A | B |

Every such case is annotated `UnsupportedAmbiguousEqualSequence`. That is an
explicit prospective finite-profile refusal, separate from the official engine
output. Neither a higher level nor a later filename is invented as precedence.
Other cases are `ReferenceOnlyNotApplicationAdmission`. The derived
`isAdd`-filtered payload list is labelled as a projection of the official
pre-drop component output; it is not an independent whole-table read or SQL
result. These synthetic single-row readers supplement, rather than replace,
new writer-level PK/sequence/schema/compaction oracles.

The current neutral checked scalar gate refuses the observed8-bit annotation.
That INT8 source/reader/allocator prerequisite is intentionally separate. Future
PK work still needs a new bounded merge with original P/W, post-merge filters,
held data/DV descriptor closure, true stored-span/CRC/cardinality/ordinal checks,
per-file schema-ID conversion, typed interruption, retained error/value leases
and final Required fences. Source facts about payload nullability or schema
casts are not qualified here. No locks, ABI or plugin/Query declarations change;
this oracle does not complete P4, P5, P6 or release acceptance.
