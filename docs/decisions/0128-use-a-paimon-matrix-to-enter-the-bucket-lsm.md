# ADR-0128: Use a Paimon matrix to enter the bucket LSM

- **Status:** Accepted and implemented in the working tree on 2026-09-11.
  Local native matrix, file drill-in and Page Introspect passed; see validation
  for the independent native window test that remains unpassed.
- **Amends:** ADR-0087's shared presentation for Paimon's target and bucket.
- **Preserves:** Its retained, bounded, zero-source-I/O account, folded/all
  detail states, one picture per Account page, typed routes and file authority.

The owner selected variant A from the Paimon Quick Look prototype: a full-width
Partition × Bucket matrix opens the selected bucket's full-width LSM picture.
Every exact matrix coordinate states stored bytes, active files and non-empty
LSM levels together. Paimon therefore owns this presentation instead of forcing
its file-level structure into the format-neutral heatmap renderer. The other
formats and Paimon's intermediate partition picture retain the shared renderer.
Only the picture's matrix and LSM selectors receive a styling exception to the
shared-presentation contract. Account cards, ledgers, native file views and Shell
geometry retain their shared owners, tokens and 11px minimum text size.

A cell may carry a non-additive nested population count. Paimon supplies its
distinct active level count from the retained arena, after neutral folding.
An aggregate or unaddressable cell carries no such count: distinct counts are
neither summed nor inherited from one folded member. Missing coordinates are
distinct from observed empty coordinates. Matrix rows are virtualized and the
color scale is stable across the entire retained account, including filters.

The bucket picture separates complete per-level totals from its bounded file
window. Every level states how many of its files the current window includes;
the picture and existing Account collection move the same window. A partial
file window keeps the picture's coverage bounded even when every level total
is known. A different bucket's pending or retained page can never supply file links. File links still
call `revealDataFileIdentity` through the current typed bucket Reveal Path; the
existing Parquet, ORC and Avro inspection routes and Tool Views remain owners of
file structure, Preview, Introspect and physical evidence.

File identities now publish the distinct retained Manifest entry kinds beside
their source entry references. These are not inferred from active membership,
physical row kinds or filesystem deletion. Their bounded storage is included
in the independent retained-account measurement.

The prototype's key-range lanes used fictional numeric keys. The existing
native account does not expose comparable, typed tuple bounds, so the landed
picture groups files by their declared level and uses bars only for byte size.
It states this directly; neither column statistics nor file order is relabelled
as a primary-key range or compaction order. A future key-range projection needs
its own typed, bounded evidence before such geometry can be drawn.

The prototype alternatives were B (matrix above the LSM) and C (matrix beside
the LSM). A gives the selected scope the full editor width and keeps navigation
in the existing Structural Breadcrumb. Metadata lineage remains available in a
disclosure below the matrix so it does not displace the primary diagram.

## Validation and source capture

The frontend build, final 1,622-test frontend gate, focused decoder,
picture and Shell-contract checks, rustfmt, and workspace all-target Clippy
with warnings denied pass. The full Rust workspace run reports 816 passing
ordinary tests, including native count/kind reconciliation and Paimon IPC;
eight existing external/credential cases remain ignored. The standalone
`prisena --test editor_window_configuration` executable times out in its
unchanged three-second native window-transition wait. The no-fail-fast run
completed all other targets; this failure is retained, not hidden as a pass.

A freshly rebuilt debug app opened the real `partitioned_buckets` table at
Snapshot 3. The four matrix coordinates reconcile to seven active files and
9.52 KiB. `region=east / bucket 0` displays two files, 2.72 KiB and one non-empty
level; its cards show retained ADD kinds and sequence ranges. A card continued
through the existing Outline to Row Group 0, Column Chunk 0 (`_KEY_id`), Page 0,
and explicit Introspect. The existing Physical entries Tool displayed three
decoded values and the stored-payload account retained 24 bytes. Returning
through the Breadcrumb restored that same bucket and its counts. Native light
and dark surfaces were inspected. This is a local functional smoke, not remote,
signing, distribution or a complete required-size/layout-matrix acceptance.

The complete A/B/C prototype, evaluation, entry patch and per-file hashes are
captured in the ignored local source archive
`target/prototype-archives/paimon-quicklook-20260911-A.tar.gz` (SHA-256
`b5a3224973a60ff945b57701c6cba70840aa920631b2bf68ec9b72d3a1b93b67`).
Its disposable route, script and sources have left the working source tree.
No commit, archive branch, push or issue publication was authorized; the local
source capture can be moved to a throwaway Git branch when requested.

## Amendment 2026-09-12 — the matrix at scale (Phase 12)

A review of the landed picture against ADR-0087's bounds found that the
matrix's cell geometry, colour, hover path and keyboard path had each
re-decided something the shared card already settled, and that the level count
was patched onto a finished account. `docs/QUICK_LOOK_LANDING_PLAN.md`
Phase 12 records the decisions; this amendment records what now holds.

**Colour reads the even share.** The styling exception above covered the matrix
and LSM selectors, never colour semantics, so ADR-0087's rule stands here as in
every picture: a cell is its skew against the even share per member crossing,
in log₂ doublings, clamped to the span the reader picks (2× / 4× / 8×), with
the even share computed over the whole account whatever the partition filter
shows. The landed `8% + 45% × value ÷ max` fill is withdrawn. "Levels" is no
longer a heat choice: a distinct-level count is non-additive and declares no
even share, so it is stated in words on every exact cell — in the cell's second
line where the track is wide enough, in the tip, in the accessible name — and
never coloured. Metric, span, legend ramp, ⓘ popover and column totals are the
shared card's own.

**Geometry follows the shared card.** Column tracks come from the shared
track rule (32px floor, uniform, one column opened out by a click, horizontal
ellipsized heads with the whole name in `title`); cells are the shared 26px
line; the head row is sticky top and the row-head column sticky left inside
the card's own scroll box, so scrolling is never elision. Rows are virtualized
against one published row pitch, and the 2,048-row `all` bound is now asserted
at the DOM rather than assumed.

**Hover and keyboard follow the shared card.** One delegated pointer path,
ring overlays moved by `transform`, a tip portalled to `document.body`, and the
Tab hears a hover only after the pointer rests. The grid is one tab stop with
arrow, Home/End, PageUp/PageDown, Enter/Space and Escape travel; a folded head
or cell loads all and lands on its first member, as everywhere else. The
partition filter exists only in the `all` state, because the folded state's
rows are ranges and the two-state rule admits no third.

**The bucket picture.** A file's bar is its share of its level's complete
stored bytes, so it keeps its length across windows. A bucket's file window is
ordered by level ascending (ties in retained order), applied at page projection
for that parent only — an ordering the retained arena already produced by
accident and now states — so a level whose files are outside the window can say
whether they lie in earlier or later windows. The picture claims `pending` only
for a request that is its own bucket's window and answers `unavailable` with a
stated reason when the route slot holds some other page.

**The contract.** A nested population count is stated by the format on its
source cell and kept by the shared assembly exactly where it keeps the
identity: never on a folded range, never summed, never on a coordinate with no
address. No format enriches a finished account. The decoder validates the
shape — an axis word, a count bounded by the cell's leaves, an exact cell —
rather than one format's reading of it. Manifest entry kinds are a typed set
(`add`, `delete`, `unknown`) carried without a heap term; the wire list is
unchanged. A missing occurrence for a retained position is unreachable, so
`unknown` marks an inconsistency rather than a guess.

**The lineage leads, as a tree, and the matrix sets its numerals.** On seeing
the landed card the owner reversed the disclosure below the matrix: the
target's lineage is drawn between the controls and the grid, where the shared
picture draws its ribbon, and no disclosure remains. Asked next to make the
relationships themselves visible ("能看出具体的血缘关系"), the row of chips
became the tree Paimon's own metadata defines: the snapshot at the root, one
branch per head it names — schema, base and delta manifest lists, index
manifest — and each branch's retained artifacts as its leaves after an arrow.
The chips, node keys, bars and hover are the shared ribbon's own; only the
arrangement is Paimon's, and a ribbon not rooted at a snapshot falls back to
the shared row rather than inventing a root. Other formats keep the row: the
wire carries no parent relation, and only Paimon's structure is fixed enough
to read one off the head kinds. The matrix's text gained two registers:
heads and values set in the mono face at tabular widths (bucket ids and the
leading reading in medium 12px, partition specs and row totals in 11px), the
second reading a step quieter with a middle-dot separator, and a hairline on
each frozen edge so a scrolled picture still shows where its heads end.

**Deliberately unchanged.** The row's partition label still travels through the
drill rather than on every bucket identity (a label on 32,768 cells is the wire
cost that decision avoids). Metric, span and filter stay component-local, as
the shared card's do since Phase 11; a per-level file page kind is not added,
because the picture and the collection share one route window by this record's
own decision; the sparse matrix a dynamic-bucket table produces is an owner
question, not a defect.

**Validation.** Frontend build and 1,650 tests, `git diff --check`, rustfmt,
workspace all-target Clippy with warnings denied, and 822 ordinary Rust tests
pass; the standalone `editor_window_configuration` target still times out in
its unchanged native wait. Browser Mock smoke on the illustrative table: the
picture is one `role="grid"` with one tab stop, sticky computed positions on
the head row and row heads, 26px cells, a tip in `document.body` and three
rings positioned by `transform`, forty synthetic `mousemove`s causing no
mutation inside any row, arrow travel across rows and heads, the bucket drill
to an LSM whose bars are level shares and whose Pager names data files, light
and dark, and a 480px card. Not verified here: the native app, a wide or tall
account (the fixture is 2 × 2; the bounds are tested, not seen), a physical
pointer, and WKWebView's rendering of `display: contents` rows. One console
error on the Browser Mock, `File data Tool presentation is unavailable`, comes
from a file untouched by this branch and is recorded rather than claimed
fixed.

## Implementation repair 2026-09-12

A post-landing architecture and interaction review repaired four places where
the implementation did not yet uphold the decisions above. The route-local
Current Revision page slot now retains a failed request together with its
message, and every page projects pending or failed state only for the matching
format-native collection. A failure from another Bucket or namespace can no
longer make the current Bucket's retained file window claim `unavailable`.

The matrix now derives keyboard page travel from the live scroll viewport and
sticky-head height, writes the revealed position to the scroll owner, and
synchronizes its roving position from the DOM node that actually received
focus. Pointer-clicking a head therefore cannot leave arrow travel anchored to
an older node, and upward travel cannot put the focused row beneath the sticky
head. The shared card, matrix and LSM also cross one rested-hover interface for
their Tab-owned hover rather than each maintaining the timer protocol.

Every visible LSM file now has its own typed hover node and maps in both
directions to the matching Outline data-file identity, including when several
files occupy one Level. Exact Level keys are validated as canonical retained
`i32` values instead of silently dropping files after a malformed key. L0 and
later levels use the same Data semantic colour; Level remains visible in the
structure and labels. The LSM reading guide moved to the card's existing info
popover, and its totals, levels, file cards and target lineage tree use a more
compact responsive layout while preserving lineage-before-matrix order and
relationships.

A subsequent wide-window review rejected the compact `auto-fit` branch row:
it distributed siblings according to available width and let each flex row set
its own head and member positions, so the result read as several unrelated
chains. The lineage now has one Snapshot root rail, one shared trunk, one
aligned branch-head rail and one aligned artifact rail. Labels may truncate
inside those tracks, but their length cannot move a relationship.

The production frontend build, `git diff --check`, and all 1,665 frontend tests
pass. Browser Mock checks cover 1440×920 and 1080×700 in light and dark, the
file-card/Outline link, the LSM info popover, and a synthetic 2,048×2 matrix:
column-head click then ArrowDown stays in that column, PageDown uses the 16 rows
the measured viewport admits, and ArrowUp returns to a first row visibly below
the sticky head. No native WKWebView, physical-pointer, remote, signing, or
distribution acceptance is claimed by this repair.
