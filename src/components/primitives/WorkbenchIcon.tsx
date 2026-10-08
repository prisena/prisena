import {
  SEMANTIC_MARK_BY_ID,
  WORKBENCH_ICON_BINDINGS,
  type SemanticMarkRendition,
} from "../../generated/semanticMarks";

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
export function WorkbenchIcon({ name, variant }: {
  name: WorkbenchIconName;
  /**
   * A named state of the bound mark — a layout part hidden is the part's `off`
   * variant, never a second name (ADR-0105). The compiler gives every declared
   * variant a rendition, so a state draws exactly as the registry has it.
   */
  variant?: string;
}) {
  const mark = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]];
  const rendition = variant ? mark?.variants?.[variant]?.standard : mark?.renditions.standard;
  if (rendition) return <StandardRendition rendition={rendition} modifier={`workbench-icon--${name}`} />;

  // Unreachable through the type: every bound name has a `standard` rendition,
  // because the compiler refuses to publish a catalog where one is missing. It
  // stays for a hand-edited catalog or a variant the mark never declared (the
  // Shell's contract test pins the variants it asks for), and draws a bare
  // document rather than nothing — deliberately without an interior, because
  // this branch used to be Parquet's drawing, so any unmapped name once
  // rendered as a Parquet file rather than as something unrecognised.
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

/**
 * A registry mark named by its Semantic Mark ID rather than by a Shell name,
 * drawn from its `standard` rendition through the same path as `WorkbenchIcon`.
 *
 * This is how the Inspection Document's classified marks reach the screen:
 * ADR-0098 has Format Adapters "classify typed native facts into Semantic
 * Mark IDs before presentation", and a Page kind's Structure mark or a field's
 * cardinality companion arrives as that id. An id the catalog does not hold,
 * or a mark with no `standard` rendition (a Storage mark, drawn by
 * `StorageMark` at its own profile), draws nothing rather than a guess.
 */
export function MarkIcon({ id }: { id: string }) {
  const mark = Object.hasOwn(SEMANTIC_MARK_BY_ID, id) ? SEMANTIC_MARK_BY_ID[id] : undefined;
  const rendition = mark?.renditions.standard;
  if (!rendition) return null;
  return <StandardRendition rendition={rendition} modifier={`semantic-mark--${id.replaceAll(".", "-")}`} />;
}

/** One `standard` rendition: the pinned Codicon it names, or its authored drawing. */
function StandardRendition({ rendition, modifier }: {
  rendition: SemanticMarkRendition;
  /** A class naming what was drawn, beside the shared `.workbench-icon`. */
  modifier: string;
}) {
  if (rendition.kind === "provider") {
    // The compiler admits no provider but the pinned Codicons, and no Codicon
    // the package does not ship.
    return (
      <span
        className={`workbench-icon codicon codicon-${rendition.name}`}
        aria-hidden="true"
      />
    );
  }
  return (
    <svg
      className={`workbench-icon ${modifier}`}
      viewBox={rendition.viewBox}
      aria-hidden="true"
      focusable="false"
      dangerouslySetInnerHTML={{
        __html: rendition.svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, ""),
      }}
    />
  );
}
