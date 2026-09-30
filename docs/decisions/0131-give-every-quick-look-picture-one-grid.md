# ADR-0131: Give every Quick Look picture one grid

> [!WARNING]
> **Partly superseded by [ADR-0159](0159-drop-the-structure-overviews-table-twin.md) on 2026-09-30:** the table twin is no longer drawn. The grid's cells, which name their row, column and value, and the Numbers control carry its reading. The grid, its virtualized rows and its keyboard below stay. The body below is preserved verbatim.

- **Status:** Accepted and implemented in the working tree on 2026-09-12
  (Phase 13, Package C of `docs/QUICK_LOOK_LANDING_PLAN.md`).
- **Amends:** ADR-0128's sentence that Paimon owns the matrix presentation
  "instead of forcing its file-level structure into the format-neutral heatmap
  renderer"; ADR-0087's picture geometry; Phase 7's note that a tall un-elided
  picture grows the page; Phase 9's rested-only column margin.
- **Preserves:** ADR-0087's contract, its two states of detail, the even-share
  colour rule, typed identities and per-format route adapters, ADR-0129's
  revision map and ADR-0130's navigation.

The review of 2026-09-12 found the two grids inverted: the Paimon matrix that
ADR-0128 had carved out had gained a bounded scroll box, sticky heads, row
virtualization and a roving one-tab-stop keyboard, while the shared picture
every other format draws still drew all 2,048 rows of an un-elided account into
the page with no keyboard grid at all. Parquet's 2,048 Row Groups × 256 columns
reach that bound more often than Paimon does. The format-neutral picture was
the less scalable one.

## Decision

The shared `QuickLookPicture` owns the grid, and Paimon's matrix is a
configuration of it.

**One geometry, two states.** The un-elided (`all`) picture is a bounded scroll
box (`max-height: min(560px, 68vh)`) whose head row, row-head column and corner
are sticky inside it, with rows virtualized on one published pitch
(`--quick-look-row`, the constant the virtualizer also counts in) and two
spacers stating what is above and below. The folded overview is never
height-bounded: its rows are the whole of the elided picture, and an overview
the reader must scroll to see the end of is not one. Neither box stops a wheel
from carrying on down the page it sits in. The table twin is never virtualized;
it is the accessible whole. Column tracks follow the shared track rule with
three densities — `bare` under 64px prints no value, `compact` prints the
chosen metric's value, `wide` at 96px and above prints a second register — so
a folded 256-column picture at the floor is not a grid of ellipses.

**One keyboard.** The grid is one tab stop with a roving position: arrows,
Home/End, PageUp/PageDown measured against the live viewport and the sticky
pitch, Enter/Space activates, Escape unpins; focus is synchronised from the
node that actually received it, so pointer and keyboard never disagree. The
row-head track is fixed (168px, never content-sized, because a virtualized
picture would otherwise resize as different rows are drawn) and the corner cell
is the control that opens it out to 320px, reachable by the same travel. A
head's expand action lives on the head itself: a focusable control inside a
cell is what a one-tab-stop grid cannot hold.

**Four injection points, and no more.** A host may pass `layout` (the built
controls, ribbon, caption, notes, grid, totals, fold, selection and twin, with
the pointer store and the hover, pinned and total readings, to arrange as it
must), `cellReadings` (extra reading lines, spoken phrases and an in-cell
second register per exact cell), `controls` (nodes after the two shared
segmented groups) and `rows` (a drawn-row predicate); a drill receives the row
and column heads as context. `PaimonBucketMatrix.tsx` fell from 1,221 lines to
265 through those four points and draws no grid, pointer, keyboard or tip of
its own. The column margin follows the immediate pointer for every picture at
the cost of two memoised line re-renders per crossing; the Tab still hears only
a rested hover.

## Consequences

- ADR-0128's styling exception is spent: the matrix's frozen edges, row pitch
  and keyboard are now the shared picture's, and `paimon-matrix-*` rules are
  gone from the sheet.
- Every other format's un-elided picture is now a bounded, sticky, virtualized,
  keyboard-navigable box, and its cells print the chosen value where the track
  allows. That is the one visible change outside Paimon; reverting the in-cell
  value is one selector in `quick-look.css`.
- Paimon's heads and cells took the shared wording; the head's own label is
  the bucket id, so "Bucket 0" left the accessible names until Package D
  labels the bucket head on the wire.
- The Paimon layout draws the table twin after its column totals, as every
  other format's card does (added 2026-09-13; the landed matrix had none).
- The page-host hook moved to `useQuickLookPicture.tsx`, so the exported
  `QuickLookPicture` component and the host hook no longer share a file name.
- ADR-0132, the same day, removed the `rows` predicate: nothing narrows rows
  on the client once the filter is a subject, so the picture offers three
  injection points — `layout`, `cellReadings` and `controls`.
- A key that cannot move the roving stop no longer arms the focus effect, and
  an account change disarms it unless it is a folded reveal; an armed flag
  with no move behind it used to fire on the next account change and pull
  focus out of the filter a reader was typing in.

## Validation

Frontend build, 1,702 tests and `git diff --check` pass on the joint tree
(Packages A, B and C). Browser Mock at 1440 × 920: the Parquet target's
un-elided 320 × 12 picture draws 27 rows plus two spacers whose heights sum to
the rest, its head row and corner stay at the box's top after scrolling 1,200px,
and PageDown, ArrowDown, End and Home move the one tab stop with focus kept
inside the box and below the sticky head; the folded 24-row overview draws
whole with no inner scroll. The Paimon target in the same grid keeps every
Phase 13 fact: the corner toggles `168px → 320px` by click and back by Enter
with focus retained; forty pointer moves inside one cell mutate nothing in the
lineage or the rows; a move to another column mutates exactly two column lines;
a lineage member mutates only the branch left and the branch entered. The
bucket's LSM margin is headed "Stored load by level" beside the shared legend,
and an unvisited Manifest occurrence chip opens its page through one located
window (ADR-0130's amendment). Not verified: WKWebView's rendering of
`display: contents` rows now that every format uses them, a physical pointer,
ORC/Avro/Iceberg/Delta/Hudi hosts beyond the build and their unchanged tests,
and a wide or tall real account.
