# ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters

- **Status:** Accepted; implementation is part of issues #77–#79
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Amends:** ADR-0031's statement that VS Code is not a runtime dependency;
  Code-OSS Workbench remains reference-only, while the exact Codicons package
  becomes a bounded visual dependency
- **Preserves:** Prisena's React presentation, Workspace reducer, typed Routes,
  `src/api.ts`, Tauri/native ownership, evidence semantics, i18n, accessibility,
  and all protected contracts in ADR-0031

## Context

ADR-0031 locked a VS Code 2026-shaped Workbench while rejecting a pixel copy
or embedded Code-OSS runtime. During issue #77 implementation the owner made a
pinned local checkout of Code-OSS 1.132.0 available and approved direct reuse
where it would close visual-detail gaps without weakening Prisena's domain
seams.

Code-OSS is an application assembled around internal dependency injection,
context keys, menus, theme registries, editor groups, Quick Input, window
services, and Electron/Web host abstractions. Its Workbench controls are not a
published React component library. Copying those controls would replace small
Prisena interfaces with a much larger, unstable service graph and create a
second owner of Workspace behavior.

Some upstream material is intentionally separable: the pinned 2026 Light and
Dark theme values, the published Codicons package, and small presentation
constants such as title-center proportions, row sizing, ellipsis, neutral
selection, and overlay geometry. These can be adapted without importing
Workbench behavior.

## Decision

Prisena adopts **selective Code-OSS visual reuse behind local adapters**:

1. Code-OSS `1.132.0`, distribution revision
   `b2ef7d83248f73d41b551318c4a079e0e3546c1c`, is the pinned visual reference
   for this Workbench map. Every adapted source is recorded with its upstream
   path and SHA-256 in [the upstream manifest](../UPSTREAM_VSCODE.md).
2. `2026-light.json` and `2026-dark.json` supply the neutral Editor, Tool,
   Action, border, hover, selection, and focus values. Prisena maps those
   values into its own semantic CSS tokens; it does not import VS Code's theme
   loader, include resolver, or dynamic theme registry. Prisena's status,
   evidence, coverage, storage, type, codec, level, Plan, and product-accent
   tokens remain independent.
3. Prisena depends on exact `@vscode/codicons@0.0.46-28`. One local
   `WorkbenchIcon` adapter is the only Shell-facing seam. It hides Codicon
   class names from callers and retains local Parquet and Paimon target glyphs,
   for which Codicons has no product identity.
4. Small CSS rules may be manually adapted into named Prisena selectors:
   title left/center/right proportions, Command Center bounds, drag/no-drag,
   text truncation, row/twistie/indent grammar, neutral list state, compact Tab
   sizing, and Action-overlay geometry. Whole upstream selector trees are not
   copied.
5. If a future SQL decision adopts Monaco, it must use the published
   `monaco-editor` package behind the existing SQL-editor seam. This decision
   does not adopt Monaco and never permits imports from Code-OSS's internal
   `src/vs/editor/**` tree.

The following are prohibited dependencies or vendored implementations:

- TypeScript under `src/vs/workbench/**`;
- `src/vs/platform/**` DI, menu, context-key, theme, keybinding, Quick Input,
  notification, or service registries;
- the internal List, Tree, Table, SplitView, Sash, Scrollable, DnD, and editor
  group component stacks under `src/vs/base/**`;
- VS Code's theme parser/include resolver or generated Codicon registry;
- Microsoft product logos, Visual Studio Code branding, and Seti icon assets;
  and
- any upstream implementation that bypasses Prisena's reducer, typed action,
  route-validation, native-picker, i18n, or ARIA seams.

Every actual copied or adapted artifact must retain its applicable license and
attribution in [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md). A
Code-OSS upgrade requires a manifest diff, license review, visual regression,
and revalidation of every local adapter; it is not an automatic dependency
bump.

## Consequences

Prisena gains exact upstream icon geometry and a traceable theme/layout source
without becoming a Code-OSS fork. Callers remain coupled to small local React
interfaces rather than icon class names or Workbench services. The dependency
and attribution surface grows by one exact Codicons package.

Upstream visual drift is deliberate and reviewable: the pinned manifest makes
it possible to compare a later VS Code version without silently changing
Prisena. Local target identity, semantic evidence color, focus requirements,
and macOS-native chrome may continue to differ where product meaning requires
it.

## Rejected alternatives

- **Embed or transplant the complete Code-OSS Workbench.** Rejected because it
  imports a second application architecture and ownership model rather than a
  UI library.
- **Copy individual Workbench TypeScript controls.** Rejected because even the
  apparently small controls depend on internal services, global registries,
  and non-React lifecycle contracts.
- **Keep all visual assets hand-drawn.** Rejected after owner review because
  it creates avoidable icon and metric drift from the accepted reference.
- **Vendor the generated Codicon registry/font from the Code-OSS tree.**
  Rejected in favor of the maintained, exact official package used by the
  pinned upstream version.
- **Continuously follow Code-OSS `main`.** Rejected because it destroys the
  reproducible reference and turns visual changes into unreviewed drift.

