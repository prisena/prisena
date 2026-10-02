# ADR-0108: Render the Evidence Tool View as an Account Grid page

> [!WARNING]
> **Partly superseded by [ADR-0156](0156-draw-inspection-documents-as-a-spec-sheet.md) on 2026-09-29:** the Evidence Tool View becomes the File Tool View. It states the target's identity line and the landing page's `file` blocks, not the active Tab's Session, routed-page blocks or Latest successful Run. Its Panel form below stays. The change lands in stages tracked by [#525](https://github.com/prisena/prisena/issues/525). The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0158](0158-state-the-routed-subjects-properties-in-a-balanced-list.md) on 2026-09-30:** the File Tool View becomes the Properties Tool View, which states the routed page's subject. Its Panel form below, groups side by side each under its own head and chips, gives way to one list balanced across columns, and a provenance every group shares is stated once. The change lands in stages tracked by [#544](https://github.com/prisena/prisena/issues/544). The body below is preserved verbatim.

- **Status:** Accepted by the repository owner through UI review on 2026-09-06
- **Amends:** ADR-0035's presentation of the Evidence active-context projection
- **Preserves:** ADR-0040's availability rule (Evidence for a File Tab, Run
  Result only for a Run Tab), ADR-0075's Account Grid grammar and its depth
  ordering, and the Evidence rules in `AGENTS.md` — Evidence must not invent
  logs, chronology, timestamps, native observations, or query Results

## Context

Evidence was the one File-Tab surface that did not speak the Account Grid
grammar. It rendered a bold file name with a floating "File" span, six facts as
bordered cells in a `repeat(auto-fit, minmax(180px, 1fr))` strip of 11px labels
over 12px values, a bare `<h3>` for the Latest successful Run, and the
projection notice as a table-footer band. Directly above it, one pane away, the
same Session's middle page stated the same kind of thing as an emblem, an
eyebrow, an `h1`, a mono address rail, tone-edged account cards each declaring
a coverage chip and a provenance chip, and a boundary account that named its
scope.

None of the facts were wrong. What was wrong is that one reader met two visual
languages for one kind of statement, stacked. The panel also restated readings
the page above owns — the file's name and the target's identity — while leaving
the one thing it alone could say (which Tab is bound to which Revision, in what
state) to a small grey span.

## Decision

**One grammar, in the Panel's form of it.** Evidence renders one ledger strip:
an identity line, an optional alert line, a row of ledger groups, and a
footnote. The vocabulary is the grammar's — `CoverageChip`, `ProvenanceChip`,
`AccountFacts`, `Tag`, the tone classes — but there is no `AccountGridPage`, no
`AccountCard` and no `AccountBoundary`. A Bottom Panel is wide and short, and a
card spends height on a frame, a four-row floor and a provenance footer. In a
Panel the frame is the Panel, so an account needs none of its own; what it
needs is to keep saying the same three things a card says. No new visual
vocabulary, no new tokens or colours, no shadow, no accent at rest.

**The subject is the active Tab, not the file, and it is one 22px line.**
Target-kind icon in the subject's tone, the `.eyebrow` kind (`File Tab` or `Run
Tab`), the Tab's title, the Source Revision on a mono rail pushed to the end,
and one state `Tag` — `Ready` in `positive`, otherwise the busy label in
`neutral`. The tone is `file` for the four file kinds and `snapshot` for the
four table kinds. The line wraps rather than clips, so a narrow dock breaks
after the name. A hairline closes it.

**No claims band.** A File Tab's headline magnitudes — rows, Row Groups, leaf
columns, bytes — belong to the middle page that owns them, and the Run's belong
inside the Run account. Restating either one pane below is the duplication this
change removes.

**Three accounts as ledger groups, side by side.** The groups sit in
`repeat(auto-fit, minmax(min(100%, 300px), 1fr))`, so a wide Panel gets three
columns, a ~620px one gets two and a side dock gets one, with no breakpoint of
its own. Each group is a 2px tone edge on its inline start — the ledger's own
group-label edge, reading `--ledger-tone` — with a 20px head and the shared
`AccountFacts` rows behind it. The head is the card header and the card footer
on one line: icon in tone, title in the ledger's column-head voice, then the
coverage chip and the provenance chip at the end, wrapping rather than
clipping. The rows are the ledger at Panel density: `padding-block: 3px` and
zero outer inset make a 22px row, and the banding stays, because banding is
what makes a ledger a ledger.

**The same three accounts, in authored order.** *Source* (Target, Target
Revision, Source access) with provenance `observedRead` for a guarded remote
read and `decoderNative` otherwise, mirroring the middle page's own Source
access card. *Session* (Session, Active Route, Current state) with provenance
`applicationContract`, because a Session, a Route and a busy token are
Prisena's own versioned contract rather than anything a source or a decoder
declared. *Latest successful Run* (Execution Run, Output rows, Output batches,
Duration) with provenance `observedRead`. Each states `complete · n` where `n`
is its row count, which is the card honesty law holding trivially.

**Absence is a reason, not prose.** With no Run the third group is its head:
the coverage chip reads `not applicable · No successful Run is captured for
this Session.`, no table follows, and no provenance is named, because a group
that renders no rows reports no reading. Because that reason is a sentence and
a chip does not wrap, the group takes the whole strip and sits last — the same
three moves the grammar makes for a `none` card.

**The notice is a footnote line.** `p.evidence-strip__note`, muted, after the
groups, carrying the projection sentence verbatim. No dashed block, no title,
no scope line: the Panel tab's own hint already says *Read-only active
context*, and this is the sentence that says what that means. `AccountBoundary`
therefore keeps the shape it had before this ADR — the `note` prop a first pass
added is removed.

**Errors announce, they do not decorate.** A Session error renders in the
grammar's own read-state announcement surface — `evidence-warnings
is-standalone` with `role="alert"` — rather than in a bespoke box, between the
identity line and the groups.

**Density comes from the container.** The view root keeps `height: 100%;
overflow: auto`, insets by `6px / 12px / 8px` with a 4px gap, and declares
`container: workspace-pane / inline-size` so the shared narrow-pane rules fire
inside a Panel. `grid-auto-rows: max-content` stays: this root is a scroll box
with a definite height, and its auto rows were sized to that height rather than
to the content. The strip fits the default Panel without scrolling; a shorter
Panel scrolls; a maximised Panel (ADR-0046) shows the strip at the top and
empty surface below, which is honest — there is no more evidence.

Evidence stays a read-only projection throughout. Every reading comes from
`session.tab`, `session.route`, `session.ui`,
`session.data.overview.sourceAccess`, and `session.latestRun` or
`projectActiveRunContext`; every value is a typed `EvidenceRow`. The view adds
no state, effect, timestamp, native call, action or drill, and the empty state
is unchanged.

## Consequences

The Bottom Panel and the middle page above it now read as one document without
reading as the same layout: the same ledger rows, the same coverage and
provenance chips, the same tones and the same authored order, stated at the
Panel's density instead of the page's. With three groups and a four-row Run the
strip is about 174px tall — identity 22, hairline and gap 5, head 20, four 22px
rows, footnote 16, plus gaps and inset — so it fits the default Panel without a
scrollbar. The card form it replaces was 532px, of which roughly 180px was
evidence.

A maximised Panel now shows the strip at the top with empty surface below. That
is the honest reading: Evidence has ten facts, and stretching them to fill a
maximised Panel would be inventing weight the projection does not have.

Two facts the old rail printed are gone from Evidence, deliberately: the source
name and the source path now appear only where they are owned — the Tab's own
title carries the name, and the middle page's identity bar carries the path.
Duration joins the Run account, which the old strip never showed.

The strip owns six class names of its own in `explorer.css`. That is a second
spelling of the grammar rather than a second grammar — it composes the
grammar's primitives and reads its tone tokens — but it is a spelling the
account primitives do not enforce, so a future group added here has to keep the
card honesty law by hand. The `EvidenceGroup` helper holds that law in one
place: a group with no rows names no origin.

## Rejected alternatives

**The middle page's card grid in the Panel (first pass, 2026-09-06).** Evidence
was first built as a literal `AccountGridPage` — identity bar, three
`AccountCard`s, a boundary account — and the owner rejected it in review: it
spends the Panel's height on card frames, four-row floors and a boundary block,
and at the default Panel height only the card tops are visible. The grammar was
right; the page form of it was not, because a Panel is wide and short and a
page is neither.

**`TargetHeader` as the identity bar.** It would have matched the middle page's
band exactly — and restated the file, its path and its Revision one pane below
the surface that owns them, leaving the Tab and its Session state unnamed. The
Tool would then have had nothing of its own to say in its widest strip.

**A claims band of Run magnitudes.** Rows and batches as headline claims read
well in isolation, but a claim is a headline reading about the page's subject,
and the subject here is the Tab. Promoting the Run's two numbers over the Tab's
own identity would also have given a File Tab a Run-shaped page, which is
exactly the boundary ADR-0040 draws between Evidence and Run Result.

**Keeping the `<dl>` and restyling it.** Cheaper, and it would have closed the
visual gap without closing the grammatical one: a hairline cell states a value
but declares no coverage and no origin, so the panel would still have been a
panel sitting under a page of accounts.
