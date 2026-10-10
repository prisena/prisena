# ADR-0177: Open every layer page with its figures, one picture of its parts, then its details

- **Status:** Accepted and implemented 2026-10-11; the Rust and Bun gates and a
  Browser Mock pass over every layer page in light and dark pass; a native
  WKWebView click-through is the owner's
- **Date:** 2026-10-11
- **Decision owners:** Repository owner, who chose the generic bar pictures,
  the Row Groups listing's distribution figures and the Page's byte
  composition among presented alternatives
- **Supersedes in part:**
  - ADR-0175, decision 1: "The Row Groups listing … draw[s] no figures of its
    own". The listing states figures again, each a reading of how its Row
    Groups are sized rather than one of the Overview's wholes. The Arrow page
    keeps the rule.
- **Preserves:** ADR-0075's account grammar and honesty law; ADR-0076's depth
  order and ADR-0077's one most-detailed account, stated last; ADR-0087's one
  picture a page, first; ADR-0156's spec sheet; ADR-0157's coverage stated
  only where it falls short; ADR-0158's Properties Tool, which keeps every
  page's facts about its subject; ADR-0160's detail read; ADR-0175's single
  statement of each reading elsewhere, its pages without explanatory prose,
  its column rules and its one-line rows.
- **Relates to:** ADR-0087, ADR-0131, ADR-0155 (decision 5: one renderer,
  generic first)

## Context

On 2026-10-11 the owner asked for every layer page to be designed as the
landing page is: "最上面一层有几个关键值，然后是图表可以看全览，最后是细节" —
a few key values at the top, then a picture that shows the whole, then the
details. Only the landing page read that way.

A pass over the Browser Mock's recorded pages found:

| Page | Figures | Picture | Details |
| --- | --- | --- | --- |
| Overview | Rows, Row Groups, leaf columns, stored bytes | Structure overview | Properties Tool, Preview |
| Row Groups | none (ADR-0175) | none | Row Groups table |
| Row Group | none | Structure overview | Column Chunks table |
| Column Chunk | none | Structure overview | Physical Pages table |
| Physical Page | none | none | value flow, payload layout, byte sample |
| Schema | the schema's shape | none | Columns tree-table |
| Schema field | the field's storage | none | Storage across Row Groups, or Members |

A projected physical Page drew nothing at all: its facts are the Properties
Tool's and where it sits is the breadcrumb's, so until its detail read
returned the page was its subject bar alone.

The Document contract offered figures (a `keyValues` block in the `metrics`
layout) but no picture of its own: the only picture was the Parquet plugin's
`custom` Structure overview, a heat matrix of two axes. The four pages without
a picture hold one axis — a run of Row Groups, the leaf columns, a field's
chunks, a Page's byte sections — which a matrix does not suit.

## Decision

1. **Three tiers on every layer page.** Each Parquet layer page opens with
   its figures, then one picture of its subject's parts, then its details:
   - the Overview, unchanged;
   - the Row Groups listing: the median rows and median stored bytes of a Row
     Group, each captioned with the least and the most, the share of the
     file's Column Chunks its page indexes cover, and how many Row Groups
     declare a sort order; its picture is every Row Group's stored bytes in
     file order;
   - a Row Group: its rows, Column Chunks, retained physical Pages (with how
     many are dictionaries) and stored bytes, over its Structure overview;
   - a Column Chunk: its values, nulls, physical Pages (and its dictionary)
     and stored bytes, over its Structure overview;
   - a physical Page: its rows (over its logical row range where one is
     established), values, nulls and stored bytes; its picture is where its
     bytes go (decision 4);
   - the Schema: its shape, as before; its picture is each leaf's stored
     bytes, largest first;
   - a schema field: its storage, as before; its picture is a leaf's Column
     Chunk in every Row Group, or a group's member leaves largest first.

   No figure states another page's whole. A page's figures may state what its
   Properties Tool lists in full, as the landing page's always have. Every
   figure and bar is projected from the retained structure, with no source
   read.
2. **A picture drawn as bars.** A `keyValues` block may take two new layouts,
   drawn by the one renderer as the page's picture:
   - `bars`: a labelled bar per row, in the order the rows list them;
   - `series`: the same reading along the subject's own order, a column per
     row, its first and last part named on its axis and each part's readings
     under the pointer or the focus.

   Every row's value is a `number` or a `bytes` count of one kind, never
   negative, or `absent` with its reason; the value's `of` is the whole its
   bar is drawn against. At least one row is drawn, within the block's
   256-row bound. A row of these layouts may name a `link`, its bar's way
   in; no other row names one. The block is drawn on its page, never by a
   Tool, and its account's body is a `picture`, so a page still draws at most
   one.
3. **An overview of every part.** A producer folds what one picture cannot
   draw part by part, so the picture still covers the whole:
   - a ranked picture names its 23 largest parts and draws the rest as one
     bar, named by how many it stands for;
   - a series past 256 parts draws runs of consecutive Row Groups, each
     captioned as the mean of how many it stands for, so a shorter last run
     still compares.
4. **A Page's bytes.** A physical Page's picture states its header and its
   stored payload, then its decoded payload: one bar until its detail read
   lays the payload out, then one per codec-decoded section (repetition and
   definition levels, values, dictionary values), each against the whole
   decoded payload.

## Consequences

- `KeyValuesLayout` gains `bars` and `series` and `KeyValueRow` an optional
  `link`; `bun run wire:write` regenerates the schemas and the TypeScript
  wire types. Both decoders hold the new rules; a page that draws a picture
  in either layout keeps ADR-0087's one-picture rule.
- The Parquet adapter adds the figures and pictures above and hands the Row
  Groups, Row Group and Column Chunk pages what they count from the retained
  arena. The Browser Mock is re-recorded.
- `tests/account-page-composition.test.ts` holds every recorded layer page to
  figures, one picture first, then details; the Row Groups listing is no
  longer exempt from opening with figures.
- `docs/PLUGINS.md`, `docs/PRODUCT_MAP.md`, `docs/agents/inspection-contracts.md`,
  `CONTEXT.md` and `CHANGELOG.md` describe the pages. ADR-0175 gains a status
  preface linking here; its body stays verbatim.

## Rejected alternatives

- **New Structure overview subjects for the Row Groups listing, the Schema, a
  field and a Page.** The heat matrix is the right picture of two crossed
  axes, not of one, and the pictures would have been the Parquet plugin's
  alone where any plugin can draw bars.
- **Figures only, pictures later.** The pages would still have opened on a
  listing, which is what the owner asked to end.
- **Restoring the file's totals on the Row Groups listing.** They are the
  Overview's wholes, which ADR-0175 rightly removed; the distribution of the
  Row Groups is the listing's own reading.
- **A Page's values as its picture.** Present values against nulls repeat its
  figures, and a Data Page V1 often states no null count.
- **Two pictures on a layer page.** A second picture answers the same
  question again, and pages of two pictures read as a dashboard (ADR-0087).

## Revisit conditions

- A folded picture hides a part a reader has to find from the picture alone.
- The native WKWebView draws the bars' `subgrid` tracks or the series'
  columns differently from Chromium.
- A format's picture needs parts stacked into one whole, or a reading of two
  kinds on one scale.
