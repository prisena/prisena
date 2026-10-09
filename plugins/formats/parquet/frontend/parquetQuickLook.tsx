import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import type { Formatters } from "../../../../src/format";
import { useI18n } from "../../../../src/i18n";
import type { DocumentBlockRenderInput } from "../../../../src/components/document/documentBlockRenderer";
import { QuickLookCard } from "./quicklook/QuickLookCard";
import { layoutRegionKey, regionIdentity } from "./quicklook/quickLookFileLayout";
import {
  decodeQuickLookSeed,
  decodeQuickLookAccount,
  quickLookKey,
} from "./quicklook/quickLookDecode";
import {
  cellKey,
  columnNodeKey,
  rowNodeKey,
  type QuickLookTranslate,
} from "./quicklook/quickLookModel";
import type {
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookRequest,
  QuickLookState,
  QuickLookSubject,
} from "./quicklook/quickLookTypes";
import { errorMessage } from "../../../../src/shared/errors";
import type { DocumentPageDescriptor } from "../../../../src/types";

/**
 * The Parquet plugin's Quick Look block (ADR-0087 on ADR-0155 decision 5).
 *
 * The document names only the subject a page draws; this renderer asks the
 * plugin's `parquet.quick-look` retained projection for the account through
 * the Session's scoped runtime (zero source I/O), and keeps everything the
 * reader does with the picture as its own React state: whether the full layer
 * was asked for and the one hovered node. The choices above the picture are
 * the reader's own and outlive the Tab: they live in the block's memory. A drill opens the node's page as
 * the document's own links do; a rested node points the Tab at its page, which
 * the Outline rings, and the Outline's pointer lights its node here.
 */

/** The window the Worker's listings ask for; a drilled page starts there too. */
const WINDOW_ROWS = 100;

/** 64-bit FNV-1a over UTF-8, as the Worker keys a schema field's page. */
export function schemaFieldPageId(path: string): string {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(path)) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return `schema-field:${hash.toString(16).padStart(16, "0")}`;
}

/**
 * The page one picture node opens, addressed exactly as the Worker's own
 * links address it (`../native/src/document.rs`), so a page opened from the picture
 * and from a table is one page of the Session. It names the same level icons
 * as the Worker's descriptors, on the page and on every crumb, so the page
 * and its trail draw their levels before the page is projected, and the
 * same kinds as their subject bar's eyebrow; the projection then states the
 * Worker's own title and crumbs.
 */
export function parquetPageDescriptor(identity: QuickLookIdentity): DocumentPageDescriptor {
  const operation = (functionId: string, request: Record<string, unknown>) => Object.freeze({
    functionId, request: Object.freeze(request),
  });
  const crumb = (label: string, icon: string) => Object.freeze({ label, icon });
  const rowGroupTrail = (rowGroup: number) => [
    crumb("Row Groups", "rowGroup"), crumb(`Row Group #${rowGroup}`, "rowGroup"),
  ];
  switch (identity.kind) {
    case "parquetRowGroup":
      return Object.freeze({
        id: `row-group:${identity.rowGroup}`,
        title: `Row Group #${identity.rowGroup}`,
        icon: "rowGroup",
        kind: "Row group",
        breadcrumbs: Object.freeze(rowGroupTrail(identity.rowGroup)),
        load: operation("parquet.column-chunks", { rowGroup: identity.rowGroup, offset: 0, limit: WINDOW_ROWS }),
      });
    case "parquetColumnChunk":
      return Object.freeze({
        id: `column-chunk:${identity.rowGroup}:${identity.column}`,
        title: `Column Chunk #${identity.column}`,
        icon: "columnChunk",
        kind: "Column chunk",
        breadcrumbs: Object.freeze([
          ...rowGroupTrail(identity.rowGroup), crumb(`Column Chunk #${identity.column}`, "columnChunk"),
        ]),
        load: operation("parquet.pages", {
          rowGroup: identity.rowGroup, column: identity.column, offset: 0, limit: WINDOW_ROWS,
        }),
      });
    case "parquetPage":
      return Object.freeze({
        id: `page:${identity.rowGroup}:${identity.column}:${identity.page}`,
        title: `Page #${identity.page}`,
        icon: "page",
        kind: "Physical Page",
        breadcrumbs: Object.freeze([
          ...rowGroupTrail(identity.rowGroup),
          crumb(`Column Chunk #${identity.column}`, "columnChunk"),
          crumb(`Page #${identity.page}`, "page"),
        ]),
        load: operation("parquet.pages", { rowGroup: identity.rowGroup, column: identity.column, page: identity.page }),
      });
    case "parquetColumn": {
      const segments = identity.fieldId.split(".");
      return Object.freeze({
        id: schemaFieldPageId(identity.fieldId),
        title: segments[segments.length - 1] || identity.fieldId,
        icon: "schema",
        kind: "Schema field",
        breadcrumbs: Object.freeze(["Schema", ...segments].slice(0, 8).map((label) => crumb(label, "schema"))),
        load: operation("parquet.schema", { fieldPath: identity.fieldId }),
      });
    }
  }
}

/**
 * Which page each node of one drawn account opens, by page id, and the node
 * that stands for each page (the first that opens it: a head before its
 * cells). Both ends of the Tab's one pointer: the picture points at the page
 * its rested node opens, and lights the node for the page the Outline points
 * at, so a pointer in either surface lights one page in both.
 */
export function parquetQuickLookPages(account: QuickLookAccount): {
  readonly pageByNode: ReadonlyMap<string, string>;
  readonly nodeByPage: ReadonlyMap<string, string>;
} {
  const pageByNode = new Map<string, string>();
  const nodeByPage = new Map<string, string>();
  const add = (key: string, identity: QuickLookIdentity | null) => {
    if (identity === null) return;
    const page = parquetPageDescriptor(identity).id;
    pageByNode.set(key, page);
    if (!nodeByPage.has(page)) nodeByPage.set(page, key);
  };
  for (const row of account.rows) add(rowNodeKey(row), row.identity);
  for (const column of account.columns) add(columnNodeKey(column), column.identity);
  for (const cell of account.cells) {
    const row = account.rows[cell.row];
    const column = account.columns[cell.column];
    if (row !== undefined && column !== undefined) add(cellKey(row, column), cell.identity);
  }
  // A Row Group's pages and bloom filters in the file's layout open that Row
  // Group's page (ADR-0156), after its row head, which stays the node the page
  // lights.
  account.layout?.regions.forEach((region, index) => add(layoutRegionKey(index), regionIdentity(region)));
  return { pageByNode, nodeByPage };
}

/** How a drill names where it goes. Never evidence: the head already prints that. */
export function parquetIdentityLabel(
  identity: QuickLookIdentity,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  switch (identity.kind) {
    case "parquetRowGroup":
      return t("quickLook.identity.rowGroup", { rowGroup: formats.number(identity.rowGroup) });
    case "parquetColumnChunk":
      return t("quickLook.identity.columnChunk", {
        rowGroup: formats.number(identity.rowGroup),
        column: formats.number(identity.column),
      });
    case "parquetPage":
      return t("quickLook.identity.page", {
        rowGroup: formats.number(identity.rowGroup),
        column: formats.number(identity.column),
        page: formats.number(identity.page),
      });
    case "parquetColumn":
      return t("quickLook.identity.column", { fieldId: identity.fieldId });
  }
}

function ParquetQuickLookBlock({ input, subject }: {
  input: DocumentBlockRenderInput;
  subject: QuickLookSubject;
}) {
  const { t, formats } = useI18n();
  const [accounts, setAccounts] = useState<Readonly<Record<string, QuickLookState>>>({});
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const [hover, setHover] = useState<string | null>(null);
  const mounted = useRef(false);
  const sequence = useRef(0);
  const held = useRef(accounts);
  held.current = accounts;
  // Set on every mount, not only the first: a remount (Strict Mode's
  // development double-invoke among them) must accept its own replies again.
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const { project, live } = input;
  const load = useCallback((request: QuickLookRequest) => {
    const key = quickLookKey(request);
    const current = held.current[key];
    if (current && (current.loading || current.data !== null)) return;
    const requestId = `quick-look-${++sequence.current}`;
    setAccounts((previous) => ({
      ...previous,
      [key]: { requestId, request, data: null, loading: true, error: null },
    }));
    const settle = (next: Pick<QuickLookState, "data" | "error">) => {
      if (!mounted.current) return;
      setAccounts((previous) => previous[key]?.requestId === requestId
        ? { ...previous, [key]: { ...previous[key]!, ...next, loading: false } }
        : previous);
    };
    project({
      functionId: "parquet.quick-look",
      request: { subject: request.subject, detail: request.detail } satisfies QuickLookRequest,
    })
      .then((value) => settle({ data: decodeQuickLookAccount(value), error: null }))
      .catch((error: unknown) => settle({ data: null, error: errorMessage(error) }));
  }, [project]);

  const folded = useMemo((): QuickLookRequest => ({ subject, detail: "folded" }), [subject]);
  const all = useMemo((): QuickLookRequest => ({ subject, detail: "all" }), [subject]);
  const foldedKey = quickLookKey(folded);
  const allKey = quickLookKey(all);
  const isExpanded = expanded.has(foldedKey);
  // The account on screen names the pages its nodes open; the Tab's pointer
  // is a page, so a node rests on the Outline's row for it and back.
  const { pointer } = input;
  const pointedPage = useSyncExternalStore(pointer.subscribe, pointer.current, pointer.current);
  const drawn = (isExpanded ? accounts[allKey]?.data : null) ?? accounts[foldedKey]?.data ?? null;
  const pages = useMemo(() => (drawn === null ? null : parquetQuickLookPages(drawn)), [drawn]);
  const pointedNode = pointedPage === null ? null : pages?.nodeByPage.get(pointedPage) ?? null;
  // A rested report arrives after the pointer left, so clearing points at
  // nothing only while the Tab still points where the picture pointed: a row
  // the reader has since moved to in the Outline keeps its page.
  const pictured = useRef<string | null>(null);
  const onHover = useCallback((key: string | null) => {
    setHover(key);
    const page = key === null ? null : pages?.pageByNode.get(key) ?? null;
    if (page !== null) pointer.point(page);
    else if (pointer.current() === pictured.current) pointer.point(null);
    pictured.current = page;
  }, [pages, pointer]);
  // Asked for one task after the commit, not during this component's own
  // effect: the Session's owner admits reads from its effects, which run after
  // a child's, so a request made synchronously on (re)mount could reach an
  // owner that has not admitted this commit yet.
  useEffect(() => {
    if (!live) return undefined;
    const handle = setTimeout(() => load(folded), 0);
    return () => clearTimeout(handle);
  }, [folded, live, load]);
  useEffect(() => {
    if (!live || !isExpanded) return undefined;
    const handle = setTimeout(() => load(all), 0);
    return () => clearTimeout(handle);
  }, [all, isExpanded, live, load]);

  return (
    <div className="quick-look-block" data-block-key={input.blockKey}>
      <QuickLookCard
        folded={accounts[foldedKey] ?? null}
        all={accounts[allKey] ?? null}
        expanded={isExpanded}
        onExpand={() => {
          setExpanded((previous) => new Set([...previous, foldedKey]));
          if (live) load(all);
        }}
        hoverKey={hover ?? pointedNode}
        onHover={onHover}
        onDrill={live ? (identity) => input.openLink(
          { kind: "deferredPage", page: parquetPageDescriptor(identity) },
          parquetIdentityLabel(identity, t, formats),
        ) : undefined}
        canDrill={() => live}
        identityLabel={(identity) => parquetIdentityLabel(identity, t, formats)}
        memory={input.memory}
      />
    </div>
  );
}

/** The `parquet.quick-look` block renderer. */
export function renderParquetQuickLook(input: DocumentBlockRenderInput): ReactNode {
  const subject = decodeQuickLookSeed(input.payload);
  if (subject === null) {
    return <ParquetQuickLookUnreadable />;
  }
  return <ParquetQuickLookBlock key={input.blockKey} input={input} subject={subject} />;
}

function ParquetQuickLookUnreadable() {
  const { t } = useI18n();
  return <p className="document-state is-failed" role="alert">{t("document.customUnreadable")}</p>;
}
