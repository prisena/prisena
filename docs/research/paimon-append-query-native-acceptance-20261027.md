# Paimon finite append Query native acceptance — 2026-10-27

This record qualifies the finite ordinary append Query profile at
`ed2a12034fbd583321effe610e13092cf977c6d8`. It does not qualify Preview,
primary-key/MOR rows, additional schema/codec profiles, release distribution,
remote reading or the complete P0–P6 goal. The earlier
[component record](paimon-append-query-component-verification-20261026.md)
retains its own source and narrower measurements. The accepted shared owner is
`RetainedValueOwner`, subsequently numbered ADR-0222; the tested source predates
that documentation renumbering.

## Source and artifact binding

The actual debug application was built from a clean `ed2a1203` checkout with
`build-configs/paimon-development.json`, selecting Parquet and Paimon, Query,
Generate and the existing Query test controls. No source or executable changed
during this acceptance. The runtime descriptor exposes Paimon's actual
`paimon.recognize`, `paimon.open`, `paimon.page` and `paimon.query` functions.
The build identity is `5c2d74848b122d51`.

| Artifact | SHA256 |
| --- | --- |
| Normal and bundled Worker | `fb6bd489063e68e14df23f3d2a29664b916dffb8366c455dc80bfda7927a5f5a` |
| Normal and bundled Host | `7251789e61c05066f885edc9500d675c7490802da251781a07f31281dea7d2ad` |
| Source/artifact/C binding report | `9efc19cd8d5541766939e5c224aea26095f5eff01be4bc2ef320a19f3d05c87e` |
| Automated check summary | `bf03d15d087f7ce8956fdb6357a4ce0938f70593faf7b6531c1199396cec33ea` |
| Native evidence index, 74 files | `ed1cb6956d29845d3e78ed8cf36f3c6e72b44a3f00fe03e2caf61cab4b6893a8` |

The binding report is
`/private/tmp/prisena-paimon-canonical-app-binding-634ep1yp/report.json`.
It joins actual compiler JSON, dependency files, fingerprint metadata and Git
blobs for 140 local Worker sources and 84 local Host sources, the unchanged 718
external package records, the admitted static C archives, and the normal/bundled
binary pair. The final Host compiler stream is `cargo/038.stdout.log` in the
check directory below. This is a local debug artifact qualification, not a
claim that a release or independently rebuilt binary is identical.

## Automated scope

`/private/tmp/prisena-paimon-canonical-query-qa-5_llihlc/passed.json` retains exact
commands, features, elapsed times, ignores and log hashes. Its 721 counted test
passes include repeated feature-mode tests and ten actual spawned checks:

- SDK default/all-features: 136/138; default Worker: 43; all-eight-plugin Query
  Worker: 206; Query package: 75; native Paimon default/test-support: 56/57.
- Ten actual spawned checks: Host shutdown, confined Paimon metadata, seven
  Parquet cases and confined Paimon Query. The latter verifies real rows,
  Required data-source refusal and recovery in the same Worker process.
- Workspace all-target check/strict Clippy, SDK all-feature strict, all-eight
  Worker strict, Query strict, both native strict modes, formatting, generated
  plugin/wire checks, eight engine-free Host graphs and import boundaries pass.

The explicitly ignored tests remain ignored except where named spawned commands
execute them. This is not a full-workspace-test or full selection-matrix result.
The original command 19 proxy was stopped before Cargo began when coordinating
heavy queues. Its preserved interruption is not a test failure or a pass;
actual replacement `19b-query-all-target-strict` passed with `--jobs=1`.
The official frontend/sidecar/Tauri build commands all passed; their summary is
`app-build-commands-passed.json` (SHA256
`20b2135dcc5a07e31be312db0e8960aa0b6a13069527765154070a95dd224037`).
The preceding unchanged frontend source also has 2,405 Bun passes and the 20
selected-bundle profiles recorded in the component record.

## Actual native observations

The isolated application was `Prisena Paimon Probe.app`, bundle identifier
`app.prisena.paimon-probe-20261026`. Disposable byte-exact copies of the append,
partitioned and empty reference tables and the canonical Parquet file were
prepared under `/private/tmp/prisena-paimon-append-native-fn3b1x53`.
`/private/tmp/prisena-paimon-append-native-context.json` records their 29 original
file hashes, the reference oracle hash and the artifact binding. Canonical
repository fixtures were never modified. The metadata page still labels its
logical row count as unmeasured; rows below come from actual Query execution.

| Run | Actual observation |
| --- | --- |
| 1 | Ordered `SELECT *`: 11 rows in 45 ms; original logical field order, NULL/empty strings, repeated rows, INT32/INT64 extrema, `9007199254740993` and Unicode `中🚀` retained |
| 2 | Four real source scans through scalar subqueries/self-join: total 11, filtered id=7 count 3, joined count 9; 79 ms |
| 3 | Filter id=7 then LIMIT 2: two duplicate `(7, abcdefg)` rows; 19 ms |
| 4 | `DELETE FROM data`: failed read-only statement admission; 10 ms; no successful Results |
| 5 | Ten-table cross-join COUNT: observed Running, user cancellation, terminal Canceled at 9.24 s with labelled partial metrics and no rows |
| 6 | Same Worker and original Session after cancellation: COUNT=11; 21 ms |
| 7 | Group by manifest partition field `p/name`: NULL=3 and literal `x/y%:`=3; 42 ms |
| 8–9 | Schema-only table with no Snapshot: typed four-column zero-row result in 16 ms, COUNT=0 in 22 ms |
| 10 | One disposable data byte changed after Open: fresh COUNT failed `sourceChanged (paimon-query)` in 9 ms; prior Run 1's 11 rows remained readable |
| 11 | Exact original data bytes restored without rewinding mtime; Open Latest acquired a new Revision/Session, COUNT=11 in 21 ms |
| 12 | Existing Parquet inspection/Preview remained available; native COUNT=6,000 in 27 ms |
| 13 | Another actual ten-table Paimon cross-join COUNT reached Running; ordinary Cmd+Q exited the application and both Workers, removing both scratch directories |

A supplemental reopen of the same exact binary pair expanded the DELETE
failure details on the schema-only table: `queryPlanningFailed (sql)` in 15 ms.
Its own Host/Worker identities and normal-Quit process/scratch absence are also
recorded. The raw UI returns this bounded category rather than a detailed
statement-policy error message.

Run 1 exposed four actual plan phases and nine metric observations from the
executed SortExec/StreamingTableExec plan. Run 2's Profile exposed four source
scans, residual filters and the actual HashJoin. No plan or metric was supplied
by a browser mock. The Paimon process stayed PID 27113 across cancellation,
recovery, source refusal and fresh-Session recovery; Host PID 22397 and the later
Parquet Worker PID 35382 are bound by command path, birth time, parent, arguments
and executable hashes in the native process records.

At 400×270, actual native results were checked in System, Light and Dark modes;
the count and type remained visible, and focus remained visible in Dark mode.
System appearance and 1440×920 were restored. The permitted AppleScript action
was limited to resizing/readback of this isolated app's named `Prisena` window.
An earlier front-window attempt read an unrelated 66×20 app window and did not
resize the main window; its unchanged screenshot is retained, not counted as a
successful size check. The successful named-window readbacks were 400×270 and
1440×920, with matching 800×540/2880×1840 Retina screenshots.

## Session and shutdown evidence

Closing all five File Tabs while retaining their Runs left the 35 source FDs
held by those Sessions. Closing Runs 2–12 left only Run 1's ten original append
source FDs, with its full 11-row encoded result still readable. Closing Run 1
released all source FDs; both idle Workers remained healthy. This distinguishes
Run retention from File Tab presentation lifetime.

The final new Run 13 tested normal Quit during actual Paimon execution. The
first post-Quit process observation found Host 22397, Paimon 27113 and Parquet
35382 gone and both recorded scratch paths absent. No signal or force-quit was
used. This is shutdown evidence, not a claim that Run 13 published a terminal
Canceled result.

Full AX, screenshots, SQL, file mutation/restoration, exact process and FD
records are indexed at
`/private/tmp/prisena-paimon-append-native-evidence-H0HOCz/index.json`.
The index independently records all screenshot formats and dimensions.
The [earlier generic cancellation diagnosis](paimon-query-lifetime-native-regression-20261026.md)
retains the pre-existing filtered NestedLoopJoin failure and its baseline
reproduction; this successful unfiltered Paimon cancellation does not relabel or
resolve that different query shape.

## Remaining stages

This source passes the finite append Query native gate. Its frozen source
funding and requested-Layout qualifications remain bounded to the profile and
cohort in the component and binding records; they are not an RSS bound or a
universal physical codec/type guarantee. Preview still needs the qualified shared
encoded-result ownership seam and its own original P/W/Job/native gates.
Primary-key merge/sequence/row-kind/delete/DV/schema evolution and final combined
acceptance remain required by the [Paimon plan](../PAIMON_PLUGIN_PLAN.md).
