/**
 * Generate the bundled application icon from the in-app mark.
 *
 * The mark is React-owned and themed with CSS variables, so neither form is
 * directly usable by an icon compiler. This renders the same component to
 * static markup twice, substitutes the Default and Dark palettes declared in
 * `src/styles.css`, and lays both results out on Apple's 1024pt icon grid.
 * There is no second copy of the artwork to keep in sync.
 *
 * The Default artwork also feeds `tauri icon` for legacy and non-macOS output.
 * On macOS, both SVGs become appearance layers in an Icon Composer `.icon`
 * document. Xcode's asset compiler turns that document into `Assets.car` plus
 * an `AppIcon.icns` fallback, so macOS — rather than application code — chooses
 * the external icon appearance.
 *
 * The rasterised icon set is build output, not a tracked asset: the repository
 * ignores binary images wholesale, and the artwork's real source is the
 * component. `tauri build` regenerates it through `bun run icon`.
 *
 * Usage (from the repository root):
 *
 *     bun run icon
 */

import {
  copyFileSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { PrisenaMark } from "../src/components/PrisenaMark";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT_DIR = join(ROOT, "src-tauri", "icons");
const DEFAULT_SVG = join(OUT_DIR, "app-icon-default.svg");
const DARK_SVG = join(OUT_DIR, "app-icon-dark.svg");
const ICON_DOCUMENT = join(OUT_DIR, "AppIcon.icon");
const ICON_ASSETS = join(ICON_DOCUMENT, "Assets");
const COMPILED_DIR = join(OUT_DIR, "adaptive");

// Apple's macOS icon grid: the artwork occupies 824pt of a 1024pt canvas, so the
// tile matches the optical size of every other icon in the Dock.
const CANVAS = 1024;
const ARTWORK = 824;
const MARK_VIEWBOX = 512;

/** Read one `--product-mark-*` palette out of a stylesheet rule. */
function readPalette(selector: ":root" | '[data-theme="light"]'): Map<string, string> {
  const css = readFileSync(join(ROOT, "src", "styles.css"), "utf8");
  const start = css.indexOf(`${selector} {`);
  if (start === -1) throw new Error(`cannot find ${selector} palette in src/styles.css`);
  const rule = css.slice(start, css.indexOf("}", start));
  const palette = new Map<string, string>();
  for (const [, name, value] of rule.matchAll(/(--product-mark-[\w-]+)\s*:\s*([^;]+);/g)) {
    palette.set(name, value.trim());
  }
  if (palette.size === 0) throw new Error(`no --product-mark-* variables found in ${selector}`);
  return palette;
}

function buildIconSvg(palette: Map<string, string>): string {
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

function run(command: string, args: string[]) {
  const result = spawnSync(command, args, { cwd: ROOT, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(" ")} exited with ${result.status}`);
  }
}

const iconDocument = {
  fill: "automatic",
  groups: [
    {
      layers: [
        {
          "image-name": "app-icon-default.svg",
          name: "Default artwork",
          "opacity-specializations": [
            { value: 1 },
            { appearance: "dark", value: 0 },
          ],
        },
        {
          "image-name": "app-icon-dark.svg",
          name: "Dark artwork",
          "opacity-specializations": [
            { value: 0 },
            { appearance: "dark", value: 1 },
          ],
        },
      ],
      shadow: { kind: "neutral", opacity: 0.5 },
      specular: false,
      translucency: { enabled: false, value: 0 },
    },
  ],
  "supported-platforms": { squares: ["macOS"] },
};

rmSync(ICON_DOCUMENT, { recursive: true, force: true });
rmSync(COMPILED_DIR, { recursive: true, force: true });
mkdirSync(OUT_DIR, { recursive: true });
mkdirSync(ICON_ASSETS, { recursive: true });
mkdirSync(COMPILED_DIR, { recursive: true });

const defaultArtwork = buildIconSvg(readPalette('[data-theme="light"]'));
const darkArtwork = buildIconSvg(readPalette(":root"));
writeFileSync(DEFAULT_SVG, defaultArtwork);
writeFileSync(DARK_SVG, darkArtwork);
writeFileSync(join(ICON_ASSETS, "app-icon-default.svg"), defaultArtwork);
writeFileSync(join(ICON_ASSETS, "app-icon-dark.svg"), darkArtwork);
writeFileSync(join(ICON_DOCUMENT, "icon.json"), `${JSON.stringify(iconDocument, null, 2)}\n`);

console.log(`wrote Default and Dark artwork under ${OUT_DIR}`);
run("bun", ["run", "tauri", "icon", DEFAULT_SVG]);
run("xcrun", [
  "actool",
  ICON_DOCUMENT,
  "--compile",
  COMPILED_DIR,
  "--platform",
  "macosx",
  "--minimum-deployment-target",
  "14.0",
  "--app-icon",
  "AppIcon",
  "--output-partial-info-plist",
  join(COMPILED_DIR, "AppIcon.plist"),
  "--warnings",
  "--errors",
  "--notices",
]);
copyFileSync(join(COMPILED_DIR, "Assets.car"), join(OUT_DIR, "Assets.car"));
copyFileSync(join(COMPILED_DIR, "AppIcon.icns"), join(OUT_DIR, "AppIcon.icns"));
console.log("compiled system-selected macOS Default/Dark appearances");
