import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { PrototypeBaseline, useSurfaceTone } from "../harness/PrototypeHarness";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";
import { TARGETS } from "../product-document-icons/ProductDocumentIconsPrototype";
import {
  CODEC_META, CodecCore, ENCODING_META, EncodingCore, TYPE_META, TypeCore,
} from "../storage-semantic-glyphs/StorageSemanticGlyphsPrototype";
import { DecidedTargetMark } from "../mark-sheet/decidedTargetMark";
import { deriveTargetColour } from "../mark-sheet/deriveTargetColour";
import { CollisionSheet } from "./CollisionSheet";
import { CompactAudit } from "./CompactAudit";
import { OtherChooser } from "./OtherChooser";

// ADR-0075 requires an explicit rendition for every legal Render Profile and
// forbids implicit cross-profile scaling. That makes the profile set expensive:
// every profile multiplies the number of drawings someone has to author. It is
// therefore worth knowing which sizes are genuinely different drawings and which
// are the same drawing at another scale — a question the artefacts can answer
// rather than a matter of taste.
//
// Each mark is rasterised at every profile size, normalised to one canvas, and
// compared to the next size up. A pair that matches after normalisation is one
// authored form appearing twice, and a profile boundary there buys nothing.

const SURFACE = { dark: "#191a1b", light: "#fafafd" } as const;
const SIZES = [12, 16, 24, 32] as const;
type Size = (typeof SIZES)[number];

/**
 * Fraction of pixels that differ once both renderings are scaled to one canvas.
 *
 * This deliberately does NOT rasterise at the display size. The question here is
 * whether two profiles are different drawings, so both are rendered at one
 * canvas and only the authored geometry can differ. `CompactAudit` asks the
 * opposite question — whether shrinking destroys a distinction — and has to
 * render small and magnify afterwards. Do not unify them.
 */
async function normalisedDifference(a: SVGSVGElement, b: SVGSVGElement): Promise<number> {
  const N = 96;
  const raster = (svg: SVGSVGElement) =>
    new Promise<Uint8ClampedArray | null>((resolve) => {
      const clone = svg.cloneNode(true) as SVGSVGElement;
      clone.setAttribute("width", String(N));
      clone.setAttribute("height", String(N));
      const src = new XMLSerializer().serializeToString(clone);
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement("canvas");
        canvas.width = N;
        canvas.height = N;
        const ctx = canvas.getContext("2d");
        if (!ctx) return resolve(null);
        ctx.drawImage(img, 0, 0, N, N);
        resolve(ctx.getImageData(0, 0, N, N).data);
      };
      img.onerror = () => resolve(null);
      img.src = `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(src)))}`;
    });

  const [pa, pb] = await Promise.all([raster(a), raster(b)]);
  if (!pa || !pb) return Number.NaN;
  let differing = 0;
  let inked = 0;
  for (let i = 3; i < pa.length; i += 4) {
    const alphaA = pa[i] > 24;
    const alphaB = pb[i] > 24;
    if (alphaA || alphaB) inked += 1;
    if (alphaA !== alphaB) differing += 1;
  }
  return inked === 0 ? 0 : differing / inked;
}

/** Above this share of differing ink, two sizes are different drawings. */
const AUTHORED_THRESHOLD = 0.12;

function Specimen({ children, size }: { children: ReactNode; size: Size }) {
  return (
    <span className="pf-cell" data-size={size}>
      {children}
    </span>
  );
}

function Family({
  title,
  namespace,
  rows,
}: {
  title: string;
  namespace: string;
  rows: ReadonlyArray<{ key: string; label: string; render: (size: Size) => ReactNode }>;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [verdicts, setVerdicts] = useState<Record<string, number[]>>({});

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      const host = hostRef.current;
      if (!host) return;
      const next: Record<string, number[]> = {};
      for (const row of rows) {
        const cells = host.querySelectorAll<SVGSVGElement>(`[data-row="${row.key}"] svg`);
        if (cells.length < SIZES.length) continue;
        const diffs: number[] = [];
        for (let i = 0; i < cells.length - 1; i += 1) {
          diffs.push(await normalisedDifference(cells[i], cells[i + 1]));
        }
        next[row.key] = diffs;
      }
      if (!cancelled) setVerdicts(next);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [rows]);

  const authoredCount = useMemo(() => {
    const values = Object.values(verdicts);
    if (values.length === 0) return null;
    // One authored form, plus one for every boundary that genuinely changes.
    const perRow = values.map((d) => 1 + d.filter((v) => v > AUTHORED_THRESHOLD).length);
    return Math.max(...perRow);
  }, [verdicts]);

  return (
    <section className="pf-family" ref={hostRef}>
      <header>
        <h2>{title}</h2>
        <code>{namespace}</code>
        <b>
          {authoredCount === null
            ? "measuring…"
            : `${authoredCount} authored form${authoredCount === 1 ? "" : "s"} across 4 sizes`}
        </b>
      </header>
      <div className="pf-head">
        <span />
        {SIZES.map((s) => (
          <span key={s}>{s}px</span>
        ))}
        <span>changes between sizes</span>
      </div>
      {rows.map((row) => {
        const diffs = verdicts[row.key];
        return (
          <div className="pf-row" data-row={row.key} key={row.key}>
            <span className="pf-label">{row.label}</span>
            {SIZES.map((s) => (
              <Specimen key={s} size={s}>
                {row.render(s)}
              </Specimen>
            ))}
            <span className="pf-diffs">
              {diffs
                ? diffs.map((d, i) => (
                    <i key={i} className={d > AUTHORED_THRESHOLD ? "is-authored" : "is-scaled"}>
                      {SIZES[i]}→{SIZES[i + 1]} {(d * 100).toFixed(0)}%
                    </i>
                  ))
                : null}
            </span>
          </div>
        );
      })}
    </section>
  );
}

function Sheet(): ReactNode {
  const { tone, setTone } = useSurfaceTone();

  const targetRows = useMemo(
    () =>
      TARGETS.filter((t) => t.support === "current").map((t) => ({
        key: t.id,
        label: `${t.shortName} · ${t.mnemonic}`,
        render: (size: Size) => (
          <DecidedTargetMark
            mnemonic={t.mnemonic}
            fill={deriveTargetColour(t.candidateColor, SURFACE[tone], 4.5)}
            size={size}
          />
        ),
      })),
    [tone],
  );

  const structureRows = useMemo(
    () =>
      ALL_CURRENT_NODES.filter((n) => n.glyphId.startsWith("local:"))
        .slice(0, 8)
        .map((n) => ({
          key: n.id,
          label: n.nativeKind,
          render: (size: Size) => <StructureGlyph node={n} size={size} monochrome />,
        })),
    [],
  );

  const storageRows = useMemo(() => {
    const stroke = (family: string, meta: { dark: string; light: string }, core: "type" | "encoding" | "codec") => ({
      key: `${core}.${family}`,
      label: `${core} · ${family}`,
      render: (size: Size) => (
        <svg
          className="pf-storage"
          width={size}
          height={size}
          viewBox={`0 0 ${size} ${size}`}
          style={{ "--pf-stroke": tone === "light" ? meta.light : meta.dark } as CSSProperties}
          aria-hidden="true"
          focusable="false"
        >
          <g>
            {core === "type" && <TypeCore family={family as never} size={size} />}
            {core === "encoding" && <EncodingCore family={family as never} size={size} />}
            {core === "codec" && <CodecCore family={family as never} size={size} />}
          </g>
        </svg>
      ),
    });
    return [
      ...Object.entries(TYPE_META).slice(0, 4).map(([f, m]) => stroke(f, m, "type")),
      ...Object.entries(ENCODING_META).slice(0, 3).map(([f, m]) => stroke(f, m, "encoding")),
      ...Object.entries(CODEC_META).slice(0, 3).map(([f, m]) => stroke(f, m, "codec")),
    ];
  }, [tone]);

  return (
    <div className="pf-sheet">
      <header className="pf-page-head">
        <span>Render Profiles · what is authored and what is scaled</span>
        <h1>How many drawings does the set actually need?</h1>
        <p>
          ADR-0075 wants an explicit rendition for every legal Render Profile and no implicit
          scaling, so each profile multiplies the drawings someone has to author — 86 in-app marks
          means 86 more per profile. This renders every mark at all four candidate sizes and then
          measures, for each pair, how much of the ink actually changes once both are normalised to
          one canvas. A boundary where nothing changes is a profile that buys nothing.
        </p>
        <div className="pf-controls">
          <span>Surface</span>
          <button type="button" aria-pressed={tone === "light"} onClick={() => setTone(tone === "light" ? "dark" : "light")}>
            Light
          </button>
          <span className="pf-key">
            <i className="is-authored">authored</i> above {Math.round(AUTHORED_THRESHOLD * 100)}% of ink changed
            <i className="is-scaled">scaled</i> below it
          </span>
        </div>
      </header>
      <Family title="Target identity" namespace="target.*" rows={targetRows} />
      <Family title="Structure — Native Kind" namespace="structure.*" rows={structureRows} />
      <Family title="Storage semantics" namespace="storage.*" rows={storageRows} />
      <div className="pf-audit">
        <header className="pf-audit-head">
          <span>Structure · does one drawing hold at 12px</span>
          <h2>Compact audit</h2>
          <p>
            Everything looks worse small, so that is not the test. The test is whether shrinking
            destroys a distinction the large size makes. Every pair of silhouettes is compared at
            32px and again at 12px; a pair that is separable at 32 and merged at 12 is a mark a
            compact rendition would have to redraw.
          </p>
        </header>
        <CompactAudit />
      </div>
      <div className="pf-audit">
        <header className="pf-audit-head">
          <span>Structure · what no profile can fix</span>
          <h2>Collisions</h2>
          <p>
            A pair already indistinguishable at 32px does not become distinguishable by being
            redrawn at 12px as well, so these fall outside what ADR-0078 settled. The count is the
            least interesting thing about them: two Page kinds of the same Semantic Role are
            <em> supposed</em> to read as two of a kind, while two marks from different formats
            sharing a silhouette is a plain defect. They are grouped by kinship for that reason,
            defects first. The third column maps which mark covers which pixel — the percentage
            says how far apart, only the map says where.
          </p>
        </header>
        <CollisionSheet />
      </div>
      <div className="pf-audit">
        <header className="pf-audit-head">
          <span>Structure · the one mark with no drawing</span>
          <h2>structure.role.other</h2>
          <p>
            The fallback Structure Role: a node really retained from the file whose Native Kind is
            not in the vocabulary. It is not an error and not a question — the thing exists, the name
            for it does not. It used to fall through to a circle with an exclamation, which is a
            Status shape on a mark that carries no Status and the kind of implicit fallback ADR-0075
            forbids. The ellipsis is now authored; the chooser is kept as the record of what it was
            measured against. Each candidate is scored by its worst case over all 43 existing
            silhouettes, because this mark has to be distinct from everything.
          </p>
        </header>
        <OtherChooser />
      </div>
    </div>
  );
}

export function ProfileSheetPrototype(): ReactNode {
  return (
    <PrototypeBaseline defaultTone="dark">
      <Sheet />
    </PrototypeBaseline>
  );
}
