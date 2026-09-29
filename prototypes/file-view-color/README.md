# File view colour prototype (round four)

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** This route calls no Tauri
> command, native adapter, local file, remote source or DataFusion engine. It
> replays the Browser Mock's recorded Worker replies through the production
> decoders; every table cell is the production value renderer of the Worker's
> own value.

**Round three's verdict (owner, 2026-09-29).** Tables use variant D,
Compound rows, with some colour added. The metric strip at the top of the
page still looks like a row of buttons; it should share the Spec sheet's
style, and the page should avoid several lines running close together.

Shared by every variant (the decided part plus this round's two fixes):

- Round two's window, File tool and Spec sheet page; no Row Groups table on
  the Overview; round three's Compound rows.
- **Readings instead of tiles.** The metric strip is drawn as one line of
  readings in aligned columns (icon, label, number, caption): four on one
  line in a wide editor, two by two in a narrow one. A reading that opens a
  page is an underlined number, with no box or chevron. Pure CSS over the
  production `OverviewMetricStrip`.
- **Fewer close lines.** No rule under the subject bar or over the first
  account; coverage and provenance chips tinted in their colour instead of
  outlined; the Quick Look's control groups, "Expand all columns" and
  lineage ribbon without frames (the active option keeps its fill).

The variants differ only in the tables' colour, switchable via `?variant=`:

- `?variant=A` — **No added colour**, round three's Compound rows.
- `?variant=B` — **Level tones**: the listed level's colour (Row Group,
  Column Chunk, Page) on each row's identity and its column head, and the
  stored size as a bar in that colour against the table's largest.
- `?variant=C` — **Heat, as in Quick Look**: the stored size tinted on the
  Quick Look's own ramp against the table's even share (span 4×), with the
  ramp as a legend, so a colour means the same skew as in the picture above.
- `?variant=D` — **Bands instead of lines**: level-tinted row bands and a
  tinted head in the tables, alternating faint bands between spec lines, and
  no rules between accounts.

**Verdict (owner, 2026-09-29).** Tables use D, the bands. Keep one rule
between the readings and the Quick Look to separate sections. The settled
design is composed in `prototypes/file-view-final/`.

Run from the repository root:

```bash
bun run prototype:file-view-color
```

Open `http://127.0.0.1:1420/file-view-color-prototype.html?variant=A`;
switch with the corner switcher or `Alt+←` / `Alt+→`. The Column Chunks
table of a Row Group shows the colours best, since its stored sizes differ
tenfold; the Row Groups are all of one size, so heat draws them all even.

What production would need: the readings and line clean-up are stylesheet
changes to `panels.css`, `account-grid.css` and `quick-look.css`; B and D
read the column tone the Worker already states; C reuses the Quick Look's
exported ramp and even-share functions, and its even share is the table's
own mean, which is a presentation choice to record with it.

**Decision deadline:** before the Spec sheet page and Compound tables land
in `src/`.

**Archive condition:** as for the earlier rounds (see
`prototypes/file-view-density/README.md`).
