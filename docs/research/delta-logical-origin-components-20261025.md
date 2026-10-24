# Logical source components and current central origin — 2026-10-25

This slice starts from merged #725 `1069d1837028bcfb24f79877539c9d0cd0a66a75`.
The automated commands executed eight changed Rust paths as WIP on that base;
HEAD alone did not identify those bytes. The frozen complete source snapshot is
`693b23548d2762d9c57b08e8637349fca44a17e00e13ef10e252c84823d29983`.
All ten automated checks pass at that same source. A fresh paired/native run
and final-head review/publication remain pending. Earlier #725 results remain bound to their original sources.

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
presented as rerun; native build's normal frontend hook and scoped compatibility
remain their separate later executions.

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
