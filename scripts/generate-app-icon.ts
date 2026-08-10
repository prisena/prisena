/**
 * Generate the bundled application icon from the in-app mark.
 *
 * The mark is React-owned and themed with CSS variables, so neither form is
 * directly usable by an icon rasteriser. This renders the same component to
 * static markup, substitutes the dark palette declared in `src/styles.css`, and
 * lays the result out on Apple's 1024pt icon grid before handing it to
 * `tauri icon`. There is no second copy of the artwork to keep in sync.
 *
 * The rasterised icon set is build output, not a tracked asset: the repository
 * ignores binary images wholesale, and the artwork's real source is the
 * component. `tauri build` regenerates it through `bun run icon`.
 *
 * Usage (from the repository root):
 *
 *     bun run icon
 */

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { PrisenaMark } from "../src/components/PrisenaMark";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT_DIR = join(ROOT, "src-tauri", "icons");
const OUT_SVG = join(OUT_DIR, "app-icon.svg");

// Apple's macOS icon grid: the artwork occupies 824pt of a 1024pt canvas, so the
// tile matches the optical size of every other icon in the Dock.
const CANVAS = 1024;
const ARTWORK = 824;
const MARK_VIEWBOX = 512;

/** Read the dark `--product-mark-*` palette out of the stylesheet's `:root`. */
function readPalette(): Map<string, string> {
  const css = readFileSync(join(ROOT, "src", "styles.css"), "utf8");
  const root = css.slice(css.indexOf(":root {"), css.indexOf("}", css.indexOf(":root {")));
  const palette = new Map<string, string>();
  for (const [, name, value] of root.matchAll(/(--product-mark-[\w-]+)\s*:\s*([^;]+);/g)) {
    palette.set(name, value.trim());
  }
  if (palette.size === 0) throw new Error("no --product-mark-* variables found in :root");
  return palette;
}

function buildIconSvg(): string {
  const palette = readPalette();
  const markup = renderToStaticMarkup(createElement(PrisenaMark));

  const open = markup.indexOf("<svg");
  const close = markup.lastIndexOf("</svg>");
  if (open === -1 || close === -1) throw new Error("PrisenaMark did not render an <svg> root");
  const inner = markup.slice(markup.indexOf(">", open) + 1, close);

  const resolved = inner.replace(/var\((--product-mark-[\w-]+)\)/g, (whole, name: string) => {
    const value = palette.get(name);
    if (!value) throw new Error(`${whole} is used by the mark but not declared in :root`);
    return value;
  });

  const scale = ARTWORK / MARK_VIEWBOX;
  const offset = (CANVAS - ARTWORK) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${CANVAS}" height="${CANVAS}" viewBox="0 0 ${CANVAS} ${CANVAS}" fill="none" stroke="none" shape-rendering="geometricPrecision">
  <g transform="translate(${offset} ${offset}) scale(${scale})">
${resolved}
  </g>
</svg>
`;
}

mkdirSync(OUT_DIR, { recursive: true });
writeFileSync(OUT_SVG, buildIconSvg());
console.log(`wrote ${OUT_SVG}`);
console.log("next: bun run tauri icon src-tauri/icons/app-icon.svg");
