// Preview harness for the SVG rebuild of the ocean-glass icon concept.
// PROTOTYPE ONLY: nothing here is imported by the app or the Tauri bundle.

import { useCallback, useRef, useState } from "react";
import { PrototypeBaseline } from "../harness/PrototypeHarness";
import { GlassAppIcon } from "./GlassAppIcon";
import {
  APPEARANCES,
  CANVAS,
  EDGE_STYLES,
  edgeStyleById,
  type AppearanceSpec,
  type EdgeStyleId,
} from "./iconSpec";

/** Sizes macOS actually asks for, plus the 1024 master. */
const SIZE_LADDER = [128, 64, 48, 32, 16] as const;

const CONCEPT_SOURCE: Record<AppearanceSpec["id"], string> = {
  light: "/docs/assets/icon-concepts/prisena-ocean-glass-light.png",
  dark: "/docs/assets/icon-concepts/prisena-ocean-glass-dark.png",
};

/** One specimen per appearance and edge style, so an export can address either. */
function specimenKey(id: AppearanceSpec["id"], edgeStyle: EdgeStyleId): string {
  return `${id}-${edgeStyle}`;
}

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
  const [compare, setCompare] = useState(false);
  const [notes, setNotes] = useState<Partial<Record<AppearanceSpec["id"], string>>>({});
  const [pending, setPending] = useState<string | null>(null);
  const svgRefs = useRef<Record<string, SVGSVGElement | null>>({});

  const setNote = useCallback((id: AppearanceSpec["id"], text: string | null) => {
    setNotes((current) => ({ ...current, [id]: text ?? undefined }));
  }, []);

  const exportSvg = useCallback(
    (id: AppearanceSpec["id"], edgeStyle: EdgeStyleId) => {
      const svg = svgRefs.current[specimenKey(id, edgeStyle)];
      if (!svg) return;
      setNote(id, null);
      const blob = new Blob([serialise(svg)], { type: "image/svg+xml" });
      const url = URL.createObjectURL(blob);
      download(`prisena-ocean-glass-${id}-${edgeStyle}.svg`, url);
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    },
    [setNote],
  );

  const exportPng = useCallback(
    (id: AppearanceSpec["id"], edgeStyle: EdgeStyleId) => {
      const key = specimenKey(id, edgeStyle);
      const svg = svgRefs.current[key];
      if (!svg) return;
      // Two specimens share a panel, so the note names the one that failed.
      const styleLabel = edgeStyleById(edgeStyle).label;
      // Every path out of here clears both, so a stale warning cannot outlive the
      // export that raised it and a slow rasterise cannot look like a dead button.
      setNote(id, null);
      setPending(key);
      const blob = new Blob([serialise(svg)], { type: "image/svg+xml" });
      const url = URL.createObjectURL(blob);
      const image = new Image();
      image.onload = () => {
        URL.revokeObjectURL(url);
        setPending(null);
        const canvas = document.createElement("canvas");
        canvas.width = CANVAS;
        canvas.height = CANVAS;
        const context = canvas.getContext("2d");
        if (!context) {
          setNote(id, `${styleLabel}: this engine gave no 2D canvas to rasterise into; use the SVG export.`);
          return;
        }
        context.drawImage(image, 0, 0, CANVAS, CANVAS);
        try {
          download(`prisena-ocean-glass-${id}-${edgeStyle}.png`, canvas.toDataURL("image/png"));
        } catch {
          setNote(id, `${styleLabel}: PNG export was blocked by canvas tainting; use the SVG export.`);
        }
      };
      image.onerror = () => {
        URL.revokeObjectURL(url);
        setPending(null);
        setNote(id, `${styleLabel}: this engine refused to rasterise the SVG; use the SVG export.`);
      };
      image.src = url;
    },
    [setNote],
  );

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
            better at small sizes. Both are drawn side by side, in each appearance
            and at every size in the ladder, because that is the judgement this
            page exists to settle and a specular peak of 165 against 167 does not
            survive being held in memory.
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
              list="gip-amplitude-marks"
              value={refractionScale}
              disabled={!refraction}
              onChange={(event) => setRefractionScale(Number(event.target.value))}
            />
            {/* Encoded amplitude is half the slider value, so 34 is the 17px
                default and 50 is the ~25px point past which the plates start to
                look melted rather than glazed. The ticks put that threshold on
                the track; the verdict names which side of it the current value
                is on, since no browser renders a range tick's own label. The
                readout reserves its width, so crossing over shifts nothing. */}
            <datalist id="gip-amplitude-marks">
              <option value="34" label="17px default" />
              <option value="50" label="25px glazed limit" />
            </datalist>
            <output>{(refractionScale / 2).toFixed(0)}px</output>
            <span className="gip-verdict" data-past-limit={refractionScale > 50}>
              {refractionScale > 50 ? "melted" : "glazed"}
            </span>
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
            Show 2025 reference
          </label>
        </section>

        <div className={compare ? "gip-appearances gip-appearances-wide" : "gip-appearances"}>
          {APPEARANCES.map((appearance) => (
            <section
              key={appearance.id}
              className="gip-appearance"
              data-appearance={appearance.id}
              style={{ background: appearance.stage }}
            >
              <div className="gip-appearance-head">
                <h2>{appearance.label}</h2>
              </div>
              {notes[appearance.id] ? (
                <p className="gip-note">{notes[appearance.id]}</p>
              ) : null}

              <div className="gip-hero">
                {EDGE_STYLES.map((style) => (
                  <figure key={style.id} className="gip-figure">
                    <GlassAppIcon
                      appearance={appearance.id}
                      size={320}
                      refraction={refraction}
                      refractionScale={refractionScale}
                      masked={masked}
                      edgeStyle={style.id}
                      title={`Prisena icon, ${appearance.label.toLowerCase()} appearance, ${style.label.toLowerCase()} edge`}
                      svgRef={(node) => {
                        svgRefs.current[specimenKey(appearance.id, style.id)] = node;
                      }}
                    />
                    <figcaption>
                      {style.label}
                      {/* What the style claims to be, at the point of comparison.
                          This was the removed Edge select's option text; with both
                          styles drawn at once it belongs beside its own render. */}
                      <span className="gip-claim">{style.note}</span>
                    </figcaption>
                    <div className="gip-actions">
                      <button
                        type="button"
                        onClick={() => exportSvg(appearance.id, style.id)}
                      >
                        Export SVG
                      </button>
                      <button
                        type="button"
                        disabled={pending === specimenKey(appearance.id, style.id)}
                        onClick={() => exportPng(appearance.id, style.id)}
                      >
                        {pending === specimenKey(appearance.id, style.id)
                          ? "Rasterising…"
                          : "Export PNG"}
                      </button>
                    </div>
                  </figure>
                ))}
                {compare ? (
                  <figure className="gip-figure">
                    {/* The reference PNGs are full-bleed with hard corners, so the
                        squircle has to be applied here — and dropped again when the
                        rebuild is unmasked, or the two stop being mounted alike in
                        the other direction. */}
                    <img
                      src={CONCEPT_SOURCE[appearance.id]}
                      width={320}
                      height={320}
                      data-masked={masked}
                      alt={`2025 reference render, ${appearance.label.toLowerCase()}`}
                    />
                    <figcaption>2025 reference</figcaption>
                  </figure>
                ) : null}
              </div>

              {EDGE_STYLES.map((style) => (
                <div key={style.id} className="gip-ladder">
                  <span className="gip-ladder-label">{style.label}</span>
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
                        edgeStyle={style.id}
                      />
                      <figcaption>{size}px</figcaption>
                    </figure>
                  ))}
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </PrototypeBaseline>
  );
}
