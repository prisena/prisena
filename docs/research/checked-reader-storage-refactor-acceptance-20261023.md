# Checked-reader storage factoring: acceptance — 2026-10-23

[PR #706](https://github.com/prisena/prisena/pull/706) factors the existing
checked physical reader behind private metadata/column-storage seams. It is a
P4 prerequisite in [the table plan](../TABLE_FORMAT_PLUGIN_PLAN.md), building on
merged #705 `ee75e24ade0b12e508f93d2a91bc0b7955552438`. Public APIs, the 8 MiB
captured-source profile, constructor/working/lease contracts and source authority
remain unchanged. This adds no range facade, production funding bridge or Delta
row capability. Those remain later changes.

## Source and automated evidence

Tested final source is clean `07c05996c1770fc7fa2c457c070582945a179661`. Independent
Standards/Spec source reviews at pre-rebase 639acb42 each report zero remaining
findings. `/tmp/prisena-helper-refactor-rebase-equivalence.json` verifies the
original nine-file factoring diff is byte-identical at f69762be after rebasing
onto merged #705. The final source additionally fixes the private geometry
check described below.
At f69762be, the eight source/test hashes match the original frozen validation;
07c05996 changes only prepared.rs and prepared_tests.rs beyond that factoring.

- Physical mode passes 89 tests and protocol-only mode 28. Both strict
  all-target Clippy modes, workspace format and diff checks exit 0.
- Locked workspace tests pass 1404, with zero failures and 24 explicitly ignored
  opt-ins. Strict workspace all-target Clippy exits 0.
- The unchanged excluded official Delta provider baseline passes 31 tests;
  checked-data passes 48, including actual DeltaScanExec, real DV rows/global
  positions, mapping, filter/limit, pool binding and retained leases. Its
  locked offline harness uses its own normal target/profile. Strict checked-data
  Clippy and immutable core source/cohort verifiers exit 0.

Focused suites overlap the workspace/provider totals; they are not added.
Final logs/commands/results bind 07c05996 in
`/tmp/prisena-helper-geometry-gates/results.json`. Each final gate exits 0.
The earlier f69762be gates and native smoke remain historical evidence in
`/tmp/prisena-helper-refactor-gates/results.json`, not acceptance of the fix.
The earlier private-refactor implementation also passes the frozen `/tmp/prisena-checked-range-reader-validation` gates.
No frontend, wire, declaration, dependency, permission or source-pin change is
introduced; the native app hook still runs its real frontend build/no-recordings
check. This is not a claimed rerun of every unrelated frontend/Worker selection.
Unchanged macOS large __eh_frame and excluded upstream notices remain separate
from the successful strict Clippy gates.

Seven added tests check detached-footer work/checkpoint/reservation equivalence,
invalid geometry before allocations, compact columns at real >u32 origins with
explicit/implicit dictionaries and CRC, wrong origin/length refusal, zero-work
empty columns, the real shared-loader Arrow/error path and empty borrowed/owned
completion without Arrow construction. Existing allocator-overlap, cancellation,
row-position, level-alignment and retained-lease cases still pass.

## Review-discovered geometry refusal

The final Spec recheck found a P3 in the private footer-preparation seam:
comparing two `Option<u64>` results could accept `None == None` when both
`source_length - 8` and `footer_start + footer_bytes` overflowed their domains.
The public entry already rejects short files, so this did not demonstrate a
failure in the existing public/native path. The private seam now refuses each
checked arithmetic failure before comparing concrete intervals.

A dedicated three-case test first fails against the old code (one actual
failure, 88 filtered; `/tmp/prisena-helper-geometry-red.log`), then passes with
the fix. The cases cover simultaneous failure, addition overflow and subtraction
underflow, with no checkpoints, reservations, held allowance or work on refusal.
The added test raises physical/workspace totals to 89/1404. The independent
source recheck reports zero remaining findings. The fixed source receives a
fresh build and native smoke below; no old executable is substituted.

## Native build and sources

The normal app build from 07c05996 exits 0 in 155.80 seconds, leaving the tracked
worktree clean. It uses the shared target and
`PRISENA_BUILD_CONFIG=/tmp/prisena-helper-geometry-native-selection.json CARGO_BUILD_JOBS=1 bun run app:build --debug --bundles app`.
The temporary v2 selection compiles Parquet/ORC/Avro/Delta, with Query and the
existing Parquet Generate/test controls. Native smoke starts only Delta/Parquet.

| Bundled executable | Bytes | SHA-256 |
| --- | ---: | --- |
| `prisena` | 101447384 | `1d3de557c75ba6d42808addb131fb537edfb4c028b18882ad17c55f8f0020642` |
| `prisena-default-worker` | 166971296 | `9085d999e4fd23b4a2486f81a8fead88c68f449fe941255c3c8921b3de625275` |

Disposable copies live under
`/private/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-helper-geometry-native-kie11_38`.
The eight-file inventory and source hashes are
`/tmp/prisena-helper-geometry-native-inputs.json`; no tracked fixture is mutated.
Native computer use opens the exact new bundle. Host PID 19720 has parent 1;
Delta Worker 19802 and Parquet Worker 19866 have Host parent 19720. Executable sizes
and hashes are rechecked unchanged after Quit. LaunchServices supplies no
retained shell exit status.

## Actual native observations

- Explicit Delta root Open shows selected Version 9, checkpoint Version 8,
  two active files, eight checkpoint action records and two recipe members.
  Member #1 is the actual Parquet sidecar: two checked rows/one batch/one
  Row Group, 12 Column Chunks and 22 Pages. Its Bytes begins PAR1. Navigating
  to file offset 16384 obtains the further window and shows 0x6B at 0x4000.
- The Parquet control opens 6000 rows with Preview 0–49. Its visibly verified
  `SELECT COUNT(*) AS n FROM data` returns 6000, with four actual plan phases,
  real DataSourceExec and a Profile of 255 observations on six operators.
- The Host holds no source FD. Initially Delta holds four (root, checkpoint
  JSON, sidecar and JSON tail), Parquet one. No Delta data file is opened.
  Closing both File Tabs releases all four Delta FDs; the retained Parquet
  Run still shows 6000/Profile and retains its one FD. Closing the Run returns
  to Start; the same three live PIDs now have zero source descriptors.
  Native Quit leaves all three PIDs absent.

The actual snapshots are
`/tmp/prisena-helper-geometry-native-process-{open,files-closed,tabs-closed,quit}.json`.
The final check asserts identical live PID sets and FD vectors
`[0,4,1] → [0,0,1] → [0,0,0]`, an empty post-Quit set and unchanged hashes.
The app retains System appearance and its existing panels. No new appearance,
cancellation, source-change, Worker-loss, SQL-refusal, Generate or remote matrix
is claimed. This verifies affected existing callers, not a new range/data path.

## Remaining work

The private seams now let a later caller provide compact checked columns without
copying the decoder or inventing an empty captured source. The public facades
retain their shipped limits and semantics. Actual range acquisition/current-Query
funding, useful data profiles, complete metadata/DV admission and native Delta
Preview/SQL remain required, as do Iceberg and P7/P8. Separate range
work in another worktree is not part of this accepted diff or evidence.
The final evidence-document increment receives independent Standards/Spec
rechecks before exact-head publication and merge.
