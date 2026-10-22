# Delta checkpoint integration: native acceptance — 2026-10-22

This scoped acceptance belongs to [PR #702](https://github.com/prisena/prisena/pull/702),
P3b-3b in [the migration plan](../TABLE_FORMAT_PLUGIN_PLAN.md). It accepts local
checkpoint/base-plus-tail metadata Open through the generic plugin path. Delta
data-file Preview/SQL, the Iceberg plugin, historical feature reconciliation and
combined P4–P8 acceptance remain required.

## Tested source and executables

The primary checkout was clean at `b753ff938a4415bbfd2c86d82a5a21edbe9ddc33`.
Subsequent acceptance/ledger edits are documentation only. The paired app was built
with `PRISENA_BUILD_CONFIG=build-configs/delta-development.json CARGO_BUILD_JOBS=2 bun run app:build --debug --bundles app`,
using the repository's normal profiles and shared target. Its selected plugins
were Delta and Parquet; Query, Generate and Query test controls belong to the
selected Parquet control, not to Delta.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `Contents/MacOS/prisena` | 101425496 | `56993cb2a86b245284e528f60355dc56d3abfce5a0a506ec41aabe423120be72` |
| `Contents/MacOS/prisena-default-worker` | 160184160 | `f6c9d581af9023c46398c057075edf4896bc8b9efde2a5d8550b69327407c73b` |

Native computer use launched this exact bundle. Host PID 23606 had parent 1;
Delta Worker PID 23745 had parent 23606 and connection epoch 1.
Parquet Worker PID 30738 had the same Host parent and connection epoch 2.
LaunchServices
provides no retained shell exit status for this launch.

## Disposable sources

Canonical sources and deliberately modified copies were placed under
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-p3b3b-native-anhg66d5`.
No tracked source was mutated during native checks. The initial 33-file inventory
is `/tmp/prisena-p3b3b-native-inputs.json`; later JSON 10 has its own inventory.

The canonical `test-data/delta-checkpoint-v2` has five reproducible files:

| File under table root | Bytes | SHA-256 |
| --- | ---: | --- |
| `_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json` | 24074 | `66a998fdf0bf004164cadea4efc07707ce88ac8bf6bb473ffdb3289cf2ce0b6c` |
| `_delta_log/00000000000000000009.json` | 547 | `129d74d92434be1cb29baf0eac8a6dce27be19e1f4f29cc758b6b84ec0bebdef` |
| `_delta_log/_sidecars/state.parquet` | 27102 | `8b6a8a8ee3b35e9469cdb4c6254f23511b2919d87b25ac555d27203a067207f2` |
| `region=east/part-base.parquet` | 1386 | `bebbcd9548ee8b4044b0ea113b32b19d5ad65d4bd088e365dcd9fe6d2741fd2d` |
| `region=west/part-tail.parquet` | 2197 | `0586ebd999e6d40d5e9bac0489a9b17e2bbd885b2fad6a3b3f79a764101cea8f` |

The writer-only ignored `write_disposable_delta_checkpoint_fixture` helper
creates/verifies this source; actual Worker recordings are captured by
`record_browser_mock_payloads`. Neither helper admits a stock reader for
untrusted input. The two data files are fixture content; metadata Open never
acquires them as row sources.

Other disposable roots retain JSON-only history, change an Add tag map to
`empty: ""`, `literalNull: "null"`, `nullValue: null`, use checkpoint/tail Versions
9007199254740992/9007199254740993 with a literal C1 character in commitInfo,
or damage the sidecar's initial PAR1 magic without changing its declared length.

## Native observations

- The canonical root opened Version 9 from checkpoint 8 plus JSON 9: two active
  files, one actual JSON commit, eight checkpoint action records and two recipe
  members. The measured metadata-source count is 51723 bytes (50.5 KiB).
  Checkpoint bytes are 51176; captured tail bytes are 547. Common source facts
  omit file-size/modification facts and retain the publication's Opened time.
- Checkpoint base identifies the V2 JSON root and its one Parquet sidecar.
  Member #1 shows two checked rows in one batch/Row Group, 12 Column Chunks,
  22 Pages and 21.8 KiB decoded payload/header bytes. The real unprojected path
  `add.stats_parsed.numRecords` is listed as unread evidence. Original member
  Bytes begin PAR1; navigating to offset 16384 fetches a further window and
  displays the captured byte `0x6B` at file offset `0x4000`.
- Transactions show `fixture-writer` at signed value −2; Domain actions show
  `fixture-domain` removed, both linked to actual JSON 9. History contains the
  actual Version 9 WRITE only, without inventing checkpoint commit history.
  File #0's Add Version is not established; File #1 records Version 9. The
  two file sizes/physical-record counts remain declarations, not row reads.
- Reopening the unchanged root yields a distinct Opened time and the same
  Revision `rev·delta-replay-v1·14f360b79675f92064eecd3a3ab4b16428343826c71529fb2fcfdec1ace1877b`.
  Appending disposable JSON 10 (Remove west Add plus DELETE commitInfo,
  168 bytes, SHA-256 `994ae97cba8d5f1617218f70732d57c811b80fd4ee5d666fd8fde1abf18038ff`)
  leaves the old Version 9 Tab's two files intact. Explicit Open Latest
  publishes Version 10, one file/two tail commits and Revision
  `rev·delta-replay-v1·5d66b9e3d1776b10071809c131a480a7e0b0dbc6db9c07bfa2ff4b47c9371cd9`.
- Moving the selected sidecar to a held filename still permits an additional
  member Bytes window through the retained Session. A fresh Open Latest
  refuses `sourceTreeNotFound (source)`. Restoring the original file and
  clicking Retry succeeds at Version 10, with the newly observed witness
  bound to Revision
  `rev·delta-replay-v1·f16c181c87946f6426f0c4fc145dd2b5c98a336840e158a37dd8fa1db6a86e51`.
- The declared-value catalog distinguishes empty string, string `null` and
  NULL with explicit types. Full value pages likewise show source type
  `string` versus `null` despite both representations spelling `null`.
- The large-version source displays selected Version 9007199254740993 and
  checkpoint Version 9007199254740992 exactly. Its History link successfully
  opens that exact retained JSON log and then Bytes through the WebView.
  The literal C1 character triggers exact captured-byte presentation for its
  549-byte original JSON rather than a rewritten source-text claim.
- The damaged sidecar refuses `deltaInvalidMetadata (checkpoint-physical)`
  with the plain PAR1 framing diagnostic. The Delta Worker remains Ready;
  subsequent valid JSON-only Open succeeds at Version 1 with one active
  file and two commits.
- The disposable Parquet control opens 6000 rows, with Preview showing rows
  0–49. `SELECT COUNT(*) AS row_count FROM data` succeeds with 6000,
  four plan phases and 255 metric observations on six operators. One earlier
  GUI input attempt lost the first two letters before Run; that malformed
  `LECT` statement failed planning and is excluded from the successful
  control. The corrected statement was visibly verified before Run. No new
  live Parquet Page Bytes check is claimed.

## Resource release and presentation limits

At initial Open, lsof found no disposable-source descriptors in the Host. The
Delta Worker held its root, checkpoint JSON, selected sidecar and JSON 9;
there were no data-file descriptors.

Before closing Tabs the Host held no source descriptors, the Delta Worker
held 29 and the Parquet Worker one. Closing all nine source File Tabs
(including the refused-source Tab) releases every Delta descriptor while
both completed Parquet Runs remain. The successful Run still displays 6000
and its Profile, and the Parquet Worker retains one source descriptor.
After closing both Runs, the same three live PIDs have zero disposable-source
descriptors. Native Quit then leaves Host 23606 and Workers 23745/30738
absent. This is observed process termination, not a shell exit-status claim.

The Browser Mock presentation check uses actual recorded Worker replies and
separate System/Light/Dark views, including actual 400×270 Bytes/transaction
viewports. The Bytes page retains scrolling and further-window navigation;
the final browser console has no warning/error records. Temporary panel/theme/
viewport changes were restored and the test tab closed. These are presentation
checks, not native parsing, confinement or source-lifecycle acceptance.

The native app retained System appearance and all three panels visible;
its final state was the empty Start page. No new
native minimum-frame, in-capture GUI cancellation, Worker-loss, Explorer,
Generate or full historical format matrix is claimed by this scoped record.
The GUI checkpoint sample is a V2 JSON root with an actual checked Parquet
sidecar. The separately spawned confined-Worker test also opens a V2 Parquet
root; that does not turn the second topology into GUI evidence.

Local proof files are `/tmp/prisena-p3b3b-native-*` and
`/tmp/prisena-p3b3b-browser-*`; they remain temporary evidence, not product assets.

## Automated verification and independent review

At the tested source, locked workspace tests with explicit
`prisena-delta/checkpoints` passed 1384 tests/24 ignored; rustfmt and strict
workspace all-target Clippy passed. Wire verification matched 98 schemas and
both generated TypeScript outputs. All 22 Worker selections passed their
tests/strict Clippy and dependency/SDK/native/writer gates. Frontend checks
passed 2395 Bun tests, build, 13 selections, plugin/mark/import checks and
engine-free Host checks. All 661 external package/version/source/checksum
identities are unchanged; the lock change adds one local crate edge.

Focused checks passed 27 native-plugin tests, 17 SDK tests, 43 Delta-only Worker
tests/11 ignored and 72 affected frontend/recording tests. The explicitly run
Bun JSON.parse/stringify interoperability gate also passes actual Host raw/Bytes
requests for Version 9007199254740993. The real Worker re-recorded 45 retained
projections across nine Functions, zero result rows and no Delta Query.

The extra broad `spawned_worker` filter ran nine ignored tests against the exact
bundled Worker: all eight intended integration tests passed, including confined
checkpoint/sidecar capture, retained Bytes after member removal, owner release
and subsequent V2 Parquet Open. The ninth, independent resource-pressure probe,
failed before opening its fixture because `PRISENA_RESOURCE_PRESSURE_FIXTURE`
was absent. [BUILD.md](../BUILD.md) documents that opt-in prerequisite. The
aggregate command therefore exited 101; it is not recorded as a passing full
probe run or a product failure. Its log is preserved at
`/tmp/prisena-p3b3b-spawned-worker.log`.

Initial independent Standards review found two P2 evidence/identity issues and
one P3 guide mismatch; Spec review found one P2 null/string distinction issue.
The final implementation corrects provenance, mints canonical decimal private
log identities, keeps explicit value types and updates the byte-read contract.
Both independent implementation rechecks have zero remaining findings.
The source-bound acceptance/ledger documentation increment receives a separate
Standards/Spec recheck before exact-head publication and merge.
