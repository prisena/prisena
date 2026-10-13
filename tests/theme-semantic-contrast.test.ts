import { describe, expect, test } from "bun:test";
import { stylesheet as css } from "./stylesheet";

const darkTokens = readThemeTokens(":root");
const lightTokens = readThemeTokens('[data-theme="light"]');

/*
 * The storage-era tones: the Data Type, codec, compression-ratio and sort
 * colours `src/styles/tokens.css` declares for small tinted tags. ADR-0155's
 * phase P8 removed 19 of them by mistake on 2026-09-28 and they were restored
 * the same day with the marks the Inspection Document draws again.
 */
const storageTokenNames = [
  "type-number",
  "type-text",
  "type-temporal",
  "type-boolean",
  "type-nested",
  "type-binary",
  "type-other",
  "codec-zstd",
  "codec-snappy",
  "codec-gzip",
  "codec-brotli",
  "codec-lz4",
  "codec-plain",
  "ratio-below-one",
  "ratio-low",
  "ratio-moderate",
  "ratio-elevated",
  "ratio-high",
  "sort-ascending",
  "sort-descending",
] as const;

/** A byte view's parts (ADR-0178), one hue each. */
const byteToneNames = ["byte-header", "byte-repetition", "byte-definition", "byte-values", "byte-opaque"] as const;

describe("semantic theme contrast", () => {
  test("keeps the title bar foreground readable in both themes", () => {
    for (const tokens of [darkTokens, lightTokens]) {
      expect(contrast(tokens["titlebar-foreground"], tokens["surface-titlebar"]))
        .toBeGreaterThanOrEqual(4.5);
    }
  });

  test("keeps SQL comments readable in both code themes", () => {
    for (const tokens of [darkTokens, lightTokens]) {
      expect(contrast(tokens["sql-syntax-comment"], tokens["surface-code"]))
        .toBeGreaterThanOrEqual(4.5);
    }
  });

  test("uses the VS Code Light+ and Dark+ SQL semantic palettes", () => {
    expect(sqlPalette(darkTokens)).toEqual([
      "#569cd6", "#9cdcfe", "#ce9178", "#b5cea8", "#6a9955", "#d4d4d4", "#d4d4d4",
    ]);
    expect(sqlPalette(lightTokens)).toEqual([
      "#0000ff", "#001080", "#a31515", "#098658", "#008000", "#000000", "#000000",
    ]);
  });

  test("routes static SQL highlighting through the semantic SQL palette", () => {
    for (const role of [
      "keyword",
      "identifier",
      "string",
      "number",
      "comment",
      "operator",
      "punctuation",
    ]) {
      expect(css).toContain(
        `.sql-token--${role} { color: var(--sql-syntax-${role})`,
      );
    }
  });

  test("keeps small storage tags readable on table and inspector surfaces", () => {
    // Encoded Virtual Table cells draw in one of these tones too.
    expect(css).toContain(".virtual-table__cell.is-tone-encoded { --virtual-column-tone: var(--type-binary); }");
    for (const tokens of [darkTokens, lightTokens]) {
      for (const name of storageTokenNames) {
        const foreground = tokens[name];
        expect(foreground).toBeDefined();
        for (const surface of ["surface-code", "surface-sidebar"] as const) {
          const tintedBackground = mix(foreground, tokens[surface], 0.1);
          expect(contrast(foreground, tintedBackground)).toBeGreaterThanOrEqual(4.5);
        }
      }
    }
  });
});

describe("byte view tones", () => {
  test("give every part of a byte view its own hue, apart from the accent", () => {
    // Repetition and definition levels once drew the same violet.
    expect(css).toMatch(/\.is-header \{ --byte-tone: var\(--byte-header\); \}/);
    expect(css).toMatch(/\.is-structure \{ --byte-tone: var\(--byte-repetition\); \}/);
    expect(css).toMatch(/\.is-presence \{ --byte-tone: var\(--byte-definition\); \}/);
    expect(css).toMatch(/:is\(\.is-values, \.is-dictionary\) \{ --byte-tone: var\(--byte-values\); \}/);
    expect(css).toMatch(/\.is-opaque \{ --byte-tone: var\(--byte-opaque\); \}/);
    for (const tokens of [darkTokens, lightTokens]) {
      const tones = byteToneNames.map((name) => tokens[name]);
      for (const tone of tones) expect(tone).toBeDefined();
      expect(new Set([...tones, tokens.accent, tokens["accent-strong"]]).size).toBe(tones.length + 2);
    }
  });

  test("keep a byte readable on its part's tint of the page", () => {
    // A byte is drawn in its part's tone, part way to the text, on a 10% tint
    // of that tone over the page's own surface; every other header field on 18%.
    expect(css).toContain("color: color-mix(in srgb, var(--byte-tone) 72%, var(--text-primary)); background: color-mix(in srgb, var(--byte-tone) 10%, transparent); }");
    expect(css).toContain(".document-bytes__byte.is-header.is-field-alt { background: color-mix(in srgb, var(--byte-tone) 18%, transparent); }");
    for (const tokens of [darkTokens, lightTokens]) {
      for (const name of byteToneNames) {
        const foreground = mix(tokens[name], tokens["text-primary"], 0.72);
        for (const tint of name === "byte-header" ? [0.1, 0.18] : [0.1]) {
          expect(contrast(foreground, mix(tokens[name], tokens["surface-workbench"], tint))).toBeGreaterThanOrEqual(4.5);
        }
      }
    }
  });

  test("draw a byte flat, never as a key", () => {
    // A byte once sat on a rounded tint with a darker line under it, apart
    // from its neighbours: a key, where the page draws evidence flat.
    const byteRules = css.match(/[^{}]*\.document-bytes__(?:byte|char)[^{}]*\{[^}]*\}/g) ?? [];
    expect(byteRules.length).toBeGreaterThan(0);
    for (const rule of byteRules) {
      expect(rule).not.toMatch(/border-radius|box-shadow:(?!\s*none)/);
    }
    // Nor are the rows framed: they sit on the page as a listing does.
    const frame = /\.document-bytes-panel > \.document-bytes-browser \{([^}]*)\}/.exec(css)?.[1] ?? "";
    expect(frame).toContain("border-top: 1px solid var(--border-section)");
    expect(frame).not.toMatch(/background|border-radius|border:/);
  });
});

describe("byte selection", () => {
  test("outranks every part's tint and a field's outline, and keeps the selected bytes readable on its wash in both themes", () => {
    // A header field's alternate shade once outranked the selection, leaving
    // the reader's byte white on a pale tint.
    const tint = /\.document-bytes__byte\.is-header\.is-field-alt \{/.exec(css)!.index;
    const field = css.indexOf(".document-bytes__byte:is(.is-field-hover, .is-field-selected).is-run-end::after {");
    const selection = '.document-bytes__rows :is(.document-bytes__byte[aria-selected="true"], .document-bytes__char.is-selected)';
    // Washed alone, as a part is tinted, the selection read as one more part:
    // the region it covers is outlined in accent too.
    const selected = css.indexOf(`${selection} { position: relative; color: var(--accent-fg); background: var(--selection-row); }`);
    const outline = css.indexOf(`${selection}::after { position: absolute; inset: 0; border: 0 solid var(--accent);`);
    const edges = ["top", "bottom", "start", "end"].map((edge) => css.indexOf(`.document-bytes__rows .is-selected.is-edge-${edge}::after {`));
    const focus = css.indexOf(".document-bytes__rows :is(.document-bytes__byte, .document-bytes__char).is-focus { color: var(--on-accent); background: var(--accent-strong);");
    expect(tint).toBeGreaterThan(-1);
    expect(field).toBeGreaterThan(tint);
    expect(selected).toBeGreaterThan(field);
    expect(outline).toBeGreaterThan(selected);
    for (const edge of edges) expect(edge).toBeGreaterThan(outline);
    expect(focus).toBeGreaterThan(Math.max(...edges));
    expect(css).toContain(".document-bytes__strip-mark { position: absolute; top: 0; bottom: 0; min-width: 2px; background: var(--selection-row); box-shadow: inset 0 0 0 1px var(--accent); }");
    for (const [selector, tokens] of [[":root", darkTokens], ['[data-theme="light"]', lightTokens]] as const) {
      // The wash is translucent: what the reader sees is it over the page's surface.
      const wash = readTranslucentToken(selector, "selection-row");
      expect(contrast(tokens["accent-fg"]!, mix(wash.color, tokens["surface-workbench"]!, wash.alpha))).toBeGreaterThanOrEqual(4.5);
      expect(contrast(tokens["on-accent"] ?? darkTokens["on-accent"]!, tokens["accent-strong"]!)).toBeGreaterThanOrEqual(4.5);
    }
  });
});

/** A theme's `rgba(r, g, b, a)` token, as its colour and its opacity. */
function readTranslucentToken(selector: string, name: string) {
  const marker = `${selector} {`;
  const start = css.indexOf(marker) + marker.length;
  const block = css.slice(start, css.indexOf("\n}", start));
  const match = new RegExp(`--${name}:\\s*rgba\\((\\d+),\\s*(\\d+),\\s*(\\d+),\\s*([.\\d]+)\\)`).exec(block);
  if (match === null) throw new Error(`Missing translucent --${name} in ${selector}`);
  const [red, green, blue] = match.slice(1, 4).map((channel) => Number(channel).toString(16).padStart(2, "0"));
  return { color: `#${red}${green}${blue}`, alpha: Number(match[4]) };
}

function sqlPalette(tokens: Record<string, string>) {
  return ["keyword", "identifier", "string", "number", "comment", "operator", "punctuation"]
    .map((role) => tokens[`sql-syntax-${role}`]);
}

function readThemeTokens(selector: string) {
  const marker = `${selector} {`;
  const start = css.indexOf(marker);
  if (start === -1) throw new Error(`Missing ${selector} theme block`);
  const bodyStart = start + marker.length;
  const end = css.indexOf("\n}", bodyStart);
  const block = css.slice(bodyStart, end);
  return Object.fromEntries(
    [...block.matchAll(/--([a-z0-9-]+):\s*(#[0-9a-f]{6})\s*;/gi)]
      .map((match) => [match[1], match[2]]),
  );
}

function contrast(foreground: string, background: string) {
  const foregroundLuminance = luminance(foreground);
  const backgroundLuminance = luminance(background);
  return (Math.max(foregroundLuminance, backgroundLuminance) + 0.05)
    / (Math.min(foregroundLuminance, backgroundLuminance) + 0.05);
}

function luminance(color: string) {
  const [red, green, blue] = rgb(color).map((channel) => channel <= 0.04045
    ? channel / 12.92
    : ((channel + 0.055) / 1.055) ** 2.4);
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function mix(foreground: string, background: string, foregroundShare: number) {
  const foregroundChannels = rgb(foreground);
  const backgroundChannels = rgb(background);
  const channels = foregroundChannels.map((channel, index) => (
    channel * foregroundShare + backgroundChannels[index] * (1 - foregroundShare)
  ));
  return `#${channels.map((channel) => Math.round(channel * 255)
    .toString(16)
    .padStart(2, "0")).join("")}`;
}

function rgb(color: string) {
  return [1, 3, 5].map((offset) => (
    Number.parseInt(color.slice(offset, offset + 2), 16) / 255
  ));
}
