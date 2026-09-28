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

## When to write a decision record

A new record under `docs/decisions/` is reserved for a choice that is
expensive to reverse
([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md),
decision 8):

- **dependency pins** — adopting, replacing or pinning a dependency, a fork, a
  vendored source or a toolchain floor;
- **security boundaries** — authority, credentials, containment, process or
  capability boundaries, network reach, CSP;
- **product scope** — what the product supports, adds or removes;
- **cross-cutting contracts** — a wire, lifecycle or storage contract that
  several modules or both sides of the process boundary depend on.

UI, copy and presentation choices (layout, density, labels, icons, colors,
ordering, disclosure) are not decision records. Record them as one
`CHANGELOG.md` entry and update the document that owns the behavior:
`docs/ARCHITECTURE.md`, `docs/PLUGINS.md`, `docs/SEMANTIC_MARK_SYSTEM.md`,
`docs/PRODUCT_MAP.md` or the relevant guide. When unsure, prefer the owning
document; a later irreversible consequence can still earn a record.

An accepted record's body is immutable. To change a decision, write a new
record that supersedes it; the new record may add or replace only a prominent
status preface on the earlier one that links the new record, and the earlier
record's context, decision, consequences, alternatives and revisit conditions
stay verbatim. Update the [decision index](../../DESIGN_DECISION.md) in the
same change.
