// PROTOTYPE / THROWAWAY. The panes the variants arrange: the Quick Look
// canvas, the Inspector, the children table and the bottom File panel. All
// of them draw production block cards (`DocumentBlockBody`) and the
// production Quick Look card from the recorded document; none owns a read.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { DocumentBlockBody, documentBlockTitle } from "../../src/components/document/DocumentRenderer";
import type { DocumentPageActions } from "../../src/components/document/DocumentRenderer";
import { QuickLookCard } from "../../src/components/quicklook/QuickLookCard";
import type { QuickLookSubject } from "../../src/components/quicklook/quickLookTypes";
import { Tag } from "../../src/components/primitives/Tag";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { targetKindIcon } from "../../src/components/primitives/targetKindIcon";
import { parquetIdentityLabel, parquetQuickLookPages } from "../../src/formats/frontend/parquetQuickLook";
import { useI18n } from "../../src/i18n";
import { cx } from "../../src/shared/classNames";
import type { DocumentBlock, DocumentPage, DocumentPageDescriptor, DocumentPageState } from "../../src/types";
import { DETACHED_PAGE_POINTER } from "../../src/workbench/documentPointer";
import {
  factBlocksOf,
  metricBlockOf,
  nodeIcon,
  nodeKey,
  nodeKindLabel,
  nodeOfIdentity,
  nodeOfPageId,
  nodeTone,
  pageIdOf,
  parentOf,
  rowNode,
  sameNode,
  subjectOf,
  tableBlockOf,
  useNodePages,
  useQuickLook,
  warningsBlocksOf,
  type MockDocument,
  type NodeIdentity,
} from "./model";
import { nodeLabel, type Selection } from "./shell";

// ---------------------------------------------------------------------------
// Block cards from the recorded pages.
// ---------------------------------------------------------------------------

/** The page actions a card needs here: links select nodes, projections replay recordings. */
export function usePageActions(document: MockDocument, select: (node: NodeIdentity) => void, openPage?: (pageId: string, descriptor?: DocumentPageDescriptor) => void): DocumentPageActions {
  return useMemo((): DocumentPageActions => ({
    canRead: () => true,
    waitFor: () => null,
    openLink: (target) => {
      const pageId = target.kind === "page" ? target.pageId : target.kind === "deferredPage" ? target.page.id : null;
      if (pageId === null) return;
      const node = nodeOfPageId(pageId, document.overview);
      if (node !== null) select(node);
      else openPage?.(pageId, target.kind === "deferredPage" ? target.page : undefined);
    },
    project: (operation) => document.project(operation),
    pointer: DETACHED_PAGE_POINTER,
  }), [document, openPage, select]);
}

export function BlockCards({ document, page, blocks, actions, keyPrefix }: {
  document: MockDocument;
  page: DocumentPage;
  blocks: readonly { block: DocumentBlock; index: number }[];
  actions: DocumentPageActions;
  keyPrefix: string;
}) {
  const { t } = useI18n();
  return (
    <>
      {blocks.map(({ block, index }) => (
        <DocumentBlockBody
          key={`${keyPrefix}/${page.id}/${index}`}
          id={`${keyPrefix}-${page.id}-${index}`}
          title={documentBlockTitle(block, t)}
          pageId={page.id}
          index={index}
          block={block}
          rows={null}
          busy={false}
          actions={actions}
          renderers={{}}
          blockKey={`${keyPrefix}/${page.id}/${index}`}
          targetIcon={targetKindIcon(document.overview.targetKind)}
        />
      ))}
    </>
  );
}

/** What a page that has not arrived says, in the page's own words. */
export function PageStateNote({ state, unrecorded }: { state: DocumentPageState | null; unrecorded?: string }) {
  if (state === null || state.status === "loading") return <p className="document-state fvp-state" role="status">Projecting…</p>;
  if (state.status === "failed") {
    return (
      <p className="document-state is-failed fvp-state" role="alert">
        <span className="document-state__evidence">{unrecorded ?? state.error}</span>
      </p>
    );
  }
  return null;
}

// ---------------------------------------------------------------------------
// The canvas: the production Quick Look card, drawn as a level's map.
// ---------------------------------------------------------------------------

export function Canvas({ document, subject, subjectNode, selection, onDrill, onUp, compact = false }: {
  document: MockDocument;
  subject: QuickLookSubject;
  /** The node whose picture the canvas shows. */
  subjectNode: NodeIdentity;
  selection: Selection;
  /** Enter the selected node's own picture; absent when it has none. */
  onDrill?: (node: NodeIdentity) => void;
  onUp?: () => void;
  compact?: boolean;
}) {
  const { t, formats } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const { folded, all } = useQuickLook(document, subject, expanded);
  const drawn = (expanded ? all?.data : null) ?? folded?.data ?? null;
  const pages = useMemo(() => (drawn === null ? null : parquetQuickLookPages(drawn)), [drawn]);
  // The selected node and the hovered node each light their picture node.
  const hoverKey = useMemo(() => {
    if (pages === null) return null;
    const pointed = selection.hovered ?? selection.selected;
    return pages.nodeByPage.get(pageIdOf(pointed, document.overview)) ?? null;
  }, [document.overview, pages, selection.hovered, selection.selected]);
  const selectedHasPicture = subjectOf(selection.selected) !== null && !sameNode(selection.selected, subjectNode);
  const parent = parentOf(subjectNode);
  return (
    <div className={cx("fvp-canvas", compact && "is-compact")}>
      <div className="fvp-canvas__bar">
        <span className={cx("fvp-canvas__subject", `is-${nodeTone(subjectNode)}`)}>
          <WorkbenchIcon name={nodeIcon(subjectNode)} />
          <span className="eyebrow">{nodeKindLabel(subjectNode)}</span>
          <strong>{nodeLabel(subjectNode, document)}</strong>
        </span>
        <span className="fvp-canvas__actions">
          {parent !== null && onUp && (
            <button type="button" className="fvp-button" onClick={onUp}><WorkbenchIcon name="arrowUp" /><span>Up to {nodeLabel(parent, document)}</span></button>
          )}
          {selectedHasPicture && onDrill && (
            <button type="button" className="fvp-button is-primary" onClick={() => onDrill(selection.selected)}>
              <WorkbenchIcon name="navigate" /><span>Drill into {nodeLabel(selection.selected, document)}</span>
            </button>
          )}
        </span>
      </div>
      <div className="fvp-canvas__picture">
        <QuickLookCard
          folded={folded}
          all={all}
          expanded={expanded}
          onExpand={() => setExpanded(true)}
          hoverKey={hoverKey}
          onHover={(key) => {
            const pageId = key === null ? null : pages?.pageByNode.get(key) ?? null;
            selection.hover(pageId === null ? null : nodeOfPageId(pageId, document.overview));
          }}
          onDrill={(identity) => {
            const node = nodeOfIdentity(identity);
            if (node !== null) selection.select(node);
          }}
          canDrill={(identity) => nodeOfIdentity(identity) !== null}
          identityLabel={(identity) => parquetIdentityLabel(identity, t, formats)}
        />
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The Inspector: the selected node's fact cards, following or pinned.
// ---------------------------------------------------------------------------

export function Inspector({ document, selection, pinned, onPin, className }: {
  document: MockDocument;
  selection: Selection;
  pinned: NodeIdentity | null;
  onPin(node: NodeIdentity | null): void;
  className?: string;
}) {
  const node = pinned ?? selection.selected;
  const { facts, factsState } = useNodePages(document, node);
  const actions = usePageActions(document, selection.select);
  const blocks = factBlocksOf(facts).filter(({ block }) => {
    // The file's identity facts live in the bottom File panel in every variant.
    if (node.kind !== "target") return true;
    return block.type === "keyValues" && (block.title === "Storage" || block.title === "Encoding and indexes");
  });
  const warnings = node.kind === "target" ? [] : warningsBlocksOf(facts);
  return (
    <div className={cx("fvp-inspector", className)}>
      <header className={cx("fvp-inspector__head", `is-${nodeTone(node)}`)}>
        <span className="fvp-inspector__emblem"><WorkbenchIcon name={nodeIcon(node)} /></span>
        <span className="fvp-inspector__words">
          <span className="eyebrow">{nodeKindLabel(node)}</span>
          <strong>{nodeLabel(node, document)}</strong>
        </span>
        {pinned !== null && <Tag tone="accent">Pinned</Tag>}
        <button
          type="button"
          className={cx("fvp-icon-button", pinned !== null && "is-on")}
          aria-pressed={pinned !== null}
          title={pinned !== null ? "Unpin: follow the selection again" : "Pin: keep this node while browsing"}
          onClick={() => onPin(pinned !== null ? null : node)}
        >
          <WorkbenchIcon name={pinned !== null ? "close" : "add"} />
        </button>
      </header>
      <div className="fvp-inspector__cards">
        {facts === null
          ? <PageStateNote state={factsState} unrecorded={factsState?.status === "failed" ? "This node's page is not recorded in the Browser Mock." : undefined} />
          : <BlockCards document={document} page={facts} blocks={[...blocks, ...warnings]} actions={actions} keyPrefix={`inspector-${nodeKey(node)}`} />}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The children table of the selected node.
// ---------------------------------------------------------------------------

export function DetailTable({ document, node, selection, className, title }: {
  document: MockDocument;
  node: NodeIdentity;
  selection: Selection;
  className?: string;
  title?: ReactNode;
}) {
  const { children, childrenState } = useNodePages(document, node);
  const actions = usePageActions(document, selection.select);
  const table = tableBlockOf(children);
  // The one virtualised table names its rows by `aria-rowindex`; a pointer
  // over a row hovers the node the row's link opens, a click selects it.
  const rowAt = (target: EventTarget | null): NodeIdentity | null => {
    if (table === null || !(target instanceof Element)) return null;
    const rowElement = target.closest<HTMLElement>('[role="row"][aria-rowindex]');
    if (rowElement === null) return null;
    const index = Number(rowElement.getAttribute("aria-rowindex")) - 2;
    const row = table.block.rows[index];
    return row === undefined ? null : rowNode(table.block, row, document.overview);
  };
  const selectedKey = nodeKey(selection.selected);
  const hoveredKey = selection.hovered === null ? null : nodeKey(selection.hovered);
  return (
    <div
      className={cx("fvp-detail", className)}
      data-selected={selectedKey}
      data-hovered={hoveredKey ?? undefined}
      onPointerOver={(event) => { const hit = rowAt(event.target); if (hit !== null) selection.hover(hit); }}
      onPointerLeave={() => selection.hover(null)}
      onClick={(event) => {
        if ((event.target as Element).closest("a, button")) return;
        const hit = rowAt(event.target);
        if (hit !== null) selection.select(hit);
      }}
    >
      {title}
      {node.kind === "parquetPage" && <p className="document-state fvp-state">A physical Page lists no children. Its stored bytes are in the Bytes tab below.</p>}
      {node.kind !== "parquetPage" && children === null && <PageStateNote state={childrenState} unrecorded={childrenState?.status === "failed" ? "This node's listing is not recorded in the Browser Mock." : undefined} />}
      {children !== null && table !== null && (
        <RowMarks document={document} table={table.block} selection={selection}>
          <BlockCards document={document} page={children} blocks={[table]} actions={actions} keyPrefix={`detail-${nodeKey(node)}`} />
        </RowMarks>
      )}
    </div>
  );
}

/** Marks the table's selected and hovered rows through their `aria-rowindex`. */
function RowMarks({ document, table, selection, children }: {
  document: MockDocument;
  table: Extract<DocumentBlock, { type: "table" }>;
  selection: Selection;
  children: ReactNode;
}) {
  const marks = useMemo(() => {
    const selected: number[] = [];
    const hovered: number[] = [];
    table.rows.forEach((row, index) => {
      const node = rowNode(table, row, document.overview);
      if (node === null) return;
      if (sameNode(node, selection.selected)) selected.push(index + 2);
      if (sameNode(node, selection.hovered)) hovered.push(index + 2);
    });
    return { selected, hovered };
  }, [document.overview, selection.hovered, selection.selected, table]);
  const css = [
    ...marks.selected.map((index) => `.fvp-detail [role="row"][aria-rowindex="${index}"] { box-shadow: inset 2px 0 0 var(--accent); background: var(--list-inactive-selection-bg); }`),
    ...marks.hovered.map((index) => `.fvp-detail [role="row"][aria-rowindex="${index}"] { background: var(--list-hover-bg); }`),
  ].join("\n");
  return (
    <>
      <style>{css}</style>
      {children}
    </>
  );
}

// ---------------------------------------------------------------------------
// The bottom File panel and its sibling tabs.
// ---------------------------------------------------------------------------

export function FileInfo({ document, selection }: { document: MockDocument; selection: Selection }) {
  const overview = document.overview;
  const landing = document.pageOf(pageIdOf({ kind: "target" }, overview));
  const actions = usePageActions(document, selection.select);
  if (landing === null) return <PageStateNote state={null} />;
  const strip = metricBlockOf(landing);
  const facts = factBlocksOf(landing).filter(({ block }) => block.type === "keyValues" && (block.title === "Source" || block.title === "Format" || block.title === "Open account"));
  const warnings = warningsBlocksOf(landing);
  return (
    <div className="fvp-file-panel">
      <header className="fvp-file-panel__identity is-file">
        <span className="fvp-inspector__emblem"><WorkbenchIcon name="parquet" /></span>
        <span className="eyebrow">File</span>
        <strong>{overview.sourceName}</strong>
        <code className="fvp-file-panel__path" title={overview.sourcePath}>{overview.sourcePath}</code>
        <code className="fvp-file-panel__revision">{overview.sourceRevision}</code>
        <Tag tone="positive">Ready</Tag>
      </header>
      <div className="fvp-file-panel__groups">
        {strip !== null && <div className="fvp-file-panel__strip"><BlockCards document={document} page={landing} blocks={[strip]} actions={actions} keyPrefix="file-strip" /></div>}
        <BlockCards document={document} page={landing} blocks={[...facts, ...warnings]} actions={actions} keyPrefix="file-facts" />
      </div>
    </div>
  );
}

/** The Introspect page a physical Page links to, from its "Page detail" facts. */
function introspectOf(page: DocumentPage | null): DocumentPageDescriptor | null {
  if (page === null) return null;
  for (const block of page.blocks) {
    if (block.type !== "keyValues") continue;
    for (const row of block.rows) {
      if (row.value.kind !== "link" || row.value.target.kind !== "deferredPage") continue;
      if (row.value.target.page.load.functionId === "parquet.page-introspect") return row.value.target.page;
    }
  }
  return null;
}

/** The selected physical Page's stored bytes, as its Introspect page states them. */
export function BytesPane({ document, selection }: { document: MockDocument; selection: Selection }) {
  const node = selection.selected;
  const { facts } = useNodePages(document, node);
  const descriptor = node.kind === "parquetPage" ? introspectOf(facts) : null;
  const { ensurePage } = document;
  useEffect(() => { if (descriptor !== null) ensurePage(descriptor.id, descriptor); }, [descriptor, ensurePage]);
  const actions = usePageActions(document, selection.select);
  if (node.kind !== "parquetPage") {
    return <p className="document-state fvp-state">Select a physical Page to read its stored bytes. Row Groups and Column Chunks have no byte sample of their own.</p>;
  }
  if (descriptor === null) return <PageStateNote state={document.view.pages[pageIdOf(node, document.overview)] ?? null} />;
  const detail = document.pageOf(descriptor.id);
  if (detail === null) return <PageStateNote state={document.view.pages[descriptor.id] ?? null} unrecorded="This Page's Introspect is not recorded in the Browser Mock." />;
  const blocks = detail.blocks.flatMap((block, index) => (block.type === "bytes" || block.type === "table" ? [{ block, index }] : []));
  return (
    <div className="fvp-bytes">
      <BlockCards document={document} page={detail} blocks={blocks} actions={actions} keyPrefix={`bytes-${nodeKey(node)}`} />
    </div>
  );
}

export function PlaceholderPane({ title, words }: { title: string; words: string }) {
  return (
    <div className="fvp-placeholder">
      <strong>{title}</strong>
      <p>{words}</p>
    </div>
  );
}
