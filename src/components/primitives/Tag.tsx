import type { ReactNode } from "react";

export type TagTone = "neutral" | "positive" | "accent" | "warning";

/**
 * One short state, bounded by its own box.
 *
 * The label lives in its own element because `.tag` is a flex container, and
 * `text-overflow` has nothing to act on there — a raw text node becomes an
 * anonymous flex item that no ellipsis rule can reach. Giving the words a block
 * of their own is what makes the tag's 180px bound real: before it, a long
 * reading drew straight through its own background and pushed the band holding
 * it past the pane.
 *
 * A tag is for a short state, so no hover reading is added here: a tooltip on
 * every `APPEND` and `PARQUET` would be noise. A caller whose label can
 * genuinely run long passes `title` itself, the same way this codebase's table
 * cells already do — and a reading that needs a sentence belongs in a boundary
 * account rather than in a tag.
 */
export function Tag({
  children,
  tone = "neutral",
  title,
}: {
  children: ReactNode;
  tone?: TagTone;
  /** The full words, for a label the caller knows can outrun the bound. */
  title?: string;
}) {
  return (
    <span className={`tag tag--${tone}`} title={title}>
      <span className="tag__label">{children}</span>
    </span>
  );
}
