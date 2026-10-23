# Local LiveRead account core: scoped acceptance — 2026-10-23

[PR #714](https://github.com/prisena/prisena/pull/714) begins from merged
#713 `d8e2ab9b6cfde38a449823a3704939e9d6620556`. Implementation/full/native
source is `3001593be2cd45529cd793587814c2329daa402a`.
[ADR-0204](../decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md)
records the runtime lifecycle. This accepts the mechanism, not the remaining
[Delta/Iceberg migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## Real Job ownership and retirement

One optional compiled finite M/K resource core is resolved once per selected
declared operation, outside runtime/account locks. The runtime rejects
non-LiveRead/Query-permit/incompatible cores. Generated Functions, generated
Plugin and assembled adapter forward the same hook. Current native adapters
remain None; CSV's explicit cfg(test) producer verifies the actual generated
wrapper rather than selecting a product profile.

Actual JobRecord owns one unique private account. A selected start owns both
ordinary LiveRead and local slots through credential wait and actual cleanup.
Only launch issues memory handles correlated to the original Job/Worker/epoch.
Unlaunched credential exits can close empty. After the actual blocking adapter
joins, atomic zero-byte and zero-registration sealing prevents renewed spending;
close precedes terminal/slot release. Zero-byte leaks matter. Fault, poison,
stale mutation or profile overrun fences the real epoch with conservative
counts. An inert clone may outlive close; later misuse fences then, without a
claim to retroactively undo an earlier terminal.

Fallible refusal changes no counts. Infallible growth is recorded before
fencing; finite M is not a hard transient-memory/RSS guarantee. Original source,
decoder/control/value/error ownership still requires its own admission and
last-alias cleanup. New bounded correlation Strings/Arc/mutex/token are Job
framework bookkeeping, not a source allowance. Detached frames keep existing
result budgets. One tiny shared ReservationBook preserves Query aggregate
transactions, overcommit, notifications and close semantics. Existing Query
assertions stay intact. Default None Jobs skip the new seal lock.

No local DataFusion pool/context, Preview callback, production P/W/M/K/engine
profile, provider dependency, source permission, row Function, wire/schema or
telemetry is adopted. Query cohort/settings/weights and existing sources remain.

## Fixed-source automated verification

- Focused runtime150 passed/5 existing ignored, SDK127, CSV8, selected five-plugin
  Worker92/20 existing ignored, eight-crate all-target strict Clippy0. Generator13
  tests/250 assertions pass. One initial new remote-test source-reference mismatch
  is corrected to the actual original remote association; production source
  checks and previous assertions are preserved.
- Real submitted tests cover clean/error/unwind/cancel cleanup, delayed blocking
  cleanup before successor start, zero/nonzero leaks, post-seal pre-close mutation,
  queued cancel, credential early exits, ordinary/local caps, nonpreemptive
  concurrency decrease, genuine Query isolation and real infallible9 at synthetic
  M8. Those synthetic constants are not production profile selection.
- Workspace1,513 passed/24 existing ignored; strict workspace, engine-free Host,
  full22 Worker selections/isolated libraries/generator and strict, wire,
  registration, rustfmt/diff all pass. Frontend2,395/build/import/no-recordings,
  bundle selections, ORC/Avro inventories and marks pass. Browser Mock existing
  Overview/Preview/Properties layout is visually intact with no captured console
  errors; that is presentation evidence only.
- Seven real confined Parquet spawned tests and the Delta checkpoint spawned
  case pass against the exact unchanged accepted bundle. No source-reader/provider
  code, checked handoff or dependency changes require new excluded harness proof.

All final rounds preserve source hashes. Manifest17-source SHA
`5d5ac59192095a5562a068187d8b7c3e7b152486af1ed4c73e9eabc1ce99267a`;
archive SHA `738b660c8345da0b61929dec862951f55fd4f961f0364e1dbb7730f7a34b513d`.
Pinned1.98.1, locked/offline, jobs1, existing normal shared application target;
no profile/RUSTFLAGS/cache-key override. The unchanged macOS unwind/frontend
chunk advisories remain unsuppressed. Exact commands, timings and pre/post
hashes: `/tmp/prisena-local-account-focused/`,
`/tmp/prisena-local-account-core-final/`, `/tmp/prisena-local-live-read-gates/`,
`/tmp/prisena-local-live-read-spawned-gates/`.

## Fresh native regression

Clean3001593; Parquet/ORC/Avro/Delta, Query, Parquet Generate and Query test
controls. Normal release-Worker/debug-Host app build takes241.33s.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101446072 | 3028635e5eedaf51c383b9f142b0901a1f8440803eba54915f0d2ce048400f3c |
| Worker | 167080688 | 58c2e5a878570e0a0095fa455e7281435a87b7d10881856434cc0c3a5b8070ae |

Eight fresh canonical copies are under
`/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-local-live-read-native-nbnw95yr`.
ORC Preview ids1–4, SQL4/10, four Plan phases/Profile214 on6 pass, Run
`job-handle-b96a825e382ca37e344b22e5281753a225ab`.
Avro Sample0–2/all15 fields, SQL3/6/−6, Plan4/Profile223 on7 pass, Run
`job-handle-b2711b1909f116d9c92e55371009763c44e5`.
DELETE fails, Run `job-handle-44808687803a826d45a4d476e0d66e827058`.
Parquet Preview0–49/6,000/13 columns and COUNT6,000/Plan4/Profile255 on6
pass, Run `job-handle-153bb6eebdee9040a0398916f2ad413b7060`.

Delta V9/active2/CP8/actions8/members2; sidecar2 rows/1 batch/Row Group,
12 Column Chunks/22 Pages. Captured Bytes PAR1 and offset16384
`6b706f696e74c2b7` match independent reads. Mutating copied latest JSON9
from547 bytes to2 malformed bytes leaves captured PAR1 readable as **retained
projection**, not live IO. Fresh Open Latest fails deltaInvalidMetadata/action
JSON/UnexpectedEnd byte2 without V8 fallback and retains no extra FD. Restoring
exact content permits a fresh V9; witness timestamps deliberately change and
revision9bdc6012…→d0d3d25e…. Both captures retain their own evidence.

After the heavy-query epoch loss below, explicit Retry starts a fresh Parquet
Worker; reopening the File returns COUNT6,000, Run
`job-handle-b87e3133ce4a715191d945eb59e3368b8d8f`. The ordinary three-source
cross join is Running then Canceled at the next post-Cancel observation, Run
`job-handle-036127bcab8be608a888b90649c1b72ff2ad`; displayed5.19s is total
Run time, not measured drain. The same reopened File/Worker then returns6,000,
Plan4/Profile255, Run `job-handle-ba2adbe1dea636ccfff76a96db3abe0ea1f5`.

For the stable **post-Retry** cohort Host14949/ORC15060/Avro15083/Delta15675/
Parquet16024, source-FDs [0,1,1,8,1]→[0,1,1,4,1] after old Delta closes;
[0,1,1,0,1] after five remaining Files close with eight terminal Runs retained.
Recovery Results6,000/Profile255 remain readable. Closing eight Runs yields
all0 on those same PIDs before Quit. Native Quit reports App quit(-10005);
independent inventory then finds no app/Worker. Parallel diagnostic children
were separately attributed, never counted as this app's source owners. Both
binary hashes remain unchanged and all8 fixture content hashes are restored;
mutation timestamps intentionally change. Archive:
`/tmp/prisena-local-live-read-accepted-binaries/`; exact process/mutation/input/
final records: `/tmp/prisena-local-live-read-native-*.json`.

## Existing filtered-join cancellation limitation

The extra stress SQL below **does not cancel cooperatively** in this acceptance:

```sql
SELECT COUNT(*) FROM data a CROSS JOIN data b CROSS JOIN data c
WHERE a.trip_id + b.trip_id + c.trip_id > 0
```

Native Run `job-handle-bc82afcd757664fc732ad287aeaad1b35091` ends Worker
stopped after41.43s total, rather than Canceled. The real confined spawned loop
reproduces the same original SQL three times on the714 Worker and once on the
accepted713 Worker SHA7735c2dd…: cancellation reaches the unchanged30-second
drain and fences/reaps its epoch. The exact old/current inputs and frozen
settings are identical. Removing WHERE cancels in6ms and recovers COUNT6,000
on both binaries; two-input filtered cancellation succeeds86ms. Actual EXPLAIN
and a bounded post-cancel CPU sample show the filtered Aggregate/NestedLoopJoin
pipeline still executing. Pinned DataFusion55.1's Ready-batch loops do not
necessarily yield for cancel/abort. This is supported as an existing operator
cooperation limitation, not a new local-account regression or a fixed bug.
The source Query executor/leaf diff between the accepted baseline and714 is empty.
No timeout, default thread setting, accounting fence or assertion was weakened.

Complete differential scripts/RED outputs/actual plans/thread sample and original
source hashes are in `/tmp/prisena-filtered-join-cancel-diagnosis/`. The temporary
cfg(test) probe is removed; all6,824 original tracked files match and the worktree
returns clean3001593. This case is not relabeled successful cancellation. Native
Retry/reopen and the separate ordinary same-File cancel/recovery above are real.

Initial independent Standards/Spec each report0. Final publication review is
recorded on the PR. Existing caller regression and runtime mechanism are accepted;
no new theme/minimum-window or native opted-in pool acceptance is claimed.
Actual Preview pool/context/profile and complete metadata/DV/provider admission,
Delta Preview/SQL, Iceberg and P7/P8 remain required. This is not goal completion.
