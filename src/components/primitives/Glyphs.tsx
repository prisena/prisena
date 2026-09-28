import { SEMANTIC_MARK_BY_ID } from "../../generated/semanticMarks";
import { storageMarkSvg } from "./storageMarkAdapter";
/**
 * The product's own hand-drawn marks, in one place.
 *
 * These are deliberately *not* `WorkbenchIcon` entries. That module adapts the
 * pinned Codicons font, and a Codicon renders as a `<span>` carrying a glyph in
 * a font — it cannot take the `fill`/`stroke` treatment these marks depend on,
 * cannot swap its path between two states, and cannot survive being drawn at
 * seven pixels. Each mark's reason for not being a font glyph is recorded with
 * it in the registry, under `design/icon-system/marks/workbench/` (ADR-0105);
 * a mark that cannot state one belongs in `WorkbenchIcon`.
 *
 * Since ADR-0105 the geometry lives there and not here. This file decides only
 * the element a mark is drawn in, the class it carries and which of its states
 * to draw — a disclosure expanded, a sort descending, the dark appearance — and
 * reads the rendition from the compiled catalog. That is what makes the
 * registry the one place an icon is changed: redraw the file, run
 * `bun run marks:write`, and every surface below follows.
 *
 * What they share with `WorkbenchIcon` is the rule that matters: a mark lives
 * in exactly one module. A warning triangle drawn privately at the bottom of
 * two different views is two marks that only look like one until someone
 * adjusts a stroke width. The Plan Map kept a second, undocumented module of
 * its own until these moved here.
 *
 * None of them declares a size or a stroke. `tokens.css` gives every bare
 * `<svg>` 16px and the shared stroke treatment, which is what lets a caller
 * add one of these anywhere and get a mark rather than a 300×150 box — and why
 * a per-site rule here overrides rather than supplies. The authored file
 * carries the same treatment on its own root so it stands alone in the
 * specimen catalog; here the root is the element below, and the surface's CSS
 * governs. Do not add `.workbench-icon`: at (0,1,1) it outranks the
 * single-class rules four call sites use to resize these, and they would all
 * snap back to 16px.
 */

/** One compiled Workbench mark, or one of its states, in a bare `<svg>`. */
function CompiledGlyph({
  id,
  variant,
  className,
}: {
  id: string;
  /** A named state of the mark; absent draws the default rendition. */
  variant?: string;
  className?: string;
}) {
  const mark = SEMANTIC_MARK_BY_ID[id];
  const rendition = variant ? mark?.variants?.[variant]?.standard : mark?.renditions.standard;
  // A Workbench mark this seam cannot draw is a build-time mistake surfacing
  // at runtime — the compiler refuses to publish a state with no rendition —
  // so draw nothing rather than something wrong.
  if (rendition?.kind !== "authored") return null;
  return (
    <svg
      className={className}
      viewBox={rendition.viewBox}
      aria-hidden="true"
      dangerouslySetInnerHTML={{
        __html: rendition.svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, ""),
      }}
    />
  );
}

/** A hazard mark. Paired with `role="alert"` copy; never the only signal. */
export function WarningGlyph() {
  return <CompiledGlyph id="workbench.warning" />;
}

/**
 * A disclosure marker that redraws rather than rotates.
 *
 * A rotated chevron animates through a diagonal; the two states are each
 * drawn square to the axis, which is what the surrounding chrome does.
 */
export function DisclosureGlyph({
  expanded,
  className,
}: {
  expanded: boolean;
  className?: string;
}) {
  return (
    <CompiledGlyph
      id="workbench.disclosure"
      variant={expanded ? "expanded" : undefined}
      className={className}
    />
  );
}

/**
 * A magnifier, for the Plan Map's search field and for the count of matches
 * hidden inside a collapsed node, where it is drawn at seven pixels. Both
 * sites share it rather than one taking the Codicon — a concept with two
 * marks is the thing this module exists to prevent.
 */
export function SearchGlyph() {
  return <CompiledGlyph id="workbench.find" />;
}

/** Collapse-all: three rules narrowing to a point. */
export function CollapseGlyph() {
  return <CompiledGlyph id="workbench.collapse-all" />;
}

/** Expand-all, the plus that {@link CollapseGlyph} narrows away from. */
export function ExpandGlyph() {
  return <CompiledGlyph id="workbench.expand-all" />;
}

/** Fit-to-width: four corners closing on the content between them. */
export function FitGlyph() {
  return <CompiledGlyph id="workbench.fit-width" />;
}

/**
 * One Plan operator: a node box with its two summary lines, inside an accent
 * tile that tints and outlines it with `currentColor`.
 */
export function OperatorGlyph() {
  return <CompiledGlyph id="workbench.plan-operator" />;
}

/** Which way a sort key runs. Each direction is its own drawing, so both keep the same head shape. */
export function SortDirectionGlyph({ direction }: { direction: "ASC" | "DESC" }) {
  return (
    <CompiledGlyph
      id="workbench.sort-direction"
      variant={direction === "DESC" ? "descending" : undefined}
    />
  );
}

/** Where nulls land in that order: a lone dot above or below the run of values. */
export function NullPlacementGlyph({
  placement,
}: {
  placement: "FIRST" | "LAST";
}) {
  return (
    <CompiledGlyph
      id="workbench.null-placement"
      variant={placement === "LAST" ? "last" : undefined}
    />
  );
}

/**
 * The three appearance modes, as one shape each.
 *
 * Dark is a filled crescent and the other two are strokes, so the set cannot
 * come from a font; the crescent's rendition carries its own fill.
 */
export function AppearanceGlyph({ mode }: { mode: "system" | "dark" | "light" }) {
  return (
    <CompiledGlyph
      id="workbench.appearance"
      variant={mode === "system" ? undefined : mode}
      className="appearance-glyph"
    />
  );
}

/**
 * One compiled storage mark, injected from the registry at its `compact-16`
 * profile — the size the schema table's tags drew it, and the size the
 * Inspection Document's marked type, codec and encoding values draw it now.
 *
 * It lives here because the Shell's visual contract allows hand-drawn SVG in
 * three modules and no others, and that rule is right for the same reason the
 * registry exists: a drawing loose in a feature file is a drawing nothing
 * governs.
 *
 * The caller carries the registry-owned colour and the mark inherits it.
 */
export function StorageMark({ markId, className = "storage-mark" }: { markId: string; className?: string }) {
  const svg = storageMarkSvg(markId);
  if (!svg) return null;
  return (
    <svg
      className={className}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
