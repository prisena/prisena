/**
 * Turn an observed reference seed into the value that actually paints.
 *
 * The seeds are upstream brand colours. Measured against the real sidebars,
 * seven of the fourteen fail a 3:1 non-text contrast floor somewhere — and the
 * worse surface is light, not dark: dark loses only Avro (1.18:1) and Hudi
 * (1.47:1), while light loses RocksDB, ORC, Iceberg, Parquet and Delta Lake.
 * `docs/research/target-identity-colors-and-trademark-boundaries.md` anticipated
 * this, recording the seeds as ancestry that "does not override Prisena's
 * color-distance, contrast, monochrome, or no-label acceptance gates".
 *
 * Lightness moves in OKLab and hue and chroma direction are left alone, so a
 * derived value still reads as descended from its seed. That matters against the
 * alternatives: forcing one value to clear both surfaces, or dropping to a tinted
 * fill, also reaches 3:1 but collapses the closest pair across the fourteen from
 * dE 5.6 to 1.0 and 1.8 respectively — they buy contrast by pulling every hue to
 * the same lightness, which is the wrong trade for a palette whose job is telling
 * fourteen identities apart. This keeps it at 5.5.
 */

const NON_TEXT_CONTRAST_FLOOR = 3;

type Rgb = readonly [number, number, number];

const toLinear = (channel: number): number => {
  const c = channel / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
};

const toSrgb = (value: number): number => {
  const v = value <= 0.0031308 ? value * 12.92 : 1.055 * Math.pow(value, 1 / 2.4) - 0.055;
  return Math.round(Math.max(0, Math.min(1, v)) * 255);
};

export const hexToRgb = (hex: string): Rgb => {
  const h = hex.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)) as unknown as Rgb;
};

const rgbToHex = (rgb: Rgb): string =>
  `#${rgb.map((v) => v.toString(16).padStart(2, "0")).join("")}`;

const rgbToOklab = ([r, g, b]: Rgb): [number, number, number] => {
  const lr = toLinear(r), lg = toLinear(g), lb = toLinear(b);
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  return [
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
  ];
};

const oklabToRgb = ([L, A, B]: [number, number, number]): Rgb => {
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3;
  const s = (L - 0.0894841775 * A - 1.2914855480 * B) ** 3;
  return [
    toSrgb(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    toSrgb(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    toSrgb(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
  ];
};

const relativeLuminance = (rgb: Rgb): number => {
  const [r, g, b] = rgb.map(toLinear);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

export const contrastRatio = (a: Rgb, b: Rgb): number => {
  const [hi, lo] = [relativeLuminance(a), relativeLuminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

/**
 * The rendered value for one seed on one surface: the nearest lightness to the
 * seed's own that clears the floor, so a colour already passing is left alone.
 */
export function deriveTargetColour(
  seedHex: string,
  surfaceHex: string,
  floor: number = NON_TEXT_CONTRAST_FLOOR,
): string {
  const seed = hexToRgb(seedHex);
  const surface = hexToRgb(surfaceHex);
  if (contrastRatio(seed, surface) >= floor) {
    return seedHex;
  }

  const [seedL, A, B] = rgbToOklab(seed);
  // A dark surface needs the mark lighter than its seed, a light surface darker.
  const lighten = relativeLuminance(surface) < 0.5;
  let lo = lighten ? seedL : 0;
  let hi = lighten ? 1 : seedL;
  let best = seed;

  for (let i = 0; i < 48; i += 1) {
    const mid = (lo + hi) / 2;
    const candidate = oklabToRgb([mid, A, B]);
    if (contrastRatio(candidate, surface) >= floor) {
      best = candidate;
      if (lighten) hi = mid; else lo = mid;
    } else if (lighten) {
      lo = mid;
    } else {
      hi = mid;
    }
  }
  return rgbToHex(best);
}
