// Preview harness for the SVG rebuild of the ocean-glass icon concept.
// PROTOTYPE ONLY: nothing here is imported by the app or the Tauri bundle.

import { useCallback, useRef, useState } from "react";
import { PrototypeBaseline } from "../harness/PrototypeHarness";
import { GlassAppIcon } from "./GlassAppIcon";
import {
  APPEARANCES,
  CANVAS,
  EDGE_STYLES,
  type AppearanceSpec,
  type EdgeStyleId,
} from "./iconSpec";

/** Sizes macOS actually asks for, plus the 1024 master. */
const SIZE_LADDER = [128, 64, 48, 32, 16] as const;

const CONCEPT_SOURCE: Record<AppearanceSpec["id"], string> = {
  light: "/docs/assets/icon-concepts/prisena-ocean-glass-light.png",
  dark: "/docs/assets/icon-concepts/prisena-ocean-glass-dark.png",
};

function download(name: string, href: string) {
  const anchor = document.createElement("a");
  anchor.href = href;
  anchor.download = name;
  anchor.click();
}

function serialise(svg: SVGSVGElement): string {
  const clone = svg.cloneNode(true) as SVGSVGElement;
  clone.setAttribute("width", String(CANVAS));
  clone.setAttribute("height", String(CANVAS));
  return new XMLSerializer().serializeToString(clone);
}

export function IconGlassPrototype() {
  const [refraction, setRefraction] = useState(true);
  const [refractionScale, setRefractionScale] = useState(34);
  const [masked, setMasked] = useState(true);
  const [edgeStyle, setEdgeStyle] = useState<EdgeStyleId>("refined");
  const [compare, setCompare] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const svgRefs = useRef<Partial<Record<AppearanceSpec["id"], SVGSVGElement | null>>>({});

  const exportSvg = useCallback((id: AppearanceSpec["id"]) => {
    const svg = svgRefs.current[id];
    if (!svg) return;
    const blob = new Blob([serialise(svg)], { type: "image/svg+xml" });
    const url = URL.createObjectURL(blob);
    download(`prisena-ocean-glass-${id}.svg`, url);
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }, []);

  const exportPng = useCallback((id: AppearanceSpec["id"]) => {
    const svg = svgRefs.current[id];
    if (!svg) return;
    const blob = new Blob([serialise(svg)], { type: "image/svg+xml" });
    const url = URL.createObjectURL(blob);
    const image = new Image();
    image.onload = () => {
      const canvas = document.createElement("canvas");
      canvas.width = CANVAS;
      canvas.height = CANVAS;
      const context = canvas.getContext("2d");
      if (!context) return;
      context.drawImage(image, 0, 0, CANVAS, CANVAS);
      URL.revokeObjectURL(url);
      try {
        download(`prisena-ocean-glass-${id}.png`, canvas.toDataURL("image/png"));
        setNote(null);
      } catch {
        setNote("PNG export was blocked by canvas tainting; use the SVG export.");
      }
    };
    image.onerror = () => {
      URL.revokeObjectURL(url);
      setNote("This engine refused to rasterise the SVG; use the SVG export.");
    };
    image.src = url;
  }, []);

  return (
    <PrototypeBaseline defaultTone="dark">
      <div className="gip-page">
        <header className="gip-header">
          <h1>Ocean glass icon — SVG rebuild</h1>
          <p>
            A pure-SVG rebuild of{" "}
            <code>docs/assets/icon-concepts/prisena-ocean-glass-*.png</code>, with
            the edge treatment moved to the macOS 27 model: one darkened edge and
            one crisp specular, aligned inside or outside by contrast. Refraction
            is real, through <code>feDisplacementMap</code>. No{" "}
            <code>backdrop-filter</code>: it cannot be serialised, and an app icon
            has to leave the browser.
          </p>
          <p>
            <strong>Refined</strong> follows macOS 27. <strong>Concept</strong> is
            the earlier fit to the 2025 reference render — softer, four bands. The
            two disagree on purpose: Refined scores worse against the reference and
            better at small sizes.
          </p>
        </header>

        <section className="gip-controls" aria-label="Rendering controls">
          <label className="gip-toggle">
            <input
              type="checkbox"
              checked={refraction}
              onChange={(event) => setRefraction(event.target.checked)}
            />
            Edge refraction
          </label>
          <label className="gip-slider">
            Amplitude
            <input
              type="range"
              min={0}
              max={90}
              step={2}
              value={refractionScale}
              disabled={!refraction}
              onChange={(event) => setRefractionScale(Number(event.target.value))}
            />
            <output>{(refractionScale / 2).toFixed(0)}px</output>
          </label>
          <label className="gip-toggle">
            <input
              type="checkbox"
              checked={masked}
              onChange={(event) => setMasked(event.target.checked)}
            />
            Squircle mask
          </label>
          <label className="gip-toggle">
            <input
              type="checkbox"
              checked={compare}
              onChange={(event) => setCompare(event.target.checked)}
            />
            Show concept reference
          </label>
          <label className="gip-toggle">
            Edge
            <select
              value={edgeStyle}
              onChange={(event) => setEdgeStyle(event.target.value as EdgeStyleId)}
            >
              {EDGE_STYLES.map((style) => (
                <option key={style.id} value={style.id}>
                  {style.label} — {style.note}
                </option>
              ))}
            </select>
          </label>
        </section>

        {note ? <p className="gip-note">{note}</p> : null}

        <div className="gip-appearances">
          {APPEARANCES.map((appearance) => (
            <section
              key={appearance.id}
              className="gip-appearance"
              style={{ background: appearance.stage }}
            >
              <div className="gip-appearance-head">
                <h2>{appearance.label}</h2>
                <div className="gip-actions">
                  <button type="button" onClick={() => exportSvg(appearance.id)}>
                    Export SVG
                  </button>
                  <button type="button" onClick={() => exportPng(appearance.id)}>
                    Export PNG
                  </button>
                </div>
              </div>

              <div className="gip-hero">
                <figure className="gip-figure">
                  <GlassAppIcon
                    appearance={appearance.id}
                    size={320}
                    refraction={refraction}
                    refractionScale={refractionScale}
                    masked={masked}
                    edgeStyle={edgeStyle}
                    title={`Prisena icon, ${appearance.label.toLowerCase()} appearance`}
                    svgRef={(node) => {
                      svgRefs.current[appearance.id] = node;
                    }}
                  />
                  <figcaption>SVG rebuild</figcaption>
                </figure>
                {compare ? (
                  <figure className="gip-figure">
                    <img
                      src={CONCEPT_SOURCE[appearance.id]}
                      width={320}
                      height={320}
                      alt={`Concept render, ${appearance.label.toLowerCase()}`}
                    />
                    <figcaption>Concept render</figcaption>
                  </figure>
                ) : null}
              </div>

              <div className="gip-ladder">
                {SIZE_LADDER.map((size) => (
                  <figure key={size} className="gip-figure gip-figure-small">
                    {/* Refraction is off down here on purpose. Peak displacement
                        is ~17 of 1024 user units, so below 128px it lands inside
                        a single device pixel — invisible, but each instance still
                        re-rasterises the whole backdrop through a filter chain. */}
                    <GlassAppIcon
                      appearance={appearance.id}
                      size={size}
                      refraction={false}
                      masked={masked}
                      edgeStyle={edgeStyle}
                    />
                    <figcaption>{size}px</figcaption>
                  </figure>
                ))}
              </div>
            </section>
          ))}
        </div>
      </div>
    </PrototypeBaseline>
  );
}
