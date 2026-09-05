# ADR-0098: Own semantic marks through a compiled source graph

- **Status:** Accepted 2026-08-27; source graph, compiler and drift check built
  2026-09-02. `design/icon-system/` holds 8 target and 50 structure marks;
  `scripts/semantic-marks/compile.ts` offers `check` and atomic `write` and
  emits `src/generated/semanticMarks.{ts,css}` plus an audit. All three
  namespaces are now admitted — 78 marks and 146 renditions — after ADR-0104
  settled the storage budget. The specimen target was built 2026-09-05:
  `design/icon-system/specimens.html` draws every rendition from the compiled
  catalog and is drift-checked with the rest. Unbuilt: the macOS Document Icon
  target, which waits on the Document Association decision. Callers are
  unmigrated by design: `WorkbenchIcon` reads the compiled catalog behind its
  own unchanged signature, so every call site still asks for a name and no
  repository-wide migration has happened. ADR-0105 (2026-09-05) admitted the
  Shell's own marks as a fourth namespace and made the names themselves
  registry bindings, so the catalog now holds 145 marks and every icon the
  application draws. `docs/SEMANTIC_MARK_SYSTEM.md` records the whole system
  and its handoff.
- **Decision owners:** Repository owner

Prisena will own one versioned Semantic Mark Registry under
`design/icon-system/`, expressed as a neutral JSON source graph with a root
registry plus colocated identity, color, provenance, mark-sidecar, specimen,
tombstone, and optically authored SVG sources. A deep Semantic Mark Compiler
will validate and compile that graph for TypeScript/React, CSS, macOS Document
Icons, specimens, and audits, while `src-tauri/AppIcon.icon/` remains the sole
and separate App Icon source. This keeps one cross-language truth without
making one monolithic JSON file, executable TypeScript, directory convention,
or consumer-specific map authoritative on its own.

The compiler exposes only a build interface (`check` or atomic `write`) and a
generated typed `SemanticMark` presentation interface. Format Adapters classify
typed native facts into Semantic Mark IDs before presentation; the mark module
never regex-classifies arbitrary evidence strings. Every legal Render Profile
and variant has an explicit rendition or fixed provider, with no implicit
cross-profile scaling or fallback. Stable IDs derive from canonical paths,
survive optical revisions, are never reused after tombstoning, and migrate only
through deterministic sequential schema migrations; changes to meaning,
Semantic Role, or Color Owner require a new decision.

Generated text outputs needed by clean-checkout type checking and review are
tracked but mechanically regenerated and drift-checked. Compiled binary macOS
resources remain ignored build output. Every generation is deterministic,
offline, hashable, validates provenance and SVG safety, and publishes no partial
output on failure.

ADR-0032's local `WorkbenchIcon` seam remains in force for existing Shell
callers. The generated `SemanticMark` interface defines the compiled catalog's
presentation adapter but does not authorize a repository-wide caller migration;
that integration needs its own later implementation decision.

## Considered options

- **One hand-edited `registry.json`.** Rejected because mark-level assets and
  metadata would have poor locality and high merge contention.
- **A TypeScript registry with runtime `resolve(subject, context)`.** Rejected
  because it makes the frontend language canonical for Rust/macOS consumers and
  invites source-vocabulary classification into the presentation seam.
- **A convention-only asset tree.** Rejected because path magic without a root
  schema, stable diagnostics, and a compiled read model is too implicit to be
  the system contract.

## Consequences

Subsequent Semantic Mark tickets may rely on one small seam, explicit domain
fallbacks, stable IDs, strict profile coverage, and one source graph. This ADR
does not yet create the registry, assets, compiler, generated adapters, or
production migration; those remain ordered work under the Semantic Mark System
map.
