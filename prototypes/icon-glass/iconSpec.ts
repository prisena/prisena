// Geometry and palettes for the Prisena "ocean glass" icon.
//
// Everything here was measured off docs/assets/icon-concepts/*.png rather than
// eyeballed: plate outlines by fitting lines to their edges, tints by inverting
// the composite against the background. The rendered result is checked back
// against the same source by sampling matching patches in both.
//
// The tilt is deliberate and load-bearing — see PLATE_FRAMES. Squaring the
// plates up, as a first pass did, loses the fanned-stack read entirely.
//
// The blue and cyan hues are the one place this deliberately leaves the
// reference behind. Measured, they sat 28 degrees apart, and under an
// absorption-only composite that put the blue/cyan overlap within 4 degrees of
// plain blue — the middle plate simply vanished wherever it lay over the back
// one. Separating the two (blue toward indigo, cyan toward true cyan) and adding
// a scattering term brings that overlap to a 16-degree shift, which is what the
// reference render itself shows.

import type { SquircleRect } from "./squircle";

export const CANVAS = 1024;

/**
 * Outer mask corner, fitted to the concept at 21.4% of the canvas. The shipped
 * macOS icon is masked by the system, so this shape only governs the preview.
 */
export const BACKGROUND_RADIUS = 219;

/** Glass thickness at the rim, in user units. Drives bevel, rim and refraction. */
export const BEVEL = 22;

interface PlateFrame {
  readonly centerX: number;
  readonly centerY: number;
  /** Size in the plate's own frame, before rotation. */
  readonly width: number;
  readonly height: number;
  readonly rotationDeg: number;
  readonly radius: number;
}

/**
 * The plates are tilted, and not all by the same amount. The front plate sits
 * near-square while the two behind it fan out about nine degrees
 * counter-clockwise — a spread deck, not a rigid rotated group.
 *
 * A first pass squared them all up, which is wrong twice over. It loses the fan,
 * and it also oversizes every plate: fitting an axis-aligned rect to a tilted
 * plate measures its *rotated bounding box*. That is how blue came out 560x700
 * when the plate itself is 560x623.
 *
 * These numbers come from maximising image edge energy along the candidate
 * outline, over centre, size, angle and radius per plate. That beats reading
 * individual edges because it weighs every edge at once, including the stretches
 * hidden under the plates in front — a rim stays legible through translucent
 * glass. Independent line fits on the unoccluded edges agree.
 *
 * Two results were cross-checked because a separate analysis disagreed:
 *
 *  - Cyan really is about -5, not the -9 its exposed right edge suggests. That
 *    edge is a short segment and the fit only found the better optimum once the
 *    corner radius was freed rather than pinned.
 *  - Blue really is 622 tall, not ~700. Its bottom edge is occluded, so it has
 *    to be inferred from the bottom-left corner arc, which is exposed. Sampling
 *    that arc settles it: at x=200 the outline sits at y=765 and at x=230 at
 *    y=795, which this frame predicts as 767 and 789. A 700-tall blue predicts
 *    803 and 834.
 *
 * Confidence tracks exposure. Teal converges to the same answer from any
 * starting point (edge energy 46) and is solid; cyan is the most buried and
 * carries the most uncertainty.
 */
const PLATE_FRAMES: readonly PlateFrame[] = [
  { centerX: 421, centerY: 462, width: 568, height: 628, rotationDeg: -8.8, radius: 115 },
  { centerX: 566, centerY: 553, width: 622, height: 643, rotationDeg: -5.2, radius: 126 },
  { centerX: 663, centerY: 652, width: 542, height: 450, rotationDeg: -1.85, radius: 108 },
];

export const PLATE_RECTS: readonly SquircleRect[] = PLATE_FRAMES.map((frame) => ({
  x: frame.centerX - frame.width / 2,
  y: frame.centerY - frame.height / 2,
  width: frame.width,
  height: frame.height,
  radius: frame.radius,
}));

export const PLATE_ROTATIONS: readonly number[] = PLATE_FRAMES.map((f) => f.rotationDeg);

export type EdgeStyleId = "concept" | "refined";

/**
 * Where the single specular highlight sits relative to a layer's outline.
 *
 * This mirrors Icon Composer's own Specular control, which offers exactly this
 * choice per layer. Apple's HIG: "Choose how highlights align with each layer,
 * either inside or outside, or let the system decide." `exterior` is Icon
 * Composer 2's third option, which accentuates both sides of the outline.
 */
export type SpecularAlignment = "inside" | "outside" | "exterior";

/**
 * How the glass edge is built. Widths are multiples of BEVEL, so the profile
 * scales with the glass thickness rather than with the canvas.
 *
 * The shape of this type is deliberately close to Icon Composer's parameter set
 * — specular, blur, refraction, translucency, shadow — rather than to a stack of
 * bands. Apple never describes an icon edge as N bands; it describes one
 * darkened edge plus one specular highlight, and warns against baking anything
 * else in. Modelling it their way is what keeps this honest rather than an
 * ad-hoc pile of strokes.
 */
export interface EdgeStyle {
  readonly id: EdgeStyleId;
  readonly label: string;
  readonly note: string;
  readonly specular: SpecularAlignment;
  /**
   * Alignment over the dark backdrop. Apple lets the system choose by colour
   * contrast rather than fixing it, and the two appearances genuinely need
   * different answers: on white, the darkened edge already separates the plate
   * from the background and the specular belongs inside. On near-black there is
   * nothing for a darkened edge to do, so the highlight has to carry the outer
   * boundary as well.
   */
  readonly specularDark: SpecularAlignment;
  /** Specular band centreline inset from the outline, and its width. */
  readonly specularInset: number;
  readonly specularWidth: number;
  /** Blur on the specular. Apple's word for this highlight is "crisp". */
  readonly specularBlur: number;
  /** Width of the darkened edge that sits outside the specular. */
  readonly darkenWidth: number;
  /** Outer stroke width, for the `outside` and `exterior` alignments. */
  readonly rimWidth: number;
  readonly rimWidthDark: number;
  /** Wide soft falloff into the body. Zero drops the layer entirely. */
  readonly decayScale: number;
  readonly sheenScale: number;
  readonly glowScale: number;
  /**
   * Added to each plate's tint opacity. macOS 27 reduced translucency for
   * legibility — but only where there is something to gain. Over the dark
   * backdrop the plates were already near-opaque, and pushing further stopped
   * them reading as glass at all, so dark takes none of it.
   */
  readonly opacityBoost: number;
  readonly opacityBoostDark: number;
  /**
   * Multiplier on both edge elements' opacity. macOS 27 buys depth by widening
   * the tonal gap between the darkened edge and the specular, not by widening
   * the bands themselves — "darker dark, brighter bright, both narrower".
   */
  readonly contrastScale: number;
}

export const EDGE_STYLES: readonly EdgeStyle[] = [
  {
    id: "refined",
    label: "Refined",
    note: "macOS 27: one darkened edge, one crisp specular inside it.",
    // Apple, on what changed in 27: "To establish more depth and separation, we
    // also introduced a darkened edge along with brighter specular highlights."
    // That is two elements. The previous build had four, including two separate
    // bright ones — an inset caustic and a rim stroke — which is why the plates
    // read as concentric outlines rather than as one lit edge.
    specular: "inside",
    specularDark: "exterior",
    specularInset: 0.42,
    specularWidth: 0.4,
    // Near zero, not zero: "crisp, specular highlights... preserving contrast at
    // the edges". Sharpness here comes from being narrow and bright, not blurred.
    specularBlur: 0.02,
    darkenWidth: 0.4,
    rimWidth: 0,
    rimWidthDark: 3,
    // "Avoid soft and feathered edges on foreground layer shapes" — the wide
    // blurred falloff is exactly that, and it was the source of the mushiness.
    decayScale: 0,
    sheenScale: 0.5,
    glowScale: 0.55,
    // "Apple also reduced translucency this year for sharper, more legible
    // icons; that change isn't automatic, so review it per icon."
    opacityBoost: 0.04,
    opacityBoostDark: 0,
    contrastScale: 1.3,
  },
  {
    id: "concept",
    label: "Concept",
    note: "Fitted to the 2025 concept render: softer, four bands.",
    specular: "exterior",
    specularDark: "exterior",
    specularInset: 0.75,
    specularWidth: 0.65,
    specularBlur: 0.16,
    darkenWidth: 1.2,
    rimWidth: 6,
    rimWidthDark: 6,
    decayScale: 1,
    sheenScale: 1,
    glowScale: 1,
    opacityBoost: 0,
    opacityBoostDark: 0,
    contrastScale: 1,
  },
];

export function edgeStyleById(id: EdgeStyleId): EdgeStyle {
  return EDGE_STYLES.find((style) => style.id === id) ?? EDGE_STYLES[0];
}

export interface PlateSpec {
  readonly id: string;
  /** The plate in its own frame, before rotation. */
  readonly rect: SquircleRect;
  /** Tilt about the rect's centre. Positive is clockwise on screen. */
  readonly rotationDeg: number;
  /** Body tint, top edge to bottom edge. */
  readonly tintFrom: string;
  readonly tintTo: string;
  readonly tintOpacity: number;
  /** Rim stroke: lit edge and the dimmer return on the far edge. */
  readonly rimLit: string;
  readonly rimShade: string;
  /** Inner bevel band highlight. */
  readonly bevelLit: string;
  readonly bevelBack: string;
  readonly bevelOpacity: number;
  /** Outer bloom, carries the dark appearance. */
  readonly glow: string;
  readonly glowOpacity: number;
  readonly sheenOpacity: number;
}

export interface AppearanceSpec {
  readonly id: "light" | "dark";
  readonly label: string;
  /**
   * How a plate's tint combines with what it covers.
   *
   * Measuring the concept settled this. Where all three plates stack, the
   * render reads (3,114,172); source-over of the same three tints predicts
   * (44,190,198), while multiplying their transmittances predicts (13,140,180).
   * Stacked panes absorb, so transmittance multiplies. End to end the whole-icon
   * mean error is 15.8/255 with multiply against 25.3 with source-over.
   *
   * It is not a clean win everywhere. The concept's blue-over-cyan overlap is
   * lighter than multiply predicts — it reads hue 200 there, this renders 213 —
   * so the cyan plate separates from the blue less than it should. The concept
   * is not self-consistent about this (its double overlap behaves like
   * source-over while its triple overlap is darker than either model), and
   * chasing that one region costs ten points of error everywhere else.
   *
   * On the near-black dark backdrop multiply has nothing to remove, so that
   * appearance stays source-over.
   */
  readonly tintBlend: "multiply" | "normal";
  readonly backgroundFrom: string;
  readonly backgroundTo: string;
  /** Diffuse light source behind the plates, upper-left. */
  readonly backgroundBloom: string;
  readonly backgroundBloomOpacity: number;
  /**
   * How much a plate diffuses what shows through it, in user units of blur.
   * This is Icon Composer's Blur knob, which had no counterpart here until now —
   * the plates transmitted the backdrop perfectly sharply, which is clear glass,
   * not the frosted kind. Apple on the 27 material: "we tuned Liquid Glass so it
   * more effectively diffuses complex content behind it."
   *
   * The dark appearance needs far less of it: there is little behind a plate but
   * near-black, so blurring mostly costs the other plates' edges their crispness.
   */
  readonly backdropBlur: number;
  /**
   * Fraction of a plate's own colour scattered forward, over and above what it
   * absorbs. Absorption alone cannot do this: multiplying transmittances only
   * ever darkens, so a plate laid over a plate of similar colour cannot pull the
   * hue toward itself and simply disappears into it. Measured on the blue/cyan
   * overlap, pure absorption moves the hue from 217 to 213 — invisible.
   *
   * Frosted glass really does scatter, which is why it looks milky over dark
   * things, so this is the physical partner to `backdropBlur` rather than a
   * fudge. The dark appearance composites source-over already and gets this for
   * free.
   */
  readonly scatter: number;
  /**
   * Strength of the dark absorption band at the very edge. A grazing ray
   * crosses far more glass than a perpendicular one, so the rim is the darkest
   * part of a light-backed pane. Over a near-black backdrop there is nothing
   * left to absorb, which is why the dark appearance barely uses it.
   */
  readonly absorptionOpacity: number;
  /**
   * Weight of the wide falloff from the caustic band into the body, relative to
   * the caustic itself. Over a light backdrop a broad falloff reads as glass
   * thickness; over a dark one the same band is the difference between clear
   * glass and frosted fog, so the dark appearance keeps it nearly closed.
   */
  readonly decayOpacity: number;
  readonly shadowColor: string;
  readonly shadowOpacity: number;
  /** Preview page surround, not part of the icon. */
  readonly stage: string;
  readonly plates: readonly PlateSpec[];
}

const LIGHT: AppearanceSpec = {
  id: "light",
  label: "Light",
  tintBlend: "multiply",
  absorptionOpacity: 0.55,
  decayOpacity: 0.34,
  backgroundFrom: "#F7FAFD",
  backgroundTo: "#CFD9E8",
  backgroundBloom: "#FFFFFF",
  backgroundBloomOpacity: 0.55,
  backdropBlur: 7,
  scatter: 0.34,
  shadowColor: "#123055",
  shadowOpacity: 0.28,
  stage: "#E7ECF3",
  plates: [
    {
      id: "plate-1",
      rect: PLATE_RECTS[0],
      rotationDeg: PLATE_ROTATIONS[0],
      tintFrom: "#3E6DFF",
      tintTo: "#2A52E8",
      tintOpacity: 0.85,
      rimLit: "#F4F8FF",
      rimShade: "#4C87FF",
      bevelLit: "#FFFFFF",
      bevelBack: "#8FBCFF",
      bevelOpacity: 0.62,
      glow: "#2F6BFF",
      glowOpacity: 0.3,
      sheenOpacity: 0.12,
    },
    {
      id: "plate-2",
      rect: PLATE_RECTS[1],
      rotationDeg: PLATE_ROTATIONS[1],
      tintFrom: "#6FEFFB",
      tintTo: "#1CE8F8",
      tintOpacity: 0.85,
      rimLit: "#FAFEFF",
      rimShade: "#4FD9F5",
      bevelLit: "#FFFFFF",
      bevelBack: "#8AECFF",
      bevelOpacity: 0.64,
      glow: "#1FC8F0",
      glowOpacity: 0.3,
      sheenOpacity: 0.16,
    },
    {
      id: "plate-3",
      rect: PLATE_RECTS[2],
      rotationDeg: PLATE_ROTATIONS[2],
      tintFrom: "#5CEBDC",
      tintTo: "#3DD5C7",
      tintOpacity: 0.85,
      rimLit: "#F6FFFC",
      rimShade: "#4FCFBF",
      bevelLit: "#FFFFFF",
      bevelBack: "#87EDDA",
      bevelOpacity: 0.62,
      glow: "#1CC4A8",
      glowOpacity: 0.28,
      sheenOpacity: 0.16,
    },
  ],
};

const DARK: AppearanceSpec = {
  id: "dark",
  label: "Dark",
  tintBlend: "normal",
  absorptionOpacity: 0.16,
  decayOpacity: 0.09,
  backgroundFrom: "#0B1526",
  backgroundTo: "#02040A",
  backgroundBloom: "#1B3A66",
  backgroundBloomOpacity: 0.55,
  backdropBlur: 2.5,
  scatter: 0,
  shadowColor: "#000000",
  shadowOpacity: 0.7,
  stage: "#0A0D14",
  plates: [
    {
      id: "plate-1",
      rect: PLATE_RECTS[0],
      rotationDeg: PLATE_ROTATIONS[0],
      tintFrom: "#0D268C",
      tintTo: "#05123A",
      tintOpacity: 0.80,
      rimLit: "#CFE2FF",
      rimShade: "#1B44B8",
      bevelLit: "#EAF1FF",
      bevelBack: "#2C63E8",
      bevelOpacity: 0.55,
      glow: "#2A63F0",
      glowOpacity: 0.8,
      sheenOpacity: 0.05,
    },
    {
      id: "plate-2",
      rect: PLATE_RECTS[1],
      rotationDeg: PLATE_ROTATIONS[1],
      tintFrom: "#0389C3",
      tintTo: "#02304C",
      tintOpacity: 0.78,
      rimLit: "#D7F7FF",
      rimShade: "#0E86AE",
      bevelLit: "#EEFCFF",
      bevelBack: "#25C2EE",
      bevelOpacity: 0.6,
      glow: "#22C8EE",
      glowOpacity: 0.85,
      sheenOpacity: 0.06,
    },
    {
      id: "plate-3",
      rect: PLATE_RECTS[2],
      rotationDeg: PLATE_ROTATIONS[2],
      tintFrom: "#0A7A88",
      tintTo: "#02252F",
      tintOpacity: 0.76,
      rimLit: "#D2FFF3",
      rimShade: "#0E8C77",
      bevelLit: "#E9FFF9",
      bevelBack: "#2BD9B4",
      bevelOpacity: 0.58,
      glow: "#2AD6B2",
      glowOpacity: 0.8,
      sheenOpacity: 0.05,
    },
  ],
};

export const APPEARANCES: readonly AppearanceSpec[] = [LIGHT, DARK];

export function appearanceById(id: AppearanceSpec["id"]): AppearanceSpec {
  return id === "dark" ? DARK : LIGHT;
}
