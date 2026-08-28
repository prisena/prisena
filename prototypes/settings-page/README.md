# Settings page information architecture — throwaway prototype

Prisena's application-wide settings as a **floating settings window** layered
over a mock Workbench backdrop (the owner-directed VS Code 2026 presentation:
a rounded floating card with its own header carrying maximize/restore and
close controls, over an editor-colored backdrop with transparent title and
status bars). Two body variants remain switchable with `?variant=A` or
`?variant=B` on the standalone development route
`/settings-page-prototype.html`. Floating-card geometry is adapted from
`src/vs/workbench/browser/media/floatingPanels.css` at Code-OSS 1.132.0
(4px gutters doubled at window edges, 1px surface border, 8px large corner
radius).

This is a `PROPOSED · MOCK` artifact for the Wayfinder ticket
[Prototype the settings page information architecture and disclosure](https://github.com/prisena/prisena/issues/194)
under map [#25](https://github.com/prisena/prisena/issues/25). It does not call
Tauri, read or write the real Application Settings Document, or change
production contracts. The Opening & Resources values are representative
fixtures, not the shipped `OpenBudgetPolicy` numbers.

- **Owner question:** does the adapted Code-OSS shape (variant A: category TOC
  beside one flat searchable list) earn its keep at Prisena's ten-setting
  scale, or does the single-column chip layout (variant B) serve better? Is
  the guarded reveal the right disclosure for Opening & Resources? And does
  the floating-window presentation (drag by the header, maximize/restore,
  close, Esc, ⌘,) read as a window over the Workbench backdrop rather than a
  modal wearing window chrome?
- **Decision deadline / triggering milestone:** the settings implementation
  charter that follows map #25's assembled specification; the surface choice
  must be confirmed before implementation work begins.
- **Archive condition:** archive or delete this route once the settings
  surface passes its native acceptance, keeping the assembled specification
  and ticket record as the durable evidence.

Run it in the browser with:

```bash
bun run prototype:settings-page
```

To feel it inside the real macOS window (native overlay title bar and traffic
lights; `?desktop=1` hides the mock ones), run the throwaway Tauri overlay —
it points the dev window at this route and changes no production
configuration:

```bash
bun run icon   # once per fresh worktree; needs Xcode 26.4+
bun run tauri dev --config prototypes/settings-page/tauri-desktop-preview.conf.json
```

It serves this worktree's frontend on port 1425 (the port must be free or
already serving this worktree). The desktop preview still exercises only the
mock — no Tauri command is called.

Both variants share the same model and rows and demonstrate the decided
grammar:

- The floating window: header with icon + "Settings" title and
  maximize/restore + close controls; the header drags the window (maximizing
  re-docks it to the centre), Esc closes from anywhere, ⌘, reopens, and closing
  reveals the mock Workbench behind, proving the layered presentation.
- Three domains — Appearance, Query Engine, Opening & Resources — rendered as
  band-style section headers (the 2026 treatment; row titles carry no
  category prefix), with the Connections stub linking away (Connections keep
  their own surface, #189).
- The adapted Code-OSS row: 600-weight title, a description held to one line
  behind a More/Less disclosure so the value stays next to the title, per-type
  control (enum select, 18px checkbox, 200px validated number input, nullable
  number with an Unlimited empty state), hover-revealed
  Reset / Copy ID / Copy JSON actions, and the 2px modified gutter bar.
- The write rule: committing a value equal to the default unsets the key, so
  "modified" is exactly "present in the document" — watch the mock
  Application Settings Document panel (bottom right) update per commit with a
  revision bump.
- Effect Timing Classes as row badges: Appearance rows apply immediately (the
  Mode setting really re-themes the prototype), Query Engine rows are
  `Next Run`, Opening & Resources rows are `Next Open` (#189).
- Search with word matching, a `Modified` filter chip, a search-mode count
  badge, per-category counts, and a zero-state with Clear Filters. Both counts
  are guard-aware: while the guard withholds matches the header reads
  "0 of 2 Settings Found" and the category reads `(0/2)`, so nothing around the
  guard contradicts what it says it is hiding.
- Opening & Resources hides behind a guarded reveal with a warning card; in
  search mode the guard reports how many matches it is hiding. The reveal is a
  toggle — the revealed section band carries "Hide advanced capacity settings"
  — and it lasts only until the Settings window closes, so closing re-arms the
  guard. Validation rejects out-of-range numbers with a typed message and never
  clamps (#192).

The corner switcher and the `Alt+←` / `Alt+→` chord change variants. The
chord is ignored while a text input, textarea, select, or contenteditable
element is focused.
State is in memory only and disappears on reload.
