# Prepared descriptors and Worker scratch: scoped native acceptance

2026-10-26, macOS 27.0.1 arm64. This records the common Parquet regression for
P2a: Submit-owned descriptor delivery, rejected/released source ownership and
Host-owned scratch cleanup after Worker reap. It adds no DuckDB dependency,
plugin, OFD source policy, catalog or row acceptance. The
[execution plan](../DUCKDB_PLUGIN_PLAN.md) owns stage/review status; the lifecycle
contract is [ADR-0216](../decisions/0216-own-prepared-descriptors-and-worker-scratch.md).

## Sources and signed artifacts

The isolated default-selection app uses identifier
`app.prisena.p2a-native-20261026`, a debug Host and release Worker. These are
local ad-hoc signed artifacts, not Developer ID/notarization/distribution
acceptance. The final build's recorded source status is clean at
`7c451f225983dfff7e9cbb202ccbb67a1cd5d316`. Its build completed, and read-only
SHA-256 plus `codesign --verify --deep --strict` checks agree with the saved
final pair record. No native build was performed while writing this document.

| Native cohort | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- |
| Original broad regression, `1df845fb1f00395312316ff5a91860fdfdcc5789` | `60b97a04738f1811f0aaa58435adfcf9008fcd386c8fa8ce264a74e869c291a0` | `2bdb1e70003056100ebcd4b935a1f12b6afb5058628c6d8471bb77c8272f4a77` |
| First shutdown fix, `75fccb40af7a9d2026483b370402439f327067a7` | `4f7847c76dcd9e441235612481cc9ae7671bf25f2854c53428de9fcabc8262cf` | Same Worker bytes |
| Final native Exit fix, `7c451f225983dfff7e9cbb202ccbb67a1cd5d316` | `954f78daeff01ca7f03bcab0f34795432913be431fcdfce658f6e60c8e9569aa` | Same Worker bytes |

The original bundle needed its incomplete resource signature corrected before
strict verification and the signed-Worker tests. Its seven actual ignored
spawned-Worker tests then passed; the confined source mechanism separately
passed 37 checks. Those observations retain their original Host/source scope,
even though the Worker bytes are unchanged in the final pair.

## Native observations and preserved non-passes

At `1df845fb`, the real GUI covered picker cancel, Open/Preview paging of the
disposable 6,000-row/12-Row-Group Parquet fixture, data and retained-metadata
COUNT, executed Plan/Profile, actual Query cancellation and a subsequent
successful COUNT, malformed Open/FD release, sourceChanged/Open Latest and
original descriptor identity after rename-over. Generate/reopen produced five
region rows. A retained Run survived File closure; after all Tabs closed,
source FDs were zero on the same live Host/Worker. The selected Generate parent
directory was a distinct retained Host resource.

SIGKILL of that task's verified Worker reaped the old process and removed its
exact scratch. Retry created a new PID/epoch/scratch and COUNT again returned
6,000. **Ordinary Quit still failed:** Host and Worker PIDs disappeared but the
retried Worker's empty scratch remained. A separate fresh-app/single-Open Quit
reproduction also recorded `scratchRemoved=false`. These remain non-passes.

The real supervised-shutdown regression first observed
`(shutdown_pending, concurrent_shutdown_returned) = (false, true)` while
cleanup was blocked. Separating shutdown completion from its admission fence
changed that test from red to green, but the `75fccb40` app still left scratch
after both Cmd+Q and the native Quit menu. A temporary diagnostic build then
observed `Ready → Exit` with shutdown pending and no `ExitRequested`.
Those instrumented bytes are not the final accepted artifact.

The final fix joins the same cleanup synchronously on terminal `RunEvent::Exit`,
while retaining asynchronous waiting for a preventable exit request. Its
`Ready → Exit` unit regression first failed with skipped cleanup, then passed.
The clean `7c451f22` app subsequently passed both real workflows:

| Final workflow | Recorded identity | OS result |
| --- | --- | --- |
| Fresh app, one ordinary Open, Cmd+Q | Host 6777 / Worker 7439 | Host absent, Worker reaped, exact scratch removed |
| Fresh app, genuine running Query, native application Quit menu | Host 45349 / Worker 45604 | Host absent, Worker reaped, exact scratch removed |

The second run's **manual GUI/AX observations** first showed `final_count=6000`
with Succeeded/47 ms and an actual Profile with 255 observations. A heavy SUM
over a triple CROSS JOIN of `data` was then submitted; fresh AX showed its Run
Running before the application menu's native `terminate:` item was clicked.
The exact SQL string was not retained, so it is not reconstructed here. The
process/result JSONs separately establish the recorded process/scratch identity
and the three terminal cleanup booleans; they do not themselves record the UI
phase or SQL. Final source contains no temporary trace instrumentation.

## Automated gates and source scope

The original candidate's completed frontend, wire, graph and selection gates
remain scoped to that recorded tree: Bun 2,398 tests; production build; 98
schemas/two generated outputs; 12 plugin outputs; 114 marks; 15 frontend and
26 Worker selections. The Worker matrix's 48 repeated suites total 1,722
passed/255 ignored, not unique tests in one application artifact.

The final production fix passed 128 Tauri tests/four ignored and strict Tauri
Clippy. A later full workspace attempt exposed an existing diagnostics-test
queue-readiness race: a received counter advanced before its observation was
enqueued. The repair waits for actual observations; it changes test code only.
Additional real descriptor-backpressure coverage is also test-only. Thus the
final workspace gates cover `7c451f22` production plus those test changes,
not an assertion that the clean native build contained the later test delta.

- `cargo test --workspace --locked`: 1,622 passed, zero failed, 27 ignored,
  across 65 result suites, including zero-test/doc-test suites.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
  The unchanged external vendored Delta dependency emits eight existing
  warnings, plus the existing `proc-macro-error2` future-incompatibility notice;
  there are no new workspace warnings or lint allowances.
- The dirty Host `descriptor_lane.rs` and `streaming_diagnostics.rs` changes are
  inside their test modules. Their inspected full-file SHA-256 values are
  respectively `3940d7d5aa56730b21de44971d07863ec7fd243036fe93c992085ac0e15d1cec`
  and `2caea95e56f69739a21d37e3fe261f35a1afd7ab87d81766201c3845cf4d4636`.
  The concurrent SECURITY documentation correction changes no executable code.

The broad GUI regression is not relabelled as a fresh full run at `7c451f22`.
System appearance was observed; no new full three-theme/minimum-window claim
is made. A second small region generation finished during an attempted cancel
case, so genuine Generator cancellation was not exercised. Host-crash orphan
recovery and cleanup beyond its declared work/depth/cooperative-deadline bounds
remain unimplemented or explicitly fallible. No whole-process FD/RSS or native
DuckDB resource-accounting claim follows from these results.

## Local evidence inspected

Ignored execution artifacts remain under `.scratch/`:

- `p2a-native-acceptance-20261026/`: original source/pair, signed spawned-Worker
  and confined-mechanism logs, fixture oracles, FD summaries, Worker loss/Retry,
  original/minimal/fixed Quit non-passes, and both `final-*-process.json` /
  `final-*-result.json` pairs.
- `p2a-native-quit-fix-20261026/`: first/final source and pair records, clean
  `final-source-status.txt`, `final-build.log`, temporary Exit trace, terminal
  Exit red/green tests and strict Tauri log.
- `p2a-final-workspace-tests.log`: preserved first failed workspace attempt;
  `p2a-final-workspace-tests-rerun.log`: final passing totals;
  `p2a-final-workspace-clippy.log`: final strict result.

These ignored logs are execution evidence, not build inputs or receipts. The
commit, signed binary hashes and explicitly separated source scopes above bind
the observations; editing this record performs no new GUI acceptance.

## Integrated upstream verification

The reviewed stage was rebased onto upstream `384af331`, preserving its newly
merged Hudi/Paimon work. Independent review compared all 22 changed Rust files
with pre-rebase `fe2d7213`: they are byte-identical. The only conflict resolutions
were additive decision navigation and changelog entries. Proposed P2a ADR-0214
was renumbered to ADR-0216 before acceptance because upstream owns 0214/0215.

The integrated clean native build is bound to `35eacdd3`. Its signed Host is
`ae464b6d93e434e469ae72a0edb6ac0e84e6b818405b910731069ac46ad97e82`;
the signed Worker remains byte-identical to the earlier `2bdb1e70…` cohort.
The ordinary native picker opened the disposable demo with 6,000 rows/12 Row
Groups and Preview 0–49. `SELECT COUNT(*) AS integrated_count FROM data`
returned 6,000, Succeeded/23 ms, four actual plan phases and 255 metric
observations. A second Query submitted the retained SQL
`SELECT SUM(a.trip_id + b.trip_id + c.trip_id) AS heavy_sum FROM data a CROSS JOIN data b CROSS JOIN data c`.
Fresh AX showed Run 2 Running before the isolated native application's Quit
menu item (`terminate:`) was clicked. The exact captured Host 36670 and Worker
42440 disappeared and the FD-203 scratch identity was removed. The resulting
AX server process-not-found after Quit is not itself cleanup evidence: the
separate OS assertions returned all three true. No other app was quit.

This integrated workspace passes 1,746 tests/27 ignored across 71 result
suites and full strict Clippy; frontend passes 2,403 tests/37,602 expectations
across 209 files, production build and all 17 frontend selections. Generated
98 schemas/two TypeScript outputs and 13 plugin outputs match; both macOS Host
graphs are engine-free. The expanded Worker matrix also passes all 30 selections and strict
mode/graph gates: 54 repeated suites total 1,886 passed, zero failed and 289
ignored. These totals include repeated feature cohorts. Full format, mark and
import checks pass.

Ignored integrated logs are `.scratch/p2a-integration-*`;
`p2a-integration-native-20261026/` retains the clean source, build, signing, pair
hashes and manual AX observations with exact SQL. The process/assertion JSONs
are named `integrated-active-query-menu-quit-*` under the earlier native evidence
directory. Finished Cargo caches/executables were selectively removed for disk
space; cleanup inventories preserve their names/sizes and all logs/native
artifacts remain. This is a scoped integrated Query/Quit rerun, not a new full
appearance, Generator cancellation or DuckDB acceptance.
