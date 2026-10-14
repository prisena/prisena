# PROTOTYPE — Query work surface (#651)

> **Throwaway. Browser Mock only.** This directory, together with
> `query-work-surface-prototype.html`, `tsconfig.prototypes.json` and the two
> `prototype:`/`typecheck:prototypes` scripts in `package.json`, exists to
> answer one question from
> [#651](https://github.com/prisena/prisena/issues/651) (map
> [#649](https://github.com/prisena/prisena/issues/649)). It is not product
> code and it verifies no native behaviour. Once the owner has chosen, it is
> captured on a branch out of `main` and removed. `main` keeps only the
> written choice.

**Status: chosen on 2026-10-14.** The owner chose layout E, "Every Run its own
page", with the answers recorded under
[Owner's input so far](#owners-input-so-far) and the agent's presentation
defaults listed under
[Rules this prototype does not decide](#rules-this-prototype-does-not-decide).
This branch is the record of that choice; layouts A–D stay for comparison.

## The question

The question is how the SQL editor and its Runs' Results, Plan and Profile
should be laid out for someone who edits and re-runs one query many times.
Within that:

- **While editing and running.** What context from the last Run stays visible
  while the SQL is edited, and what stays readable while a new Run executes?
- **Outcomes.** Where does each outcome land, and what is its primary action:
  succeeded, queued, running, failed, canceled, metrics off?
- **Equal evidence.** How discoverable are Results, Plan and Profile, how much
  room does each get, and what does switching between them cost? The three
  are equally important.
- **The metrics toggle.** Where does the switch for collecting metrics go? It
  must be visible, default to on, and leave the SQL its room.
- **Everyday behaviour.** Resizing, the minimum window, light and dark modes,
  running from the keyboard, focus, long SQL and wide tables.

Layouts A–D answer the question as #649's charting first put it: the editor
and the current Run's evidence share one surface. Layout E follows the
owner's later direction (see [Owner's input so far](#owners-input-so-far)):
every Run is its own page.

## Open it

When a development server already runs on port 1420 (for example the owner's
`bun run dev:browser`), open:

<http://localhost:1420/query-work-surface-prototype.html?variant=E&scenario=succeeded>

Otherwise `bun run prototype:query-work-surface` starts Vite and opens the
prototype at layout A. The server uses `strictPort`, so this command fails
while another server holds port 1420; in that case, open the URL above.

The page needs the development server because it reads the Browser Mock
recordings under `test-data/mock/`. Moving around:

- `?variant=A|B|C|D|E` picks the layout and `?scenario=` picks the state.
- Alt+← and Alt+→ cycle through the layouts.
- The review panel in the bottom-right corner holds every other control. It
  collapses to a token that shows the layout and the state.

## The layouts

Every layout wraps the same SQL editor in the real application shell: the
title bar, the Activity Bar, the side bars, the editor Tabs, the breadcrumbs
and the Status Bar. All of them share the same simulated Session, so they
differ only in how they lay out the same states. In every layout the title
bar's Back and Forward arrows, ⌃- and ⌃⇧-, and the mouse's side buttons
retrace the Tabs shown; the controls and their input rules are the
application's own.

| | Stance | Metrics toggle | While a Run executes | Switching evidence |
| --- | --- | --- | --- | --- |
| **A — Tabs under the editor** | Results, Plan and Profile are equal Tabs under the editor, one at a time. The chosen Tab is kept across Runs. | A "Collect metrics" checkbox beside Run in the page header. | The last Run's evidence stays readable, dimmed under a caption. The run line shows the progress and Cancel. | One click or ⌘1, ⌘2, ⌘3. Only one is visible at a time. |
| **B — Results beside Plan and Profile** | All three are open at once: Results on the left, Plan above Profile on the right. Each pane can take the whole area. Sashes resize them. Below 640 px of width the three stack in one column. | A Metrics On/Off segmented control beside Run. | The same dimmed last Run. | None needed; ⌘1, ⌘2, ⌘3 maximize a pane or restore the split. |
| **C — Evidence in the Panel** | The editor keeps the whole page. Results, Plan and Profile are Tools in the bottom Panel, where they can be dragged, docked and hidden like any other Tool. A finished Run brings Results forward unless the Panel already shows one of the three. | A "Metrics on" toggle button next to Run. | The Tools keep the last Run, dimmed under a caption. | Panel Tabs, or the "Results · Plan · Profile" links on the run line. |
| **D — Run log under the editor** | Every Run is a line, newest first. One line is open at a time and fills the rest of the page with its own Results, Plan and Profile Tabs. Each line has Use SQL and Open in Tab. | A "Metrics: On" item on a status line under the editor, beside the key hints. | The new Run gets its own line at once, while the previous Run's line stays open and readable. | Tabs inside the open line; another line opens with one click. |
| **E — Every Run its own page** | Every Run is its own page, an immutable Run Tab. Each ⌘↩ opens a new Run Tab after the File Tab, in the editor's own Pane, and jumps to it at once. Run Tabs stack up, one per Run. | A's "Collect metrics" checkbox. | The new Run's page shows Queued or Running with its own Cancel, then fills in when the Run ends. Edit SQL on every Run page, the File Tab and ⌃- lead back to the editor. | Run Tabs switch between Runs. Inside a page, Results, Plan and Profile are A's Tabs, one at a time. The chosen view carries to the next Run's page. |

Layouts A–D share these behaviours:

- **Keyboard.** ⌘↩ runs from anywhere, including inside the editor, without
  inserting a line. ⌘. cancels. Focus stays where it was.
- **Edited SQL.** When the editor's SQL differs from the shown Run's frozen
  SQL, an "SQL changed since Run N" chip appears. It opens the SQL that Run
  actually ran, with "Use this SQL" to put it back in the editor.
- **History.** A "Runs (n)" menu (in D, the log itself) shows every Run of
  the Session and opens any successful one as its own Run Tab. That Run Tab
  holds the frozen Run Input and the same Results, Plan and Profile (in C,
  the Panel's Tools follow it while it is active).
- **Metrics off.** A Run executed with the toggle off still has Results and
  every plan phase. Profile says the Run collected no metrics and offers
  "Run again with metrics".
- **A failed Run.** It shows the failure, Edit SQL, and, when there is one,
  "Show Run K's Results" to return to the last success.

E keeps the same chip, metrics-off and failure behaviours, with these
differences:

- **The Run Tabs are the layout.** There is no "shown Run". The editor's run
  line shows the newest Run, with Cancel while it runs and "Go to Run N". The
  chip compares the editor with the newest Run, and "Show Run K's Results"
  opens Run K's page.
- **The way back to the editor.** Every Run page carries Edit SQL beside its
  heading, which puts the cursor in the editor; a failed Run's page uses it
  for the failure too. The File Tab, Back (⌃-), and "Use this SQL" when a
  page's SQL differs from the editor's, also lead back.
- **Keyboard.** ⌘↩ runs from the editor's page. On a Run page it does nothing,
  because the Run button is on the editor's page. ⌘. cancels, and ⌘1, ⌘2, ⌘3
  pick Results, Plan or Profile.
- **Pages fold their SQL.** A Run page folds its frozen SQL to one line. Show
  SQL unfolds it.
- **The Runs menu goes to pages.** Picking a Run opens its page, and reopens
  it if its Tab was closed.
- **Tab icons show state.** A Run Tab shows the Run mark once its Run
  succeeded, and its state light while it waits or runs, or after it failed or
  was canceled. Its hover text holds the Run's whole SQL. A full strip scrolls
  the active Tab into view.
- **A short page.** When a page is shorter than 240 px, as at the minimum
  window, the Run page's heading and folded SQL give way. Edit SQL (and Cancel
  while the Run waits or runs) moves up beside the evidence Tabs; when the
  page is also narrower than 420 px, the Tabs drop their counts. A page
  without evidence Tabs (waiting, failed, canceled) scrolls, so its own
  actions stay reachable.
- **A narrow editor page.** Below 420 px of width, the run line drops the
  Run's name and duration, which "Go to Run N" already carries, so it keeps
  one row; the "SQL changed" chip moves to its end.

E has no options left in the review panel: every question it stood for has
an answer (see [Owner's input so far](#owners-input-so-far)).

## States and review controls

The **State** selector loads one of these presets. Picking one again resets
it. Presets that stop in the queue or mid-run hold there until you press
**Advance ▸** (or cancel). In E, a preset opens a page for each of its Runs
and lands where the last ⌘↩ left the reader: on the newest Run's page, or back
in the editor if the SQL changed since. Back retraces that.

| State | What it shows |
| --- | --- |
| No Run yet | A Session whose Query has not run |
| Succeeded | Run 1 succeeded with metrics (recorded evidence) |
| SQL edited after the Run | The editor's SQL now differs from Run 1's frozen SQL |
| Queued | Run 2 waits for Worker capacity |
| Running | Run 2 executes; try Cancel |
| Failed | Run 2 could not be planned (sample failure) |
| Canceled | Run 2 was canceled; Run 1 stays shown |
| Metrics off | Run 2 ran with collection turned off |
| Long SQL | A 41-line statement (sample rows) |
| Wide result | 13 columns, 200 rows (sample rows) |
| Several Runs | Five Runs in this Session, one of each outcome |

**Next Run** sets how the next live Run (⌘↩ or Run) behaves:

- it succeeds or fails;
- it waits 2.2 s in the queue first;
- it runs for 15 s (long enough to try ⌘.).

A normal live Run takes 1.84 s, the recorded duration. A SQL containing
`fare_amout` always fails, after 360 ms, as a planning failure would.

**Compare** has two switches:

- **Every success also opens a Run Tab.** A–D only. This is today's
  application behaviour, so its cost can be compared directly.
- **Show marks on rules other tickets decide.** This hides or shows the
  dashed `#652`–`#655` marks.

**Reset this layout's Tools** restores the layout's dock.

## What is real and what is sample

- **Recorded, real engine output.** Results, Plan and Profile come from one
  recorded Browser Mock Run of the canonical fixture
  `test-data/prisena-demo.parquet` (`job-37`, DataFusion 55.1.0, 432 metrics,
  4 plan phases). Every successful Run replays that recording, whatever its
  SQL says. The editor's SQL is the recorded statement, so the evidence
  matches it.
- **Sample data.** The wide and the long statements show sample rows instead,
  labelled "Sample rows · DuckDB" in the footer. They were computed offline
  by DuckDB v1.5.0 from the same fixture, and `sampleResults.json` records
  the provenance.
- **Written for the prototype.** The failure text imitates a DataFusion
  schema error and is labelled "Sample failure".
- **Production components.** The Plan Map and Raw views, the Metric Profile,
  the Results grid (virtualized), the failure alert and the Properties
  context are the application's own. Their Browser Mock badges stay on.
- **Metrics off.** The prototype removes the executed physical plan and its
  warnings from the recording. What a Run without collection really keeps
  is #653's question.

No Worker is called and nothing is persisted. Reloading the page restores the
URL's preset.

## Rules this prototype does not decide

Dashed marks, in the review panel's own colours, flag every placeholder that
belongs to another ticket. The **Compare** switch hides them. The marks do
not count as decisions:

- **#652 (Run lifecycle)**
  - The finished Run, success or failure, becomes the shown Run (A–D).
  - A cancel leaves the previous shown Run in place (A–D).
  - The page keeps the shown Run while a new one waits or executes (A–D).
  - In C, the Panel Tools follow whichever Tab holds the shown Run.
  - In E, a Run's page from submission, before the Run has evidence, and a
    failed or canceled Run keeping its own page. The owner's answer that every
    accepted Run gets a page is input for #652, not its answer.
  - How many Runs stay, and for how long.
  - What a separately opened Run Tab holds.
- **#653 (metrics semantics)** — what a Run without collection keeps, and
  what a canceled Run may keep.
- **#654 (metrics storage)** — today's per-node capture limit (at most 64
  metric items per operator), which produces the capture warnings.
- **#655 (deep metrics browsing)** — reading and searching deep metric
  sequences.

The prototype also decides some presentation defaults, all easy to change:

1. A, B, D and E start with the bottom Panel closed, because their evidence
   is on the page and the Panel would only hold Preview. The title bar
   reopens it. C starts with the Panel open at 390 px, because its evidence
   is the Panel.
2. C borrows three existing dock slots for its Tools (the Run Result,
   Physical Entries and Selected bytes slots). Only this page renames them,
   to Results, Plan and Profile, in memory; `src/i18n/en.ts` is untouched.
3. In E:
   - the evidence view a reader picks carries to the next Run's page;
   - a Run page folds its SQL to one line;
   - ⌘↩ does nothing on a Run page;
   - closing the Run Tab being shown returns to the File Tab;
   - a preset Session lands as described under States;
   - the short and narrow rules above: the 240 px and 420 px thresholds,
     where the actions move, the dropped counts, the scrolling pages without
     evidence Tabs, the narrow run line, and the editor's SQL keeping 48 px
     instead of 58 px on a short page.

## Owner's input so far

Recorded as the owner gave it in the #651 session on 2026-10-13. It is
separate from the agent's observations below.

- After A–D, the owner proposed opening each Run's result as its own new
  page.
- The reasons, from the agent's offered choices:
  - (1) every one-surface layout is cramped;
  - (2) each Run should be its own immutable thing, not "the shown Run"
    replaced in place by the next.
- Placement, in the first round, from the agent's three options: a Run Tab
  opens in the Pane beside the editor. The editor stays left (or on top) and
  the Run page opens to the right (or below). Later Runs open in that same
  Pane. When two Panes do not fit, the page falls back to the editor's Pane as
  today. The second round replaced this (below).
- The owner asked to prototype it before deciding. Layout E is that
  prototype.
- After trying E, the owner answered these:
  - every accepted Run gets a page from submission (input for #652, not its
    answer);
  - Run Tabs stack up, one per Run, with no replacement;
  - the metrics toggle is a checkbox beside Run;
  - nothing from A–D is kept.
- On where a new page opens, the owner answered that every Run's Tab is
  created directly and jumped to (translated from Chinese). Asked which
  reading was meant, the owner confirmed: there is no side Pane. Each ⌘↩
  creates the Run's Tab in the editor's own Pane at submission and jumps to
  it. The editor is reached again through the File Tab or Back (⌃-).
- In the third round, on 2026-10-14, the owner chose, from the agent's
  options:
  - every Run page also carries Edit SQL, beside its heading;
  - the editor's page keeps its one run line: the newest Run's state, Cancel
    while it runs, "Go to Run N", the "SQL changed" chip and the Runs menu;
  - a Run page shows Results, Plan and Profile one at a time, as Tabs, with
    ⌘1, ⌘2, ⌘3, and the chosen view carries to the next Run's page;
  - at the minimum window the Run page's heading and folded SQL give way to
    the evidence; the Run's name and state stay on its Tab, and its SQL in the
    Tab's hover text. The option said this left "about 3 rows" of Results;
    see the correction under Observations.
- After the correction, the owner kept the minimum-window behaviour as built:
  the Results show their column header and no whole row, the footer's
  coverage line stays, and the page does not scroll.
- The owner then accepted E, with all of these answers and the agent's
  presentation defaults, as the choice that closes #651.

This changes the starting point #649 recorded: the SQL editor and the current
Run's Results, Plan and Profile stay on one work surface (translated from the
map's Chinese). The map is amended only in the owner's own words.

## Observations so far

These come from an agent's walk through the prototype, at 1440×900 unless a
size is given. They are inputs for the owner, not decisions.

- **The side bars squeeze every layout.** At 980×680, Explorer and Properties
  keep their widths, so the editor area is about 280 px wide.
- **B is cramped beside the side bars.** With both side bars open, each of
  B's panes is about 350 px wide. Profile's metric list then has about
  70–140 px of height, depending on the marks, so in practice Profile is read
  maximized.
- **C has the least room in narrow windows.** At 980×680 the 390 px Panel
  leaves the editor about 58 px of height. Where a narrow window hides Tool
  regions, C's evidence disappears with them, while the other layouts keep
  theirs on the page.
- **D shows Run state best but deepest.** It is the only one-surface layout
  that shows every Run's state and duration without opening a menu. A Run's
  evidence, however, sits one level deeper (a line, then a Tab), and the open
  line needs about 280 px of height.
- **E gives each Run the whole editor area.** With both side bars open, a Run
  page is 738 px wide and its Results grid about 714 × 636 px, so three of the
  recorded result's seven columns show whole. The SQL is one Tab away instead
  of beside the evidence.
- **E's Tab strip fills.** Inactive Tabs are 120 px wide and the active one
  up to 320 px. The File Tab and five Run Tabs need 885 px of a 730 px strip,
  so the strip scrolls.
- **While a Run executes, E shows its page.** The page shows Queued or
  Running with its own Cancel, and the editor's SQL waits unchanged one Tab
  away. Today, a loading page covers the Query page instead.
- **Nothing fits at the minimum window.** At 400×270 (ADR-0174) the side bars
  hide, and the editor area is 342 × 201 px, of which a page gets 147 px:
  - A, B and D give the editor 58 px and leave no height for the evidence
    under it.
  - Before the third round, E's Run page spent 98 px on its heading, folded
    SQL and evidence Tabs, which left the Results grid 6 px.
  - With the heading and the folded SQL given way, the evidence gets 92 px:
    the Results grid 66 px and its footer 24 px. The grid's column header
    alone is 44 px (fixed: hiding its type tags does not shrink it) and a row
    is 32 px, so no whole row shows, against the "about 3 rows" the option
    promised. Hiding the footer as well would show one whole row; three rows
    need about 164 px of evidence.
  - E's editor page keeps the heading, 48 px of SQL and its one-row run line.
    With the "SQL changed" chip, the chip wraps to a second row that the
    minimum window cuts off.
- **Capture warnings crowd small panes.** Today's per-operator capture limit
  (#654) produces warnings on six to eight operators, depending on the plan
  phase. The application's warnings band took a third of a small pane, so
  the prototype folds it into one line.

## Open questions

None for this prototype. Every question it raised has the owner's answer
(see above). What it surfaced beyond the layout, such as Run Tabs piling up,
the new keyboard shortcuts and the editor page at the minimum window, goes to
new tickets on map #649, and the rules marked #652–#655 stay with those
tickets.

## After the choice

The chosen layout and its rules go into the spec and the owning documents
(`docs/agents/inspection-contracts.md`, `docs/PRODUCT_MAP.md`, `CHANGELOG.md`);
layout choices get no ADR. The prototype is committed to a throwaway branch out
of `main`, the branch is linked from #651, and these files are removed from the
working tree.
