# Fixed Preview Limit source components — 2026-10-25

This finite source-component proof starts from merged #724 main
`b761d52ab4ca3cbb3630a7b16838f4b04c4e01f4`. Its five Rust source/harness files
and two inventory/patch metadata paths are tested in focused/core snapshot A:
`2a79336ad9d5341c74e38ef26081b3bef268c921ac380bedf8559a2aca07412b`.
Root workspace/strict also pass at A. The later single-function Worker test
repair is tested in snapshot B:
`dd379eb1f2c51e214275ba53cb9c5f8bdb226acea24da2a63cc89bf90c6c8f1f`.
The ten application gates combine two A commands and eight B commands; they
were not all rerun at one head. The clean native-build commit
`48d7ab11ffba908c3cef2eb585257a3a3babc7ed` is bound to B by the retained source
projection, with only five documentation files differing from the executed
snapshot. Its fresh paired/native compatibility is now recorded below;
the earlier commands keep their A/B source identities. Final-head independent
review and publication remain pending. Delta stays Open+MetadataPreview, every
production local profile remains None, and the broader Delta/Iceberg read-only
migration remains unfinished.

## First actual RED and source attribution

The initial five-file candidate compiles but focused-01 exits 101 in 68.465s:
6 passed/1 failed/0 ignored/82 filtered, 460 compiler-artifact events. Source and
six preserved-pair guards pass; no disk interruption occurs. The complete
498,795,480-byte first failing executable is preserved with SHA-256
`97155c5c128a4c2fcc239a99f2086ed5b32ed530ba010622fb81634d5daf0b46`.
Its exact-test rerun independently repeats left 4/right 2; the old binary and raw
logs are not overwritten or relabelled after the repair.

Offset 0's first 51-request trace contains two complete p0 FSC packets; offset 1's
68-request trace contains four and fails the fixed-two assertion. These initial
offset labels follow the unchanged [0, 1] loop order and independent pinned-source
attribution, not invented raw-log fields. Each packet includes complete owned
URL/path/dictionary/vector/statistics backing and its 424-byte, align-8 FSC Arc; the
repetition is not merely an unrelated same-Layout collision.

DataFusion 55.1 LimitPushdown first calls with_fetch and with_preserve_order(false),
both deep-cloning the source. Positive global skip then rewraps that result in
a GlobalLimit. The stock recursive function visits its newly rewritten
DataSource child and executes another pair; offset 0 returns a leaf and has no
second visit. Each pair creates two Execs/two fresh OnceLocks and one source
Properties Arc. Ancestor replacement/admit_rebuild happens afterwards and
cannot retroactively pay. Other GlobalLimit/Delta properties, statistics and
traversal requests remain outside this partial source component.

## Offset-aware repair and retained ownership

`preview_limit_source_components(self, offset: usize)` derives counts from that
fixed source branch; callers cannot select a smaller pass count. Results expose
FSC/Exec/OnceLock/Properties counts, cumulative bytes, `fsc_clone_bytes()` and a
plural properties-bytes field. Counts are [2, 2, 2, 1] at offset 0 and [4, 4, 4, 2] at
positive offset, using checked arithmetic. Complete window/fetch validation
still belongs to a future caller before quoting this one official inner,
positive-fetch, pinned-default-rule source family.

The genuine NoDV/NoStats flat source has fields/Adds 1..16, at most one nullable
String partition and one local store/group, with inner projection/filter None.
Numeric dimensions do not admit arbitrary FSCs or certify constructor/history.
`N+1` statistics width is an upper, not partitioned-schema equality. Direct
p0/p1 clone bags remain exact. Source offsets 0/1 each prepay their original q;
q−1 requests that same q and refuses before a source clone. The real default
Session planner now covers p0/p1 × offset 0/1. All original 96 MiB split accounting,
foreign-task refusal, original execution Arc and Frame/provider/context/Task/
plan/config/properties/Weak-before-refund assertions remain. Fixture allowance
is not a production budget; pool zero is additional accounting after payload Drop.

Sibling outer/inner controls are separate from planning OnceLocks and do not
purchase queue backing, file/path payloads, complete streams/W or encoding.
The narrow quote does not close ancestors/central constructors, escaping
errors, framer/results overlaps, source stop/fence/drain/runtime join/value-last-
Drop/Job account-zero, complete native P/W or Some/row admission.

## Actual focused and independent core checks

Focused-02 passes 7/0 failed/0 ignored/82 filtered in 21.129s, 460 events, with
source/six-pair guards equal and no disk stop. New offset/parts/q logs are outside
the armed allocator: offset 0 q=4156, offset 1 q=8312. The one-FSC upper bound of 1762 bytes includes a
209-byte path upper while this p0 fixture's actual path clone is 67 bytes; these
are named source upper bounds, not whole-rule allocation totals or native defaults.

| Actual core-01 gate | Result | Seconds | Compiler events |
| --- | --- | ---: | ---: |
| source inventory/archive | pass | 1.014 | 0 |
| cohort | pass | 1.005 | 0 |
| default tests | 43 passed/0 failed/0 ignored | 65.427 | 411 |
| checked-data tests | 89 passed/0 failed/0 ignored | 3.052 | 460 |
| default strict | pass | 22.139 | 417 |
| checked-data strict | pass | 22.156 | 474 |
| harness format | pass | 1.006 | 0 |
| inventory-derived 22-source format | pass | 1.015 | 0 |
| diff | pass | 1.014 | 0 |

These are actual +1.98.1 locked/offline single-job runs in the ordinary independent
target, not an actual 1.95 toolchain test or a copied cold-target result. Every
gate preserves source and six recorded pairs. Upstream/linker/future-compatibility
warnings remain in raw logs; strict success is not a global zero-warning claim.
The checked trace still reports public gate=false, kernel Scalar alignment 16,
Notify 32/Semaphore 40. Narrow complete public DataFusion ScalarValue Layouts do
not relax the different kernel Scalar <=8 global predicate.

## Worker test failures, repair and application checks

Standard-01's Worker matrix exits 101 after 633.931s. Its all-plugin unit is
141 passed/1 failed/22 existing ignored: the intentional fatal-account test
unwraps `WorkerEpochFailed` while submitting at line 812. The raw failure does
not identify which of its five modes was active. Its 475,101,560-byte executable
is preserved, SHA-256
`8c46992afe53b0c77eae3da73e3d5dfca4cf5b4f6c0b2ca58f3c7776aa455580`.
Ten exact reruns of that same binary pass; they do not replace the failed matrix.

Both independent diagnoses confirm the existing contract permits an intentional
account fault to fence the epoch before submission returns. Only that test
function now submits fallibly once: Ok retains the original ten-second polling
and ordinary-terminal prohibition; Err requires exact WorkerEpochFailed. Both
branches run the same original dead-connection/fault/leak/registration/overrun/
late-Drop tail, with constructor-count 1 and actual-handle-count 1 witnesses.
The shared helper, all five modes, parallelism and production behavior stay exact.

Worker-repair-01 then passes exact 1/0 failed/0 ignored/163 filtered in 7.061s
and full parallel 142/0 failed/22 existing ignored in 6.048s, each with 504
compiler events, at pre-lint source `9a857495443d1627afef8dbc8659ff47dba39ab2a6549f3089ebf10cb421fbe4`.
Standard-02 passes all 26 selection test runs but its combined matrix command
still exits 101 in 181.192s: strict rejects `session.into()` at line 1024 as an
identity String conversion. Removing only `.into()` preserves the same move.
Standard-03 reruns the full matrix, including strict, and all remaining gates
at B; it retains both earlier failures without relabelling either as success.

The actual A workspace Worker features are [default,lifecycle-test-adapter];
its retained dep-info excludes the changed cfg-test module. Independent core
checks have no Worker dependency. Final source projection changes only that
cfg-test file between A and B; all production/FSC, inventory and lock inputs
stay equal. Earlier focused/core/workspace/strict results keep their A binding;
this projection is not a rerun. The ten combined application checks are:

| Actual gate | Source | Result | Seconds |
| --- | --- | --- | ---: |
| workspace tests, 1,569 passed/24 existing ignored | A | pass | 293.822 |
| workspace strict | A | pass | 37.263 |
| full 26-selection Worker matrix and strict | B | pass | 131.761 |
| Host graph | B | pass | 2.017 |
| generated registration | B | pass | 1.016 |
| wire generation | B | pass | 21.137 |
| plugin imports | B | pass | 2.015 |
| frontend selection | B | pass | 33.231 |
| workspace format | B | pass | 2.017 |
| diff | B | pass | 1.014 |

The final matrix's last two units pass 142/0 failed/22 existing ignored and
143/0 failed/22 existing ignored. Every completed source/application command
preserves its source and six recorded pairs; no disk guard stops those commands.

## Source policy and scoped native compatibility

Only two existing ADDED core files change their checked inventory hashes;
4,036 published files/18,019,405 original archive bytes, 4,042 inventory entries
and 16 patched/6 added surface remain. The complete patch is regenerated from
immutable archive `dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c`.
Current inventory/patch hashes are
`9b1d882abf6717760448528eb75cdb14b3cee7461219fa916a20a7de8e112408` /
`d03e6cf3079a105500cf569e5c70a85e64d2bc8d5a540741bef3d4cf45fc33a2`.
Original manifests/licenses, all locks, verifiers/source policy, declarations,
capabilities and approved ADR bodies remain unchanged. Multipart/Remove-tail/
missing-part 213 lines remain exactly once, SHA-256
`2b5f37c14c754e47a74f1e3ce907f036522c052d4cab193c8698e6ced503f40c`;
full public Layout predicate remains byte-identical,
`144c6693b14acded9c2acb8ae61cd9c40fa093293761720fbcd2ca481c31bb41`.

Core is already selected by the #724 application graph. The clean 48d7 native
build passes in 363.168s with the ordinary debug-Host/release-Worker launcher,
pinned 1.98.1 and the five-format development selection. Its normal frontend
hook runs TypeScript/build-bundle checks; unchanged frontend Bun/marks and visual
interaction checks are not presented as rerun. The release log explicitly
compiles current core, Delta plugin and Worker; Host is also built. The resulting
Worker is byte-equal to #724's accepted Worker despite fresh compilation. This
is existing-caller compatibility, not evidence that the new quote executes or
that Delta rows/Some profiles are enabled.

| Binary in the source-bound 48d7 pair | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101,525,608 | `6c091502a304dc433353430fb47676330c253f4bdcd2d5937cc815bb4a1998c3` |
| Worker | 169,812,768 | `ee86368cb618784a87df3213f6e567968ec511df14e6568ab8f7ab403bb0e251` |

Three separate real confined Worker filters pass Parquet 7, Delta checkpoint 1
and Iceberg 2; separate in-process all-operation conformance passes 1, all zero
failed/ignored. The scoped GUI evidence is:

| Format | Actual observations in this run |
| --- | --- |
| Avro | Raw-key refusal at schema byte 1098 with zero source FDs, then recovery on the same Worker; Preview 3×15, Run 1 count/sum 3/6, Plan 4 phases, Profile 214 observations/6 operators. |
| ORC | Preview 1..4; Run 2 count/sum 4/10. Append NUL to the fresh 114-byte input: Run 3 returns sourceChanged(revision). Restore original bytes/hash with a new mtime, then OpenLatest revision rev·4639ecffe52fde02 and Run 4 recover 4/10. Historical pending_restore=true remains, with a separate restored record marked pending_restore=false. |
| Parquet | Preview label 0–49 of 6,000, with bounded virtualized visible rows; Run 5 COUNT 6,000, Plan 4, Profile 255/6. |
| Delta | Version 9/checkpoint base 8/actions 8/members 2. Two 16-byte sidecar slices at offsets 0 and 16,384 match original bytes; no whole-hex claim. |
| Iceberg | Raw-key refusal at JSON byte 1208 with zero source FDs, then explicit metadata/00003.controls.metadata.json recovery. Snapshot 9007199254740993 stays exact. Raw 0 labelled UTF-8 verifies 512 source bytes; Raw 8192 labelled hex verifies 512 hex characters/256 source bytes. These are visible prefixes. |

Six Files close individually while five Runs remain. Results, Plan 4 and
Profiles for retained Runs 1/2/5 are re-opened: results 3/6, 4/10 and 6,000,
Profiles 214/6, 214/6 and 255/6. No source File tab remains. With the same six
live processes, source descriptor counts progress as follows:

| Stage; order Host/Avro/ORC/Parquet/Delta/Iceberg | Source FDs |
| --- | --- |
| Before File closure | 0/1/2/1/4/2 |
| Files closed, five Runs retained | 0/1/2/1/0/0 |
| All five Runs closed | 0/0/0/0/0/0 |

Normal Cmd-Q uses no kill/relaunch. Immediate inventory truthfully still reports
running; the later check finds all six prior PIDs absent and settled inventory
apps=[]/noneRunning=true. Final fact review freezes 101 raw records, not 101 GUI
actions, and reports zero findings. Its scope is this current pair and existing
callers/table metadata; final-head code review/publication are separate and pending.

All 7,482 source content/link entries, 17 original inputs, six historical pairs
and the new pair match their recorded guards; all nine post-GUI guards pass,
including ORC restoration and normal process exit. A complete preserved 48d7
bundle records this pair separately for later work. Number-key refusals, DELETE,
held/cancel, light/dark and minimum-window checks were not repeated in this run.
There is no RSS/transient-allocation, actual Job account-zero, whole P/W,
source-origin/Some/native-row or full-migration acceptance claim.

Machine-local raw records are under `/tmp/prisena-delta-fsc-main724/`; this
proof preserves their source/stage and does not ship those diagnostics.

| Record | SHA-256 |
| --- | --- |
|`focused-01/RESULTS.json`|`8eae6e48f23ab1c1a4ea5ac928bac40df38731772ee9f8d7f95ece4ba331effb`|
|`focused-01/first-red-executable.json`|`ac3b1eb034aced197419508734c30341ecfcb240f5196e73715119221b87fb6e`|
|`focused-01/direct-red.log`|`6027266041c3d615b93cef6f7b32ac333070bb566dae968de15bd8fb03a281b4`|
|`diagnosis-standards.md`|`19b9edee9d236d9cbd776039f2283c1a65b9acb46be0735704ed4041e028b1f5`|
|`diagnosis-spec.md`|`f76953513642eeaf18407a7cafa13b0b59919a28d008a27bafc76558694f79db`|
|`focused-02/RESULTS.json`|`fc0c6133a5c6a29482d0cb1b71266e5ecc3505ed3c2997ee77212523abf2a68c`|
|`core-01/RESULTS.json`|`ea42563bc22abbb8381d04f706f28c465db9c829dbabb66da42be68f3c74e3cc`|
| `standard-01/RESULTS.json` | `ddd0cfda7a26bc2547c194bc3fb51dca0dbd889f72f0082101455cff26c5e290` |
| `worker-first-red/executable.json` | `dd9827ca0abb0488f64ef049ccc4bc9d9b05e04aa2fd666621366bc82411f180` |
| `worker-first-red/direct-loops.json` | `a9b4abbb31bc262a2c73411ef64af735a89002b34fd233dc0798d5a8d065ead3` |
| `test-submit-race-diagnosis-standards.md` | `bbff50dc45861a70a6c2ff4e9b127eb76038a086f3c170ea27facf7aa2db5f1c` |
| `test-submit-race-diagnosis-spec.md` | `f8d31650515ff837f594f8a40c3c8489065464a9220bf9828e39f1b163cbdf76` |
| `worker-repair-01/RESULTS.json` | `65a55ef029d31c2f29b7e7589434a508f3ed8f0bfc1a98a5a7d07d86ff91e624` |
| `standard-02/RESULTS.json` | `fd8116f533a86ac6fd6cf5ce901042eab90756cbf4a1926b52e0eacca512f204` |
| `standard-03/RESULTS.json` | `2a573b884867a31c4deb9ede3f02c20ea6c0b0b19e0ff9d69f76727155aa0137` |
| `worker-test-repair-final-source-projection.json` | `817327034825e3d2690d64d5b30b63a3980350b2ff029590c5cf59f637f2b2e2` |
| `standard-COMBINED-RESULTS.json` | `f23a070e12e73edc7e566cdc6eb6c10d863482dfa2a772cb9dc6822df2aab33d` |
| `initial-commit-source-projection.json` | `f1044c2b4cbe88a8c266c4f2a6c890d72bfe4c5074c7f802b3297945c0aded8c` |
| `native/build.json` | `3649f30efae77124b5ee77f702eeb43de2dbb66477e129d68d1486bcb6e6601e` |
| `paired-01/RESULTS.json` | `fa6f83741d297f2648a63732db63d7a679a01f051cc2235d21b3816c331a342c` |
| `native/gui-facts-final.md` | `eb417b2629b71f84fa9179cf81f0c41b2b7526fc38ff01c663a5dca86d3c3a98` |
| `native/gui-facts-final.json` | `7cf88fab875b0108aca10671b7d0a4653824a539deee57012d3f2f6b99335574` |
| `native/POST-GUI-GUARDS.json` | `5686e584a276c6e1706cdea94084b9165982e5c8d6d83019c993aa6fbaafbbab` |
| `preserved-48d7-pair.json` | `d7076f8c56ed5a6d041ec5a41812b836405eaf8b60f88927f250fc4f6d4c92ee` |
