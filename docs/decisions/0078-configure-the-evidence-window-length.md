# ADR-0078: Make the evidence window one configurable length, defaulting to 50

- **Status:** Accepted 2026-08-26
- **Amends:** ADR-0098, which adopted Application Settings across three domains;
  this adds a fourth

## Context

Every bounded collection asked for a window of 100 rows, and it asked six
different constants for that number: `ROW_GROUP_PAGE_SIZE`,
`COLUMN_CHUNK_PAGE_SIZE`, `PARQUET_PAGE_SIZE`, and module-local
`MANIFEST_PAGE_SIZE`, `ORC_STRUCTURE_PAGE_SIZE` and `AVRO_STRUCTURE_PAGE_SIZE`,
plus `PAIMON_ACCOUNT_PAGE_LIMIT` and a `DEFAULT_PAGE_SIZE` in the reducer. Eight
places to disagree, and no way for a reader to change any of them.

A hundred rows is also more than a window needs to be. The Account Grid gives an
unfocused collection a six-row viewport and pages through the rest, so most of a
hundred-row window is retained metadata the reader never sees — and retention is
the budget an Open Attempt is measured against.

## Decision

One window length, read from one setting.

- `structureWindowRows()` in `src/workbench/inspectionPaging.ts` is the single
  answer every bounded structure read asks for. It is a function, not a
  constant, because a default parameter and a module constant are both evaluated
  once at load and the setting has to be read when the request is built.
- The registered default is **50**.
- It is exposed as `evidence.windowRows` in a **new fourth Settings Domain,
  Evidence**. Not a field of Opening & Resources: that domain is guarded behind
  an advanced disclosure whose whole warning is that lowering its limits can
  make a source fail to open, and no window length can do that. Burying a
  reading preference behind that warning would be both undiscoverable and untrue.
- Range 10–500. Under ten a window pages more than it shows; 500 is the bound
  the readers already refuse to exceed for one request.
- Effect timing is `nextOpen` — a committed length is read when the next window
  is requested, not applied to windows a Session already retains.
- Preview does **not** follow it. Preview reads bounded Physical File Rows
  through its own budget with its own owner; `INLINE_PREVIEW_PAGE_SIZE` stays.

`src/evidenceWindow.ts` caches the value and follows the settings change event,
started once from the Workbench entry point. It resolves the default lazily:
`applicationSettings` reaches `isTauri` through `src/api`, which reaches back
here, so reading `DEFAULT_SETTINGS_VIEW` during module evaluation would read it
before it exists.

## Consequences

The Outline's Column range nodes are now one window wide rather than a fixed
hundred, which is the coherent reading — a range node is one retained window —
and it exposed a latent bug: `boundedRangeSpan` only ever grew its span from
`RANGE_SIZE`, so a direct-child limit below `RANGE_SIZE` produced a child range
no smaller than its parent and the walk never terminated. That was unreachable
while every limit was at least a hundred. The span base is now
`min(RANGE_SIZE, directChildLimit)`.

Tests that pinned a literal 100 now assert `structureWindowRows()`, which is the
sharper assertion: what matters is that a request carries the configured window,
not that the number is any particular one. Fixtures that returned `limit: 100`
while the code requested 50 were stale in a way that changed hydration
behaviour — a mock reader has to honour the window it was asked for.

`EMPTY_PARQUET_LEVELS.rowGroupLimit` keeps its literal 100. It is a null-object
whose `rowGroupTotal` is zero; the number never reaches a request.

## Rejected alternatives

- **A field of Opening & Resources.** No Rust section to add and no new domain.
  Rejected on discoverability and on honesty: the domain is guarded, and its
  section copy describes limits that can make an open fail.
- **Appearance.** Ungated, but a window length is not an appearance.
- **Six settings, one per reader.** Preserves the existing granularity. Nobody
  wants to set six numbers, and the six were already the same number.
- **Keeping 100 as the default.** The window would still be configurable, but
  the reason to touch this at all was that a hundred-row window is mostly
  retention the reader never sees.
