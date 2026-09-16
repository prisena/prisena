# ADR-0092: Show a generation as a Workbench Tab

> [!WARNING]
> **Worker Job/result follow-up accepted in
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> A Generation Tab now begins with the host Generation Request, binds the
> accepted Worker Job/epoch, and records an explicit output disposition. The
> current received Published Generation Binding supplies Open/Reveal even after
> Worker loss; a newer batch still disables old Tab actions. Tab/Activity
> placement and terminal snapshot rules remain. Implementation is pending.

- **Status:** Job/result binding partially superseded by ADR-0146 on
  2026-09-16; historical presentation implemented behind frontend gates with
  native Window acceptance pending
- **Supersedes:** ADR-0091's sidebar-only presentation of an accepted generation and its published outputs
- **Relates to:** ADR-0045, ADR-0075, ADR-0089, ADR-0091

## Context

ADR-0091 placed the whole generator in the Primary Sidebar: the draft, the
running task, and the published outputs stacked in one narrow column. The
owner asked for the generator to read as an export flow whose result is a
Tab. A batch's progress and its outputs are a page-sized reading — a step
rail, four claims, a table of targets — and the sidebar is the wrong width
for any of it; the sidebar is also where the next draft belongs, so a finished
batch and a new draft were competing for the same column.

Every Tab the Workspace knew was bound to an Inspection Session: a File Tab
owns a Route into one Session, a Run Tab owns one immutable `QueryResult` of
one Session. A generation is a Window-owned job with no Session, so showing
it as a Tab means a third Tab kind, not a new Route.

## Decision

Add one Session-less Tab kind, the generation Tab. The Workspace reducer owns
it like any other Tab — it appends to a Pane, activates, moves, splits and
closes through the same intents — and its record is the Tab's own copy of the
bounded generation snapshot. One job is one Tab: showing a job that already
has a Tab activates that Tab. A Tab follows the Window's live job only while
that job is running; once its snapshot is terminal it is that batch's record,
and no later reading rewrites it. Closing the Tab is a Workspace transition
only; it cancels nothing and releases nothing native.

The Tab's page is an Account Grid page (ADR-0075): an identity band naming the
output folder and carrying a Prepare → Generate → Finalize → Published rail, a
claims band for scale, tables, format and finished outputs, a progress account
while the walk is on, an outcome account when it stopped early, the frozen
writer configuration, the published outputs as one collection with an Open per
exact target, and a boundary naming the destination, folder, job and bundled
runtime. Open uses the existing tracked native Open and creates a normal File
Tab. Cancel, Reveal in Finder and New batch act only through the Window's
live controller; a Tab whose job the Window has since replaced keeps its
readings, disables Open, and says why.

The sidebar becomes the flow: four steps — Dataset, Tables, Format & settings,
Destination — one open at a time, each header stating what its step currently
says and whether it needs attention, then one Generate. The accepted attempt
opens the Tab. While a job runs or after it completes, the sidebar shows a
pointer to the Tab with the few readings a reader glances at from another
Activity, plus Cancel or New batch.

Tool availability is unchanged: a generation Tab admits the two shell Tool
Views only, the Outline names it and states that it has no tree, and the
status bar restates a running generation ambiently. Generation still does not
become an Inspection Session, Open Attempt, Query Run or Tool View.

## Consequences

The Workbench Tab module now has three discriminated kinds, and every site
that read a Tab's Session narrows first; `tabSessionId` and `isSessionTab`
are the seams. Pane bindings carry `activeGeneration` beside `activeSession`,
never both. The Command Center lists generation Tabs; Tab drag is unchanged
because it moves Tab ids.

A generation Tab holds a snapshot of at most 64 outputs for as long as it is
open; this is Tab state, not durable job history, and it dies with the Tab.
The native runtime retains one job per Window, so an older Tab's outputs are
records rather than doors once a later batch starts — the page states this
rather than offering an Open that would fail.

`docs/DATA_GENERATOR.md` owns the resulting behavior and its verification
status. Browser Mock and static rendering prove the flow and the page; the
native Tab lifecycle with a real generation is a separate acceptance step.
