# File view tables prototype (round three)

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** This route calls no Tauri
> command, native adapter, local file, remote source or DataFusion engine. It
> replays the Browser Mock's recorded Worker replies through the production
> decoders. Every table cell is the production value renderer of the Worker's
> own value; only the table around the cells is the prototype's.

**Round two's verdict (owner, 2026-09-29).** Use density D, the Spec sheet.
The Overview does not list the Row Groups, because the Row Groups page does.
The tables feel crowded and need a design of their own.

**Round three's owner question:** how should a document table look inside
the Spec sheet page so that it stops feeling crowded?

Diagnosis at 1440×900 with both side bars open (editor about 726px): the
Column Chunks table has 12 columns, and a Parquet logical type such as
`Timestamp { is_adjusted_to_u_t_c: true, unit: MICROS }` widens one column
so far that only the first three columns are in view; the sizes and codec
sit behind a sideways scroll. Every value is also boxed (tags, ratio pills),
links are underlined, rows are striped and identity columns tinted.

Shared by every variant: round two's window, File tool and Spec sheet page,
without the Row Groups table on the Overview. The variants differ only in
the tables:

- `?variant=A` — **Current table**, the production virtual table, for
  reference.
- `?variant=B` — **Quiet table**: every column; 36px rows, hairlines instead
  of stripes, no column tints, values unboxed (marks and ratio bands kept),
  links underlined only on hover, long readings capped with an ellipsis, a
  sticky first column, click a header to sort.
- `?variant=C` — **Essentials and details**: only the table's lead columns;
  a row's other fields open in place under it, in the Spec sheet's own
  label-and-value flow; any column can be chosen into the table.
- `?variant=D` — **Compound rows**: related fields share one two-line cell,
  for example the stored size over "of {uncompressed} · {ratio} · {codec}",
  or the column path over "#ordinal · values · physical → logical type".

**Verdict (owner, 2026-09-29).** Variant D, Compound rows, with some colour;
the metric strip should lose its button look and the page its close parallel
lines. Round four explores that in `prototypes/file-view-color/`.

Run from the repository root:

```bash
bun run prototype:file-view-tables
```

Open `http://127.0.0.1:1420/file-view-tables-prototype.html?variant=A`;
switch with the corner switcher or `Alt+←` / `Alt+→`.

Fields of the Column Chunks table in view without scrolling sideways,
2026-09-29:

| Variant | Editor ≈726px | Editor ≈1006px (Explorer closed) |
| --- | --- | --- |
| A Current | 3 of 12 | 5 of 12 |
| B Quiet | 4 of 12 | 6 of 12 |
| C Essentials | 5 lead, 7 behind details | 5 lead, 7 behind details |
| D Compound | 8 of 12 | 12 of 12 |

At the default width D also holds all 11 fields of Physical Pages, all 9 of
Row Groups and 13 of the 14 of Storage across Row Groups.

What production would need beyond a stylesheet:

- B: a taller row, which is the virtual table's row-height constant, and the
  unboxed value styles scoped to tables.
- C: a rank per table column in `DocumentTableColumn` (the twin of a
  key-value row's `rank`), so the plugin states its lead columns; the
  prototype keys them by table title in `tableConfig.ts`.
- D: a column grouping the plugin declares (which columns share a cell and
  in which order); the prototype keys it by table title in `tableConfig.ts`.
  Both C and D are wire changes followed by `bun run wire:write`.

Not in this round: the Schema page's tree-table (it keeps the production
tree-table in every variant), paging a table window, and virtualisation (the
recorded tables hold at most 15 rows on a page; production must stay
virtualised to its 4,096-row bound, which a fixed two-line row allows).

**Decision deadline:** before the Spec sheet density lands in `src/`, since
the table design sits inside it.

**Archive condition:** as for rounds one and two (see
`prototypes/file-view-density/README.md`): record the choice, then move all
three prototype directories to a throwaway branch and remove them, their
HTML entries and scripts from `main`.
