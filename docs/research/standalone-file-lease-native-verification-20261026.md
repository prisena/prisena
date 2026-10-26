# Declared standalone file leases: scoped verification — 2026-10-26

This record covers the generic mechanism under [ADR-0217](../decisions/0217-admit-declared-standalone-file-read-leases.md)
and an affected Parquet native regression. All seven repository plugins retain
`local_file_read_lease: None`. Synthetic declarations exercise the lease; the
GUI workflow therefore verifies existing plain-file behavior. Actual DuckDB
Open/Preview/Query is unimplemented. [Proposed ADR-0218](../decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
separately governs native dependency/resource adoption. Accepted ADR-0216's
original body remains unchanged.

## Source and artifact

The fresh signed debug-Host/release-Worker bundle was built from clean source
`5585c5ea4c8464f1c6e30025afcfd753e56d504d`, after the prepared-right quota fix.
The executable SHA-256 identities are:

| Executable | SHA-256 |
| --- | --- |
| Host | `59986fa88ddaa6d56770ad544793fc7012ebd1e366bc952dc3f11b705bc36ff0` |
| Worker | `bbda2d5a06484a40aca3bcbc20a062959fa1c30767306faead8def4b91f1446a` |

Local source/status, build/sign, hashes and manual AX facts are retained under
`.scratch/p2b-native-refund-fix-20261026/`. OS observations are under
`.scratch/p2b-native-acceptance-20261026/`, using the `repaired-native-*` and
`source-fds-*` files. These scopes are distinct from automated fixtures.

## Actual native observations

Manual GUI/AX observations on the fresh pair establish Parquet Open with
6,000 rows and 12 Row Groups, default Preview 0–49, and
`SELECT COUNT(*) AS source_policy_count FROM data` returning 6,000:
Succeeded, 28 ms, four Plan phases and 255 Profile observations. A retained
metadata query returns 12 from `row_groups`, Succeeded in 21 ms. Closing the
File Tab leaves Run 1 readable through Quick Access with its 6,000 result.

After all Tabs close, the same Host 40503 and Worker 41735 remain alive while
the selected fixture FD count changes from one to zero. Ordinary Cmd+Q then
leaves the original Host absent, Worker reaped and exact scratch directory
removed; all three OS assertions are true. The scratch identity was device
16777232, inode 537107940 before Quit. No forced kill supplies this cleanup.

The earlier `85062661` pair was blocked by the lock screen and never GUI
qualified. After user unlock, a stale helper's old app call failed during
setup; it supplies no acceptance evidence. No unrelated app process was
terminated. This GUI run adds no appearance/minimum-window, Generator, cancellation,
source-change or Worker loss/Retry claim.

## Automated and review evidence

The current post-fix workspace passes 1,776 tests with 28 ignored and strict
all-target Clippy. Host's 120/8 result is a subset. Two deterministic quota
regressions first fail: at the refund observation, a real socket peer remains
open and a real OFD writer remains excluded. Constructing `ReadyDescriptor`
before fallible checks closes its resource before returning capacity; both
then pass. Logs retain `p2b-ready-refund-{red,green,host-tests,clippy}` and
the subsequent workspace results.

The earlier `85062661` complete Worker gate covers 30 selections and 54 suites:
1,892 passed, 289 ignored. It is not relabelled as a post-fix matrix; Worker/SDK
code is byte-unchanged by the Host-only repair. The integration cohort also
passes 2,404 Bun tests/37,637 assertions across 209 files, frontend build,
98 schemas/two wire outputs, 13 plugin outputs and engine-free Host/export
graphs. These overlapping totals are not added together.

Integration nonpasses remain recorded: the inherited pressure test first lacked
its test-only `Errno` import; the next run rejected the guarded sender's
`TimedOut` result. The test import and timeout assertion were corrected before
the successful integration run. This is no demonstrated old Darwin hang.
Independent Spec review reports zero findings; Standards found one P2 quota
ordering defect, now closed by a separate repair review with zero remaining
findings. All seven real spawned-Worker gates subsequently pass on the exact
signed Worker with the repaired Host library (5.66 seconds), including actual
Open/Preview/Query/Generate, epoch loss/Retry and scratch cleanup. The log is
`.scratch/p2b-native-refund-fix-20261026/spawned-worker.log`. These programmatic
process tests do not relabel the narrower GUI run. All 17 frontend selections,
114 marks, import boundaries and formatting also pass.

This accepts no enabled lease declaration, native Some resource profile, C++
allocation/RSS bound, DuckDB reader or object-global recovery completeness.
The [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md) retains those later gates.
