# ADR-0179: Read a page's rows while the Preview Tool is shown

- **Status:** Accepted on 2026-10-13 by the repository owner, who asked for
  the Preview Tool's read button to go and for its read to start as soon as
  the Tool shows a page, through its loading state to the rows
  ("只要打开这个页面就进入数据加载，进入加载页面，然后就开始显示数据，不需要再多按一次了").
- **Date:** 2026-10-13
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0160's rejected alternative "Reading the Page's rows into the
    Preview Tool on open too … Its read stays explicit": the Tool reads them
    while the reader sees it. Showing a page still reveals no Tool and reads
    nothing for a Tool the reader does not see.
  - ADR-0040: "Dismissing it clears only that Preview." The Tool offers no
    dismissal; a shown Tool reads its page's rows, and its region's own
    controls hide it.
  - ADR-0123: "Moving, returning or closing an Editor Window starts no source
    Open or Live Read", for the Preview Tool of the window a Tab lands in,
    which reads the Tab's page's rows as a Tool shown anywhere does. The move
    itself still reads nothing.
- **Unchanged:**
  - ADR-0040's one page-local replacement slot per File Tab, its request
    fences, and the rule that starting a Preview read reveals the Tool.
  - The operation class. A Preview read stays a bounded live-read Job of at
    most 50 rows a window, with source authority and the live-read budget,
    refused while the Session's own Query runs (ADR-0142).
  - Remote structure navigation performs no network I/O (`SECURITY.md`,
    ADR-0160).
  - ADR-0160's detail read.

## Context

The Preview Tool shows one window of rows for the page its File Tab shows:
the rows of the page's `preview` block (a page holds at most one), or of a
`rows` link the reader followed from it. Until now a page whose rows the Tool
had not read showed a **Read** action naming the rows, and the Tool read
only on that action, the subject bar's **Preview data**, a `rows` link or
paging. When ADR-0160 made a Page's detail read run as the Page opens, it
kept this read explicit, because reading on every visit would replace what
the Tool shows.

The Tool is the bottom Panel's selected Tool by default. A reader therefore
met the Read action on every page they opened and pressed it to see any
data. On 2026-10-13 the owner asked for that step to go.

Four facts shape how:

- **The window is page-local.** Leaving a page already clears its window
  (ADR-0040), so the Tool shows nothing of the previous page. Reading the
  new page's rows replaces no window the reader still sees.
- **The read is bounded.** One live-read Job reads at most 50 rows within
  the plugin's byte bound, beside the Page detail read in the Worker's two
  live-read slots.
- **Mounted is not seen.** The Panel keeps its unselected Tools mounted and
  hidden, and a Side Bar keeps collapsed Views mounted. Only the Tool Dock's
  projection says which Tools the reader sees. Every Preview read reveals
  the Tool, so a hidden Tool that read would bring itself forward.
- **A remote source's reads cost more than time.** They need a credential
  and network requests, and structure navigation there performs no network
  I/O.

## Decision

1. **When the Tool reads.** While the reader sees the Preview Tool — its
   region is open and it is the Panel's selected Tool or an expanded View of
   a Side Bar — and the File Tab holds no window of the page it shows, the
   Tool reads the first window of the page's `preview` rows:
   - **Local source:** on its own. The Tool goes straight to its loading
     state, drawn as the window's own frame draws it while it reads, then to
     the rows; it draws no Read action.
   - **Remote source:** on the Tool's Read, as before.
   - **While the Session's own Query runs** nothing is asked, so nothing is
     refused. The Tool says the read waits and reads once the Query ends, if
     the reader still sees it.
   - **A window the Query refused** before any row arrived is read again
     once the Query ends, through the read the reader chose: the page's
     block or the link.
   - **A failed window** waits for its Retry. It is never retried unasked.
     A delivered or reading window stays.
   - **A Tool the reader does not see** reads nothing; it reads when it is
     shown.
2. **Who decides.** The Workbench's Session I/O owns the rule
   (`ensurePreview`), as it owns the detail read's. The Tool only says when
   the reader sees it, from the Tool Dock's projection, and asks one task
   later, once the Workbench's leases are open.
3. **No dismissal.** The Tool's Close action is removed: a shown Tool would
   read its page's rows again at once. Hiding the Tool or leaving the page is
   how the reader stops seeing a window.
4. **Other reads stay explicit.** The subject bar's Preview data, a `rows`
   link and paging still read on the reader's action and still reveal the
   Tool.

## Consequences

- **Cost.**
  - Opening a page with rows while the Tool is shown costs one bounded
    live-read Job. A physical Page of a local file now costs two, its detail
    read and its rows, within the Worker's two live-read slots.
  - Opening a file with the Tool shown reads its first 50 rows.
  - Opening pages quickly queues Jobs within the Worker's queue bounds. A
    reply for a page the reader left is fenced by its request, and the Tool
    asks nothing for a page it no longer shows; a Job already sent still
    runs to its end.
- **Editor Windows.** A Tab moved into an Editor Window whose Preview Tool is
  shown reads its page's rows there when the Tab holds no window of them.
- **Earlier records.** ADR-0040, ADR-0123 and ADR-0160 gain status prefaces
  that link here. Their bodies stay verbatim.
- **Where it is documented.** `docs/PLUGINS.md` owns the read rule.
  `docs/agents/inspection-contracts.md`, `docs/ARCHITECTURE.md`,
  `SECURITY.md`, `CONTEXT.md`, `README.md`, `docs/PRODUCT_MAP.md` and
  `CHANGELOG.md` follow it.

## Rejected alternatives

- **Reading a page's rows on navigation, Tool seen or not.** ADR-0160's
  rejected shape: it reads for a Tool nobody sees, and each read reveals the
  Tool, switching Tools on navigation.
- **Treating a mounted Tool as seen.** Hidden Panel Tools would read in the
  background and bring themselves forward.
- **Keeping Close, with a dismissal remembered per page.** It adds Tab state
  to restate what hiding the Tool already does.
- **Reading remote sources on their own too.** Navigation there would start
  network requests and need a credential, against the documented boundary.

## Revisit conditions

- Measured Worker contention when opening Pages quickly with the Tool shown.
- Remote Sessions need Preview without a click.
- Readers need to keep one window while browsing other pages.
