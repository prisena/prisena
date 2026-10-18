# ADR-0183: Hold a Run's staged evidence to its limit, giving up metrics before plan phases

- **Status:** Accepted on 2026-10-18 by the repository owner after the
  acceptance review of the Query redesign (map
  [#649](https://github.com/prisena/prisena/issues/649)), answering "when the
  staged pool cannot hold a Run's segment, which rule wins?": the limit wins.
  Implemented with this record; the native walk is the owner's acceptance
  step (`docs/LOCAL_ACCEPTANCE.md` step 4).
- **Date:** 2026-10-18
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - [ADR-0181](0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)
    decision 2: "A Query Job's result is its Results frame plus one Run
    Evidence segment", for a Run the staged evidence admits nothing of.
  - ADR-0181 decision 3: "The segment carries the four plan phases first",
    and "a Run with metrics off delivers the plan phases only", which now
    read "the plan phases it keeps".
  - ADR-0181 decision 4: "the Results and the plan phases are unaffected",
    "never below the per-Run budget" and "overflow at freeze time is the same
    `notKept`", for what the staged evidence and the plan phases' own bound
    cannot hold; the matching clauses of the
    [#654 resolution](https://github.com/prisena/prisena/issues/654#issuecomment-6207290343).
  - [ADR-0180](0180-give-every-accepted-query-run-its-own-run-tab.md)
    decision 9: "all four plan phases stay", for the same Runs.
- **Unchanged:**
  - ADR-0181 decisions 1 and 5–9: Workbench ownership, interrupted
    delivery, Run-local identity, exact encoding, engine summaries and
    release; the 1 MiB chunks, the per-Run budget ("Metrics budget for one
    Run", `runMetricsMib`), what it counts and its `notKept` outcome.
  - ADR-0180 decisions 10 and 11: the Capture Outcome, and a capture never
    changes the Run's state.
  - The Results bounds, the read-only SQL and source-Revision guards, and
    ADR-0155 decision 7.

## Context

ADR-0181 lets a Run's evidence leave the Results frame for a Run Evidence
segment staged in the Worker until it is fetched. Two bounds hold it there:
the per-Run budget for its metrics and "Staged evidence"
(`stagedEvidenceMib`), the Worker-wide bound on the segments waiting to be
fetched. ADR-0181 decision 3 says the segment carries the four plan phases,
and decision 4 that the Results and the plan phases are unaffected and that
staged evidence overflowing at freeze time is the same `notKept` as a
metrics budget passed.

The acceptance review of the redesign found two ways a Run's evidence
escaped its bounds:

- The staged evidence ledger reserved a segment's head, plan pages and
  sealing chunks without checking them, so the segments waiting to be
  fetched could pass `stagedEvidenceMib`.
- A Run whose plan phases together passed the 16 MiB they are held to
  failed `resultTooLarge` (`plan-evidence`) although its Results had
  succeeded. A statement whose optimizer folds a 1.1-million-character
  literal into every later plan phase was one.

Holding the pool exactly while never failing a Run cannot also keep every
plan phase: when the pool cannot hold a Run's plan phases, either the limit
is passed or a phase is not kept. Asked which rule wins, the owner chose the
limit.

## Decision

1. **The limit wins.** Nothing staged passes "Staged evidence". It counts
   every byte of every segment waiting to be fetched (head, plan phases,
   metric section and end, each chunk at its exact length), and a segment
   is sealed only when the ledger admits all of it at once. Nothing is
   reserved at admission, so the limit never turns a submission away.
   Lowering it evicts nothing already staged; later Runs keep only what fits
   beneath it.
2. **What gives way, in order.** A Run whose whole segment the staged
   evidence cannot admit keeps less:
   1. first its metrics: the segment keeps the plan phases without operator,
      observation or summary records, and its Executed phase names no
      operator instance; the capture is `notKept` (exceeds budget,
      `stagedEvidence`, with the limit in MiB and at least how many
      observations it held), never a subset;
   2. then plan phases: each is kept in the executor's order while it fits,
      one that does not fit is not kept, and a later one that fits is still
      kept;
   3. then the whole segment, when the staged evidence admits not even its
      head and end: the Run has no segment, and its envelope states no byte
      and no chunk.

   The Results are never affected, and evidence never decides a Run's
   state: a Run whose Results succeeded stays Succeeded.
3. **Plan phases keep their own limits.** Each phase keeps ADR-0181's limits
   (1 MiB of Raw text, 2,048 nodes per projection), and the phases of one
   segment are held together to 16 MiB, outside the per-Run budget. A phase
   that would pass those 16 MiB is not kept as in decision 2.2; it no longer
   fails the Run.
4. **A phase not kept is named.** Every phase a segment does not keep is
   named once, in order, in the Run envelope's
   `evidenceSegment.planPhasesNotKept`, with the bound it did not fit:
   `planPhases` (16 MiB) or `stagedEvidence` (the limit in MiB). The
   segment's end states the phases it holds. The Results' coverage counts a
   phase not kept among the Run's phases (`totalPlanArtifacts`) but not among
   those kept (`retainedPlanArtifacts`), and a Run that keeps no phase states
   its plan evidence `notRetained` (`planPhasesNotKept`).
5. **One capture claim for every succeeded Run.** A succeeded Run takes its
   capture claim exactly once, after its segment is sealed or found absent,
   whether it kept metrics, kept none or collected none. A reader's cancel
   that comes first stops only the capture (`notKept`, canceled while
   keeping), including one during the wait for the Query runtime's last
   cleanup past the terminal barrier's bound; one that comes after is too
   late (`AlreadyApplied`, `kept`) for every Run alike, as for a published
   Generation.
6. **One Run at its full budget always fits.** The settings constraint
   `run-metrics-fit-staged-evidence` becomes
   `runMetricsMib + 16 ≤ stagedEvidenceMib`, so an empty pool always holds a
   Run at its full metrics budget beside its plan phases, and decision 2
   applies only while other segments wait. The catalog's constraints gain a
   `margin` (16 MiB here, 0 for the others). The Host, the Worker and the
   WebView refuse a new pair that does not meet it, never lowering either
   value. The widest budget, 512 MiB, needs a pool of at least 528 MiB; the
   smallest pool, 64 MiB, holds a budget of at most 48 MiB; the defaults (64
   and 256 MiB) meet it.
7. **A pair saved under the earlier rule still reads.** A Settings Document
   or portable export may store a budget at most the pool but less than
   16 MiB below it, which ADR-0181 admitted. It opens as before, never as
   damaged, and keeps both values as stored through every commit until the
   reader changes one of them. New Query Jobs freeze the pool less 16 MiB as
   their budget, so the pool the reader chose is never passed, and the
   Settings view states that budget (`workerJobs.runMetricsMibInEffect`) on
   the budget's row. Assigning either value is new input and meets the
   current rule.

## Consequences

- Wire: `QueryEvidenceSegmentV1` gains `planPhasesNotKept`
  (`QueryPlanPhaseNotKeptV1`, `QueryPlanPhaseBudgetV1`) and a segment's end
  may state fewer than four phases; `WorkerJobSettingConstraintV1` gains
  `margin`; `WorkerJobsProjection` gains `runMetricsMibInEffect`. All are
  regenerated with `bun run wire:write`. The Worker Job catalog's identity
  changes, so a Worker and Host of different builds do not interoperate.
- The runtime and the Host accept a succeeded Query result without a
  segment; the WebView's claim then fetches no chunk and acknowledges the
  Results alone.
- What the WebView shows: Plan names each phase not kept once with its bound
  ("… was not kept: it would have passed the 16 MiB the plan phases of one
  Run are held to together", or "… the Worker's 256 MiB of staged evidence
  was full"), apart from phases whose delivery stopped; Plan's "N of M plan
  phases" and its Tab count only the phases the segment holds; Profile
  states the staged evidence that was full and at least how many
  observations the Run held; a Run with no segment keeps its Results, and
  its Plan names every phase not kept. Settings states the headroom in
  Staged evidence's description, refuses a pair without it, and states the
  budget Runs use for a saved pair without it.
- A Run whose metrics fit its budget can still keep none while other
  segments wait to be fetched; a segment goes when its Run's delivery is
  acknowledged, discarded or released, or when it expires unclaimed.
  Profile says so and points to Staged evidence in Settings.
- The owning guides change with this record: `docs/PLUGINS.md` (Query
  runtime, results and staging), `docs/ARCHITECTURE.md`,
  `docs/APPLICATION_SETTINGS.md`, `docs/PRODUCT_MAP.md`,
  `docs/LOCAL_ACCEPTANCE.md` step 4 and `CHANGELOG.md`.

## Rejected alternatives

- **Let plan phases pass the limit**, as ADR-0181 read: the pool would no
  longer bound what a Worker holds, and nothing would bound its plan phases
  across Runs.
- **Fail the Run**, as before, **or refuse its submission** while the pool
  is full: a Run whose Results succeeded would be lost to its evidence, and
  admission would depend on other Runs' evidence still waiting to be
  fetched.
- **Reserve room for plan phases at admission**: a Query would wait or be
  refused for evidence it may never produce.
- **Give up plan phases before metrics**: every Run has plan phases, they
  are bounded at 16 MiB and Plan reads them, while metrics can take 512 MiB
  and Profile already states when none were kept.
- **Keep the plain `≤` constraint**: a Run at its full budget could keep no
  metrics with nothing else staged.
- **For a pair saved under the earlier rule:** treating the document as
  damaged would stop a document that was valid the day before, and with it
  the Worker policy applied at launch; lowering or raising a stored value on
  read, or at the next commit, would change what the reader saved without
  their action; sending the pair unchanged would have the current Worker
  refuse the policy and block every Job.

## Revisit conditions

- Acceptance shows plan phases given up beneath the default pool in
  ordinary use.
- The plan phases' 16 MiB bound or the per-Run budget's range changes: the
  constraint's margin follows the bound.
- DataFusion offers paged or streaming metrics, or Runs gain persistence
  across launches (ADR-0181's revisit conditions).
