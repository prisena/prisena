# Original local unwind payment — 2026-10-25

Scoped verification recorded: runtime/Host/parent/selected strict, all ten
application gates, Bun regression and a fresh build/paired/native compatibility
run passed on their recorded sources. Final fixed-head review, documentation/
source projection and publication are recorded in [#728](https://github.com/prisena/prisena/pull/728).
Production profiles remain None; Delta remains Open+MetadataPreview.

## Mechanism and limits

Base: merged #727 `7661f65a77121d9758b6618f4fba2b93dd7212f4`.
Records: `/tmp/prisena-local-unwind-main727`. The actual WIP inventory below,
not base HEAD, identifies executed source:
`382fa72a20d173c9c6f170bd763f3d23dbd4b1b52f9bae0910f1d22d91aac14d`.
The [plugin contract](../PLUGINS.md#optional-local-liveread-resource-accounts)
and [architecture](../ARCHITECTURE.md) own the lifecycle interface.

A launched local Job's actual blocking outcome owns the bounded single-owner
slot. `retain_unwind_payment` accepts the same already-funded original Arc
before fallible work; it creates no allowance or alternate pool. Handles hold
Weak slot references, and the slot holds a Weak Account reference. The original
payment may retain its pool/handle without creating a strong ownership cycle.
Do not install Scope/control/Job or any owner with a slot back-reference.

The original `Any` panic Box is retained unchanged, destroyed before slot close
and original-payment release. Owner release occurs outside slot/account/runtime-
state locks. Discarded or detached outputs drop contained outcomes first too.
Duplicate install returns Capacity while preserving the first owner; late/closed
install returns Invariant and fences the epoch. Existing join/drain/zero-seal
ordering and non-local Tokio panic handling remain.

Ordinary result/failure moves out of the outcome close the slot immediately.
Any escaped ordinary result/error/schema/buffer alias must therefore retain its
own original payment. This is not automatic result funding or an arbitrary
panic-destructor guarantee. New slot/control/handle/backend Layout is not yet
qualified for native P/W admission. The lifecycle probes choose no production
budget and do not close the complete quote or any logical Required family.

## Actual original-task and source probes

The explicit new test-support entry reuses #727's real strict-Open held Session
and genuine reconciled NoDV/NoStats provider. Original actual-task P=128 MiB and
C=96 MiB precede installation of the exact FixturePayment Arc, which occurs
before QueryTableReads or typed copies. Wrong Job/group/epoch identities refuse
before C/installation without faulting or changing the original P. Old fixture
calls keep their uninstalled behavior; no SDK/source gate or production profile
is weakened. These finite numeric allowances remain trusted mechanism fixtures.

Five actual submitted Host Jobs cover naked genuine-schema panic, legal detached
empty Rows frame success, ordinary failure, Host cancellation and success followed
by late installation. The panic payload's nonpanicking Drop records original
payment alive before/after schema Drop and the original prepaid pool still live.
Other callbacks drop their raw schema alias before returning detached bytes or
failure. Terminal observations require schema/payment Weak dead, original task/
pool dead and zero account bytes/registrations without fault. Duplicate install
releases its rejected owner and preserves original payment. The isolated late
case subsequently requires an invariant fault/epoch fence without resurrecting
credit. No data rows or physical provider scan are executed.

Source retention is independent: the genuine metadata File stays live during
positive construction. The data FD still exists after payment cleanup because
an external opaque covered owner remains; real File release and last opaque Drop
then retire it while the Worker remains live. Pool/account zero is not FD zero.
Producer stop/drain/final Required verification remain caller obligations.

Open/LiveRead explicitly have execution_timeout=None. The third runtime unit
instead gates a real Tokio blocking callback, observes timeout, drops its actual
JoinHandle and releases the callback; original payload Drop still precedes
payment refund in the abandoned output. It waits for complete zero usage after
both shrink and unregister. This is framework evidence, not a configurable
LiveRead timeout or a synthetic new Host policy.

## Recorded verification

All following completed records use tested Rust 1.98.1, locked/offline ordinary
profiles and the same WIP source above. Actual command arguments and raw-log
hashes live in their RESULTS files. The selected Host/parent/strict cohort is
parquet/orc/avro/delta/iceberg plus query/generate/query-test-controls.

| Record | Actual result |
| --- | --- |
| runtime-02 | 3 passed, 0 failed/ignored; 5.042 s |
| host-outcomes-01 | 3 passed, 0 failed/ignored; five submitted Jobs; 26.219 s |
| parent-01 | 36 passed, 0 failed/ignored; 2.046 s |
| strict-01 | selected all-targets warnings-denied Clippy pass; 22.174 s |
| standard-01 | workspace 1,572/0/24 existing ignored, 179.086 s; workspace strict pass, 35.246 s; only first two commands |
| standard-02/03 matrix attempts | 8 GiB disk-guard interruptions, exit -2; 390.329/98.565 s; not passes |
| standard-04 remaining eight gates | all pass: Worker matrix/strict 330.945 s, Host 2.023 s, registration 1.016 s, wire 2.018 s, imports 2.017 s, frontend selection 34.227 s, format 2.015 s, diff 1.015 s |
| Bun at clean 122ef | 2,398 passed/0 failed; 37,544 expectations, 208 files; 43.3 s |
| Fresh clean 122ef build | ordinary debug Host/release Worker, 238.413 s; exit 0 |
| paired-01 | actual confined Parquet 7/Delta 1/Iceberg 2, separate in-process conformance 1; zero failed/ignored |
| Native compatibility | bounded existing-caller/metadata/Parquet Generate, retained Runs, Worker FD cleanup and normal Quit below |

Every completed command preserves source/head/status, all 17 prior native inputs,
eight preserved pairs and the named 219th mechanism binary. Combined standard
success uses standard-01's first two commands and standard-04's final eight at
the same source, not one uninterrupted run. The two incomplete matrix attempts
remain non-passes. With compilers stopped, cleanup removed only 273 idle other-
crate incremental directories (40,113 files), preserving source/locks, prior
219 named artifacts, four RED executables, eight pairs, libraries/fingerprints,
build flags/profiles and target. No failed assertion was reported by the
completed summaries before those disk stops; incomplete work is not success.

The actual Runtime (19,811,488 bytes; SHA256
`7c1889c023e9a2e41f1ef27a587a3a93a9f1f70bf4f8d149736da10f62c04045`)
and Worker (551,429,048 bytes; SHA256
`b3bbcbedcf36e73c21c0e3fd136f72deef326736750e01eb56020e5e352ab6ac`)
mechanism test executables are separately preserved, bringing named proofs to
221. Original executable mtimes precede execution-log end. These are the actual
unit/Host test artifacts, not a new native app or allocator Layout qualification.
Prior runtime/Host passes retain their earlier identities. The initial build-
head projection binds the executed 382fa72a inventory to clean
`122ef839c481aaa9cc7c1f76a5e13d15a9b816a7`, changing only the six owning Markdown
files while all other modes/links/bytes remain equal. Fresh build and native
results below retain that exact clean source identity; a later documentation-
only closeout does not relabel execution as occurring on its new commit.

## Fresh scoped native compatibility at 122ef

The ordinary five-format selection also enables Query, Parquet Generate and
Query test controls. Build uses pinned 1.98.1 without profile/flag changes.
The actual Host is 101,525,608 bytes, SHA256
`e1bb30a662dd866906be0f28abd338872bbb2eb7e4491557f50e23254d5e231b`;
the bundled release Worker is 169,840,576 bytes, SHA256
`4594ac58909194cdd056590a0ff29f024c312ca18b74c6603686d188669bfbf5`.
Paired filters bind that bundled Worker; conformance 1 is separately in-process.
The immutable build-time record still says GUI had not run at build time; later
facts supply the subsequent acceptance without rewriting that historical snapshot.

- Avro Preview labels 0–2/3 with 15 columns; Run 1 COUNT/SUM returns 3/6.
  ORC Preview IDs 1–4 and Run 2 return 4/10. Both Plans have four phases and
  actually opened Profiles show 214 observations on six operators. DELETE fails
  with generic queryPlanningFailed(sql), followed by normal recovery. ORC real
  append-NUL mutation refuses sourceChanged; exact byte/inode restore with new
  mtime leaves the old Session stale, and Open Latest creates a new revision
  that recovers 4/10. Held Query cancellation recovers with SELECT 7; this is a
  framework hold, not a CPU-operator cancellation bound. An ORC selection once
  used the Parquet entry and was correctly refused; the mistaken tab was closed,
  and the proper ORC entry succeeds. This is an operator routing deviation.
- Parquet labels Preview 0–49/6,000 with 13 retained data columns plus auxiliary
  Row Group; it does not show every labelled row simultaneously. Run 10 COUNT
  returns 6,000, Plan has four phases and the actually on Profile shows 255
  observations on six operators. Delta displays version 9/base 8/actions 8 and two
  active files/two members. Sidecar Bytes labels 16 KiB loaded of 27,102 bytes;
  its 672 visible AX byte cells [0,672) match original bytes and start 50415231.
  Iceberg explicitly selects 00003.controls, preserves Snapshot 9007199254740993,
  and labels original UTF-8[0,8192)/hex[8192,16384). UTF-8 is a visible text
  sample; the 256 hex-prefix bytes [8192,8448) match source. No full-window or
  whole-file comparison is claimed.
- Parquet Generate publishes nation 25; its readback COUNT/SUM is 25/300. A separate
  Preparing attempt is canceled without publication. Another attempt reaches
  Generating and completes 6,001,215 rows before any Cancel; it is a normal success,
  not cancellation evidence. A third attempt is actually canceled while Generating
  at 614,400 processed rows: Canceled, no published output. Run 12 subsequently
  recovers 25/300 on the same Worker. Final guards retain the two legitimate
  completed outputs, both absent canceled destinations and no hidden staging.
- Seven Files close individually with Runs retained; actual retained Run 1/2/10
  Results/Plan/Profile are revisited (214/214/255 observations, six operators).
  All 12 Runs and four generation tabs then close. The same five live Workers
  have source FD0 (Worker vectors 1/2/2/4/2→1/2/2/0/0→all0); Host 56351 retains
  one DIR for the generation parent until Quit, with no source REG descriptor.
  This does not assert Host pre-Quit FD0 or native Job account-zero. Normal Cmd-Q
  first leaves an immediate transitional running inventory; the settled source-
  process inventory is empty, the settled app inventory contains no running
  Prisena, and all six recorded old PIDs are absent. The ninth
  complete native pair is preserved beside eight historical pairs.

Final guards verify unchanged source/head/status, selection, all 17 exact-restored
inputs, eight old pairs, original named mechanism and current pair. Independent
streaming material verification covers 221 named proofs, four RED executables,
eight old pairs, 17 inputs, current/preserved ninth pair and 7,495 listed source
paths' bytes/modes. All eight native-plan items are complete within these bounds;
this is no fixed-head merge approval. Bun runs on
clean122ef with unchanged source/status. These are existing-caller observations,
not native opt-in escrow installer invocation or new Some acceptance. No new
appearance/minimum-window, RSS, local-Host execution-timeout or complete-budget
acceptance is claimed.

Final record SHA256 bindings currently available:

- `runtime-02/RESULTS.json`: `65ea51d4d06cb3d1e4ddce613271c8035dc239f50215c9a46267371a4d3a8b66`.
- `host-outcomes-01/RESULTS.json`: `3875168ab81a8259d164f4028bd2dbc814ce4b2b34fb2558be03560d7202b18a`.
- `parent-01/RESULTS.json`: `60be7ca210c1675147cc61ac65f16c84e5ea9fbd438479ef2633fb6f2da80dda`.
- `strict-01/RESULTS.json`: `7201b737179af65be614067017b6e7043644d8edaac15887cf16eb0a6a71540b`.
- `standard-01/RESULTS.json`: `ae7de183fe7019a7610fe3e26d0f081295acb73acbb07cdaacdf3da5de0d4e89`.
- `standard-COMBINED-RESULTS.json`: `c196c509600ed7621fbaca64c935e78cc0100dcfb07735cd7c8892dc7c919ebe`.
- `preserved-current-mechanism-executables.json`: `cc5ea782cd4bcdb3fbfa796cc315e87625f08b6e3550cc17ec9fc61441b4eca1`.
- `idle-other-incremental-cleanup.json`: `7d0a6357f0e9454e0d2e34886882e39d011b9549f1a950634f6bba89facd7688`.

- `initial-build-head-source-projection.json`: `1c97c1653a28a88177b5d25a4d178c117d17b83aa1b2a62cadb34baac0d904e2`.
- `bun-tests-122ef.json`: `68a8baec7af50e2372ffd85116bac2635a76401377b4e7fff686561d6e8b0743`.
- `native/build.json`: `ee91bbdc5b7242c7607bf1ebf1ea24d0736b2a7e88ff23aac5b478a63f70ebd5`.
- `paired-01/RESULTS.json`: `0a695307d885c83343f48f9696caa45ebbd3e377f8f0f13c3a28832830942bd4`.
- `native/final-guards.json`: `58598adb71d8439cce4cfa6ad146f0158fdb2dc29eee0bce97d3eb316e480a55`.
- `preserved-122ef-pair.json`: `5025a533d763ad6977987ff1e13dff2a6a32585d5978febdc75bffb8ff475ddb`.

- `final-native-facts.md`: `d899b8b8a89e7e0cc1b99a90d34f81285806c0f19423e5692d5a0b6433f76354`.
- `final-native-facts.json`: `89438311d8767d54453f6dabf4b0eedc129d117430f92ba18ded3a8cb746fbbd`.
- `independent-native-material-verification.json`: `ad0176fb20d8d325245384bff05b47c5e1590333e0de4ecccc7d25cf0bec8083`.

The new control/handle/backend requested-Layout/source-artifact qualification
remains open independently of this scoped native compatibility. All production hooks
remain None, logical Required and complete Err remain, and complete P/W, Some,
physical rows and the wider local read-only migration remain unfinished. Native
compatibility exercises existing callers; it does not prove invocation of the
new opt-in payment installer or close those budgets.
