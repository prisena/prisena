# ADR-0160: Read a page's detail when it opens

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** the detail read no longer keeps "at most 64 stored bytes". It returns the first 16 KiB window of the Page's bytes as stored and, for a compressed Page, decompressed, with the Page header's fields; the page previews them, and its Bytes page, which follows the page, reads further windows as the reader browses them. The rest of this decision stands. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0179](0179-read-a-pages-rows-while-the-preview-tool-is-shown.md) on 2026-10-13:** the rejected alternative "Reading the Page's rows into the Preview Tool on open too" is taken up in part. While the reader sees the Preview Tool it reads its page's rows, on its own for a local source and on its Read for a remote one; showing a page still reveals no Tool. The rest of this decision stands. The body below is preserved verbatim.

- **Status:** Accepted on 2026-09-30 by the repository owner, who asked for
  the Introspect button to go and for its read to run when a Page opens
  ("Introspect这个按钮可以去掉了，打开Page的时候就触发"), with what it
  shows on the Page's own page. Execution is staged in two pull requests; each
  lands its part with its checks and documentation, and the documents
  describe what is implemented at each step.
- **Date:** 2026-09-30
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0045: "The exact click is the only initial admission point for its
    bounded Page Detail request", and the rule that selecting, restoring,
    rendering, previewing or exposing the Page starts no Page Detail I/O.
    Introspect stops being a command.
  - ADR-0044: "Selecting or rendering Page Overview performs no Page Detail
    I/O", and the explicit Introspect action as the load admission point.
  - ADR-0043: "Selecting a physical Page does not start Page Detail I/O."
  - ADR-0075: "Detail-backed cards render only after explicit Introspect
    admission."
  - ADR-0158: the Parquet adapter's Introspect page, and the Page detail
    pointer a physical Page's page keeps.
- **Unchanged:**
  - ADR-0041's bounded Page Detail read and its evidence: at most 64 stored
    bytes and 100 decoded positions, and an 8 MiB payload bound.
  - The operation classes. `parquet.page-introspect` stays a cancellable
    live-read Job with source authority and the live-read budget, refused
    while the Session's own Query runs (ADR-0142). A retained projection
    still reads no source (ADR-0050, ADR-0051).
  - Remote structure navigation performs no network I/O (`SECURITY.md`).
  - ADR-0043 and ADR-0045's Physical entries Tool, and ADR-0158's Properties
    Tool.

## Context

ADR-0041 added Page Detail: the decoded header, storage, encoded streams and
level/value positions of one physical Page, read from the source in a bounded
live read. ADR-0042 read it as soon as a Page was addressed. ADR-0043 reversed
that for cost, and ADR-0044 and ADR-0045 made **Introspect** the one explicit
click that reads it. Stage P5b-2 of the simplification then gave Page Detail
its own deferred page: `page-detail:<k>:<c>:<p>`, titled "Page #N detail",
reached from the Page's Introspect action or its "Page detail" link.

ADR-0158 moved each page's own facts into the Properties Tool. A physical
Page's page was left with its Location, a pointer to the Page detail page and
a pointer to its rows. On 2026-09-30 the owner, reviewing that page, asked for
the Introspect button to go, for its read to run when a Page opens, and for
what it shows to be on the Page's own page.

Two facts shape how:

- **A Page's retained facts cost nothing.** The Page page is a retained
  projection: it reads the inventory captured at Open, and it can always be
  drawn, whether the source has changed, the Session's Query is running or a
  remote credential is locked.
- **Page Detail reads the source.** It re-reads the Page header, reads the
  compressed payload (at most 8 MiB) and decodes at most 100 positions. It
  needs source authority and, on a remote Session, a credential and network
  requests. The retained projection has neither.

## Decision

1. **A page may name its detail read.**
   - A projected page may name one operation as its detail read
     (`DocumentPage.detail`). It is a live read that returns the same page
     whole, completed with what only the source holds.
   - A deferred page names none. Neither does the page a detail read
     returns, so a page is completed at most once per projection.
2. **When the Workbench reads it.** Once a File Tab shows a projected page
   that names a detail read:
   - **Local source:** the Workbench runs it on its own.
   - **Remote source:** it runs on the page's Read. Structure navigation
     there performs no network I/O.
   - **A detail read that is a retained projection** runs on its own on any
     source.
   - **While the Session's own Query runs,** it is refused before any native
     call, as every live read is, and runs when the page is next shown.
   - **A failed detail read** waits for its Retry. It is never retried
     unasked.
   - **A page the reader left before its projection landed** reads nothing
     until it is shown again.
3. **How it is drawn.**
   - The projection stays drawn, and its facts stay in the Properties Tool,
     while the detail read runs and if it fails.
   - One card on the page states what the read has not brought yet: that it
     is reading, that it failed (with Retry), that it waits for the Query,
     or, on a remote source, that it runs on Read.
   - The page it returns replaces the projection.
   - A Tool the completed page offers, such as Physical entries, is offered
     and not revealed. Showing a page is no reader's intent to switch Tools,
     so the Tool the reader had open, such as Properties, stays.
4. **Parquet.**
   - A physical Page's retained projection names `parquet.page-introspect`
     as its detail read.
   - That read returns the Page's page whole:
     - the Page Detail's evidence on the page: the on-disk payload, the value
       provenance and the payload layout;
     - its decoded entries in the Physical entries Tool;
     - its facts merged into the Page's properties, each stated once.
   - The separate Page detail page, its "Page detail" link, its "Detail"
     crumb and the Introspect action are removed.

## Consequences

- **The two steps.**
  - **Step 1** lands the `detail` field in the wire contract, the Workbench's
    read rule, the detail card and this record. No adapter names a detail
    read yet.
  - **Step 2** changes the Parquet adapter and re-records the Browser Mock.
- **Cost.**
  - Opening a physical Page of a local file now costs one bounded live-read
    Job. It takes one of the Worker's live-read slots, which Preview shares
    (two by default).
  - Opening Pages quickly queues Jobs within the Worker's queue bound. Stale
    replies are fenced by their request, and a Page the reader has already
    left is not read.
- **Availability.** A Page's page is never blank for want of the source: its
  retained facts stay drawn whatever the detail read does.
- **Earlier records.** ADR-0043, ADR-0044, ADR-0045, ADR-0075 and ADR-0158
  gain status prefaces that link here. Their bodies stay verbatim.
- **Where it is documented.** `docs/PLUGINS.md` owns the contract and the
  read rule. `docs/agents/inspection-contracts.md`, `CONTEXT.md` and
  `CHANGELOG.md` follow it.

## Rejected alternatives

- **Making the Page page's own load the live read.** This was ADR-0042's
  shape. A Page's page would be blank whenever the live read cannot run:
  when the source has changed, a Query is running or a remote credential is
  locked. Yet its retained facts are free.
- **Reading remote Pages on their own too.** Navigation on a remote Session
  would start network requests and need a credential, against the documented
  boundary. It stays a revisit condition.
- **Keeping the Page detail page and opening it on its own.** One subject
  would have two routes, and the "Detail" crumb names no structural level:
  the argument ADR-0045 made against an Introspect route.
- **Reading the Page's rows into the Preview Tool on open too.** Every Page
  visit would replace what the Preview Tool shows. Its read stays explicit.

## Revisit conditions

- Measured latency or Worker contention when opening Pages with large
  payloads.
- Remote Sessions need Page Detail without a click.
- A format needs a detail read whose tables page: the detail read returns one
  fixed page.
