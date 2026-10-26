# Session Query catalogs: scoped verification — 2026-10-26

This records the neutral binding, Document and presentation under
[ADR-0219](../decisions/0219-bind-session-query-catalogs-with-qualified-relations.md).
The generic executor receives bounded owned relations from one Session and
retains its actual TaskContext, original funding, aggregate source guard,
drain and final-account rules. It introduces no DuckDB declaration, dependency,
reader or row capability. The [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md) retains
the later application and native gates.

## Source cohorts

The original component `3a2b6fe4` started from `7c451f22`; its focused
SDK/Query/Worker results remain historical in the plan. Rebased source
`f21c4ee4d3c7cb9a618c8cb60b01772afa9864cd` includes merged P2a/P2b baseline
`3b216dc4` and Hudi compatibility fields. All seven native declarations retain
their absent lease policies and legacy Query layouts. Accepted ADR-0216/0217
bodies and the merged Host/source implementation are unchanged.

The subsequent UI-only source
`48f9af75fee6a601f8dabec8e2dbd3e0eb9413af` changes two files, six additions
and one deletion. The catalog modifier gives the relation-name list its own
scroll region; the caption and pager remain visible. Raw identifier values,
page sizes and legacy help semantics stay unchanged. Its source hashes are:

| File | SHA-256 |
| --- | --- |
| `QueryViews.tsx` | `845ea01b36fa76c1cf5e93a8abe3c52fb9d18de2d480cd3d17ff9d72edd1b7ec` |
| `query-run.css` | `61371ae7d9f07ce953e6ef4032568f6d5958738804821d5eaba1d22745c9ad20` |

## Automated evidence

On `f21c4ee4`, locked workspace tests pass 1,814 with 28 ignored across 71
suites; all-target strict Clippy passes. The first attempt stopped before
tests because ignored `AppIcon.png` had not been generated. Normal icon setup
preceded the successful run; that setup nonpass is preserved. The UI-only
follow-up changes no Rust source and is not described as another Rust run.

On `48f9af75`, the full frontend suite passes 2,416 tests with 37,694 assertions
across 210 files. Typecheck, import boundary, frontend bundle/no-recordings
and 17 frontend selections pass. The focused 117 tests/836 assertions are a
subset, not an additional total. The existing large-chunk advisory remains.
The rebase checks separately passed contract 50, model 67, schema 6, generator
16/298 assertions, 98 schemas/two wire outputs and 13 plugin outputs. No fresh
Rust or Worker matrix is inferred from frontend checks.

## Actual browser evidence and corrections

The original ignored fixture lacked the production workarea parent, producing
a zero-height editor. It was corrected with the real layout class and positive
height assertions. Its earlier overflow/focus-identity assertions do not
qualify visible-editor behavior. The original fixture snapshots are retained.

Actual Chrome testing at whole viewport 400×270 then found a real defect on
`f21c4ee4`: Escape followed by Enter focused Next tables at y922–948, outside
the visible dialog y51–262.5. The exact red JSON/JPEG is retained. Service and
stale-tab binding timeouts were separate tooling failures; they establish no
product or OS-lock conclusion.

After the UI correction, a fresh in-app browser passes all 12 cases:
65-relation and empty catalogs × System/Light/Dark × actual 400×270 and default
1280×720 viewports. Read-only geometry confirms viewport and positive page
sizes. Enter autofocus, Shift+Tab/Tab, visible caption/pager, 32→32→1 windows,
disabled final Next, Escape focus return and no horizontal overflow pass.
System resolves to Light under the observed preference; no OS setting or
window/media API was spoofed. The older normal Chrome viewport was 2560×1323
and is not relabelled as this in-app run.

Raw evidence is retained locally under
`.scratch/p3-query-catalog/browser-visible-focus-final/` (12 JPEGs, case JSON
and hash manifest), copied from `/private/tmp/prisena-p3-visible-focus-final/`.
Earlier red facts and corrected-fixture history stay beside it. The owned
in-app tab was closed and its viewport reset. The verified owned Vite listener
was stopped; port 1443 has no listener. No unrelated browser process was killed.

The browser fixture reads no source and executes no Query. A native
SchemaQualified DuckDB workflow belongs to P5; the observations above grant
no new native reader authority.

## Completed earlier integrated cohort

Clean source `800ff94dc312d339bc627c375fbeded57798dd49` subsequently passes
the canonical 30-selection Worker matrix: 54 suites, 2,085 passed, zero failed
and 289 ignored. All 42 Cargo test commands, graph checks and strict checks
finish successfully. The first matrix attempt stopped at its own 4 GiB disk
guard after 31 suites (630 passed, 50 ignored); that incomplete attempt remains
a nonpass. The successful retry retires only the exact executable named by a
fully successful Cargo test command, after exclusive existing Cargo locks and
an absence-of-open-process check. It uses no age/glob deletion or source,
feature or graph substitution. The exact-output cleanup ledger records 42
retirements; `.scratch/p3-matrix-800-summary.json` binds counts and log hashes.

The fresh signed native pair at that same clean source has Host SHA-256
`40c78b4e7ac892b8a34fb6ba5f364458e5199dc43ae73dbbf3396fbd49366a89`
and Worker SHA-256
`aff38624496fbcf57270bfcac6e26a9c9f6ee50875fabcfbae7c209f6483e18b`.
Actual native Open observes 6,000 rows/12 Row Groups and Preview 0–49. Queries
observe COUNT(data)=6,000 (25 ms, four plan phases/255 metric observations),
COUNT(row_groups)=12 (18 ms), four public information-schema bindings (20 ms),
and data CROSS JOIN row_groups=72,000 (19 ms) with actual tablesRead
`data,row_groups`. Closing File preserves the retained Run result; closing all
four Runs changes the same live Host/Worker's source descriptors from one to
zero. Ordinary Cmd+Q removes both processes and the exact Worker scratch
(dev 16777232, ino 537462881). Pair/process/FD and UI observations are retained
under `.scratch/p3-native-20261026/`. The earlier chooser history mismatch was
noticed before Open and corrected by verifying the intended disposable path;
it is not counted as a successful Open. Independent Standards and Spec reviews
of this cohort report zero actionable findings.

## Paimon coexistence integration

The candidate is now rebased onto main `2e3697e8`, which adds the independent
Paimon metadata work [#749](https://github.com/prisena/prisena/pull/749) and
[#774](https://github.com/prisena/prisena/pull/774). The Paimon plugin keeps its
metadata-only scope, absent lease policy and legacy Query layout. Its Overview
constructors explicitly omit catalog hints; its retained-overview audit also
refuses an unexpected catalog so new owned allocations cannot bypass that
audit. Official generation combines all eight native declarations and 100
Rust-owned schemas. Accepted ADR-0216/0217 bodies and the merged Host/source
implementation remain unchanged.

The completed `800ff94d` matrix/native results are historical qualification of
that source, not of this later integration. Current automated qualification is
recorded below, together with the new paired native regression. ADR-0219 is
Accepted on 2026-10-27. No result in this record establishes application DuckDB
rows or a SchemaQualified native reader.

## Qualified 08fc automated cohort, 2026-10-27

Clean `08fc484f40370f30cd7f920430cba92a191781a9` passes locked/offline jobs-1
workspace tests: 1,861 passed, zero failed and 28 ignored across 75 suites.
All-target workspace Clippy with warnings denied passes. The canonical
34-selection Worker gate also completes: 62 suites, 2,303 passed, zero failed
and 319 ignored. All 48 Cargo test commands, isolated/combined dependency
graphs and strict checks succeed. The exact-success cleanup ledger records 48
completed executables retired after command exit and lock/process checks;
no age/glob deletion or graph substitution is used. Its summary and hashes
are `.scratch/p3-paimon-matrix-summary.json`.

The same clean source passes 2,417 frontend tests/37,709 assertions across
210 files, typecheck, build/no-recordings, all 18 frontend selection profiles,
plugin import boundaries and semantic marks. Rust format, 14 generated plugin
outputs, 100 Rust-owned schemas/two generated TypeScript outputs and engine-free
Host/schema graphs on both macOS targets pass. Existing dependency notices
remain in the logs. These checks introduce no new native reader authority.

The independent integration audit reports zero concrete findings: the earlier
Host/runtime/Core sources are unchanged, Paimon compatibility/refusal is
preserved, and the accepted decision bodies remain byte-identical. This narrow
rebase audit is distinct from the earlier Standards/Spec reviews. The 12-case
browser evidence covers unchanged presentation source from the recorded UI
cohort; it is not relabelled as a new browser run. The current-source native
regression below closes that gate. Final publication/merge review remains in
[PR #777](https://github.com/prisena/prisena/pull/777).

## Qualified 08fc paired native regression, 2026-10-27

A freshly built and signed pair at clean
`08fc484f40370f30cd7f920430cba92a191781a9` runs on macOS 27 ARM, with a debug
Host and release Worker. Host SHA-256 is
`d1dc676b6690d36ebb3723ab9ee9b6f69d41b584dddd70e794085b6a011296a5`;
Worker SHA-256 is
`aff38624496fbcf57270bfcac6e26a9c9f6ee50875fabcfbae7c209f6483e18b`.
The rebuilt selected Worker is bit-identical to the earlier `800ff94d` Worker;
this new paired GUI run qualifies the current integration rather than assuming
qualification from that identity.

Actual native Open shows 6,000 rows/12 Row Groups and Preview 0–49. The SQL and
observed evidence are:

| Query | Observed result | Time and observations |
| --- | --- | --- |
| COUNT(data) | 6,000 | 26 ms; four plan phases; 255 metric observations |
| COUNT(row_groups) | 12 | 17 ms; seven metric observations |
| Public information-schema bindings | Four bindings | 9 ms; 297 metric observations |
| data CROSS JOIN row_groups COUNT | 72,000; exact tablesRead `data,row_groups` | 21 ms; 270 metric observations |

Closing File leaves Run 1 readable at 6,000 and the same Worker's source FD at
one. Closing all four Runs leaves the same Host 51486 and Worker 59219 alive
with zero source FDs. Native Cmd+Q then leaves both PIDs absent and removes the
exact scratch directory (dev 16777232, ino 538189474), without a terminal kill.
Local proof is `.scratch/p3-native-20261026/current08fc/`: clean-source pair
hashes, before/after source-FD JSON, normal-Quit identity and native UI captures.
The first automation attempt reused old accessibility state and reported a
missing SQL input before dispatch; the corrected attempt uses an explicit app
and fresh self-contained accessibility state. It is not a native SQL failure.

This completes the neutral P3 component's automated, scoped presentation and
existing-caller native regression gates. ADR-0219 is accepted on 2026-10-27.
No new native appearance/cancel/loss/Retry matrix is claimed from this run.
Actual native SchemaQualified DuckDB rows, reader allocation/source authority
and DuckDB Open/Preview/Query remain separate later stages.

## Additional 08fc native minimum-window evidence

The same signed `08fc484f` pair has a further native 400×270-point window
run (800×540 screenshot pixels at 2×). The existing Parquet binding popover
stays bounded with visible keyboard focus and Escape returning to its button
in System, Light and Dark. Actual minimum-window CROSS JOIN COUNT is 72,000,
with four plan phases and 270 metric observations. Closing File retains the
result and one source FD; closing the final Run leaves the same Host 23767
and Worker 25337 alive with zero source FDs. Ordinary Cmd+Q removes both
processes and the exact scratch (dev 16777232, ino 538281283), identified through
the actual Host directory descriptor. The 28-file local evidence manifest is
`.scratch/p3-native-20261026/current08fc/native-min/files.json`.

This extends only the recorded legacy Parquet presentation and lifetime scope.
It does not qualify a native dynamic database catalog or DuckDB reader.

## Later main coexistence and affected Hudi checks

The final integration preserves fixed main
`4ba666f055c4be41321dc9b07d97349639033490`: HDFS documentation and excluded
proofs, canonical ADR-0222 identity, and Hudi's independently introduced active
metadata capture/Document. Hudi's source authority, capabilities and upstream
[native acceptance](hudi-active-metadata-native-verification-20261027.md) stay
at their own scope. Its native manifest change is descriptive only; root
manifests, lockfiles, selection/features and shared Query/Host/runtime/wire
inputs are unchanged from the qualified `08fc484f` source. A recorded byte
audit verifies 5,454 shared shipping/build/wire/dependency entries. Accepted
ADR-0216/0217/0219 and main ADR-0220/0221/0222 remain byte-identical.

The first inherited Hudi unit build at `683f1dd0` fails with E0063: its newly
added timeline test Overview omitted `query_catalog`. No test suite runs in
that nonpass. The single test-only `query_catalog: None` addition freezes clean
source `2cd765635664ee84962a5b51c9962dbef94e54bd`; it adds no catalog authority.
The original failure remains in
`.scratch/p3-hudi-inherited-gate/first-nonpass-hudi-unit.log`.

Four sequential locked/offline jobs-1 commands then pass on that exact source:
Hudi native unit tests (25 passed, zero ignored), Hudi all-target strict Clippy,
selected `plugin-hudi` Worker `hudi_documents` tests (11 passed, one ignored,
40 filtered), and selected Worker all-target strict Clippy. The ignored test
requires a separately built exact spawned Worker and is not claimed here.
`MACOSX_DEPLOYMENT_TARGET=26.0`, dev/test debug 0 and incremental 0 are explicit;
Rust flags and wrappers are unset. All local compiler-artifact manifest and
target paths resolve to this worktree; none is a DuckDB artifact. The 16 GiB
prelaunch/8 GiB running guards do not trigger and no artifacts are removed.
Logs, artifact inventories and hashes are sealed in
`.scratch/p3-hudi-inherited-gate/summary.json`.

Affected frontend checks separately pass four Hudi tests/61 assertions, the
frontend build/typecheck/no-recordings check, 14 plugin outputs and the two
TypeScript outputs against existing Rust schemas. These narrow checks and the
shared-source audit qualify the inherited integration. The complete workspace,
34-selection matrix and paired native results above remain explicitly bound
to `08fc484f`; they are not described as new runs at `2cd76563`. No further
moving-main rebase, native reader or DuckDB row claim is included.
