import type { CSSProperties, ReactNode } from "react";

/**
 * The Target Icon: a framed two-letter mnemonic.
 *
 * The mnemonic carries identity, because hue alone does not — with colour
 * removed the fourteen targets are otherwise indistinguishable. The container is
 * an outlined frame rather than a solid fill: a column of solid blocks reads as
 * heavy in a dense tree, and the frame keeps the mark quiet enough to sit in a
 * long list while still enclosing the letters.
 *
 * Both the frame and the letters take the identity colour, so one derived value
 * governs the whole mark. That makes contrast matter more than it did for a
 * fill — a 1px stroke has far less area to be seen by than a 16px block — which
 * is why the derivation targets a higher floor for this form.
 *
 * The letters are medium, not bold. Bold was the first choice and read heavy in
 * a tab strip; measured at the three sizes the product renders, the difference
 * is 67 ink pixels against 63 at 13px and 110 against 96 at 16px. Worth knowing
 * before tuning this further: `ui-monospace` resolves to SF Mono here, which
 * carries regular and bold and nothing between, so 400 and 500 rasterise
 * identically and so do 600 and 700. The choice is binary on this platform, and
 * 500 states the intent for a face that does have a medium.
 *
 * The frame is dropped at the compact-12 profile. Measured, two letters inside a
 * framed 12px box get a 4.98px cap height against a working floor near 7px; bare
 * monospace letters at the same size get 7.97px. ADR-0094 already requires an
 * explicit rendition per Render Profile and forbids implicit cross-profile
 * scaling, so this is the contract working as intended rather than an exception
 * to it: the container appears only where it is affordable.
 */
export type TargetProfileSize = 12 | 16 | 24 | 32;

const MONO = "ui-monospace, SFMono-Regular, Menlo, monospace";

export function DecidedTargetMark({
  mnemonic,
  fill,
  size,
}: {
  mnemonic: string;
  /** The rendered value for this surface, already derived from the seed. */
  fill: string;
  size: TargetProfileSize;
}): ReactNode {
  const bare = size <= 12;
  // Monospace throughout: it is the narrower face, which is what lets two
  // letters clear the floor inside a frame at 16px and bare at 12px.
  const stroke = Math.max(1, size * 0.075);
  const inner = bare ? size : size - stroke * 2 - size * 0.09;

  // The framed form sets its letters smaller and looser than the bare one.
  //
  // Filling the frame edge to edge made the mark read heavy in a tab strip,
  // which is the surface carrying the most of them at once; 15% off the letters
  // and spacing back from -0.06em takes 96 ink pixels to 81 at 16px and gives
  // the glyphs air inside the container.
  //
  // It applies only where there is a container to leave air in. Measured at the
  // compact-12 profile, the same reduction takes cap height from 9px to 7px,
  // which is the floor this decision was already sitting on — and 12px has no
  // frame to be crowded by, so the crowding it fixes does not exist there.
  // Per-profile renditions exist so one size's compromise is not imposed on
  // another.
  const letterScale = bare ? 1 : 0.85;
  const tracking = bare ? "-0.06em" : "-0.01em";
  const fontSize = Math.min(inner / (mnemonic.length * 0.6), inner / 0.72) * letterScale;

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
          x={stroke / 2}
          y={stroke / 2}
          width={size - stroke}
          height={size - stroke}
          rx={size * 0.22}
          fill="none"
          stroke={fill}
          strokeWidth={stroke}
          vectorEffect="non-scaling-stroke"
        />
      )}
      <text
        x={size / 2}
        y={size / 2}
        fill={fill}
        fontFamily={MONO}
        fontSize={fontSize.toFixed(2)}
        fontWeight={500}
        letterSpacing={tracking}
        textAnchor="middle"
        dominantBaseline="central"
      >
        {mnemonic}
      </text>
    </svg>
  );
}
