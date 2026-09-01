import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";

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
const CANVAS = 96;

/**
 * Rasterise a glyph at the size it is really drawn, then magnify the result.
 *
 * The first version of this forced every clone to 96x96 before drawing, which
 * meant a "12px" probe and a "32px" probe of the same glyph produced identical
 * pixels — the structure silhouettes carry one viewBox and change nothing with
 * size, so the audit was comparing each mark with itself and could only ever
 * report that nothing merges. Rendering small first and magnifying afterwards is
 * what puts the information loss into the comparison.
 */
function rasterise(svg: SVGSVGElement, displaySize: number): Promise<Uint8ClampedArray | null> {
  return new Promise((resolve) => {
    const clone = svg.cloneNode(true) as SVGSVGElement;
    clone.setAttribute("width", String(displaySize));
    clone.setAttribute("height", String(displaySize));
    // Inline style wins over the attribute, so both have to be set.
    clone.style.width = `${displaySize}px`;
    clone.style.height = `${displaySize}px`;
    const src = new XMLSerializer().serializeToString(clone);
    const img = new Image();
    img.onload = () => {
      const actual = document.createElement("canvas");
      actual.width = displaySize;
      actual.height = displaySize;
      const actualCtx = actual.getContext("2d");
      if (!actualCtx) return resolve(null);
      actualCtx.drawImage(img, 0, 0, displaySize, displaySize);

      const magnified = document.createElement("canvas");
      magnified.width = CANVAS;
      magnified.height = CANVAS;
      const ctx = magnified.getContext("2d");
      if (!ctx) return resolve(null);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(actual, 0, 0, CANVAS, CANVAS);
      resolve(ctx.getImageData(0, 0, CANVAS, CANVAS).data);
    };
    img.onerror = () => resolve(null);
    img.src = `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(src)))}`;
  });
}

function difference(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  let differing = 0;
  let inked = 0;
  for (let i = 3; i < a.length; i += 4) {
    const inA = a[i] > 24;
    const inB = b[i] > 24;
    if (inA || inB) inked += 1;
    if (inA !== inB) differing += 1;
  }
  return inked === 0 ? 0 : differing / inked;
}

export function CompactAudit(): ReactNode {
  const hostRef = useRef<HTMLDivElement>(null);
  const [pairs, setPairs] = useState<Pair[] | null>(null);
  const [alreadyClose, setAlreadyClose] = useState<Pair[]>([]);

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
      const big: Record<string, Uint8ClampedArray> = {};
      const small: Record<string, Uint8ClampedArray> = {};
      for (const g of glyphs) {
        const b = host.querySelector<SVGSVGElement>(`[data-probe="32"][data-glyph="${g.glyphId}"] svg`);
        const s = host.querySelector<SVGSVGElement>(`[data-probe="12"][data-glyph="${g.glyphId}"] svg`);
        if (!b || !s) continue;
        const [pb, ps] = await Promise.all([rasterise(b, 32), rasterise(s, 12)]);
        if (pb) big[g.glyphId] = pb;
        if (ps) small[g.glyphId] = ps;
      }

      const merged: Pair[] = [];
      const close: Pair[] = [];
      const ids = Object.keys(big).filter((id) => id in small);
      for (let i = 0; i < ids.length; i += 1) {
        for (let j = i + 1; j < ids.length; j += 1) {
          const at32 = difference(big[ids[i]], big[ids[j]]);
          const at12 = difference(small[ids[i]], small[ids[j]]);
          const pair: Pair = { a: ids[i], b: ids[j], at32, at12, lost: at32 - at12 };
          if (at32 < MERGED_AT) close.push(pair);
          else if (at32 >= SEPARATE_AT && at12 < MERGED_AT) merged.push(pair);
        }
      }
      if (cancelled) return;
      merged.sort((x, y) => y.lost - x.lost);
      close.sort((x, y) => x.at32 - y.at32);
      setPairs(merged);
      setAlreadyClose(close);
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
                : `${pairs.length} of ${(glyphs.length * (glyphs.length - 1)) / 2} pairs. These are the marks a compact rendition would have to redraw; the rest scale.`}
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

      <section className="ca-section">
        <header>
          <h2>Pairs already close at 32px</h2>
          <p>
            {alreadyClose.length === 0
              ? "None. Every silhouette is distinct at presentation size."
              : `${alreadyClose.length} pairs sit under ${MERGED_AT * 100}% apart even at 32px. A compact rendition cannot fix these — they are two drawings that are too alike at any size.`}
          </p>
        </header>
        {alreadyClose.slice(0, 12).map((p) => (
          <div className="ca-pair" key={`${p.a}|${p.b}`}>
            <span className="ca-specimens">
              <StructureGlyph node={nodeFor(p.a)} size={32} monochrome />
              <StructureGlyph node={nodeFor(p.b)} size={32} monochrome />
            </span>
            <span className="ca-names">
              <strong>{label(p.a)}</strong>
              <strong>{label(p.b)}</strong>
            </span>
            <span className="ca-nums">
              <b className="is-bad">{(p.at32 * 100).toFixed(0)}%</b> apart at 32
            </span>
          </div>
        ))}
      </section>
    </div>
  );
}
