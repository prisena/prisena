# Domain Docs

How the engineering skills should consume this repo's domain documentation when
exploring the codebase.

## Before exploring, read these

- `CONTEXT.md` at the repository root when it exists.
- `docs/decisions/` for accepted decisions touching the area being changed.

If a file does not exist, proceed silently. Domain-modeling skills create domain
documentation lazily when terminology or decisions are resolved.

## File structure

Prisena uses a single-context layout:

```text
/
├── CONTEXT.md
├── docs/
│   └── decisions/
└── src/
```

## Use the glossary's vocabulary

When output names a domain concept, use the term defined in `CONTEXT.md`. Avoid
synonyms that the glossary explicitly rejects.

If a needed concept is absent, reconsider whether it is project terminology or
note the gap for domain modeling.

## Flag decision conflicts

If proposed work contradicts an accepted record under `docs/decisions/`,
surface that conflict explicitly rather than silently overriding it.
