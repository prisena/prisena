# ADR-0044: Move physical Page introspection into the Editor

> [!WARNING]
> **Partly superseded by [ADR-0160](0160-read-a-pages-detail-when-it-opens.md) on 2026-09-30:** showing a physical Page now starts its bounded Page Detail read, on its own for a local source and on the page's Read for a remote one; there is no explicit Introspect action. The bounded evidence stays. The change lands in two stages. The body below is preserved verbatim.

- **Status:** Implemented on 2026-08-12; automated, build, Rust, and focused
  Browser Mock gates pass; full required-size light/dark four-Panel-Alignment
  matrix and native WKWebView acceptance pending
- **Date:** 2026-08-12
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0043's sixth Physical entries Tool View, its
  physical-Page-only Tool availability, and the shared Preview/Physical-entries
  metadata-rail preference
- **Preserves:** ADR-0040's File-only Preview and Run-only Run Result ownership;
  ADR-0041's bounded Page Detail operation and structural addressing;
  ADR-0043's explicit-entry-only load policy, stream-level provenance, retained
  64-byte sample boundary, and complete-Page deferral

## Context

ADR-0043 separated decoded physical positions from logical Preview, but placed
them in a sixth fixed Bottom Tool. That distinction fixed the evidence
ownership while leaving the interaction in the wrong part of the Workbench.
Physical Page metadata, encoded stream layout, and decoded level/value
positions are a deeper inspection of the Page already addressed in the Editor;
they are not a secondary output surface like Preview or Run Result.

The Tool placement also creates a conditional tab that appears only for an
exact Page, remembers placement after the Page disappears, and requires a
shared metadata-rail preference solely to make two different surfaces feel
related. The Page already has an honest place for the relationship: its typed
Editor route.

Page navigation must nevertheless remain cheap. Selecting a Page to read its
inventory must not decode Page Detail. Logical Preview and physical
introspection also remain independent actions with different evidence and
replacement lifecycles.

## Decision

### Restore five fixed Tool Views

The closed Tool Dock product set is again:

1. **Workspace Explorer**;
2. **active-Tab Outline**;
3. **Evidence**;
4. **Preview**; and
5. **Run Result**.

Reset stores Explorer in Primary Sidebar, Outline in Secondary Sidebar, and
Evidence, Preview, and Run Result in Bottom Panel order. A File Tab admits
Evidence plus Preview; a Run Tab admits only Run Result. A physical Page does
not add a contextual Tool identity.

Physical entries leaves Tool Dock state entirely. It has no placement,
visibility, collapse, active-View, responsive-suppression, drag payload, or
metadata-rail preference to remember. This restores ADR-0040's five fixed
identities without restoring its combined Results surface or any Latest-Run
fallback.

### Add typed Page Introspect and Stored payload Editor routes

One physical Page has a typed Editor hierarchy:

- **Page Overview** is the default and renders the inexpensive Page inventory;

- **Page Introspect** is its child and renders the matching bounded Page Detail
  evidence; and
- **Stored payload** is a child beneath Introspect and renders the retained
  on-disk sample as a full Editor page.

Introspect is a child of the exact Page route. It keeps the owning Session,
optional walk-minted File Reference subject, Target Revision, Row Group,
Column Chunk, and physical Page ordinal in its typed address. It is a
presentation route, not another native Structure Node, File Tab, Tool View,
Preview, Query, Run, Plan, or history entry.

The Page Overview exposes two peer actions:

- **Preview data** requests or replaces the File Tab's bounded logical-row
  Preview and reveals the Preview Tool View; and
- **Introspect** enters the typed Introspect subroute and starts the existing
  bounded Page Detail request for that exact Page.

Selecting or rendering Page Overview performs no Page Detail I/O. Entering
Introspect through the explicit user action is the load admission point; the
Introspect component must not start native I/O merely because it mounted or
rendered. Matching retained evidence may be reused. Idle, unavailable, failed,
and retry states remain inside Introspect, and Retry is another explicit load
admission. Request identity and structural subject guards continue to reject
stale completions across Sessions, Revisions, File References, and ordinals.

Preview and Introspect never replace each other. Leaving Introspect changes
only the Editor route and retains the File Tab's current logical Preview slot.
The Preview metadata rail remains Preview presentation; no preference is shared
with Introspect.

The structural presentation path is `Page > Introspect > Stored payload`.
Breadcrumb and Outline project that ancestry rather than hiding the byte viewer
inside local component state. The Stored payload route retains the exact
Session, Revision, optional File Reference subject, Row Group, Column Chunk,
and Page identity inherited from Introspect. It is still a presentation route,
not a new native Structure Node.

### Keep encoded provenance at stream level

Introspect presents definition-level, repetition-level, and encoded-value
streams once at the stream or payload-section level. It names the encoding and
bounded section facts that native evidence actually supplies.

The decoded physical-position table may show entry position, repetition and
definition levels, whether the position consumes a physical value, and the
decoded value. It must not repeat an ambiguous **Shared value stream** cell,
assign an encoded byte offset or span to one entry, or imply that one decoded
position owns bytes from the shared encoded stream. A future per-entry byte
mapping requires new native evidence and a separate decision.

### Give the retained-byte viewer a typed Stored payload page

The existing read-only viewer for the already-retained 64-byte on-disk Page
payload prefix becomes the full content of the typed Stored payload Editor
child beneath Introspect. Entering it changes only the Editor presentation
route and reuses the matching sample already retained by Page Detail. It issues
no Page Detail request, byte read, or other native I/O. If no matching retained
sample exists, the route reports that state without loading it implicitly.
Back returns to Introspect and restores focus to the invoking control.

The viewer continues to show Page-payload-relative sample offsets, 16-byte Hex
+ ASCII rows, selected-byte hexadecimal/decimal/binary forms, retained length,
stored-payload representation, and declared codec. It may not expose a
codec-decoded section as though it were the retained on-disk sample, claim a
file offset, accept an arbitrary byte range, or imply complete Page coverage.

A complete-Page viewer remains deferred behind the separately decided bounded
cursor interface described by ADR-0043.

## Consequences

Page structure and Page introspection now share the Editor's typed hierarchy,
width, Breadcrumb, and scroll model. The Bottom Panel returns to stable
cross-route Tool identities and no longer changes merely because a Page is
selected.

The frontend uses typed Introspect and nested Stored payload route transitions
plus one explicit Introspect-transition-side load admission. Tool Dock layout,
availability, reset, drag, accessibility, and responsive tests cover five
fixed Views. The migration removes Physical entries from remembered Tool state
without adding persistence.

Introspect may reuse the current bounded Page Detail state and native command;
this decision adds no Tauri command, file access, byte budget, evidence owner,
or native lifetime. Page Preview remains logical-row evidence in Preview, while
Introspect remains physical Page evidence in Editor.

## Verification

The implementation restores the closed five-Tool set, adds the typed
`Page > Introspect > Stored payload` Editor hierarchy, and admits the existing
bounded Page Detail request only from explicit Introspect entry or Retry.
Ordinary Page selection, Page Overview, logical Preview, Breadcrumb/Outline
projection, and Stored payload navigation perform no Page Detail I/O. Encoded
provenance remains stream- or payload-section-level rather than inventing
per-entry byte ownership.

The fresh gate passed 438 frontend tests across 44 files with 2,472 `expect()`
calls, 71 locked Rust workspace tests, the production frontend build, rustfmt,
and workspace
all-target Clippy with warnings denied on 2026-08-12. A focused 1280×720 DPR-1
Browser Mock smoke also passed with both Sidebars, a 220px Bottom Panel, and a
574×435 Editor host: Page showed no Detail/loading before explicit Introspect;
Introspect then loaded; Stored payload kept its header bounded and labels on a
second line; Back restored focus; semantic tones resolved; and the application
console reported zero errors. The complete required-size light/dark
four-Panel-Alignment matrix and native WKWebView/macOS acceptance remain pending;
browser evidence is not native evidence.

## Revisit conditions

Revisit Editor placement only if measured use shows that two Page Introspect
surfaces must be visible simultaneously or independently movable. Preserve the
typed Page identity, explicit load boundary, and logical/physical evidence
separation; do not use a conditional Tool merely to avoid an Editor subroute.

Revisit per-entry encoded provenance only after the native layer can prove an
exact bounded mapping from a decoded position to encoded bytes. Shared stream
membership alone is not that evidence.

## Rejected alternatives

- **Keep Physical entries as a sixth fixed Tool View.** Rejected because the
  evidence deepens the active Page and should follow its Editor hierarchy, not
  conditional Tool availability.
- **Put Physical entries back inside Preview.** Rejected because logical rows
  and decoded physical positions remain different evidence with different
  lifecycles.
- **Load Page Detail when Page Overview is selected or rendered.** Rejected
  because inventory navigation must stay cheap and the user chose explicit
  introspection.
- **Keep a shared Preview/Introspect metadata-rail preference.** Rejected
  because Introspect is an Editor destination, not a second data Tool frame.
- **Repeat encoded-source text or infer byte spans for every decoded entry.**
  Rejected because encoded values share streams and the current native evidence
  does not prove per-entry byte ownership.
- **Keep the 64-byte viewer as an Introspect-local sublayer.** Rejected because
  byte inspection is a full-page depth transition that must remain visible in
  Breadcrumb and Outline as `Page > Introspect > Stored payload`.
- **Make Stored payload a Tool View, Preview, or Tab.** Rejected because it is a
  typed Editor child that re-presents already-retained evidence and owns no
  independent lifecycle or native I/O.

## References

- [ADR-0040: Split Preview and Run Result into contextual Tool Views](0040-split-preview-and-run-result-tool-views.md)
- [ADR-0041: Add bounded Parquet Page Detail evidence](0041-add-bounded-parquet-page-detail-evidence.md)
- [ADR-0042: Project Page Detail through Overview and Preview](0042-project-page-detail-through-overview-and-preview.md)
- [ADR-0043: Separate Physical entries from Preview](0043-separate-physical-entries-from-preview.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
