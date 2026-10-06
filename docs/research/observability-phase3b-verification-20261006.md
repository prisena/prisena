# Phase 3b implementation verification, 2026-10-06

Implemented on `claude/observability-p3b-webview`, stacked on phase 2 draft
[#601](https://github.com/prisena/prisena/pull/601), including its `777138b2`
immediate-Off correction and the five blocking-review repairs at `dee21aed`.
Original phase 3b implementation commit:
`6867fa0216637f4ddb7cc2dfc395dbdbc9c0bb96`;
[draft PR #602](https://github.com/prisena/prisena/pull/602). Integrated production merge/followup commit:
`7370576bf44b0ac5c6296b4b58a62917308d3a55`. Subsequent evidence backfill changes no tested
production code. This is **not native GUI acceptance**.

## Integrated repair validation

The phase 2 implementation at `3fe73598` was rejected by Lead for five valid
blockers. [Phase 2 repair evidence](observability-phase2-verification-20261006.md#blocking-review-repair-evidence)
binds their reproductions and semantic regressions to `dee21aed`; that code is
merged into this branch in `7370576bf44b0ac5c6296b4b58a62917308d3a55`.

The combined stack keeps both explicit target/owner-allocated Editor transport and
real phase 3b projection callbacks; unique snapshot markers and environment facts
coexist in generated segments. Immutable original clock axes, dense capability
retention and clock-aware previews are preserved. Empty/expired Watching capability
tests now acknowledge the actual snapshot final rather than assuming immediate freeze.

A combined Spec review additionally found the cold/reconnecting Editor's initial
projection could precede its async diagnostic state. The authenticated owner now
seeds existing generated cached state synchronously before retained delivery; startup
prepares the nonce/subscription before measurement/calibration, never waits before
business delivery, and preserves early records on same-generation native refresh.
Its semantic regression fails with that seed removed. A separate child log proves
real first receipt/commit; unknown child fails before receiving a seed, and thrown
seed preserves first-Tab business acknowledgement. Client tests verify a valid stable
nonce, early record scheduling/retention, and a fresh realm/sequence on restart.

Current validation at the integrated production SHA:

| Check | Evidence |
| --- | --- |
| Full Bun suite | **1,550 passed**, zero failed; 143 files; 30,188 assertions |
| Locked Rust workspace | **716 passed**, zero failed; 11 intentionally ignored |
| Format / Clippy | Workspace rustfmt and all-target warnings-denied Clippy passed |
| Build / selection | Normal and explicit profiling builds; six isolated bundle selections passed |
| Contracts / boundaries | 83-schema wire check, eight registration outputs, plugin imports, engine-free Host and full Worker feature/selection gates passed |
| Opt-in / real processes | Nine native V1 unit tests and four real spawned Worker checks passed |
| Readonly two-axis review | Standards and Spec clean after the additional startup finding; Lead independent re-review remains pending |
| Browser production callbacks | Normal/profiling fixtures each 13 checks with genuine React callbacks, handler and projection lifecycle |
| Browser presentation | Capture ten checks in light/dark/system at 1080×700, visual wrapping/scrolling/focus and no horizontal overflow; grid nineteen checks |

Merged validation logs use `/tmp/prisena-p3b-repair-*.log`. No new command,
permission, package/pin, CI, integration target, upload or Job behavior was added.
Native GUI remains **pending**, with no repeated desktop polling or substituted
browser acceptance. Phases 4/5 remain incomplete.

## Implemented scope

The [phase 3b contract](observability-phase3b-contract-20261006.md) covers Event Timing
with the required type-based 16-ms observer and 8-ms quantum, a separate registered
handler timestamp fallback, 10-Hz foreground delay lower bounds, closed window
transitions, bounded observed refresh intervals, real owner/Editor projection
boundaries and actual Editor layout commit, five real React Profiler regions in an
explicit profiling build, whitelisted native environment facts, and honest missing
evidence. Ordinary product builds retain phase 2's R1+W entry points and default Off.
No new command, permission, dependency/pin, upload, HUD, CI or integration target was added.

The profiling renderer is the already locked `react-dom/profiling`, selected only by
`PRISENA_REACT_PROFILING=1`; normal product builds use the normal renderer. Callback
elapsed/base estimates, input distributions, logical retention proxies and unavailable
physical memory/occlusion are explained in the preview, summary and export manifest.
Normal and profiling baselines remain distinguishable.

Review fixes cover callbacks after a wrapper mounted Off, genuine React start times
across capture periods, local Tool feedback layout acknowledgement, original Editor
`didRender` acknowledgement despite diagnostic faults, duplicate/stale projection
receipts, empty/expired Watching environment retention, and summary notices inside
the unchanged 120-line/16-KiB limit. The decoder's explicit preview ceiling is 256 KiB
so that all 512 closed-coded report rows fit; report and summary counts stay unchanged.
Later observer/scheduler failures retire the collector's resources without escaping
into application callbacks.

## Historical initial phase 3b checks

Commands ran from this worktree with locked dependencies. Rust commands used
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0` to reuse
bounded local build storage; those options do not alter diagnostic authority.

| Check | Evidence |
| --- | --- |
| `bun test ./tests` | 1,543 passed, 0 failed; 142 files; 30,129 assertions |
| `bun run build` | TypeScript and normal Vite build passed; seven assets, no mock recordings |
| `bun run build:profiling` | TypeScript and explicit profiling Vite build passed; seven assets, no mock recordings |
| `cargo fmt --all -- --check` | Passed |
| `cargo test --workspace --locked` | 706 passed, 0 failed; 11 intentionally ignored |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed |
| `bun run wire:check` | 83 schemas and both generated TypeScript outputs current |
| `bun run format-plugins:check` | Eight generated registration outputs current |
| `bun run plugin-imports:check` | Passed as part of both builds |
| `bun run frontend-selection:check` | Six selections passed, including isolated normal/profiling production renderers |
| `bun run format-host:check` | Host/schema-export graphs engine-free on both macOS targets |
| `bun run default-worker:check` | Feature selections, isolated libraries, catalog fixtures, unit tests, Clippy and graph passed |
| Opt-in native V1 unit suite | `PRISENA_TRACE_PLUGIN_PERF=1 cargo test -p prisena --locked plugin_performance::tests`: nine passed |
| Real spawned Worker checks | Four passed: actual Open/Query terminal timings and recorder/export, Document/Preview/Query, Generate, and process loss/retry |
| Initial two-axis review | Historical pre-integration result; superseded by integrated repair review above |
| `git diff --check` | Passed |

After the workspace run, the report regression was strengthened to use 720 groups
with twenty samples each, actual p95 values and the actual Rust-produced preview
JSON byte bound. All seven capture-file tests and workspace Clippy were rerun and
passed. Frontend tests accept a full generated-valid 512-row coded preview above
128 KiB and below 256 KiB, and refuse excess rows, UTF-8 summary bytes and oversized
replies. Additional tests cover ordinary/DEV immediate Off, hidden/blur/sleep exclusion,
observer/rate limits, clock rejection, real-start/dedup semantics, owner-directory
matching, real owner publication/withdrawal and original first-Tab acknowledgement.

The spawned command, after `bun run worker:build`, is:

```bash
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
  PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --lib \
  host_query_tests::spawned_worker::spawned_worker_ -- --ignored --nocapture
```

Logs use `/tmp/prisena-p3b-*.log`; they are disposable local evidence, not repository
artifacts. Existing linker unwind-table and Vite chunk-size advisories remain;
Clippy has no denied warning. No network-reaching ignored unit was invoked.

## Browser presentation and real React callbacks

The committed `tests/browser/webview-performance.html` fixture was built twice with
the actual Vite configuration into normal and profiling **production** bundles.
Both passed thirteen checks: child-only updates after the wrapper mounted Off,
actual local feedback commit, fresh capture-period render matching, five real
Profiler regions only in the explicit build, actual registered Run handler, separate
same-realm fallback, no button text in records, duplicate/StrictMode Editor commits,
immediate Off, old projection rejection and exact Event Timing observer options.
The fixture's `esnext` target supports test-only top-level await; application build
targets remain unchanged. The fixture replaces native transport only for its local
assertions, and is not native authority or NSSavePanel evidence.

The capture dialog fixture passed ten checks at 1080×700 in light, dark and system
appearance, with long phase/category codes and unavailable rows. Visual inspection
confirmed wrapping, scrolling and keyboard-visible Close focus; dialog client/scroll
widths both 858 px, page client/scroll widths both 1080 px. System resolves the actual
browser preference. The existing real ArrowGrid/VirtualTable fixture passed nineteen
checks on the ordinary-context server, including child-only scroll after completion/
expiry and immediate Off without another scroll. Browser presentation checks do not
constitute WKWebView integration.

## Pending acceptance and remaining phases

Native GUI acceptance remains pending because the desktop is locked, as confirmed
by Lead. After unlocking, run the native workflow with ordinary R1+W controls,
foreground/hidden/focus/Off transitions, actual native Editor transfer/reconnect,
normal-build unavailable render evidence, an explicitly separate profiling build,
preview/copy and canceled/successful NSSavePanel export. Bind acceptance to the code
commit; browser fixtures and real spawned processes do not replace this gate.

Phases 4 and 5 remain unfinished. Phase 4 must supply the independent nonblocking
Worker diagnostic lane, real Worker start/in-progress evidence, queue reasons and
accountable memory peak/spill with Worker/Query ownership. Fixed Worker terminal
timings still run with Host/WebView capture Off. Phase 5 remains the combined native
acceptance/performance/privacy closeout. Physical WebContent memory, actual occlusion,
exact chip model and AC/battery power source remain unavailable in phase 3b.


## Accuracy review repairs

Lead's independent review of `ab8d25d1` found three additional P2 blockers.
The earlier local review does not close those findings. This repair preserves the
five phase 2 fixes and addresses the three accuracy issues with semantic tests:

1. UI action correlation uses a private, lazily generated 128-bit collector
   incarnation and nonwrapping sequence. Owner, Editor and reload actions export
   three distinct dense ordinals; the deliberate shared Editor projection ID
   still exports one shared ordinal. Neither raw incarnation nor realm IDs are
   present in JSON or summary. Off reads no randomness, and diagnostic entropy
   failure preserves handler results and exceptions.
2. An observer callback inspects at most 64 entries. A 100-valid-entry callback
   keeps 32 records, reports 96 known dropped records, and separately reports 36
   uninspected entries. A mixed callback proves the tail is never read and that
   unsupported/ineligible inspected entries are not invented as records. Both
   actual ordinary and DEV contexts forward counters through their captured
   lifetime; Off immediately cancels observation and stale contexts cannot add
   losses after On. Cumulative per-realm counters prevent replay, failed-receipt
   retry and rate refusal from recounting; generation/reload reset correctly.
   Saturation at the JSON-safe maximum is explicit as a lower bound.
3. The real 540-group / three-valid-segment case exports 512 report rows and
   `reportOmittedRows: 28`; the 720-group case exports 208 omissions. Final JSON
   also retains `summaryOmittedRows` separately. Empty and summary-only
   truncation cases do not invent report loss. Report and summary omissions do
   not count as record losses (`exportOmitted`/`projectionOmitted`). All cases
   keep the 120-line/16-KiB summary, 256-KiB preview and 16-MiB file bounds.

Before production changes, the identity/entry Bun regressions and final-JSON
omission Rust regression failed as expected. Focused post-repair Bun tests pass
(40 tests); the actual production context tests close a forwarding gap found by
the follow-up Standards audit. Standards and Spec read-only reviews are clean
after that correction. Full automated and browser evidence is recorded below
when run against the repair commit. Native GUI acceptance remains pending;
Browser Mock is presentation evidence only. Phase 5 and the native closeout
remain outstanding; phase 4 is an independently reviewable stacked PR.


The updated capture fixture passed ten checks per theme (light/dark/system) at
1080×700 and 960×640, including system-dark preference. The new typed coverage
paragraph fits without horizontal overflow; scroll reaches the export, copy and
discard controls. The normal-build WebView fixture passed its thirteen real
callback/handler/projection checks. Temporary browser evidence is under
`/tmp/prisena-p3b-repair-visual*.log` and `/tmp/prisena-p3b-repair-*.png`.

The full Bun suite passes **1,559 tests**, zero failures (143 files, 30,227
assertions), including both actual context factories. Full Rust and native
process results below supersede a first attempt that reused incompatible phase4
artifacts through the shared worktree target cache. Refreshing only tracked Rust
source timestamps invalidated that reuse without changing source contents.


The repaired locked Rust workspace passes **721 tests**, zero failures (eleven
intentionally ignored opt-in checks); warnings-denied workspace/all-target Clippy
and rustfmt pass. Normal/profiling builds, six frontend selections, 83-schema wire
check, registration/mark generation and plugin imports pass. The first incompatible
cache result is not acceptance evidence; the final workspace run recompiled the
tracked Rust crates from this worktree before its tests passed.


The freshly rebuilt selected Worker also passes all **four genuine spawned
checks** (9.99 seconds) through the formal Host/supervisor/sandbox path; the
opt-in native V1 suite passes nine tests. This verifies native business/diagnostic
contracts without claiming GUI acceptance. Logs use the
`/tmp/prisena-p3b-accuracy-*.log` prefix. The full Host/Worker feature gate is
recorded independently from those spawned checks.


The complete engine-free Host and all-feature/selection Worker gates also pass.
Production repair SHA: `2c3e95ca9b9d714dbd60eb26932fb34e4d448c05`;
this subsequent evidence update changes no production code. The Worker feature
gate used its default debug profile; workspace/Clippy/native/schema commands used
the local resource flags above. Completed reproducible feature-test executables
were removed from the private shared cache to keep subsequent phase4 builds
within local storage; libraries, sources and the selected sidecar were preserved.
