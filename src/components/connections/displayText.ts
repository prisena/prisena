/**
 * The native display-text rules (`sftp_settings.rs`
 * `is_unsafe_display_character`, `application_settings.rs`
 * `is_valid_bounded_text`), mirrored so a form reports a refused name in its
 * own words before the native sheet opens (WP11b review F11). Native
 * validation stays the authority; these ranges are copied from it exactly.
 */

const encoder = new TextEncoder();
const utf8Bytes = (value: string) => encoder.encode(value).length;

/** The common display-name bound shared by every Connection and mounted path. */
export const MAX_DISPLAY_NAME_BYTES = 256;

type Range = readonly [number, number];

/** Unicode general category Cf (the Unicode 15 table native uses). */
const FORMAT: readonly Range[] = [
  [0x00ad, 0x00ad], [0x0600, 0x0605], [0x061c, 0x061c], [0x06dd, 0x06dd], [0x070f, 0x070f],
  [0x0890, 0x0891], [0x08e2, 0x08e2], [0x180e, 0x180e], [0x200b, 0x200f], [0x202a, 0x202e],
  [0x2060, 0x2064], [0x2066, 0x206f], [0xfeff, 0xfeff], [0xfff9, 0xfffb], [0x110bd, 0x110bd],
  [0x110cd, 0x110cd], [0x13430, 0x1343f], [0x1bca0, 0x1bca3], [0x1d173, 0x1d17a], [0xe0001, 0xe0001],
  [0xe0020, 0xe007f],
];

/** Unicode general category Zs, except U+0020 SPACE itself. */
const SPACES: readonly Range[] = [
  [0x00a0, 0x00a0], [0x1680, 0x1680], [0x2000, 0x200a], [0x202f, 0x202f], [0x205f, 0x205f],
  [0x3000, 0x3000],
];

/** Default_Ignorable_Code_Point (DerivedCoreProperties, Unicode 15.1). */
const DEFAULT_IGNORABLE: readonly Range[] = [
  [0x00ad, 0x00ad], [0x034f, 0x034f], [0x061c, 0x061c], [0x115f, 0x1160], [0x17b4, 0x17b5],
  [0x180b, 0x180f], [0x200b, 0x200f], [0x202a, 0x202e], [0x2060, 0x206f], [0x3164, 0x3164],
  [0xfe00, 0xfe0f], [0xfeff, 0xfeff], [0xffa0, 0xffa0], [0xfff0, 0xfff8], [0x1bca0, 0x1bca3],
  [0x1d173, 0x1d17a], [0xe0000, 0xe0fff],
];

const within = (ranges: readonly Range[], codePoint: number) =>
  ranges.some(([low, high]) => codePoint >= low && codePoint <= high);

/**
 * A character a native sheet could lay out as a new line, a reordered run,
 * a space nobody can tell apart from one, or nothing at all: Cc (C0, DEL and
 * C1, U+0085 included), U+2028/U+2029, Cf, every Zs except U+0020, and every
 * default-ignorable code point. Combining marks of real scripts stay allowed.
 */
export function isUnsafeDisplayCharacter(codePoint: number): boolean {
  return codePoint <= 0x1f
    || (codePoint >= 0x7f && codePoint <= 0x9f)
    || codePoint === 0x2028
    || codePoint === 0x2029
    || within(FORMAT, codePoint)
    || within(SPACES, codePoint)
    || within(DEFAULT_IGNORABLE, codePoint);
}

function codePoints(value: string): number[] {
  return Array.from(value, (character) => character.codePointAt(0) ?? 0);
}

/** Unicode White_Space, which Rust's `str::trim` removes (unlike JS `trim`, it includes U+0085 and not U+FEFF). */
const WHITE_SPACE: readonly Range[] = [
  [0x0009, 0x000d], [0x0020, 0x0020], [0x0085, 0x0085], [0x00a0, 0x00a0], [0x1680, 0x1680],
  [0x2000, 0x200a], [0x2028, 0x2029], [0x202f, 0x202f], [0x205f, 0x205f], [0x3000, 0x3000],
];

/** Native's `value.trim() == value`. */
function trimmed(points: readonly number[]): boolean {
  return points.length === 0
    || (!within(WHITE_SPACE, points[0]) && !within(WHITE_SPACE, points[points.length - 1]));
}

/**
 * A name native shows in its own sheets (SFTP and FTPS Connections):
 * non-empty, at most 256 UTF-8 bytes, no leading or trailing space, and no
 * unsafe display character.
 */
export function validSheetDisplayName(name: string): boolean {
  const points = codePoints(name);
  return name.length > 0
    && utf8Bytes(name) <= MAX_DISPLAY_NAME_BYTES
    && trimmed(points)
    && !points.some(isUnsafeDisplayCharacter);
}

/**
 * A mounted path's name (native `is_valid_bounded_text`): non-empty, at
 * most 256 UTF-8 bytes, no leading or trailing space, and no C0 control or
 * DEL.
 */
export function validMountDisplayName(name: string): boolean {
  const points = codePoints(name);
  return name.length > 0
    && utf8Bytes(name) <= MAX_DISPLAY_NAME_BYTES
    && trimmed(points)
    && !points.some((codePoint) => codePoint <= 0x1f || codePoint === 0x7f);
}
