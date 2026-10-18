# ADR-0181: Deliver a Run's complete metric evidence to the Workbench under a per-Run budget

> [!NOTE]
> **Superseded in part by
> [ADR-0183](0183-hold-a-runs-staged-evidence-to-its-limit.md).** "Staged
> evidence" is never passed: a Run it cannot hold whole gives up its metrics
> first, then each plan phase that does not fit, then its whole segment,
> each phase not kept being named in its Run envelope, and its Results are
> never affected. A Run's plan phases are held together to 16 MiB, past which
> a phase is not kept rather than the Run failed. The pool stays at least
> 16 MiB above the per-Run budget (`runMetricsMib + 16 ≤ stagedEvidenceMib`).
> Decisions 2–4 read with those changes; the rest stands.

- **Status:** Accepted on 2026-10-16 by the repository owner through the
  Query redesign map ([#649](https://github.com/prisena/prisena/issues/649));
  implementation pending. The decisions are recorded in
  [确定完整 metrics 的保存、按需读取与释放契约](https://github.com/prisena/prisena/issues/654#issuecomment-6207290343),
  and the budget values in
  [收敛 Query 重设计规格与完整采集的验收边界](https://github.com/prisena/prisena/issues/656).
- **Date:** 2026-10-16
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0163: "A receipt that does not confirm a claim cannot install a
    result", for a Query whose Results were fully fetched and decoded when its
    Worker was lost before the acknowledgement: those Results install and the
    Run stays Succeeded.
- **Extends:**
  - ADR-0163's ownership transfer to Run Evidence: delivered evidence belongs
    to the Workbench, survives Worker loss through its Workbench objects, and
    no per-Run native reference is added.
  - ADR-0168: results still travel on the bulk lane's `FetchResult`, which
    gains the evidence segment's chunk ordinal. A canceled or failed Query
    that leaves claimable evidence sends its last snapshot once that evidence
    is claimed or discarded, as the snapshot rule already reads.
- **Unchanged:**
  - ADR-0155 decision 7: binary payloads are raw IPC responses, nothing polls,
    and no payload is fetched twice.
  - The Results bounds (retained rows, cell characters, the Job's result
    allowance) and the read-only SQL and source-Revision guards.
  - ADR-0180's lifecycle and Capture Outcome.

## Context

A Run's metrics used to travel in the JSON header of its Results frame,
capped at 64 per operator, 16 labels per metric, fixed field lengths and
2,048 projection nodes, and the header was encoded before the rows, so it
spent their allowance. The recorded job-37 holds 1,046 observations; the
capture kept 432.

ADR-0180 requires everything the engine exposed when collection is on. A
Run's observation count has no natural ceiling (it grows with operators,
partitions and labelled metrics such as `send_time` per output partition),
DataFusion offers no paged metrics API, and each message across the process
boundary is bounded: 64 KiB control messages, a 60 KiB result envelope, a
64 MiB raw payload. The WebView must stay responsive and must never be asked
to hold a dataset it cannot.

## Decision

1. **The Workbench owns delivered evidence.** After the terminal barrier the
   Worker hands its frozen observations to the WebView and drops its copy on
   acknowledgement. From then on they belong to the Run's Workbench objects,
   as its Results do: the Run Tab holds them, closing it releases them,
   Editor Windows project the owner's copy, and they stay readable after
   Worker loss. Search, sorting and facets run in the WebView over the
   delivered evidence.
2. **One Job, two parts.** A Query Job's result is its Results frame plus one
   Run Evidence segment. The segment is an encoded byte stream fetched by
   ordinal in fixed chunks of 1 MiB, each once, after the Results frame; one
   acknowledgement then settles both. Chunks do not follow observation
   boundaries, so any single observation arrives whole. The terminal envelope
   (at most 60 KiB) states the Capture Outcome and the segment's observation
   count, byte length and chunk count.
3. **What travels where.** The Results frame keeps columns, rows, batch
   summaries and coverage, and the Job's result allowance serves the rows
   alone. The segment carries the four plan phases first, then the operator
   instances, the observations and the engine summaries. A canceled or failed
   Run with partial metrics delivers its segment without a Results frame; a
   Run with metrics off delivers the plan phases only. Plan phases keep their
   own limits (1 MiB of Raw text per phase, 2,048 nodes per projection).
4. **A per-Run budget, never a truncation.** The Worker Job setting "Metrics
   budget for one Run" (`runMetricsMib`, default 64 MiB, 16–512 MiB), frozen
   with the Job, counts every non-plan byte of the segment while the Worker
   freezes. Past it the Worker stops, discards everything it froze and
   records `notKept` (exceeds budget, with the budget and "at least N
   observations"). Nothing truncated is kept; the Results and the plan phases
   are unaffected. The Worker setting "Staged evidence" (`stagedEvidenceMib`,
   default 256 MiB, 64–2,048 MiB, never below the per-Run budget) bounds the
   segments waiting to be fetched at once; overflow at freeze time is the
   same `notKept` and never turns a submission away.
5. **Interrupted delivery keeps the Results.** When the segment cannot be
   fully delivered after the Results were decoded (the Worker stopped, a
   chunk was refused or expired, a chunk failed validation), the Run stays as
   the Worker reported it with its Results, the plan phases that arrived
   complete are kept, the others are marked unavailable, and the capture is
   `notKept` (delivery interrupted). Observations arrive whole or not at
   all. A cancel during delivery is `notKept` (canceled while keeping).
   Closing the Run Tab during delivery releases the Job and fetches nothing
   more.
6. **Run-local identity.** The Worker numbers operator instances in a
   deterministic pre-order walk of the actually executed graph, implicit
   wrappers included; a shared instance gets one number and lists every
   parent edge. An observation is identified by its operator instance and its
   position in that instance's `MetricsSet`, and observations that repeat a
   name, partition and labels are each kept. Partitions are the engine's
   (none means all of an operator's partitions) and labels stay ordered
   lists. Executed-phase projection nodes name the operator instance they
   draw. These identities hold within one Run only.
7. **Exact encoding.** Every record of the segment is a Rust-defined wire
   type with generated TypeScript types and validators, written one JSON
   record per line. Every engine integer (counts, gauges, nanoseconds, the
   three pruning parts, ratio parts and totals) is a decimal string: the
   frontend sums with `BigInt` and never passes them through a JavaScript
   number. Timestamps are UTC RFC 3339 strings at full nanosecond precision,
   and `null` when none was recorded.
8. **Engine summaries only.** For each operator instance the Worker merges
   observations of one name and one variant with the engine's own rule
   (DataFusion's `MetricValue::aggregate`: counts, gauges and times added, the
   earliest start and the latest end, each pruning part added, ratio parts
   and totals added). It never merges one name across two variants, where the
   engine itself would panic, and never merges Custom metrics. Each summary
   names its rule and source observations; a time summary also states how
   many of them recorded a value. The frontend implements no merge rule and
   computes no other statistic.
9. **Release.** The Worker drops a staged segment on acknowledgement,
   discard, release or unclaimed expiry. The Workbench drops a Run's evidence
   when its Run Tab closes, and the Session is released when its last File or
   Run Tab closes.

## Consequences

- The Results header becomes `prisena-query-run-result-v3` without plan
  evidence; the segment's record types are new; `QueryRunEnvelopeV1` gains
  the Capture Outcome and the segment's counts; `FormatJobResultRequest`
  gains the chunk selection; `WorkerJobSettingsV1` gains two settings (22 to
  24). The metric entries of `PlanEvidenceLimits`, `RunMetric` and the metric
  shortfall kinds go. All are regenerated with `bun run wire:write`.
- The WebView's evidence grows with the number of open Run Tabs. Each Run is
  bounded by its budget; there is no total cap and nothing closes on its own.
- The Browser Mock's Query recording is recorded again in the new shape.
- The owning guides change with the implementation: the Query runtime,
  payload table, plan evidence limits, Job channel and results sections of
  `docs/PLUGINS.md`; Query and result ownership in `docs/ARCHITECTURE.md`;
  the frontend rule in `AGENTS.md` that a result arrives as one framed raw
  response; and `docs/APPLICATION_SETTINGS.md` for the two settings.

## Rejected alternatives

- **Keep observations in the Worker and read windows on demand**: what a
  reader had not opened would be lost with the Worker, and it needs the
  per-Run native reference ADR-0163 rejected.
- **Hand them to the Host**: the engine-free Host would have to understand
  observations to search them.
- **Write them to a Worker temporary file**: orphaned files on a crash, and
  the same Worker-loss gap unless the Host reads them.
- **Push them on the Job's Channel before the terminal event**, or **run a
  second read Job per Run**: the first ties the terminal event to the
  WebView's pace; the second adds a queue slot, a second terminal and a gap
  in which the Worker must keep the evidence.
- **Use the existing unclaimed-result pool as the budget**: whether a Run
  keeps its metrics would depend on other Jobs. **No budget**: an extreme Run
  could kill the Worker, Results included, or the WebView.
- **Arrow IPC for the segment**: its fixed shape would need a hand-written
  TypeScript schema check.
- **Prisena-computed medians, averages or subtotals**: figures the engine
  never defined.

## Revisit conditions

- Acceptance at the default budget's largest Run shows a noticeable wait
  between a Run's end and its page, or main-thread search and sorting beyond
  the bounds the acceptance sets.
- DataFusion offers paged or streaming metrics, or structured Custom values.
- Runs gain persistence across launches.
