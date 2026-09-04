// PROTOTYPE / THROWAWAY. Continuous load colour for the icicle: a palette is
// a few OKLCH stops per theme, interpolated in OKLab so the gradient stays
// perceptually even, and quantised to a small lookup table so a hundred
// thousand nodes never each pay for the maths. Text drawn INSIDE a fill takes
// its ink from the fill's own luminance, never a text token, which is the one
// exception the dataviz rules make for labels on a filled mark.

export type PaletteKey = "heat" | "safe" | "mono";
export type ThemeKey = "light" | "dark";

interface Oklch {
  L: number;
  C: number;
  h: number;
}

export interface PaletteSpec {
  key: PaletteKey;
  name: string;
  /** What the reader trades for this palette; shown under the legend. */
  note: string;
  cvdSafe: boolean;
  stops: Record<ThemeKey, Oklch[]>;
}

/**
 * Low load is the first stop, high load the last.
 *
 * `heat` is the traffic-light reading the owner asked for (green → yellow →
 * red). It is deliberately not lightness-monotone — yellow is the lightest
 * stop — and red/green collapse under deuteranopia and protanopia, so the size
 * text on every node and the table twin stay mandatory beside it. `safe` is a
 * viridis-like single lightness ramp through blue, teal and yellow, which
 * survives colour-blindness and greyscale print; its dark-theme run is
 * anchored dark→bright and its light-theme run bright→dark, so the low end
 * always sits nearest the surface. `mono` is the validated teal from round one.
 */
export const PALETTES: readonly PaletteSpec[] = [
  {
    key: "heat",
    name: "Heat · green → red",
    note: "Traffic-light reading. Not colour-blind safe: red and green collapse under deuteranopia, so node size text and the table twin carry the value too.",
    cvdSafe: false,
    stops: {
      light: [
        { L: 0.72, C: 0.16, h: 145 },
        { L: 0.80, C: 0.17, h: 98 },
        { L: 0.72, C: 0.17, h: 62 },
        { L: 0.60, C: 0.21, h: 30 },
        { L: 0.45, C: 0.17, h: 22 },
      ],
      dark: [
        { L: 0.60, C: 0.15, h: 148 },
        { L: 0.80, C: 0.16, h: 98 },
        { L: 0.74, C: 0.18, h: 60 },
        { L: 0.64, C: 0.22, h: 28 },
        { L: 0.55, C: 0.21, h: 20 },
      ],
    },
  },
  {
    key: "safe",
    name: "Safe · blue → yellow",
    note: "One lightness ramp through purple, blue, teal and yellow (viridis-like). Colour-blind safe and prints in grey.",
    cvdSafe: true,
    stops: {
      light: [
        { L: 0.78, C: 0.13, h: 105 },
        { L: 0.70, C: 0.15, h: 135 },
        { L: 0.58, C: 0.10, h: 190 },
        { L: 0.46, C: 0.12, h: 255 },
        { L: 0.34, C: 0.12, h: 300 },
      ],
      dark: [
        { L: 0.42, C: 0.13, h: 300 },
        { L: 0.50, C: 0.13, h: 255 },
        { L: 0.62, C: 0.11, h: 190 },
        { L: 0.76, C: 0.15, h: 135 },
        { L: 0.90, C: 0.16, h: 105 },
      ],
    },
  },
  {
    key: "mono",
    name: "Mono · teal",
    note: "The single-hue ramp validated in round one (validate_palette.js --ordinal, both themes).",
    cvdSafe: true,
    stops: {
      light: [
        { L: 0.765, C: 0.055, h: 190 },
        { L: 0.615, C: 0.095, h: 190 },
        { L: 0.40, C: 0.11, h: 190 },
      ],
      dark: [
        { L: 0.40, C: 0.06, h: 190 },
        { L: 0.56, C: 0.10, h: 190 },
        { L: 0.80, C: 0.13, h: 190 },
      ],
    },
  },
];

export function paletteSpec(key: PaletteKey): PaletteSpec {
  return PALETTES.find((palette) => palette.key === key) ?? PALETTES[0];
}

type Oklab = [number, number, number];

function toOklab({ L, C, h }: Oklch): Oklab {
  const radians = (h * Math.PI) / 180;
  return [L, C * Math.cos(radians), C * Math.sin(radians)];
}

function oklabToLinear([L, a, b]: Oklab): [number, number, number] {
  const l_ = L + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = L - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = L - 0.0894841775 * a - 1.2914855480 * b;
  const l = l_ ** 3;
  const m = m_ ** 3;
  const s = s_ ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
  ];
}

function gamma(channel: number): number {
  const c = Math.min(1, Math.max(0, channel));
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

function inGamut(rgb: [number, number, number]): boolean {
  return rgb.every((channel) => channel >= -0.0005 && channel <= 1.0005);
}

export interface FillColor {
  background: string;
  ink: string;
  /** Relative luminance of the fill, for anything that must sit on it. */
  luminance: number;
}

/** OKLab → sRGB hex, pulling chroma in until the colour is displayable. */
function toFill(lab: Oklab): FillColor {
  let [L, a, b] = lab;
  let rgb = oklabToLinear([L, a, b]);
  for (let attempt = 0; attempt < 40 && !inGamut(rgb); attempt += 1) {
    a *= 0.92;
    b *= 0.92;
    rgb = oklabToLinear([L, a, b]);
  }
  const [r, g, bl] = rgb.map((channel) => Math.min(1, Math.max(0, channel))) as [number, number, number];
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  const hex = "#" + [r, g, bl]
    .map((channel) => Math.round(gamma(channel) * 255).toString(16).padStart(2, "0"))
    .join("");
  return {
    background: hex,
    ink: luminance > 0.28 ? "rgba(0, 0, 0, .74)" : "rgba(255, 255, 255, .9)",
    luminance,
  };
}

export const LUT_STEPS = 48;

/** The palette sampled at LUT_STEPS points from low (0) to high (1). */
export function buildPaletteLut(key: PaletteKey, theme: ThemeKey): FillColor[] {
  const stops = paletteSpec(key).stops[theme].map(toOklab);
  const segments = stops.length - 1;
  return Array.from({ length: LUT_STEPS }, (_, index) => {
    const t = index / (LUT_STEPS - 1);
    const position = Math.min(segments - 1e-9, t * segments);
    const segment = Math.floor(position);
    const local = position - segment;
    const from = stops[segment];
    const to = stops[segment + 1];
    return toFill([
      from[0] + (to[0] - from[0]) * local,
      from[1] + (to[1] - from[1]) * local,
      from[2] + (to[2] - from[2]) * local,
    ]);
  });
}

export function fillAt(lut: readonly FillColor[], t: number): FillColor {
  const clamped = Math.min(1, Math.max(0, t));
  return lut[Math.round(clamped * (lut.length - 1))];
}

export function legendGradient(lut: readonly FillColor[]): string {
  const stops = lut
    .filter((_, index) => index % 4 === 0 || index === lut.length - 1)
    .map((fill, index, all) => `${fill.background} ${((index / (all.length - 1)) * 100).toFixed(1)}%`);
  return `linear-gradient(to right, ${stops.join(", ")})`;
}
