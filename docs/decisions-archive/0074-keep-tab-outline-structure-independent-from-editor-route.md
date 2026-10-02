# ADR-0074: Keep Tab Outline structure independent from the Editor Route

- **Status:** Accepted 2026-08-25
- **Amends:** ADR-0035's complete bounded lazy Tab Outline and ADR-0073's
  Paimon Bound Revision Outline projection

## Context

The Paimon Outline attached physical children only to the Data File Identity
named by the File Tab's current Route, while the frontend retained only one
Parquet or ORC/Avro metadata subject. Opening a child file made its structure
visible, but navigating the Editor to Snapshot, Query, another identity, or
another format route removed that branch even though the Inspection Session's
Open-time Structure Snapshot remained immutable. Disclosure state survived;
the address-tree projection it referred to did not.

## Decision

One Inspection Session owns a route-independent Paimon Outline Structure
projection keyed jointly by Paimon Data File Identity Reference and its exact
walk-minted File Reference. It retains the admitted child address plus bounded
format-native page windows for Parquet Row Groups, Column Chunks, and Pages;
ORC Schema, Stripes, Columns, and Streams; and Avro Schema and Data Blocks.
Changing the File-or-Query Route cannot remove or reassign those retained
branches.

The Tab Outline remains a presentation Module. It owns only per-Tab disclosure
and focus, projects the Session-owned structure, and uses identity-scoped View
Item IDs so several child files may be open at once without collisions. A
disclosure action carries the exact retained data-file address into one typed
structure-load interface and does not navigate the Editor. Activating a node's
label still enters the existing typed Workspace navigation seam. Route-owned
metadata may fill the same visible branch while that Route is current, but it
is never the branch's lifetime authority.

Editor hydration is exact-Route complete. Resolving a Paimon Data File Identity
and its first Row Group window satisfies only the data-file root; it must not
terminate hydration of a Route that continues to a Row Group, Column Chunk, or
Page. Each deeper prerequisite runs through the same File Reference until the
requested Route has its matching bounded evidence or a typed terminal failure.

Structure paging continues to project only the already-admitted Open-time
Structure Snapshot through opaque references; it is not a Live Source Read.
Every individual frontend window remains bounded and duplicate addresses
replace their own window, but admitting a new disclosed address never evicts a
previously disclosed branch. The complete set remains finite because it cannot
exceed the Session's admitted Open-time Structure Snapshot and Current Revision
Account.

## Consequences

The current Route changes only the current-location marker and automatic reveal
path. Route-owned hydration results are also admitted into the Session-owned
Outline projection before the Editor replaces its current window. A reader can
therefore disclose several Row Groups or Paimon children, move through Snapshot
or Query, and return to every retained branch without rebuilding the tree from
the Editor. Quick Navigation and Breadcrumb remain current-trace projections
and do not inherit the Outline's larger state.

## Rejected alternatives

- **Keep using the current Route as the physical-subject selector.** This is the
  coupling that erased branches and made a presentation change look like an
  evidence change.
- **Copy the complete native arena eagerly into the WebView.** This would
  discard bounded paging and mount an unbounded tree.
- **Store child structure in Tool Dock or disclosure state.** Tool presentation
  owns neither Session evidence nor File References and must remain movable
  without changing structure lifetime.
