# Hudi active-metadata native qualification

Observed 2026-10-26–27 at clean source
`4fc02769b04a1475089cd5cfe41ca5ce859153c5`, tree
`38b9c9cf994035eb5e2c16b1816ec480a4d7d215`, on
[PR #764](https://github.com/prisena/prisena/pull/764).
This is the local development active-metadata Open slice of the
[Hudi plan](../HUDI_PLUGIN_PLAN.md). It admits properties, bounded active
filename declarations and selected original raw bytes. It establishes no valid
Hudi table, snapshot, active file recipe, schema, logical rows, Preview or Query.
The earlier properties-only acceptance at `c64fb874` remains separate.

## Exact source and paired artifacts

The matched debug app and Worker were built together with
`build-configs/hudi-development.json`, Rust 1.98.1, locked offline dependencies,
two build jobs, dev/test debug information disabled and incremental compilation
disabled. The preserved app bundle is byte/mode-identical to the built bundle.
The Host executable is 90,659,040 bytes, SHA-256
`e4c6b75ee9ba68b61a1372d8dae142b8ac53bad6d7e42bd34ee06c8815d57cf8`;
the bundled Worker is 383,111,632 bytes, SHA-256
`60d15763287fdd965e96caba0fee469d9420edb98251b2b4b395b9ccb9d833be`.
Its actual description names Hudi and Parquet, build identity
`5c2d74848b122d51` and `prisena-worker-protocol-v3`. Only Hudi Open/recognize
and ordinary Parquet inspection/Preview/Query/Generate are selected. This is
local development evidence; release/distribution and remote acceptance remain
separate. No engine pin or Host/Tauri permission is broadened by this slice.

Full checks use this worktree's own isolated target. An earlier attempt reused
a target across worktrees and actually selected stale local path-package
artifacts; those results and paired artifacts are explicitly unqualified.
The repair cloned only cached dependencies and cleaned every local workspace
and vendored path package before qualification. Current source-bound Cargo
artifact events and 855 local dependency files identify this worktree only,
covering 583 recorded local input paths (581 normalized files); no primary/sibling checkout input remains.
Registry/Git dependencies retain the locked graph. The source includes main's
local Paimon packages and the pure COW leaf; neither changes this Open's
raw-metadata authority. The leaf's current source gate explicitly requalifies
only the changed root-lock input, preserving its original record.

## Automated and confined process gates

At the exact clean source, full locked workspace tests pass 1,862/0 with 28
explicitly ignored; workspace/all-target strict Clippy and rustfmt pass. Bun
passes 2,406/0. Registration, wire/schema, Host dependency isolation, frontend
build, import boundaries and selected bundles pass. The full Worker matrix
executes 34 selection tests and 34 strict checks; repeated-feature totals are
2,121/0 with 319 ignored across 62 test-result groups, not distinct test cases.
Successful, proven-idle Worker lib-test executables were safely removed to
release disk space; logs and exact identities remain recorded.

The actual `hudi_spawned_worker` gate runs explicitly against the matched
preserved Worker and passes 1/0 (127 filtered, 2.97s test execution). The Host
supervises Worker PID 26635; Ready follows process confinement. Actual
nonempty v6/v8/v9 roots, 8,193-byte multiwindow raw payloads and empty markers,
source changes, unsafe members, limits, recovery and final reaping are covered.
This is an actual Host/Worker process gate, separate from GUI observations.
The [machine-readable record](hudi-active-metadata-native-checks-20261027.json)
binds exact commands, source guards, counts, log hashes and artifact identities.

## Native metadata and original-byte evidence

The packaged app uses Host PID 25850, Hudi Worker PID 32021 and later Parquet
Worker PID 50622. Disposable copies retain the exact H1 archive/fixture bindings.
A separate v6 copy adds only trailing whitespace to one real completed commit
for the raw-window boundary control; canonical tracked fixtures are unchanged.

Native Open of that v6 copy shows 2,722 original properties bytes and 14 ordered
occurrences, declared version/layout 6/1 and COPY_ON_WRITE. Its complete bounded
`.hoodie` listing and selected raw payload pages remain declarations, without
transition reduction. The 8,193-byte member has a first 8,192-byte window and a
one-byte final window. The final Code is `20`; the Bytes page shows file offset
`2000` hex and actual byte `20`, matching original source byte 8,192.

The actual v8 root shows 2,988 original properties bytes, 20 occurrences,
declared version/layout 8/2 and COPY_ON_WRITE. Its complete bounded
`.hoodie/timeline` listing retains seven original entries and six canonical
payloads. A zero-byte requested marker renders its exact empty range; a
completed payload renders original OCF magic `4f626a01` as labelled hex.
The v9 root shows 1,918 properties bytes, 19 occurrences, declared 9/2,
34 original listing entries and 33 canonical payloads. Its final catalog
window retains the last completed filename and `history` directory. All three
16-entry catalog windows are browsed, including the middle window
with clustering/replacecommit filename declarations. The final commit's 4,822
original bytes remain raw OCF hex. No OCF schema/datum or payload
semantics are admitted by displaying those bytes.

Canceling the actual Hudi directory picker returns to Start with no Session or
File Tab. Reopening the unchanged v9 root retains its same metadata Revision.
Every opened Hudi document says **Active metadata only**, with Snapshot, table
validity, logical counts, Preview, Query and Generate absent. The Properties
Tool preserves declaration labels and scope caveats. Inline original evidence
does not acquire new source authority.

## Minimum window, source changes and recovery

The actual native window is resized from 1,440×920 to 400×270 logical pixels
and read back; screenshots are 800×540 pixels. The user explicitly authorizes
AppleScript only for sizing/readback of this isolated task App. All navigation,
keyboard use, appearance changes and observations use CUA. CUA's combined
AX/screenshot operation was observed to enlarge the window; minimum evidence
therefore uses separate AX and screenshot calls, with native size readback.
With the empty Bottom Panel hidden, Overview/catalog/raw/Bytes remain reachable
by scrolling and Command-P. System, explicit Light and explicit Dark are checked
on the actual one-byte Bytes window. System and 1,440×920 are restored.

The disposable padded commit is replaced with 32,769 `X` bytes, changing source
byte 8,192 from `20` to `58`. The old document still renders captured byte `20`.
Open Latest refuses `hudiTimelineCaptureRefused` at the finite payload bound.
Removing only the disposable properties member then Retry refuses
`sourceTreeNotFound`. Restoring both exact original members and retrying
succeeds in the same Hudi PID. The new witness-bound metadata Revision changes
from `0e7d6404…` to `053472bc…`; the old document remains unchanged.
Closing both retained sessions leaves zero descriptors beneath that source on
the same live Hudi Worker, observed by Darwin `lsof`. Source-FD retirement does
not measure RSS, total process descriptors or actual Job account-zero.

## Parquet regression and final retirement

In the same packaged selection, native Parquet Preview renders 0–49 of 6,000;
`SELECT COUNT(*) AS rows FROM data` returns 6,000. The Run retains four Plan
phases and 255 metric observations on six executed operators. `DELETE FROM
data` fails with `queryPlanningFailed (sql)` and publishes no Results. A real
native test-control held Query with metrics off is canceled by Command-period;
its terminal state is Canceled and it keeps no Results. The next ordinary COUNT
returns 6,000 on the same Worker.

The existing Parquet generator publishes a new 25-row nation output in a
task-owned temporary destination. Querying that actual file returns
`COUNT(*)=25`, `SUM(n_nationkey)=300`, with 256 metric observations. Closing
the original Parquet File Tab preserves its earlier Run's Results/Profile.
All seven remaining File/Run/generation tabs are then closed. The same Host
and both live Workers retain zero source REG descriptors. These are Parquet
regressions and grant no Hudi row authority.

After the final v9 session closes, native Command-Q normally exits the App.
All three original PIDs disappear and both exact Worker scratch paths are
removed. No force termination is issued. The source/FD and scratch observations
remain distinct from total-process memory or actual Job account-zero.

## Remaining scope

The independently reviewed production capture and Document code retains
explicit per-file, aggregate, listing, path, encoder and allocation/work bounds.
Errors remain original owning failures; no source/Job runtime enters retained
metadata merely to extend a payment. The machine record distinguishes static
review, automated component/process execution and actual native observations.

The later documentation-only head merges published main `15c40d08` and fixes
the native plugin guide. Every compiled/build/wire input stays byte-identical
to the tested `4fc02769` source; all 173 published decision-directory files
remain exact. These documentation changes do not claim another runtime run.

This completes only the qualified active-metadata Open slice. The native frozen
COW recipe, checked Parquet/schema handoff, original Query P/W, real Hudi COW
Preview/SQL and correct MOR snapshot merge still require their own PRs and
source-bound acceptance. The H0–H6 goal remains active.
