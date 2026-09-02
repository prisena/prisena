import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";
import { difference, rasteriseProbe, readyForProbes } from "./raster";

// Does the structure set need a compact rendition, or is one drawing at four
// sizes genuinely enough?
//
// The useful question is not "does this glyph look worse small" — everything
// does — but "does the shrinking destroy a distinction the larger size makes".
// So every pair is compared at 32px and again at 12px, and the pairs that are
// separable at 32 and merged at 12 are exactly the marks a compact profile
// would have to redraw. A pair already close at 32px is a drawing problem, not
// a profile problem, and is reported separately.

type Pair = {
  a: string;
  b: string;
  at32: number;
  at12: number;
  lost: number;
};

const MERGED_AT = 0.25;
const SEPARATE_AT = 0.35;

export function CompactAudit(): ReactNode {
  const hostRef = useRef<HTMLDivElement>(null);
  const [pairs, setPairs] = useState<Pair[] | null>(null);
  const [measured, setMeasured] = useState(0);

  // One entry per distinct silhouette: several nodes share a drawing.
  const glyphs = useMemo(() => {
    const seen = new Map<string, (typeof ALL_CURRENT_NODES)[number]>();
    for (const node of ALL_CURRENT_NODES) {
      if (!seen.has(node.glyphId)) seen.set(node.glyphId, node);
    }
    return [...seen.values()];
  }, []);

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      const host = hostRef.current;
      if (!host) return;
      await readyForProbes();
      const big: Record<string, Uint8ClampedArray> = {};
      const small: Record<string, Uint8ClampedArray> = {};
      for (const g of glyphs) {
        const b = host.querySelector(`[data-probe="32"][data-glyph="${g.glyphId}"]`);
        const s = host.querySelector(`[data-probe="12"][data-glyph="${g.glyphId}"]`);
        if (!b || !s) continue;
        const [pb, ps] = await Promise.all([rasteriseProbe(b, 32), rasteriseProbe(s, 12)]);
        if (pb) big[g.glyphId] = pb;
        if (ps) small[g.glyphId] = ps;
      }

      const merged: Pair[] = [];
      const ids = Object.keys(big).filter((id) => id in small);
      for (let i = 0; i < ids.length; i += 1) {
        for (let j = i + 1; j < ids.length; j += 1) {
          const at32 = difference(big[ids[i]], big[ids[j]]);
          const at12 = difference(small[ids[i]], small[ids[j]]);
          const pair: Pair = { a: ids[i], b: ids[j], at32, at12, lost: at32 - at12 };
          if (at32 >= SEPARATE_AT && at12 < MERGED_AT) merged.push(pair);
        }
      }
      if (cancelled) return;
      setMeasured(ids.length);
      merged.sort((x, y) => y.lost - x.lost);
      setPairs(merged);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [glyphs]);

  const label = (id: string) => glyphs.find((g) => g.glyphId === id)?.nativeKind ?? id;
  const nodeFor = (id: string) => glyphs.find((g) => g.glyphId === id)!;

  return (
    <div ref={hostRef}>
      {/* Off-screen probes: one rendering of every silhouette at each size. */}
      <div className="ca-probes" aria-hidden="true">
        {glyphs.map((g) => (
          <span key={`b-${g.glyphId}`} data-probe="32" data-glyph={g.glyphId}>
            <StructureGlyph node={g} size={32} monochrome />
          </span>
        ))}
        {glyphs.map((g) => (
          <span key={`s-${g.glyphId}`} data-probe="12" data-glyph={g.glyphId}>
            <StructureGlyph node={g} size={12} monochrome />
          </span>
        ))}
      </div>

      <section className="ca-section">
        <header>
          <h2>Pairs that separate at 32px and merge at 12px</h2>
          <p>
            {pairs === null
              ? "measuring…"
              : pairs.length === 0
                ? `None across ${glyphs.length} distinct silhouettes. Every distinction the large size makes, the compact size keeps — which is the evidence for one profile rather than two.`
                : `${pairs.length} of ${(measured * (measured - 1)) / 2} pairs, across ${measured} of ${glyphs.length} silhouettes. ${
                    pairs.length === 1
                      ? `One pair is a thin case for a whole profile: redrawing one of the two glyphs buys the same distinction for one drawing rather than ${measured}.`
                      : "These are the marks a compact rendition would have to redraw; the rest scale."
                  }`}
          </p>
        </header>
        {pairs?.map((p) => (
          <div className="ca-pair" key={`${p.a}|${p.b}`}>
            <span className="ca-specimens">
              <StructureGlyph node={nodeFor(p.a)} size={32} monochrome />
              <StructureGlyph node={nodeFor(p.b)} size={32} monochrome />
              <i />
              <StructureGlyph node={nodeFor(p.a)} size={12} monochrome />
              <StructureGlyph node={nodeFor(p.b)} size={12} monochrome />
            </span>
            <span className="ca-names">
              <strong>{label(p.a)}</strong>
              <strong>{label(p.b)}</strong>
            </span>
            <span className="ca-nums">
              <b>{(p.at32 * 100).toFixed(0)}%</b> at 32 → <b className="is-bad">{(p.at12 * 100).toFixed(0)}%</b> at 12
            </span>
          </div>
        ))}
      </section>

    </div>
  );
}
