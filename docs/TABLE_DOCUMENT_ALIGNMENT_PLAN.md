# Table-format Document alignment

> **Owner decision (2026-10-28):** every recommendation below was accepted in
> one reply. Stages land as separate PRs that the agent squash-merges once
> their checks pass. The native WKWebView click-through stays with the owner.

The local development plugins `delta`, `paimon` and `hudi` already share the
Parquet runtime: one Worker, the Preview Tool, one Query Run page, and the
Properties and Outline Tools. Their Inspection Documents do not yet follow the
page grammar that the Parquet adapter defines in
[PLUGINS.md](PLUGINS.md#the-inspection-document), or the mark rules of the
[Semantic Mark System](SEMANTIC_MARK_SYSTEM.md). The relevant decisions are:

- page grammar: ADR-0156, ADR-0157, ADR-0158, ADR-0175 and ADR-0177;
- marks: ADR-0106 and ADR-0111.

This plan moves their pages onto that grammar. It does not widen their
read-only local scope or their evidence policy, and it does not change the
Document model. Each plugin's own plan
([Delta](TABLE_FORMAT_PLUGIN_PLAN.md), [Paimon](PAIMON_PLUGIN_PLAN.md),
[Hudi](HUDI_PLUGIN_PLAN.md)) still owns its supported profiles, source
authority and acceptance.

## Baseline (audit of `a499f5eb`)

The audit recorded real Worker Documents of a Paimon append table, a Delta
ordinary-rows table and a frozen Hudi COW recipe, and drew them in the Browser
Mock beside Parquet.

- **Identity.** All three plugins use the generic `folder` icon. Their old
  target ids are tombstoned and no fresh ids were authored, whereas ORC, Avro
  and CSV got fresh ones. No plugin declares `levels`.
- **Subject bar.** The landing-page kind reads "Overview", "Paimon metadata"
  or "Hudi metadata" rather than the target's name. No page offers Preview
  data.
- **Overview figures.** They are capture counts (captured bytes, members,
  property occurrences), not readings of the table. Paimon and Delta give
  their figures no captions.
- **Pages.**
  - No page draws a picture (ADR-0177).
  - Types are plain text, and Paimon also prints integers as text.
  - No page uses ranks, compression ratios or coverage.
  - Nearly every page ends with a scope paragraph.
- **Outline.** Delta and Paimon are two levels deep. Hudi is one flat level
  of inline pages, windowed in 16-row catalogs.
- **Physical drill-down.** Delta's held data-file footer is drawn as "Footer
  record #n" cards of Debug text, while Parquet draws the same footer as
  Row Group and Column Chunk pages.
- **SQL.** It reads `data` only, and Hudi gives no column completion.
- **Browser Mock recordings.** Hudi's recording is properties-only, Delta's
  predates Preview and Query, and Paimon has none.
- **Defects found:**
  - Delta footer pages built up to seven actions against the model's four,
    so a table with three held data files refused its footer navigation.
  - Hudi's "Evidence scope" caption denied rows that COW Preview serves, and
    its rows sat in `tool: none` cards, which the Preview Tool cannot read.
  - Hudi's schema page kind was the identifier `logicalSchema`.
  - Delta's Actions, CDF and footer pages had no kind or breadcrumb.

## Decisions

| # | Decision | Accepted choice |
| --- | --- | --- |
| D1 | Scope | Design the shared pieces (marks, levels, the held-footer builder) for the four table formats. Only Delta, Paimon and Hudi get per-format passes now; Iceberg follows later |
| D2 | Record totals on the Overview | Not shown. Declared physical records are not logical rows once deletion vectors, primary-key merges or MOR apply; a Preview read to its end states the real count |
| D3 | Explanatory prose | Page scope paragraphs are removed. Only reasons on absent values and refused reads remain (ADR-0175), plus at most one sentence of table caveat in the Properties Tool |
| D4 | Level palette | Table plugins declare Parquet's `rowGroup`, `columnChunk` and `page` levels for the held data-file drill-down. Slot 4 is a table data-file level drawn with a new glyph, never the shared `dataFile` icon, which would retint every plugin's `dataFile` cards. Other table concepts take structure glyphs and no slot |
| D5 | Structure glyphs | One glyph per concept, shared across formats (ADR-0099, ADR-0103): version or snapshot or instant, manifest list, manifest, data file, partition, file group, file slice, log block, deletion vector, tombstone, history, changelog |
| D6 | Target marks | Pictorial marks under fresh ids (ADR-0106). Paimon may redraw its V1 LSM-step silhouette under a new id; Delta and Iceberg avoid a filled stepped triangle. Specimens go to the owner as an artifact before merge |
| D7 | Data-file drill-down | A shared footer-level builder in a new leaf crate. It turns `FooterEvidence` into data file → Row Groups → Row Group → Column Chunk pages in the Parquet grammar. The Page level and byte browsing are deferred. A short ADR covers the crate and its contract |
| D8 | Hudi metadata reads | **Revised by the owner on 2026-10-28.** Keep Hudi's pages inline. Nest each window family under one section row, and add a partition → file group → slice Outline over the COW evidence, with a page per partition, file group and slice while the document has room. The original choice, on-demand retained projections (`hudi.page`, `metadataPreview`), is withdrawn: Hudi's worst-case document quotes are far beyond the shared 64 MiB projection ledger, the 16-row windows also follow the 64-block page limit, and Hudi's metadata is small and bounded |
| D9 | SQL metadata tables, scoped Preview | Deferred until S5 lands. Each metadata table first needs its retained-bytes audit |
| D10 | Hudi recording source | Assemble the real v6 non-partitioned COW table from tracked inputs inside the recorder; add no new binary fixture |
| D11 | Delivery | One PR per stage, or per format where the stage says so. Squash-merged after checks; native click-through by the owner |

## Stages

| Stage | Deliverable | PRs | State |
| --- | --- | --- | --- |
| S0 | This plan, the four defects above with regression tests, and Browser Mock recordings: Paimon (new) and a real Hudi v6 COW table with Preview and Query; Delta re-recorded with current code | 1 | Merged ([#851](https://github.com/prisena/prisena/pull/851)) |
| S1 | Page grammar on existing icons. Paimon: merged as [#852](https://github.com/prisena/prisena/pull/852). Delta part one: merged as [#853](https://github.com/prisena/prisena/pull/853). Hudi: merged as [#854](https://github.com/prisena/prisena/pull/854). Delta part two (its value, state, checkpoint, action and footer pages): merged as [#855](https://github.com/prisena/prisena/pull/855). Together they bring:<br>• a row-admitted Delta recording fixture, since the tracked checkpoint fixture's tail is outside the finite row profile<br>• landing kind is the target name<br>• Preview data and preview blocks<br>• a kind per page type and true breadcrumb trails<br>• four captioned, linked Overview figures<br>• `Value::Type` with family marks, numeric and byte values<br>• lead/trace ranks<br>• prose removed (D3) | 3, one per format | Merged |
| S2 | Fresh target marks (D6), shared structure glyphs (D5), Workbench bindings, `levels` (D4) and `open.icon` | 1 | Merged ([#858](https://github.com/prisena/prisena/pull/858)) |
| S3 | One picture per layer page (ADR-0177), following the ORC and Avro `bars`/`series` precedent | 3, one per format | Delta: merged ([#860](https://github.com/prisena/prisena/pull/860)). Paimon: merged ([#861](https://github.com/prisena/prisena/pull/861)). Hudi: merged ([#862](https://github.com/prisena/prisena/pull/862)) |
| S4 | Hudi Outline hierarchy over inline pages (revised D8) | 1 | Merged ([#863](https://github.com/prisena/prisena/pull/863)) |
| S5 | Shared held-footer builder (D7, [ADR-0233](decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)). Delta and Iceberg switch to it first; Paimon and Hudi then gain held data-file footer reads | ADR plus 4: the leaf with Delta, then Iceberg, Paimon and Hudi | The leaf with Delta: merged ([#866](https://github.com/prisena/prisena/pull/866)). Iceberg: merged ([#867](https://github.com/prisena/prisena/pull/867)). Paimon: merged ([#869](https://github.com/prisena/prisena/pull/869)). Hudi: merged ([#872](https://github.com/prisena/prisena/pull/872)) |
| S6 | SQL metadata tables, and Preview scoped to a data file or partition with row annotations (D9) | Later | Deferred |

## Per-format targets (S1 and S3)

| Format | Overview figures | Overview picture | Other pictures |
| --- | --- | --- | --- |
| Delta | Version (to History), Data files (to Files), Declared data bytes, Schema fields (to Schema) | Declared bytes per data file, as `bars` | History: actions per version, as `series` |
| Paimon | Snapshot (to Snapshot), Active data files, Declared data bytes, Schema fields | Data files per LSM level, as `bars` | Manifests: ADD and DELETE per manifest |
| Hudi | Table type, Completed instants (to timeline), File groups, Base-file bytes | Base-file bytes per file group, as `bars` | Timeline: instants per action |

Every figure states its scope or whole in its caption, and links where a page
holds its parts. A declared value keeps its declaration provenance.

## Checks for every stage PR

- `cargo fmt --all -- --check`, plus the affected crates' tests and strict
  Clippy, and the default Worker built with the touched plugin.
- `bun run format-plugins:check` when a declaration changes, and
  `bun run marks:check` in S2. `bun run wire:check` stays clean, since no
  model change is planned.
- Re-record the touched formats with `record_browser_mock_payloads`, then run
  their recorded-document Bun tests and `bun test tests`.
- A Browser Mock appearance check in light, dark and the minimum window,
  shared with the owner as screenshots or an artifact. It proves presentation
  only.
- The touched format's scoped native checks named in its own plan. The
  owner's native click-through is recorded separately.
- Update this plan's ledger, the format's own plan where it states page
  behavior, [PLUGINS.md](PLUGINS.md) where it describes the adapter, and
  `CHANGELOG.md`. S2 also updates SEMANTIC_MARK_SYSTEM.md, and S5 adds its ADR.

## Ledger

- 2026-10-28: plan accepted; S0 started.
- 2026-10-28: S0 implemented.
  - The Delta footer, Hudi Preview, Hudi schema kind and Delta action-page
    fixes landed, each with a regression test. The Delta held-footer test
    fails on `a499f5eb`.
  - Paimon and Hudi recordings were added. Delta was re-recorded: its
    tracked checkpoint fixture refuses rows (`deltaRowsUnsupported`), so the
    Delta rows and Query recording moves to S1.
- 2026-10-28: S0 merged as #851. S1 Paimon implemented.
  - Checks: plugin 104/0, Paimon host 46/0, both spawned confined gates on a
    branch-built paimon-development Worker, Bun 2444/0, strict Clippy and
    Browser Mock light/dark.
  - The Overview states no logical row count (D2); the Preview reads rows.
- 2026-10-28: S1 Paimon merged as #852. S1 Delta part one implemented.
  - Covers the landing grammar, the pure retained pages and the row-admitted
    recording fixture.
  - Checks: plugin 102/0, Worker 307/0 plus default 58/0, the spawned
    confined rows/footer gate on a branch-built Worker, Bun 2444/0, strict
    Clippy and Browser Mock light/dark.
  - The Model-paid value, state, checkpoint, action and footer pages follow
    in part two.
- 2026-10-28: S1 Delta part one merged as #853. S1 Hudi implemented.
  - A final landing pass reads the stages' data. The landing figure is Base
    files rather than File groups: MOR candidates hold base files, not typed
    groups.
  - Checks: plugin 212/0, Hudi host 24/0 plus Worker 307/0, the spawned
    active-metadata gate on a branch-built Worker, Bun and Browser Mock
    light/dark.
- 2026-10-28: S1 Hudi merged as #854. S1 Delta part two implemented.
  - Each descriptor states its kind and trail, and each entrypoint adopts
    them. The held footer's trail waits for S5, which rebuilds those pages.
  - Checks: plugin 102/0 and Worker 307/0. The spawned rows/footer gate
    failed once right after the Worker build; that output was not kept. It
    then passed three consecutive runs on the same SHA-bound Worker.
- 2026-10-28: S1 Delta part two merged as #855, which completes S1. S2
  implemented with the recommended specimens; it merges once the owner
  approves them.
  - Specimens: the
    [Table Format Marks](https://claude.ai/artifact/6f9VjNmRBWsJqCU6goqRkn)
    artifact. It holds alternatives per target, the seeds and the glyphs in
    Outline rows.
  - The recommended targets:
    - Delta Lake: a river delta's distributaries, green `#37A643`;
    - Paimon: the approved LSM levels under a new id, indigo `#546FDE`;
    - Hudi: two file groups of a base file and its log files, rose `#C8508A`;
    - Iceberg: an iceberg at the waterline, pale ice blue `#A4B8D0`.
  - Every free hue sits within 6–8 OKLab units of a colour these pages
    already draw, so the shapes carry identity (ADR-0106).
  - Delta, Paimon and Hudi draw the glyphs on their landing pages, Outline,
    crumbs and figures. Iceberg's landing only, until its own pass.
- 2026-10-28: the owner approved the recommended S2 marks and seeds
  unchanged.
- 2026-10-28: S2 merged as #858. S3 Delta implemented.
  - The landing page draws declared bytes per data file, and History draws
    actions per version.
  - Past 256 parts, a picture folds runs into their mean, as Parquet's Row
    Group series does.
  - S2's `default-worker:check`: all 38 Worker test selections passed. The
    last one was rerun on the S2 branch after the full run picked up S3's
    edits; the gate's Clippy loop did not run.
  - Checks: plugin 103/0 and the all-plugins Worker selection 412/0.
- 2026-10-28: S3 Delta merged as #860. S3 Paimon implemented.
  - The landing page draws data files per LSM level, and Manifests draws
    each declared manifest's ADD and DELETE records.
  - Checks: plugin 106/0 and the `plugin-paimon,query` Worker selection.
- 2026-10-28: S3 Paimon merged as #861. S3 Hudi implemented.
  - The landing page draws base-file bytes per file group. A COW recipe
    holds at most 128 base files and a MOR candidate 32 file groups, so the
    picture never folds.
  - The first timeline page draws instants per action: Hudi's twelve named
    actions plus one bar for any other.
  - The landing pass is now fallible. Both working quotes grow by their
    picture's bound, and tests measure the largest picture against them.
  - Checks: plugin 215/0 and the `plugin-hudi,query` Worker selection 73/0.
- 2026-10-28: S3 Hudi merged as #862, which completes S3. The S4 survey
  found D8's on-demand design too costly for its benefit:
  - Hudi's document quotes are worst-case bounds of about 340 MiB in all
    (the timeline's alone is 286 MiB at its limits). Every projection must
    reserve from a shared 64 MiB ledger, so each page would need a new,
    tightly quoted builder.
  - The 16-row windows also follow the 64-block page limit, since each
    timeline entry adds a hex block.
  - Hudi's metadata is small and bounded: at most 256 property entries, 128
    timeline entries and 128 selected base files.
- 2026-10-28: the owner revised D8 (inline pages, nested Outline,
  partition → file group → slice tree). S4 implemented:
  - A final pass gathers each window family under one section row that
    opens its first window; a family of one window stays one row. The
    timeline lists its instant members, and each producer's catalogs sit
    under one evidence row.
  - The COW evidence producer adds the Partitions tree. A recipe of at most
    32 file groups also gets a page per partition, file group and slice,
    while the 256-page budget has room. Past that, the tree's rows open the
    evidence windows that list them.
  - MOR evidence deliberately types no partition, so its tree is a
    follow-up that needs the base write statistics decoded as COW does.
  - The COW evidence quote grows by the tree and the pages, and the Open's
    high water by the nesting pass. Tests measure the nesting of the
    largest flat Outline and all seven real COW fixtures against them. The
    32-group page bound is priced, not measured: no synthetic recipe of
    that size exists.
  - Checks: plugin 219/0, the `plugin-hudi,query` Worker selection 73/0,
    the spawned active-metadata gate on a hudi-development Worker built
    from this branch, and Browser Mock light and dark.
- 2026-10-28: S4 merged as #863. Its review found that a one-row Document
  table opened with its row hidden in a narrow pane. The cause predates the
  plan: since #514 a wrapper sat between the card body and its collection,
  so ADR-0079's narrow-pane rule made the body a scroller. S4's one-row
  partition, file group and slice pages made it common. The owner chose to
  fix it before S5: [#864](https://github.com/prisena/prisena/pull/864).
- 2026-10-28: the one-row table fix merged as #864. S5 started, with
  ADR-0233 written under D7. S5's first PR adds `prisena-parquet-footer-document`
  and moves Delta onto it:
  - The leaf builds five pages in the Parquet grammar: the data file, the
    physical schema, the Row Groups, each Row Group and each Column Chunk.
    Footer declarations and this read's counters go to the Properties Tool.
  - Every allocation is a request paid from the consumer's own original P
    before it is made. A page makes at most 512 builder requests and 68
    links; the worst page of the helper's widest footer needs 346 and 65.
  - Delta pays its requests from its footer planning P. Its request gains
    a column selector and new section names, and its windows grow from 8 to
    32 records.
  - S5 now takes four PRs: the leaf with Delta, then Iceberg, Paimon and Hudi.
- 2026-10-28: S5's first PR merged as #866. Iceberg moved onto the leaf:
  - Its source Scope pays each request; observation brackets every request
    and the leaf's checkpoint keeps Iceberg's zero-byte cancellation reserve
    in every footer walk.
  - Its request gains a column selector and the new section names, and its
    request maps grow to eight fields, priced as such.
  - Its landing link keeps its title and icon; its map now has six fields,
    within the Complete Document's existing price.
  - All nine boundary tests pass under the five-format selection, including
    the per-constructor allocator trace now taken over all five page kinds.
- 2026-10-28: Iceberg merged as #867. Paimon gains held data-file footer reads:
  - `paimon.physical`, a sixth Function, is a LiveRead on the Preview's local
    profile. An active data file's page under Data files links "Parquet
    footer" when the Open holds that file for rows.
  - One P admitted on the actual Task pays every read, helper, decoding and
    page request first; a page takes at most 1,058 requests, with request maps
    of six fields. The [footer ledger](../plugins/formats/paimon/native/FOOTER_INSPECTION.md)
    has the numbers.
  - A source error keeps the SDK's own failure, so a grown held file or a
    rewritten Required member is `sourceChanged`.
  - The Browser Mock recording now holds both held files' footer pages.
  - Seen in the Browser Mock: a page's actions take the widest label's width
    and never wrap, so the Data file page's four actions need about 824px and
    run past a narrower pane. Its third action already did below about 616px.
- 2026-10-28: Paimon merged as #869. The owner chose to fix the page-action
  overflow before Hudi: a row of reads wider than its bar now shrinks to the
  bar, one row of one width, and a label that no longer fits elides. At a
  510px editor the Data file page's four reads fit at 123px each, with only
  "Captured original manifest OCF" elided.
- 2026-10-28: the page-action fit merged as #870. Hudi gains held base-file
  footer reads, S5's last step:
  - `hudi.physical`, Hudi's first metadata Function, so the declaration gains
    `metadataPreview`. It is a LiveRead on the Preview's local profile.
  - The Open links each held base file: a Footer column on the COW recipe, the
    action of each COW file slice page, and a Footer column on the MOR
    association windows (a link on Base rows, a reason on Log rows). Each
    link is priced in the Document quote that draws it.
  - Hudi writes larger footers, so the read uses the helper's Hudi v6 footer
    profile (512 KiB) and `PhysicalOptions::hudi_v6_cow()`.
  - The [footer ledger](../plugins/formats/hudi/native/FOOTER_INSPECTION.md)
    has the numbers. COW has Host and confined checks; the MOR rows gate reads
    footers too but needs the hudi-rs archive and was not run.
- 2026-10-28: Hudi merged as #872, so S5 is complete: Delta, Iceberg, Paimon
  and Hudi draw every held Parquet data file's footer through the one leaf.
  - Still owed: the owner's native click-through of the four formats' footer
    pages (`docs/LOCAL_ACCEPTANCE.md` lists the Paimon and Hudi walks), and
    a run of the Hudi MOR rows gate, whose footer reads need the hudi-rs
    archive.
  - S6 (D9) was deferred until S5 landed. It is now the only open stage.
