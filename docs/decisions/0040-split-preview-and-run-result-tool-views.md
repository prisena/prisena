# ADR-0040: Split Preview and Run Result into contextual Tool Views

> [!NOTE]
> **Run Result superseded by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> The Run Result Tool View leaves the fixed set and a Run's Results are read
> on its Run page; the Results Route bridge goes with the Tool. Preview and its
> one page-local slot stand. Implementation pending.

> [!WARNING]
> **Preview dismissal superseded by
> [ADR-0179](0179-read-a-pages-rows-while-the-preview-tool-is-shown.md) on
> 2026-10-13.** While the reader sees the Preview Tool it reads its page's
> rows (on its own for a local source, on its Read for a remote one), so it
> offers no Close; hiding the Tool or leaving the page ends a window. The
> one page-local slot and the rest of this record remain current. The
> original body is preserved.

- **Status:** Accepted; working-tree implementation present; frontend tests,
  production build, and focused plus required-size light/dark Browser Mock
  gates passed 2026-08-11; native acceptance pending
- **Date:** 2026-08-11
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0035's four-View closed set and File-Latest-Run
  Results projection; ADR-0036's single active-context Results union, File
  Latest-Run fallback, and shared Results activation path
- **Preserves:** ADR-0034/0035's presentation-only Tool Dock boundary, fixed
  product View set, explicit empty regions, movement and responsive projection;
  File-Tab-, Session-, Revision-, Route-, and scope-local Preview ownership and
  bounds; immutable Run Tabs and Run Results; typed Routes; ADR-0032's bounded
  Code-OSS reuse; existing native commands and evidence limits
- **Verification boundary:** The fresh 404-test frontend gate, production
  build, and focused plus required-size light/dark Browser Mock matrix verify
  the implemented context switch, single-slot interaction, and presentation
  geometry at 1440x920 and 1080x700. They do not prove native behavior.
  ADR-0035/0036 Browser Mock passes remain historical baseline evidence.
  Browser evidence is not native WKWebView/macOS acceptance.

## Context

The shared Results Tool made one visible name cover two different lifecycles.
On a File Tab it could show a route-local current-data Preview or silently fall
back to the Session's Latest successful Run; on a Run Tab it showed that Tab's
immutable output. The fallback made switching context hard to reason about: a
File inspection surface could display query output it did not own, and closing
its Preview changed the kind and provenance of the same Tool without an
explicit user action.

The product needs two direct answers instead. A File Tab needs a quick,
replaceable view of data at its current structural scope. A Run Tab needs the
exact output of that immutable Execution Run. These are different domain
objects even when both happen to render bounded rows.

## Decision

### Admit five fixed Tool Views

The closed product set is:

1. **Workspace Explorer**;
2. **active-Tab Outline**;
3. **Evidence**;
4. **Preview**; and
5. **Run Result**.

This remains a fixed set, not an extension-contributed registry. Reset stores
Explorer in Primary Sidebar, Outline in Secondary Sidebar, and Evidence,
Preview, and Run Result in Bottom Panel order. Contextual availability then
projects only the Views valid for the active work item:

- an active **File Tab** admits **Evidence** and **Preview**;
- an active **Run Tab** admits only **Run Result**; and
- with no active Tab, no contextual Bottom-Panel View is admitted, so an
  explicitly visible region may remain the existing honest empty drop target.

Workspace Explorer and active-Tab Outline retain their existing placement and
empty-context behavior. The availability step is a pure presentation
projection over the active Tab discriminator and the already-projected Tool
Dock state. It does not mutate placement, order, region visibility, requested
size, Tab state, or evidence. If a stored active View is unavailable, the
projection selects the first available View for that context without erasing
the hidden View's remembered placement.

### Preview has one File-owned replacement slot

Each File Tab owns at most one current-data Preview slot. Requesting a Preview
for another valid structural scope replaces that slot; paging replaces the
displayed bounded window in the same slot and creates no Preview history.
Existing request correlation and stale-completion guards remain authoritative.

The structure action is named **Preview data**. **Query** is reserved for SQL
execution that can create an immutable Run; Preview performs no query and
creates no Run or Plan. Presentation components encode this distinction rather
than accepting caller-provided action labels.

Preview and Run Result may reuse one private data-Tool frame for geometry only.
That frame presents a continuous context/data surface with a pointer- and
keyboard-adjustable context rail. Its ephemeral width is presentation state:
it is not Preview, Run, Session, Workspace, or Tool Dock Layout state, and the
two Tool Views retain separate public context and lifecycle interfaces.

The Preview Tool View projects only that active File Tab's slot. Empty,
loading, available, unavailable, and failed are states of the same slot.
Dismissing it clears only that Preview. It never falls back to the Session's
Latest successful Run, and a successful SQL query never populates it. A
Preview remains inspection state: it creates no SQL, Execution Run, Run ID,
Plan Artifact, Results evidence, or Arrow Batch evidence.

### Run Result binds one immutable Run

The Run Result Tool View is available only for an active Run Tab and projects
only that Tab's immutable `QueryResult` snapshot. A later successful query may
advance the Session's Latest successful Run pointer and create another Run Tab,
but it cannot change an older Run Result. While a Run Tab is active, Evidence
and Preview are unavailable rather than duplicated beside the Run output.

**Results** remains the domain term for one Execution Run's logical output
evidence: schema, authoritative totals, and explicitly bounded retained rows.
**Run Result Tool View** names the read-only presentation of those Results.
**Preview** never becomes Results merely because it renders a table.

### Keep the typed Results Route as a compatibility bridge

The typed Run `Results` Route is temporarily retained so existing typed
navigation, Outline addresses, and in-memory Run-Route state keep their current
meaning during migration. Its Editor destination reveals the Run Result Tool
View and renders no second result table. It is a compatibility reveal bridge,
not another visible Results page and not a second evidence owner.

Starting a Preview request immediately reveals Preview in its remembered Tool
region, then the same slot advances through loading to a terminal state.
Successful query completion opens the new Run Tab as before; selecting that Tab
makes Run Result the only contextual Tool View. Neither path adds a native
command or moves Preview/Results ownership into the Tool Dock.

## Consequences

The visible Tool name now states both provenance and lifecycle. File
inspection cannot unexpectedly expose Latest Run output, and a Run Tab cannot
show File evidence or Preview state. Switching between File and Run Tabs may
change the admitted Tool tabs, but remembered fixed-View placement remains
stable because availability is projected rather than stored as a lifecycle
transition.

The Dock module now admits five fixed identities and needs pure tests for
availability, effective active-View selection, reset, move/reorder, and hidden
placement preservation. Workspace tests must prove single-slot Preview
replacement and stale-completion rejection. Presentation tests must prove the
absence of File Latest-Run fallback, exact immutable Run binding, and no
duplicate Editor result table.

The native Preview and query interfaces do not change. The fresh frontend gate
passed 404/404 tests and the production build passed on 2026-08-11 (with only
the existing chunk-size warning). A focused Browser Mock smoke on the same date
verified File Evidence+Preview, immediate Preview activation and replacement,
pointer/keyboard context-rail resizing, Run-Tab-only Run Result, File-state
restoration, no Editor duplicate, and no new console warnings/errors after the
final reload. A required-size Browser Mock pass on the same date verified both
supported sizes in light and dark, bounded four-state Panel Alignment, distinct
and adjustable Preview context/data cards with a narrow-side fallback,
Pane-local split ownership, honest structural provenance, and no page-level
overflow. The real WKWebView/macOS workflow remains a separate pending gate.

## Revisit conditions

Revisit the split only when an accepted workflow requires one active work item
to compare File-owned Preview and Run-owned Results simultaneously, or requires
durable Preview history rather than one replacement slot. Component reuse,
table-shape similarity, or a desire to reduce the fixed View count is not enough
to merge their identities. Revisit the compatibility Results Route separately
once no typed navigation or retained in-memory Run Route depends on it; removing
that bridge does not change Preview or Run Result ownership.

## Rejected alternatives

- **Keep one Results Tool and only rename its header dynamically.** Rejected
  because one identity would still conceal two owners and retain the ambiguous
  File Latest-Run fallback.
- **Keep File Latest Run as a Preview fallback.** Rejected because query output
  is Run Results, not File-owned current-data inspection state.
- **Store a separate Preview history or one Preview per structural route.**
  Rejected because the requested interaction is a quick single replacement
  slot, not another Tab or history model.
- **Render Run Results again in the Editor.** Rejected because it duplicates
  one immutable evidence projection and makes the Tool/Editor source of truth
  ambiguous.
- **Move contextual availability into Workspace or native state.** Rejected
  because admission is presentation policy; neither reducer nor native kernel
  should own Tool placement or visibility.

## References

- [ADR-0034: Adopt a presentation-only Tool Dock Layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0035: Refine Tool regions and active-context projections](0035-refine-tool-regions-and-active-context-projections.md)
- [ADR-0036: Project current-data previews through Results](0036-project-current-data-previews-through-results.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
