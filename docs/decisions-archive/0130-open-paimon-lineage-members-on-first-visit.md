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

## Amendment 2026-09-12 — one located window replaces the page scan (Phase 13)

The bounded page scan this record described is replaced by
`locate_paimon_account_item`, which answers which window of the retained
collection holds an exact reference with the very page `get_paimon_account_page`
would return at the aligned offset (`index − index mod limit`, the same ordered
window and the same `page_bounds` clamping). One request replaces one request
per window: for a collection of 8,192 Index entries that was up to seventeen
IPC calls on one click. The declaring-head check, the cached-pages-first path,
the retained-window-only Outline cache, the masked transport failure and the
zero-source-I/O guarantee are unchanged, and the located window is validated
as strictly as a paged one plus its alignment. A reference the retained
collection does not hold is now a contextual native error that names the
collection and never echoes the caller's string, so the picture surfaces the
generic load message rather than the "not retained in this lineage" banner;
that banner remains reachable for a terminalized section, a non-available
window and a cached window that holds the reference under a different head.
The head-key grammar the ribbon and this navigation compare is minted by one
pair of constructors (`paimonManifestListHeadKey`, `paimonIndexManifestHeadKey`)
pinned against the native projection. Recorded in
`docs/QUICK_LOOK_LANDING_PLAN.md` Phase 13, Package B.
