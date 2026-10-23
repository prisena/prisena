# Actual Query preparation: scoped acceptance — 2026-10-23

[PR #712](https://github.com/prisena/prisena/pull/712) begins from verified
merged #711 `12fb497e898bfa98852bd8fa7ccd0364009dd59f`.
[ADR-0202](../decisions/0202-prepare-one-actual-query-context-before-provider-binding.md)
records this shared lifecycle prerequisite. Native tested source is
`0e26f65627408214afdef9a1251921661a7bcc02`. Delta remains metadata-only;
[the migration](../TABLE_FORMAT_PLUGIN_PLAN.md) remains active.

## Actual preparation and stop ownership

The existing one owned Query runtime, DataFusion SessionContext and retained
TaskContext now exist before synchronous provider binding. Frozen settings and
the actual optional local/Worker Job account configure that context. The Rust
request lends its TaskContext/runtime on the existing blocking adapter caller,
outside a running Query async future. Registration/read-only SQL use the same
Session, and drain uses that exact retained TaskContext Arc. The leaf API and
single executed physical-plan Arc remain unchanged. No replacement runtime,
Session, pool, resource weight or ambient settings path is introduced.

The additive synchronous idempotent guard stop closes new source work on every
outcome. Returned tables have a stop-on-Drop stack owner; explicit stops precede
runtime cleanup/settlement for invalid metadata, planning/drain/final failure,
cancel, panic and unwind. A native binder must own its admitted pre-return
attempt and transfer that duty only on success; the real probe demonstrates
that obligation. Stop neither joins actual tasks nor creates a final token.
ORC/Avro forward to SourceDrain; awaited successful final validation still
reports drain poisoning. Guard wrappers forward stop rather than swallow it.

New probes prepay source-owned Binding/TaskCapture/provider/guard/physical
wrapper storage and exact cloned Session-id capacity from original P. Their
Arc storage uses selected ArcInner Layout, with Weak runtime/pool/options
identity and no strong context/runtime cycle. Test instrumentation is external;
opaque engine/task bookkeeping retains its existing boundary. Value/error
aliases must still release before real account-zero/terminal publication.

The five new HostedPlugin cases receive actual ordinary LocalFile Jobs and
accounts. They cover pre-constructor P, local/Worker refusal, exact Session/
runtime/pool/options and retained task identity, fresh self-join scans at one/
two executor threads, binding error/panic/cancel, invalid metadata, planning/
final failure, pending async and running blocking cleanup, next-Window permit
ordering, retained pages count888, read-only SQL and subsequent normal queries.
They do not pretend to be a TableRoot or a saturated blocking queue. #711's
separate real TableRoot/one-slot queued source proof remains distinct; actual
production composition and original covered Session retention remain required.

## Executed verification and real failures

The author's19-file source freeze passes301 selected units (20 preexisting
ignored): Worker89, SDK114, Parquet22, ORC27, Avro15, CSV7 and Delta27. Initial
new cases pass5; selected/all-target strict Clippy, format and11 generated
outputs pass. A real wrong `--all-features` unit command combines the lifecycle
adapter with real plugins:95 pass/3 unchanged featureless-assumption failures/
20 ignored. The supported explicit selection passes without weakening them.
Initial stop-hook unused-Result warnings were fixed with explicit handling;
success final validation still reports the drain error.

At implementation0cb81cdc the full workspace passes1,478/24 ignored and strict
Clippy. Full22 Worker selections, isolated native/SDK/generator tests and strict
checks, engine-free Host graph, wire, registration, rustfmt and diff gates pass.
The new identity/cleanup tests really run in the Parquet Query selections;
the default workspace count alone is not their evidence.

First full Bun run exposes the old generator signature assertion:2,394 pass/
1 fail. Test-only f47fc0de changes its exact match to QueryTableRequest<'_>.
The rerun passes all2,395, frontend build/typecheck/import/no-recordings,
selected bundles, source inventories and marks. Initial logs remain preserved.

Independent initial Standards finds oneP2 in the new test's failure cleanup;
Spec reports0. ReleaseOnDrop preceded HostedPlugin, so a deadline assertion
could unwind into join before releasing deliberately blocked work. Test-only
0e26f656 moves that guard after all harness owners and before submission.
A real temporary mutation removes PlanningError stop: the original assertion
fails normally after5.54s (whole compile/run13.02s, exit101, no timeout kill).
Restoration passes all five new cases in0.55s; selected strict/fmt/diff pass.
Independent Standards recheck confirms the P2 resolved. Production files are
byte-identical across0cb81cdc→f47fc0de→0e26f656; only the two test files differ.
Broad gates are not represented as rerun after that focused test-only repair.

On clean0e26f656, all seven ignored Parquet spawned-Worker tests pass against
the exact bundled Worker: actual Open/Preview/Query, timing/metric inventory,
Generate, diagnostics, loss/retry/capture recovery and shutdown/reaping. The
Delta checkpoint spawned test also passes. These confined processes are
separate from WKWebView acceptance. Excluded official provider source/cohort,
checked60/baseline31 and both strict modes pass in WT1's reused own-normal
checks target, with source pre/post equal and CARGO_TARGET_DIR unset.

All builds use pinned Rust1.98.1, jobs1, locked/offline where applicable and
ordinary profiles. No dependency/lock, wire, source inventory, capability,
permission, production ceiling or profile/cache-key change. Only old ignored
incremental caches were removed between compiler phases; accepted binaries and
independent targets were preserved. Existing macOS unwind/frontend chunk and
upstream provider advisories remain unsuppressed. Exact commands, failed rounds
and hashes: `/tmp/prisena-native-query-preparation-verify/`,
`/tmp/prisena-query-preparation-gates/`, `/tmp/prisena-query-preparation-guard-fix/` and
`/tmp/prisena-query-preparation-spawned-gates/`.

## Fresh affected native regression

Clean0e26f656; four plugins Parquet/ORC/Avro/Delta, Query, Parquet Generate and
Query test controls. `bun run app:build --debug --bundles app` takes216.30s,
using the normal release-Worker/debug-Host build. The accepted pair remains
unchanged through confined tests, native UI and Quit.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101448600 | 630f747769b1b34ea8f9e20d964de42f10c20492e701a247199808097b99d1cb |
| Worker | 167050848 | 25d6a97cfae46e262283e0b581b3a94eae9a9c561a9a292c1d1980bcf6e09e5a |

Eight unchanged canonical fixture copies live under
`/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-query-preparation-native-gff6ej1x`.
All four Workers start in the actual app; no browser mock supplies evidence.

- ORC Open4 rows/two Stripes and Preview ids1–4 pass. Query4/10 succeeds,
  Run `job-handle-05b7b6e99ae22efb6e4d781b39fb8eb5da69`, Plan4 and actual
  Profile214 observations on6 operators.
- Avro Open3/two Blocks/26 schema types, Sample rows request0–2/3 and all15
  fields pass, including nullable/Unicode/nested/union/logical/binary values.
  Query3/6/−6 succeeds, Run `job-handle-db37c48c5d2d9716be5eda9ae60cf963a70f`,
  Plan4/Profile223 on7. DELETE FROM data fails planning, Run
  `job-handle-a9edd37328b2ebf0be968eab4062d61f203f`; no write is performed.
- Parquet Preview0–49/6,000 with13 columns and COUNT6,000 pass, Run
  `job-handle-bb4492319510bf81db74dcddabbca43adca2`, Plan4/Profile255 on6.
  Actual three-source cross join is Running then Canceled at the next
  observation after Cancel, Run `job-handle-512ca55528edc97f2f8e381349b5853c53b0`.
  Displayed10.47s is total Run time, not cancellation-drain duration. Same
  Session recovery returns6,000 with Plan4/Profile255 on6, Run
  `job-handle-0fb74d14063280d070b52cc01c0d7a668761`.
- Delta shows V9/active2/checkpoint8/actions8/members2. Sidecar has2 rows,
  1 batch/Row Group,12 Column Chunks/22 Pages. Actual Bytes PAR1 and file
  offset16384 `6b706f696e74c2b7` match independent fixture reads.

Same Host91311/ORC91369/Avro91418/Parquet91539/Delta91609 source-FD counts are
[0,1,1,1,4]→[0,1,1,1,0] after four File Tabs close with six Runs retained.
The retained recovery Run still shows6,000 and its actual Profile. Closing all
six terminal Runs gives [0,0,0,0,0] on those same PIDs before Quit. Native Quit
reports App quit(-10005); independent inventory then shows no app/Worker process.
All8 input hashes and both binary hashes remain unchanged. Pair archived at
`/tmp/prisena-query-preparation-accepted-binaries/`; exact build/input/Bytes/
process/final records are `/tmp/prisena-query-preparation-native-*.json`.

This verifies the shared lifecycle and affected existing native callers. It
does not adopt a native funded table provider, metadata/DV decoder, production
P/W profile, Preview resource class or original Session admission hold. No new
appearance behavior or unrun theme/minimum-window acceptance is claimed.
Delta Preview/SQL, complete Iceberg and P7/P8 remain required. Independent final
publication Standards/Spec reviews at5120b70a each report0; this is not goal
completion.
