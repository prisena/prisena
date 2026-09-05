import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";

// `structure.role.other` is the fallback Structure Role: a node really retained
// from the file, whose Native Kind is not in Prisena's vocabulary. It has no
// authored silhouette, so today it falls through LocalStructureGlyph's final
// return to a circle with an exclamation — a Status shape on a mark that carries
// no Status. ADR-0098 forbids implicit fallback, so it has to be drawn before
// the registry can compile.
//
// The test that matters is not how it looks alone but whether it is distinct
// from everything it will ever sit beside, so each candidate is measured against
// all 43 existing silhouettes and reported by its worst case.

const CANVAS = 96;
const FLOOR = 0.25;

export type Candidate = { id: string; name: string; idea: string; body: string };

export const CANDIDATES: readonly Candidate[] = [
  {
    id: "ellipsis",
    name: "A · Ellipsis",
    idea: "Three solid dots: the notation for “and others”, borrowed rather than invented.",
    body: '<circle cx="4" cy="8" r="1.35" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1.35" fill="currentColor" stroke="none"/><circle cx="12" cy="8" r="1.35" fill="currentColor" stroke="none"/>',
  },
  {
    id: "brackets",
    name: "B · Empty brackets",
    idea: "A pair of brackets with nothing between them: a slot in the vocabulary with no entry.",
    body: '<path d="M6.2 3.2H4.3v9.6h1.9M9.8 3.2h1.9v9.6H9.8"/>',
  },
  {
    id: "notch",
    name: "C · Notched solid",
    idea: "A filled node with one corner removed: the thing is whole, its classification is not.",
    body: '<path d="M3.4 3.4h6.2l3 3v6.2h-9.2z" fill="currentColor" stroke="none"/><path d="M9.6 3.4v3h3" fill="none" stroke="var(--oc-surface)" stroke-width="1.4"/>',
  },
  {
    id: "diamond",
    name: "D · Solid diamond",
    idea: "The one mark in the set not built on a rectangle, because being outside the set is what it means.",
    body: '<path d="M8 2.6 13.4 8 8 13.4 2.6 8z" fill="currentColor" stroke="none"/>',
  },
  {
    id: "boxed-ellipsis",
    name: "E · Boxed ellipsis",
    idea: "The ellipsis inside the family's own rectangle: still a structure node, contents unenumerated.",
    body: '<rect x="2.6" y="4.2" width="10.8" height="7.6" rx="1.2"/><circle cx="5.6" cy="8" r="1" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1" fill="currentColor" stroke="none"/><circle cx="10.4" cy="8" r="1" fill="currentColor" stroke="none"/>',
  },
];

/** Drawn at 12px and magnified afterwards, so the comparison carries the loss. */
function rasterise(svg: SVGSVGElement, displaySize = 12): Promise<Uint8ClampedArray | null> {
  return new Promise((resolve) => {
    const clone = svg.cloneNode(true) as SVGSVGElement;
    clone.setAttribute("width", String(displaySize));
    clone.setAttribute("height", String(displaySize));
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

      const canvas = document.createElement("canvas");
      canvas.width = CANVAS;
      canvas.height = CANVAS;
      const ctx = canvas.getContext("2d");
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

export function OtherChooser(): ReactNode {
  const hostRef = useRef<HTMLDivElement>(null);
  const [scores, setScores] = useState<Record<string, { worst: number; nearest: string }>>({});

  const existing = useMemo(() => {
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
      const existingPixels: Array<{ id: string; px: Uint8ClampedArray }> = [];
      for (const node of existing) {
        const el = host.querySelector<SVGSVGElement>(`[data-existing="${node.glyphId}"] svg`);
        if (!el) continue;
        const px = await rasterise(el);
        if (px) existingPixels.push({ id: node.nativeKind, px });
      }

      const next: Record<string, { worst: number; nearest: string }> = {};
      for (const candidate of CANDIDATES) {
        const el = host.querySelector<SVGSVGElement>(`[data-candidate="${candidate.id}"] svg`);
        if (!el) continue;
        const px = await rasterise(el);
        if (!px) continue;
        let worst = 1;
        let nearest = "";
        for (const other of existingPixels) {
          const d = difference(px, other.px);
          if (d < worst) {
            worst = d;
            nearest = other.id;
          }
        }
        next[candidate.id] = { worst, nearest };
      }
      if (!cancelled) setScores(next);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [existing]);

  return (
    <div ref={hostRef} className="oc">
      <div className="oc-probes" aria-hidden="true">
        {existing.map((node) => (
          <span key={node.glyphId} data-existing={node.glyphId}>
            <StructureGlyph node={node} size={12} monochrome />
          </span>
        ))}
      </div>

      <div className="oc-head">
        <span>Candidate</span>
        <span>12</span>
        <span>16</span>
        <span>24</span>
        <span>nearest of the 43</span>
      </div>

      {CANDIDATES.map((candidate) => {
        const score = scores[candidate.id];
        return (
          <div className="oc-row" key={candidate.id}>
            <span className="oc-name">
              <strong>{candidate.name}</strong>
              <small>{candidate.idea}</small>
            </span>
            {[12, 16, 24].map((size) => (
              <span className="oc-cell" key={size} data-candidate={size === 12 ? candidate.id : undefined}>
                <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" focusable="false">
                  <g dangerouslySetInnerHTML={{ __html: candidate.body }} />
                </svg>
              </span>
            ))}
            <span className="oc-score">
              {score ? (
                <>
                  <b className={score.worst >= FLOOR ? "is-ok" : "is-bad"}>{(score.worst * 100).toFixed(0)}%</b>
                  <i>{score.nearest}</i>
                </>
              ) : (
                <i>measuring…</i>
              )}
            </span>
          </div>
        );
      })}
    </div>
  );
}
