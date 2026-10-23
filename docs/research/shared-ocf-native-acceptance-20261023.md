# Shared OCF handoff: native acceptance — 2026-10-23

This scoped regression belongs to [PR #705](https://github.com/prisena/prisena/pull/705)
and the shared OCF prerequisite in [the table plan](../TABLE_FORMAT_PLUGIN_PLAN.md).
It accepts the existing Avro native adapter through the moved shared reader.
Complete-record admission for Iceberg, the Iceberg plugin and Delta row stages
remain required. The [integration record](shared-ocf-integration-proof-20261023.md)
records the separate automated gates and unchanged source/dependency policy.

## Tested source and executables

The app was built from clean `b26b9dab773286b156bef7a702271af12e88deec` with
`PRISENA_BUILD_CONFIG=/tmp/prisena-ocf-native-selection.json CARGO_BUILD_JOBS=1 bun run app:build --debug --bundles app`,
using the normal profiles and existing shared target. The temporary v2 selection
compiles Parquet, ORC, Avro and Delta; Query is enabled, with the existing
Parquet Generate/Query test controls. The build exits 0 in 316.07 seconds and
leaves the tracked worktree clean. Later acceptance edits are Markdown only.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `prisena` | 101446072 | `16cbcb840aa4e38e63b193cb8e675df6c08fef7ca0dad4dbd7e21951a42f2b97` |
| `prisena-default-worker` | 166953184 | `4244bc2141b994ab6c9d88b213254a55553d96e858d7652f079fe45475cae5a4` |

Native computer use opens this exact bundle. Host PID 98278 has parent 1;
Avro Worker 98318 and Parquet Worker 98419 both have Host parent 98278.
ORC/Delta compile in this selection but are not started by this scoped smoke.
Both executable hashes are rechecked unchanged after Quit. LaunchServices
supplies no retained shell exit status; process absence is the observed fact.

## Sources and observations

The disposable root is
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-ocf-native-upy520e9`.
Its complete nine-file inventory is `/tmp/prisena-ocf-native-inputs.json`.
The two actually opened sources are:

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `rich.avro` | 64203 | `231b1ef730be84b2af5369d7ed525d00339a111ca79f3a5e2dd5bf3d70f16d17` |
| `prisena-demo.parquet` | 346300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |

The rich source was reproducibly generated through Avro's unchanged example:
1025 rows, five records per Block, Deflate and 15 fields. The preserved API's
separate full CLI scan returns 1025 rows in two batches/205 Blocks with SUM(id)
525825. No tracked fixture is replaced.

- Explicit Avro Open shows 1025 declared records, 205 Data Blocks, a 26-node
  writer-schema graph and Deflate. Read rows on Sample rows produces the real
  first window 0–49 of 1025, with all 15 fields, including nested collections,
  dense union, decimal, binary, date/timestamp and nullable values. This window
  alone does not claim full-record validation.
- The visibly verified SQL
  `SELECT COUNT(*) AS n, SUM(id) AS sum_id, SUM(nested.n) AS nested_sum FROM data`
  succeeds with 1025, 525825 and −525825. The executed plan is the real
  StreamingTableExec with projection `[id, nested]`, under four plan phases;
  the native Profile shows 223 metric observations on seven operators.
- Explicit Parquet Open shows 6000 rows and native Preview 0–49 of 6000.
  `SELECT COUNT(*) AS n FROM data` returns 6000; its Run offers four plan
  phases and displays 255 Profile observations on six operators.

## Resource release

The Host holds no disposable-source FD at every recorded live stage. Both
Workers hold one each while File Tabs and completed Runs are present. After
both File Tabs close, the same three PIDs remain and each Run still holds its
source FD. The retained Avro Run still displays 1025/525825/−525825 and Profile;
Parquet still displays 6000 and Profile. Closing both Runs returns to Start.
The same live Host/Workers then have zero source descriptors, before Quit.
Native Quit leaves PIDs 98278/98318/98419 absent.

Actual records are `/tmp/prisena-ocf-native-process-{sources-open,files-closed-runs-retained,all-tabs-closed,after-quit}.json`.
The final verification asserts identical live PID sets, FD vectors
`[0,1,1] → [0,1,1] → [0,0,0]`, an empty post-Quit process set and unchanged
executable lengths/hashes. This tests real native Session/Run ownership; it is
not producer-only drain, RSS or a fabricated exit-status claim.

## Scope limits

The app retains System appearance and its existing panel layout; no appearance
change or new light/dark/minimum-window check is claimed. This smoke adds no
new cancellation, source-change, Worker-loss, SQL-refusal, Generate or remote
matrix. It does not accept a CompleteOcf capability, new schema/decoder/error
resource admission, Iceberg semantic parsing or table row support. Those require
their own complete source/profile/constructor/lifetime and native gates.
