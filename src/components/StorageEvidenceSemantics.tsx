export type CompressionRatioBand =
  | "unavailable"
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

export function SortingDirectionLabel({ value }: { value: string }) {
  const match = /^(.*?)(\s+)(ASC|DESC)$/.exec(value);
  if (!match || !match[1]) {
    return (
      <code className="sorting-direction-label__raw" title={value}>
        {value}
      </code>
    );
  }

  const field = match[1];
  const direction = match[3] as "ASC" | "DESC";
  return (
    <span className="sorting-direction-label" title={value}>
      <span className="visually-hidden">{value}</span>
      <span className="sorting-direction-label__visual" aria-hidden="true">
        <code className="sorting-direction-label__field">{field}</code>
        <span
          className={`sorting-direction-label__direction is-${direction.toLowerCase()}`}
        >
          <SortDirectionGlyph direction={direction} />
          <span>{direction}</span>
        </span>
      </span>
    </span>
  );
}

function SortDirectionGlyph({ direction }: { direction: "ASC" | "DESC" }) {
  return (
    <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
      {direction === "ASC"
        ? <path d="M6 10V2m0 0L3.25 4.75M6 2l2.75 2.75" />
        : <path d="M6 2v8m0 0l-2.75-2.75M6 10l2.75-2.75" />}
    </svg>
  );
}
