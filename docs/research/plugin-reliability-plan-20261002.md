# Plugin reliability implementation plan, 2026-10-02

Requested by the owner after the [architecture assessment](plugin-architecture-assessment-20261002.md)
and [Claude follow-up verification](plugin-architecture-claude-followup-20261002.md).
Base: `495c8098149d45ef60fe0667f6edaca24b223199`, plus the research documents.
This ledger distinguishes implemented work from later design candidates; it is not native acceptance.

## Direction and sequence

Keep one statically selected Worker binary, one process per plugin, the shared
Document/Query interfaces, Window authority and frozen Session producers.
Implement one reviewable correctness slice before changing retained-result
ownership or introducing authoring abstractions. No new integration-test
target, CI workflow, plugin package, dependency pin or Tauri permission is required.

| Phase | Scope | Exit condition | Status |
| --- | --- | --- | --- |
| 1 | Document block state, raw native import gate, known-Job observation timeout recovery | Regression tests fail before repair and pass after; frontend/Rust gates and native smoke documented | Merged in [#555](https://github.com/prisena/prisena/pull/555), `d1c2a5b4`; [verification](plugin-reliability-acceptance-20261002.md) |
| 2a | Delivered-result accounting and lifetime | Acknowledgement transfers payload ownership; bounded exact receipt reconciliation; repeated Preview/Query claims do not accumulate Host payloads | Merged in [#556](https://github.com/prisena/prisena/pull/556), `d3b7201e`; [ADR-0163](../decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md), [acceptance](plugin-result-ownership-acceptance-20261003.md) |
| 2b | Bounded operation diagnostics | Safe planning errors and projection domain failures reach the UI; control replies omit detail or refuse an oversized base | Merged in [#557](https://github.com/prisena/prisena/pull/557), `f0ef1fc4`; [ADR-0164](../decisions/0164-preserve-bounded-operation-diagnostics.md), [acceptance](plugin-operation-diagnostics-acceptance-20261003.md) |
| 3a | Bounded Document construction | Parquet and CSV share UTF-8 and ordered-prefix row collectors without moving format semantics | Merged in [#558](https://github.com/prisena/prisena/pull/558), `fac03f37`; automated checks and fresh native Open/Schema/Preview follow-up passed. [Verification](plugin-authoring-verification-20261003.md) |
| 3b | Operation authoring conformance | Valid operation fixtures prove compiled handler coverage; no new declaration authority | Merged in [#559](https://github.com/prisena/prisena/pull/559), `7b9059b2`. [Verification](plugin-authoring-verification-20261003.md) |
| 4 | Build-flavor pairing and performance experiments | Mixed default/development behavior matrix; measured projection, query-executor and poll-lag costs before changing their implementation | Merged in [#560](https://github.com/prisena/prisena/pull/560), `4f45a561`. [Report and raw samples](plugin-runtime-probes-20261002.md) |

## Phase 1 design

### A. A replaced page cannot inherit another block's rows or local state

The existing wire carries blocks in a page array without stable block IDs.
Do not add a new wire identity just to repair current consumer ownership.

- On successful whole-page replacement, compare each old inline rows slot
  with the new slot's operation, using semantic JSON equality. Preserve a
  slot only when it still represents the same operation in the same position.
- Remove settled and pending rows state for changed, moved or removed slots.
  A late response then has no matching request ID and cannot install itself.
  Apply this to every File Tab referencing the replaced Session.
- Scope React block presentation to the delivered block object. A replacement
  remounts block-local state; ordinary progress, hover and shared Editor Window
  projections keep the existing page identity. This is presentation identity,
  not a Worker resource, source revision or authorization handle.
- Keep the independent Preview slot's operation matching and same-operation
  inline paging behavior intact.

Regression cases: settled A then swap A/B; pending A then swap then complete;
removed slot; equivalent operation with different object-key order; same-operation
paging; multiple File Tabs; custom presentation identity after replacement.

### B. The plugin import gate checks direct native package access

- Reject `@tauri-apps/api` and its subpaths, plus `@tauri-apps/plugin-*`,
  from plugin implementation code. Treat static imports, exports, type imports,
  literal dynamic imports and literal `require` consistently.
- Preserve ordinary React/Arrow imports and the shared presentation interface.
- Check reachable allowed presentation barrels for direct native package
  access without turning the rule into an unrestricted whole-application audit.
- The check remains dependency hygiene for trusted code, not an OS sandbox
  or a substitute for native source authority.

Regression cases: direct, re-export, dynamic/type-only/native plugin package,
allowed external libraries and a shared barrel.

### C. A recoverable observation timeout must not orphan a known Job

- Scope this repair to a named Job's `PollJobs` timeout while its epoch is
  still live. Other source/owner/epoch failures remain terminal.
- Keep the Channel/watch and cancellation route after an isolated timeout;
  no invented Worker reading and no resubmission. A successful read resets the
  consecutive timeout count.
- After three consecutive observation timeouts, request cancellation of that
  exact Job, retrying only an unacknowledged idempotent cancel, then continue
  observing its actual terminal state.
- Bound unresolved recovery by the Job's frozen cancel-drain budget plus
  two maximum control-call allowances. Expiry fences only the original epoch
  and closes its real lanes, allowing supervision to reap it; it cannot fence
  a later Retry epoch. This last resort affects peers in that shared plugin
  process and must not occur for a single transient timeout. An independent
  watchdog prevents batch reads or credential waits from delaying that deadline;
  cached terminal results and source/owner refusals take precedence over fencing.
- Keep unknown-submission lookup and credential-resolution/supply behavior
  explicitly outside this first repair; they require their own reconciliation
  tests before changing them.

This cross-layer recovery choice is recorded in ADR-0162. Test time is
controlled so recovery-budget cases do not sleep for real minutes.

Regression cases: one timeout then success; successful reads reset the count;
three timeouts cancel only the original Job; recovered cancellation drains to
one terminal; exhausted recovery closes the old epoch; Retry identity stays
untouched; owner/epoch failure remains terminal; no duplicate submission.

## Phase 2 design work, before implementation

Measure native delivered count/encoded bytes separately from frontend
Document/Run references and process RSS. Include repeated Preview paging,
not only successive Queries. The old 2026-09-26 footprint measurements remain
historical evidence, not this baseline.

Specify result ownership for open Run Tabs, Latest Run, detached Editors and
in-flight transfer/acknowledgement. Only unreferenced results may be released;
Worker loss must not erase delivered immutable evidence. Do not silently add
eviction, a disk cache, or a new process memory guarantee. Record any changed
cross-process release contract before shipping it.

Phase 2b implements the diagnostic contract in ADR-0164: typed SQL/schema
planning detail, preserved projection domain identity and explicit response
omission. Structured SQL spans are deferred. Its eight-Job Host batches do not
change the protocol's 256-Job request limit or promise that every base response
fits 64 KiB; oversized bases remain `ResourceExhausted`. Phase 4 must measure
the extra control-call cost before changing that batch policy.

## Phase 3 and 4 decision gates

Prefer narrow bounded text/row collectors and owner-aware adapter Session
helpers backed by the two existing implementations. A typed operation builder
earns adoption only if it removes declaration/handler drift rather than moving
strings into another framework. Format facts stay in their adapters.

Do not switch Query runtimes, projection scheduling or Host polling based only
on architectural analogy. Compare controlled workloads, cancellation latency
and resource use; keep the exact executed plan's evidence. Build identity is
contract identity: a separate build-flavor decision must be justified by the
existing default/development mixed-build scenario, not a revival of receipts.

## Verification and reporting

Phase 1 requires focused regressions, full Bun tests/build, import checks,
locked Rust format/tests/Clippy, wire/plugin consistency, selected frontend
and Worker/Host gates. Browser Mock validates presentation in light/dark/system
and minimum size; the native app validates Open, Page detail, Preview paging,
Query success/failure/cancellation, Generate and shutdown. Fault-injection tests
are reported separately from native UI observations.

Use an isolated smoke app and disposable generated output; do not change the
tracked fixture or user preferences. Preserve the research probe as historical
evidence or convert it to a post-fix verifier explicitly, rather than leaving
a script that silently asserts obsolete behavior.

The owning guides and changelog are updated with implemented behavior only.
Each later phase remains planned until its design, implementation and relevant
verification are complete. The owner subsequently requested that each completed slice be opened as a PR and merged after review and verification. Deliver later phases the same way.


## Final design decisions from the staged work

The shared helpers stop at mechanisms already used by both adapters. Operation
conformance proves catalog/handler coverage without adding a second declaration
DSL or a public SDK abstraction. Owner-aware Session construction remains in
the current runtime/adapter interfaces; no demonstrated duplication justified
another wrapper in this series.

Phase 4 answers the measurement questions and keeps production choices deferred:
release guarded-provider workloads, multi-Window resource use and complete Job
drain must precede an executor change. Runtime destruction in the probe is not
proof that all Job/source-guard/permit lifetimes have drained. The watch samples
have one controlled Job and predate phase 2b's smaller Host batches; they do not
measure multi-Job/multi-Window control-call cost. A build behavior profile is a
separate release requirement and would need an ADR and actual spawned-binary
pairing tests. Projection scheduling and protocol redesign have no demonstrated
failure here that warrants changing them in this implementation series.


## Delivery checkpoint

PRs #555 through #560 are merged. #558 has all automated checks and its fresh
native Open/Schema/Preview follow-up complete, against `728dbb01` on 2026-10-03.
#559 and #560 have all relevant automated checks complete. After their ordered
squash merges, `main` at `4f45a561` had exactly the same tracked file tree as the
tested `728dbb01`; rebase/retarget changed ancestry only. The native verification
notes and sanitized observations are delivered separately in
[#561](https://github.com/prisena/prisena/pull/561). Earlier native records were
not substituted for the completed helper check, and publication does not create
another native acceptance run.
