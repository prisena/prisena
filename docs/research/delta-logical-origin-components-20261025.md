# Logical source components and current central origin — 2026-10-25

This slice starts from merged #725 `1069d1837028bcfb24f79877539c9d0cd0a66a75`.
The automated commands executed eight changed Rust paths as WIP on that base;
HEAD alone did not identify those bytes. The frozen complete source snapshot is
`693b23548d2762d9c57b08e8637349fca44a17e00e13ef10e252c84823d29983`.
All ten automated checks pass at that same source. The clean build/native commit
`0c302e80bce9f981bdd6f5d00a31365164caabb5` retains those eight Rust paths exactly;
its source projection changes only four existing documents and adds this proof.
Fresh paired/native compatibility is now recorded below at 0c302. Final code-head
review/publication remain pending; the earlier automated and #725 executions keep
their original source identities.

## Implemented interface and limits

SDK now owns the same cached-config/default Session/task constructor used by the
Worker's actual admitted runtime/pool. Capture immediately retains the original
2 analyzer/25 logical/21 physical rule Arcs plus planner, before adapter mutation.
The fixed arrays add strong owners/inline storage, not another rule/config/task/
planner construction. Their retention/drop effects remain budget obligations.
Worker authenticates the Job/account; a public SDK constructor alone does not.
`with_current_default_state` returns a borrowed current identity check under
try_read, refusing StateBusy without waiting; do not re-enter raw Session methods
inside its closure. `validate_snapshot_origin` checks the owning read_table
Snapshot used by optimize. Both verify original resource/planner/rule allocations,
not arbitrary Session history or future mutation. Raw mutation negative controls
remain and original-Arc restoration passes. Guard/witness/task/Session cleanup
precedes actual runtime join and preserves original outcomes/alias obligations.

The test-only logical module keeps ordinary read_table → limit → Analyzer/default25
rules on the actual central context. It names parser/schema/qualifier/control/
expression families with checked arithmetic and a two-pass fixed-shape upper.
Whole optimizer traces are diagnostic; no complete optimizer total is compared
to the conditional sum. These counted logical fixtures do not exercise a native
Delta provider. All nine explicit Required families and complete_component_quote's
typed Err remain. Exact std/private capacities, actual provider properties,
logging/recursive/first-error/lifetime and full P/W obligations remain separate;
production stays None and Delta remains Open+MetadataPreview. The FSC offset API,
locks, default product and source/capability authority are unchanged.

## Actual failures and repairs

The initial logical9 and origin-added logical9 pass. A new N=1/2/3 schema-merge
probe then fails 0/1: the named family quotes 416/480/544 bytes but actual merge
requests are 584/592/600. Its surviving destination qualifier Vec requests 224
bytes (four whole 56-byte slots); fresh Vec::extend uses minimum capacity four,
not current length. Correcting only that named cumulative growth family yields
exact 584/592/600 in the same probe; no allocator assertion or trace was weakened.
The first failing executable remains preserved: 474,221,464 bytes, SHA-256
`57747e2ed0c1d455d800fe2cdc97c71eb93f85df66ccb78e49ba179031c14be0`.

The first full parent run then reports 29 passed/1 failed. The same-named foreign
rule fixture receives NotOriginalResources before NotOriginalDefaultRules:
SessionStateBuilder::new_from_existing changes ConfigOptions through catalog-option
copy-on-write. The fixture now explicitly restores original.config().clone()
and asserts equal config/runtime/planner before substituting foreign rule Arcs.
Production validation is unchanged. Same-named foreign rules refuse, original
restoration passes, and foreign-config/busy-lock controls remain. The first
negative-fixture executable is preserved: 474,308,344 bytes, SHA-256
`597e48732717640a70e46a53610a8a2dc800a890e3e751447b99f565b5207128`.

## Actual focused checks

All runs use +1.98.1, the ordinary target and locked/offline single-job commands,
with --no-default-features and exactly
`plugin-parquet,plugin-orc,plugin-avro,plugin-delta,plugin-iceberg,query,generate,query-test-controls`.
Focused allocator mechanisms use --test-threads=1/--nocapture. These are actual
five-format feature selections, not a declared-minimum1.95 test or native binary
cohort. No profile/target/lock override is introduced to obtain a pass.

| Record | Actual summary | Seconds | Source snapshot |
| --- | --- | ---: | --- |
| focused-01 | 9/0 failed/0 ignored | 25.188 | `464cbc401617ac943942bc4897efc34b294c3d0ef77bb10686b3f145f214d3fd` |
| origin-01 | 9/0 failed/0 ignored | 43.286 | `79a63c5bc4b12603084caf7e9f8f185f9f15e02352ce0c0424290e16748a20df` |
| small-merge-red-01 | 0/1 failed/0 ignored | 8.079 | `efd194375121b8ffdd718ddff68f6f646ffe954ef7946ff10807aa987249369d` |
| parent-green-01 | 29/1 failed/0 ignored | 25.171 | `79b39a85a479ddf21ff53b831cb1e9b396c5c855da31c438c9ac8c3bef6c9342` |
| parent-green-02 | 30/0 failed/0 ignored | 7.084 | `693b23548d2762d9c57b08e8637349fca44a17e00e13ef10e252c84823d29983` |

Each command records 502 compiler-artifact events, unchanged source, 17 prior
native inputs and seven preserved pairs, with no disk-guard interruption.
Directory names parent-green-01/-02 do not relabel the first failed result.
The final 30 comprise original Snapshot18 + logical10 + origin2, with zero ignored
and 139 filtered. Independent origin audit reports zero actionable findings and
checks all eight current source hashes against that final before/after map;
it is not final-head Standards/Spec or native acceptance. Upstream/future warnings
remain in the raw logs; no global zero-warning claim is made.

## Application checks and disk interruption

Workspace tests pass 1,569 with 24 existing ignored, plus warnings-denied Clippy.
The first complete-matrix attempt stops at the 8 GiB disk guard after 429.689s;
its completed tests have zero assertion failures. That interrupted command is
not relabelled a pass. Idle, ignored Worker test executables and the unused
independent core harness incremental cache are cleaned with no active compiler
or file handle. Source/locks, 218 named artifacts, all four preserved RED
executables and seven native pairs remain unchanged. No target/profile/flag is
changed. The complete original matrix command is rerun and passes in 419.428s,
including all 26 selections and strict modes, with final test groups 154/155
passed and 22 existing ignored each.

The ten passing commands combine the first two `standard-01` commands and all
eight `standard-02` commands. Their exact source snapshot is the same 693b2354
identity above; this is not a source-changing retry. Every completed command's
source/input/pair guard is true. Both raw attempts and the combined record remain.
Unchanged frontend Bun/marks and independent reader source harnesses are not
presented as rerun. The native build below executes its normal frontend hook;
its compatibility scope and source identity remain separate from these commands.

| Command | Seconds | Result |
| --- | ---: | --- |
| `workspace` | 121.794 | Pass |
| `workspace-strict` | 19.141 | Pass |
| `worker-matrix` | 419.428 | Pass |
| `host-graph` | 2.024 | Pass |
| `registration` | 1.015 | Pass |
| `wire` | 15.089 | Pass |
| `imports` | 2.026 | Pass |
| `frontend-selection` | 33.235 | Pass |
| `workspace-format` | 2.026 | Pass |
| `diff` | 1.014 | Pass |

## Scoped current native compatibility — 0c302

The ordinary debug-Host/release-Worker app build passes in 201.170s using pinned
1.98.1, the unchanged five-format/Query/Generate/test-control selection and root
lock. Logs compile current SDK/plugins/Worker and Host and pass the normal frontend
build. This is current-pair compatibility, not native invocation of the new
current-origin getter, complete allocation/source authority or Rows activation.

| Current pair | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101,525,608 | `edf989cd15b0451d0ff8895123a99d49ffa85f2e42ff76fa226c8ada57298834` |
| Worker | 169,836,256 | `9ef144d2a702058b6eb0e4052e1fb3e24e2d8b917d29aadd0a9af716f56c6786` |

Three actual confined Worker filters pass Parquet 7/Delta 1/Iceberg 2; separate
in-process conformance passes 1, all zero failed/ignored. The final independent
native-facts audit reports zero findings and freezes 168 raw files
(145 AX/20 JSON/one screenshot/one original-bytes file/one build log), not 168 GUI
actions. Its current scope is:

| Format | Actual observations |
| --- | --- |
| Avro | Raw-key refusal at schema byte 1098 and source FD 0, then same-Worker recovery. After Read rows, actual Preview 3×15; Run1 count/sum 3/6, Plan 4 phases, Profile 214 observations/6 distinct operators. |
| ORC | Preview 1..4; Run2 gives 4/10 with Plan 4/Profile 214/6. Append NUL114→115 B on the same inode: Run3 sourceChanged(revision). Restore original 114 B/hash with new mtime; OpenLatest changes f264f28b2236c061→9cdcf66a6d976376 and Run4 recovers 4/10. The old pending_restore=true and separate pending_restore=false restoration records remain. |
| Parquet | Preview label 0–49 of 6,000, retaining 13/13 columns; Run5 COUNT 6,000, Plan 4/Profile 255/6. No claim that all 50 virtualized rows are visible or that 13 displayed columns equal 15 primitive leaves. |
| Delta | Version 9/base 8/actions 8/members 2. AX reconstructs two 16-byte sidecar slices at offsets 0 and 16,384 exactly matching original bytes. A retained screenshot supplements those limited slices; no whole-hex claim. |
| Iceberg | Raw-key refusal at JSON byte 1208 and source FD 0; explicit recovery selects metadata/00003.controls.metadata.json, with 99999 only offered. Snapshot 9007199254740993 stays exact. Raw0 UTF-8 verifies 512 original source bytes; Raw8192 labelled hex verifies 512 hex characters/256 source bytes, only visible prefixes. |

Six Files close individually while five Runs remain. Retained Run1/2/5 Results
stay 3/6, 4/10, 6,000; Plan 4 and Profiles 214/6, 214/6, 255/6 reopen after File closure.
Distinct profile operator IDs are 0..5, excluding the repeated selected label.
The same six processes remain alive through source release:

| Stage; order Host 35501/Avro 35598/ORC 35778/Parquet 35871/Delta 35998/Iceberg 36055 | Source FDs | Total |
| --- | --- | ---: |
| Before File closure | 0/1/2/1/4/2 | 10 |
| Files closed, five Runs retained | 0/1/2/1/0/0 | 4 |
| All five Runs closed | 0/0/0/0/0/0 | 0 |

Normal Cmd-Q preserves its immediate running transition. Later all six prior PIDs
are absent, process inventory is empty and settled apps=[]/noneRunning=true.
Independent read-only process inspection at 21:52:31UTC also finds no matching
process, without a signal, UI control or relaunch. The audit retains early
no-effect GoTo/search attempts and a dismissed Window menu; successful later
captures establish the stated scope.

All 7,487 source content/mode/link entries, selection and 17 restored original
inputs remain equal; seven historical pairs and the complete preserved eighth
pair independently rehash. All 12 post-GUI guards pass, including restored ORC
bytes/new mtime and normal process exit. This run does not repeat number-key,
DELETE, held/cancel, theme or minimum-window checks, and establishes no RSS,
actual Job account-zero, whole P/W, Some/native rows or full-goal acceptance.
Final code-head Standards/Spec review and publication remain pending. No app
relaunch or new native acceptance follows from this documentation update.

Raw machine-local records remain under `/tmp/prisena-delta-logical-main725/`.

| Record | SHA-256 |
| --- | --- |
| `focused-01/RESULTS.json` | `1257a4eff2b6dc9c4fdc4e7d6b6579fc7996b26d56236ab80ac2e21bb5c47a4f` |
| `origin-01/RESULTS.json` | `31b778ed2f1e02218a00426882935dab044c1537c8f01f3adcedd6edc9b89765` |
| `small-merge-red-01/RESULTS.json` | `331e7ae27508c15e234a703b6b37e3b48c4e2fc4abb99da3329cd7fe621c2da5` |
| `parent-green-01/RESULTS.json` | `c40c1a5371cff92d919417d92c8d913cb69b74dc4da62c1a8facd823469db85c` |
| `parent-green-02/RESULTS.json` | `0a769ecca28c1844afdf54d19c2b2f7f368593983502787123ab7a4445b13fd6` |
| `small-merge-red-01/preserved-first-red.json` | `08d7f624bded3142fbcf69b1d2875fd474659c7735be2df54bb26ad339da99b0` |
| `parent-green-01/preserved-origin-negative-red.json` | `b17782d3fcb6ab73bbaba303bc48eae29e8f757b744ae8937ff2498e26dc78d1` |
| `origin-independent-audit-v1.md` | `f845867d4679f1f6861186ae02a4b8811b49aaaf9b12bad23a0db79675eba226` |
| `origin-independent-audit-v1.json` | `e0be74afc1d4b614165c36b2995985914aa4d223e7c82350792856dd1ddb8763` |
| `standard-01/RESULTS.json` | `57a313fd6bd6624f9615995fd0a53d66e571b858b0daa9d1122835571091146c` |
| `standard-02/RESULTS.json` | `2dff1f0162ecce563a45b32e99628d5174ea5b9b816bff6ce6966b15c41799f9` |
| `standard-COMBINED-RESULTS.json` | `001c01ea35edd17eb1d50de7a12aab60d07444d937e36833f247a04145b372d1` |
| `idle-worker-test-cache-cleanup-01.json` | `2048f0f76d9cdeff75208acca7b1eb85d4d3fe05915252be8f6bf5b9cdb368ac` |
| `idle-independent-incremental-cache-cleanup.json` | `01922238c442474b854c2382322553986778900832aa9b5c3af7faf03cd5e124` |
| `idle-worker-test-cache-cleanup-02.json` | `ecd23bd3e84e0ed47361e6b24d8367be96e3f74938d42823a4612da602d4d3d2` |
| `pre-standards-wip.md` | `7c81b70a53184088f88e315cede58d7157e90b5adc66bb1f76d5f06e6d7265dc` |
| `pre-standards-wip.json` | `379a815e281d9a5b2ec615084777cf187d6fafd083570527c7d9cb4757d20cc6` |
| `pre-spec-wip.md` | `fff940a09460e701835c7d9d7c212a944509b7558e26db47ff0a77e224b99125` |
| `pre-spec-wip.json` | `52342c3fd6b18dac79d122f80c829c5da2d066099b0a37b35e37472f8fd00e87` |
| `initial-commit-source-projection.json` | `60f94e8ecaa99883948c358a3fafb19a02d0e4082c0eb312dafa740d090058c9` |
| `native/build.json` | `f08d97d1ebe9a0968d23563a4cae74176c93eba2bccc0cbd39254fa82ac18b4d` |
| `paired-01/RESULTS.json` | `4601fd8e1bc6595a28cc7d70fee89e3163c46ac2344943aa9e5739900a805a64` |
| `native/gui-facts-final.md` | `2cd10298fa83324d653cf650d2c615be170736f388263cc7f76c0ab43b2f5d57` |
| `native/gui-facts-final.json` | `01d021fb09da4dce9bbbcbd0c0e1fe00ebeb627aa15923eb0d827cc01f54f897` |
| `native/POST-GUI-GUARDS.json` | `41b594eef46b44e40fc79b04481a0d3d057ae457bd3df9f90ec06b5a78a894f1` |
| `native-process-independent-0c302.json` | `02d32c2671211c7bf2c0771fb911aba8bf9abfc9a88fe352d8ab824bce6744eb` |
| `preserved-0c302-pair.json` | `e9cf92d582b697fd8e717f8152126157f5f25b35561254cd00f618974dbe612d` |
