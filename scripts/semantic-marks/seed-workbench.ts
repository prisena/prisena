/**
 * Seed the Workbench namespace: the Shell's own marks, as ADR-0105 admitted them.
 *
 * This ran once, on 2026-09-05. From then on `design/icon-system/` is the
 * source, and re-running this would overwrite authored edits with the state
 * the Shell was in that day. It is kept because how the namespace was first
 * populated is worth being able to read: 57 names `WorkbenchIcon` had mapped
 * to pinned Codicons since ADR-0032, and 10 marks `Glyphs.tsx` drew by hand
 * because a font glyph could not do the job.
 *
 * Additive, like `seed-storage.ts`: it writes only under `marks/workbench/`,
 * `bindings/workbench.json` and the one namespace entry in `registry.json`,
 * and never removes anything.
 *
 * The Codicon marks are provider renditions — the registry records which
 * glyph a name draws, and the pinned package keeps drawing it, so ADR-0032's
 * boundary is unchanged. The hand-drawn marks are transcribed from
 * `Glyphs.tsx` path by path, with the stroke treatment `tokens.css` gave them
 * written onto the root element so each file stands on its own outside the
 * Workbench's stylesheet; in the product the surface's CSS still governs.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const ROOT = "design/icon-system";

const write = (rel: string, body: string) => {
  const path = join(ROOT, rel);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, body.endsWith("\n") ? body : `${body}\n`);
};
const json = (rel: string, value: unknown) => write(rel, JSON.stringify(value, null, 2));
const kebab = (name: string) => name.replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase();

// --------------------------------------------------------- provided marks --

/** Every name `WorkbenchIcon` drew with a Codicon, and what the name means in the Shell. */
const PROVIDED: Record<string, { codicon: string; meaning: string }> = {
  add: { codicon: "add", meaning: "Add: a new Connection in the Connections Activity." },
  arrow: { codicon: "symbol-array", meaning: "The Arrow batches page of a Run." },
  arrowDown: { codicon: "arrow-down", meaning: "Down: the next find result, a descending sort, the selection below the viewport." },
  arrowLeft: { codicon: "arrow-left", meaning: "Back: the previous route, or the Phase Pair overview." },
  arrowUp: { codicon: "arrow-up", meaning: "Up: the previous find result, an ascending sort, the selection above the viewport." },
  check: { codicon: "check", meaning: "Chosen: the option a menu currently holds." },
  clearAll: { codicon: "clear-all", meaning: "Clear every item." },
  close: { codicon: "close", meaning: "Close a Tab, a Panel or a popover." },
  chevron: { codicon: "chevron-right", meaning: "A destination or a step forward: the drill on a link, the next page." },
  chevronDown: { codicon: "chevron-down", meaning: "Disclosed: a folded region that is open." },
  chevronLeft: { codicon: "chevron-left", meaning: "A step back: the previous page." },
  columns: { codicon: "split-horizontal", meaning: "Columns side by side." },
  compare: { codicon: "arrow-swap", meaning: "Paired: Phase Pair Artifact A against Artifact B." },
  connections: { codicon: "plug", meaning: "The Connections Activity." },
  generator: { codicon: "database", meaning: "The Data generator Activity." },
  duplicate: { codicon: "copy", meaning: "Duplicate." },
  error: { codicon: "error-small", meaning: "Failed: an operation that did not complete. A Status Glyph companion, coloured by the surface." },
  evidence: { codicon: "output", meaning: "The Evidence Tool." },
  explorer: { codicon: "files", meaning: "The Explorer Activity." },
  filter: { codicon: "filter", meaning: "Filter the list." },
  flow: { codicon: "arrow-right", meaning: "Becomes: a physical type read as a logical one, an encoding stage feeding the next, a query table bound to its file." },
  folder: { codicon: "folder", meaning: "A directory in the Explorer." },
  folderOpen: { codicon: "folder-opened", meaning: "An opened directory in the Explorer." },
  bottomPanel: { codicon: "layout-panel", meaning: "The Bottom Panel." },
  introspect: { codicon: "inspect", meaning: "Introspect a Page: the explicit live read." },
  maximize: { codicon: "screen-full", meaning: "Maximize the Panel." },
  more: { codicon: "more", meaning: "More actions." },
  move: { codicon: "arrow-swap", meaning: "Move without rereading: a Tab to another Pane, a Tool to another Region." },
  navigate: { codicon: "arrow-right", meaning: "Go to the route." },
  outline: { codicon: "list-tree", meaning: "The Outline Tool." },
  page: { codicon: "file-binary", meaning: "A physical Page route." },
  pageData: { codicon: "file-binary", meaning: "A Data Page, revision unknown." },
  panelAlignCenter: { codicon: "layout-panel-center", meaning: "Bottom Panel Alignment: center." },
  panelAlignJustify: { codicon: "layout-panel-justify", meaning: "Bottom Panel Alignment: justify." },
  panelAlignLeft: { codicon: "layout-panel-left", meaning: "Bottom Panel Alignment: left." },
  panelAlignRight: { codicon: "layout-panel-right", meaning: "Bottom Panel Alignment: right." },
  plan: { codicon: "type-hierarchy", meaning: "The Plan phases of a Run." },
  preview: { codicon: "preview", meaning: "The Preview Tool." },
  query: { codicon: "search", meaning: "The Query Session." },
  refresh: { codicon: "refresh", meaning: "Refresh." },
  range: { codicon: "list-ordered", meaning: "A folded range of members." },
  restore: { codicon: "screen-normal", meaning: "Restore the Panel." },
  results: { codicon: "table", meaning: "The Run Result Tool." },
  root: { codicon: "folder-opened", meaning: "The Workspace Root." },
  run: { codicon: "run", meaning: "Run the query." },
  schema: { codicon: "symbol-structure", meaning: "The Schema route." },
  search: { codicon: "search", meaning: "Search: the Command Center's Quick Access." },
  settings: { codicon: "settings-gear", meaning: "Application Settings." },
  customizeLayout: { codicon: "layout", meaning: "Customize Layout." },
  primarySidebar: { codicon: "layout-sidebar-left", meaning: "The Primary Side Bar." },
  secondarySidebar: { codicon: "layout-sidebar-right", meaning: "The Secondary Side Bar." },
  split: { codicon: "split-horizontal", meaning: "Split the Pane." },
  sortable: { codicon: "unfold", meaning: "A sortable column at rest." },
  tabGroup: { codicon: "multiple-windows", meaning: "A Pane's Tabs travelling together in the drag overlay." },
  unavailable: { codicon: "circle-slash", meaning: "Absent: no Plan for this Tab, no preview for this Page. A Status Glyph companion, coloured by the surface." },
  zoomIn: { codicon: "zoom-in", meaning: "Zoom the Plan Map in." },
  zoomOut: { codicon: "zoom-out", meaning: "Zoom the Plan Map out." },
};

/** The names that already resolve to Target and Structure marks; they bind unchanged. */
const ALREADY: Record<string, string> = {
  parquet: "target.apache-parquet",
  orc: "target.apache-orc",
  avro: "target.apache-avro",
  csv: "target.csv",
  paimon: "target.apache-paimon",
  iceberg: "target.apache-iceberg",
  delta: "target.delta-lake",
  hudi: "target.apache-hudi",
  rowGroup: "structure.row-group",
  columnChunk: "structure.column-chunk",
  dataFile: "structure.data-file",
  manifest: "structure.manifest-artifact",
  snapshot: "structure.history",
  pageDictionary: "structure.dictionary-page",
  pageDataV1: "structure.data-page-v1",
  pageDataV2: "structure.data-page-v2",
  pageIndex: "structure.page-index",
  pageUnknown: "structure.unknown-page",
  streamPresent: "structure.stream-present",
  streamData: "structure.stream-data",
  streamLength: "structure.stream-length",
  streamDictionaryData: "structure.stream-dictionary-data",
  streamDictionaryCount: "structure.stream-dictionary-count",
  streamSecondary: "structure.stream-secondary",
  streamRowIndex: "structure.stream-row-index",
  streamBloomFilter: "structure.stream-bloom-filter",
  streamBloomFilterUtf8: "structure.stream-bloom-filter-utf8",
};

// --------------------------------------------------------- authored marks --

/**
 * A drawing that stands on its own: the root carries the treatment the
 * Workbench's bare `svg` rule applied — no fill, `currentColor` strokes,
 * rounded caps — so the file reads correctly outside the product too. The
 * stroke width is the one that rule uses, except where a surface sets its own.
 */
const authored = (inner: string, { size = 16, width = 1.35 } = {}) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" fill="none" stroke="currentColor" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;

type Authored = {
  slug: string;
  meaning: string;
  from: string;
  standard: string;
  /** Named states beyond the default rendition, each a drawing of its own. */
  variants?: Record<string, string>;
};

const AUTHORED: Authored[] = [
  {
    slug: "warning",
    meaning: "A hazard. Paired with role=\"alert\" copy and never the only signal; a Status Glyph companion, coloured by the surface.",
    from: "WarningGlyph",
    standard: authored('<path d="M8 1.8 15 14H1z"/><path d="M8 5.4v4.3M8 12.1v.1"/>'),
  },
  {
    slug: "disclosure",
    meaning: "A Panel's disclosure marker, drawn square to the axis in each state rather than rotated through a diagonal. The default rendition is collapsed.",
    from: "DisclosureGlyph",
    standard: authored('<path d="m6.5 4.5 3 3.5-3 3.5"/>'),
    variants: { expanded: authored('<path d="m4.5 6.5 3.5 3 3.5-3"/>') },
  },
  {
    slug: "find",
    meaning: "Find within a Plan: the Map's search field, the Metric Profile's, and the count of matches hidden inside a collapsed node, where it is drawn at seven pixels and two strokes still read as a lens.",
    from: "SearchGlyph",
    standard: authored('<circle cx="7" cy="7" r="4"/><path d="m10 10 3 3"/>'),
  },
  {
    slug: "collapse-all",
    meaning: "Collapse every branch: three rules narrowing to a point. The Codicon pair draws folder chevrons, which read as directories beside a tree of operators.",
    from: "CollapseGlyph",
    standard: authored('<path d="M3 5h10M5 8h6M7 11h2"/>'),
  },
  {
    slug: "expand-all",
    meaning: "Expand every branch: the plus that collapse-all narrows away from.",
    from: "ExpandGlyph",
    standard: authored('<path d="M7 3h2v10H7zM3 7h10v2H3z"/>'),
  },
  {
    slug: "fit-width",
    meaning: "Fit the Plan Map to the Pane's width: four corners closing on the content between them.",
    from: "FitGlyph",
    standard: authored('<path d="M6 3H3v3M10 3h3v3M6 13H3v-3M10 13h3v-3"/>'),
  },
  {
    slug: "plan-operator",
    meaning: "One Plan operator: a node box with its two summary lines, inside the accent tile that tints and outlines it.",
    from: "OperatorGlyph",
    standard: authored('<rect x="2.5" y="3" width="11" height="10" rx="2"/><path d="M5 6h6M5 9h4"/>'),
  },
  {
    slug: "sort-direction",
    meaning: "Which way a sort key runs, beside the key's exact text. The default rendition is ascending; each direction is its own drawing so both keep one head shape.",
    from: "SortDirectionGlyph",
    standard: authored('<path d="M6 10V2m0 0L3.25 4.75M6 2l2.75 2.75"/>', { size: 12 }),
    variants: { descending: authored('<path d="M6 2v8m0 0l-2.75-2.75M6 10l2.75-2.75"/>', { size: 12 }) },
  },
  {
    slug: "null-placement",
    meaning: "Where nulls land in a sort: a lone dot above or below the run of values. The default rendition is nulls first.",
    from: "NullPlacementGlyph",
    standard: authored('<circle cx="3" cy="2.5" r="1.35"/><path d="M6 8h4M6 10h3"/>', { size: 12 }),
    variants: { last: authored('<circle cx="3" cy="9.5" r="1.35"/><path d="M6 4h4M6 6h3"/>', { size: 12 }) },
  },
  {
    slug: "appearance",
    meaning: "An appearance mode as one shape: the default rendition is system (a screen), dark is a filled crescent, light a sun. The crescent is filled and its siblings are strokes, which no font can do.",
    from: "AppearanceGlyph",
    standard: authored('<rect x="2.3" y="3" width="11.4" height="8" rx="1.2"/><path d="M6 13h4M8 11v2"/>', { width: 1.25 }),
    variants: {
      dark: authored('<path fill="currentColor" stroke="none" d="M12.8 10.5A5.7 5.7 0 0 1 5.5 3.2 5.4 5.4 0 1 0 12.8 10.5Z"/>', { width: 1.25 }),
      light: authored(
        '<circle cx="8" cy="8" r="2.7"/><path d="M8 1.4v1.4M8 13.2v1.4M1.4 8h1.4M13.2 8h1.4M3.3 3.3l1 1M11.7 11.7l1 1M12.7 3.3l-1 1M4.3 11.7l-1 1"/>',
        { width: 1.25 },
      ),
    },
  },
];

// ------------------------------------------------------------------ write --

const registry = JSON.parse(readFileSync(join(ROOT, "registry.json"), "utf8"));
if (!registry.namespaces.workbench) {
  registry.namespaces.workbench = {
    admitted: true,
    renderProfiles: ["standard"],
    colorOwner: "none",
    decisions: ["ADR-0032", "ADR-0105"],
    note: "The Shell's own marks: verbs, chrome, layout, Tools, routes, companions and options, none of which name a format, a structure, a type, an encoding or a codec. One drawing at every size the Shell renders, 11px to 24px, sized by the surface — as the pinned Codicons have always been drawn. Most are provider renditions of those Codicons; the hand-drawn few spend no colour of their own and take the surface's.",
  };
  json("registry.json", registry);
}

let provided = 0;
for (const [name, { codicon, meaning }] of Object.entries(PROVIDED)) {
  const slug = kebab(name);
  const dir = `marks/workbench/${slug}`;
  if (existsSync(join(ROOT, dir, "mark.json"))) continue;
  json(`${dir}/mark.json`, {
    id: `workbench.${slug}`,
    namespace: "workbench",
    meaning,
    colorOwner: null,
    renditions: { standard: { kind: "provider", provider: "codicon", name: codicon } },
  });
  json(`${dir}/provenance.json`, {
    seedNote: `Codicon "${codicon}" from @vscode/codicons 0.0.46-28 (artwork CC BY 4.0), the drawing WorkbenchIcon has named "${name}" since ADR-0032.`,
    decisions: ["ADR-0032", "ADR-0105"],
  });
  provided += 1;
}

let drawn = 0;
for (const mark of AUTHORED) {
  const dir = `marks/workbench/${mark.slug}`;
  if (existsSync(join(ROOT, dir, "mark.json"))) continue;
  write(`${dir}/renditions/standard.svg`, mark.standard);
  const variants: Record<string, Record<string, { kind: "authored"; source: string }>> = {};
  for (const [variant, svg] of Object.entries(mark.variants ?? {})) {
    write(`${dir}/renditions/${variant}.svg`, svg);
    variants[variant] = { standard: { kind: "authored", source: `renditions/${variant}.svg` } };
  }
  json(`${dir}/mark.json`, {
    id: `workbench.${mark.slug}`,
    namespace: "workbench",
    meaning: mark.meaning,
    colorOwner: null,
    renditions: { standard: { kind: "authored", source: "renditions/standard.svg" } },
    ...(Object.keys(variants).length ? { variants } : {}),
  });
  json(`${dir}/provenance.json`, {
    seedNote: `Transcribed path by path from Glyphs.tsx's ${mark.from} on 2026-09-05, with the stroke treatment tokens.css gave it written onto the root.`,
    decisions: ["ADR-0105"],
  });
  drawn += 1;
}

const bindings: Record<string, string> = {};
for (const name of Object.keys(PROVIDED)) bindings[name] = `workbench.${kebab(name)}`;
Object.assign(bindings, ALREADY);
json("bindings/workbench.json", {
  note: "WorkbenchIcon name to mark. The name is the Shell's vocabulary (ADR-0032) and the mark is the registry's; a name absent here does not exist, because the adapter's name type is derived from this table.",
  bindings: Object.fromEntries(Object.entries(bindings).sort(([a], [b]) => a.localeCompare(b))),
});

console.log(`seeded ${provided} provided and ${drawn} authored workbench marks; ${Object.keys(bindings).length} names bound`);
