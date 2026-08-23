# Settings page information architecture — throwaway prototype

Two alternative surfaces for Prisena's application-wide settings page,
switchable with `?variant=A` or `?variant=B` on the standalone development
route `/settings-page-prototype.html`.

This is a `PROPOSED · MOCK` artifact for the Wayfinder ticket
[Prototype the settings page information architecture and disclosure](https://github.com/prisena/prisena/issues/194)
under map [#25](https://github.com/prisena/prisena/issues/25). It does not call
Tauri, read or write the real Application Settings Document, or change
production contracts. The Opening & Resources values are representative
fixtures, not the shipped `OpenBudgetPolicy` numbers.

- **Owner question:** does the adapted Code-OSS shape (variant A: category TOC
  beside one flat searchable list) earn its keep at Prisena's ten-setting
  scale, or does the single-column chip layout (variant B) serve better? And
  is the guarded reveal the right disclosure for Opening & Resources?
- **Decision deadline / triggering milestone:** the settings implementation
  charter that follows map #25's assembled specification; the surface choice
  must be confirmed before implementation work begins.
- **Archive condition:** archive or delete this route once the settings
  surface passes its native acceptance, keeping the assembled specification
  and ticket record as the durable evidence.

Run it with:

```bash
bun run prototype:settings-page
```

Both variants share the same model and rows and demonstrate the decided
grammar:

- Three domains — Appearance, Query Engine, Opening & Resources — with the
  Connections stub linking away (Connections keep their own surface, #189).
- The adapted Code-OSS row: category-prefixed 600-weight title, description,
  per-type control (enum select, 18px checkbox, 200px validated number input,
  nullable number with an Unlimited empty state), hover-revealed
  Reset / Copy ID / Copy JSON actions, and the 2px modified gutter bar.
- The write rule: committing a value equal to the default unsets the key, so
  "modified" is exactly "present in the document" — watch the mock
  Application Settings Document panel (bottom right) update per commit with a
  revision bump.
- Effect Timing Classes as row badges: Appearance rows apply immediately (the
  Mode setting really re-themes the prototype), Query Engine rows are
  `Next Run`, Opening & Resources rows are `Next Open` (#189).
- Search with word matching, a `Modified` filter chip, a search-mode count
  badge, per-category counts, and a zero-state with Clear Filters.
- Opening & Resources hides behind a guarded reveal with a warning card; in
  search mode the guard reports how many matches it is hiding. Validation
  rejects out-of-range numbers with a typed message and never clamps (#192).

The bottom switcher and left/right arrow keys change variants. Arrow keys are
ignored while an input, select, button, or contenteditable element is focused.
State is in memory only and disappears on reload.
