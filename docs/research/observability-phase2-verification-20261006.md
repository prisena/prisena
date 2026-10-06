# Phase 2 implementation verification, 2026-10-06

This is implementation and automated/browser evidence for `claude/observability-p2-runtime`,
stacked on #600 (`6a81fb20`) and #599 (`0caf0864`). Initial implementation commit:
`7d26b550481ba23f3c592066839a922931b4c842`; runtime lifetime followup:
`777138b280a25b9723acbc8e73d6ae6f176a1cd8`;
[draft PR #601](https://github.com/prisena/prisena/pull/601). The blocking-review repair commit is
`dee21aed89e3c4b570a2a96fe0f98ecacf4cbafe`; subsequent evidence backfill does not change that production code. It is **not native GUI acceptance**.

## Blocking-review repair evidence

Lead rejected the earlier implementation at `3fe73598` after reproducing five valid
issues. They are repaired in `dee21aed89e3c4b570a2a96fe0f98ecacf4cbafe`, with fixed
production SHA evidence rather than a documentation downgrade. Lead's independent
re-review and native GUI acceptance remain pending.

| Lead finding | Actual reproduction and regression |
| --- | --- |
| State/flush broadcast | Native MockRuntime against actual Tauri Emitter delivered three listeners rather than one before repair. Production now emits to explicit labels; two Workspace + Editor tests exercise actual native filtering and actual Tauri JS callback registration in the inherited owner realm. Other owners do not receive owner tokens or flushes; disconnect/stale startup cannot forward callbacks. |
| Numeric calendar leakage | A legal-schema calendar end offset was accepted before repair. Both Recording and Watching now reject positive/negative calendar sentinels in multiple/reloaded realms and scan full exported JSON plus summary. No-proof offsets are checked against Host generation elapsed; variable batch delivery remains valid. Immutable observation axes preserve negative before-capture starts after later calibration. |
| Host-refusal double count | Trusted Host partial/rate refusal produced an extra empty client segment with dropped=1 before repair. Trusted refusals are now counted once by Host coverage; real unsent/untrusted losses retain their bounded declarations across repeated transport failures. Exhausted-bucket final with dropped=7 counts localOverflow=7, rateLimited once and missingFinal=0; duplicate/next final does not recount. |
| Save Watching omitted tail | Restoring the former immediate-freeze path fails the regression because it produces a token before owner/Editor drains. Host now fixes a cutoff, includes late aligned pre-cutoff records, excludes later records from Frozen while retaining them in Watching, and waits up to one second for unique snapshot finals from all target realms. Reload/old nonce/missing target cannot falsely complete; timeout reports missingFinal and the bounded arena retains the cutoff window. |
| Probe underflow | Controlled future-generation probe panicked with subtraction overflow and poisoned the mutex before repair. Checked offsets reject the stale probe without changing its realm; new probe/segment/freeze still succeed. A controlled concurrent Stop/new-record test also proves cutoff sampling holds the generation lock. |

Current checks at the repair SHA:

- Full Bun suite: **1,531 passed**, zero failed, 142 files, 30,050 assertions.
- Locked Rust workspace: **713 passed**, zero failed, 11 intentionally ignored;
  workspace rustfmt and all-target Clippy passed.
- Normal build, 82-schema wire check, registration, plugin import boundaries, five
  frontend selections, engine-free Host and full Worker feature/selection gates passed.
- Opt-in native V1 suite: nine passed. Real spawned Worker checks: four passed,
  including actual timings through recorder/export, Document/Preview/Query,
  Generate and process-loss/retry.
- Followup two-axis read-only reviews are clean after their additional loss/time-axis
  findings were fixed; this is not Lead approval.
- Browser dialog: ten checks, light/dark at 1080×700; visual inspection and no
  horizontal overflow (858px dialog client/scroll width). Grid fixture: nineteen
  checks. These are browser presentation, not WKWebView/native acceptance.

Repair logs: `/tmp/prisena-p2-review-{red-*,final-*,core-final,client-final}.log`.
No CI, new integration target, Tauri permission, Job change or upload was added.

## Implemented scope

Ordinary builds have Status Bar and native Help-menu entry points for default-off,
60-second recording, optional settlement extension capped at 600 seconds, explicit
Watching/Save Last 30 Seconds, Frozen preview/export and Copy Summary. Rust owns
closed records/codes, exhaustive stage classification, three runtime gates, generated
raw segments, owner/generation/realm authority, four timestamp calibration, bounded
rates/quotas/identities/dedup, relative times, and independent Watching/Frozen TTL.
Native saving uses NSSavePanel, one JSON ≤16 MiB, an exclusive no-follow 0600 candidate,
atomic replacement and failure cleanup; cancellation preserves Frozen.

Review corrections cover deferred-send and generation races, bounded coalesced drains
under 5,000 observations (including pending calibration), pending command/menu startup
invalidated by owner destruction, Editor destruction without false missing-final counts,
other-owner Frozen protection, failed/canceled Worker statistics, exact producing epoch,
closure-registry saturation, and exact native counters above legacy V1 caps.

The late runtime audit is closed by the `777138b2` followup. Each ordinary and
development context carries a non-reusable capture lifetime signal. Off or generation
replacement synchronously releases scroll/Job-frame rAF and timers and pending
grid/result/feedback probes, without another scroll/callback, clock read, record or flush.
Stale callback replay cannot consume a same-key replacement probe; unchanged enabled
state/generation keeps aggregation. Independent development presentation probes newly
created while capture is already Off remain available and retire on the next transition.

ADR-0170 and owning documents record R1+W / structuralExact. The original two untracked
drafts in `observability-p2-contract` remain untouched; resolved copies enter this branch.
The ledger includes the Lead's `3c5032c7` / `eac22073` decisions and remaining scope.

## Historical initial automated checks

All commands ran from this worktree with the locked dependency graphs. Rust checks used
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0` to avoid extra
debug-cache growth; these flags do not change diagnostic authority or runtime gates.

| Check | Evidence |
| --- | --- |
| `bun test ./tests` | 1,526 passed, 0 failed; 141 files; 30,015 assertions |
| `bun run build` | TypeScript and Vite passed; seven dist assets, no mock recordings |
| `cargo fmt --all -- --check` | Passed |
| `cargo test --workspace --locked` | 703 passed, 0 failed, 11 intentionally ignored |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed |
| `bun run wire:check` | 82 schemas and both generated TS outputs current |
| `bun run format-plugins:check` | Eight generated registration outputs current |
| `bun run plugin-imports:check` | Plugin/frontend/Generator boundaries passed |
| `bun run frontend-selection:check` | All five bundle selections passed |
| `bun run format-host:check` | Host/schema export engine-free on both macOS targets |
| `bun run default-worker:check` | Feature selections, native plugin fixtures, unit tests, Clippy and graph checks passed |
| Opt-in native V1 unit suite | `PRISENA_TRACE_PLUGIN_PERF=1 cargo test -p prisena --locked plugin_performance::tests`: nine passed, with actual emission/dedup assertions |
| Real spawned Worker unit probes | Four passed: real Open/Query timings, Document/Preview/Query, Generate and Worker loss/retry; timing probe also ingests real terminal evidence into the recorder and validates the exported JSON |
| Initial two-axis review | Historical pre-Lead result; Lead subsequently found five valid blockers, superseded by the repair evidence below |
| `git diff --check` | Passed |

The reproducible spawned command, after building the same Worker selection, is:

```bash
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
  cargo build -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --bin prisena-default-worker
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
  PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --lib \
  host_query_tests::spawned_worker::spawned_worker_ -- --ignored --nocapture
```

Bounds/privacy tests include the full serialized export and summary sentinel scan,
actual list/string/code rejection, JS-safe exact structural counts, widest 40,000-record
export, source/bulk quotas, identity overflow, rolling occupancy/dedup release, deadlines,
extension/drain, Frozen expiry independent of Watching, native save modes/no-follow and
failure cleanup. The 8-MiB record-conversion assertion is a type-size capacity bound;
it is not a measurement or ceiling for process/export peak memory.

The frontend-only lifetime followup reran the full Bun suite, build, wire generation
check, plugin registration and five frontend selections. Its twelve new regressions
exercise actual ordinary and development contexts: immediate Off without a subsequent
scroll/callback, fresh t40→t190 one-update/150-ms gestures, old timer/frame replay,
generation replacement, result/feedback/grid cancellation and unchanged-state aggregation.
Parallel Standards and Spec followup reviews are clean. Rust/real-spawned evidence above
remains from the unchanged Rust implementation at `7d26b550`; this followup changes no
Rust, generated boundary type, permission or Job behavior.

Followup logs: `/tmp/prisena-p2-runtime-lifecycle-{bun,build,wire,selection}.log`.

Existing linker large-unwind-table and Vite chunk-size advisory messages remain; Clippy
has no denied warnings. No network-reaching ignored unit was invoked.

## Browser presentation

The real production capture dialog with generated illustrative fixture state passed ten
interaction checks, including Watching/Frozen coexistence, paging, bounded prefetched
copy, token-only canceled export, discard and missing p95. Light/dark at 1080×700 were
visually inspected; dialog width and scroll width were both 858px, with no horizontal
page overflow. The report scrolls, and remaining actions are reachable by vertical
scroll/keyboard. The ordinary application Browser Mock opens the disabled native-only
controls; Escape closes the modal and returns focus to Performance.

The production ArrowGrid/VirtualTable fixture passed 19 checks in both default and
`PRISENA_DEV_STATUS=0` servers after the lifetime followup. It includes child-only scroll
after completion/expiry, actual synchronous release of one frame/three timers, no
sampling while Off without new scrolling, and a fresh one-update gesture on the same grid.
The capture fixture's ten checks and light/dark visuals were repeated at 1080×700,
again with dialog width/scroll width 858px. Browser console had no
application exception; the fixture server's missing favicon was the only resource error.

These are **browser presentation checks**, not WKWebView/native integration.

## Pending acceptance and remaining phases

Native GUI is pending because the desktop is locked, as already confirmed by Lead.
Do not replace that gate with browser or spawned-process checks. After unlocking, run
[Local Acceptance step 9](../LOCAL_ACCEPTANCE.md#native-smoke), including real native
menus, owner/Editor/reload paths, recording/Watching/stop/extension, cancellation,
NSSavePanel JSON export, permissions and failure cleanup, summary copy, and light/dark/
system/minimum-window behavior; bind the acceptance to its tested Git commit.

Phase 3b is implemented separately in stacked draft [#602](https://github.com/prisena/prisena/pull/602) and awaits review; phase 2 alone does not contain it; the phase 3b stack now includes the repair at `7370576b`. Phase 4 and phase 5 remain unimplemented. Phase 4 must include queue reasons,
accountable memory peaks and spill, distinguishing Worker-level and Query ownership.
Fixed Worker terminal timing is still always enabled, so Off is not a zero-cost Worker
claim. Independent diagnostic FDs, in-progress stages and baseline/analysis scripts remain outside this implementation; additional interaction/Editor instrumentation is in #602.
Phase 4 may use optional FD 202, but cannot reuse the descriptor lane: diagnostic
try-send/close-on-malformed semantics differ from its bounded blocking/tolerant behavior.
Off/no-read concerns the Host diagnostic receiver; Worker control must still receive
Begin/Stop. These are recorded followup boundaries, not an implemented new channel.
