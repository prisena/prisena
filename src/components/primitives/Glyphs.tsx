/**
 * The product's own hand-drawn marks, in one place.
 *
 * These are deliberately *not* `WorkbenchIcon` entries. That module adapts the
 * pinned Codicons font, and a Codicon renders as a `<span>` carrying a glyph in
 * a font — it cannot take the `fill`/`stroke` treatment these marks depend on,
 * cannot swap its path between two states, and cannot sit at 37px inside an
 * accent tile without looking like a different family. Each one below exists
 * because a font glyph could not do its job.
 *
 * What they share with `WorkbenchIcon` is the rule that matters: a mark lives
 * in exactly one module. A warning triangle drawn privately at the bottom of
 * two different views is two marks that only look like one until someone
 * adjusts a stroke width.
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

/** A document. Sized up into the empty-state tile, where a font glyph blurs. */
export function FileGlyph() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M6 2.5h8l4 4V21.5H6z" />
      <path d="M14 2.5v4h4M9 11.5h6M9 15h6M9 18.5h4" />
    </svg>
  );
}

/** A folder, drawn to sit beside {@link FileGlyph} at the same weight. */
export function FolderGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M1.5 4.25h5l1.3 1.5h6.7v6.5a1.5 1.5 0 0 1-1.5 1.5H3a1.5 1.5 0 0 1-1.5-1.5v-8Z" />
      <path d="M1.5 5.75v-2A1.5 1.5 0 0 1 3 2.25h3l1.3 1.5H13a1.5 1.5 0 0 1 1.5 1.5v.5" />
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
