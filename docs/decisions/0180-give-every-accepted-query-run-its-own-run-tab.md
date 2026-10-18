# ADR-0180: Give every accepted Query Run its own Run Tab and report its metrics capture apart from it

> [!NOTE]
> **Superseded in part by
> [ADR-0183](0183-hold-a-runs-staged-evidence-to-its-limit.md).** Decision 9's
> "all four plan phases stay" holds within a Run's evidence bounds: a plan
> phase that does not fit the 16 MiB plan bound or the Worker's staged
> evidence is not kept and is named in the Run's envelope, while its Results,
> row and batch totals, duration and engine version are never affected. The
> rest stands.

- **Status:** Accepted on 2026-10-16 by the repository owner through the
  Query redesign map ([#649](https://github.com/prisena/prisena/issues/649));
  implementation pending. The decisions are recorded in
  [确定 Query 草稿、当前执行与历史 Run 的身份和切换规则](https://github.com/prisena/prisena/issues/652#issuecomment-6159315139)
  and
  [确定可选 metrics 采集的完成、失败与取消语义](https://github.com/prisena/prisena/issues/653#issuecomment-6196381324);
  this record states the lifecycle and capture contract they share and leaves
  presentation to the owning guides.
- **Date:** 2026-10-16
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0018: "A successful query updates only its Session's Latest successful
    Run pointer and creates one new Run Tab"; "Later successful queries create
    later Run Tabs"; "A File Tab exposes no Latest Run destination or prior
    Run summary. Successful execution is the only automatic Run-Tab creation
    path"; "Closing a Tab removes only that work item", for a queued or running
    Run's Tab; and the consequence that open Run Tabs "disappear when closed",
    which now leaves a Run Record.
  - ADR-0145: "Query loss remains on the File Tab and preserves the prior
    successful Latest Run", and Reopen copying "no Latest Run", which now also
    carries the metrics choice and a successor link.
- **Amends:** ADR-0172's decision 2 reads "its Run is queued or running" for
  "its Query is running". Its revisit condition, a Tab's own Close that asks
  first, has come true; decision 8 below records the choice.
- **Unchanged:**
  - ADR-0018's File Tab binding, Pane-local Tab groups and the release of the
    native Session after the final File or Run Tab referencing it closes.
  - ADR-0019: Tabs, Sessions and Runs are not persisted across launches.
  - ADR-0142: one unfinished Query per Session, and a Job's policy captured at
    admission.
  - Read-only SQL and source-Revision validation.

## Context

Until now a Query became a Run only when it succeeded. Success created one
Run Tab and moved the Session's Latest successful Run pointer; a failure or
cancel stayed on the File Tab and left no Run. Metrics were captured on every
Run, capped at 64 per operator, and travelled inside the Results frame.

The owner redesigned Query around one page per Run
([用原型选择 SQL、结果、计划与性能分析的同一工作面](https://github.com/prisena/prisena/issues/651#issuecomment-6158525181)):
each Run opens its own Run Tab, and Results, Plan and Profile are equal views
of it. Detailed metrics collection is on by default, can be turned off before
a Run, and when on must keep everything the engine exposed for that
execution. That needs a Run that exists from the moment it is accepted, and a
record of what became of its metrics that does not overturn the Run itself.

DataFusion 55.1.0 has no general switch for its own counters and no barrier
that proves every producer has stopped
([研究结论](https://github.com/prisena/prisena/issues/650#issuecomment-6140208614)).

## Decision

### Runs and Run Tabs

1. **A Run exists from acceptance.** A submission the Host and Worker accept
   (the Job's `submitted`) is an Execution Run: it gets its Run number and its
   Run Tab at once, in the Pane where its File Tab is, and keeps both whatever
   its outcome. A submission refused before acceptance (Host or Worker
   admission, a full queue, an oversized request, canceled credentials) is not
   a Run: no Tab and no number; its reason stays beside Run on the editor
   page.
2. **Run numbers** are assigned at acceptance, increase from 1 within a
   Workspace, and are never reused or persisted. Failed and canceled Runs
   keep theirs.
3. **Current Run** is the Session's most recently accepted Run, whatever its
   state. The Latest successful Run pointer is removed. The editor page
   compares its draft with the Current Run's SQL, ignoring whitespace-only
   differences.
4. **One Run at a time per Session, started only from the editor page.**
   While the Current Run is queued or running the Session starts no other
   Run and Run becomes Cancel. Query Current File goes through the editor: it
   replaces the draft as one undoable edit, then starts a Run as Run does.
5. **The Run Input freezes at acceptance**: the SQL and the Capture Profile
   (decision 9), taken from the Session's draft and its metrics choice.
6. **Closing a Run Tab releases its evidence.** Closing a queued or running
   Run's Tab cancels the Run after a confirmation; a late cancel still closes.
   The Session's Runs menu keeps a Run Record (number, SQL, state, duration,
   whether metrics were collected; no evidence) for every Run whose Tab is
   open and for at most the 100 most recently closed ones, dropping the
   oldest silently. A closed Run Tab is not reopened; its record offers Use
   this SQL. Records end with their Session.
7. **Worker loss** fails a queued or running Run as `workerLost` on its own
   Run Tab; ended Runs stay readable. Reopen and Open Latest create a new
   Session that carries the draft, the metrics choice and the page position,
   with an empty Runs menu and no Current Run. Reopen records a successor
   link, so the old Run pages' Use this SQL and Edit SQL reach the new editor.
8. **Closing an Editor Window by hand** closes its Tabs as ADR-0172 does,
   except that a queued or running Run's Tab is neither asked about nor
   canceled: it returns to the main window. Quitting the application cancels
   running Runs without asking, as before.

### The metrics capture

9. **The Capture Profile** in the Run Input holds
   `runtimeMetrics: collect | off`, an enumeration that may later gain
   depths. The choice is kept per Session beside the draft, defaults to
   `collect` for a newly opened file and freezes at acceptance. `off` stops
   Prisena's capture only: nothing traverses, freezes, formats or keeps
   runtime metrics. Results, row and batch totals, the Run's duration, the
   engine version and all four plan phases stay; the Executed phase is kept
   without runtime metrics. No claim is made that the engine's own counters
   cost nothing.
10. **Every collected Run has a Capture Outcome, apart from its state:**
    `notCollected`, `complete`, `incomplete` (with its reason), `partial`
    (up to a cancel or a failure) or `notKept` (with its reason).
    - `complete` only past a **terminal barrier**: the producers this
      execution started and their cleanup have stopped, late registrations
      have ended, and the observations are frozen along the actually executed
      graph, including the implicit `CoalescePartitionsExec` a multi-partition
      root receives. The wait is bounded at 2 s after the root stream ends;
      when quiescence cannot be proven in that time the outcome is
      `incomplete` and says why.
    - A cancel or a failure during execution stops the started producers
      within the same 2 s bound and freezes what they had reported: `partial`,
      running totals at that moment, never complete.
    - A failure to freeze, encode, stay within budget or deliver, or a cancel
      after the Results are in, is `notKept` with its reason (ADR-0181).
    - A planning failure, and Worker loss before the Run ends, produce no
      capture outcome.
11. **A capture never changes the Run's state** and never reruns SQL. A Run
    has one terminal state that carries both its Results and its Capture
    Outcome; there is no Results-first, metrics-later publication.
12. **Evidence comes from the executing instance only**: the exact executed
    physical plan, never a rebuilt equivalent. Once frozen, the plan objects
    are released and only the frozen copy is read.
13. **Values keep the engine's meaning.** A Time of zero reads as not
    recorded, keeps its raw 0 and still counts in summaries, which state how
    many observations recorded a value. A missing Timestamp is not recorded. A
    Custom metric keeps its name, partition, labels and the engine's native
    display only; it counts toward completeness and is never summed.
14. **The structured observations are the complete metric evidence.** The
    Raw Executed text keeps its own stated limit and points to Profile when it
    is cut; no metric is parsed from Raw. A projection's node and attribute
    limits never make an observation unreachable, because observations belong
    to operator instances of the executed graph, not to projection nodes
    (ADR-0181).

## Consequences

- Canceled and failed Runs with partial metrics show Plan and Profile, with
  Results unavailable and saying why.
- `QueryRequestV1` gains the Capture Profile and a Run's terminal result
  carries its Capture Outcome; the frozen observation model of ADR-0181
  replaces `RunMetric`. The wire types are regenerated with
  `bun run wire:write`.
- The Workbench opens a Run Tab at acceptance, keeps Run Records and the
  successor link, and lets a running Run's Tab close after asking.
- The owning guides change with the implementation, not before: the File/Run
  lifecycle in `docs/agents/inspection-contracts.md`, Workspace, Session and
  Run lifetime in `docs/ARCHITECTURE.md`, `docs/PRODUCT_MAP.md`, the closed
  `{sql}` request in `docs/PLUGINS.md`, step 4 of `docs/LOCAL_ACCEPTANCE.md`
  and "cannot replace Latest Run" in `SECURITY.md`.

## Rejected alternatives

- **One shared work surface** for the editor and the current Run's evidence
  (layouts A–D of the work-surface prototype): the owner chose one page per
  Run.
- **Success-only Run Tabs**, with failures and cancels left on the editor:
  a Run would not exist until it succeeded, and its partial metrics would
  have nowhere to live.
- **Publishing Results first and metrics later**: two terminal moments for
  one Run.
- **A boolean metrics flag**: it cannot grow a depth.
- **Calling an unproven or partial capture complete**, or **rerunning SQL**
  to complete a capture.

## Revisit conditions

- Acceptance measures a noticeable wait between a Run's end and its page
  (ADR-0181): reconsider a two-phase publication.
- DataFusion gains a quiescence barrier, paged metrics or an instrumentation
  switch.
- Runs gain persistence across launches (ADR-0019).
