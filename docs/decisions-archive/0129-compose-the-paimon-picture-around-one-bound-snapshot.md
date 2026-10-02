# ADR-0129: Compose the Paimon picture around one bound Snapshot

- **Status:** Accepted and implemented on 2026-09-12 after the owner asked for
  the picture to feel integrated and for its parts to be related.
- **Amends:** ADR-0128's target-picture composition.
- **Preserves:** One Account card, retained evidence and bounds, two detail
  states, even-share colours, typed navigation, and the Bucket LSM route.

The target's picture is titled **Revision structure**. One bound Snapshot
scopes both the metadata lineage and the active-file distribution. They share
the card's surface, a scope strip with complete active-file counts and stored
bytes, and the Tab's existing hover identity. At a wide card they appear beside
each other; narrower cards put metadata before distribution. The distribution
owns its metric, range, partition filter, matrix and column totals as one
reading. Its totals remain about the entire account when filtering partitions.

Only declared metadata relationships have artifact edges. Common Snapshot
scope does not claim that a particular Manifest contributes to a particular
Bucket: the retained Quick Look contract does not publish that relationship.
No trace of file-level contribution, compaction order or key range is inferred.
A ribbon without a Snapshot root keeps the shared ribbon and distribution
without inventing a common root.

Hover or keyboard focus on a metadata member highlights its declaring branch
and shared Snapshot scope. Snapshot and Schema navigate through their existing
typed routes. Manifest occurrence and Index entry references link to their
exact Outline identities; opening them additionally requires the matching
typed item in a retained Account page. Joins compare full opaque references
and declaring-head keys, never bounded display labels. Folded members remain
informational. A head without an exact Editor route keeps its pinned reading.
Hover and relationship projection start no reads; explicit navigation retains
the existing route loader and authority checks.

Pointing at a Bucket cell also highlights its column-total reading. Only the
bounded metadata map, tooltip and margin subscribe to immediate pointer state;
the matrix retains its memoized rows, delegated pointer and compositor rings.
The Tab still receives only rested hover. Shared cards, evidence ledgers, file
views and Shell layout keep their existing owners and presentation rules.

Browser Mock validation covers the owner's 2258×1063 wide window, the normal
1440×920 window, and the minimum 1080×700 window in light and dark. It checks
metadata-before-distribution order, one root, aligned metadata rows, contained
scrolling, Snapshot navigation, metadata/Outline linkage and the pointed
cell/column-total link. Browser evidence is presentation validation; native
WKWebView acceptance remains separate.
