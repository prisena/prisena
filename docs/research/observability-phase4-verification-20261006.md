# Phase4 verification (2026-10-06)

This record covers implementation `1ccbbbe9ee98850c8a4ccfcbeaa01425fde74e79`,
[draft PR #603](https://github.com/prisena/prisena/pull/603), branch
`claude/observability-p4-streaming`, stacked on phase3b
`ab8d25d1` / [#602](https://github.com/prisena/prisena/pull/602).
[ADR-0171](../decisions/0171-isolate-bounded-worker-diagnostic-streams.md) and the
[stage contract](observability-phase4-contract-20261006.md) own the implemented
scope. Phase5 baselines and native GUI/export acceptance remain outstanding.

## Previous review blockers

Phase2's five Lead findings were repaired on #601 in `dee21aed` / `2dc90ad9`,
then integrated into #602 in `7370576b` / `ab8d25d1`: target-specific native
state/flush delivery; relative rebasing of every unaligned clock in both freeze
modes; one-time accounting of Host-rejected records; bounded all-realm Watching
snapshot flush/drain; and checked concurrent clock-probe arithmetic. Their
focused evidence remains in the phase2 and phase3b verification records. Phase4
preserves those reviewed repairs and the original commits.

Two independent read-only reviews covered Standards and Spec. Implemented fixes
include fresh runtime gates and scope epochs; canonical Host epoch publication;
real partial ends for canceled queued Jobs; failed/canceled spill unavailable
markers; bounded exact-Arc metric traversal and panic isolation; and truthful
cutoff evidence. A missing End keeps its real Begin with `missingEnd` and no
inferred duration. A genuine observed completion beyond a Watching cutoff proves
only the clipped lower bound. Reported loss is repairable by a genuine End;
trusted endpoint retirement is permanent and retains a recent closure of a long
scope in Watching. Actual socket-overflow and recorder regressions distinguish
those two cases. No unresolved review blocker remains in those spot checks;
Lead independent review is still required.

## Automated gates

All Rust commands use the pinned toolchain and locked dependencies. Local cache
profiles set `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and
`CARGO_INCREMENTAL=0`; these are build-resource settings, not product gates.

| Gate | Result |
| --- | --- |
| `cargo fmt --all -- --check`, `git diff --check` | passed |
| `cargo test --workspace --locked -j1` | 737 passed, 0 failed; 12 opt-in tests ignored in this command |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | passed |
| `bun test ./tests` | 1,550 passed, 0 failed; 30,188 expectations across 143 files |
| `bun run wire:write`, `bun run wire:check` | 83 Rust schemas and generated TS types/validators agree |
| `bun run build` | passed; default renderer and no-recordings distribution gate |
| `bun run build:profiling` | passed; explicitly separate React profiling renderer |
| `bun run frontend-selection:check` | six selections passed, including normal/profiling default builds |
| `bun run plugin-imports:check` | passed as part of both frontend builds |
| `bun run format-plugins:check`, `bun run marks:check` | passed |
| `bun run format-host:check` | passed; new transport leaf remains engine-free |
| `bun run default-worker:check` | passed, including all feature selections and plugin unit/Clippy checks |
| `PRISENA_TRACE_PLUGIN_PERF=1 cargo test -p prisena --locked plugin_performance::tests` | 9 opt-in native V1 unit tests passed |

Boundary tests cover 2048/2049 bytes, closed wire/parser budgets, truncation,
actual Darwin ancillary truncation and release of all 32 queued descriptor
references, malformed rights, full socket, sequence replay, stale generation,
packet flood, lease expiry, unique concurrent scope IDs, sent clock-proof tickets,
Off receiver/read/clock counters and park acknowledgement. Eleven transport unit
tests pass under the ordinary parallel harness. A real receiver queue-overflow
Host unit preserves later accepted Job Ends without treating overflow as closure.
Recorder tests cover observed/missing/unaligned begins and ends, retirement,
Watching retention/cutoffs, source quotas, arena/export limits, and full JSON and
summary sentinel scans. Authoritative reservation tests cover successful/denied
grow, shrink, close, reset and stale generation. Spill tests cover shared physical
Arc dedup, typed metrics, checked arithmetic, 4,096-node/65,536-metric limits,
malformed metric panic isolation and Off collection gates.

Initial Rust attempts exhausted local disk space and left incomplete cached
executables. Only reproducible obsolete observability build executables were
removed; source worktrees, user changes and dependency pins were preserved.
After clearing incomplete example artifacts, the final workspace test rerun passed
without a disk-space failure. Compiler linker-size notices are distinct from the
clean warnings-denied Clippy gate.

## Actual confined subprocess gates

Phase4a was run before the deeper instrumentation: the genuine
`spawned_worker_diagnostics_are_confined_and_optional` test passed through formal
`HostedPlugin::spawn`, supervisor/posix_spawn and Seatbelt. Ready comes from the
receiver created only after confinement. A real four-timestamp native exchange
proved shared monotonic time. Host Off parks its receive FD and leaves read/clock
counters unchanged while Query continues on the same PID/epoch. Shutdown reaps it.
The test never confines its parent process.

The final selected binary was rebuilt with:

```bash
cargo build -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --bin prisena-default-worker
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
PRISENA_RESOURCE_PRESSURE_FIXTURE=/tmp/prisena-p4-reservation-pressure.parquet \
cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --lib spawned_worker_ \
  -- --ignored --nocapture --test-threads=1
```

All six genuine spawned tests passed (16.09 seconds): optional diagnostics under
Seatbelt, real capture/resources/spill, fixed terminal Open/Query timings,
Document/Preview/Query and clean stop, Generate output authority, and business
Worker loss/retry fencing. The last test intentionally verifies business lane
loss; diagnostic errors do not invoke that fencing path.

The new capture test crowds the parent with 220 descriptors before formal spawn,
proving fixed inherited targets cannot alias source descriptors. Its disposable
2,097,152-row id/payload Parquet fixture uses the existing resource-probe Sort SQL,
one executor partition and a 256 MiB cohort budget. The real capture contained 24
records, observed bootstrap/Query starts, dense accepted owner/Job/attempt IDs,
Query and Worker cohort reservation peaks, and exact executed-plan spill metrics:
3 spills / 294,181,416 bytes; spilled rows appeared only as cardinality buckets.
Full JSON and copied summary exclude source path, SQL, label, raw Job ID and
calendar-time sentinels. The test then retires only the diagnostic endpoint,
executes another Query on the same PID and proves shutdown reaps the Worker.
No new integration target or public network is used.

## Presentation and remaining acceptance

Browser-only fixture: 10 checks passed in each of light, dark and system themes
at the configured minimum 1080 × 700 and additionally at 960 × 640. The modal retained paging, partial/resource columns, keyboard/focus,
no horizontal dialog overflow, bounded copy, Frozen+Watching coexistence and
canceled-save/discard behavior. Screenshots were inspected for light and dark.
This is illustrative presentation evidence, not native acceptance.

Native GUI, actual NSSavePanel save/cancel/0600/temporary-file cleanup, multiple
Workspace+Editor target routing in the app and the full local acceptance workflow
remain pending. Lead already established the locked GUI session; no repeated lock
polling was performed. Phase5 Off/On cold/warm baselines and release/native closeout
are separate unfinished work. Existing fixed terminal timing remains always on;
this phase does not claim total Off zero overhead or physical memory/RSS evidence.


## Phase3b accuracy integration

Independent #602 repair production commit
`2c3e95ca9b9d714dbd60eb26932fb34e4d448c05` is integrated into phase4 as
`e094d980de3336b63c1a2576bf59e4c9b8415cb1`; its docs-only evidence commit is
preserved separately in `8edaf25080f3dc6318a4bec8be7c672f6694bd26`.
The three Lead findings and their red-to-green evidence remain in the
[phase3b verification record](observability-phase3b-verification-20261006.md#accuracy-review-repairs).

The merge keeps Worker-tail coverage, trusted identities, streaming lifecycle and
cutoff drain, resource-only and partial groups, exact/bucketed resource maxima,
queue reason sets and both Worker summary explanations. Four new coverage fields
coexist with Worker metadata; all **14 metric definitions** and the complete
phase4 schema supersets are regenerated from Rust, not copied from phase3b.

An additional semantic export regression combines 490 duration groups,24 resource
groups,six queue groups and one unavailable group. All **521 groups** contribute
to omission accounting: final JSON retains512 report rows and **nine omissions**,
separate summary omissions, Worker-tail coverage7 and skipped-entry coverage36.
Retained resources preserve peak4096/count2, partial2048 and six queue rows;
resource/queue/unavailable rows have no fabricated duration quantiles. Existing
512-row/120-line/16-KiB/256-KiB/16-MiB limits pass. All48 focused Rust performance
tests pass against the combined production SHA.

Follow-up Standards and Spec read-only reviews find no handwritten merge blocker.
Their initial generated-output caveat is resolved by the Rust wire regeneration;
combined full gates and browser evidence are backfilled below. Native GUI and
phase5 remain pending; previous acceptance does not substitute for these gates.


The combined stack passes **743 locked Rust workspace tests** (zero failures,
12 opt-in ignored) and **1,559 Bun tests** (zero failures,30,227 assertions across
143 files). Normal/profiling builds, six bundle selections, registration/import
and mark gates pass. All **six genuine spawned Worker tests** pass against the
fresh selected binary in16.10 seconds; the confined capture still contains24
records and exact executed Sort spill_count3/spill_bytes294181416, with spilled
rows bucketed. The default-Off/no-FD/runtime-On/same-process Query/diagnostic
retirement/shutdown checks use actual Seatbelt/supervision, not Browser Mock.
The opt-in native V1 suite passes nine tests.

The merged browser fixture passes ten checks per theme in light/dark/system at
1080×700 and960×640, plus system-dark (70 checks). New loss text and all ten
report columns fit without horizontal overflow; resource partial2/maximum121KiB/
count3 remain visible, and scroll reaches export/copy/discard. Evidence is under
`/tmp/prisena-p4-accuracy-visual.log` and corresponding screenshots. Temporary Vite
was stopped. This remains presentation evidence, not native GUI acceptance.

Combined gate logs use `/tmp/prisena-p4-accuracy-*.log`; source timestamp refresh
before regeneration prevented incompatible shared-worktree artifact reuse. No
production change follows the combined tested SHA; subsequent evidence backfill
only updates these records and PR descriptions. Native GUI, NSSavePanel and
phase5 remain outstanding, with no repeated lock polling or claim of overall
completion.


The final warnings-denied workspace/all-target Clippy, rustfmt,83-schema wire
check, engine-free Host and **complete Worker feature/unit/Clippy/selection gate**
also pass. A structural comparison of all83 generated roots against the original
phase4 schemas confirms their enum/property/required supersets are retained.
No unresolved local Standards/Spec finding remains; Lead independent review is
still required. Production remains bound to `e094d980`; only documentation follows.


## Independent phase4 review repairs

Lead review rejected the earlier local clean conclusion with seven effective
findings. The repair preserves the already-pushed #602 accuracy commit2c3e95ca
and #601 five closed repairs. It closes:

1. Stale Off: revision validation, acknowledged park/drain and transition share
   one protection; barrier tests retain a later generation and park true Off,
   including a registration queued during park acknowledgement.
2. Worker projection: genuine scopes/resources produce final-JSON X/C and closed
   Worker metadata on dense owner/epoch lanes.65 crossing spans retain64 with one
   explicit omission; terminal-only/unproved starts remain unplaced.
3. Native proof: reserved clock1 retains conservative maximum uncertainty across
   frozen modes, including empty Watching after eviction. Wrong owner/generation
   or unproved metadata cannot widen it.
4. Loss: trusted endpoint/capture markers precede associated records; first-owner
   exclusion cannot erase loss. Source/pending/receiver overflow and association
   expiry retain record loss once. Refused authority mappings are unavailable,
   never fabricated record counts.
5. Nonwaiting loss: saturating incarnation-tagged atomics replace the loss mutex;
   deterministic producer-lock contention returns before guards release, and
   old generation loss cannot carry into a new recording.
6. Finalize: observed End follows terminal commit/state-lock wait; late cancel and
   missing Query envelope carry actual closed outcomes. Nonterminal accounting
   faults remain incomplete. Partial failure/cancel totals remain in the report,
   with no complete duration quantiles. Peak snapshots use the existing close
   transaction instead of extra diagnostic ledger locks under RuntimeState.
7. Ready isolation: local real startup pairs, endpoint-owned canonical cells and
   bounded trusted queues avoid diagnostic registry waits in startup/Ready/Jobs.
   Contention, full32 total admission and stale replacement cells have unit
   regressions; an ignored genuine described/supervised Ready test holds both
   diagnostic locks until actual Ready/directory observation finishes.

The real confined Sort export additionally checks X/C against canonical seq,
identity, timestamps/durations/bytes/counts and native error against the sampled
maximum, with before/recorder/after anchor uncertainty like production. Normal
and acknowledged Stop tails share that exact helper; a controlled2ms sampling gap
exports2100µs proof/anchor uncertainty, and a reversed bracket stays unplaced.

Earlier cross-worktree target evidence cannot bind a fixed SHA: Lead observed
workspace dependency inputs pointing at a different tree. This repair uses the
real private `observability-p4-streaming/target` directory, with one source tree,
features/profile and actual compiler inputs/binary hashes recorded. Only stale
workspace-package artifacts in the legacy task cache were cleaned (23.7GiB);
source, fixtures and prior evidence were preserved.

Fixed production repair: `685d00d6e33a154f6a3e7e3772119cec35cdbe72`;
test-import and guard-scope follow-ups: `717be921` / `215cac47`.
The final source `215cac47` passes rustfmt, warnings-denied workspace Clippy,
83 generated schemas/wire, registration/import/marks, six frontend selections
(including explicit profiling), engine-free Host and complete Worker feature
gates. Workspace unit run:759 passed/13 ignored; the subsequent test-only guard
scope correction also passes its real late-cancel regression. Bun:1559 passed,
30227 assertions; normal build has no Browser Mock assets. Opt-in native V1:9.
Formal Worker/Seatbelt tests:6 passed in15.51s, including actual Sort spill,
final-JSON Worker X/C and preserved maximum native proof/anchor uncertainty.
The additional described/supervised Ready/directory isolation test passes while
both diagnostic registry/transition locks are held. All new boundary/loss/partial
regressions are included; local Standards/Spec review has no remaining finding.

The product Worker was built from this private source with
`--no-default-features --features plugin-parquet,query,generate`, dev/test debug0,
incremental disabled; actual workspace `.d` inputs identify this tree and none
of the other observability trees. SHA-256:
`04268b66eb2e34f1ec1378b73c295594238a4bf502c72bf2652c3cfe8f155951`.
Browser Mock light/dark/system at1080×700/960×640 plus system-dark:70 checks
passed; screenshots and logs retain the private repair prefix in `/tmp`.
This is presentation/subprocess evidence, not native GUI acceptance.
Lead independent re-review, native GUI/NSSavePanel and phase5 remain pending;
overall closeout is not claimed complete.

### Phase5 cold-probe ordering follow-up

The real process-cold Open preflight exposed a proof-arrival ordering defect:
earlier Begin packets deferred for clock proof could be overtaken by End packets
later in the same batch. The controlled unit
`clock_reply_between_scope_edges_does_not_reorder_deferred_records` first failed
with `[End, Begin]`; the consumer now resolves Ready/Clock controls before the
bounded record pass. Original timestamps and all loss/closure facts are retained.
The fixed phase5 stack reruns the real cold probes and complete gates; those
results do not constitute native GUI/NSSavePanel acceptance.

The ordering repair is independently pushed on #603 as `8acd716a`. Its private
phase4 Host unit run has58 passed/3 ignored, with rustfmt and warnings-denied
Clippy passing. The [final phase5 validation](observability-phase5-verification-20261006.md)
includes the merged repair,762 workspace units and the same hash-bound release
Worker/harness for six formal spawned checks plus Ready/directory contention.
Both final cold conditions have no partial/unplaced/unaligned records or loss;
this provides actual subprocess closure of the ordering preflight finding.
The preceding sections preserve their historical SHA/gate counts; current
phase5 implementation/evidence is completed, while Lead review and native GUI
acceptance remain pending.

### Phase5 warm-Recording loss follow-up (Lead review, 2026-10-06)

Phase5's two warm Recording baselines lost 2 and 4 records (`localOverflow`).
Re-running the release baseline harness with temporary origin counters under full
CPU load reproduced the loss in one of three runs, reported by the Worker itself
(`workerPacket`), not by the Host queue or Job association. The cause was the
producer send path: a Job or Query thread sent its scope Begin/End directly, but
took the send and socket mutexes with `try_lock`, and the diagnostic thread holds
them every 10 ms to flush deferred records and poll. A collision dropped the whole
packet. The unit test `producers_never_lose_records_while_the_sender_is_busy`
first failed with 2 lost records while those locks were held.

Every producer now validates and enqueues its record into one bounded lock-free
1,024-record queue and never touches the socket. The Worker's diagnostic thread is
the only sender: at most 8 packets of at most 42 records per 10 ms turn, one
nonblocking send each. A batch refused by a full peer buffer or the 500 packets/s
budget is kept for the next turn; only a full queue or an invalid record is loss.
`a_full_peer_buffer_delays_records_without_losing_them` fails (688 of 1,024
arrive) when that batch is dropped instead. The previous concurrency test, which
accepted partial arrival, now requires all 64 scopes, Begin before End, and zero
loss. Because a batch now mixes Jobs, the Host delivers associated records at
once and holds only a not-yet-associated Job's records, counting only them as
lost after one second; `packet_and_association_loss_is_once_per_capture_and_independent_of_first_owner`
covers a mixed batch. ADR-0171 and the phase4 contract state these semantics.

With the fix, six full warm Recording baselines under the same full CPU load
(168 recorded Jobs) left all 20 coverage counters at zero. The workspace suite
(764 passed), Clippy with warnings denied, the diagnostics crate repeated 25 times
and the six spawned-Worker checks (including real Sort spill: count 3,
294,181,416 bytes) passed. Phase5 re-measures its baselines on this source. This
is not native GUI acceptance.
