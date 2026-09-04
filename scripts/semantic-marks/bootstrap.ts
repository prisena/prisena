/**
 * Seed the Semantic Mark source graph from the prototypes that authored it.
 *
 * This ran once. `design/icon-system/` is the source of truth from then on, and
 * re-running this would overwrite authored edits with whatever the prototypes
 * happen to hold — the prototypes are the sketch, the graph is the record. It is
 * kept because how the graph was first populated is worth being able to read,
 * and because the extraction is the honest way to move 50 silhouettes without
 * retyping them.
 *
 * Everything geometric is rendered rather than transcribed: `StructureGlyph` and
 * `DecidedTargetMark` are the components that authored these shapes, so their
 * server-rendered output is the shape, not an approximation of it.
 */
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ALL_CURRENT_NODES, ROLES, StructureGlyph } from "../../prototypes/data-format-icons/DataFormatIconsPrototype";
import { TARGETS } from "../../prototypes/product-document-icons/ProductDocumentIconsPrototype";
import { DecidedTargetMark } from "../../prototypes/mark-sheet/decidedTargetMark";

const ROOT = "design/icon-system";
const SURFACES = { dark: "#191a1b", light: "#fafafd" } as const;

const write = (rel: string, body: string) => {
  const path = join(ROOT, rel);
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, body.endsWith("\n") ? body : `${body}\n`);
};
const json = (rel: string, value: unknown) => write(rel, JSON.stringify(value, null, 2));

/**
 * Strip the prototype's presentation off a rendered mark.
 *
 * The components carry classes, CSS variables and inline sizes that belong to
 * the sketch. What the graph stores is geometry in a 16-unit box, coloured by
 * `currentColor`, so a consumer decides the size and the colour.
 */
function normalise(markup: string, viewBox = "0 0 16 16"): string {
  const inner = markup.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
  const cleaned = inner
    .replace(/\sclass="[^"]*"/g, "")
    .replace(/\sstyle="[^"]*"/g, "")
    .replace(/\s(aria-hidden|focusable)="[^"]*"/g, "");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${viewBox}">${cleaned}</svg>`;
}

const slug = (id: string) => id.replace(/^[a-z]+[.:]/, "").replace(/[^a-zA-Z0-9]+/g, "-").toLowerCase();

rmSync(ROOT, { recursive: true, force: true });

// ---------------------------------------------------------------- root ------

json("registry.json", {
  schemaVersion: 1,
  decision: "ADR-0094",
  surfaces: SURFACES,
  contrastFloor: 4.5,
  namespaces: {
    target: {
      admitted: true,
      renderProfiles: ["compact-12", "standard"],
      colorOwner: "per-mark",
      decisions: ["ADR-0095", "ADR-0096", "ADR-0097"],
      note: "Identity spends its own hue and two letters. The frame is dropped at compact-12; that is a separate authored rendition, not this one scaled.",
    },
    structure: {
      admitted: true,
      renderProfiles: ["standard"],
      colorOwner: "none",
      decisions: ["ADR-0095", "ADR-0097", "ADR-0099"],
      note: "One drawing serving 16px and above. ADR-0097 measured one pair of 1225 merging only at 12px and declined to buy a compact profile for it.",
    },
    storage: {
      admitted: false,
      renderProfiles: ["compact-12", "compact-16", "presentation-24", "presentation-32"],
      colorOwner: "per-namespace",
      decisions: ["ADR-0097"],
      note: "Declared, not populated. The cores branch on size and are drawn procedurally in the prototype; they have no authored SVG yet, and the compiler checks coverage only for an admitted namespace.",
    },
  },
});

json("tombstones.json", {
  note: "Retired mark IDs. An ID here is never reused, and a mark may not claim it.",
  retired: [],
});

// -------------------------------------------------------------- targets -----

const targetBindings: Record<string, string> = {};
const shipping = TARGETS.filter((t) => t.support === "current");
for (const t of shipping) {
  const dir = `marks/target/${slug(t.id)}`;
  const markId = t.id;
  json(`${dir}/mark.json`, {
    id: markId,
    namespace: "target",
    meaning: `${t.name} as an inspection target.`,
    mnemonic: t.mnemonic,
    colorOwner: markId,
    renditions: {
      standard: { kind: "authored", source: "renditions/standard.svg" },
      "compact-12": { kind: "authored", source: "renditions/compact-12.svg" },
    },
  });
  json(`${dir}/color.json`, {
    seed: t.candidateColor,
    seedSource: t.seedSource,
    derivation: {
      space: "oklab",
      move: "lightness-only",
      floor: 4.5,
      note: "Hue and chroma are left alone so the value stays recognisably the brand's; only lightness moves, and only until it clears the floor against the surface.",
    },
  });
  json(`${dir}/provenance.json`, { seedNote: t.sourceNote, decisions: ["ADR-0095", "ADR-0096"] });
  write(
    `${dir}/renditions/standard.svg`,
    normalise(renderToStaticMarkup(createElement(DecidedTargetMark, { mnemonic: t.mnemonic, fill: "currentColor", size: 16 }))),
  );
  write(
    `${dir}/renditions/compact-12.svg`,
    normalise(
      renderToStaticMarkup(createElement(DecidedTargetMark, { mnemonic: t.mnemonic, fill: "currentColor", size: 12 })),
      "0 0 12 12",
    ),
  );
  targetBindings[t.id] = markId;
}
json("bindings/target.json", {
  note: "Target kind to mark. The Format Adapter resolves a typed target kind here; nothing classifies a string.",
  bindings: targetBindings,
});

// ------------------------------------------------------------ structure -----

const byGlyph = new Map<string, (typeof ALL_CURRENT_NODES)[number][]>();
for (const n of ALL_CURRENT_NODES) byGlyph.set(n.glyphId, [...(byGlyph.get(n.glyphId) ?? []), n]);

const structureBindings: { format: string; nativeKind: string; role: string; mark: string }[] = [];
for (const [glyphId, nodes] of byGlyph) {
  const markId = `structure.${slug(glyphId)}`;
  const dir = `marks/structure/${slug(glyphId)}`;
  const users = [...new Set(nodes.map((n) => n.format))];
  const roles = [...new Set(nodes.map((n) => n.role))];
  const provider = glyphId.startsWith("codicon:");

  json(`${dir}/mark.json`, {
    id: markId,
    namespace: "structure",
    meaning: nodes[0].detail,
    colorOwner: null,
    drawnFor: nodes.map((n) => n.nativeKind),
    renditions: provider
      ? { standard: { kind: "provider", provider: "codicon", name: glyphId.slice("codicon:".length) } }
      : { standard: { kind: "authored", source: "renditions/standard.svg" } },
  });
  json(`${dir}/provenance.json`, {
    formats: users,
    roles,
    decisions: roles.length > 1 || users.length > 1 ? ["ADR-0095", "ADR-0099"] : ["ADR-0095"],
    note:
      users.length > 1
        ? "Shared across formats under ADR-0099: the concept is the same, and the format is carried by the Target Icon."
        : "Drawn for one format's node kind.",
  });
  if (!provider) {
    write(
      `${dir}/renditions/standard.svg`,
      normalise(renderToStaticMarkup(createElement(StructureGlyph, { node: nodes[0], size: 16, monochrome: true }))),
    );
  }
  for (const n of nodes) structureBindings.push({ format: n.format, nativeKind: n.nativeKind, role: n.role, mark: markId });
}
json("bindings/structure.json", {
  note: "Native Kind to mark, per format. Several kinds may resolve to one mark across formats; ADR-0099 forbids two kinds of the SAME format sharing one.",
  roles: Object.fromEntries(Object.entries(ROLES).map(([k, v]) => [k, { semanticId: v.semanticId, label: v.label }])),
  bindings: structureBindings.sort((a, b) => a.format.localeCompare(b.format) || a.nativeKind.localeCompare(b.nativeKind)),
});

console.log(`seeded ${shipping.length} target marks and ${byGlyph.size} structure marks into ${ROOT}`);
