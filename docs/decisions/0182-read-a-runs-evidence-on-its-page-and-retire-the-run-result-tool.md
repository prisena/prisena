# ADR-0182: Read a Run's evidence on its page and retire the Run Result Tool

> **Presentation update, 2026-10-21:** The owner subsequently requested Run
> Results in the bottom Panel and the selected Plan operator in the right
> Side Bar. The current placement, reveal behavior and schema 5 layout are
> described in [Architecture](../ARCHITECTURE.md#panel-tool-tab-presentation)
> and [Unreleased changes](../../CHANGELOG.md#unreleased). The Run Route's
> Results/Plan/Profile addresses, Run ownership and evidence contracts
> remain. The accepted body below is retained verbatim as history.

- **Status:** Accepted on 2026-10-16 by the repository owner through the
  Query redesign map ([#649](https://github.com/prisena/prisena/issues/649));
  implementation pending. The decisions are recorded in
  [确定 Run 页与 Outline、Tool Dock 的分工](https://github.com/prisena/prisena/issues/661).
  The owner picked the answers on the Run Result Tool, Properties, the Arrow
  batches and the Plan inspector, and accepted the rest as recommended.
- **Date:** 2026-10-16
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0035: "Results is a Tool projection", and the selected Plan
    operator's Inspector appearing below the structural tree in the Outline.
  - ADR-0040: the Run Result Tool View, the typed Results Route kept as a
    bridge that reveals it, and a Run Tab admitting only Run Result.
  - ADR-0045: Run Result as the sixth fixed Tool View.
  - ADR-0075: the Run pages under the Account Grid (the Summary and Arrow
    pages, and a results route stating that its rows belong to the Run Result
    Tool View).
  - ADR-0173: decision 5's remembered Run Result context rail and its Plan
    view choice that includes Profile, and decision 8's Panel holding Run
    Result.
  - ADR-0174: decision 1's Panel holding Run Result.
  - ADR-0178: decision 7's schema 3, which becomes schema 4.
- **Extends:** ADR-0158: the Properties Tool View also states a Run Tab's
  subject, the Run.
- **Unchanged:**
  - ADR-0035's region rules: a region whose Tools do not apply to the active
    Tab keeps the reader's visibility and size, says so and offers its close
    action; no region hides itself.
  - ADR-0180's and ADR-0181's lifecycle, capture and evidence contracts.
  - Preview, Physical entries, Selected bytes, and a File Tab's Properties.
  - ADR-0019: Tabs, Sessions and Runs are not persisted across launches.

## Context

Today a Run Tab reads its Results only in the Run Result Tool View in the
bottom Panel (ADR-0040); the Run's results route says its rows belong to that
Tool. The Run Tab's own pages are a Summary (the statement, the Run's totals,
its resource reservation and its engine settings), the Plans, and an Arrow
page listing the output batch summaries. When an operator is selected on the
Plans page, the Outline Tool View shows its Plan Node Inspector under the tree
(ADR-0035). The Properties Tool View has nothing for a Run Tab.

The Query redesign gives every Run one page with three views, Results, Plan
and Profile, shown one at a time
([用原型选择 SQL、结果、计划与性能分析的同一工作面](https://github.com/prisena/prisena/issues/651#issuecomment-6158525181)).
It reads the selected operator on the page: a quick look beside the Plan Map,
and Profile's own inspector
([用原型确定完整计划与 metrics 的阅读和定位方式](https://github.com/prisena/prisena/issues/655#issuecomment-6208602423)).
Left as they are, the Run Result Tool, the Outline's inspector and the Summary
page would each repeat a reading the page already states (ADR-0175).

## Decision

1. **Results are read on the Run page.** The Run Result Tool View leaves the
   fixed Tool set. Six Tool Views remain: the Workspace Explorer, the
   active-Tab Outline, Properties, Preview, Physical entries and Selected
   bytes. No Tool is revealed when a Run ends or when one of its views opens.
2. **A Run page's views are its addresses.** The Run Route addresses Results
   (Rows or Batches), Plan (one retained plan phase) and Profile (Operators or
   Observations); Plan's Map or Raw stays a presentation choice.
   - The Summary and Arrow pages retire. The Arrow page's batch summaries
     become the Results view's Batches. Batches states the batch total, and
     where no summaries were retained it is unavailable and says why.
   - Choosing a view by its Tab, ⌘1 to ⌘3, its toggle or the Outline adds a
     Navigation History entry, as opening a Run page does today. The chosen
     view carries to the next Run's page.
3. **Properties states the Run.** On a Run Tab the Properties Tool View's
   subject is the Run. It states the Run's facts that the page does not:
   - the file it read, with its Revision, access, remote requests and bytes,
     and any cleartext warning;
   - the bounds that limited its Results (rows, payload, cell characters) and
     any truncated cells;
   - its Table Bindings, its resource reservation and its engine settings.

   It does not repeat what the page states: the Run's name, state, duration,
   row and metric counts, SQL, coverage line or Capture Outcome. It reads the
   same on every view and never follows a selection. For a queued or running
   Run it states what is known so far.
4. **The selected operator is read on the page.** The Plan Node Inspector
   leaves the Outline and returns beside the Plan Map as the quick look. It
   states the operator's kind, label and attributes with its output schema,
   then its summary-type Metric Summaries and the ways to its observations in
   Profile and to its line in Raw. Profile's inspector reads the operator's
   metrics. A Plan Phase Pair shows the same quick look on each side.
5. **The Outline lists the Run page's addresses.** For a Run Tab the Outline
   lists Results (Rows, Batches), Plan (the phases the Run retained, in the
   engine's names) and Profile (Operators, Observations). It marks the current
   one and shows a row's view when the row is activated. It lists only what
   the Run has, and nothing under a queued or running Run. Operator Instances
   are not listed: they are the page's content, as a File page's rows are not
   Outline rows.
6. **Regions keep their rules.** On a Run Tab the bottom Panel has no
   applicable Tool and says so, with its close action (ADR-0035). The
   Secondary Side Bar now holds the Run's Properties. No region opens or
   hides by itself.
7. **Reading a Run needs no Tool.** Everything needed to read a Run is on its
   page. Properties and the Outline are context: in a narrow window they give
   way first, under the existing region rules, and the page's own narrow and
   short rules stand.
8. **The Workbench State Document becomes schema 4.** Its closed View set
   drops `runResult`.
   - A schema 1, 2 or 3 document is read as schema 4 with `runResult` removed
     from its Region. Every other placement, size, collapsed View and
     presentation choice is kept, and a schema 1 or 2 document gains the
     Selected bytes Tool as ADR-0178 reads it. Where `runResult` was a
     Region's active View, the Region's first remaining View becomes active.
   - The Run Result context rail's presentation choice is dropped.
   - The next write replaces the document as schema 4. The build before this
     decision reads schema 4 as newer and leaves it untouched (ADR-0173).

## Consequences

- The Run Result Tool View, its context rail and its two automatic reveals
  go; so do the Run Summary and Arrow pages and the Outline's Plan inspector
  bridge. The Run Route's pages are replaced, and the typed routes, the
  Outline model and Navigation History change with them.
- `WorkbenchStateView` and `RememberWorkbenchLayoutRequest` lose `runResult`,
  and the document becomes schema 4 in `crates/prisena-core`. The wire types
  are regenerated with `bun run wire:write`.
- The owning guides change with the implementation, not before:
  - the Tool Dock, the Panel Tool presentation and the Workbench State
    Document in `docs/ARCHITECTURE.md`;
  - the Run Route and the Outline in `docs/agents/inspection-contracts.md`;
  - the Run presentation in `docs/PLUGINS.md`;
  - `docs/PRODUCT_MAP.md` and `CHANGELOG.md`.

## Rejected alternatives

- **Keep the Run Result Tool as a second view of the Results**: one reading
  in two places, with two scroll positions, and a Panel that competes with
  the page for height in small windows.
- **Give the Panel Plan or Profile**: layout C of the work-surface prototype,
  which the owner did not choose.
- **A Details disclosure on the Run page**, or **keep Summary as a fourth
  page**: the first crowds the title row and states the subject's facts
  somewhere other than where a File Tab states them; the second contradicts
  the three views.
- **Batches in Properties**, or **only the batch total**: the first puts a long
  listing in a side sheet; the second leaves retained evidence that nobody
  can read.
- **Keep the inspector beside the Outline**, or **let Properties follow the
  selection**: the first is a second reading of the selected operator; the
  second makes a Tool whose subject changes under the reader.
- **Fold a region that has no Tool for the active Tab**: ADR-0035 rejected
  hiding regions automatically, and the Editor would resize on every switch
  between a File Tab and a Run Tab.
- **List Operator Instances in the Outline**: a second operator tree beside
  Profile's.

## Revisit conditions

- An accepted workflow needs Results beside Plan or Profile at the same time.
- Runs gain persistence across launches (ADR-0019).
- A Run page gains addresses beyond its three views and their second views.
