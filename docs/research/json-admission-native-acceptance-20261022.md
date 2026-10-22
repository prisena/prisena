# Shared JSON admission: scoped verification, 2026-10-22

The affected parser/native Avro and Parquet regressions passed at frozen source
`a84630bb0cf80acbbbcb78219e7b6f120f99a3ef`, rebased onto verified `3a60446e`.
This verifies Avro's first application use of [ADR-0191](../decisions/0191-share-bounded-json-allocation-admission.md),
not Delta/Iceberg metadata, provider adoption or complete Avro datum admission.

## Source and executable identity

A fresh paired debug Host / optimized Worker used `avro-development` selection.
The actual Host startup log described build `31e1ee56e4920128`, plugins
`[avro, parquet]`, at the bundled Worker path. This build identifier also appeared
in the earlier P2 record; it is not a unique commit hash. Git source and the
actual executable hashes bind this acceptance:

| Executable | SHA-256 |
| --- | --- |
| Host | `29d4aa8d8a15f760795baeda4b0717ade46adeda2631f5bc0477491aa51f661a` |
| Bundled Worker | `ca0402128c4628bd09c01ac36161c59201c0b43ccce1a26133194238feadd19b` |

## Automated verification

- Locked workspace: 1,148 passed, 24 ignored, including 14 shared-JSON and two Avro-wrapper regressions; workspace rustfmt and strict all-target Clippy passed.
- All 98 wire schemas and both TypeScript outputs were current. The checked Avro source inventory and its independent locked harness passed (26 tests). `prisena-json`'s normal dependency graph contains no production dependencies.
- The four affected Avro Worker modes passed tests and strict Clippy: `plugin-avro`; `plugin-avro,query`; `plugin-avro,generate`; `plugin-avro,query,generate,query-test-controls`. This is not a rerun of the complete 18-combination Worker gate.
- All 2,385 Bun tests, frontend build, 11 bundle selections, plugin/mark/import gates and the engine-free Host graph passed. Ignored workspace cases are not relabeled as run.

## Disposable inputs and actual native observations

Only copies below `/private/tmp/prisena-json-smoke-6w8y6cp3/` were used; the
canonical Avro and Parquet fixtures remained unchanged.

| Input | Bytes | SHA-256 |
| --- | --- | --- |
| `demo.avro` | 1,446 | `c90419ddc6dc3d06e3111500938b48d15d40e61f7f46d558b35f00c765591de5` |
| `source.parquet` | 346,300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |
| `duplicate-key.avro` | 1,467 | `3c6dd44c29191056cbe62680a1b07ea8d643b2315ef945a87c645bff0caabe29` |

The malformed copy inserts equivalent escaped key `"\u0074ype":"record"`
after the root schema's `type` property, updating its OCF metadata string's
varint length. Other metadata and the sync/record-payload suffix are unchanged.

| Case | Observed result |
| --- | --- |
| Explicit Avro Open | The Avro entry opened the valid demo: three declared records, two Deflate Blocks, 26 schema types and 15 root fields. Sample rows → Read rows returned `0–2`: IDs 1/2/3, `row-N · 测试` labels, choice `"choice-1"` / `20` / `"choice-3"`, nested `n=-1/-2/-3`, with the observed empty record and nullable values. |
| Avro Query and evidence | `SELECT COUNT(*) AS row_count, SUM(id) AS id_sum, SUM(nested.n) AS nested_sum FROM data` returned `3 / 6 / -6`; four plan phases, seven executed operators and 223 Profile observations were shown. |
| Duplicate-key rejection | Through the explicit Avro entry, malformed Open failed `avroReadFailed (metadata)` with `Avro schema JSON repeats an object key at byte 28`. No Session was published and the Worker stayed Ready. After closing the failure, valid demo Open again showed 3/2/26 without manual Retry. No unchanged-PID or epoch claim is made for this sequence. |
| Entry routing limitation | An earlier generic File-menu `.avro` attempt bound Parquet and failed `formatPluginOperationUnavailable`. That routing failure is excluded from JSON-rejection evidence; the explicit Avro entry produced the parser refusal above. |
| Parquet control | Generic File-menu Open of `source.parquet` showed 6,000 rows, 12 Row Groups and 15 leaves; its count Query returned 6,000. |
| Release and native quit | Before final close, Host 11846 owned live Avro Worker 12243 with one demo FD and Parquet Worker 12519 with one source FD. Closing the remaining three Tabs (Run 2/Parquet/demo) left both same live Workers with zero fixture FD paths (`lsof` code zero). The earlier normal/failure Tabs had already closed. Native Quit ended all three PIDs; the capture command session exited with code zero. |

The startup log also contains an `IMKCFRunLoopWakeUpReliable` system message;
empty native stderr or a dedicated Web Inspector pass is not claimed. Raw
identities/results are in `/tmp/prisena-json-native-paths.json`, `native-startup.log`,
`native-before-close.json`, `native-after-close.json` with the same
`prisena-json-` prefix, and `/tmp/prisena-json-integrated-*-results.json` / logs.

This is not the full historical GUI matrix, Worker loss/Retry, cancellation,
source-mutation, appearance/minimum-window or distribution acceptance. No UI
layout changed. Existing P2 records remain separate; real table-format gates
remain in the [migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) and
[Local Acceptance](../LOCAL_ACCEPTANCE.md). Independent evidence review confirmed the counts, hashes and scope without
remaining actionable findings; exact-head merge remains a publication step.
