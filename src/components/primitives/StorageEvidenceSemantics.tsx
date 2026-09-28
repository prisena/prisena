import { Fragment } from "react";
import { useI18n } from "../../i18n";
import type { DocumentSortKey } from "../../types";
import { NullPlacementGlyph, SortDirectionGlyph } from "./Glyphs";

export type CompressionRatioBand =
  | "unavailable"
  | "below-one"
  | "low"
  | "moderate"
  | "elevated"
  | "high";

/**
 * Stable presentation bands for compression ratios. These are observational
 * ranges, not health or quality states, so callers must not map them to status
 * semantics.
 */
export function compressionRatioBand(ratio: number | null): CompressionRatioBand {
  if (ratio === null || !Number.isFinite(ratio) || ratio <= 0) return "unavailable";
  if (ratio < 1) return "below-one";
  if (ratio < 1.5) return "low";
  if (ratio < 3) return "moderate";
  if (ratio < 6) return "elevated";
  return "high";
}

/**
 * A compression ratio as two readings of one fact: the factor (`3.21×`) and
 * the band it falls in, a small bar in the band's colour. Flattening the
 * ratio to its number drops the reading a reader takes in at a glance.
 */
export function CompressionRatioIndicator({
  ratio,
  value,
}: {
  ratio: number | null;
  /** The authoritative, already-formatted presentation value. */
  value: string;
}) {
  const band = compressionRatioBand(ratio);
  return (
    <span
      className={`compression-ratio-indicator compression-ratio-indicator--${band}`}
      data-ratio-band={band}
      title={value}
    >
      <i className="compression-ratio-indicator__mark" aria-hidden="true" />
      <span>{value}</span>
    </span>
  );
}

/**
 * A column name that may break after its underscores and nowhere else.
 *
 * A name too long for the width it is given has to break somewhere, and left to
 * the browser it breaks mid-token: `dropoff_locatio` over `n_borough_id` reads
 * as two things that are not words. The underscores in a snake_case identifier
 * are the seams the author already put there, so `<wbr>` offers those and only
 * those. Where the name fits, nothing here has any effect — a break opportunity
 * is an offer, not a break — and the surface that keeps this label on one line
 * declines all of them through `white-space: nowrap`.
 */
function BreakableIdentifier({ name }: { name: string }) {
  const segments = name.split("_");
  return (
    <>
      {segments.map((segment, index) => (
        // Positional keys because the segments of one identifier can repeat and
        // never reorder — `pickup_at_at` is two distinct `at`s in fixed places.
        <Fragment key={index}>
          {segment}
          {/* The underscore leads the break, not follows it: a line ending in
            * `dropoff_` says a continuation is coming, where one ending in
            * `dropoff` looks like the whole name. */}
          {index < segments.length - 1 && "_"}
          {index < segments.length - 1 && <wbr />}
        </Fragment>
      ))}
    </>
  );
}

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * A sort order in its SQL notation, `pickup_at ASC NULLS LAST, fare DESC`:
 * the label's accessible name and tooltip, and what a table sorts and
 * filters it by. The notation is the one the order's keys state, not copy.
 */
export function sortOrderText(keys: readonly DocumentSortKey[], t: Translate): string {
  return keys.map((key) => [
    key.column,
    t(key.direction === "descending" ? "document.sortDescending" : "document.sortAscending"),
    ...(key.nulls === undefined
      ? []
      : [t(key.nulls === "first" ? "document.sortNullsFirst" : "document.sortNullsLast")]),
  ].join(" ")).join(", ");
}

/**
 * A declared sort order, key by key: the column as written, then the way it
 * runs (`ASC` or `DESC`, each its own drawing in its own colour) and, when the
 * source states it, where its nulls land. The Adapter states each key's parts
 * as typed facts, so nothing here parses the notation back out of text.
 */
export function SortingDirectionLabel({ keys }: { keys: readonly DocumentSortKey[] }) {
  const { t } = useI18n();
  const value = sortOrderText(keys, t);
  return (
    <span className="sorting-direction-label" title={value}>
      <span className="visually-hidden">{value}</span>
      <span className="sorting-direction-label__visual" aria-hidden="true">
        {keys.map((key, index) => {
          const descending = key.direction === "descending";
          return (
            <span className="sorting-direction-label__key" key={`${key.column}-${index}`}>
              <code className="sorting-direction-label__field">
                <BreakableIdentifier name={key.column} />
              </code>
              {/* Direction, null placement and the comma after them travel as one
                * wrap unit, leaving the key exactly one place to break: after the
                * name. Splitting the marks would put "where the nulls go" under a
                * key it no longer names, and a comma allowed to wrap alone would
                * strand the punctuation of the line above on a line of its own. */}
              <span className="sorting-direction-label__marks">
                <span className={`sorting-direction-label__direction ${descending ? "is-desc" : "is-asc"}`}>
                  <SortDirectionGlyph direction={descending ? "DESC" : "ASC"} />
                  <span>{t(descending ? "document.sortDescending" : "document.sortAscending")}</span>
                </span>
                {key.nulls !== undefined && (
                  <span
                    className={`sorting-direction-label__nulls is-${key.nulls}`}
                    title={t(key.nulls === "first" ? "document.sortNullsFirst" : "document.sortNullsLast")}
                  >
                    <NullPlacementGlyph placement={key.nulls === "first" ? "FIRST" : "LAST"} />
                    <span>{t(key.nulls === "first" ? "document.sortNullsFirstShort" : "document.sortNullsLastShort")}</span>
                  </span>
                )}
                {index < keys.length - 1 && (
                  <span className="sorting-direction-label__separator">,</span>
                )}
              </span>
            </span>
          );
        })}
      </span>
    </span>
  );
}
