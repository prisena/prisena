# ADR-0042: Project Page Detail through Overview and Preview

- **Status:** Accepted and implemented in the working tree; automated and
  Browser Mock verification passed on 2026-08-11; native WKWebView acceptance
  remains pending
- **Date:** 2026-08-11
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0041's Page Detail presentation placement
- **Preserves:** The bounded `ParquetPageDetail` operation; structural-ordinal
  addressing; Page Detail and Preview lifecycle separation; File-owned Preview;
  Revision and File Reference checks

## Context

ADR-0041 introduced correct bounded physical Page evidence, but placed all of
it behind a second Overview/Page Detail tab inside the Page Route. That tab
duplicated the Page Route's own detail purpose and split the most useful Page
facts across two central views. Its decoded physical positions also consumed
the central inspection area even though the movable Preview Tool is the place
where users compare bounded table-shaped evidence.

The Preview Tool already has an honest empty state while a Page Route can offer
a Preview action above it. Requiring users to travel back to the Editor action
to populate the Tool leaves that empty state unnecessarily inert.

Physical Page positions and logical Preview rows still have different
provenance and meaning. Co-locating them must not merge their state, call one
the other, or imply that one physical position equals one logical row.

## Decision

### Make the physical Page Route one Overview

Remove the local Overview/Page Detail tabs. Addressing one physical Page starts
the existing bounded Page Detail request automatically; Page-list and Outline
inventory remain cheap because they do not start this work. The Page Overview
continues to show its inexpensive header inventory immediately, then enriches
the same surface with physical type, maximum levels, codec/sample status,
on-disk payload prefix, and codec-decoded payload layout when Page Detail
arrives. A bounded loading state and explicit retryable error remain visible in
that Overview.

The central Overview does not render the decoded physical-entry table. It does
not create a new Route, Tab, history item, or native operation.

### Co-locate physical entries in the Preview Tool without merging ownership

On the active physical Page Route, the Preview Tool may project the matching
`InspectionPageDetailState` as **Physical entries**. When a logical Preview also
exists, the Tool exposes two explicit modes:

- **Data rows** projects the File Tab's one replace-in-place Preview slot; and
- **Physical entries** projects the current Page Detail's bounded decoded
  level/value positions.

The modes retain separate context rails, provenance labels, tables, loading and
error states. Switching modes changes only Tool presentation. Page Detail does
not become Preview, does not occupy the Preview slot, and cannot be paged by a
Preview action. Navigating away from the Page removes the physical projection
through the existing subject-and-ordinal matching guard.

### Make the empty Preview Tool actionable when the Route is previewable

If the active File Route maps to a valid `ParquetPreviewScope` but has no open
Preview, the Preview Tool empty state offers the same typed **Preview data**
action as the structure toolbar. The action uses the current Route-derived
scope and existing Session action, including its busy and admission state. A
Query, Run, unsupported Paimon level, or unauthorized data file exposes no dead
control.

The shared Route-to-scope mapping lives in `src/workbench/previewScope.ts` so
the Editor and Tool cannot drift on standalone Parquet versus walk-authorized
Paimon data-file semantics.

## Consequences

Page inspection has one central information hierarchy instead of a nested tab
set. The Preview Tool becomes useful before a logical Preview is opened and can
hold the Page's table-shaped physical evidence without falsely labeling it as
rows. Users can switch between two bounded evidence projections in one movable
Tool while their state, provenance, and lifecycle remain separate.

Opening a physical Page now starts bounded detail I/O without a second click.
The cost remains Page-local and subject-checked, but every visited Page performs
that fixed-budget request. If measurement shows that route-level eagerness is
too expensive, revisit admission or caching rather than restoring a second
local navigation hierarchy.

## Rejected alternatives

- **Keep the Page Detail tab and duplicate selected facts in Overview.** This
  preserves the redundant navigation and leaves the decoded table in the wrong
  working area.
- **Store decoded physical entries in `InspectionPreviewState`.** Rejected
  because physical level/value positions are not logical Preview rows and have
  a different lifecycle.
- **Replace the Preview table whenever Page Detail arrives.** Rejected because
  it would silently hide an open logical Preview. Explicit modes make the
  evidence switch observable.
- **Show a Preview button for every File Tab.** Rejected because some Routes
  have no valid readable scope; a dead or redirecting control is dishonest.

## References

- [ADR-0015: Add Parquet Page inspection and inline current-data preview](0015-add-parquet-page-inspection-and-inline-data-preview.md)
- [ADR-0040: Split Preview and Run Result into contextual Tool Views](0040-split-preview-and-run-result-tool-views.md)
- [ADR-0041: Add bounded Parquet Page Detail evidence](0041-add-bounded-parquet-page-detail-evidence.md)
- [Local Prototype Acceptance](../LOCAL_PROTOTYPE_ACCEPTANCE.md)
