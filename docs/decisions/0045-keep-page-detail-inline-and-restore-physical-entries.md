# ADR-0045: Keep Page Detail inline and restore Physical entries

> [!NOTE]
> **Run Result removed from the fixed Tool set by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> Six Tool Views remain. A Run Tab now admits Properties, which states the Run,
> and no Panel Tool. Implementation pending.

> [!WARNING]
> **Partly superseded by [ADR-0160](0160-read-a-pages-detail-when-it-opens.md) on 2026-09-30:** Introspect is no longer a command. Showing a physical Page starts its bounded Page Detail read, on its own for a local source and on the page's Read for a remote one, and the Page's own page draws the evidence it returns. The Physical entries Tool stays. The change lands in two stages. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** the retained 64-byte boundary and the complete-Page deferral no longer hold. The Page's own page previews its first bytes, and its Bytes page, one level below the page as Stored payload was, browses them whole, as stored and decompressed, window by window. The fixed Tool set gains a seventh Tool, Selected bytes, after Physical entries in the bottom Panel: it reads the bytes selected on a page's Bytes page. The body below is preserved verbatim.

- **Status:** Implemented in the working tree on 2026-08-12; 455 frontend
  tests across 47 files with 2,608 `expect()` calls, 71 locked Rust workspace
  tests, the production frontend build, rustfmt check, and workspace all-target
  Clippy with warnings denied pass;
  focused 1280×720 Browser Mock passes; complete required-size light/dark
  four-Panel-Alignment and native WKWebView acceptance pending
- **Date:** 2026-08-12
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0044's Page Introspect Editor route, five-Tool
  closed set, `Page > Introspect > Stored payload` ancestry, and removal of the
  shared Preview/Physical-entries metadata-rail preference
- **Restores in part:** ADR-0043's separate Physical entries Tool View and
  shared ephemeral File-data metadata-rail preference
- **Preserves:** ADR-0044's explicit-click-only Page Detail admission,
  stream-level encoded provenance, direct read-only Stored payload depth,
  retained 64-byte boundary, complete-Page deferral, and separation of logical
  Preview from decoded physical positions

## Context

ADR-0044 correctly made Page navigation cheap and made **Introspect** an
explicit admission for Page Detail I/O, but it coupled two different
presentation needs into a new Editor destination. Structural Page Detail
belongs with the Page summary already open in the Editor. Its bounded decoded
positions, however, are table-shaped working evidence that users need beside
logical Preview in the movable Bottom Panel.

Treating Introspect as a Route also made a command look like a structural
level: Breadcrumb and Outline gained an **Introspect** ancestor even though the
action addresses no new native structure. Conversely, moving Physical entries
out of the Tool Dock removed the peer surface the user expected next to
Preview.

The corrected model keeps three boundaries visible: the Page is the Editor
subject, Page Detail is an inline structural expansion of that subject, and
Physical entries is a contextual Tool projection of the matching decoded
positions. Logical Preview remains a different Tool and evidence lifecycle.

## Decision

### Make Introspect an explicit command, not a destination

The ordinary physical Page Route remains active when **Introspect** is
invoked. The exact click is the only initial admission point for its bounded
Page Detail request. Selecting, restoring, rendering, previewing, or exposing
the Page through Breadcrumb or Outline starts no Page Detail I/O. An explicit
Retry after terminal failure may start another matching request.

Introspect therefore adds no Route, Breadcrumb segment, Outline node, Editor
Tab, Tool identity, Preview, Query, Run, Plan, or history entry. Request and
structural-subject guards continue to reject stale completions across Session,
Revision, optional walk-minted File Reference, Row Group, Column Chunk, and
physical Page ordinal.

### Expand structural Page Detail inline

After Introspect starts, the Page Editor renders Page Detail directly below the
existing Page summary. Loading, unavailable, error, Retry, header, storage,
compression, retained-payload sample, and encoded-stream layout states all
occupy that inline section. It is an expansion of the current Page, not a
second local tab, modal, child Route, or replacement page.

The inline section deliberately omits the decoded physical-position table.
Those rows have a different working shape and belong to Physical entries. This
keeps the Editor focused on Page identity and structural layout without
duplicating the Bottom Tool's table.

### Restore Physical entries beside Preview

The fixed Tool set is again:

1. **Workspace Explorer**;
2. **active-Tab Outline**;
3. **Evidence**;
4. **Preview**;
5. **Physical entries**; and
6. **Run Result**.

Reset stores Explorer in Primary Sidebar, Outline in Secondary Sidebar, and
Evidence, Preview, Physical entries, and Run Result in Bottom Panel order.
Preview and Physical entries are first-level peer Tool tabs; neither is a mode
inside the other.

A File Tab ordinarily admits Evidence plus Preview. Once explicit Introspect
has created matching loading, retained, unavailable, or failed Page Detail
state for the exact active physical Page, that File Tab also admits Physical
entries and reveals it after Preview. A Run Tab admits only Run Result. Page
selection alone neither admits nor focuses Physical entries.

Physical entries owns only the projection of Page Detail's bounded decoded
level/value positions. It never occupies or replaces the File Tab's one
logical-row Preview slot. Navigating away removes its effective availability
without changing remembered Tool placement; returning may reuse only evidence
whose complete structural identity still matches.

Preview and Physical entries share non-persisted application-session
presentation preferences for their metadata rail's visibility and requested
width and for whether their tables include structural/provenance metadata
columns. Both visibility preferences default on. Hiding the rail exposes a
restore action in the Tool's current region: at the leading edge of the Bottom
Panel before its Tool tablist, or in the matching stacked Sidebar header. Hide
hands focus to restore on the next animation frame; Show hands focus to the
restored rail's Metadata columns control. At or below 320px, the region header
keeps an icon-only restore with its accessible name and tooltip. The table
metadata-column control stays inside the visible rail;
turning it off changes only the table projection and retains the rail, its
separator, and data columns. These preferences remain presentation state, not
Tool Dock, Workspace, File Tab, Preview, Page Detail, native Session, or
evidence state.

### Keep Stored payload as the Page's one typed child

**Stored payload** remains a full typed Editor child, but it is directly below
the physical Page rather than below Introspect. Its structural presentation
path is `Page > Stored payload`; Breadcrumb and Outline show that ancestry.

The child transforms only the already-retained 64-byte on-disk payload prefix
into the read-only Hex + ASCII viewer. Entering it issues no Page Detail or
other native request. If matching retained evidence is absent, it reports that
state without loading implicitly. Back returns to the Page and restores focus
to the invoking control in the inline Page Detail section.

The viewer continues to use Page-payload-relative sample offsets and selected
byte hexadecimal, decimal, and binary forms. It must not present a
codec-decoded section as the retained on-disk sample, claim a file offset,
accept an arbitrary byte range, or imply complete Page coverage.

### Keep encoded provenance honest

Definition-level, repetition-level, and value streams remain stream- or
payload-section-level evidence. Physical entries may show position, levels,
physical-value consumption, and decoded value. It may not infer a per-entry
encoded byte offset or span from shared stream membership.

`physicalValueOrdinal` is the zero-based Page-local occurrence order among
present decoded physical values. It is neither a Dictionary index nor a
unique-value ID, logical row, or byte offset. Repeated occurrences of the same
decoded value may therefore carry different ordinals. If Prisena later shows an
original Dictionary index, that value must enter through a separate typed
native field backed by decoder evidence; it must never be reconstructed from
the decoded value or `physicalValueOrdinal`. Prisena issue
[#93](https://github.com/prisena/prisena/issues/93) tracks the parquet-rs
interface spike and possible upstream PR.

## Consequences

The Editor now has one stable Page hierarchy and an explicit expansion action:
Page summary first, inline Page Detail after Introspect, and a direct Stored
payload child only when the user chooses byte inspection. Breadcrumb and
Outline no longer present a command as a structural ancestor.

The Bottom Panel regains the peer table surface the user expects. Logical rows
stay in Preview, decoded physical positions stay in Physical entries, and both
reuse one File-data frame plus shared rail and table-column presentation
preferences without sharing evidence ownership.

This change reintroduces a sixth fixed Tool identity and its layout,
availability, drag, keyboard, accessibility, responsive, and remembered-state
contracts. It adds no native command, file access, evidence owner, payload
budget, persistence, or arbitrary byte-read authority.

## Verification

The working-tree implementation keeps the ordinary Page Route through
Introspect, loads Page Detail only from explicit Introspect or Retry, renders
structural detail inline without the decoded table, conditionally reveals
Physical entries immediately after Preview, and addresses Stored payload
directly beneath Page without additional I/O.

The fresh gate passes 455 frontend tests across 47 files with 2,608 `expect()`
calls, 71 locked Rust workspace tests, the production frontend build, rustfmt
check, and workspace all-target Clippy with warnings denied on 2026-08-12. A
focused 1280×720 Browser Mock
acceptance also passes: clicking Introspect leaves the Page Breadcrumb
unchanged, expands Page Detail beneath the Page summary, and reveals active
Physical entries after Evidence and Preview. The Editor contains no decoded
positions table while the Tool contains exactly one. Preview and Physical
entries remain independently selectable. The explicit Physical loading state
appears before retained entries; the metadata rail presents Row Group, Column
Chunk, and Page as a readable vertical hierarchy; and stream-level provenance
is located in that rail. The table names `physicalValueOrdinal` as a Page-local
physical-value occurrence, keeps its compact ordinal visible, and states in
hover/accessibility text that it is not a Dictionary index or byte offset.
Dismissing Physical entries preserves the Page Route and logical
Preview. Preview and Physical entries also share the same default-visible rail,
requested-width, and table metadata-column preferences. When the rail is
hidden, its restore control appears at the Bottom Panel's leading edge
(`x = 51`) before the Tool tablist (`x = 166`); the tablist contains no ordinary
buttons. Sidebar placement keeps restore in the stacked View header. Hide →
restore and Show → Metadata columns hand focus to the replacement control; at
or below 320px the restore is icon-only while retaining its `aria-label` and
`title`. With the rail visible, its table metadata-column control changes a
Column Chunk Preview from Physical Page + Column Chunk row offset + Page row
offset + data to data only while retaining the rail and separator. Stored
payload appears as the Page's direct child while Physical
entries remains selected; Back returns to Page and restores focus to **Inspect
bytes**. The body has zero horizontal overflow and the application console
reports zero errors. Complete required-size light/dark
four-Panel-Alignment and native WKWebView/macOS acceptance remain pending;
prior ADR-0044 browser evidence remains historical.

## Revisit conditions

Revisit the separate Tool only if measured work shows decoded physical
positions are not used as movable table-shaped evidence. Preserve their
separate lifecycle from logical Preview and do not reintroduce a second-level
mode row merely to reduce the Tool count.

Revisit inline Page Detail only if the structural evidence cannot remain
readable within the Page's Editor width and scroll model. A future move must
still keep Page navigation free of implicit decode work and must not present
Introspect as native structure.

## Rejected alternatives

- **Keep Introspect as an Editor child Route.** Rejected because Introspect is
  a load command for the current Page, not another structural destination.
- **Render the decoded positions table inline with Page Detail.** Rejected
  because it duplicates a table-shaped working surface and makes the Page
  Editor unnecessarily tall.
- **Place Physical entries inside Preview as a second-level mode.** Rejected
  because logical rows and decoded positions have separate ownership and
  lifecycles, and the user explicitly wants peer first-level tabs.
- **Admit Physical entries on Page selection.** Rejected because appearance
  would falsely imply that Page Detail had loaded and would weaken the explicit
  Introspect boundary.
- **Keep Stored payload below an Introspect ancestor.** Rejected because the
  command is not structural ancestry; the retained sample belongs directly to
  its Page.
- **Load Page Detail when Stored payload is entered.** Rejected because the
  child only re-presents already-retained evidence and must perform zero I/O.

## References

- [ADR-0040: Split Preview and Run Result into contextual Tool Views](0040-split-preview-and-run-result-tool-views.md)
- [ADR-0041: Add bounded Parquet Page Detail evidence](0041-add-bounded-parquet-page-detail-evidence.md)
- [ADR-0042: Project Page Detail through Overview and Preview](0042-project-page-detail-through-overview-and-preview.md)
- [ADR-0043: Separate Physical entries from Preview](0043-separate-physical-entries-from-preview.md)
- [ADR-0044: Move physical Page introspection into the Editor](0044-move-page-introspection-into-the-editor.md)
- [Issue #93: Explore upstream parquet-rs decoded-value provenance](https://github.com/prisena/prisena/issues/93)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
