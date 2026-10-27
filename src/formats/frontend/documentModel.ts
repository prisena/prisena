import { freezeWire, utf8ByteLength, validateWire } from "../../api/wire";
import { checkQueryCatalogHints } from "../../queryCatalog";
import { measurePluginPerformance, type PluginPayloadPerformance } from "../../api/pluginPerformance";
import {
  validateDocumentBytesWindowV1,
  validateDocumentOutlineResultV1,
  validateDocumentPageResultV1,
  validateOpenDocumentResultV1,
} from "../../generated/wire/validators";
import type {
  DocumentBytesWindowV1,
  DocumentOutlineResultV1,
  DocumentPageResultV1,
  OpenDocumentResultV1,
} from "../../generated/wire/types";
import type {
  DocumentBlock,
  DocumentBlockTool,
  DocumentBreadcrumb,
  DocumentByteView,
  DocumentKeyValueRow,
  DocumentLinkTarget,
  DocumentOperationRef,
  DocumentOutlineListing,
  DocumentOutlineNode,
  DocumentOverview,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentPageState,
  DocumentSessionView,
  DocumentTableColumn,
  DocumentTreeNode,
  DocumentTreeTableRow,
  DocumentValue,
  FileRoute,
  InspectionDocument,
  SourceAccess,
  TargetKind,
  WorkerPresentationBinding,
} from "../../types";

/**
 * The frontend's decoder of Inspection Documents (ADR-0155 decision 5).
 *
 * The Rust model in `crates/prisena-model/src/document.rs` is the only
 * definition. Every payload is first proven by the validator generated from
 * it (shapes, closed objects, enumerations, collection bounds, identifier and
 * text patterns), then by the rules a schema cannot state, checked here as
 * `InspectionDocumentV1::validate` checks them: UTF-8 byte bounds, whole-tree
 * node and depth bounds, table shape, a tree-table's row identity, parent
 * order and depth, a list or a page's tags holding only scalar values, a
 * compression ratio that is not negative, Tool admission, a link naming an
 * icon and a mark at once, a row naming both a detail and detail parts, a
 * flow's stage bound, a picture's bars (ADR-0177: at least one, every value
 * a count of one kind that is never negative or absent, only bars naming a
 * link, and drawn on the page), a byte view's named ranges (in order,
 * apart and inside it), first window and read, and references to listed pages. A payload the Worker
 * would have refused is refused here too, before the Workbench keeps it.
 * Icon names and mark ids are held to their patterns only: whether this build
 * binds one is the renderer's question, and an unbound one draws the kind's
 * default. Nothing here renders or reads a Session.
 */

export const INSPECTION_DOCUMENT_SCHEMA = "prisena-inspection-document-v1";
export const OPEN_DOCUMENT_SCHEMA = "prisena-open-document-v1";
export const DOCUMENT_PAGE_SCHEMA = "prisena-document-page-v1";
export const DOCUMENT_OUTLINE_SCHEMA = "prisena-document-outline-v1";
export const DOCUMENT_BYTES_SCHEMA = "prisena-document-bytes-v1";

/** The model's bounds, byte counts in UTF-8 as the Worker measures them. */
export const DOCUMENT_BOUNDS = Object.freeze({
  pages: 256,
  pageBlocks: 64,
  tableRows: 4_096,
  tableColumns: 64,
  keyValueRows: 256,
  detailParts: 8,
  outlineNodes: 1_024,
  outlineDepth: 8,
  treeNodes: 4_096,
  treeDepth: 32,
  listItems: 16,
  sortKeys: 16,
  pageTags: 4,
  badges: 32,
  byteSampleBytes: 1_024,
  byteSegments: 16,
  byteViews: 4,
  byteFields: 64,
  byteFieldDepth: 8,
  byteFacts: 8,
  byteWindowBytes: 16 * 1_024,
  flowStages: 16,
  warnings: 64,
  breadcrumbs: 8,
  columnsHint: 4_096,
  idBytes: 128,
  iconNameBytes: 64,
  markIdBytes: 128,
  labelBytes: 256,
  textBytes: 4_096,
  timestampBytes: 64,
  codeBytes: 16 * 1024,
  requestBytes: 4 * 1024,
  customPayloadBytes: 64 * 1024,
  customFallbackBlocks: 8,
  rowsWindow: 100,
  rowsColumns: 1_024,
  rowsAnnotations: 8,
  rowsNotes: 16,
  exactInteger: Number.MAX_SAFE_INTEGER,
});

export class DocumentDecodeError extends Error {
  constructor(message: string) {
    super(`Inspection Document ${message}`);
    this.name = "DocumentDecodeError";
  }
}

function fail(message: string): never {
  throw new DocumentDecodeError(message);
}

/** UTF-8 byte length, counted as the Worker counts it. */
export const utf8Length = utf8ByteLength;

function bytes(value: string, maximum: number, subject: string): void {
  if (utf8ByteLength(value) > maximum) fail(`${subject} exceeds its bound of ${maximum} bytes`);
}

const DOCUMENT_ID = /^[A-Za-z0-9][A-Za-z0-9._:-]*$/;

export function validDocumentId(value: string): boolean {
  return DOCUMENT_ID.test(value) && value.length <= DOCUMENT_BOUNDS.idBytes;
}

const FUNCTION_ID = /^[a-z][a-z0-9]{0,63}\.[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;

/** `<formatId>.<kebab-name>`, as the model's `valid_function_id`. */
export function validDocumentFunctionId(value: string): boolean {
  return value.length <= 96 && FUNCTION_ID.test(value);
}

function encodedLength(value: unknown): number {
  try {
    return utf8ByteLength(JSON.stringify(value) ?? "");
  } catch {
    return Number.POSITIVE_INFINITY;
  }
}

/** The block kinds a `custom` block's fallback may hold, as the model's rule. */
const CUSTOM_FALLBACK_TYPES: ReadonlySet<DocumentBlock["type"]> = new Set([
  "keyValues", "table", "tree", "code", "bytes", "badges", "warnings",
]);

/** The listed pages a decode may admit links to; `null` admits none. */
type ListedPages = ReadonlySet<string>;

/** The semantic rules of one payload, walked once. */
class DocumentRules {
  constructor(private readonly listed: ListedPages | null) {}

  operation(operation: DocumentOperationRef, subject: string): void {
    if (encodedLength(operation.request) > DOCUMENT_BOUNDS.requestBytes) fail(`${subject} request exceeds its bound`);
  }

  crumbs(crumbs: readonly DocumentBreadcrumb[]): void {
    for (const crumb of crumbs) {
      bytes(crumb.label, DOCUMENT_BOUNDS.labelBytes, "breadcrumb");
    }
  }

  /**
   * A value drawn as itself beside others in `container`, a list or a page's
   * tags: never a list, a link, a sort order or an absent value.
   */
  scalar(value: DocumentValue, container: string): void {
    if (value.kind === "list" || value.kind === "link" || value.kind === "sortOrder" || value.kind === "absent") {
      fail(`${container} holds a ${value.kind} value`);
    }
    this.value(value, `${container} item`);
  }

  descriptor(page: DocumentPageDescriptor): void {
    bytes(page.title, DOCUMENT_BOUNDS.labelBytes, "page descriptor title");
    if (page.kind !== undefined) bytes(page.kind, DOCUMENT_BOUNDS.labelBytes, "page descriptor kind");
    this.crumbs(page.breadcrumbs);
    this.operation(page.load, "page descriptor load");
  }

  link(target: DocumentLinkTarget): void {
    switch (target.kind) {
      case "page":
        if (this.listed !== null && !this.listed.has(target.pageId)) fail(`link names the unknown page ${target.pageId}`);
        return;
      case "deferredPage":
        this.descriptor(target.page);
        return;
      case "rows":
        this.operation(target.operation, "rows link");
    }
  }

  value(value: DocumentValue, subject: string): void {
    switch (value.kind) {
      case "text":
        bytes(value.value, DOCUMENT_BOUNDS.textBytes, subject);
        return;
      case "path":
      case "revision":
        bytes(value.value, DOCUMENT_BOUNDS.textBytes, subject);
        return;
      case "timestamp":
        bytes(value.value, DOCUMENT_BOUNDS.timestampBytes, subject);
        return;
      case "link":
        bytes(value.label, DOCUMENT_BOUNDS.labelBytes, `${subject} label`);
        if (value.icon !== undefined && value.mark !== undefined) fail(`${subject} link names both an icon and a mark`);
        this.link(value.target);
        return;
      case "number":
        if (value.of !== undefined && value.of < 0) fail(`${subject} names a negative whole`);
        return;
      case "bytes":
        // The schema bounds byte values and their totals to exact integers.
        return;
      case "coverage":
        if (value.value < 0 || value.value > 1) fail(`${subject} coverage is not a fraction`);
        return;
      case "status":
        bytes(value.label, DOCUMENT_BOUNDS.labelBytes, `${subject} status`);
        return;
      case "code":
        bytes(value.value, DOCUMENT_BOUNDS.textBytes, subject);
        if (value.note !== undefined) bytes(value.note, DOCUMENT_BOUNDS.labelBytes, `${subject} note`);
        return;
      case "type":
        bytes(value.value, DOCUMENT_BOUNDS.labelBytes, `${subject} type`);
        return;
      case "hex":
        // Its pattern and length are the schema's.
        return;
      case "compressionRatio":
        if (value.value < 0) fail(`${subject} compression ratio is negative`);
        return;
      case "sortOrder":
        for (const key of value.keys) bytes(key.column, DOCUMENT_BOUNDS.labelBytes, `${subject} sort key`);
        return;
      case "list":
        for (const item of value.items) this.scalar(item, `${subject} list`);
        return;
      case "absent":
        bytes(value.reason, DOCUMENT_BOUNDS.labelBytes, `${subject} reason`);
    }
  }

  /** A composed detail: never beside `detail`, its words together no longer than one label. */
  detailParts(row: DocumentKeyValueRow): void {
    const parts = row.detailParts ?? [];
    if (parts.length === 0) return;
    if (row.detail !== undefined) fail("key-value row names both a detail and detail parts");
    let words = 0;
    for (const part of parts) {
      if (part.kind === "text") words += utf8ByteLength(part.value);
      if (part.kind === "compressionRatio" && part.value < 0) fail("key-value detail compression ratio is negative");
    }
    if (words > DOCUMENT_BOUNDS.labelBytes) fail(`key-value detail words exceed their bound of ${DOCUMENT_BOUNDS.labelBytes} bytes`);
  }

  columns(columns: readonly DocumentTableColumn[], subject: string): void {
    const seen = new Set<string>();
    for (const column of columns) {
      bytes(column.id, DOCUMENT_BOUNDS.labelBytes, "column id");
      bytes(column.label, DOCUMENT_BOUNDS.labelBytes, "column label");
      if (seen.has(column.id)) fail(`${subject} repeats the column ${column.id}`);
      seen.add(column.id);
    }
  }

  /**
   * A tree-table's rows, as `tree_table_rows` checks them: unique
   * identifiers, each under a parent listed before it at the parent's depth
   * plus one (a root at depth 1), one value per column of the column's kind,
   * and a valid icon and link.
   */
  treeTableRows(rows: readonly DocumentTreeTableRow[], columns: readonly DocumentTableColumn[]): void {
    const depths = new Map<string, number>();
    for (const row of rows) {
      let expected = 1;
      if (row.parentId !== undefined) {
        const parent = depths.get(row.parentId);
        if (parent === undefined) fail(`tree-table row ${row.id} names a parent not listed before it`);
        expected = parent + 1;
      }
      if (row.depth !== expected) fail(`tree-table row ${row.id} is not at its parent's depth plus one`);
      if (depths.has(row.id)) fail(`tree-table repeats the row ${row.id}`);
      depths.set(row.id, row.depth);
      if (row.cells.length !== columns.length) fail(`tree-table row ${row.id} does not match its columns`);
      row.cells.forEach((cell, column) => {
        this.value(cell, "tree-table cell");
        if (cell.kind !== "absent" && cell.kind !== columns[column]!.kind) {
          fail(`tree-table cell kind ${cell.kind} does not match its column`);
        }
      });
      if (row.link !== undefined) this.link(row.link);
    }
  }

  tree(root: DocumentTreeNode): void {
    let nodes = 0;
    const walk = (node: DocumentTreeNode, depth: number) => {
      nodes += 1;
      if (nodes > DOCUMENT_BOUNDS.treeNodes) fail("tree exceeds its node bound");
      if (depth > DOCUMENT_BOUNDS.treeDepth) fail("tree exceeds its depth bound");
      bytes(node.label, DOCUMENT_BOUNDS.labelBytes, "tree label");
      if (node.value !== undefined) this.value(node.value, "tree value");
      for (const child of node.children ?? []) walk(child, depth + 1);
    };
    walk(root, 1);
  }

  /**
   * A picture's bars, as `bar_rows` checks them: at least one, every value a
   * count of one kind that is never negative, or absent; each link valid.
   */
  bars(rows: readonly DocumentKeyValueRow[]): void {
    if (rows.length === 0) fail("picture draws no bars");
    let unit: "number" | "bytes" | null = null;
    for (const row of rows) {
      if (row.link !== undefined) this.link(row.link);
      const value = row.value;
      if (value.kind === "absent") continue;
      if (value.kind !== "number" && value.kind !== "bytes") fail(`picture bar is a ${value.kind} value`);
      if (value.kind === "number" && value.value < 0) fail("picture bar is negative");
      unit ??= value.kind;
      if (value.kind !== unit) fail("picture bars mix numbers and byte counts");
    }
  }

  /**
   * One view of a `bytes` block (ADR-0178): its offsets within the exact
   * integers, its ranges in order, apart and inside it with their decoded
   * facts, its decoded fields in order, apart and each inside one range, its
   * first window the whole of that window, and either a read, all of itself
   * held, or the reason it cannot be read.
   */
  byteView(view: DocumentByteView): void {
    bytes(view.label, DOCUMENT_BOUNDS.labelBytes, "bytes view label");
    bytes(view.offsetLabel, DOCUMENT_BOUNDS.labelBytes, "bytes view offset label");
    const end = view.length + (view.fileOffset ?? 0);
    if (!Number.isSafeInteger(end)) fail("bytes view runs past the exact integers");
    const ranges = view.ranges ?? [];
    let next = 0;
    for (const range of ranges) {
      bytes(range.label, DOCUMENT_BOUNDS.labelBytes, "bytes range");
      if (range.length < 1 || range.offset < next || range.offset + range.length > view.length) {
        fail("bytes range is empty, out of order or outside its view");
      }
      for (const fact of range.facts ?? []) {
        bytes(fact.label, DOCUMENT_BOUNDS.labelBytes, "bytes range fact");
        // A fact its producer could not state says why.
        if (fact.value.kind === "absent") this.value(fact.value, "bytes range fact");
        else this.scalar(fact.value, "bytes range fact");
      }
      next = range.offset + range.length;
    }
    next = 0;
    for (const field of view.fields ?? []) {
      bytes(field.label, DOCUMENT_BOUNDS.labelBytes, "bytes field");
      const fieldEnd = field.offset + field.length;
      if (field.length < 1 || field.offset < next || fieldEnd > view.length) {
        fail("bytes field is empty, out of order or outside its view");
      }
      if (!ranges.some((range) => field.offset >= range.offset && fieldEnd <= range.offset + range.length)) {
        fail("bytes field is not inside one range");
      }
      if (field.value !== undefined) this.scalar(field.value, "bytes field");
      next = fieldEnd;
    }
    if (view.unavailable !== undefined) {
      bytes(view.unavailable, DOCUMENT_BOUNDS.textBytes, "bytes view reason");
      if (view.firstWindow !== undefined || view.read !== undefined || (view.fields ?? []).length > 0) {
        fail("an unavailable bytes view holds bytes");
      }
      return;
    }
    if (view.firstWindow !== undefined
      && view.firstWindow.length !== 2 * Math.min(view.length, DOCUMENT_BOUNDS.byteWindowBytes)) {
      fail("bytes view's first window is not its whole first window");
    }
    if (view.read !== undefined) {
      this.operation(view.read, "bytes view read");
    } else if (view.firstWindow === undefined || view.length > DOCUMENT_BOUNDS.byteWindowBytes) {
      fail("bytes view neither reads nor holds all of itself");
    }
  }

  block(block: DocumentBlock): void {
    if ("title" in block && block.title !== undefined) bytes(block.title, DOCUMENT_BOUNDS.labelBytes, "block title");
    const tool = documentBlockTool(block);
    // A rows block is read into the Preview Tool or on its page; the
    // Properties Tool states facts, badges and caveats; a page's picture is
    // drawn on its page; nothing else names either.
    const admitted = block.type === "rows"
      ? tool === "preview" || tool === "none"
      : documentBlockIsPicture(block)
        ? tool === "none"
        : tool === "properties"
          ? block.type === "keyValues" || block.type === "badges" || block.type === "warnings"
          : tool !== "preview";
    if (!admitted) fail(`${block.type} block may not name the ${tool} Tool`);
    switch (block.type) {
      case "keyValues":
        if (block.layout === "flow" && block.rows.length > DOCUMENT_BOUNDS.flowStages) {
          fail("flow exceeds its stage bound");
        }
        if (documentBlockIsPicture(block)) this.bars(block.rows);
        else if (block.rows.some((row) => row.link !== undefined)) fail("key-value row names a link outside a picture");
        for (const row of block.rows) {
          bytes(row.label, DOCUMENT_BOUNDS.labelBytes, "key-value label");
          if (row.detail !== undefined) bytes(row.detail, DOCUMENT_BOUNDS.labelBytes, "key-value detail");
          this.detailParts(row);
          this.value(row.value, "key-value value");
        }
        return;
      case "table": {
        this.columns(block.columns, "table columns");
        block.rows.forEach((row, index) => {
          if (row.length !== block.columns.length) fail(`table row ${index} does not match its columns`);
          row.forEach((cell, column) => {
            this.value(cell, "table cell");
            if (cell.kind !== "absent" && cell.kind !== block.columns[column]!.kind) {
              fail(`table cell kind ${cell.kind} does not match its column`);
            }
          });
        });
        if (block.total !== undefined && (block.offset ?? 0) + block.rows.length > block.total) {
          fail("table total is smaller than its window");
        }
        if (block.more !== undefined) this.operation(block.more, "table more");
        if (block.previous !== undefined) this.operation(block.previous, "table previous");
        return;
      }
      case "treeTable":
        this.columns(block.columns, "tree-table columns");
        this.treeTableRows(block.rows, block.columns);
        if (block.total !== undefined && block.rows.length > block.total) fail("tree-table total is smaller than its rows");
        if (block.more !== undefined) this.operation(block.more, "tree-table more");
        return;
      case "tree":
        this.tree(block.root);
        return;
      case "code":
        bytes(block.text, DOCUMENT_BOUNDS.codeBytes, "code text");
        return;
      case "bytes":
        // The view count, hexadecimal pattern and window length bound are the
        // schema's; what each view holds is checked against its own length.
        for (const view of block.views) this.byteView(view);
        return;
      case "badges":
        for (const badge of block.items) bytes(badge.label, DOCUMENT_BOUNDS.labelBytes, "badge");
        return;
      case "warnings":
        if (block.scope !== undefined) bytes(block.scope, DOCUMENT_BOUNDS.labelBytes, "warnings scope");
        for (const warning of block.items) bytes(warning, DOCUMENT_BOUNDS.textBytes, "warning");
        return;
      case "rows":
        this.operation(block.operation, "rows operation");
        if (block.columnsHint !== undefined) this.columns(block.columnsHint, "rows columns hint");
        return;
      case "custom":
        if (encodedLength(block.payload) > DOCUMENT_BOUNDS.customPayloadBytes) fail("custom payload exceeds its bound");
        // What stands in for the picture is static evidence drawn in its place.
        for (const fallback of block.fallback ?? []) {
          if (!CUSTOM_FALLBACK_TYPES.has(fallback.type)) fail(`custom fallback may not hold a ${fallback.type} block`);
          if (fallback.tool !== undefined) fail("custom fallback block names a Tool");
          this.block(fallback);
        }
    }
  }

  page(page: DocumentPage): void {
    bytes(page.title, DOCUMENT_BOUNDS.labelBytes, "page title");
    this.crumbs(page.breadcrumbs);
    if (page.kind !== undefined) bytes(page.kind, DOCUMENT_BOUNDS.labelBytes, "page kind");
    for (const tag of page.tags ?? []) this.scalar(tag, "page tags");
    // A page's actions are ways on: links only.
    for (const action of page.actions ?? []) {
      if (action.kind !== "link") fail(`page action is a ${action.kind} value`);
      this.value(action, "page action");
    }
    if (page.load !== undefined) {
      this.operation(page.load, "page load");
      if (page.blocks.length > 0) fail(`deferred page ${page.id} carries blocks`);
      if (page.detail !== undefined) fail(`deferred page ${page.id} names a detail read`);
    }
    if (page.detail !== undefined) this.operation(page.detail, "page detail read");
    for (const block of page.blocks) this.block(block);
    const previews = page.blocks.filter((block) => block.type === "rows" && documentBlockTool(block) === "preview");
    if (previews.length > 1) fail(`page ${page.id} presents more than one rows block in the Preview Tool`);
    // The page's Bytes page shows its one `bytes` block, a custom block's
    // fallback counted.
    if (documentPageByteBlocks(page).length > 1) fail(`page ${page.id} holds more than one bytes block`);
  }

  /**
   * One outline level. `pages` holds the document's page ids, or `null` for
   * a lazily listed result, whose nodes open deferred pages or nothing.
   */
  outline(nodes: readonly DocumentOutlineNode[], pages: ReadonlySet<string> | null): void {
    const ids = new Set<string>();
    const walk = (node: DocumentOutlineNode, depth: number) => {
      if (ids.size + 1 > DOCUMENT_BOUNDS.outlineNodes) fail("outline exceeds its node bound");
      if (depth > DOCUMENT_BOUNDS.outlineDepth) fail("outline exceeds its depth bound");
      if (ids.has(node.id)) fail(`outline repeats ${node.id}`);
      ids.add(node.id);
      bytes(node.label, DOCUMENT_BOUNDS.labelBytes, "outline label");
      if (node.pageId !== undefined && node.deferredPage !== undefined) fail(`outline node ${node.id} opens two pages`);
      if (node.pageId !== undefined && (pages === null || !pages.has(node.pageId))) {
        fail(`outline names the unknown page ${node.pageId}`);
      }
      if (node.deferredPage !== undefined) this.descriptor(node.deferredPage);
      if (node.more !== undefined) this.operation(node.more, "outline more");
      for (const child of node.children ?? []) walk(child, depth + 1);
    };
    for (const node of nodes) walk(node, 1);
  }
}

/**
 * Hold one page descriptor to the rules beyond its schema, as the document's
 * own descriptors are held: for a `rows` annotation's target pages.
 */
export function checkDocumentPageDescriptor(page: DocumentPageDescriptor): void {
  new DocumentRules(null).descriptor(page);
}

/** A page's picture drawn as bars: a `keyValues` block in the `bars` or `series` layout. */
export type DocumentPictureBlock = Extract<DocumentBlock, { type: "keyValues" }> & {
  readonly layout: "bars" | "series";
};

/** Whether a block is its page's picture drawn as bars (ADR-0177). */
export function documentBlockIsPicture(block: DocumentBlock): block is DocumentPictureBlock {
  return block.type === "keyValues" && (block.layout === "bars" || block.layout === "series");
}

/** The Tool that presents a block: its own, else its kind's default. */
export function documentBlockTool(block: DocumentBlock): DocumentBlockTool {
  if (block.tool !== undefined) return block.tool;
  if (block.type === "rows") return "preview";
  return "none";
}

/** Hold one whole document to the rules beyond its schema. */
function checkDocument(document: InspectionDocument): void {
  bytes(document.title, DOCUMENT_BOUNDS.labelBytes, "title");
  const pageIds = new Set<string>();
  for (const page of document.pages) {
    if (pageIds.has(page.id)) fail(`repeats the page ${page.id}`);
    pageIds.add(page.id);
  }
  const rules = new DocumentRules(pageIds);
  for (const page of document.pages) rules.page(page);
  rules.outline(document.outline, pageIds);
}

/** The listed page ids of one document. */
export function listedPageIds(document: InspectionDocument): ReadonlySet<string> {
  return new Set(document.pages.map((page) => page.id));
}

/**
 * One page projection (`prisena-document-page-v1`): whole, the page the
 * Workbench asked for, and linking only to pages its document lists. The
 * page a detail read returns (ADR-0160) is complete: it names no further
 * detail read.
 */
export function decodeDocumentPage(
  value: unknown,
  expectedPageId: string,
  document: InspectionDocument | null = null,
  { detail = false }: { readonly detail?: boolean } = {},
): DocumentPage {
  const result: DocumentPageResultV1 = validateWire(value, validateDocumentPageResultV1, "Inspection Document page projection");
  const page = result.page;
  new DocumentRules(document === null ? null : listedPageIds(document)).page(page);
  if (page.load !== undefined) fail(`projected page ${page.id} is still deferred`);
  if (page.id !== expectedPageId) fail(`projected page ${page.id} is not the requested ${expectedPageId}`);
  if (detail && page.detail !== undefined) fail(`the detail read of page ${page.id} names another`);
  return freezeWire(page);
}

/** One lazily listed outline result (`prisena-document-outline-v1`). */
export function decodeOutlineListing(value: unknown): DocumentOutlineListing {
  const result: DocumentOutlineResultV1 = validateWire(value, validateDocumentOutlineResultV1, "Inspection Document outline listing");
  new DocumentRules(null).outline(result.nodes, null);
  return freezeWire({ nodes: result.nodes, more: result.more ?? null });
}

/** A page's `bytes` block (ADR-0178). */
export type DocumentBytesBlock = Extract<DocumentBlock, { type: "bytes" }>;

/** A page's `bytes` blocks, wherever they stand: a custom block's fallback counts. */
export function documentPageByteBlocks(page: Pick<DocumentPage, "blocks">): readonly DocumentBytesBlock[] {
  return page.blocks.flatMap((block): DocumentBytesBlock[] => {
    if (block.type === "bytes") return [block];
    if (block.type === "custom") {
      return (block.fallback ?? []).filter((fallback): fallback is DocumentBytesBlock => fallback.type === "bytes");
    }
    return [];
  });
}

/** The one `bytes` block a page's Bytes page shows, if the page holds one. */
export function documentPageBytesBlock(page: Pick<DocumentPage, "blocks">): DocumentBytesBlock | undefined {
  return documentPageByteBlocks(page)[0];
}

/** How many windows of the fixed grid a byte view of `length` bytes is read in. */
export function byteWindowCount(length: number): number {
  return Math.ceil(length / DOCUMENT_BOUNDS.byteWindowBytes);
}

/** How many bytes window `window` of a `length`-byte view holds; 0 past its last. */
export function byteWindowLength(length: number, window: number): number {
  const start = window * DOCUMENT_BOUNDS.byteWindowBytes;
  return start < length ? Math.min(DOCUMENT_BOUNDS.byteWindowBytes, length - start) : 0;
}

/** Hexadecimal digits a document carries (two lowercase per byte) as bytes. */
export function hexBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

/**
 * One window of a byte view (`prisena-document-bytes-v1`, ADR-0178): the
 * window asked for, of the view as long as the block that named the read
 * states, holding exactly that window's bytes. A view whose length changed
 * since its page was delivered is refused rather than drawn over it.
 */
export function decodeDocumentBytesWindow(
  value: unknown,
  expected: { readonly window: number; readonly length: number },
): DocumentBytesWindowV1 {
  const window: DocumentBytesWindowV1 = validateWire(value, validateDocumentBytesWindowV1, "Inspection Document byte window");
  if (window.window !== expected.window) fail(`byte window ${window.window} is not the requested ${expected.window}`);
  if (window.length !== expected.length) fail(`byte view is now ${window.length} bytes, not the ${expected.length} its page states`);
  const held = byteWindowLength(window.length, window.window);
  if (held === 0 || window.hex.length !== held * 2) fail(`byte window ${window.window} does not hold its ${held} bytes`);
  return freezeWire(window);
}

/** The trusted identity facts the Workbench adds to a published overview. */
export interface OpenDocumentIdentity {
  readonly targetKind: TargetKind;
  readonly sourceAccess?: SourceAccess;
  readonly worker?: WorkerPresentationBinding;
}

/**
 * Decode one Open result (`prisena-open-document-v1`) into the Session's
 * overview: the published identity plus the validated document.
 */
export function decodeOpenDocument(
  value: unknown,
  identity: OpenDocumentIdentity,
  performance?: PluginPayloadPerformance,
): DocumentOverview {
  const result: OpenDocumentResultV1 = validateWire(value, validateOpenDocumentResultV1,
    "Inspection Document Open result", {}, performance && { ...performance, stage: "pluginValidate" });
  return measurePluginPerformance(performance, "pluginModel", () => {
    const overview = result.overview;
    for (const key of ["sessionId", "sourceName", "sourcePath", "sourceRevision"] as const) {
      bytes(overview[key], DOCUMENT_BOUNDS.textBytes, `Open ${key}`);
    }
    if (overview.modifiedAt !== undefined) bytes(overview.modifiedAt, DOCUMENT_BOUNDS.textBytes, "Open modifiedAt");
    for (const warning of overview.warnings) bytes(warning, DOCUMENT_BOUNDS.textBytes, "Open warning");
    checkQueryCatalogHints(overview, fail);
    const queryColumns = new Set<string>();
    for (const name of overview.queryColumns ?? []) {
      bytes(name, DOCUMENT_BOUNDS.labelBytes, "Open query column");
      if (queryColumns.has(name)) fail(`Open result repeats the query column ${name}`);
      queryColumns.add(name);
    }
    // Each table beside `data` has a name of its own and lists a column once.
    const queryTables = new Set<string>(["data"]);
    for (const table of overview.queryTables ?? []) {
      if (queryTables.has(table.name)) fail(`Open result names the query table ${table.name} twice`);
      queryTables.add(table.name);
      const columns = new Set<string>();
      for (const name of table.columns) {
        bytes(name, DOCUMENT_BOUNDS.labelBytes, "Open query table column");
        if (columns.has(name)) fail(`Open result repeats the column ${name} of the query table ${table.name}`);
        columns.add(name);
      }
    }
    checkDocument(result.document);
    return freezeWire({
      targetKind: identity.targetKind,
      ...overview,
      document: result.document,
      ...(identity.sourceAccess ? { sourceAccess: identity.sourceAccess } : {}),
      ...(identity.worker ? { worker: identity.worker } : {}),
    });
  });
}

/** Every `rows` block column hint of a document's listed pages, in order. */
export function documentColumnHints(document: InspectionDocument): readonly DocumentTableColumn[] {
  return document.pages.flatMap((page) => page.blocks.flatMap((block) => (
    block.type === "rows" ? block.columnsHint ?? [] : []
  )));
}

/** The landing page's id: the document's first page. */
export function landingPageId(overview: DocumentOverview): string {
  return overview.document.pages[0]!.id;
}

/**
 * The document page a File Route addresses: the landing page, a listed page,
 * or a deferred page this Session opened; `null` for any other id.
 */
export function documentPageIdOfRoute(
  route: FileRoute,
  overview: DocumentOverview,
  descriptors: Readonly<Record<string, DocumentPageDescriptor>> = {},
): string | null {
  if (route.page.page === "overview") return landingPageId(overview);
  const pageId = route.page.pageId;
  return overview.document.pages.some((page) => page.id === pageId) || descriptors[pageId] !== undefined
    ? pageId : null;
}

/** What the Workbench knows of one page before and after it is projected. */
export interface ResolvedDocumentPage {
  /** The page as its document lists it, or as its descriptor names it. */
  readonly id: string;
  readonly title: string;
  readonly breadcrumbs: readonly DocumentBreadcrumb[];
  /** What kind of thing the page is about, as its subject bar's eyebrow; null when none says. */
  readonly kind: string | null;
  /**
   * The Workbench icon the page names: its projection's, else its listing's
   * or descriptor's; null when none names one. The renderer resolves it.
   */
  readonly icon: string | null;
  /** The operation that projects it; absent for a page the document lists whole. */
  readonly load: DocumentOperationRef | null;
  /** The page to draw: the listed page, or its projection once loaded. */
  readonly page: DocumentPage | null;
  readonly state: DocumentPageState | null;
  /** The page is not in the document; a link or the Outline opened it. */
  readonly deferred: boolean;
}

/** One page of a Session's view: listed or deferred, as far as it was projected. */
export function resolveDocumentPage(view: DocumentSessionView, pageId: string): ResolvedDocumentPage | null {
  const listed = view.overview.document.pages.find((page) => page.id === pageId);
  const descriptor = listed ? undefined : view.descriptors[pageId];
  if (!listed && !descriptor) return null;
  const state = view.pages[pageId] ?? null;
  const load = listed ? listed.load ?? null : descriptor!.load;
  const projected = state === null ? null : state.page;
  const page = projected ?? (listed && listed.load === undefined ? listed : null);
  const title = page?.title ?? listed?.title ?? descriptor!.title;
  const breadcrumbs = page?.breadcrumbs ?? listed?.breadcrumbs ?? descriptor!.breadcrumbs;
  const icon = page?.icon ?? listed?.icon ?? descriptor?.icon ?? null;
  const kind = page?.kind ?? listed?.kind ?? descriptor?.kind ?? null;
  return { id: pageId, title, breadcrumbs, kind, icon, load, page, state, deferred: listed === undefined };
}
