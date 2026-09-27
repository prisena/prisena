import type {
  DocumentBadgeTone,
  DocumentBlock,
  DocumentOperationRef,
  DocumentOutlineNode,
  DocumentOverview,
  DocumentPage,
  DocumentPageState,
  DocumentSessionView,
  FileRoute,
  DocumentTableColumn,
  DocumentTreeNode,
  DocumentValue,
  DocumentValueKind,
  InspectionDocument,
  SourceAccess,
  TargetKind,
  WorkerPresentationBinding,
} from "../../types";

/**
 * The frontend's strict decoder of Inspection Documents (ADR-0155 P5).
 *
 * The Rust model in `crates/prisena-model/src/document.rs` is authoritative;
 * this module mirrors its closed shapes and every bound, so a payload the
 * Worker would have refused is refused here too, before the Workbench keeps
 * it. Nothing here renders or reads a Session.
 */

export const INSPECTION_DOCUMENT_SCHEMA = "prisena-inspection-document-v1";
export const OPEN_DOCUMENT_SCHEMA = "prisena-open-document-v1";
export const DOCUMENT_PAGE_SCHEMA = "prisena-document-page-v1";

/** The model's bounds, byte counts in UTF-8 as the Worker measures them. */
export const DOCUMENT_BOUNDS = Object.freeze({
  pages: 256,
  pageBlocks: 64,
  tableRows: 4_096,
  tableColumns: 64,
  keyValueRows: 256,
  outlineNodes: 1_024,
  outlineDepth: 8,
  treeNodes: 4_096,
  treeDepth: 32,
  badges: 32,
  warnings: 64,
  breadcrumbs: 8,
  columnsHint: 4_096,
  idBytes: 128,
  labelBytes: 256,
  textBytes: 4_096,
  codeBytes: 16 * 1024,
  requestBytes: 4 * 1024,
  customPayloadBytes: 64 * 1024,
  rowsWindow: 100,
  rowsColumns: 1_024,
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

type JsonRecord = Readonly<Record<string, unknown>>;

function record(value: unknown, subject: string): JsonRecord {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${subject} is not an object`);
  return value as JsonRecord;
}

/** Exactly the declared fields; an optional one may be absent or null. */
function closed(value: unknown, subject: string, required: readonly string[],
  optional: readonly string[] = []): JsonRecord {
  const raw = record(value, subject);
  const allowed = new Set([...required, ...optional]);
  for (const key of Object.keys(raw)) {
    if (!allowed.has(key)) fail(`${subject} has the undeclared field ${key}`);
  }
  for (const key of required) {
    if (!(key in raw)) fail(`${subject} is missing ${key}`);
  }
  return raw;
}

function present(raw: JsonRecord, key: string): boolean {
  return raw[key] !== undefined && raw[key] !== null;
}

/** UTF-8 byte length, counted as the Worker counts it. */
export function utf8Length(value: string): number {
  let bytes = 0;
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && index + 1 < value.length) {
      bytes += 4;
      index += 1;
    } else bytes += 3;
  }
  return bytes;
}

/** Rust's `char::is_control`: C0, DEL and C1. */
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;
const CONTROL_EXCEPT_LINES = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/;

function label(value: unknown, subject: string): string {
  if (typeof value !== "string" || value.length === 0 || utf8Length(value) > DOCUMENT_BOUNDS.labelBytes
    || CONTROL.test(value)) fail(`${subject} is not a bounded label`);
  return value;
}

function text(value: unknown, maximum: number, subject: string): string {
  if (typeof value !== "string" || utf8Length(value) > maximum || CONTROL_EXCEPT_LINES.test(value)) {
    fail(`${subject} is not bounded text`);
  }
  return value;
}

const DOCUMENT_ID = /^[A-Za-z0-9][A-Za-z0-9._:-]*$/;

function identifier(value: unknown, subject: string): string {
  if (typeof value !== "string" || !DOCUMENT_ID.test(value) || value.length > DOCUMENT_BOUNDS.idBytes) {
    fail(`${subject} is not a document identifier`);
  }
  return value;
}

function exactInteger(value: unknown, subject: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) fail(`${subject} is not an exact count`);
  return value as number;
}

function list(value: unknown, maximum: number, subject: string): readonly unknown[] {
  if (!Array.isArray(value)) fail(`${subject} is not a list`);
  if (value.length > maximum) fail(`${subject} exceeds its bound of ${maximum}`);
  return value;
}

const FUNCTION_ID = /^[a-z][a-z0-9]{0,63}\.[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;

/** `<formatId>.<kebab-name>`, as the model's `valid_function_id`. */
export function validDocumentFunctionId(value: string): boolean {
  return value.length <= 96 && FUNCTION_ID.test(value);
}

function encodedLength(value: unknown): number {
  try {
    return utf8Length(JSON.stringify(value) ?? "");
  } catch {
    return Number.POSITIVE_INFINITY;
  }
}

function operation(value: unknown, subject: string): DocumentOperationRef {
  const raw = closed(value, subject, ["functionId", "request"]);
  if (typeof raw.functionId !== "string" || !validDocumentFunctionId(raw.functionId)) {
    fail(`${subject} names an invalid Function`);
  }
  const request = record(raw.request, `${subject} request`);
  if (encodedLength(request) > DOCUMENT_BOUNDS.requestBytes) fail(`${subject} request exceeds its bound`);
  return Object.freeze({ functionId: raw.functionId, request: Object.freeze({ ...request }) });
}

const VALUE_KINDS: readonly DocumentValueKind[] = [
  "text", "number", "bytes", "duration", "timestamp", "boolean", "path", "revision",
];

function valueKind(value: unknown, subject: string): DocumentValueKind {
  if (typeof value !== "string" || !VALUE_KINDS.includes(value as DocumentValueKind)) {
    fail(`${subject} names an unknown value kind`);
  }
  return value as DocumentValueKind;
}

function documentValue(value: unknown, subject: string): DocumentValue {
  const kind = record(value, subject).kind;
  switch (kind) {
    case "text":
    case "path":
    case "revision": {
      const raw = closed(value, subject, ["kind", "value"]);
      return Object.freeze({ kind, value: text(raw.value, DOCUMENT_BOUNDS.textBytes, subject) });
    }
    case "number": {
      const raw = closed(value, subject, ["kind", "value"]);
      if (typeof raw.value !== "number" || !Number.isFinite(raw.value)) fail(`${subject} is not a finite number`);
      return Object.freeze({ kind, value: raw.value });
    }
    case "bytes":
    case "duration": {
      const raw = closed(value, subject, ["kind", "value"]);
      return Object.freeze({ kind, value: exactInteger(raw.value, subject) });
    }
    case "timestamp": {
      const raw = closed(value, subject, ["kind", "value"]);
      if (typeof raw.value !== "string" || raw.value.length === 0 || utf8Length(raw.value) > 64
        || CONTROL.test(raw.value)) fail(`${subject} is not a timestamp`);
      return Object.freeze({ kind, value: raw.value });
    }
    case "boolean": {
      const raw = closed(value, subject, ["kind", "value"]);
      if (typeof raw.value !== "boolean") fail(`${subject} is not a boolean`);
      return Object.freeze({ kind, value: raw.value });
    }
    case "absent": {
      const raw = closed(value, subject, ["kind", "reason"]);
      return Object.freeze({ kind, reason: label(raw.reason, `${subject} reason`) });
    }
    default:
      return fail(`${subject} names an unknown value kind`);
  }
}

function optionalTitle(raw: JsonRecord): { readonly title?: string } {
  return present(raw, "title") ? { title: label(raw.title, "block title") } : {};
}

function columns(value: unknown, maximum: number, subject: string): readonly DocumentTableColumn[] {
  const seen = new Set<string>();
  return Object.freeze(list(value, maximum, subject).map((candidate, index) => {
    const raw = closed(candidate, `${subject} ${index}`, ["id", "label", "kind"]);
    const id = label(raw.id, "column id");
    if (seen.has(id)) fail(`${subject} repeats the column ${id}`);
    seen.add(id);
    return Object.freeze({ id, label: label(raw.label, "column label"), kind: valueKind(raw.kind, "column kind") });
  }));
}

function treeNode(value: unknown, depth: number, counter: { nodes: number }): DocumentTreeNode {
  counter.nodes += 1;
  if (counter.nodes > DOCUMENT_BOUNDS.treeNodes) fail("tree exceeds its node bound");
  if (depth > DOCUMENT_BOUNDS.treeDepth) fail("tree exceeds its depth bound");
  const raw = closed(value, "tree node", ["label"], ["value", "children"]);
  const children = present(raw, "children")
    ? list(raw.children, DOCUMENT_BOUNDS.treeNodes, "tree children").map((child) => treeNode(child, depth + 1, counter))
    : [];
  return Object.freeze({
    label: label(raw.label, "tree label"),
    ...(present(raw, "value") ? { value: documentValue(raw.value, "tree value") } : {}),
    children: Object.freeze(children),
  });
}

const BADGE_TONES: readonly DocumentBadgeTone[] = ["neutral", "info", "success", "warning", "danger"];
const CUSTOM_KIND = /^[a-z][a-zA-Z0-9.-]{0,63}$/;
const CODE_LANGUAGE = /^[a-z][a-z0-9+-]{0,31}$/;

export function decodeDocumentBlock(value: unknown): DocumentBlock {
  const type = record(value, "block").type;
  switch (type) {
    case "keyValues": {
      const raw = closed(value, "keyValues block", ["type", "rows"], ["title"]);
      return Object.freeze({
        type,
        ...optionalTitle(raw),
        rows: Object.freeze(list(raw.rows, DOCUMENT_BOUNDS.keyValueRows, "key-value rows").map((row) => {
          const entry = closed(row, "key-value row", ["label", "value"]);
          return Object.freeze({ label: label(entry.label, "key-value label"), value: documentValue(entry.value, "key-value value") });
        })),
      });
    }
    case "table": {
      const raw = closed(value, "table block", ["type", "columns", "rows"], ["title", "total", "more"]);
      const tableColumns = columns(raw.columns, DOCUMENT_BOUNDS.tableColumns, "table columns");
      if (tableColumns.length === 0) fail("table declares no columns");
      const rows = list(raw.rows, DOCUMENT_BOUNDS.tableRows, "table rows").map((row, index) => {
        const cells = list(row, DOCUMENT_BOUNDS.tableColumns, `table row ${index}`);
        if (cells.length !== tableColumns.length) fail(`table row ${index} does not match its columns`);
        return Object.freeze(cells.map((cell, column) => {
          const decoded = documentValue(cell, "table cell");
          if (decoded.kind !== "absent" && decoded.kind !== tableColumns[column]!.kind) {
            fail(`table cell kind ${decoded.kind} does not match its column`);
          }
          return decoded;
        }));
      });
      const total = present(raw, "total") ? exactInteger(raw.total, "table total") : undefined;
      if (total !== undefined && total < rows.length) fail("table total is smaller than its rows");
      return Object.freeze({
        type,
        ...optionalTitle(raw),
        columns: tableColumns,
        rows: Object.freeze(rows),
        ...(total === undefined ? {} : { total }),
        ...(present(raw, "more") ? { more: operation(raw.more, "table more") } : {}),
      });
    }
    case "tree": {
      const raw = closed(value, "tree block", ["type", "root"], ["title"]);
      return Object.freeze({ type, ...optionalTitle(raw), root: treeNode(raw.root, 1, { nodes: 0 }) });
    }
    case "code": {
      const raw = closed(value, "code block", ["type", "language", "text"], ["title"]);
      if (typeof raw.language !== "string" || !CODE_LANGUAGE.test(raw.language)) fail("code names an invalid language");
      return Object.freeze({
        type,
        ...optionalTitle(raw),
        language: raw.language,
        text: text(raw.text, DOCUMENT_BOUNDS.codeBytes, "code text"),
      });
    }
    case "badges": {
      const raw = closed(value, "badges block", ["type", "items"]);
      return Object.freeze({
        type,
        items: Object.freeze(list(raw.items, DOCUMENT_BOUNDS.badges, "badges").map((item) => {
          const badge = closed(item, "badge", ["label", "tone"]);
          if (typeof badge.tone !== "string" || !BADGE_TONES.includes(badge.tone as DocumentBadgeTone)) {
            fail("badge names an unknown tone");
          }
          return Object.freeze({ label: label(badge.label, "badge"), tone: badge.tone as DocumentBadgeTone });
        })),
      });
    }
    case "warnings": {
      const raw = closed(value, "warnings block", ["type", "items"]);
      return Object.freeze({
        type,
        items: Object.freeze(list(raw.items, DOCUMENT_BOUNDS.warnings, "warnings").map((warning) => {
          const item = text(warning, DOCUMENT_BOUNDS.textBytes, "warning");
          if (item.length === 0) fail("warning is empty");
          return item;
        })),
      });
    }
    case "rows": {
      const raw = closed(value, "rows block", ["type", "operation"], ["title", "columnsHint"]);
      return Object.freeze({
        type,
        ...optionalTitle(raw),
        operation: operation(raw.operation, "rows operation"),
        ...(present(raw, "columnsHint")
          ? { columnsHint: columns(raw.columnsHint, DOCUMENT_BOUNDS.columnsHint, "rows columns hint") }
          : {}),
      });
    }
    case "custom": {
      const raw = closed(value, "custom block", ["type", "kind", "payload"]);
      if (typeof raw.kind !== "string" || !CUSTOM_KIND.test(raw.kind)) fail("custom block names an invalid kind");
      if (encodedLength(raw.payload) > DOCUMENT_BOUNDS.customPayloadBytes) fail("custom payload exceeds its bound");
      return Object.freeze({ type, kind: raw.kind, payload: raw.payload });
    }
    default:
      return fail(`block names an unknown type ${String(type)}`);
  }
}

/** One page, whole or deferred. */
export function decodeDocumentPageValue(value: unknown): DocumentPage {
  const raw = closed(value, "page", ["id", "title", "breadcrumbs", "blocks"], ["load"]);
  const blocks = list(raw.blocks, DOCUMENT_BOUNDS.pageBlocks, "page blocks").map(decodeDocumentBlock);
  const load = present(raw, "load") ? operation(raw.load, "page load") : undefined;
  const id = identifier(raw.id, "page id");
  if (load !== undefined && blocks.length > 0) fail(`deferred page ${id} carries blocks`);
  return Object.freeze({
    id,
    title: label(raw.title, "page title"),
    breadcrumbs: Object.freeze(list(raw.breadcrumbs, DOCUMENT_BOUNDS.breadcrumbs, "breadcrumbs")
      .map((crumb) => label(crumb, "breadcrumb"))),
    blocks: Object.freeze(blocks),
    ...(load === undefined ? {} : { load }),
  });
}

function outlineNode(value: unknown, depth: number, ids: Set<string>, pages: ReadonlySet<string>): DocumentOutlineNode {
  if (ids.size + 1 > DOCUMENT_BOUNDS.outlineNodes) fail("outline exceeds its node bound");
  if (depth > DOCUMENT_BOUNDS.outlineDepth) fail("outline exceeds its depth bound");
  const raw = closed(value, "outline node", ["id", "label"], ["pageId", "count", "children"]);
  const id = identifier(raw.id, "outline id");
  if (ids.has(id)) fail(`outline repeats ${id}`);
  ids.add(id);
  const pageId = present(raw, "pageId") ? identifier(raw.pageId, "outline page") : undefined;
  if (pageId !== undefined && !pages.has(pageId)) fail(`outline names the unknown page ${pageId}`);
  const children = present(raw, "children")
    ? list(raw.children, DOCUMENT_BOUNDS.outlineNodes, "outline children")
      .map((child) => outlineNode(child, depth + 1, ids, pages))
    : [];
  return Object.freeze({
    id,
    label: label(raw.label, "outline label"),
    ...(pageId === undefined ? {} : { pageId }),
    ...(present(raw, "count") ? { count: exactInteger(raw.count, "outline count") } : {}),
    children: Object.freeze(children),
  });
}

/** Decode one whole document, refusing any bound or reference violation. */
export function decodeInspectionDocument(value: unknown): InspectionDocument {
  const raw = closed(value, "document", ["schemaVersion", "title", "outline", "pages"]);
  if (raw.schemaVersion !== INSPECTION_DOCUMENT_SCHEMA) fail("names an unsupported schema version");
  const pages = list(raw.pages, DOCUMENT_BOUNDS.pages, "pages").map(decodeDocumentPageValue);
  if (pages.length === 0) fail("has no pages");
  const pageIds = new Set<string>();
  for (const page of pages) {
    if (pageIds.has(page.id)) fail(`repeats the page ${page.id}`);
    pageIds.add(page.id);
  }
  const outlineIds = new Set<string>();
  const outline = list(raw.outline, DOCUMENT_BOUNDS.outlineNodes, "outline")
    .map((node) => outlineNode(node, 1, outlineIds, pageIds));
  return Object.freeze({
    schemaVersion: INSPECTION_DOCUMENT_SCHEMA,
    title: label(raw.title, "title"),
    outline: Object.freeze(outline),
    pages: Object.freeze(pages),
  });
}

/**
 * One deferred page projection (`prisena-document-page-v1`): whole, and the
 * page the Workbench asked for.
 */
export function decodeDocumentPage(value: unknown, expectedPageId: string): DocumentPage {
  const raw = closed(value, "page projection", ["schemaVersion", "page"]);
  if (raw.schemaVersion !== DOCUMENT_PAGE_SCHEMA) fail("page projection names an unsupported schema version");
  const page = decodeDocumentPageValue(raw.page);
  if (page.load !== undefined) fail(`projected page ${page.id} is still deferred`);
  if (page.id !== expectedPageId) fail(`projected page ${page.id} is not the requested ${expectedPageId}`);
  return page;
}

/** The trusted identity facts the Workbench adds to a published overview. */
export interface OpenDocumentIdentity {
  readonly targetKind: TargetKind;
  readonly sourceAccess?: SourceAccess;
  readonly worker?: WorkerPresentationBinding;
}

/**
 * Decode one Open result (`prisena-open-document-v1`) into the Session's
 * overview: the closed common identity plus the validated document.
 */
export function decodeOpenDocument(value: unknown, identity: OpenDocumentIdentity): DocumentOverview {
  const raw = closed(value, "Open result", ["schemaVersion", "overview", "document"]);
  if (raw.schemaVersion !== OPEN_DOCUMENT_SCHEMA) fail("Open result names an unsupported schema version");
  const overview = closed(raw.overview, "Open overview", [
    "sessionId", "sourceName", "sourcePath", "sourceRevision", "fileSize", "modifiedAt", "warnings",
  ]);
  const identityText = (key: string) => {
    const valueText = text(overview[key], DOCUMENT_BOUNDS.textBytes, `Open ${key}`);
    if (valueText.length === 0) fail(`Open ${key} is empty`);
    return valueText;
  };
  return Object.freeze({
    targetKind: identity.targetKind,
    openEvidence: "document",
    sessionId: identityText("sessionId"),
    sourceName: identityText("sourceName"),
    sourcePath: identityText("sourcePath"),
    sourceRevision: identityText("sourceRevision"),
    fileSize: exactInteger(overview.fileSize, "Open fileSize"),
    modifiedAt: identityText("modifiedAt"),
    warnings: list(overview.warnings, DOCUMENT_BOUNDS.warnings, "Open warnings")
      .map((warning) => text(warning, DOCUMENT_BOUNDS.textBytes, "Open warning")),
    document: decodeInspectionDocument(raw.document),
    ...(identity.sourceAccess ? { sourceAccess: identity.sourceAccess } : {}),
    ...(identity.worker ? { worker: identity.worker } : {}),
  });
}

/** Every `rows` block column hint of a document, in page and block order. */
export function documentColumnHints(document: InspectionDocument): readonly DocumentTableColumn[] {
  return document.pages.flatMap((page) => page.blocks.flatMap((block) => (
    block.type === "rows" ? block.columnsHint ?? [] : []
  )));
}

/** The document page a File Route addresses; the overview is the landing page. */
export function documentPageIdOfRoute(route: FileRoute, overview: DocumentOverview): string | null {
  const landing = overview.document.pages[0]?.id ?? null;
  if (route.page.page === "overview") return landing;
  if (route.page.page !== "document") return null;
  const pageId = route.page.pageId;
  return overview.document.pages.some((page) => page.id === pageId) ? pageId : null;
}

/** A deferred page as its Session projected it, or its declaration. */
export function resolvedDocumentPage(
  view: DocumentSessionView,
  pageId: string,
): { readonly declared: DocumentPage; readonly page: DocumentPage | null; readonly state: DocumentPageState | null } | null {
  const declared = view.overview.document.pages.find((page) => page.id === pageId);
  if (!declared) return null;
  const state = view.pages[pageId] ?? null;
  if (state?.status === "loaded") return { declared, page: state.page, state };
  return { declared, page: declared.load === undefined ? declared : null, state };
}

