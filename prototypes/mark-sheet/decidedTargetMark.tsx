import type { CSSProperties, ReactNode } from "react";

/**
 * The Target Icon as ADR-0076 and its amendment decide it.
 *
 * Scheme A: a filled block with the two-letter mnemonic knocked out in the
 * surface colour, so identity survives on a channel that monochrome,
 * forced-colors and colour-vision deficiency all leave intact — which a hue
 * alone does not.
 *
 * The block is dropped at the compact-12 profile. Measured, two letters inside a
 * 12px block get a 3.92px cap height against a working floor near 7px; bare
 * monospace letters at the same size get 7.97px. ADR-0075 already requires an
 * explicit rendition per Render Profile and forbids implicit cross-profile
 * scaling, so this is the contract working as intended rather than an exception
 * to it: the container appears only where it is affordable.
 */
export type TargetProfileSize = 12 | 16 | 24 | 32;

const SANS = '-apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif';
const MONO = "ui-monospace, SFMono-Regular, Menlo, monospace";

export function DecidedTargetMark({
  mnemonic,
  fill,
  surface,
  size,
}: {
  mnemonic: string;
  /** The rendered value for this surface, already derived from the seed. */
  fill: string;
  /** The surface the mnemonic is knocked out in; unused at compact-12. */
  surface: string;
  size: TargetProfileSize;
}): ReactNode {
  const bare = size <= 12;
  // Largest size whose advance fits the available box; mono is the narrower
  // face, which is what makes the bare profile clear the floor at all.
  const font = bare ? MONO : SANS;
  const advance = bare ? 0.6 : 0.63;
  const inner = bare ? size : size - size * 0.26;
  const fontSize = Math.min(inner / (mnemonic.length * advance), inner / 0.72);

  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      aria-hidden="true"
      focusable="false"
      style={{ display: "block" } as CSSProperties}
    >
      {bare ? null : (
        <rect
          x={size * 0.04}
          y={size * 0.04}
          width={size * 0.92}
          height={size * 0.92}
          rx={size * 0.21}
          fill={fill}
        />
      )}
      <text
        x={size / 2}
        y={size / 2}
        fill={bare ? fill : surface}
        fontFamily={font}
        fontSize={fontSize.toFixed(2)}
        fontWeight={700}
        letterSpacing={bare ? "-0.06em" : "-0.02em"}
        textAnchor="middle"
        dominantBaseline="central"
      >
        {mnemonic}
      </text>
    </svg>
  );
}
