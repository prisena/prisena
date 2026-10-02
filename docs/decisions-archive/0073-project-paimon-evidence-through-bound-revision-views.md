# ADR-0073: Project Paimon evidence through Bound Revision views

- **Status:** Accepted 2026-08-25
- **Implementation:** The pure information-architecture Module, Overview,
  Outline, Quick Navigation, Breadcrumb, Command Center, Manifest relation
  groups, and Bucket-to-identity Reveal are implemented in the working tree.
  The production build, 763 frontend tests across 82 files with 4,121
  assertions, rustfmt, workspace all-target Clippy with warnings denied, and
  locked Rust workspace tests pass. Focused 1280×720 light/dark Browser Mock
  acceptance covers the new paths with no global overflow or console warning/
  error. Native WKWebView and the complete required-size/Panel-Alignment matrix
  remain pending and are not implied by this evidence.
- **Amends:** ADR-0025's single Paimon Structure View presentation
- **Relates to:** ADR-0059 through ADR-0066

## Context

Paimon's Snapshot-to-Manifest chain, merged active-file state, physical layout,
and index/changelog accounts form one typed evidence graph, not one ownership
tree. ADR-0025 deliberately shipped the first Manifest-native Structure View;
ADR-0060 later defined independent Current Revision Account sections while
leaving their final presentation undecided. Flattening those sections into one
tree made source artifacts, derived state, and build capability look like peer
table metadata, and let transient retained pages leak into Quick Navigation.

## Decision

The user-facing immutable scope is **Bound Revision**, displayed with branch,
Snapshot, and Schema identity while retaining `CurrentRevisionAccount` as the
internal evidence owner. One Bound Revision simultaneously exposes two
presentation-only Structure View groups over the same typed identities:

- **Metadata lineage:** Snapshot metadata, bound Schema, and
  role-preserving Manifest-list/occurrence/artifact/entry evidence.
- **Current state:** data-file membership, physical Layout, changelog artifacts,
  and table indexes.

Manifest Entry, Bucket Coordinate, and index/deletion-vector associations Reveal
the one Data File Identity; they do not own duplicate file nodes. History remains
a peer future workflow, Query Scan remains Run-owned, and build-level Reader
Support is not a child of one table's Bound Revision.

Overview, Outline, Quick Navigation, and Breadcrumb share stable destination,
View, Route, and typed-relation descriptors but use different projections.
Overview shows compact task entry points; Outline owns the bounded lazy address
tree; Quick Navigation contains only stable roots plus the active trace; and
Breadcrumb shows the active Route path in its selected View. Presentation-only
group headings never enter Breadcrumb identity.

## Consequences

`projectInspectionNavigation` is no longer the canonical Paimon domain tree.
A pure in-process Paimon information-architecture Module owns stable
destinations and paths, with separate presentation adapters. The first UI keeps
both View groups visible rather than adding a lens switch; a switch may be
introduced only when History, Revision Change, Query Scan, and physical
artifacts make simultaneous disclosure too large.
