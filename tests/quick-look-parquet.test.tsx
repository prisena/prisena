import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import type { DocumentBlockRenderInput } from "../src/components/document/documentBlockRenderer";
import {
  parquetIdentityLabel,
  parquetPageDescriptor,
  parquetQuickLookPages,
  renderParquetQuickLook,
  schemaFieldPageId,
} from "../plugins/formats/parquet/frontend/parquetQuickLook";
import { decodeQuickLookAccount } from "../plugins/formats/parquet/frontend/quicklook/quickLookDecode";
import { layoutRegionKey } from "../plugins/formats/parquet/frontend/quicklook/quickLookFileLayout";
import { DETACHED_PAGE_POINTER, documentPagePointer } from "../src/workbench/documentPointer";
import { createPresentationMemory } from "../src/shared/presentationMemory";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import type { DocumentBlock, DocumentOperationRef, DocumentPage, DocumentPageDescriptor } from "../src/types";
import {
  PARQUET_PAGES,
  mockOverview,
  operation,
  parquetDocument,
  recordedListing,
  recordedPage,
} from "./documentFixtures";
import { formats, t } from "./quickLookFixtures";

/**
 * The Parquet plugin's Quick Look block (ADR-0087 on ADR-0155 decision 5).
 *
 * The Worker's document names only the subject a page draws; the renderer
 * projects the account itself and drills by addressing pages exactly as the
 * Worker's own links address them. Every assertion runs against the
 * recorded Worker document, so a drift between the renderer's addresses and
 * the Worker's would fail here rather than as a picture that opens nothing.
 */

function quickLookBlocks(page: DocumentPage): Extract<DocumentBlock, { type: "custom" }>[] {
  return page.blocks.filter((block): block is Extract<DocumentBlock, { type: "custom" }> => (
    block.type === "custom" && block.kind === "parquet.quick-look"
  ));
}

const landing = mockOverview.document.pages[0]!;
const rowGroup0 = recordedPage(parquetDocument, PARQUET_PAGES.rowGroup0, "row-group:0");
const columnChunk00 = recordedPage(parquetDocument, PARQUET_PAGES.columnChunk00, "column-chunk:0:0");

/** The seed's `schemaVersion`, as the Worker records it (`QuickLookSeedV1`). */
const QUICK_LOOK_SEED_SCHEMA = "prisena-parquet-quick-look-seed-v1";

describe("the recorded document seeds the Quick Look block", () => {
  test("the landing, Row Group and Column Chunk pages each name the subject they draw", () => {
    expect(quickLookBlocks(landing).map((block) => block.payload)).toEqual([
      { schemaVersion: QUICK_LOOK_SEED_SCHEMA, subject: { kind: "target" } },
    ]);
    expect(quickLookBlocks(rowGroup0).map((block) => block.payload)).toEqual([
      { schemaVersion: QUICK_LOOK_SEED_SCHEMA, subject: { kind: "parquetRowGroup", rowGroup: 0 } },
    ]);
    expect(quickLookBlocks(columnChunk00).map((block) => block.payload)).toEqual([
      { schemaVersion: QUICK_LOOK_SEED_SCHEMA, subject: { kind: "parquetColumnChunk", rowGroup: 0, column: 0 } },
    ]);
    // A Page is a leaf: its page draws no picture.
    const page = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
    expect(quickLookBlocks(page)).toEqual([]);
  });

  test("the Parquet frontend module declares exactly this renderer", () => {
    expect(BUNDLED_PLUGINS[0]!.frontend.blockRenderers["parquet.quick-look"]).toBe(renderParquetQuickLook);
  });
});

describe("a drill opens the page the Worker's own links open", () => {
  /** Every deferred page the recorded document links, by id. */
  function recordedDescriptors() {
    const byId = new Map<string, DocumentPageDescriptor>();
    const visit = (page: DocumentPage) => {
      for (const block of page.blocks) {
        const values = block.type === "table" ? block.rows.flat()
          : block.type === "keyValues" ? block.rows.map((row) => row.value) : [];
        for (const value of values) {
          if (value.kind === "link" && value.target.kind === "deferredPage") {
            byId.set(value.target.page.id, value.target.page);
          }
        }
      }
    };
    [recordedPage(parquetDocument, PARQUET_PAGES.rowGroups, "row-groups"), rowGroup0, columnChunk00].forEach(visit);
    for (const node of recordedListing(parquetDocument, PARQUET_PAGES.schemaOutline).nodes) {
      if (node.deferredPage) byId.set(node.deferredPage.id, node.deferredPage);
    }
    return byId;
  }

  test("Row Group, Column Chunk, Page and column identities address the recorded pages", () => {
    const recorded = recordedDescriptors();
    for (const identity of [
      { kind: "parquetRowGroup", rowGroup: 0 },
      { kind: "parquetColumnChunk", rowGroup: 0, column: 0 },
      { kind: "parquetPage", rowGroup: 0, column: 0, page: 1 },
      { kind: "parquetColumn", column: 0, fieldId: "vendor_id" },
    ] as const) {
      const descriptor = parquetPageDescriptor(identity);
      const worker = recorded.get(descriptor.id);
      expect(worker, `the Worker links ${descriptor.id}`).toBeDefined();
      // The same page projects through the same operation.
      expect(descriptor.load).toEqual(worker!.load);
      // It draws the Worker's level icons, on the page and on each crumb,
      // and names the Worker's kind as its eyebrow.
      expect(descriptor.icon).toBe(worker!.icon);
      expect(descriptor.kind).toBe(worker!.kind);
      expect(descriptor.breadcrumbs.map((crumb) => crumb.icon)).toEqual(worker!.breadcrumbs.map((crumb) => crumb.icon));
    }
  });

  test("a schema field's page id is the Worker's 64-bit FNV-1a of its path", () => {
    const field = recordedListing(parquetDocument, PARQUET_PAGES.schemaOutline).nodes[0]!;
    expect(schemaFieldPageId(field.label)).toBe(field.deferredPage!.id);
  });

  test("names a drill's destination without restating evidence", () => {
    expect(parquetIdentityLabel({ kind: "parquetRowGroup", rowGroup: 3 }, t, formats)).toContain("3");
    expect(parquetIdentityLabel({ kind: "parquetColumn", column: 0, fieldId: "vendor_id" }, t, formats))
      .toContain("vendor_id");
  });
});

describe("the renderer", () => {
  function input(payload: unknown, overrides: Partial<DocumentBlockRenderInput> = {}): DocumentBlockRenderInput {
    return {
      payload,
      blockKey: "session/overview/0",
      live: true,
      project: (request) => Promise.resolve(parquetDocument.projection(request)),
      rows: () => Promise.reject(new Error("no rows")),
      openLink: () => {},
      pointer: DETACHED_PAGE_POINTER,
      memory: createPresentationMemory(),
      ...overrides,
    };
  }

  test("draws the picture card and reads nothing while it renders", () => {
    const projected: DocumentOperationRef[] = [];
    const markup = renderToStaticMarkup(
      <I18nProvider>{renderParquetQuickLook(input(
        { schemaVersion: QUICK_LOOK_SEED_SCHEMA, subject: { kind: "target" } },
        { project: (request) => { projected.push(request); return Promise.resolve({}); } },
      ))}</I18nProvider>,
    );
    expect(markup).toContain('data-block-key="session/overview/0"');
    expect(markup).toContain("Structure overview");
    // The account is asked for by an effect, never during render.
    expect(projected).toEqual([]);
  });

  test("an unreadable payload is explained, never drawn", () => {
    for (const payload of [null, { schemaVersion: "other", subject: { kind: "target" } },
      { schemaVersion: QUICK_LOOK_SEED_SCHEMA, subject: { kind: "target" }, extra: 1 }]) {
      const markup = renderToStaticMarkup(<I18nProvider>{renderParquetQuickLook(input(payload))}</I18nProvider>);
      expect(markup).toContain("The plugin could not read this view&#x27;s payload.");
      expect(markup).not.toContain("data-block-key");
    }
  });

  test("each node points at the page it opens, and each page lights one node", async () => {
    const account = decodeQuickLookAccount(await input(null).project(operation("parquet.quick-look",
      { subject: { kind: "target" }, detail: "folded" })));
    const { pageByNode, nodeByPage } = parquetQuickLookPages(account);
    // A Row Group's head opens its page, and that page lights the head.
    const head = account.rows[0]!;
    expect(pageByNode.get(`row:${head.key}`)).toBe("row-group:0");
    expect(nodeByPage.get("row-group:0")).toBe(`row:${head.key}`);
    // A cell opens its Column Chunk's page; the Outline's own nodes name the
    // same pages, so the two ends meet.
    expect([...pageByNode.values()]).toContain("column-chunk:0:0");
    // A Row Group's pages and bloom filters in the file's layout open its page
    // too (ADR-0156); the page still lights its row head, which lights them.
    const regions = account.layout?.regions ?? [];
    const pages = regions.findIndex((region) => region.kind === "pages");
    expect(pageByNode.get(layoutRegionKey(pages))).toBe("row-group:0");
    expect(pageByNode.get(layoutRegionKey(pages + 1))).toBe("row-group:0");
    // The file's own regions and the indexes every Row Group shares open nothing.
    for (const kind of ["magic", "columnIndex", "offsetIndex", "footer", "tail"] as const) {
      expect(pageByNode.has(layoutRegionKey(regions.findIndex((region) => region.kind === kind)))).toBe(false);
    }
    for (const page of nodeByPage.keys()) expect(pageByNode.get(nodeByPage.get(page)!)).toBe(page);
  });

  test("a Tab's pointer is one page, shared by every subscriber until none is left", () => {
    const pointer = documentPagePointer("tab-pointer");
    expect(documentPagePointer("tab-pointer")).toBe(pointer);
    let seen = 0;
    const unsubscribe = pointer.subscribe(() => { seen += 1; });
    pointer.point("row-group:0");
    pointer.point("row-group:0");
    expect(pointer.current()).toBe("row-group:0");
    expect(seen).toBe(1);
    pointer.point(null);
    unsubscribe();
    // Pointing at nothing with no one listening, the Tab's pointer is forgotten.
    expect(documentPagePointer("tab-pointer")).not.toBe(pointer);
  });

  test("the account it projects is the recorded Worker account", async () => {
    const account = await input(null).project(operation("parquet.quick-look",
      { subject: { kind: "target" }, detail: "folded" })) as { rows: unknown[] };
    expect(account.rows.length).toBeGreaterThan(0);
  });
});
