# Local Delta JSON metadata acceptance — 2026-10-22

This records P3a of [the table migration](../TABLE_FORMAT_PLUGIN_PLAN.md),
[PR #698](https://github.com/prisena/prisena/pull/698). It is intermediate
metadata-only delivery. Checkpoint decoding (P3b), Delta rows (P4), Iceberg
and final combined acceptance remain required. This record does not promote
Delta into the default product or establish distribution/remote acceptance.

## Source and paired application

All implementation checks and native observations below bind to
`00168e0ede9dad376177314add103647600fc605`. The later acceptance-ledger commit
changes documentation only. The primary checkout was clean at that source.

`PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run app:build
--debug --bundles app` built a debug Host with an optimized Worker sidecar.
The actual startup line admitted plugins `[delta, parquet]`, build
`31e1ee56e4920128`. This build identifier is not asserted to identify the Git
commit; the executable hashes and tested source do that here.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `Contents/MacOS/prisena` | 101425496 | `e41e0d9f9d9c8ca14036e98b1c6ba4525715745aa0b488ff652ebbfe561c559c` |
| `Contents/MacOS/prisena-default-worker` | 159390112 | `40cac3ae613261254852e2aa7f5d1f836723f7dc284ba38f155bd00c913e2b58` |

A prior empty Avro test instance (PID 12632) was still present when computer
use first selected the application. It was quit before acceptance. The
verified new Host was PID 30771; the new Delta Worker was PID 31123, parent
30771, epoch 1. The later Parquet Worker was PID 31820, parent 30771, epoch 2.
Only this paired application supplies the following native evidence.

## Disposable inputs

The real Worker helper generated and verified canonical
`test-data/delta-json-v1`, with two JSON commits and two real Parquet files.
Native testing used copies under
`/private/tmp/prisena-delta-native-smoke-pf1jiux1`; canonical files were not
modified. Initial relevant bytes/hashes were:

| Member | Bytes | SHA-256 |
| --- | ---: | --- |
| `_delta_log/00000000000000000000.json` | 1055 | `a689b64773af35e8b2a0389d0280a39be0691935db5e8dd97e27aec877601308` |
| `_delta_log/00000000000000000001.json` | 23903 | `d8ba61a1aa5feb30479bc3e9d68372cac9d9b012970ecbbdfbc6c9c434b7c6d2` |
| `region=east/part-00000.parquet` | 1089 | `3d69207cd17dc90e4a73aa7522a3c5fa7ab4f4091bca61e4ffd6e60338672680` |
| `region=west/part-00001.parquet` | 2197 | `0586ebd999e6d40d5e9bac0489a9b17e2bbd885b2fad6a3b3f79a764101cea8f` |

The duplicate-key copy inserts an equivalent escaped `pr\u006ftocol` key
alongside `protocol` in the first action. That commit is 1115 bytes,
SHA-256 `9e324ee0736a935e70c017a880f56cca9ccfd843c243f26f663cf4cb5e79383d`.
The checkpoint-required copy omits JSON commit 0 and has a zero-byte canonical
Version 1 checkpoint filename: its payload is deliberately not claimed valid
or decoded. A separate Parquet regression copy is 346300 bytes,
SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.

## Actual native observations

- Canceling the Delta native directory chooser returned to Start, with no
  Opening Tab/Session and availability still saying formats start on use.
  An early navigation attempt selected the previous smoke folder and was
  refused as an unselected source; it is excluded from semantic acceptance.
  Subsequent choices explicitly verified the native path field and resolved
  directory before pressing Open.
- Opening the valid root through **Delta Lake table** published Version 1,
  one surviving Add reference and two captured JSON commits, 24958 log bytes
  (displayed 24.4 KiB). The common tooltip/Properties omitted file size and
  source modification time; publication showed its own Opened time.
- Schema retained root, `id`, `label`, `region`, `score`. History retained
  Version 0's declared WRITE timestamp (2025-01-01 00:00 UTC) and Version 1's
  MERGE with an explicit absent timestamp. Files and the lazy Files Outline
  led to File #0, `region=west/part-00001.parquet`, declared 2197 bytes and
  three physical records. These are declared metadata, not observed rows.
- Raw log windows were 0–1055 for Version 0 and 0–16384 / 16384–23903 for
  Version 1. The stats window was 89 bytes and retained `numRecords:3`,
  min/max id 3/5 and null counts. Metadata presented the long configuration
  value as unavailable in a cell with original log access, not truncated
  evidence. Delta exposed no Preview or Query action.
- Two independent Opens of the unchanged recipe had the same Revision,
  `rev·delta-json-v1·de3a885f1ec7c331af0514d2013dc7046de86acbff07ed013852f5329915c1b2`,
  and distinct Opened times. Acquisition IDs and publication clocks did not
  change source identity.
- The test process then externally created JSON commit 2 in the disposable
  root: a Remove of the final active Add and DELETE commitInfo. Its 212 bytes
  hash to `876c2022a3c7d57a6618506c275dcea1bb2a4cd3177dd87046cad879ddb602db`.
  Existing Version 1 metadata remained at one active file/two commits. Open
  Latest alone published Version 2, zero active files/three commits, Revision
  `rev·delta-json-v1·f1e6f4c5b5ce698a528fe02e88a924a07b97fbf3339b11c381145af63ae0642b`.
- Moving required JSON commit 0 out of that root left its already-published
  Schema readable. A fresh Open Latest failed `deltaInvalidMetadata` with
  “Delta Version 2 requires missing JSON commit 0”; it did not fall back.
  Restoring the same bytes changed the actual member witness. A later fresh
  Open succeeded with Revision
  `rev·delta-json-v1·0d0f8c461352207882e4bc26519768913ff9cd06f5ddb955ae73d3685ef9a047`.
- The escaped duplicate-key directory failed `deltaInvalidMetadata` at action
  JSON byte 71. The checkpoint-dependent directory failed `deltaUnsupported`
  with the explicit checkpoint-replay requirement. Delta stayed Ready; no
  manual Retry was needed for the subsequent valid Open.
- A native Explorer Root on the disposable parent listed the table folders.
  The valid folder's context menu offered Open/Open Fresh/Open Fresh to Side;
  **Open** obtained Version 2 from that exact directory without another
  chooser. A directory row's ordinary click/disclosure expands it; acceptance
  used its actual Open action.
- Parquet in the same app opened the canonical-copy 6000-row, 12-Row-Group
  source and its Preview. `SELECT COUNT(*) AS n FROM data` succeeded with
  `n = 6000`, four plan phases and 255 real metric observations. This is a
  Parquet regression, not Delta row acceptance.

## Release, appearance and limits

At the first Delta Open, `lsof` found the held root and two selected JSON
members, with no held data-file FD. Before final closing, the same Delta
Worker held root plus commits 0/1/2; the Parquet Worker held its source file.
Closing the Delta and Parquet File Tabs left Delta with zero fixture FDs;
the still-open completed Parquet Run continued holding its source. Closing
that Run and the Explorer Root left the same live Host and both live Workers
with zero fixture FDs. Native Quit removed all three PIDs, and the launched
Host process exited 0. This does not substitute signal-zero probes for
liveness: the recorded `ps` observations and successful `lsof` snapshots bind
these claims.

Native System, Light and Dark presentation was inspected; System was restored.
Browser Mock additionally exercised the generic Schema/History/Files/Metadata
and file pages at its normal viewport, and Schema at an actual 400×270
viewport. Separate decoder tests reconstructed the recorded long log across
its continuation. The small Schema remained scrollable;
the temporary viewport and System setting were restored. The native resize
attempt did not establish a measured minimum frame, so **400×270 evidence is
browser presentation only**. No new native minimum-frame claim is made.
An initial dev-server hot reload during generated-output checks emitted a
layout-projection error; a fresh reload after those checks had no new warning
or error. Native startup had an IMK mach-port system line; stderr is not
claimed empty. Native Worker loss/Retry and in-capture GUI cancellation were
not repeated for Delta; relevant automated cancellation, lifecycle and
confinement gates below are separate evidence.

Screenshots and raw local observations were saved under
`/tmp/prisena-delta-native-*`; fixture/executable inventory is
`/tmp/prisena-delta-native-inventory.json`. The temporary browser Tab and its
verified Vite process were closed after browser checks.

## Automated checks at the implementation source

- Rustfmt, complete locked workspace suite (1201 passed, 24 ignored, including
  doctests), strict all-target workspace Clippy and wire check passed.
- Delta leaf default and engine-unified IndexMap graphs each passed 26 unit
  tests, the immutable-JSON compile-fail doctest and strict Clippy. Independent
  allocator regressions cover low-occupancy objects, strings/arrays, map growth
  and clones; policy allowances are not RSS measurements.
- SDK table-input tests passed 15 focused tests; runtime source tests passed
  13. Two independent SDK resource-accounting findings were fixed and reviewed:
  listing scratch is separately reserved and final listing capacity is
  independently remeasured.
- All 22 Worker feature modes passed their tests and strict Clippy, with
  native plugin/SDK/generator tests and dependency gates. Six real spawned
  Worker tests and the confined source mechanism's 37 checks passed.
- Frontend: 2390 tests, build, all 13 bundle-selection profiles, plugin
  generation, semantic marks, 18 import-boundary tests and engine-free Host
  graph passed. Real Delta Worker recording contains 12 retained projections,
  zero rows windows and no Query; generated validators and decoder/fixture
  consistency tests passed.
- Initial matrices and a Worker build hit their disk guards. Completed task
  test executables and prior task/finished Worker incremental caches were
  inventoried and removed; the complete final affected commands passed after
  restart. No source or lockfile was changed to reduce the checks.
- Fresh independent Standards review found no hard violation and two optional
  maintainability suggestions; independent Spec review found no actionable
  issue. Their separate reports are on
  [the PR](https://github.com/prisena/prisena/pull/698#issuecomment-6332627280).
