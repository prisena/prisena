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
| S6 | SQL metadata tables, and Preview scoped to a data file or partition with row annotations (D9). Its [plan](#s6-plan-sql-metadata-tables-and-scoped-preview) sets D12–D18 | S6a–S6e (below) | Merged: S6a ([#876](https://github.com/prisena/prisena/pull/876)), S6b ([#878](https://github.com/prisena/prisena/pull/878)), S6c ([#880](https://github.com/prisena/prisena/pull/880)), S6d1 ([#881](https://github.com/prisena/prisena/pull/881)), S6d2 ([#882](https://github.com/prisena/prisena/pull/882)), S6e ([#883](https://github.com/prisena/prisena/pull/883)) |
| S7 | Second pass from the 2026-10-29 audit: caveats, ways in and back, names, column hints, landing Properties, Hudi's raw evidence, deeper pages and Delta's schema. Its [plan](#s7-plan-second-alignment-pass) sets D19–D28 | S7a–S7g (below) | Merged: S7a ([#896](https://github.com/prisena/prisena/pull/896)), S7b ([#897](https://github.com/prisena/prisena/pull/897)), S7c1 ([#898](https://github.com/prisena/prisena/pull/898)), S7c2 ([#899](https://github.com/prisena/prisena/pull/899)), S7d ([#901](https://github.com/prisena/prisena/pull/901)), S7e ([#903](https://github.com/prisena/prisena/pull/903)), S7f Delta ([#905](https://github.com/prisena/prisena/pull/905)), S7f Paimon ([#907](https://github.com/prisena/prisena/pull/907)), S7f Hudi ([#908](https://github.com/prisena/prisena/pull/908)), S7g ([#909](https://github.com/prisena/prisena/pull/909)) |

## Per-format targets (S1 and S3)

| Format | Overview figures | Overview picture | Other pictures |
| --- | --- | --- | --- |
| Delta | Version (to History), Data files (to Files), Declared data bytes, Schema fields (to Schema) | Declared bytes per data file, as `bars` | History: actions per version, as `series` |
| Paimon | Snapshot (to Snapshot), Active data files, Declared data bytes, Schema fields | Data files per LSM level, as `bars` | Manifests: ADD and DELETE per manifest |
| Hudi | Table type, Completed instants (to timeline), File groups, Base-file bytes | Base-file bytes per file group, as `bars` | Timeline: instants per action |

Every figure states its scope or whole in its caption, and links where a page
holds its parts. A declared value keeps its declaration provenance.

## S6 plan: SQL metadata tables and scoped Preview

> **Owner decision (2026-10-28):** D12–D18 below were accepted as
> recommended, in one reply. D9 deferred S6 until S5 landed and asked for
> each metadata table's retained-bytes audit first; this section is that
> audit and the decisions it led to.

### Parquet, the reference

- **SQL.** A Session's Query registers `row_groups`, `column_chunks` and
  `pages` beside `data` (`QueryTable.metadata`, at most 16 tables). Each is a
  `RetainedTable` built from the Session's retained arena when a plan scans
  it, only in the projected columns, with no source read. Open states them in
  `query_tables`, so SQL completion names them. They came with #577 and no
  decision record.
- **Preview.** The request carries a scope (Row Group, Column Chunk, Page).
  Each layer page holds a `rows` block of its own scope. A rows header states
  `scope` crumbs and per-row `annotations`, such as a row's Row Group ordinal
  with a target naming that Row Group's page; an annotation the reader cannot
  prove is absent, never guessed.

### Audit: what each Session retains

Every candidate table below is built from state the Session already holds,
or from captured bytes it holds, so S6 adds no retention at Open.

| Format | Retained state | Bounds | Retained ceiling |
| --- | --- | --- | --- |
| Delta | `DeltaInspection`: active Adds (path, size, declared modification time, partition values, `numRecords`, deletion vector), tombstones, the JSON-tail commit history (operation, timestamp, action counts), protocol, metadata, schema, checkpoint recipe | 256 Adds (16 in the row profile), 256 tombstones, 64 commits | 64 MiB |
| Paimon | `Inspection`: the selected snapshot, schemas, manifest-list records, manifest entries (kind, partition bytes, bucket, level, file, records, bytes, sequences), one index manifest, the active-file indices | 16 schemas, 96 list records, 96 manifests, 16,384 records; 16 files in the row profile | 64 MiB (32 MiB semantic) |
| Hudi | properties occurrences; the active timeline (names; action and state re-parsed from them); commit JSON bytes held by the source; the COW recipe (partition and file-ID text only as spans into commit JSON); the MOR candidate (held base and log members; a partition is only a parent path) | 256 properties, 128 instants, 128 selected base files, 96 held MOR members | 2 MiB |

Open parses Hudi's declared schema for its schema page, then drops it, so
Open states no `query_columns` for Hudi.

### Blockers

1. **Funding.** `RetainedTable` builds its batch inside `scan` and pays for
   nothing. The table plugins fund every Query allocation from the Query's
   original P/W (ADR-0198, ADR-0200–0203). The SDK's funded batch source
   (`funded_task_table_blocking_batch_source`) is the candidate instead.
2. **Query needs admitted rows.** Each binder refuses a Session whose rows are
   refused (`deltaRowsUnsupported`, `paimonRowsUnavailable`,
   `hudiCowRecipeUnavailable`), and `QueryTable.provider` (`data`) is
   mandatory. Binding also verifies Required members and, for Hudi, reads
   every base footer, before any statement runs.
3. **Open.** No plugin fills `query_tables`, and Paimon's overview audit
   refuses a non-empty one.
4. **Funded rows encoding.** The funded encoder all three Previews use
   (`rows_frame_funding`) refuses a non-empty `scope`, `annotations` or
   `unavailable`, and its quote assumes them empty. Parquet uses the unfunded
   encoder.
5. **Readers read the whole table.**
   - Delta's checked binder accepts only the complete Add set, and its rows
     carry no per-row file identity.
   - Paimon's primary-key merge needs every file; a single PK file holds
     physical versions, not rows.
   - Hudi's MOR selection runs over the whole input, with cross-group checks.
   - Paimon append files and Hudi COW base files can be read one at a time by
     the same funded readers.
   - None carries a row's file to the encoder today.

### Decisions

| # | Decision | Recommended choice |
| --- | --- | --- |
| D12 | Funding | Build each table-format metadata table as a funded source on the same P/W and read scope as `data`: one batch from retained state, every buffer paid before it is made. Never `RetainedTable`. One short ADR records the rule |
| D13 | Reach | Metadata tables register only beside an admitted `data`. A Session with refused rows keeps no Query in S6; a metadata-only Query is a later decision |
| D14 | Tables | Shared `files` for data files, and each format's own word for its history. Columns mirror the pages, in SQL names; declarations stay declarations, `NULL` where undeclared; no record totals (D2). See the table below |
| D15 | Open | Open states each table in `query_tables`, paid in its own audit. Hudi also states `query_columns` from the declared schema when its `_hoodie_` columns are known to be stored (`hoodie.populate.meta.fields` absent or true, or MOR) |
| D16 | Scoped Preview | First extend the funded encoder to price `scope` and `annotations` within the model's caps. Then: a Hudi COW or MOR file slice (MOR filtered from the full merge, so its checks stay); a Paimon append data file. Annotate a whole-table row's file where the reader knows it, with a target naming that file's page. Paimon PK stays whole-table. Delta's file scope and every partition scope wait for their own stage |
| D17 | Delivery | S6a: ADR, the SDK's funded table, Delta's tables. S6b: Paimon's tables. S6c: Hudi's tables and column completion. S6d: the funded encoder's scope and annotations, and Hudi's slice Preview. S6e: Paimon's append file Preview and annotations |
| D18 | Iceberg | Not in S6 (D1) |

| Format | Table | One row per | Built from | Rows at most |
| --- | --- | --- | --- | --- |
| Delta | `files` | active Add | active Adds | 16 |
| Delta | `tombstones` | Remove tombstone | tombstones | 256 |
| Delta | `history` | captured JSON commit | commit history | 64 |
| Paimon | `snapshots` | the selected snapshot | snapshot | 1 |
| Paimon | `schemas` | captured schema | schemas | 16 |
| Paimon | `manifests` | manifest-list record | manifest lists | 96 |
| Paimon | `files` | active data-file declaration | manifest entries | 16 |
| Hudi | `timeline` | active timeline member | timeline | 128 |
| Hudi | `properties` | property occurrence | properties | 256 |
| Hudi | `files` | held base file, and MOR log file | recipe or candidate | 128 |

### Costs and limits

- A statement that reads only a metadata table still pays the bind-time work:
  Required verification for all three, and every base footer for Hudi.
- Neither Paimon's nor Hudi's `files` table has partition columns, though this
  plan first proposed them. Paimon's static column list cannot follow each
  table's partition keys (S6b), and Hudi's partition and file-ID text would
  need decoding from the held commit JSON per Query (S6c).
- Each table's batch is bounded by its row ceiling above and paid from W
  before it is built; it is dropped with the Query.

## S7 plan: second alignment pass

> **Owner request (2026-10-29):** "继续优化吧" (keep optimizing), after S6
> completed. This section is the audit that request led to and the decisions
> it recommended, which the owner accepted unchanged on 2026-10-29.

### Audit (`main` at `9e6bee75`)

Three read-only audits, one per format, compared every page kind and
capability with Parquet's. They were static reads; nothing was built or run.
Findings across the formats:

1. **Open caveats are never shown.** The frontend validates
   `overview.warnings` (`src/formats/frontend/documentModel.ts`) but no surface
   draws it. Parquet states its caveats as a scoped "Open Attempt" warnings
   block in the Properties Tool. So none of the three says why its rows are
   refused, and their Rows cards fall back to generic or jargon text
   ("Outside the finite row profile: …", "original finite constructor
   source/Layout profile").
2. **Stale text.**
   - Hudi's timeline pages say file slices "have not been admitted", and its
     instants have "no payload/schema/snapshot admission", while those
     payloads feed the recipe, schema and partition pages.
   - Delta's Open caveat says child-file detail is unavailable, which S5 made
     untrue.
   - Paimon's Snapshot page says logical rows are "Not measured", though
     Preview reads them.
3. **Held footer pages are hard to reach and lead nowhere.**
   - Delta links a footer only from one landing action; its Files listing
     and File pages have none.
   - The footer data-file pages of all three link back to nothing; the
     leaf's `member_links` hook is unused or carries only Previous/Next.
4. **Names.**
   - Every title is a constant ("Delta table", "Paimon table", "Hudi table")
     where Parquet names the source, and that title is the navigation root.
   - Paimon titles pages by coordinates ("Data files · item #1",
     "Schemas · member #2"), and Hudi's crumbs are not trails.
   - The footer leaf's kinds ("Row Groups", "Row Group", "Column Chunk")
     differ from Parquet's ("Row groups", "Row group", "Column chunk"), and its
     codec and encoding values draw no storage marks.
5. **Rows blocks state no columns** before a read, though each Open knows
   them, and the first Query draft is the generic `SELECT * … LIMIT 100`.
6. **Deeper pages** open on listings or cards with no figures, and keep their
   subject's facts on the page instead of in the Properties Tool (ADR-0177,
   ADR-0158). S3 covered only the landing and history pages.

Per format:

- **Delta.** A synthetic "root" schema row, which the Outline counts.
  `query_columns` lists every schema node rather than the top-level columns,
  which holds only while the row profile stays flat. Each Add's declared
  column statistics are kept but not shown.
- **Paimon.** The landing does not say what kind of table it is: append or
  primary key, its keys, bucket, file format, merge engine. Manifest-list
  records take the "Manifest record" kind and the data-file glyph. Cards draw
  the generic `folder` mark, and deletion-vector offsets are numbers, not
  bytes.
- **Hudi.** Commit JSON reads only as hex. Several readings appear twice, as
  a hex Code block beside a Bytes view of the same bytes. Slices past 32 file
  groups have no way to their rows or footer. Every landing bar opens the
  recipe, and window paging sits in the page body rather than the subject bar.

### Decisions (accepted 2026-10-29)

| # | Decision | Recommended choice |
| --- | --- | --- |
| D19 | Open caveats | Each table plugin draws one scoped warnings block routed to the Properties Tool, as Parquet's "Open Attempt" does: one plain sentence per caveat, the specific refusal reason first. The landing Rows card states that reason as its absent value, and a withheld action says why. Stale sentences go |
| D20 | Document title | The source's name, as Parquet uses its file name |
| D21 | Ways in and back | Every held data file opens its footer from its listing and from its own page. Footer data-file pages link back to the plugin's page for that file through the leaf's `member_links`; Paimon's also offer the file's rows. Hudi's slices catalog links every slice's rows and footer (up to 128), and each landing bar opens its own group |
| D22 | Names and trails | Pages are titled by their subject (file name, `Schema {id}`, field name), with an ordinal only as fallback. Outline labels equal titles, crumbs are trails, and page ids stay. The leaf's kinds follow Parquet's casing and its codec and encoding values draw Parquet's storage marks. Paimon's cards draw their level's mark, and deletion-vector offsets are bytes |
| D23 | Column hints | A Rows block hints its columns when Open knows them, and the generic first Query draft lists `query_columns` when they are stated |
| D24 | Landing Properties | Paimon's landing states its table kind, keys, bucket, file format, merge engine and deletion vectors from the retained schema. Hudi's states its record key, partition fields, precombine field and base-file format, and its Revision as a revision value |
| D25 | Readable evidence (Hudi) | A captured window that is valid UTF-8 JSON reads as JSON Code, otherwise as labelled hex (the Iceberg rule). Each reading appears once, referenced token ranges are marked in the Bytes view, and window paging moves to the subject bar |
| D26 | Deeper pages | Figures, then a picture where the page lists parts, then details, with the subject's own facts in the Properties Tool (ADR-0177, ADR-0158). The page-composition test checks the table recordings too |
| D27 | Delta schema and statistics | The schema starts at its top-level fields, with no synthetic root. `query_columns` comes from the SDK's top-level helper. Each file's declared column statistics are listed, with no sums (D2) |
| D28 | Deferred | Each needs its own owner decision: Delta's file and partition scope (deltalake-core file selection under the ADR-0194/0195 gates); Paimon's partition pages and Preview; Hudi's partition Preview, whole-table file annotation and MOR slice pages; the held files' Page level, page detail, Bytes, statistics and Row Group rows (an ADR-0233 revisit); Preview totals for Delta and Hudi (D2); wider row profiles; a metadata-only Query (D13) |

### Stages

| Stage | Deliverable | PRs |
| --- | --- | --- |
| S7a | D19, D20 and the stale text, for all three formats | 1 |
| S7b | D21 | 1 |
| S7c | D22 | 2: the leaf's kinds and marks first, re-recording every format that uses it (Iceberg included), then the per-format names and marks |
| S7d | D23 and D24 | 1 |
| S7e | D25, for Hudi | 1 |
| S7f | D26 | 3, one per format |
| S7g | D27, for Delta | 1 |

Each stage keeps the S0–S6 rules: no new evidence, no source authority, and
every new allocation paid as its plugin's rules require.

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
- 2026-10-28: the owner started S6. Three read-only audits (Delta, Paimon,
  Hudi) found five blockers: unfunded `RetainedTable`, Query only for
  admitted rows, no `query_tables` at Open (Paimon refuses them), a funded
  rows encoder that refuses scope and annotations, and readers that read the
  whole table. The [S6 plan](#s6-plan-sql-metadata-tables-and-scoped-preview)
  proposes D12–D18 and five PRs, awaiting the owner's decisions.
- 2026-10-28: the owner accepted D12–D18 as recommended. S6a starts.
- 2026-10-28: S6a implemented.
  - [ADR-0234](decisions/0234-fund-table-plugin-metadata-tables-from-the-querys-planning-p.md)
    records D12, with one refinement: a scan pays its batch from the Query's
    original planning P, not from a W at execution. Nothing is read, so a
    funded blocking source would add a producer, source activity and a drain
    for nothing. The schemas stay paid through Results encoding with `data`'s
    values.
  - The SDK's `metadata_table` module builds a table from retained rows. Its
    tests measure the bind exactly and each scan within its quote, keep the
    payment until the last buffer alias, and refuse a scan at q−1 having
    built nothing.
  - Delta registers `files`, `tombstones` and `history` beside an admitted
    `data`, and Open states them. The spawned confined rows gate queries them
    on a branch-built `delta-development` Worker, before and after a source
    change.
  - The Delta normal-rows Host tests had passed without running their bodies
    since #738: the child's exact filter kept the crate name and matched no
    test. The parent now strips it and requires one passed test; all six
    run and pass.
  - Checks: SDK 178/0, Delta plugin 107/0 in both feature modes, the Worker's
    `plugin-delta,query` 102/0, `delta-development` 239/0 and all-plugin
    420/0 and 421/0 selections, strict Clippy, the spawned confined gate,
    Bun 2456/0, and the Browser Mock completing the tables and their columns.
- 2026-10-28: S6a merged as #876. S6b implemented: Paimon's tables.
  - A row-admitted Query registers `snapshots`, `schemas`, `manifests` and
    `files`, and Open states them. Partition values are not columns: the
    static column lists cannot follow each table's partition keys. Record
    totals stay out (D2).
  - Paimon's Query P is exact, so the binder adds the tables' bill: each
    provider and schema, four full scans of each table at the Query's batch
    size, the combined value owner and a guard wrapper that returns it. The
    SDK gains `metadata_scan_bytes` and `combined_value_owner_bytes` for it.
  - Paimon keeps its Open overview in the Session, so the stated table names
    are retained; its overview audit now counts them instead of refusing them.
  - Checks: SDK, Paimon plugin in both feature modes, the Worker's Paimon,
    `paimon-development` and all-plugin selections, both spawned confined
    gates on a branch-built Worker, Bun and the Browser Mock recording.
- 2026-10-28: S6b merged as #878. S6c implemented: Hudi's tables and column
  hints.
  - A row-admitted Query registers `timeline`, `properties` and `files`, and
    Open states them. A timeline row re-reads its name's declaration through
    a new non-allocating leaf function, `timeline_name_declaration`, so a scan
    prices exactly with no vector kept at bind.
  - When the meta columns are stored (MOR, or `hoodie.populate.meta.fields`
    absent or true), Open also states `query_columns`: the five `_hoodie_`
    columns, then the declared schema's top-level fields. A Host test checks
    them against `data`'s actual columns. Hudi keeps no overview in the
    Session, so nothing new is retained.
  - The binder adds the tables' bill to the composed P, as Paimon's does, and
    the guard returns one combined value owner. The local Preview binding is
    unchanged.
  - MOR's column names have unit coverage only: the MOR rows gate needs the
    hudi-rs archive and was not run.
  - Checks: the Hudi leaf 283/0, the plugin 227/0 in both feature modes,
    the Worker's `plugin-hudi,query` 79/0, `hudi-development` 158/0 and
    all-plugin 424/0 and 425/0 selections, strict Clippy, both spawned
    confined gates (the footer gate now also queries the tables), Bun
    2456/0, and the Browser Mock completing the tables and `_hoodie_`
    columns.
- 2026-10-28: S6c merged as #880. S6d is split into two PRs: S6d1, the
  funded encoders' scope and annotations, and S6d2, Hudi's slice Preview.
- 2026-10-28: S6d1 implemented.
  - Blocker 4 named only `rows_frame_funding`, but Hudi's Preview uses the
    nested quote (`nested_rows_frame_funding`), which refused them too.
  - Both quotes now admit a window's scope and annotations within the
    model's caps. One shared module checks them without allocating and
    prices them by their actual lengths and counts. An unavailable record
    still refuses.
  - The shared header now rebuilds each kept annotation target's request
    entry by entry instead of cloning it. A clone keeps whatever spare
    capacity the plugin's map holds, which no quote can see. The frames are
    byte-identical.
  - Each quote now prices a failed header validation's subject at 64 bytes,
    so existing quotes grow slightly. The nested quote had priced
    "rows window", one byte short of the "rows warning" an empty warning
    reaches.
  - Checks: SDK 183/0, and 185/0 with all features; the Delta, Iceberg,
    Paimon, Hudi and Parquet plugins in both feature modes; the Worker's
    all-plugin selections 424/0 and 425/0; strict Clippy; and the spawned
    Delta ordinary rows gate on a branch-built Worker.
- 2026-10-28: S6d1 merged as #881. S6d2 implemented: Hudi's COW file-slice
  Preview.
  - Each COW slice page holds a "Rows of this file slice" block and offers
    "Preview data" before its footer action. The request names the slice
    (`{ "slice": n }`). The binder keeps Required verification and schema
    admission over the whole recipe, then the scan reads that one base file.
  - The rows header states the slice as its scope, by the slice page's
    title, and annotates every row with its base file. The one target is the
    footer page the slice page also opens. The binder adds the window's fixed
    bill to the Preview's original P and builds it from the frozen recipe.
  - Narrowed from D16: MOR has no slice pages (D8 drew the slice tree over
    COW only), so a MOR slice request refuses and MOR slice rows wait for MOR
    slice pages. The whole snapshot's rows carry no file annotation, because
    the engine's plan keeps no row's member; the annotation is absent rather
    than guessed.
  - Checks: the Hudi plugin in both feature modes, the Worker's Hudi
    selections and all plugins, strict Clippy, the spawned footer gate (now
    also reading a slice's rows) on a branch-built Worker, Bun and the
    Browser Mock recording. The MOR refusal has no automated coverage: every
    MOR fixture needs the hudi-rs archive.
- 2026-10-29: S6d2 merged as #882. The owner started S6e. S6e implemented:
  Paimon's append data-file Preview and row annotations.
  - Every append Preview row names its data file, whose page the targets
    open. The scan reads the bound files in order and refuses a file whose
    rows differ from its declared count before the next one, and the Preview
    reads to EOF before encoding. So the reader proves each row's file from
    the declared counts. A file that declares none leaves the annotation out.
  - Each held append file's page (`paimon.page`, files/item) holds "Rows of
    this data file" and offers "Preview data". The request names the
    manifest entry (`{ "entry": n }`); Required verification still covers
    the whole recipe, then the scan reads that file alone. Its rows state the
    file as their scope.
  - Primary-key merges stay whole-table (D16): no annotation, no file rows,
    and a file request refuses.
  - The facts are built in the Preview's original P before the source runs,
    with each value at the largest entry, so the encoding W quoted before the
    source covers them. The worst-case witness counts them within 512 MiB.
  - Checks: the Paimon plugin in both feature modes, the Worker's Paimon and
    all-plugin selections, strict Clippy, the spawned confined Query gate
    (now reading each file's rows) on a branch-built Worker, Bun and the
    Browser Mock recording.
- 2026-10-29: S6e merged as #883, which completes S6 and every stage of
  this plan.
  - Still owed: the owner's native click-through of the footer pages (S5),
    the metadata tables (S6a–S6c), and the Hudi slice and Paimon file
    Previews (S6d2, S6e). `docs/LOCAL_ACCEPTANCE.md` lists each walk.
  - Still owed: a run of the Hudi MOR rows gate, which needs the hudi-rs
    archive. MOR's tables, column hints and slice refusal have unit coverage
    only.
  - Narrowed from D16, each for a later decision:
    - MOR slice rows, which wait for MOR slice pages (D8 drew the slice tree
      over COW only);
    - a whole-table file annotation for Hudi, since the engine's plan keeps no
      row's member;
    - Delta's file scope and every partition scope, which D16 left for their
      own stage.
- 2026-10-29: the owner asked to keep optimizing ("继续优化吧"). Three
  read-only audits, one per format, compared every page and capability with
  Parquet on `main` at `9e6bee75`.
  - The [S7 plan](#s7-plan-second-alignment-pass) proposes D19–D28 and stages
    S7a–S7g, awaiting the owner's decisions.
  - Its first finding cuts across all three formats: `overview.warnings` is
    never drawn, so no table plugin says why its rows are refused.
  - The costs note's partition-column sentence was stale and is corrected:
    neither `files` table gained partition columns.
- 2026-10-29: the owner accepted D19–D28 as recommended. S7a starts.
- 2026-10-29: S7a implemented: Open caveats, source titles and stale text.
  - Delta, Paimon and Hudi state their Open's caveats as Parquet does: one
    `warnings` block scoped "Open Attempt" in the Properties Tool, built by
    the SDK's new `open_caveats`. Each caveat is one plain sentence. Why
    Preview and Query are unavailable comes first, when they are. Then comes
    the Version, Snapshot or instant the Session stays at, and for Hudi what
    each read still checks.
  - The reasons are specific and plain:
    - Delta gives each of its leaf's eleven refusals its own sentence. The
      row reader's internal profile reason stays out. Each sentence fits a
      refused read's failure subject (ASCII, at most 96 bytes), which a test
      checks.
    - Paimon names its refusal's subject, or Preview's own column reason
      when Query still reads the table.
    - Hudi keeps its capture's reason sentences.
  - A refused table's Rows card states the same reason under "Preview and
    Query", or "Preview" when only Preview's columns refuse. Hudi gains that
    card. Its two coverage cards stated the same reasons and are gone.
  - Each Document is titled by its table directory's name, through the SDK's
    `source_title`, which keeps a valid label.
  - Stale text is gone:
    - Delta no longer calls child-file detail unavailable;
    - Paimon's Snapshot page says its logical rows are not counted and
      Preview reads them;
    - Hudi's timeline pages drop the Snapshot and payload-interpretation
      rows that said slices and payloads were not admitted.
  - Funding:
    - Delta's and Paimon's caveats and titles are built within their
      existing 8 MiB Document allowance, and Delta's row install no longer
      prices a warning push.
    - Hudi builds its caveats block once, in the Open's first page. Its
      landing quote now names the title and the Rows card instead of a
      cloned caveat. A test measures the pass with the widest title and the
      card within it.
- 2026-10-29: S7a merged as #896. The owner asked to run the remaining stages
  back to back ("连续做完"): one PR each, merged once its checks pass. S7b
  implemented: ways in and back (D21).
  - Delta: the Files listing gains a Footer column and each held file's page
    opens its footer first. The data file's raw statistics move from the page
    bar to a "Stats string" row, so a page keeps its four actions. The
    footer's data file page leads back through "Declared Add" to the Add's
    file page (same id, title and request).
  - Paimon: the Data files listing gains a Footer column. The footer's data
    file page offers the file's rows when its page does, then "Manifest
    entry". Its links pay ten requests each (was eight): 1,194 per page.
  - Hudi: the Slices catalog offers every slice's rows and footer, priced in
    the COW evidence quote. Each landing bar opens its file group's page, else
    the Groups window that lists it. A footer's data file page offers the
    slice's rows, then "File slice": its page when the Open made one (the
    Session keeps `cow_pages`), else the Slices window. A MOR member's leads
    to the associations window. Ten requests per link, as Paimon's.
  - The Browser Mock recorder now follows the first two rows of each linking
    table column. Row order let a second link column crowd out the second
    row's page.
- 2026-10-29: S7b merged as #897. S7c1 implemented: the footer leaf's kinds
  and marks (D22).
  - The leaf's page kinds follow Parquet's sentence case ("Row groups", "Row
    group", "Column chunk"). Titles, crumbs and card titles keep the capitals
    Parquet's own pages use.
  - The Column Chunks table's codec cells, and a Column chunk page's codec
    and encodings, draw Parquet's storage marks. Each mark is one more paid
    text request: at most 32 more on a page (a Row Group's window of Column
    Chunks; a Column chunk page adds at most 17), within the leaf's 512 (the
    worst measured page took 346).
  - Delta, Paimon and Hudi were re-recorded. Iceberg also uses the leaf, but
    its recording holds no footer pages (the JSON metadata fixture), so it
    needed none; its Worker tests cover the change.
- 2026-10-29: S7c1 merged as #898. S7c2 implemented: per-format names,
  trails and marks (D22).
  - A title names its page's subject, with its ordinal only as fallback: a
    name that is empty, holds a control character or passes the label
    bound. A suffixed title ("… declared values", "… · fileName") falls
    back to the ordinal when the name leaves the suffix no room.
  - Delta: file and tombstone pages by the file's name, transactions by
    their application ID, domains by their name. Their listings, Outline
    rows, value pages' trails and the footer's "Declared Add" link use the
    same titles. Page ids stay.
  - Paimon: data files, manifests, manifest lists, index manifests and
    captured members by their file names, schemas by id, fields by name.
    Outline rows read as those titles. A manifest list and its records read
    as "Manifest list" and "Manifest list record" with the manifest mark.
    Projected cards draw their page's level mark instead of the `folder`
    placeholder. Deletion-vector offsets and lengths are bytes.
    - A Data file page's descriptor also comes from its path alone
      (`file_page`), as S6e's row annotation and S7b's footer link need it.
      A test holds it equal to the inspection's. `FILE_PAGE_BYTES` still
      bounds it at the longest title.
  - Hudi: after the Outline nests, every listed page's crumbs trail the rows
    above it and end with its own title. The pass is priced in the nesting
    quote (`TRAIL_WORKING_QUOTE`), which the nesting test measures. Window
    titles and paging stay for S7e.
- 2026-10-29: S7c2 merged as #899. S7d implemented: column hints and landing
  Properties (D23, D24).
  - Each table's landing Rows block names the columns its Preview reads, as
    Parquet's names its file's: Delta's top-level fields, Paimon's bound
    columns and Hudi's stated `data` columns. Kinds follow Parquet's: number,
    boolean, else text. Host tests check each hint against the columns the
    read returns. A file's or slice's Rows block states none, as a Parquet
    Row Group's does; Hudi's slice pages would otherwise repeat the hint in
    up to 32 inline pages.
  - The SDK's `columns_hint` gives no hint when a name could not be a label
    or repeats, rather than a misstated one. Delta prices the hint in its
    row install, and Hudi in its Query-hints quote, which a test measures
    at the widest declaration.
  - The generic first Query draft lists the top-level `query_columns` an
    Open states, as Parquet's lists its file's. CSV, ORC, Avro and Iceberg
    use it too, so their drafts now list columns as well.
  - Paimon's landing states its declared table in the Properties Tool: table
    kind, primary keys and merge engine (primary-key tables), partition
    keys, bucket, file format and deletion vectors. Values are declared
    only; an undeclared option says so.
  - Hudi's landing states its declared record key, partition, precombine and
    base-file-format properties, and its Revision as a revision value.
    Hudi's Open quote counts eight declared values; its test measures them
    at the text bound.
- 2026-10-29: S7d merged as #901. S7e implemented: Hudi's readable evidence
  (D25).
  - Each captured window reads once as its bytes. A JSON instant member's
    windows also read as JSON Code, and the properties member's as text. A
    window that holds another control character, or bytes that are not
    UTF-8, reads only as its bytes. The hex Code beside each Bytes view is
    gone.
  - A timeline listing's names read once, in their cells; a name a cell
    cannot show still reads as its hex.
  - Every window page's Previous and Next windows move from a "Browse
    windows" card to its subject bar: property and raw windows, timeline
    windows, instant windows and the COW and MOR catalogs.
  - An instant window's Bytes view marks the tokens the evidence pages read
    from it. The COW pass marks each selected base file's partition path,
    file ID and path (numbered as the landing bars number groups), the MOR
    pass each associated BASE declaration, and the schema pass its
    declaration. A window keeps at most 16 marks, in byte order and apart.
    Each pass stages its marks and merges them into each window once,
    priced in its own quote (`payload_marks_quote`), which a test measures
    at the most tokens over every captured payload window.
- 2026-10-29: S7e merged as #903. S7f Delta implemented: deeper pages
  (D26).
  - Every deeper Delta page now opens with figures. The Files listing draws
    bytes per data file, as the landing does, and the Schema page its
    top-level fields per type family; History keeps its actions picture.
  - Each page's own declarations without a way on move to the Properties
    Tool: a file's or tombstone's deletion vector, Metadata's protocol and
    log selection, an action window's facts, and the change data feed's
    declarations.
  - The Actions and Change data feed pages drop their coverage card, which
    was scope prose (D3). The Actions figure "JSON commits" says "After
    checkpoint Version N" instead, the fact that card held.
  - Records stay per file: the File page's figure is that file's declared
    records. No page sums records (D2).
  - Action, CDF and action-window figures are paid through the Model, as
    the pages' other text is. A test holds every deeper retained page to
    the grammar: figures first, at most one picture, and no on-page facts
    without a way on. The page-composition test now checks the Delta
    recording too.
- 2026-10-29: S7f Delta merged as #905. S7f Paimon implemented: deeper pages
  (D26).
  - One pass in `project()` gives every deeper Paimon page the grammar. A
    page that states no figures gets its own, by what it lists or states:
    - Snapshot, schemas, manifests, index manifests and captured members:
      their counts;
    - a field: its ID and position;
    - a schema's options: their count;
    - a manifest-list record: its manifest's bytes and its added and
      deleted files;
    - a data file: its declared bytes and rows, its level and bucket.

    Windows of captured bytes and decoded text keep the figures they had.
  - The same pass moves a page's facts cards that offer no way on to the
    Properties Tool, such as the Snapshot's declarations.
  - The Data files listing draws declared bytes per data file, as Delta's
    Files listing does.
  - Pages are plain retained projections, as before. A test holds every
    deeper page to the grammar, and the page-composition test now checks
    the Paimon recording too.
- 2026-10-29: S7f Paimon merged as #907. S7f Hudi implemented: deeper pages
  (D26).
  - Each Hudi pass now opens its pages with figures, built within the pass's
    existing quote. The measured tests hold every quote. The figures, by
    page:
    - property windows: occurrences and decoded bytes;
    - raw windows: captured and window bytes;
    - timeline windows: listing entries, captured payloads and payload bytes;
    - instant windows: member and window bytes;
    - the COW recipe: base files, base-file bytes and write transitions;
    - the declared schema: type nodes and declared bytes;
    - each COW and MOR catalog window: its entries.
  - The COW recipe draws each base file's observed bytes, numbered as the
    landing's bars number groups. Its quote prices a bar per selected file,
    and a new test measures the pass over every original fixture.
  - The page-composition test now checks the Hudi recording too, so all
    three table recordings are held to Parquet's page grammar. S7f is
    complete.
- 2026-10-29: S7f Hudi merged as #908. S7g implemented: Delta's schema and
  statistics (D27).
  - The schema starts at its top-level fields: the leaf's synthetic root
    struct is neither listed nor counted. A top-level field has no parent
    row and depth 1. A window's nested field still brings its struct as
    context, and the Outline counts the declared nodes.
  - `query_columns` and the landing Rows hint now share one source: the
    table's top-level fields. That is what the SDK's top-level rule names
    for a flat schema. The admitted row profile is flat, so the stated
    columns are unchanged; a nested node is no longer stated as a column.
    The Open has no Arrow schema at install, so it reads the schema's
    top-level nodes.
  - A File page lists the Add's declared column statistics, one row per
    top-level column: declared minimum, maximum and null count, keyed by
    physical name under column mapping. They are never summed (D2). The
    file's partition values left the page for its declared-values page,
    which its "Partition values" figure now opens; this keeps one deep
    listing per page.
  - A test reads statistics the leaf itself parsed from an Add. The
    recording's Adds declare none, so its File page draws no table.
- 2026-10-29: S7g merged as #909, which completes S7 and every stage of
  this plan.
  - Still owed: the owner's native click-through of S7's pages.
    `docs/LOCAL_ACCEPTANCE.md` lists each walk.
  - Still owed: runs of the Hudi COW and MOR spawned gates, which need the
    hudi-rs archive. Hudi's other spawned gates, unit, Host and Browser Mock
    checks cover S7's Hudi changes.
  - D28's deferred items each wait for their own owner decision.
