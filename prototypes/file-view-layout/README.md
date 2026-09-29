# File view layout prototype

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** This route calls no Tauri
> command, native adapter, local file, remote source or DataFusion engine. It
> replays the Browser Mock's recorded Worker replies (`test-data/mock/`) and
> reuses the production Quick Look card, Document block renderers, icons and
> theme so the variants are judged at product density with real evidence.

**Owner question (2026-09-29):** when a Parquet file opens, what should the
File Tab be built around? The owner finds the current page cluttered: the
same facts appear as a metric strip, as page cards and again in the bottom
Evidence Tool, and the Quick Look is a card that scrolls away rather than a
map. The owner wants the layout map and the detail tables to be primary and
the file's basic information in the bottom pane.

Three structurally different answers, switchable via `?variant=`:

- `?variant=A` — **Canvas + Inspector.** The Quick Look matrix is a persistent
  canvas in the upper editor with a thin byte-order strip above it; the
  selected node's children table is a resizable drawer below; the selected
  node's fact cards sit in a right-hand Inspector that follows selection and
  can be pinned; the bottom panel holds File, Preview, Physical entries and
  Bytes. The Outline is an always-open structure tree on the left.
- `?variant=B` — **Pinned map.** Today's page model, with the Quick Look
  pinned as a collapsible strip that never scrolls away; Outline on the right
  as today; the bottom panel becomes File. The smallest change.
- `?variant=C` — **Byte-order master, T-layout.** A Wireshark-shaped window:
  structure tree on the left, a large byte-order layout as the master view,
  and under it Details (fact cards) beside the children table; no right
  sidebar; the bottom panel holds File and Preview.

All three share one selection: a click in the tree, the picture, the strip or
a table row selects the same node everywhere, and hover lights it everywhere.

Run exactly one command from the repository root:

```bash
bun run prototype:file-view-layout
```

Open `http://127.0.0.1:1420/file-view-layout-prototype.html?variant=A` and
use the corner switcher or `Alt+←` / `Alt+→`.

**Verdict (owner, 2026-09-29).** Keep today's page structure; Tool View
placement does not matter because every view can be dragged. Move the
file's basic information into a bottom Panel tab that reads like variant A's
Inspector when dragged to the right, so it adapts to its width. The cards
waste their edges and should be denser. Round two explores that in
`prototypes/file-view-density/`.

What the recording holds: the Overview, Schema and Row Groups pages, Row
Groups #0 and #1 with their Column Chunks, a few Column Chunks of those Row
Groups with their Pages, and the Quick Look accounts of the file, Row Group
#0 and Column Chunk 0/0. A node the recording does not hold says so instead
of being invented.

**Decision deadline:** before any File Tab layout change lands in `src/`.

**Archive condition:** once the owner picks a variant (or a combination),
record the choice in a decision record that supersedes ADR-0075 and ADR-0087
where they conflict, commit this directory to a throwaway branch and remove
it from `main` together with `file-view-layout-prototype.html`, the
`prototype:file-view-layout` script and `tsconfig.prototypes.json` if no
other prototype needs them.
