# Checkpoint leaf: native JSON regression — 2026-10-22

This scoped regression belongs to [PR #701](https://github.com/prisena/prisena/pull/701),
P3b-3a in [the migration plan](../TABLE_FORMAT_PLUGIN_PLAN.md). The optional pure
checkpoint entry has unit acceptance; this application still uses JSON-only Open.
Native checkpoint capture/closure, Documents and acceptance remain P3b-3b.
Delta Preview/SQL, Iceberg and combined acceptance remain required.

## Tested source and executables

The primary checkout was clean at `a8babc313a547991580bd906d18c7d91e9f514db`.
The later ledger changes documentation only. The application was built with
`PRISENA_BUILD_CONFIG=build-configs/delta-development.json CARGO_BUILD_JOBS=2 bun run app:build --debug --bundles app`.
Its selected plugins were Delta and Parquet.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `Contents/MacOS/prisena` | 101425496 | `8f9ac3798fb27b72252ad051666b225349fcdf656e5ae326a8f46e377e6ee986` |
| `Contents/MacOS/prisena-default-worker` | 159467248 | `385395eb97c7f67277f7ae97a6390c7e2a5d4ccfb7fbaf5943b55555075daede` |

The exact bundled app was launched through native computer use. The Host was
PID 332, parent 1; Delta Worker PID 469, parent 332, connection epoch 1;
Parquet Worker PID 1582, parent 332, epoch 2. This LaunchServices launch had
no retained shell exit status.

## Disposable sources

Copies of canonical `test-data/delta-json-v1` and the canonical Parquet file
were placed under
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-p3b3a-native-qpw_abmu`.
No tracked fixture changed. The initial inventory, all 17 file sizes/hashes,
is `/tmp/prisena-p3b3a-native-inputs.json`.

The valid root's JSON 0/1 were 1055/23903 bytes, SHA-256
`a689b64773af35e8b2a0389d0280a39be0691935db5e8dd97e27aec877601308` /
`d8ba61a1aa5feb30479bc3e9d68372cac9d9b012970ecbbdfbc6c9c434b7c6d2`.
The duplicate-key copy adds an equivalent escaped protocol key to the first
action (1115 bytes,
`9e324ee0736a935e70c017a880f56cca9ccfd843c243f26f663cf4cb5e79383d`).
The missing-configuration copy removes that required metadata field from
JSON 1 (1035 bytes,
`025571f74fb99944007e33f733c75865ae87e00cf86cf48bc49da7b5354c295d`).
The checkpoint-required copy omits JSON 0 and supplies a zero-byte Version 1
checkpoint filename. Its body is deliberately invalid and is not checkpoint
decoder acceptance.

## Native observations

- Canceling the Delta directory chooser returned to Start without a Session
  or Worker. A later explicitly verified valid directory opened Version 1,
  one active Add, two commits and 24958 captured JSON bytes (24.4 KiB).
  Common source facts omitted file size/modification time, retaining the
  publication's Opened time.
- Schema showed root/id/label/region/score. History showed WRITE at Version 0
  and MERGE at Version 1 with its absent timestamp explicit. Files/File #0
  showed `region=west/part-00001.parquet`, declared 2197 bytes, three physical
  records, west partition and dataChange. These remain declared metadata.
  Metadata showed protocol 1/2 and bounded long-value presentation.
- Version 1's raw windows were 0–16384 and 16384–23903. Delta had no Preview
  or Query action. Its initial Revision was
  `rev·delta-json-v1·a5c8626efc9f0ed8cc707f17eb225e0058c2ecc42e95cc1c652deced4ecf11a5`.
- Escaped duplicate keys failed `deltaInvalidMetadata (action JSON)` at byte
  71. The missing collection failed `deltaInvalidMetadata (metadata)` with
  “Invalid Delta configuration: required collection is absent”.
  Checkpoint-dependent Open failed `deltaUnsupported (checkpoint)` with the
  explicit missing JSON 0/checkpoint-decoding-not-admitted explanation.
  The same Delta Worker stayed Ready through all three failures.
- The test then wrote JSON 2 only in the disposable valid root: Remove of the
  final west Add plus DELETE commitInfo, 169 bytes, SHA-256
  `e26c9bfdbeb020750cb134dfd36fe3a0a652927b952645d7195de6438c1416b1`.
  The existing Tab retained Version 1 and one active file. Open Latest
  published a distinct Tab at Version 2, zero active files and three commits,
  Revision
  `rev·delta-json-v1·c06eb2dbd4a828de96b534072521a1c69ec466c8cd61ef74829644ca4a413c63`.
- Moving JSON 0 to a held filename left the published Schema readable.
  Fresh Open Latest failed `deltaInvalidMetadata`, “Delta Version 2 requires
  missing JSON commit 0”. Restoring its original bytes and clicking Retry
  succeeded with a new observed member witness/Revision,
  `rev·delta-json-v1·e69ac73f37e71e30320fe2dd636dfe024ea5fad12c67a95cc715e1a7706d91be`.
- The same app opened the real 346300-byte Parquet copy (SHA-256
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`):
  6000 rows/12 Row Groups, native Preview 0–49 with 13 retained columns.
  `SELECT COUNT(*) AS total FROM data` succeeded with 6000, four plan phases
  and 255 metric observations on six operators. The executed physical plan
  and Profile were inspected. This is Parquet regression evidence.

## Resource release and limits of this record

At initial Delta Open, lsof found exactly its held root and JSON 0/1; there
were no data-file FDs. After closing the Parquet File Tab, its completed Run
remained readable and the same Parquet Worker retained its source FD.
Closing all three Delta Tabs and that Run returned to Start. Host and both
Workers were still live, each with zero FDs under the disposable source root.
Native Quit then removed all three PIDs. This establishes observed shutdown,
not a Host exit code.

System appearance and existing layout preferences were retained. No native
minimum-window, other appearance mode, in-capture GUI cancellation, Worker
loss, Explorer workflow or real checkpoint Open was newly accepted here.
The prior P3a matrix remains a separate source-bound record.

Local proof files are `/tmp/prisena-p3b3a-native-*`, including overview/count
screenshots, AX observations, paired hashes and open/retained/closed FD and
exit snapshots. These temporary files are not product assets.

## Automated verification

At `42e6ce69`, complete locked workspace checks passed 1365 tests/24 ignored,
rustfmt, strict Clippy and wire generation (98 schemas/two outputs). All 22
Worker selections passed tests/strict Clippy and dependency/SDK/native/writer
gates. Frontend checks passed 2390 Bun tests, build, 13 selections, generated
plugin/mark/import-boundary checks and engine-free Host checks.

At `a8babc31`, the diagnostic follow-up passed the complete affected workspace
again: 1366 tests/24 ignored, rustfmt, strict all-target Clippy and matching
wire generation, explicitly enabling `prisena-delta/checkpoints`. Its focused
engine-unified checkpoint suite passed 120 unit tests/one doc test and strict
Clippy. The preceding semantic implementation passed both isolated and
IndexMap graphs (119 unit tests/one doc test), native-plugin checks and the
71-test physical helper. No source pins or any of 661 external
package/version/source/checksum identities changed.

An independent semantic audit's six groups were fixed and rechecked.
Independent Standards review's missing-field diagnostic finding was fixed
with static field context and zero-allocation/real Parquet NULL regressions;
its recheck has zero remaining findings. Independent Spec review likewise
has zero remaining findings. The native observations above bind to the
final implementation, not to subsequent documentation.
