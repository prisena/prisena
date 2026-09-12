# ADR-0130: Open Paimon lineage members on first visit

- **Status:** Accepted and implemented on 2026-09-12 after the owner requested
  click-through navigation for the metadata lineage.
- **Amends:** ADR-0129's requirement that a member's page already be cached.
- **Preserves:** Exact references, retained evidence, bounded paging, typed
  routes, existing error surfaces, and hover without reads.

Snapshot and Schema keep their direct existing routes. A Manifest-list head
offers **Browse Manifest occurrences** and an Index-manifest head offers
**Browse Table indexes**. Their accessible names and hover titles identify
collection navigation; neither claims to open a new per-list detail page.

An exact Manifest occurrence or Index entry is clickable on the first visit.
If its typed item is cached, the existing route builder opens it immediately.
Otherwise the Tab's `revealMetadata` action resolves the exact opaque reference
and full declaring-head key through the Session's retained account. The search
uses pages of at most 500 items, freezes the known section total when present,
validates page identity and progress, and retains only the matching window for
Outline. It performs no filesystem or remote object reads.

The picture displays an opening state while an explicit click resolves. Hover
still only highlights; it does not warm any collection. A replaced request,
navigation away (including away and back), changed Revision, or closing Session
invalidates the pending destination. Only a current completion may navigate or
report a safe metadata error. A folded group remains informational because it
does not identify an exact member.

Browser Mock validation opens Manifest and Index details directly from a fresh
table Overview before their collections have been visited, and checks the
collection-head destinations and existing Snapshot/Schema routes. Native
WKWebView acceptance remains separate.

The production build, all 1,682 frontend tests, and `git diff --check` pass.
