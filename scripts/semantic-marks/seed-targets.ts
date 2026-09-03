/**
 * Re-render the Target renditions from `DecidedTargetMark`.
 *
 * Additive and narrow: it rewrites only `marks/target/*\/renditions/`, because
 * `bootstrap.ts` clears the whole graph and running that now would take the
 * Structure and Storage namespaces with it. Use this whenever the component
 * that authors the Target mark changes, then `marks:write`.
 */
import { mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { TARGETS } from "../../prototypes/product-document-icons/ProductDocumentIconsPrototype";
import { DecidedTargetMark } from "../../prototypes/mark-sheet/decidedTargetMark";

const ROOT = "design/icon-system/marks/target";
const PROFILES = { standard: 16, "compact-12": 12 } as const;

const normalise = (markup: string, size: number) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}">${markup
    .replace(/^<svg[^>]*>/, "")
    .replace(/<\/svg>$/, "")
    .replace(/\s(aria-hidden|focusable)="[^"]*"/g, "")}</svg>`;

let written = 0;
const slugs = new Set(readdirSync(ROOT));
for (const t of TARGETS.filter((x) => x.support === "current")) {
  const slug = t.id.replace(/^target\./, "");
  if (!slugs.has(slug)) throw new Error(`no mark directory for ${t.id}`);
  for (const [profile, size] of Object.entries(PROFILES)) {
    const svg = normalise(
      renderToStaticMarkup(createElement(DecidedTargetMark, { mnemonic: t.mnemonic, fill: "currentColor", size })),
      size,
    );
    const path = join(ROOT, slug, "renditions", `${profile}.svg`);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, `${svg}\n`);
    written += 1;
  }
}
console.log(`re-rendered ${written} target renditions`);
