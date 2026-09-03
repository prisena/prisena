import { storageMarkSvg } from "./storageMarkAdapter";
/**
 * The product's own hand-drawn marks, in one place.
 *
 * These are deliberately *not* `WorkbenchIcon` entries. That module adapts the
 * pinned Codicons font, and a Codicon renders as a `<span>` carrying a glyph in
 * a font — it cannot take the `fill`/`stroke` treatment these marks depend on,
 * cannot swap its path between two states, and cannot survive being drawn at
 * seven pixels. Each one below carries the reason a font glyph could not do its
 * job; a mark that cannot state one belongs in `WorkbenchIcon`.
 *
 * What they share with `WorkbenchIcon` is the rule that matters: a mark lives
 * in exactly one module. A warning triangle drawn privately at the bottom of
 * two different views is two marks that only look like one until someone
 * adjusts a stroke width. The Plan Map kept a second, undocumented module of
 * its own until these five moved here.
 *
 * None of them declares a size or a stroke. `tokens.css` gives every bare
 * `<svg>` 16px and the shared stroke treatment, which is what lets a caller
 * add one of these anywhere and get a mark rather than a 300×150 box — and why
 * a per-site rule here overrides rather than supplies. Do not add
 * `.workbench-icon`: at (0,1,1) it outranks the single-class rules four call
 * sites use to resize these, and they would all snap back to 16px.
 */

/** A hazard mark. Paired with `role="alert"` copy; never the only signal. */
export function WarningGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 1.8 15 14H1z" />
      <path d="M8 5.4v4.3M8 12.1v.1" />
    </svg>
  );
}

/**
 * A disclosure marker that redraws rather than rotates.
 *
 * A rotated chevron animates through a diagonal; these two paths are each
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
    <svg className={className} viewBox="0 0 16 16" aria-hidden="true">
      <path d={expanded ? "m4.5 6.5 3.5 3 3.5-3" : "m6.5 4.5 3 3.5-3 3.5"} />
    </svg>
  );
}

/**
 * A chevron that does rotate — the caller's CSS turns it when its menu opens,
 * so it must stay one path.
 */
export function MenuChevronGlyph({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 16 16" aria-hidden="true">
      <path d="m4.5 6.5 3.5 3 3.5-3" />
    </svg>
  );
}

/**
 * A magnifier, for the Plan Map's search field and for the count of matches
 * hidden inside a collapsed node.
 *
 * The second site draws it at seven pixels, beside an 11px monospace count. A
 * font glyph at that size is a smudge; two strokes still read as a lens. That
 * is the whole reason this is not `WorkbenchIcon name="search"`, and it is why
 * both sites share it rather than one taking the Codicon — a concept with two
 * marks is the thing this module exists to prevent.
 */
export function SearchGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="7" cy="7" r="4" />
      <path d="m10 10 3 3" />
    </svg>
  );
}

/**
 * Collapse-all: three rules narrowing to a point.
 *
 * The Codicon pair for this (`collapse-all`/`expand-all`) draws folder
 * chevrons, which read as "close these directories" beside a tree of query
 * operators that are not files.
 */
export function CollapseGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M3 5h10M5 8h6M7 11h2" />
    </svg>
  );
}

/** Expand-all, the plus that {@link CollapseGlyph} narrows away from. */
export function ExpandGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M7 3h2v10H7zM3 7h10v2H3z" />
    </svg>
  );
}

/** Fit-to-width: four corners closing on the content between them. */
export function FitGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M6 3H3v3M10 3h3v3M6 13H3v-3M10 13h3v-3" />
    </svg>
  );
}

/**
 * One Plan operator: a node box with its two summary lines.
 *
 * It sits inside an accent tile that tints and outlines it, so it has to be a
 * shape the tile can colour with `currentColor` at 14px and again at whatever
 * size the Node Inspector's header uses.
 */
export function OperatorGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="2.5" y="3" width="11" height="10" rx="2" />
      <path d="M5 6h6M5 9h4" />
    </svg>
  );
}

/**
 * Which way a sort key runs. The arrow swaps its path rather than rotating,
 * so both directions keep the same head shape.
 */
export function SortDirectionGlyph({ direction }: { direction: "ASC" | "DESC" }) {
  return (
    <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
      {direction === "ASC"
        ? <path d="M6 10V2m0 0L3.25 4.75M6 2l2.75 2.75" />
        : <path d="M6 2v8m0 0l-2.75-2.75M6 10l2.75-2.75" />}
    </svg>
  );
}

/**
 * Where nulls land in that order: a lone dot above or below the run of
 * values. The geometry is computed, which no font glyph can be.
 */
export function NullPlacementGlyph({
  placement,
}: {
  placement: "FIRST" | "LAST";
}) {
  const nullY = placement === "FIRST" ? 2.5 : 9.5;
  const valueY = placement === "FIRST" ? 8 : 4;
  return (
    <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <circle cx="3" cy={nullY} r="1.35" />
      <path d={`M6 ${valueY}h4M6 ${valueY + 2}h3`} />
    </svg>
  );
}

/**
 * The three appearance modes, as one shape each.
 *
 * Dark is a filled crescent and the other two are strokes, so the set cannot
 * come from a font: `.appearance-glyph .is-filled` colours the moon while its
 * siblings stay outlines.
 */
export function AppearanceGlyph({ mode }: { mode: "system" | "dark" | "light" }) {
  if (mode === "system") {
    return (
      <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
        <rect x="2.3" y="3" width="11.4" height="8" rx="1.2" />
        <path d="M6 13h4M8 11v2" />
      </svg>
    );
  }

  return mode === "dark" ? (
    <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
      <path className="is-filled" d="M12.8 10.5A5.7 5.7 0 0 1 5.5 3.2 5.4 5.4 0 1 0 12.8 10.5Z" />
    </svg>
  ) : (
    <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="8" cy="8" r="2.7" />
      <path d="M8 1.4v1.4M8 13.2v1.4M1.4 8h1.4M13.2 8h1.4M3.3 3.3l1 1M11.7 11.7l1 1M12.7 3.3l-1 1M4.3 11.7l-1 1" />
    </svg>
  );
}

/**
 * One compiled storage mark, injected from the registry.
 *
 * It lives here because the Shell's visual contract allows hand-drawn SVG in
 * three modules and no others, and that rule is right for the same reason the
 * registry exists: a drawing loose in a feature file is a drawing nothing
 * governs. What changed is only where the geometry comes from — the compiler,
 * rather than a shape typed into this file.
 *
 * The colour is not set here. ADR-0093 gives storage one token per namespace,
 * so the caller carries it and the mark inherits `currentColor`.
 */
export function StorageMark({ markId }: { markId: string }) {
  const svg = storageMarkSvg(markId);
  if (!svg) return null;
  return (
    <svg
      className="storage-summary-evidence__icon"
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
