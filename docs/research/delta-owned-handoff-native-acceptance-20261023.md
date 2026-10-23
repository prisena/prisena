# Owned checked-data handoff: native regression — 2026-10-23

This scoped existing-caller acceptance belongs to [PR #704](https://github.com/prisena/prisena/pull/704)
and P4b in [the migration plan](../TABLE_FORMAT_PLUGIN_PLAN.md).
The [finite excluded proof](delta-owned-checked-data-proof-20261023.md) is separate
from native Delta row integration. The app still offers Delta metadata only;
production Delta Preview/SQL, Iceberg and the remaining migration stages are open.

## Tested source and executables

The paired app was built from clean implementation
`871394b91a077b7e2eeb1d519f17ff779ae9e20e`. Subsequent evidence/ledger changes are
documentation only. The command was
`PRISENA_BUILD_CONFIG=/tmp/prisena-p4b-native-selection.json CARGO_BUILD_JOBS=2 bun run app:build --debug --bundles app`,
using the existing shared Cargo target and normal profiles. The temporary v2
selection compiles Parquet, ORC, Avro and Delta; Query is enabled, and Generate
and Query test controls belong to the existing Parquet control. The default
product selection remains Parquet.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| prisena | 101437224 | `c3382d3347f92cbfee11e4d4715c852ff9f746419a31dc0297105d0857adca66` |
| prisena-default-worker | 166952944 | `c7ad3bdac7f533e748f4ba3b4b1421bab4dee6c808bd8813b18db051c7d17f0f` |

The exact bundle was opened through native computer use. Host PID 75300 has
parent 1. Its Worker PIDs are ORC 75487, Avro 75583, Parquet 75820 and Delta
88742, all with Host parent 75300. Executable byte sizes/hashes were rechecked
unchanged after the GUI regression and Quit. This LaunchServices launch has no
retained shell exit status; the final absence of PIDs is the observed fact.

## Disposable sources

Sources are disposable copies under
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-p4b-native-ter34k9k`.
No tracked fixture is mutated. `/tmp/prisena-p4b-native-inputs.json` records:

| File below disposable root | Bytes | SHA-256 |
| --- | ---: | --- |
| `avro-demo-v1.avro` | 1446 | `c90419ddc6dc3d06e3111500938b48d15d40e61f7f46d558b35f00c765591de5` |
| `delta-checkpoint-v2/_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json` | 24074 | `66a998fdf0bf004164cadea4efc07707ce88ac8bf6bb473ffdb3289cf2ce0b6c` |
| `delta-checkpoint-v2/_delta_log/00000000000000000009.json` | 547 | `129d74d92434be1cb29baf0eac8a6dce27be19e1f4f29cc758b6b84ec0bebdef` |
| `delta-checkpoint-v2/_delta_log/_sidecars/state.parquet` | 27102 | `8b6a8a8ee3b35e9469cdb4c6254f23511b2919d87b25ac555d27203a067207f2` |
| `delta-checkpoint-v2/region=east/part-base.parquet` | 1386 | `bebbcd9548ee8b4044b0ea113b32b19d5ad65d4bd088e365dcd9fe6d2741fd2d` |
| `delta-checkpoint-v2/region=west/part-tail.parquet` | 2197 | `0586ebd999e6d40d5e9bac0489a9b17e2bbd885b2fad6a3b3f79a764101cea8f` |
| `orc-inspection-v1.orc` | 114 | `c6e99ca58ba021be176e8b672e6d67edd7e5bb3068e57eafaa3cf8fa399f9967` |
| `prisena-demo.parquet` | 346300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |

## Actual native observations

- ORC opens four rows/two Stripes; its native Preview shows IDs 1–4.
  `SELECT COUNT(*) AS n, SUM(id) AS sum_id FROM data` returns 4 and 10.
  The Run shows four actual plan phases and a Profile of 214 metric observations
  on six operators, including the real StreamingTableExec.
- Avro opens three declared records/two Deflate Data Blocks. On the Sample rows
  page, Read rows produces rows 0–2 with all 15 fields, including actual nested,
  dictionary, union and nullable values. Its SQL count/id/nested.n sums return
  3, 6 and −6. The actual executed plan includes StreamingTableExec with
  projection `[id, nested]`; Profile shows 223 observations on seven operators.
- Parquet opens 6000 rows and Preview shows 0–49 of 6000.
  `SELECT COUNT(*) AS n FROM data` returns 6000; its four plan phases and Profile
  of 255 observations on six operators are read in the native Run.
- Delta's explicit table-root picker opens Version 9, checkpoint Version 8,
  two active files, eight checkpoint action records and two recipe members.
  Member #1 is the real Parquet sidecar, with two checked rows/one batch/one
  Row Group, 12 Column Chunks and 22 Pages. Its retained Bytes starts with
  `50 41 52 31` at file offsets 0–3. The outline offers metadata pages and no
  Delta Query entry. Data files are not opened as row sources.

An earlier File menu Open File attempt on the Avro path produced a Parquet-entry
`formatPluginOperationUnavailable` Tab. That wrong-entry routing attempt is
excluded from Avro parser evidence. The explicit Quick Access Open Avro file
entry then succeeds. The failed Tab is closed during the lifecycle check.
Initial path-paste and lock-screen interruptions likewise supply no parser or
query acceptance. SQL statements were visibly verified before each successful Run.

## Resource release

The Host holds no disposable-source descriptor throughout the recorded stages.
The same five processes are observed at each live stage:

| Stage | ORC source FDs | Avro source FDs | Parquet source FDs | Delta source FDs |
| --- | ---: | ---: | ---: | ---: |
| All four File Tabs open, three completed Runs | 1 | 1 | 1 | 4 |
| All File/failed Tabs closed, three completed Runs retained | 1 | 1 | 1 | 0 |
| All File/Run Tabs closed, same processes still alive | 0 | 0 | 0 | 0 |

Delta's four descriptors name its root, checkpoint JSON, selected sidecar and
JSON tail. Neither physical data file appears. After closing File Tabs, the
ORC and Avro Runs still show 4/10 and 3/6/−6; Parquet still shows 6000 and Profile.
After all Runs close, the native Workbench returns to Start. A live-process
snapshot verifies every source FD is already gone. Native Quit then leaves Host
75300 and Workers 75487/75583/75820/88742 absent.

Actual local observations are `/tmp/prisena-p4b-native-process-{open-orc-avro,all-sources-open,files-closed-runs-retained,all-tabs-closed,after-quit}.json`.
The final verification compares the same PID sets and FD counts, verifies the
empty post-Quit process set and rehashes both executables.

## Scope limits

This is real native Open/read/Query/retained-Run cleanup of affected existing
callers. It does not accept native Delta rows, production range/DV/metadata
admission, a new SQL-refusal/cancellation/source-change/Worker-loss matrix,
Generate or remote behavior. No appearance change is part of the PR; the app
retains System appearance and its existing panel layout. No new light/dark or
minimum-window acceptance is claimed. The two separately recorded confined
spawned-Worker tests do not involve WebView/native picker and are not substituted
for this GUI record.
