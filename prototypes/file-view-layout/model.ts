// PROTOTYPE / THROWAWAY. The one data model the three variants share: the
// Browser Mock's recorded Parquet document (real Worker replies replayed
// through the production decoders), a node identity that every surface
// selects and hovers, and the byte-order structure the strips draw from the
// tables the pages already state. No native call, no source read.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  browserMockDocumentOperation,
  browserMockDocumentOverview,
} from "../../src/api/browserMockDocuments";
import { targetKindOfFormat } from "../../src/formats/frontend/catalog";
import {
  decodeDocumentPage,
  landingPageId,
} from "../../src/formats/frontend/documentModel";
import { parquetPageDescriptor } from "../../src/formats/frontend/parquetQuickLook";
import { decodeQuickLookAccount, quickLookKey } from "../../src/components/quicklook/quickLookDecode";
import type {
  QuickLookIdentity,
  QuickLookRequest,
  QuickLookState,
  QuickLookSubject,
} from "../../src/components/quicklook/quickLookTypes";
import type {
  DocumentBlock,
  DocumentOperationRef,
  DocumentOverview,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentPageState,
  DocumentSessionView,
  DocumentValue,
} from "../../src/types";

// ---------------------------------------------------------------------------
// Node identity: what every surface selects, hovers and drills.
// ---------------------------------------------------------------------------

export type NodeIdentity =
  | { readonly kind: "target" }
  | { readonly kind: "parquetRowGroup"; readonly rowGroup: number }
  | { readonly kind: "parquetColumnChunk"; readonly rowGroup: number; readonly column: number }
  | { readonly kind: "parquetPage"; readonly rowGroup: number; readonly column: number; readonly page: number };

export const TARGET: NodeIdentity = Object.freeze({ kind: "target" });

export function nodeKey(node: NodeIdentity): string {
  switch (node.kind) {
    case "target": return "target";
    case "parquetRowGroup": return `rg:${node.rowGroup}`;
    case "parquetColumnChunk": return `cc:${node.rowGroup}:${node.column}`;
    case "parquetPage": return `pg:${node.rowGroup}:${node.column}:${node.page}`;
  }
}

export function sameNode(left: NodeIdentity | null, right: NodeIdentity | null): boolean {
  return left !== null && right !== null && nodeKey(left) === nodeKey(right);
}

export function parentOf(node: NodeIdentity): NodeIdentity | null {
  switch (node.kind) {
    case "target": return null;
    case "parquetRowGroup": return TARGET;
    case "parquetColumnChunk": return { kind: "parquetRowGroup", rowGroup: node.rowGroup };
    case "parquetPage": return { kind: "parquetColumnChunk", rowGroup: node.rowGroup, column: node.column };
  }
}

/** The chain from the file down to the node, the node last. */
export function trailOf(node: NodeIdentity): NodeIdentity[] {
  const trail: NodeIdentity[] = [];
  for (let current: NodeIdentity | null = node; current !== null; current = parentOf(current)) trail.unshift(current);
  return trail;
}

/** Whether `ancestor` contains `node` (or is it). */
export function contains(ancestor: NodeIdentity, node: NodeIdentity): boolean {
  return trailOf(node).some((step) => sameNode(step, ancestor));
}

export type NodeTone = "file" | "row-group" | "column-chunk" | "page";

export function nodeTone(node: NodeIdentity): NodeTone {
  switch (node.kind) {
    case "target": return "file";
    case "parquetRowGroup": return "row-group";
    case "parquetColumnChunk": return "column-chunk";
    case "parquetPage": return "page";
  }
}

export function nodeIcon(node: NodeIdentity): "parquet" | "rowGroup" | "columnChunk" | "page" {
  switch (node.kind) {
    case "target": return "parquet";
    case "parquetRowGroup": return "rowGroup";
    case "parquetColumnChunk": return "columnChunk";
    case "parquetPage": return "page";
  }
}

export function nodeKindLabel(node: NodeIdentity): string {
  switch (node.kind) {
    case "target": return "File";
    case "parquetRowGroup": return "Row group";
    case "parquetColumnChunk": return "Column chunk";
    case "parquetPage": return "Physical page";
  }
}

/** The Quick Look subject a node has a picture of; a Page has none. */
export function subjectOf(node: NodeIdentity): QuickLookSubject | null {
  switch (node.kind) {
    case "target": return { kind: "target" };
    case "parquetRowGroup": return { kind: "parquetRowGroup", rowGroup: node.rowGroup };
    case "parquetColumnChunk": return { kind: "parquetColumnChunk", rowGroup: node.rowGroup, column: node.column };
    case "parquetPage": return null;
  }
}

/** A Quick Look identity (a picture node) as a selectable node; a schema column is not one. */
export function nodeOfIdentity(identity: QuickLookIdentity): NodeIdentity | null {
  switch (identity.kind) {
    case "parquetRowGroup": return { kind: "parquetRowGroup", rowGroup: identity.rowGroup };
    case "parquetColumnChunk": return { kind: "parquetColumnChunk", rowGroup: identity.rowGroup, column: identity.column };
    case "parquetPage": return { kind: "parquetPage", rowGroup: identity.rowGroup, column: identity.column, page: identity.page };
    case "parquetColumn": return null;
  }
}

export function identityOfNode(node: NodeIdentity): QuickLookIdentity | null {
  return node.kind === "target" ? null : node;
}

/** The page ids the Worker's own links use (`parquet_document.rs`). */
export function pageIdOf(node: NodeIdentity, overview: DocumentOverview): string {
  return node.kind === "target" ? landingPageId(overview) : parquetPageDescriptor(node).id;
}

/** The node a Worker page id names, or null for a page that is not a node (a schema field). */
export function nodeOfPageId(pageId: string, overview: DocumentOverview): NodeIdentity | null {
  if (pageId === landingPageId(overview)) return TARGET;
  let match = /^row-group:(\d+)$/.exec(pageId);
  if (match) return { kind: "parquetRowGroup", rowGroup: Number(match[1]) };
  match = /^column-chunk:(\d+):(\d+)$/.exec(pageId);
  if (match) return { kind: "parquetColumnChunk", rowGroup: Number(match[1]), column: Number(match[2]) };
  match = /^page:(\d+):(\d+):(\d+)$/.exec(pageId);
  if (match) return { kind: "parquetPage", rowGroup: Number(match[1]), column: Number(match[2]), page: Number(match[3]) };
  return null;
}

/** The page whose blocks state the node's facts. */
export function factsPageId(node: NodeIdentity, overview: DocumentOverview): string {
  return pageIdOf(node, overview);
}

/** The page whose table lists the node's children; a Page lists none. */
export function childrenPageId(node: NodeIdentity, overview: DocumentOverview): string | null {
  switch (node.kind) {
    case "target": return overview.document.pages.find((page) => page.id === "row-groups")?.id ?? null;
    case "parquetRowGroup":
    case "parquetColumnChunk": return pageIdOf(node, overview);
    case "parquetPage": return null;
  }
}

// ---------------------------------------------------------------------------
// Blocks: what a page states, picked apart for the panes.
// ---------------------------------------------------------------------------

export type TableBlock = Extract<DocumentBlock, { type: "table" }>;
export type KeyValuesBlock = Extract<DocumentBlock, { type: "keyValues" }>;

export function tableBlockOf(page: DocumentPage | null): { block: TableBlock; index: number } | null {
  if (page === null) return null;
  const index = page.blocks.findIndex((block) => block.type === "table");
  return index < 0 ? null : { block: page.blocks[index] as TableBlock, index };
}

export function metricBlockOf(page: DocumentPage | null): { block: KeyValuesBlock; index: number } | null {
  if (page === null) return null;
  const index = page.blocks.findIndex((block) => block.type === "keyValues" && block.layout === "metrics");
  return index < 0 ? null : { block: page.blocks[index] as KeyValuesBlock, index };
}

/** The fact cards of a page: key-values (not the strip), badges and unscoped warnings. */
export function factBlocksOf(page: DocumentPage | null): { block: DocumentBlock; index: number }[] {
  if (page === null) return [];
  return page.blocks.flatMap((block, index): { block: DocumentBlock; index: number }[] => {
    if (block.type === "keyValues" && block.layout !== "metrics") return [{ block, index }];
    if (block.type === "badges") return [{ block, index }];
    return [];
  });
}

export function warningsBlocksOf(page: DocumentPage | null): { block: DocumentBlock; index: number }[] {
  if (page === null) return [];
  return page.blocks.flatMap((block, index) => (block.type === "warnings" ? [{ block, index }] : []));
}

export function numberOf(value: DocumentValue | undefined): number | null {
  if (!value) return null;
  return value.kind === "bytes" || value.kind === "number" ? value.value : null;
}

export function textOf(value: DocumentValue | undefined): string | null {
  if (!value) return null;
  switch (value.kind) {
    case "text": return value.value;
    case "link": return value.label;
    case "code": return value.value;
    default: return null;
  }
}

export function columnIndex(block: TableBlock, label: string): number {
  return block.columns.findIndex((column) => column.label === label);
}

/** The node a table row's first link opens, by the Worker's page id. */
export function rowNode(block: TableBlock, row: readonly DocumentValue[], overview: DocumentOverview): NodeIdentity | null {
  for (const cell of row) {
    if (cell.kind !== "link") continue;
    const target = cell.target;
    const pageId = target.kind === "page" ? target.pageId : target.kind === "deferredPage" ? target.page.id : null;
    if (pageId === null) continue;
    const node = nodeOfPageId(pageId, overview);
    if (node !== null) return node;
  }
  void block;
  return null;
}

// ---------------------------------------------------------------------------
// Byte-order structure, from the tables the pages already state.
// ---------------------------------------------------------------------------

export interface Segment {
  readonly node: NodeIdentity;
  readonly label: string;
  readonly offset: number;
  readonly length: number;
  /** A Page's kind (Dictionary Page, Data Page V2); a Column Chunk's codec. */
  readonly note: string | null;
}

export interface FileStructure {
  readonly fileSize: number;
  /** Every Row Group's data span, from the Row Groups table; null until that page is projected. */
  readonly rowGroups: readonly Segment[] | null;
  /** A projected Row Group's Column Chunk spans, by Row Group ordinal. */
  readonly chunks: Readonly<Record<number, readonly Segment[]>>;
  /** A projected Column Chunk's Page spans, by `rg:col`. */
  readonly pages: Readonly<Record<string, readonly Segment[]>>;
  /** Leaf column paths in column order, once a Row Group page states them. */
  readonly columnNames: readonly string[] | null;
  /** The footer span derived from the last Row Group's end and the file size (magic + length excluded). */
  readonly footer: { readonly offset: number; readonly length: number } | null;
}

function segmentsOfTable(
  block: TableBlock,
  overview: DocumentOverview,
  offsetLabel: string,
  lengthLabel: string,
  noteLabel: string | null,
): Segment[] {
  const offsetAt = columnIndex(block, offsetLabel);
  const lengthAt = columnIndex(block, lengthLabel);
  const noteAt = noteLabel === null ? -1 : columnIndex(block, noteLabel);
  if (offsetAt < 0 || lengthAt < 0) return [];
  return block.rows.flatMap((row) => {
    const node = rowNode(block, row, overview);
    const offset = numberOf(row[offsetAt]);
    const length = numberOf(row[lengthAt]);
    if (node === null || offset === null || length === null) return [];
    const label = row.find((cell) => cell.kind === "link")?.kind === "link"
      ? (row.find((cell) => cell.kind === "link") as Extract<DocumentValue, { kind: "link" }>).label
      : nodeKey(node);
    return [{ node, label, offset, length, note: noteAt < 0 ? null : textOf(row[noteAt]) }];
  });
}

export function structureOf(
  overview: DocumentOverview,
  pages: Readonly<Record<string, DocumentPageState>>,
): FileStructure {
  const loaded = (pageId: string): DocumentPage | null => {
    const state = pages[pageId];
    return state?.status === "loaded" ? state.page : null;
  };
  const rowGroupsTable = tableBlockOf(loaded("row-groups"));
  const rowGroups = rowGroupsTable === null
    ? null
    : segmentsOfTable(rowGroupsTable.block, overview, "File offset", "Compressed", null);
  const chunks: Record<number, Segment[]> = {};
  const pagesByChunk: Record<string, Segment[]> = {};
  let columnNames: string[] | null = null;
  for (const [pageId, state] of Object.entries(pages)) {
    if (state.status !== "loaded") continue;
    const node = nodeOfPageId(pageId, overview);
    const table = tableBlockOf(state.page);
    if (node === null || table === null) continue;
    if (node.kind === "parquetRowGroup") {
      const segments = segmentsOfTable(table.block, overview, "Data offset", "Compressed", "Codec");
      chunks[node.rowGroup] = segments;
      if (columnNames === null && segments.length > 0) columnNames = segments.map((segment) => segment.label);
    } else if (node.kind === "parquetColumnChunk") {
      // A Page's stored bytes are its header plus its compressed payload.
      const headerAt = columnIndex(table.block, "Header bytes");
      const segments = segmentsOfTable(table.block, overview, "File offset", "Compressed size", "Page kind")
        .map((segment, index) => {
          const header = headerAt < 0 ? 0 : numberOf(table.block.rows[index]?.[headerAt]) ?? 0;
          return { ...segment, length: segment.length + header };
        });
      pagesByChunk[`${node.rowGroup}:${node.column}`] = segments;
    }
  }
  const last = rowGroups === null || rowGroups.length === 0 ? null : rowGroups[rowGroups.length - 1];
  const footer = last === null
    ? null
    : { offset: last.offset + last.length, length: Math.max(0, overview.fileSize - 8 - (last.offset + last.length)) };
  return { fileSize: overview.fileSize, rowGroups, chunks, pages: pagesByChunk, columnNames, footer };
}

// ---------------------------------------------------------------------------
// The recorded document, replayed through the production decoders.
// ---------------------------------------------------------------------------

export interface MockDocument {
  readonly overview: DocumentOverview;
  /** What `DocumentRenderer` and the block cards read. */
  readonly view: DocumentSessionView;
  readonly structure: FileStructure;
  /** Project a page once; a page the recording does not hold fails, saying so. */
  ensurePage(pageId: string, descriptor?: DocumentPageDescriptor): void;
  pageOf(pageId: string): DocumentPage | null;
  /** The Quick Look account of one request, asked for once. */
  quickLook(request: QuickLookRequest): QuickLookState | null;
  ensureQuickLook(request: QuickLookRequest): void;
  /** One retained projection of the producer's own Function, as private JSON. */
  project(operation: DocumentOperationRef): Promise<unknown>;
}

const PARQUET_TARGET_KIND = targetKindOfFormat("parquet") ?? "parquetFile";

export function useMockDocument(): { document: MockDocument | null; error: string | null } {
  const [overview, setOverview] = useState<DocumentOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pages, setPages] = useState<Readonly<Record<string, DocumentPageState>>>({});
  const [descriptors, setDescriptors] = useState<Readonly<Record<string, DocumentPageDescriptor>>>({});
  const [quickLooks, setQuickLooks] = useState<Readonly<Record<string, QuickLookState>>>({});
  const pending = useRef(new Set<string>());

  useEffect(() => {
    let cancelled = false;
    browserMockDocumentOverview(PARQUET_TARGET_KIND)
      .then((loaded) => { if (!cancelled) setOverview(loaded); })
      .catch((failure: unknown) => { if (!cancelled) setError(failure instanceof Error ? failure.message : String(failure)); });
    return () => { cancelled = true; };
  }, []);

  const project = useCallback(async (operation: DocumentOperationRef): Promise<unknown> => {
    if (overview === null) throw new Error("The recorded document is not loaded yet");
    return browserMockDocumentOperation(overview, operation, "retainedProjection");
  }, [overview]);

  const ensurePage = useCallback((pageId: string, descriptor?: DocumentPageDescriptor) => {
    if (overview === null) return;
    if (pending.current.has(pageId)) return;
    const listed = overview.document.pages.find((page) => page.id === pageId);
    const load = listed ? listed.load ?? null : descriptor?.load ?? null;
    if (listed && load === null) return; // stated whole in the document
    if (load === null) return;
    pending.current.add(pageId);
    if (descriptor && !listed) setDescriptors((current) => (current[pageId] ? current : { ...current, [pageId]: descriptor }));
    setPages((current) => ({ ...current, [pageId]: { status: "loading", requestId: pageId, page: null } }));
    browserMockDocumentOperation(overview, load, "page")
      .then((value) => {
        const page = decodeDocumentPage(value, pageId, overview.document);
        setPages((current) => ({ ...current, [pageId]: { status: "loaded", page } }));
      })
      .catch((failure: unknown) => {
        const message = failure instanceof Error ? failure.message : String(failure);
        setPages((current) => ({ ...current, [pageId]: { status: "failed", requestId: pageId, error: message, page: null } }));
      });
  }, [overview]);

  const ensureQuickLook = useCallback((request: QuickLookRequest) => {
    if (overview === null) return;
    const key = quickLookKey(request);
    if (pending.current.has(`ql:${key}`)) return;
    pending.current.add(`ql:${key}`);
    setQuickLooks((current) => ({ ...current, [key]: { requestId: key, request, data: null, loading: true, error: null } }));
    browserMockDocumentOperation(overview, { functionId: "parquet.quick-look", request: { subject: request.subject, detail: request.detail } }, "retainedProjection")
      .then((value) => {
        const data = decodeQuickLookAccount(value);
        setQuickLooks((current) => ({ ...current, [key]: { ...current[key]!, data, loading: false, error: null } }));
      })
      .catch((failure: unknown) => {
        const message = failure instanceof Error ? failure.message : String(failure);
        setQuickLooks((current) => ({ ...current, [key]: { ...current[key]!, data: null, loading: false, error: message } }));
      });
  }, [overview]);

  const document = useMemo((): MockDocument | null => {
    if (overview === null) return null;
    const view: DocumentSessionView = { overview, pages, descriptors, outline: {}, rows: {}, preview: null };
    const structure = structureOf(overview, pages);
    return {
      overview,
      view,
      structure,
      ensurePage,
      pageOf: (pageId) => {
        const listed = overview.document.pages.find((page) => page.id === pageId);
        if (listed && listed.load === undefined) return listed;
        const state = pages[pageId];
        return state?.status === "loaded" ? state.page : null;
      },
      quickLook: (request) => quickLooks[quickLookKey(request)] ?? null,
      ensureQuickLook,
      project,
    };
  }, [descriptors, ensurePage, ensureQuickLook, overview, pages, project, quickLooks]);

  return { document, error };
}

/** The Quick Look states of one subject, asked for as the card needs them. */
export function useQuickLook(document: MockDocument, subject: QuickLookSubject, expanded: boolean): {
  folded: QuickLookState | null;
  all: QuickLookState | null;
} {
  const folded = useMemo((): QuickLookRequest => ({ subject, detail: "folded" }), [subject]);
  const all = useMemo((): QuickLookRequest => ({ subject, detail: "all" }), [subject]);
  const { ensureQuickLook } = document;
  useEffect(() => {
    const handle = setTimeout(() => ensureQuickLook(folded), 0);
    return () => clearTimeout(handle);
  }, [ensureQuickLook, folded]);
  useEffect(() => {
    if (!expanded) return undefined;
    const handle = setTimeout(() => ensureQuickLook(all), 0);
    return () => clearTimeout(handle);
  }, [all, ensureQuickLook, expanded]);
  return { folded: document.quickLook(folded), all: document.quickLook(all) };
}

/** Project the node's own page and, where different, the page listing its children. */
export function useNodePages(document: MockDocument, node: NodeIdentity): {
  facts: DocumentPage | null;
  children: DocumentPage | null;
  factsState: DocumentPageState | null;
  childrenState: DocumentPageState | null;
} {
  const factsId = factsPageId(node, document.overview);
  const childrenId = childrenPageId(node, document.overview);
  const { ensurePage } = document;
  useEffect(() => {
    const descriptor = node.kind === "target" ? undefined : parquetPageDescriptor(node);
    ensurePage(factsId, descriptor);
    if (childrenId !== null) ensurePage(childrenId, descriptor);
  }, [childrenId, ensurePage, factsId, node]);
  return {
    facts: document.pageOf(factsId),
    children: childrenId === null ? null : document.pageOf(childrenId),
    factsState: document.view.pages[factsId] ?? null,
    childrenState: childrenId === null ? null : document.view.pages[childrenId] ?? null,
  };
}
