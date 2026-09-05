import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS } from "../../generated/semanticMarks";

/**
 * The Shell's icon names.
 *
 * Derived from the registry's binding table rather than declared here, so a
 * name exists exactly when `design/icon-system/bindings/workbench.json` binds
 * it to a mark (ADR-0105). Adding an icon is a registry edit followed by
 * `bun run marks:write`, never an entry in this file; a name nothing binds
 * fails to type-check at the call site.
 */
export type WorkbenchIconName = keyof typeof WORKBENCH_ICON_BINDINGS;

/**
 * Prisena's one seam for a Shell icon, over the compiled Semantic Mark
 * Registry and, through it, the pinned VS Code Codicons package.
 *
 * ADR-0032 made this the seam a caller asks for a mark through, and ADR-0098
 * kept it: every call site still passes a name. What sits behind the name is
 * now entirely the registry — a Target or Structure mark's authored drawing,
 * or a Workbench mark whose `standard` rendition is a provider Codicon
 * (ADR-0105). This file holds no table of its own, so the drawing a name
 * resolves to cannot drift from the source graph that owns it, which is the
 * drift the registry was built to prevent and which one earlier version of
 * this file had recreated a commit after building it.
 *
 * An authored drawing is injected as markup because the catalog stores SVG,
 * which is what an optically authored source graph should store. It is not
 * arbitrary: the compiler refuses to publish a rendition containing a script
 * element, an event handler, an external reference or an entity declaration,
 * and that rule was verified by putting a script tag in a source file and
 * watching the build stop. Every string reaching here passed that gate at
 * build time and is a constant in the bundle.
 */
export function WorkbenchIcon({ name }: { name: WorkbenchIconName }) {
  const rendition = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]]?.renditions.standard;

  if (rendition?.kind === "provider") {
    // The compiler admits no provider but the pinned Codicons, and no Codicon
    // the package does not ship.
    return (
      <span
        className={`workbench-icon codicon codicon-${rendition.name}`}
        aria-hidden="true"
      />
    );
  }
  if (rendition?.kind === "authored") {
    return (
      <svg
        className={`workbench-icon workbench-icon--${name}`}
        viewBox={rendition.viewBox}
        aria-hidden="true"
        focusable="false"
        dangerouslySetInnerHTML={{
          __html: rendition.svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, ""),
        }}
      />
    );
  }

  // Unreachable through the type: every bound name has a `standard` rendition,
  // because the compiler refuses to publish a catalog where one is missing. It
  // stays for a hand-edited catalog, and draws a bare document rather than
  // nothing — deliberately without an interior, because this branch used to
  // be Parquet's drawing, so any unmapped name once rendered as a Parquet file
  // rather than as something unrecognised.
  return (
    <svg
      className={`workbench-icon workbench-icon--${name}`}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
    >
      <g fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.25">
        <path d="M4 2.5h5l3 3v8H4zM9 2.5v3h3" />
      </g>
    </svg>
  );
}
