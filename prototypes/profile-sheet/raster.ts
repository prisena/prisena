// Rasterising a glyph at the size it is really drawn, so that the information
// small sizes destroy is actually in the measurement.
//
// This module exists because the first version of this instrument was wrong in a
// way that was invisible from its output. It forced every clone to one canvas
// before drawing, so a "12px" probe and a "32px" probe of a size-invariant
// silhouette produced identical pixels: the audit was comparing each mark with
// itself and could only ever report that nothing merges. It reported exactly
// that, confidently, and an ADR was written on it.
//
// Two things follow, and both are load-bearing:
//
//  1. Render at the display size first, magnify afterwards with smoothing off.
//     The magnification is only so a human can see the pixels; the loss has
//     already happened by then.
//  2. Cover the whole subject. A third of the Structure vocabulary is drawn with
//     the codicon webfont rather than inline SVG, and the first audit skipped
//     every one of them with a bare `continue` while still dividing by the full
//     pair count. Silently seeing less than it claims is the same failure as
//     silently normalising size away, and it hides better. `rasteriseProbe`
//     handles both kinds, and callers get null only for a real failure.
//
//  3. Threshold ink at half coverage, and calibrate that rather than taste it.
//     The first threshold was alpha > 24 — about 9% coverage — which counts
//     antialiasing spill as ink. At 12px that is nearly every pixel an edge
//     touches, so a glyph rasterises to a blob and every fine distinction is
//     erased before the comparison starts. The tell is an internal
//     contradiction: at that threshold the mean glyph covered 48% of its box at
//     12px and 36% at 32px. Shrinking a shape cannot raise its area fraction.
//     Sweeping the threshold and minimising the spread of ink fraction across
//     12/16/24/32 puts the minimum at 136 (spread 1.1 points); 128, the
//     principled half-coverage point, is the next step at 1.9. Two independent
//     arguments landing one step apart is why 128 is the constant.
//
//  4. Self-test the instrument, both ways. `selfTest` renders one glyph at both
//     sizes and asserts the answer is not zero, and re-runs the calibration to
//     assert the threshold still holds ink fraction flat. A comparison of a
//     thing with itself under two conditions that returns "identical" is a
//     broken instrument, not a finding, and neither failure should ever again be
//     publishable without seeing it fail here first.
//
// `ProfileSheet.normalisedDifference` deliberately does the opposite — it
// normalises before comparing — because it asks whether two *authored drawings*
// differ rather than whether a size destroys a distinction. Do not unify them.

export const MAGNIFIED = 96;

/**
 * Alpha above which a pixel counts as ink: half coverage.
 *
 * See the calibration argument in the header. Lowering this does not make the
 * instrument more sensitive, it makes it blind — spill swamps the signal at the
 * compact sizes, which are the only sizes the compact question is about.
 */
const INK = 128;

export function rasterise(svg: SVGSVGElement, displaySize: number): Promise<Uint8ClampedArray | null> {
  return new Promise((resolve) => {
    const clone = svg.cloneNode(true) as SVGSVGElement;
    clone.setAttribute("width", String(displaySize));
    clone.setAttribute("height", String(displaySize));
    // Inline style wins over the attribute, and StructureGlyph sizes via style.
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
      magnified.width = MAGNIFIED;
      magnified.height = MAGNIFIED;
      const ctx = magnified.getContext("2d");
      if (!ctx) return resolve(null);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(actual, 0, 0, MAGNIFIED, MAGNIFIED);
      resolve(ctx.getImageData(0, 0, MAGNIFIED, MAGNIFIED).data);
    };
    img.onerror = () => resolve(null);
    img.src = `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(src)))}`;
  });
}

/** Share of the union of both marks' ink that only one of them covers. */
export function difference(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  let differing = 0;
  let inked = 0;
  for (let i = 3; i < a.length; i += 4) {
    const inA = a[i] > INK;
    const inB = b[i] > INK;
    if (inA || inB) inked += 1;
    if (inA !== inB) differing += 1;
  }
  return inked === 0 ? 0 : differing / inked;
}

/**
 * Difference weighted by how much ink each pixel actually carries.
 *
 * `difference` thresholds first, which is the right question for a silhouette
 * and the wrong one for a mark that uses tone. The vocabulary does use tone --
 * stripe at 0.18, block-payload and stream-payload at 0.3, deletion-vector at
 * 0.4 -- always as a wash inside a stroked outline, so the outline carries the
 * silhouette and the threshold never had to see the wash.
 *
 * A drawing that uses tone as the *sole* carrier of a region breaks that, and
 * not harmlessly: fill-opacity 0.3 is alpha 76, under the 128 threshold, so the
 * region reads as absent to `difference` while a person plainly sees it. Scored
 * on the threshold alone such a mark can post a large separation it does not
 * have. This measures the same ratio on raw alpha instead, so a region at 0.3
 * against a region at 1.0 contributes 0.7 rather than a whole pixel.
 *
 * Report both. A candidate whose threshold number far exceeds its tone number is
 * leaning on ink the instrument cannot see, and the tone number is the honest one.
 */
export function toneDifference(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  let apart = 0;
  let present = 0;
  for (let i = 3; i < a.length; i += 4) {
    apart += Math.abs(a[i] - b[i]);
    present += Math.max(a[i], b[i]);
  }
  return present === 0 ? 0 : apart / present;
}

export type Coverage = "shared" | "onlyA" | "onlyB" | "empty";

/** Per-pixel account of which mark covers what — the map behind the number. */
export function coverage(a: Uint8ClampedArray, b: Uint8ClampedArray): Coverage[] {
  const out: Coverage[] = [];
  for (let i = 3; i < a.length; i += 4) {
    const inA = a[i] > INK;
    const inB = b[i] > INK;
    out.push(inA && inB ? "shared" : inA ? "onlyA" : inB ? "onlyB" : "empty");
  }
  return out;
}

/**
 * Rasterise whichever kind of drawing a probe holds.
 *
 * Structure marks come in two constructions: `local:` ids are inline SVG, and
 * `codicon:` ids are characters in a webfont. A silhouette comparison has to see
 * both, so the font glyph is drawn to canvas from the codepoint its `::before`
 * rule carries. The font must be loaded first or it silently renders as the
 * fallback face, which is a different shape wearing the right name.
 */
export async function rasteriseProbe(probe: Element, displaySize: number): Promise<Uint8ClampedArray | null> {
  const svg = probe.querySelector("svg");
  if (svg) return rasterise(svg as SVGSVGElement, displaySize);

  const icon = probe.querySelector<HTMLElement>(".codicon");
  if (!icon) return null;
  const raw = getComputedStyle(icon, "::before").content;
  const ch = raw.replace(/^["']|["']$/g, "");
  if (!ch || ch === "none") return null;

  const actual = document.createElement("canvas");
  actual.width = displaySize;
  actual.height = displaySize;
  const actualCtx = actual.getContext("2d");
  if (!actualCtx) return null;
  actualCtx.font = `${displaySize}px codicon`;
  actualCtx.textAlign = "center";
  actualCtx.textBaseline = "middle";
  actualCtx.fillStyle = "#ffffff";
  actualCtx.fillText(ch, displaySize / 2, displaySize / 2);

  const magnified = document.createElement("canvas");
  magnified.width = MAGNIFIED;
  magnified.height = MAGNIFIED;
  const ctx = magnified.getContext("2d");
  if (!ctx) return null;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(actual, 0, 0, MAGNIFIED, MAGNIFIED);
  return ctx.getImageData(0, 0, MAGNIFIED, MAGNIFIED).data;
}

/** The codicon face has to be resident before any font probe is drawn. */
export async function readyForProbes(): Promise<void> {
  try {
    await document.fonts.load("32px codicon");
    await document.fonts.load("12px codicon");
    await document.fonts.ready;
  } catch {
    /* A browser without the Font Loading API still renders; selfTest covers it. */
  }
}

/** Ink pixels in a rasterised probe. Zero means the probe drew nothing. */
export function inkCount(pixels: Uint8ClampedArray): number {
  let n = 0;
  for (let i = 3; i < pixels.length; i += 4) if (pixels[i] > INK) n += 1;
  return n;
}

/** Share of the box a mark covers. Must not vary with the size it is drawn at. */
export function inkFraction(pixels: Uint8ClampedArray): number {
  return inkCount(pixels) / (pixels.length / 4);
}

/** Widest gap in mean ink fraction across the profile sizes. Small is correct. */
const CALIBRATION_TOLERANCE = 0.03;

export type SelfTest = { ok: boolean; note: string };

/**
 * Prove the instrument can see, and see straight, before trusting a number of it.
 *
 * Two independent failures have already shipped from here, and each looked like
 * a clean result rather than an error:
 *
 *   sees nothing — the rasteriser normalised size away, so a glyph compared with
 *   itself at two sizes came back identical and the audit reported that nothing
 *   ever merges.
 *
 *   sees crooked — the ink threshold counted antialiasing, so 12px rasters were
 *   blobs, every fine distinction vanished into them, and the audit reported 59
 *   merging pairs that were an artefact of the threshold.
 *
 * The first is caught by requiring one glyph to differ from itself across sizes.
 * The second is caught by requiring the mean ink fraction to be flat across
 * sizes, which it must be for geometry that does not change with size.
 */
export async function selfTest(probes12: Element[], probes32: Element[]): Promise<SelfTest> {
  const small = probes12[0];
  const large = probes32[0];
  if (!small || !large) return { ok: false, note: "no probe to test" };

  const [s, l] = await Promise.all([rasteriseProbe(small, 12), rasteriseProbe(large, 32)]);
  if (!s || !l) return { ok: false, note: "probe failed to rasterise" };
  const d = difference(s, l);
  if (d === 0) {
    return { ok: false, note: "a glyph is identical to itself at 12px and 32px — the rasteriser is normalising size away and every number here is void" };
  }

  const means: number[] = [];
  for (const size of [12, 16, 24, 32]) {
    const fractions: number[] = [];
    for (const probe of probes32) {
      const px = await rasteriseProbe(probe, size);
      if (px) fractions.push(inkFraction(px));
    }
    if (fractions.length === 0) return { ok: false, note: "no probe rasterised during calibration" };
    means.push(fractions.reduce((a, b) => a + b, 0) / fractions.length);
  }
  const spread = Math.max(...means) - Math.min(...means);
  const shown = means.map((m) => `${(m * 100).toFixed(0)}%`).join(" / ");
  return spread <= CALIBRATION_TOLERANCE
    ? {
        ok: true,
        note: `sizes reach the canvas (one glyph differs from itself by ${(d * 100).toFixed(0)}% across 12 → 32), and ink fraction holds flat at ${shown} across 12/16/24/32, so the threshold is not counting antialiasing`,
      }
    : {
        ok: false,
        note: `ink fraction is ${shown} across 12/16/24/32, a spread of ${(spread * 100).toFixed(0)} points. The same geometry cannot cover more of its box when drawn smaller — the ink threshold is counting antialiasing spill and every number here is compressed toward zero`,
      };
}
