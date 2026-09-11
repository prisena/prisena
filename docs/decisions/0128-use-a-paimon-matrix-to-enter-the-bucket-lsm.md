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
