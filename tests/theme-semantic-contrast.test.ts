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
