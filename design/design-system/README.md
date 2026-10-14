# Design-system reference

A living reference for Prisena's design system:

- tokens for both themes;
- type, spacing, motion and layering;
- the Semantic Mark catalog;
- content, formatting and accessibility rules;
- component specimens;
- the Inspection Document and shell patterns;
- an audit of the styling code.

Open it under the Vite dev server:

```bash
bun run dev:browser
```

Then visit <http://localhost:1420/design/design-system/index.html>. When port 1420 is taken, pass another port, for example `bun run dev:browser --port 1423`.

The page is never a build input. `vite build` bundles `index.html` only, so the page reaches neither `dist/` nor the app.

## What it reads and what it states

**Read from the working tree at load:**

- Token names, notes and values come from `src/styles/tokens.css`, `src/styles/code-themes.css` and `src/generated/semanticMarks.css`. Each theme resolves in its own probe document.
- Every mark comes from `src/generated/semanticMarks.ts`.
- Specimen copy comes from `src/i18n/en.ts`.
- Sample numbers are formatted by `createFormatters("en")` from `src/format.ts`.

**Written by hand:**

- `catalog.ts` holds each token's role.
- `specimens.ts` holds the specimen markup. Each specimen cites the component it copies and shows labelled sample values, never evidence from a file.
- `index.html` holds the prose: principles, rules and the audit findings. The page header names the commit this prose was checked against. Re-check the prose when a cited component or rule changes.

`tsconfig.design-system.json` type-checks the page as part of `bun run typecheck` and `bun run build`. A renamed message key or a changed formatter therefore fails the check, not the page at runtime.

The **Export** section copies or downloads a snapshot of every token, resolved for both themes, as CSS custom properties or JSON. A snapshot drifts once the token sheets change. The sheets stay the source of truth.
