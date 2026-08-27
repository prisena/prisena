import { Fragment } from "react";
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

export function SortingDirectionLabel({ value }: { value: string }) {
  const keys = value.split(/\s*,\s*/).map((entry) => {
    const match = /^(.*?)\s+(ASC|DESC)(?:\s+NULLS\s+(FIRST|LAST))?$/.exec(entry);
    if (!match || !match[1]) return null;
    return {
      field: match[1],
      direction: match[2] as "ASC" | "DESC",
      nullPlacement: match[3] as "FIRST" | "LAST" | undefined,
    };
  });
  if (keys.some((key) => key === null)) {
    return (
      <code className="sorting-direction-label__raw" title={value}>
        {value}
      </code>
    );
  }

  return (
    <span className="sorting-direction-label" title={value}>
      <span className="visually-hidden">{value}</span>
      <span className="sorting-direction-label__visual" aria-hidden="true">
        {keys.map((key, index) => key && (
          <span className="sorting-direction-label__key" key={`${key.field}-${index}`}>
            <code className="sorting-direction-label__field">
              <BreakableIdentifier name={key.field} />
            </code>
            {/* Direction, null placement and the comma after them travel as one
              * wrap unit, leaving the key exactly one place to break: after the
              * name. Splitting the marks would put "where the nulls go" under a
              * key it no longer names, and a comma allowed to wrap alone would
              * strand the punctuation of the line above on a line of its own. */}
            <span className="sorting-direction-label__marks">
              <span
                className={`sorting-direction-label__direction is-${key.direction.toLowerCase()}`}
              >
                <SortDirectionGlyph direction={key.direction} />
                <span>{key.direction}</span>
              </span>
              {key.nullPlacement && (
                <span
                  className={`sorting-direction-label__nulls is-${key.nullPlacement.toLowerCase()}`}
                  title={`NULLS ${key.nullPlacement}`}
                >
                  <NullPlacementGlyph placement={key.nullPlacement} />
                  <span>{key.nullPlacement}</span>
                </span>
              )}
              {index < keys.length - 1 && (
                <span className="sorting-direction-label__separator">,</span>
              )}
            </span>
          </span>
        ))}
      </span>
    </span>
  );
}

