import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { DocumentRenderer, documentBlockVisual, type DocumentPageActions } from "../src/components/document/DocumentRenderer";
import { DocumentWorkbenchReadsScope, type DocumentWorkbenchReads } from "../src/components/document/documentWorkbenchReads";
import {
  boundIcon,
  boundMark,
  cardVisual,
  crumbVisual,
  declaredIconLevels,
  declaredLevelTones,
  metricVisual,
} from "../src/components/document/documentIcons";
import { documentColumnTone } from "../src/components/document/documentColumns";
import { LEVEL_SLOTS } from "../src/components/primitives/levelTone";
import {
  PLUGIN_MANIFEST_CSV, PLUGIN_MANIFEST_DELTA, PLUGIN_MANIFEST_DUCKDB, PLUGIN_MANIFEST_HUDI, PLUGIN_MANIFEST_ICEBERG,
  PLUGIN_MANIFEST_PAIMON, PLUGIN_MANIFEST_PARQUET,
} from "../src/formats/frontend/manifests.generated";
import { LEVEL_SLOTS as GENERATOR_LEVEL_SLOTS } from "../scripts/format-plugins";
import { stylesheet } from "./stylesheet";
import { documentDetailDrawing } from "../src/components/document/documentValues";
import { compressionRatioBand } from "../src/components/primitives/StorageEvidenceSemantics";
import {
  DOCUMENT_BOUNDS,
  decodeDocumentPage,
  decodeOpenDocument,
  decodeOutlineListing,
  resolveDocumentPage,
} from "../src/formats/frontend/documentModel";
import { createFormatters } from "../src/format";
import { SEMANTIC_MARK_BY_ID, SEMANTIC_MARKS, WORKBENCH_ICON_BINDINGS } from "../src/generated/semanticMarks";
import { I18nProvider } from "../src/i18n";
import type {
  DocumentBlock,
  DocumentKeyValueRow,
  DocumentOutlineNode,
  DocumentOverview,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentTreeNode,
  DocumentValue,
} from "../src/types";
import {
  PARQUET_PAGES, csvDocument, mockOverview, parquetDocument, recordedDocument, recordedPage, type RecordedDocument,
} from "./documentFixtures";
import { elementWith, openingTag } from "./markupQueries";
import { documentView } from "./sessionFixtures";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import { overviewMetricCaptions } from "./overviewMetricQueries";

/*
 * The drawn slots of the Inspection Document: Workbench icons on pages,
 * blocks, rows, tree and outline nodes and links, Semantic Mark IDs on text
 * values and links, and the `metrics` layout. The recorded Parquet and CSV
 * documents under `test-data/mock/documents/` are the real Worker's output;
 * everything they name must be something this build's registry binds.
 */

interface Glyphs {
  readonly icons: string[];
  readonly marks: string[];
}

function collector(): Glyphs & {
  page(page: DocumentPage): void;
  outline(nodes: readonly DocumentOutlineNode[]): void;
} {
  const icons: string[] = [];
  const marks: string[] = [];
  const add = (icon: string | undefined, mark?: string) => {
    if (icon !== undefined) icons.push(icon);
    if (mark !== undefined) marks.push(mark);
  };
  const crumbs = (trail: readonly { readonly icon?: string }[]) => trail.forEach((crumb) => add(crumb.icon));
  const descriptor = (page: DocumentPageDescriptor) => { add(page.icon); crumbs(page.breadcrumbs); };
  const value = (entry: DocumentValue): void => {
    if (entry.kind === "text") add(undefined, entry.mark);
    // A typed data type draws its family's mark.
    if (entry.kind === "type") add(undefined, `storage.data-type.${entry.family}`);
    if (entry.kind === "link") {
      add(entry.icon, entry.mark);
      if (entry.target.kind === "deferredPage") descriptor(entry.target.page);
    }
    if (entry.kind === "list") entry.items.forEach(value);
  };
  const tree = (node: DocumentTreeNode): void => {
    add(node.icon);
    if (node.value) value(node.value);
    (node.children ?? []).forEach(tree);
  };
  const block = (entry: DocumentBlock) => {
    add(entry.icon);
    if (entry.type === "keyValues") entry.rows.forEach((row) => { add(row.icon); value(row.value); });
    if (entry.type === "table") entry.rows.forEach((row) => row.forEach(value));
    if (entry.type === "tree") tree(entry.root);
    if (entry.type === "treeTable") {
      entry.rows.forEach((row) => {
        add(row.icon);
        row.cells.forEach(value);
        if (row.link?.kind === "deferredPage") descriptor(row.link.page);
      });
    }
  };
  const outline = (nodes: readonly DocumentOutlineNode[]): void => nodes.forEach((node) => {
    add(node.icon);
    if (node.deferredPage) descriptor(node.deferredPage);
    outline(node.children ?? []);
  });
  return {
    icons,
    marks,
    page: (page) => {
      add(page.icon);
      crumbs(page.breadcrumbs);
      (page.tags ?? []).forEach(value);
      (page.actions ?? []).forEach(value);
      page.blocks.forEach(block);
    },
    outline,
  };
}

/** Every Document payload one plugin's recording holds, through the real decoders. */
function recordedGlyphs(recorded: RecordedDocument, targetKind: DocumentOverview["targetKind"]): Glyphs {
  const glyphs = collector();
  const overview = decodeOpenDocument(recorded.open, { targetKind });
  glyphs.outline(overview.document.outline);
  overview.document.pages.forEach(glyphs.page);
  for (const entry of recorded.index.projections) {
    const payload = JSON.parse(readFileSync(new URL(`../test-data/mock/documents/${recorded.pluginId}/${entry.file}`, import.meta.url), "utf8"));
    if (payload.schemaVersion === "prisena-document-page-v1") {
      glyphs.page(decodeDocumentPage(payload, payload.page.id, overview.document));
    } else if (payload.schemaVersion === "prisena-document-outline-v1") {
      glyphs.outline(decodeOutlineListing(payload).nodes);
    }
  }
  return glyphs;
}

const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider locale="en">{node}</I18nProvider>);

/** How a Workbench icon name appears in markup: its Codicon, or its authored drawing's class. */
function drawn(name: keyof typeof WORKBENCH_ICON_BINDINGS): string {
  const rendition = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]]!.renditions.standard!;
  return rendition.kind === "provider" ? `codicon-${rendition.name}` : `workbench-icon--${name}`;
}

function render(
  overview: DocumentOverview,
  page: DocumentPage,
  actions: DocumentPageActions = {},
  host: (node: ReactNode) => ReactNode = (node) => node,
): string {
  const view = documentView(overview, {
    pages: { [page.id]: { status: "loaded", page } },
  });
  const resolved = resolveDocumentPage(view, page.id) ?? {
    id: page.id, title: page.title, breadcrumbs: page.breadcrumbs, kind: page.kind ?? null, icon: page.icon ?? null,
    load: null, page, state: null, deferred: true,
  };
  return markup(host(
    <DocumentRenderer view={view} page={resolved} landing={page.id === overview.document.pages[0]?.id}
      actions={actions} renderers={{}} sessionKey="session-icons" readCost="retainedProjection" />,
  ));
}

/**
 * The page with its facts back on it. A Parquet page leaves its facts about
 * its subject to the Properties Tool (ADR-0158); a plugin may still keep
 * facts on its page, and there they draw the grammar asserted here.
 */
function withItsFacts(page: DocumentPage): DocumentPage {
  return {
    ...page,
    blocks: page.blocks.map((block) => block.tool === "properties" ? { ...block, tool: "none" as const } : block),
  };
}

describe("the recorded documents' drawn slots", () => {
  test("every recorded page metric renders actual supporting text", () => {
    for (const [recorded, targetKind] of [[parquetDocument, "parquetFile"], [csvDocument, "csvFile"]] as const) {
      const overview = decodeOpenDocument(recorded.open, { targetKind });
      const pages = [...overview.document.pages];
      for (const entry of recorded.index.projections) {
        const payload: unknown = JSON.parse(readFileSync(new URL(`../test-data/mock/documents/${recorded.pluginId}/${entry.file}`, import.meta.url), "utf8"));
        if (validateDocumentPageResultV1(payload)) {
          pages.push(decodeDocumentPage(payload, payload.page.id, overview.document));
        }
      }
      let checked = 0;
      for (const page of pages) {
        const metricRows = page.blocks.flatMap((block) => block.type === "keyValues"
          && block.layout === "metrics" && block.tool !== "properties" ? block.rows : []);
        if (metricRows.length === 0) continue;
        const captions = overviewMetricCaptions(render(overview, page));
        expect(captions.length, `${recorded.pluginId}/${page.id} metric count`).toBe(metricRows.length);
        captions.forEach((caption, index) => {
          expect(caption.trim().length, `${recorded.pluginId}/${page.id}/${metricRows[index]!.label} caption`).toBeGreaterThan(0);
        });
        checked += metricRows.length;
      }
      expect(checked).toBeGreaterThan(0);
    }
  });

  test("every icon name and mark id the recorded Parquet, CSV and table documents name resolves to a real binding", () => {
    for (const [recorded, targetKind] of [
      [parquetDocument, "parquetFile"], [csvDocument, "csvFile"], [recordedDocument("delta"), "deltaTable"],
      [recordedDocument("paimon"), "paimonTable"], [recordedDocument("hudi"), "hudiTable"],
    ] as const) {
      const glyphs = recordedGlyphs(recorded, targetKind);
      expect(glyphs.icons.length).toBeGreaterThan(targetKind === "parquetFile" ? 100 : 10);
      for (const icon of glyphs.icons) {
        expect(Object.hasOwn(WORKBENCH_ICON_BINDINGS, icon), `${recorded.pluginId} names icon ${icon}`).toBe(true);
      }
      for (const mark of glyphs.marks) {
        expect(Object.hasOwn(SEMANTIC_MARK_BY_ID, mark), `${recorded.pluginId} names mark ${mark}`).toBe(true);
      }
      expect(glyphs.marks.some((mark) => mark.startsWith("storage.data-type."))).toBe(true);
    }
    const parquet = recordedGlyphs(parquetDocument, "parquetFile");
    for (const icon of ["parquet", "dataFile", "schema", "rowGroup", "columnChunk", "page", "pageData", "preview", "fieldRequired"]) {
      expect(parquet.icons).toContain(icon);
    }
    expect(parquet.marks.some((mark) => mark.startsWith("storage.compression-codec."))).toBe(true);
    expect(parquet.marks.some((mark) => mark.startsWith("storage.value-encoding."))).toBe(true);
    expect(parquet.marks.some((mark) => mark.startsWith("structure."))).toBe(true);
  });

  test("every recorded crumb names its level, and a physical Page names its kind beside its title", () => {
    const parquet = recordedGlyphs(parquetDocument, "parquetFile");
    // Crumbs and tags are counted among the names above; here, their levels.
    for (const [pageId, levels] of [
      ["row-group:0", ["rowGroup", "rowGroup"]],
      ["column-chunk:0:0", ["rowGroup", "rowGroup", "columnChunk"]],
    ] as const) {
      const page = recordedPage(parquetDocument, pageId === "row-group:0" ? PARQUET_PAGES.rowGroup0 : PARQUET_PAGES.columnChunk00, pageId);
      expect(page.breadcrumbs.map((crumb) => crumb.icon)).toEqual([...levels]);
    }
    const page = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
    expect(page.breadcrumbs.at(-1)).toEqual({ label: "Page #1 · Data Page V2", icon: "page" });
    const [kind] = page.tags ?? [];
    expect(kind?.kind === "text" && kind.mark?.startsWith("structure.data-page-")).toBe(true);
    const html = render(mockOverview, page);
    // The kind sits in the subject bar, before the page's first card.
    const subject = html.slice(html.indexOf('class="account-subject'), html.indexOf('class="account-page__grid"'));
    expect(subject).toContain('class="document-page-tags"');
    expect(subject).toContain(`data-mark="${kind?.kind === "text" ? kind.mark : ""}"`);
    expect(parquet.icons.length).toBeGreaterThan(0);
  });

  test("the registry's ids satisfy the model's mark pattern, and its names the icon pattern", () => {
    const rust = readFileSync(new URL("../crates/prisena-model/src/document.rs", import.meta.url), "utf8");
    const pattern = (name: string) => new RegExp(JSON.parse(rust.match(new RegExp(`pub const ${name}: &str = ("[^\\n]+");`))![1]!));
    const markId = pattern("MARK_ID_PATTERN");
    const iconName = pattern("ICON_NAME_PATTERN");
    for (const mark of SEMANTIC_MARKS) {
      expect(markId.test(mark.id), mark.id).toBe(true);
      expect(mark.id.length).toBeLessThanOrEqual(DOCUMENT_BOUNDS.markIdBytes);
    }
    for (const name of Object.keys(WORKBENCH_ICON_BINDINGS)) {
      expect(iconName.test(name), name).toBe(true);
      expect(name.length).toBeLessThanOrEqual(DOCUMENT_BOUNDS.iconNameBytes);
    }
  });
});

describe("resolving a drawn slot", () => {
  test("binds only names and ids this build holds, and never throws on the rest", () => {
    expect(boundIcon("rowGroup")).toBe("rowGroup");
    for (const name of ["noSuchIcon", "constructor", "toString", "", null, undefined]) expect(boundIcon(name)).toBeNull();
    expect(boundMark("storage.data-type.number")?.namespace).toBe("storage");
    for (const id of ["storage.no-such.mark", "constructor", "__proto__", undefined]) expect(boundMark(id)).toBeNull();
    // An unbound icon falls back to the kind's own; a bound one lends its level's tone.
    expect(cardVisual("noSuchIcon", { icon: "evidence", tone: "file" })).toEqual({ icon: "evidence", tone: "file" });
    expect(cardVisual("rowGroup", { icon: "evidence", tone: "file" })).toEqual({ icon: "rowGroup", tone: "level-1" });
    expect(cardVisual("navigate", { icon: "evidence", tone: "file" })).toEqual({ icon: "navigate", tone: "file" });
    expect(metricVisual("dataFile", { icon: "parquet", tone: "file" })).toEqual({ icon: "dataFile", tone: "data-file" });
    expect(crumbVisual("columnChunk")).toEqual({ icon: "columnChunk", tone: "level-2" });
    expect(crumbVisual(undefined)).toEqual({ icon: "page", tone: "page" });
  });

  test("reusing a Workbench icon as a target preserves its level across plugin selections", () => {
    // DuckDB's file target borrows the shared data-file mark. Selecting it
    // must not recolour Parquet's Source facts or data-file metrics.
    expect(PLUGIN_MANIFEST_DUCKDB.open.icon).toBe("dataFile");
    for (const selected of [
      [],
      [PLUGIN_MANIFEST_DUCKDB],
      [PLUGIN_MANIFEST_PARQUET, PLUGIN_MANIFEST_DUCKDB],
      [PLUGIN_MANIFEST_DUCKDB, PLUGIN_MANIFEST_PARQUET],
    ]) {
      const levels = declaredIconLevels(selected);
      expect(levels.get("dataFile")).toBe("dataFile");
      if (selected.includes(PLUGIN_MANIFEST_PARQUET)) {
        expect(levels.get("parquet")).toBe("file");
        // Explicit structural declarations still own their palette slots.
        expect(levels.get("page")).toBe("level-3");
      }
    }
  });

  test("a plugin's declared levels take the palette slots in order, and nothing else names one", () => {
    // Parquet's declaration orders its levels as the slots its colours sit in.
    expect(PLUGIN_MANIFEST_PARQUET.levels.map((level) => level.id)).toEqual(["rowGroup", "columnChunk", "page"]);
    const both = declaredIconLevels([PLUGIN_MANIFEST_PARQUET, PLUGIN_MANIFEST_CSV]);
    expect(both.get("parquet")).toBe("file");
    expect(both.get("csvFile")).toBe("file");
    expect(both.get("rowGroup")).toBe("level-1");
    expect(both.get("columns")).toBe("level-2");
    // A Page row offset counts in Pages, so the Page level claims `range` and
    // the document page's own `page` icon.
    expect(both.get("range")).toBe("level-3");
    expect(both.get("page")).toBe("level-3");
    expect(declaredLevelTones([PLUGIN_MANIFEST_PARQUET])).toEqual(
      new Map([["rowGroup", "level-1"], ["columnChunk", "level-2"], ["page", "level-3"]]),
    );
    // Without a plugin that declares them, the icons are the Workbench's own or no level.
    const csvOnly = declaredIconLevels([PLUGIN_MANIFEST_CSV]);
    expect(csvOnly.get("rowGroup")).toBeUndefined();
    expect(csvOnly.get("page")).toBe("page");
    expect(csvOnly.get("parquet")).toBeUndefined();
    expect(declaredLevelTones([PLUGIN_MANIFEST_CSV]).size).toBe(0);
    // The table formats share Parquet's three slots for a held data file's
    // footer and take slot 4 for the table's data file, drawn with its own
    // glyph: the Shell's dataFile keeps its own level beside them (plan D4).
    const tables = [PLUGIN_MANIFEST_DELTA, PLUGIN_MANIFEST_PAIMON, PLUGIN_MANIFEST_HUDI, PLUGIN_MANIFEST_ICEBERG];
    for (const manifest of tables) {
      expect(manifest.levels.map((level) => level.id)).toEqual(["rowGroup", "columnChunk", "page", "tableDataFile"]);
      expect(manifest.open.icon).toBe(manifest.targetKind);
    }
    const withTables = declaredIconLevels([PLUGIN_MANIFEST_PARQUET, PLUGIN_MANIFEST_CSV, ...tables]);
    expect(withTables.get("tableDataFile")).toBe("level-4");
    expect(withTables.get("dataFile")).toBe("dataFile");
    expect(withTables.get("rowGroup")).toBe("level-1");
    expect(withTables.get("deltaTable")).toBe("file");
    expect(withTables.get("tombstone")).toBeUndefined();
    // A table column draws its evidential tone, or its declared level's slot.
    expect(documentColumnTone({ level: "columnChunk" })).toBe("level-2");
    expect(documentColumnTone({ tone: "derived" })).toBe("derived");
    expect(documentColumnTone({ level: "notDeclared" })).toBeUndefined();
    expect(LEVEL_SLOTS).toBe(GENERATOR_LEVEL_SLOTS);
  });

  test("every surface that draws a level draws every slot, in the colours Parquet's levels had", () => {
    const families = new Set([...stylesheet.matchAll(/([.\w\s:(),>-]*?\.is-(?:tone-)?level-)1\b/g)].map((match) => match[1]!.trim()));
    // Ten since ADR-0175 retired the Properties trail's and the scope trail's crumbs.
    expect(families.size).toBeGreaterThanOrEqual(10);
    for (const family of families) {
      for (let slot = 2; slot <= LEVEL_SLOTS; slot += 1) expect(stylesheet).toContain(`${family}${slot}`);
    }
    // Dark, then light: Row Group, Column Chunk and Page keep their hues, and
    // the Page slot is the document page's own.
    const values = (token: string) => [...stylesheet.matchAll(new RegExp(`${token}: (#[0-9a-f]{6});`, "g"))].map((match) => match[1]);
    expect(values("--level-1")).toEqual(["#9b8bd7", "#6f55b1"]);
    expect(values("--level-2")).toEqual(["#e7a65c", "#9a6219"]);
    expect(values("--level-3")).toEqual(values("--level-page"));
    expect(values("--level-4")).toHaveLength(2);
  });
});

describe("drawing a figure's caption", () => {
  const formats = createFormatters("en");
  const row = (detailParts: DocumentKeyValueRow["detailParts"]): DocumentKeyValueRow => ({
    label: "Compressed",
    value: { kind: "bytes", value: 1_000 },
    detailParts,
  });
  const markup = (element: ReactNode) => renderToStaticMarkup(<>{element}</>);

  test("separates a closing ratio from its caption words and their joiner", () => {
    const drawing = documentDetailDrawing(row([
      { kind: "text", value: "of " },
      { kind: "bytes", value: 2_048 },
      { kind: "text", value: " uncompressed" },
      { kind: "text", value: " · " },
      { kind: "compressionRatio", value: 2.05 },
    ]), formats);
    expect(markup(drawing.caption)).toBe('<span class="overview-metric__compression-detail"><span>of 2.00 KiB uncompressed</span></span>');
    expect(markup(drawing.badge)).toContain(">2.05×</span>");
    expect(markup(drawing.badge)).toContain("compression-ratio-indicator--moderate");
  });

  test("keeps a ratio inside the words where it does not close them", () => {
    const drawing = documentDetailDrawing(row([
      { kind: "compressionRatio", value: 3.5 },
      { kind: "text", value: " · of " },
      { kind: "bytes", value: 4_096 },
    ]), formats);
    expect(drawing.badge).toBeUndefined();
    const caption = markup(drawing.caption);
    expect(caption).toContain(">3.50×</span>");
    expect(caption).toContain("<span> · of 4.00 KiB</span>");
  });

  test("leaves words alone to the figure's text", () => {
    expect(documentDetailDrawing(row([{ kind: "number", value: 16.3 }, { kind: "text", value: "% of values" }]), formats)).toEqual({});
    expect(documentDetailDrawing(row(undefined), formats)).toEqual({});
  });
});

describe("the Document renderer draws what a document names", () => {
  test("the recorded Parquet Overview opens with the file's metric strip, each tile with its icon and tone", () => {
    const opened: string[] = [];
    const html = render(mockOverview, mockOverview.document.pages[0]!, {
      canRead: () => true,
      openLink: (target) => { opened.push(target.kind === "page" ? target.pageId : target.kind); },
    });
    const strip = html.slice(html.indexOf('class="account-page__claims"'), html.indexOf('class="account-page__grid"'));
    expect(strip.match(/class="kpi overview-metric/g)).toHaveLength(4);
    for (const [tone, icon] of [["data", "results"], ["level-1", "rowGroup"], ["schema", "schema"], ["file", "parquet"]] as const) {
      expect(strip).toContain(`overview-metric is-${tone}`);
      expect(strip).toContain(drawn(icon));
    }
    // The links are the tiles' ways in, named by where they lead.
    expect(strip).toContain('aria-label="Open Row Groups"');
    expect(strip).toContain('aria-label="Open Schema"');
    // Every figure has actual supporting text, not just an empty grid row.
    expect(overviewMetricCaptions(strip).every((caption) => caption.trim().length > 0)).toBe(true);
    // The stored bytes read against what they decode to: the Worker states
    // both numbers and the ratio, the byte formatter spells them, and the
    // ratio is drawn beside its band.
    const metrics = mockOverview.document.pages[0]!.blocks[0]!;
    if (metrics.type !== "keyValues") throw new Error("the Overview opens with its metric strip");
    const compressed = metrics.rows.find((row) => row.label === "Compressed")!;
    const [, uncompressed, , , ratio] = compressed.detailParts ?? [];
    if (uncompressed?.kind !== "bytes" || ratio?.kind !== "compressionRatio") throw new Error("the Compressed tile states its whole and ratio");
    expect(compressed.value).toMatchObject({ kind: "bytes" });
    const formats = createFormatters("en");
    const detail = `of ${formats.bytes(uncompressed.value)} uncompressed · ${formats.factor(ratio.value)}`;
    expect(detail).toMatch(/^of \d+(\.\d+)? KiB uncompressed · \d+(\.\d+)?×$/);
    // The words stay the tile's reading; the band is the picture beside them.
    expect(strip).toContain(`<span class="visually-hidden">${detail}</span>`);
    expect(strip).toContain(`compression-ratio-indicator compression-ratio-indicator--${compressionRatioBand(ratio.value)}`);
    expect(strip).toContain(`>${formats.factor(ratio.value)}</span>`);
    // The ratio closes the bottom caption, never the number's line. The
    // caption keeps its words without the joiner before the separate badge.
    const tile = strip.slice(strip.indexOf("overview-metric is-file"));
    expect(tile).toContain("has-badge");
    expect(tile).toMatch(/class="kpi__reading"><strong[^>]*>[^<]+<\/strong><\/span>/);
    expect(tile).toMatch(/<\/small><span class="kpi__badge" aria-hidden="true"><span class="compression-ratio-indicator/);
    expect(tile).toContain(`<span>of ${formats.bytes(uncompressed.value)} uncompressed</span>`);
    // A figure with no ratio keeps its caption as written and no badge.
    const rows = strip.slice(strip.indexOf("overview-metric is-data"), strip.indexOf("overview-metric is-level-1"));
    expect(rows).not.toContain("kpi__badge");
    expect(rows).toContain("<small");
    // The file's own facts are the Properties Tool's (ADR-0156, ADR-0158):
    // the page draws none of them, and each keeps the icon it names for its
    // group there — Source the data file, Format the target, Encoding and
    // indexes the Column Chunk.
    const landing = mockOverview.document.pages[0]!;
    const groupIcon = (title: string) => {
      const block = landing.blocks.find((candidate) => candidate.type === "keyValues" && candidate.title === title);
      if (block === undefined) throw new Error(`the landing page states ${title}`);
      expect(block.tool).toBe("properties");
      return documentBlockVisual(block, "parquet").icon;
    };
    for (const title of ["Source", "Format", "Storage", "Encoding and indexes", "Open account"]) {
      expect(html).not.toContain(`aria-label="${title}"`);
    }
    expect(groupIcon("Source")).toBe("dataFile");
    expect(groupIcon("Format")).toBe("parquet");
    expect(groupIcon("Encoding and indexes")).toBe("columnChunk");
    expect(groupIcon("Open account")).toBe("evidence");
  });

  test("a Row Group page lists every Column Chunk's compressed and uncompressed sizes and their ratio", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.rowGroup0, "row-group:0");
    const table = page.blocks.find((block) => block.type === "table" && block.title === "Column Chunks");
    if (table?.type !== "table") throw new Error("the Row Group page lists its Column Chunks");
    expect(table.columns.map((column) => column.label).slice(4, 7)).toEqual(["Compressed", "Uncompressed", "Ratio"]);
    expect(table.columns[6]!.kind).toBe("compressionRatio");
    const formats = createFormatters("en");
    const [compressed, uncompressed] = [table.rows[0]![4]!, table.rows[0]![5]!];
    if (compressed.kind !== "bytes" || uncompressed.kind !== "bytes") throw new Error("sizes are byte counts");
    // The Row Group's own facts are the Properties Tool's: the page draws its
    // listing, not its structure or physical layout (ADR-0158).
    const recorded = render(mockOverview, page);
    for (const title of ["Structure", "Physical layout", "Auxiliary structures"]) {
      expect(recorded).not.toContain(`aria-label="${title}"`);
    }
    const html = render(mockOverview, withItsFacts(page));
    expect(html).toContain(">Uncompressed<");
    expect(html).toContain(formats.bytes(uncompressed.value));
    const layout = page.blocks.find((block) => block.type === "keyValues" && block.title === "Physical layout");
    if (layout?.type !== "keyValues") throw new Error("the Row Group page states its physical layout");
    expect(layout.rows.map((row) => row.label).slice(0, 3)).toEqual(["Compressed", "Uncompressed", "Compression ratio"]);
    // Every ratio is drawn beside its band, in the table and in the facts.
    const ratio = table.rows[0]![6]!;
    if (ratio.kind !== "compressionRatio") throw new Error("a ratio is a compression ratio");
    const band = `compression-ratio-indicator--${compressionRatioBand(ratio.value)}`;
    expect(html.split(band).length - 1).toBeGreaterThanOrEqual(2);
    expect(html).toContain(`data-ratio-band="${compressionRatioBand(ratio.value)}"`);
    // The Row Group's declared sort order: the column as written, then its
    // direction and null placement as marks, the notation its accessible name.
    const structure = page.blocks.find((block) => block.type === "keyValues" && block.title === "Structure");
    if (structure?.type !== "keyValues") throw new Error("the Row Group page states its structure");
    expect(structure.rows.find((row) => row.label === "Sorting")!.value).toEqual({
      kind: "sortOrder", keys: [{ column: "pickup_at", direction: "ascending", nulls: "last" }],
    });
    expect(html).toContain('<span class="visually-hidden">pickup_at ASC NULLS LAST</span>');
    expect(html).toContain('class="sorting-direction-label__direction is-asc"');
    expect(html).toContain('class="sorting-direction-label__nulls is-last"');
    expect(html).toContain("pickup_<wbr/>at");
  });

  test("a descending key draws the descending mark and its nulls first", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.rowGroup0, "row-group:0");
    const order: DocumentValue = {
      kind: "sortOrder",
      keys: [
        { column: "fare", direction: "descending", nulls: "first" },
        { column: "trip_id", direction: "ascending" },
      ],
    };
    const sorted: DocumentPage = {
      ...page,
      blocks: [{ type: "keyValues", title: "Structure", rows: [{ label: "Sorting", value: order }] }],
    };
    const html = render(mockOverview, sorted);
    expect(html).toContain('<span class="visually-hidden">fare DESC NULLS FIRST, trip_id ASC</span>');
    expect(html).toContain('class="sorting-direction-label__direction is-desc"');
    expect(html).toContain('class="sorting-direction-label__nulls is-first"');
    // One separator between two keys, and no null placement the key does not state.
    expect(html.match(/sorting-direction-label__separator/g)).toHaveLength(1);
    expect(html.match(/sorting-direction-label__nulls/g)).toHaveLength(1);
  });

  test("a Column Chunk page draws its level, its type and codec marks and each Page's kind", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.columnChunk00, "column-chunk:0:0");
    // Its identity, statistics and layout are the Properties Tool's; drawn,
    // they keep their type and codec marks.
    const html = render(mockOverview, withItsFacts(page));
    expect(html).toContain('class="account-subject is-level-2"');
    expect(html).toContain('data-color-owner="storage.data-type.number"');
    expect(html).toContain('data-mark-namespace="structure"');
    expect(html).toContain('data-color-owner="storage.value-encoding"');
    // Every glyph is decoration: the words beside it stay the accessible name.
    for (const glyph of html.match(/<span class="document-glyph"[^>]*>/g) ?? []) expect(glyph).toContain('aria-hidden="true"');
    expect(html.match(/class="document-glyph"/g)?.length ?? 0).toBeGreaterThan(10);
  });

  test("the Schema catalog draws each field's cardinality, its group or leaf mark, its types and its storage", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.schema, "schema");
    const html = render(mockOverview, page);
    // Four tiles, the schema's shape: what its leaves store is the Overview's
    // figure, not repeated here (ADR-0175).
    expect(html.match(/class="kpi overview-metric/g)).toHaveLength(4);
    expect(html).not.toContain(">Stored<");
    const catalog = openingTag(html, "role", "treegrid");
    expect(catalog).toContain('aria-label="Columns"');
    // Each row's companion is drawn before its name, which follows its mark.
    expect(html).toContain(drawn("fieldRequired"));
    expect(html).toMatch(/document-tree-table__field"[^>]*>(<button[^>]*>.*?<\/button>|<span class="document-tree-table__disclosure is-leaf" aria-hidden="true"><\/span>)<span class="document-glyph" aria-hidden="true">/);
    expect(html).toContain('data-mark="structure.symbol-field"');
    expect(html).toContain('data-mark="workbench.schema"');
    expect(html).toContain('data-color-owner="storage.data-type.');
    // Codec and every encoding carry their own storage marks.
    expect(html).toContain('data-color-owner="storage.compression-codec"');
    expect(html.match(/data-mark="storage\.value-encoding\.[a-z-]+"/g)?.length ?? 0).toBeGreaterThan(20);
    for (const glyph of html.match(/<span class="document-glyph"[^>]*>/g) ?? []) expect(glyph).toContain('aria-hidden="true"');
  });

  test("a Page's detail draws its stored bytes by section and its value provenance as a path", () => {
    // Page #1 as its detail read (ADR-0160) completes it.
    const page = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, "page:0:0:1");
    const html = render(mockOverview, page, { openLink: () => {} });
    // The Page's bytes previewed (ADR-0178): the first of them as stored,
    // each in its part's tone with a hairline where a header field starts,
    // and the parts of each view named. The recorded Page is shorter than
    // the preview, so its card states no shortfall.
    const preview = openingTag(html, "class", "document-bytes-preview");
    expect(preview).toContain('aria-label="Bytes"');
    expect(html).toMatch(/role="group" aria-label="The first 44 bytes as stored"/);
    expect(html).toMatch(/<span data-byte="0" class="document-bytes__byte is-header">[0-9A-F]{2}<\/span>/);
    expect(html).toContain("is-field-start");
    expect(html).toMatch(/class="document-bytes__byte is-opaque[^"]*">28<\/span>/);
    expect(html).not.toContain("First 64 B");
    expect(html).toContain("document-bytes__legend");
    expect(html).toContain('<span class="document-bytes-preview__view">Decompressed</span>');
    // Each part is named by its mark in its tone, and by the marked tags a
    // decoder's facts are on every other surface: the header read field by
    // field, the compressed payload as bytes after its codec, the decoded
    // values after their encoding and type.
    const parts = Object.fromEntries([...html.matchAll(
      /<button type="button" class="document-bytes__part-entry is-([a-z]+)"[^>]*>(.*?)<\/button>/g,
    )].map((match) => [match[1], match[2]]));
    expect(Object.keys(parts)).toEqual(["header", "opaque", "values"]);
    expect(parts.header).toContain("codicon-bracket");
    expect(parts.header).not.toContain("document-marked");
    expect(parts.opaque).toContain("workbench-icon--bytes");
    expect(parts.opaque).toContain('data-mark="storage.compression-codec.lz-entropy"');
    expect(parts.values).toContain("codicon-symbol-variable");
    expect(parts.values).toContain('data-mark="storage.value-encoding.dictionary"');
    expect(parts.values).toContain('data-mark="storage.data-type.number"');
    // The card is headed by the bytes mark.
    expect(html).toMatch(/<span class="account-card__icon" aria-hidden="true"><svg class="workbench-icon workbench-icon--bytes"(?:(?!<\/svg>).)*<\/svg><\/span><span class="account-card__title">Bytes</);
    // Outside a Tab the preview opens nothing: no chevron, no live parts,
    // and no byte is selected on the Page.
    expect(html).not.toContain("account-card__drill");
    expect(html).toMatch(/class="document-bytes__part-entry is-opaque" disabled="">/);
    expect(html).not.toContain('aria-selected="true"');
    expect(html).not.toContain('role="grid"');
    // The value's streams as one path into its physical type.
    expect(html).toContain('<ol class="document-flow__stages" aria-label="Physical value provenance">');
    expect(html).toContain('class="document-flow__joint" aria-hidden="true"');
    expect(html).toMatch(/data-stage="last"><small>Decoded value<\/small><span class="document-marked is-tag is-type is-physical/);
    // The stages are the reading; no note explains them (ADR-0175).
    expect(html).not.toContain('class="document-flow__notes"');
    // Each section's first bytes in its tone.
    expect(html).toMatch(/<code class="document-hex is-(structure|presence|values|dictionary)" title="[0-9a-f ]+">/);
  });

  test("a physical Page offers its reads from its subject bar under the words it shows", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
    const html = render(mockOverview, page, { openLink: () => {}, canRead: () => true });
    const actions = html.match(/<button type="button" class="document-page-action[^"]*"[^>]*>/g) ?? [];
    expect(actions).toHaveLength(1);
    // Named by the verb it shows; where it leads describes it.
    expect(actions[0]).toContain('class="document-page-action is-data"');
    expect(actions[0]).toContain('aria-description="Read Preview data into the Preview Tool"');
    for (const action of actions) expect(action).not.toContain("aria-label=");
    expect(html).toContain(">Preview data</span></button>");
    // The Page reads its detail when it is shown (ADR-0160): nothing offers
    // an Introspect.
    expect(html).not.toContain(">Introspect</span></button>");
  });

  test("the Workbench's Query and Properties sit between a page's data reads and the pages it opens", () => {
    const recorded = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
    // A way on to another page, as a page may offer from its subject bar:
    // here a way up to its Row Group, as the Row Groups listing links it.
    const listing = recordedPage(parquetDocument, PARQUET_PAGES.rowGroups, "row-groups");
    const groups = listing.blocks.find((block) => block.type === "table");
    const up = groups?.type === "table" ? groups.rows[0]![0]! : null;
    if (up?.kind !== "link") throw new Error("The Row Groups listing leads to its first Row Group");
    const page = { ...recorded, actions: [...(recorded.actions ?? []), { ...up, label: "Row Group" }] };
    const reads = (workbench: DocumentWorkbenchReads) => {
      const html = render(mockOverview, page, { openLink: () => {}, canRead: () => true },
        (node) => <DocumentWorkbenchReadsScope reads={workbench}>{node}</DocumentWorkbenchReadsScope>);
      const opening = 'class="document-page-actions control-row"';
      const group = html.slice(html.indexOf(opening), html.indexOf("</span></div>", html.indexOf(opening)));
      return [...group.matchAll(/<button type="button" class="document-page-action (is-[a-z0-9-]+)"[^>]*>[\s\S]*?class="document-page-action__label">([^<]+)</g)]
        .map((match) => `${match[2]} (${match[1]})`);
    };
    // In one row, in the order a reader reaches for them (ADR-0156): Preview
    // data, Query, Properties, then the pages it opens — each in the tone of
    // what it reads, Properties in the page's own, since it reads the page's
    // subject (ADR-0158).
    expect(reads({ openQuery: () => {}, showProperties: () => {} })).toEqual([
      "Preview data (is-data)", "Query (is-data)", "Properties (is-level-3)", "Row Group (is-level-1)",
    ]);
    // A Tab that cannot query its file offers no Query; a host with no Dock no Properties.
    expect(reads({ openQuery: null, showProperties: () => {} })).toEqual([
      "Preview data (is-data)", "Properties (is-level-3)", "Row Group (is-level-1)",
    ]);
    expect(reads({ openQuery: null, showProperties: null })).toEqual(["Preview data (is-data)", "Row Group (is-level-1)"]);
  });

  test("a page whose facts all went to the Properties Tool draws no pointer section", () => {
    // ADR-0158: a page's facts about its subject are the Tool's. A page with
    // nothing else of its own does not draw an empty body.
    const factsOnly: DocumentPage = {
      id: "facts-only",
      title: "Facts only",
      breadcrumbs: [{ label: "Facts only", icon: "page" }],
      blocks: [{
        type: "keyValues",
        title: "Identity",
        tool: "properties",
        rows: [{ label: "Ordinal", value: { kind: "number", value: 1 } }],
      }],
    };
    const html = render(mockOverview, factsOnly);
    expect(html).not.toContain('aria-label="Identity"');
    expect(html).not.toContain("<article");
    expect(html).not.toContain("its facts are in the Properties Tool");
    // A page that keeps anything of its own says nothing of the sort.
    const withListing: DocumentPage = {
      ...factsOnly,
      blocks: [...factsOnly.blocks, { type: "badges", items: [{ label: "sorted", tone: "neutral" }] }],
    };
    expect(render(mockOverview, withListing)).not.toContain("its facts are in the Properties Tool");
  });

  test("a name or id this build does not bind draws the kind's default and never throws", () => {
    const page: DocumentPage = decodeDocumentPage({
      schemaVersion: "prisena-document-page-v1",
      page: {
        id: "p", title: "Page p", icon: "noSuchIcon", breadcrumbs: [],
        blocks: [
          { type: "keyValues", title: "Facts", icon: "noSuchIcon", rows: [
            { label: "Kind", icon: "noSuchIcon", value: { kind: "text", value: "Data Page V9", mark: "structure.no-such-page" } },
            { label: "Next", value: { kind: "link", label: "Row Group", icon: "noSuchIcon", target: { kind: "page", pageId: "p" } } },
          ] },
          { type: "keyValues", title: "Tiles", layout: "metrics", icon: "noSuchIcon", rows: [
            { label: "Rows", icon: "noSuchIcon", value: { kind: "number", value: 2 } },
          ] },
        ],
      },
    }, "p");
    const html = render(mockOverview, page);
    expect(html).toContain('class="account-subject is-page"');
    expect(html).toContain(drawn("page"));
    expect(html).toContain(">Data Page V9<");
    expect(html).not.toContain("document-glyph");
    // The tile falls back to the strip's default icon.
    expect(html).toContain("overview-metric is-file");
  });

  test("the decoder holds the drawn slots to their bounds and refuses a link naming an icon and a mark", () => {
    const decode = (value: DocumentValue) => decodeDocumentPage({
      schemaVersion: "prisena-document-page-v1",
      page: { id: "p", title: "Page p", breadcrumbs: [], blocks: [{ type: "keyValues", rows: [{ label: "v", value }] }] },
    }, "p");
    expect(() => decode({ kind: "link", label: "x", icon: "page", mark: "structure.data-page-v1", target: { kind: "page", pageId: "p" } }))
      .toThrow("link names both an icon and a mark");
    expect(() => decode({ kind: "text", value: "x", mark: "Storage.X" })).toThrow("does not match its pattern");
    expect(() => decode({ kind: "text", value: "x", mark: `storage.${"a".repeat(DOCUMENT_BOUNDS.markIdBytes)}` })).toThrow();
    expect(() => decodeDocumentPage({
      schemaVersion: "prisena-document-page-v1",
      page: { id: "p", title: "Page p", icon: "Row Group", breadcrumbs: [], blocks: [] },
    }, "p")).toThrow("does not match its pattern");
    expect(() => decodeDocumentPage({
      schemaVersion: "prisena-document-page-v1",
      page: { id: "p", title: "Page p", breadcrumbs: [], blocks: [{ type: "keyValues", layout: "grid", rows: [] }] },
    }, "p")).toThrow("is not one of its allowed values");
  });

  test("the decoder holds a byte view's ranges inside it, its first window whole, and a flow to its stages", () => {
    const decodeBlock = (block: Record<string, unknown>) => decodeDocumentPage({
      schemaVersion: "prisena-document-page-v1",
      page: { id: "p", title: "Page p", breadcrumbs: [], blocks: [block] },
    }, "p");
    const range = (offset: number, length: number) => ({ label: "Values", offset, length, tone: "values" });
    const read = { functionId: "parquet.page-bytes", request: { page: 1 } };
    const long = DOCUMENT_BOUNDS.byteWindowBytes + 4;
    const view = (extra: Record<string, unknown> = {}) => ({
      label: "On disk", offsetLabel: "Page offset", length: 3, firstWindow: "0a0b0c", ...extra,
    });
    const bytes = (...views: Array<Record<string, unknown>>) => ({ type: "bytes", views });
    for (const valid of [
      bytes(view({ fileOffset: 4, ranges: [range(0, 1), range(1, 2)] })),
      bytes(view({ length: long, firstWindow: "00".repeat(DOCUMENT_BOUNDS.byteWindowBytes), read })),
      bytes({ label: "On disk", offsetLabel: "Page offset", length: long, read }),
      bytes(view(), { label: "Decoded", offsetLabel: "Payload offset", length: 9, unavailable: "Not decoded." }),
    ]) {
      expect(decodeBlock(valid).blocks[0]!.type).toBe("bytes");
    }
    expect(() => decodeBlock(bytes(view({ firstWindow: "0A0B0C" })))).toThrow("does not match its pattern");
    expect(() => decodeBlock(bytes(view({ firstWindow: "0a0" })))).toThrow("does not match its pattern");
    expect(() => decodeBlock(bytes(view({ firstWindow: "0a" })))).toThrow("is not its whole first window");
    expect(() => decodeBlock(bytes(view({ length: long, firstWindow: "00".repeat(DOCUMENT_BOUNDS.byteWindowBytes) }))))
      .toThrow("neither reads nor holds all of itself");
    expect(() => decodeBlock(bytes({ label: "Decoded", offsetLabel: "Payload offset", length: 3, unavailable: "x", firstWindow: "0a0b0c" })))
      .toThrow("an unavailable bytes view holds bytes");
    for (const ranges of [[range(1, 3)], [range(0, 0)], [range(0, 2), range(1, 1)]]) {
      expect(() => decodeBlock(bytes(view({ ranges })))).toThrow("bytes range is empty, out of order or outside its view");
    }
    expect(() => decodeBlock(bytes(view({ ranges: Array.from({ length: DOCUMENT_BOUNDS.byteSegments + 1 }, () => range(0, 1)) }))))
      .toThrow();
    expect(() => decodeBlock(bytes(view({ fileOffset: Number.MAX_SAFE_INTEGER })))).toThrow("runs past the exact integers");
    expect(() => decodeBlock(bytes())).toThrow();
    expect(() => decodeBlock(bytes(...Array.from({ length: DOCUMENT_BOUNDS.byteViews + 1 }, () => view())))).toThrow();
    const hex = (value: string) => decodeBlock({ type: "keyValues", rows: [{ label: "v", value: { kind: "hex", value, tone: "opaque" } }] });
    expect(hex("0a0b").blocks[0]!.type).toBe("keyValues");
    expect(() => hex("xy")).toThrow("does not match its pattern");
    const flow = (stages: number) => decodeBlock({
      type: "keyValues",
      layout: "flow",
      rows: Array.from({ length: stages }, (_, stage) => ({ label: `Stage ${stage}`, value: { kind: "text", value: "RLE" } })),
    });
    expect(flow(DOCUMENT_BOUNDS.flowStages).blocks).toHaveLength(1);
    expect(() => flow(DOCUMENT_BOUNDS.flowStages + 1)).toThrow("flow exceeds its stage bound");
  });
});
