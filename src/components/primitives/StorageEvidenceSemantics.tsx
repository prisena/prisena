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
            {index > 0 && <span className="sorting-direction-label__separator">,</span>}
            <code className="sorting-direction-label__field">{key.field}</code>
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
          </span>
        ))}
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

function NullPlacementGlyph({ placement }: { placement: "FIRST" | "LAST" }) {
  const nullY = placement === "FIRST" ? 2.5 : 9.5;
  const valueY = placement === "FIRST" ? 8 : 4;
  return (
    <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <circle cx="3" cy={nullY} r="1.35" />
      <path d={`M6 ${valueY}h4M6 ${valueY + 2}h3`} />
    </svg>
  );
}
