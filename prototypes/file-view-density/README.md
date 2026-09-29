# File view density prototype (round two)

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** This route calls no Tauri
> command, native adapter, local file, remote source or DataFusion engine. It
> replays the Browser Mock's recorded Worker replies (`test-data/mock/`) through
> the production decoders and draws them with the production Document
> renderer, Quick Look, Outline styling and Tool Dock.

**Round one's verdict (owner, 2026-09-29).** Of the three structures in
`prototypes/file-view-layout/`, keep today's page structure. Where the
Explorer and Outline sit does not matter, because every Tool View can be
dragged. Move the file's basic information into a tab of the bottom Panel;
dragged to the right it should read like variant A's Inspector, so it must
adapt to its width. The Account Grid cards waste their edges and should be
denser.

**Round two's owner question:** how dense should the page be, and does the
File tool read right both in the bottom Panel and docked on the right?

Shared by every variant (the decided part):

- The production Tool Dock: drag any tab (Explorer, Outline, File, Preview)
  to another region, resize, collapse, move or hide the Panel from the title
  row. Dock and page state survive a variant switch.
- **File tool** in the Evidence View's slot (its tab title is patched in this
  page's memory only): Source, Format, Storage, Encoding and indexes, Open
  account and the Open's caveats in ADR-0108's Panel form, laid out by its own
  width — several groups side by side in the bottom Panel, one column in a
  side bar.
- **Overview** without the file's own facts: a one-line subject bar, the
  metric strip, the Quick Look, the Row Groups table (this prototype's
  suggestion, not a decision) and the Preview pointer.
- The Outline lists the document's own outline and its lazy listings, and
  shares the Tab's page pointer with the Quick Look, as in the product.

The variants differ only in the page's density, and each one is a stylesheet
over the unchanged production markup:

- `?variant=A` — **Current cards**, for reference.
- `?variant=B` — **Tight cards**: the provenance chip joins the card head,
  24px fact rows, no four-row floor, no stretched rows, packed columns, 8px
  margins.
- `?variant=C` — **Panel form**: ADR-0108's form on the page — no frames, a
  tone edge per account, 22px rows, facts in ruled columns, pictures and
  tables to the editor's edges.
- `?variant=D` — **Spec sheet**: one line per account — its label column, its
  facts flowing across the width, its provenance at the end.

**Verdict (owner, 2026-09-29).** Density D, the Spec sheet. The Overview does
not list the Row Groups (the Row Groups page does); the tables are crowded
and get their own round in `prototypes/file-view-tables/`.

The title row counts the fact rows and metric tiles, and the table rows,
wholly visible in the page right now.

Run from the repository root:

```bash
bun run prototype:file-view-density
```

Open `http://127.0.0.1:1420/file-view-density-prototype.html?variant=A`;
switch with the corner switcher or `Alt+←` / `Alt+→`.

Measured content height of the page at 1440×900 with both side bars open
(editor about 720px wide), 2026-09-29:

| Page | A | B | C | D |
| --- | --- | --- | --- | --- |
| Row Group #0 | 1907 | 1648 | 1611 | 1564 |
| Column Chunk `vendor_id` | 1278 | 1033 | 983 | 930 |
| Physical Page #1 | 814 | 527 | 474 | 457 |
| Page #1 detail | 1428 | 1003 | 897 | 940 |

Table rows keep the virtual table's 32px constant in every variant; a denser
table row is a code change, not a stylesheet one. The recording holds Row
Groups #0 and #1 and a few Column Chunks of them; other nodes say so.

**Decision deadline:** before any File Tab density or File tool change lands
in `src/`.

**Archive condition:** once the owner picks a density (or a mix), record it
in `CHANGELOG.md` and the owning documents (a presentation choice, per
`docs/agents/domain.md`), supersede ADR-0075 and ADR-0108 only where the
choice contradicts them, commit both prototype directories to a throwaway
branch and remove them from `main` with their HTML entries, `prototype:*`
scripts, `prototypes/harness/`, `prototypes/PrototypeSwitcher.tsx` and
`tsconfig.prototypes.json`.
