import { useMemo, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type {
  DocumentBlock,
  DocumentPage,
  DocumentPageState,
  DocumentRowsState,
  DocumentSessionView,
  DocumentTreeNode,
  DocumentValue,
} from "../../types";
import { documentRowsKey } from "../../formats/frontend/documentEvidenceContract";
import { AccountCard } from "../primitives/AccountCard";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import { Spinner } from "../primitives/Spinner";
import { TargetHeader } from "../primitives/TargetHeader";
import type { AccountCoverage } from "../primitives/accountEvidence";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { AccountCollection } from "../table/AccountCollection";
import { ArrowGrid } from "../table/ArrowGrid";
import { Pager } from "../table/Pager";
import type { VirtualColumn } from "../table/VirtualTable";
import { documentBlockRenderer } from "./documentBlockRegistry";
import { documentEvidenceValue, documentValueSortKey, documentValueText } from "./documentValues";

/**
 * The one renderer of Inspection Document pages (ADR-0155 P5).
 *
 * A page is an Account Grid page: the landing page opens with the target's
 * identity bar, every other page with its own subject bar, and each block is
 * one account card. Key-value blocks are the grid's facts, tables and tree
 * nodes its collections, `rows` blocks read Arrow windows into the one Arrow
 * grid on an explicit action, and a `custom` block draws only through a
 * renderer a frontend module registered for its kind. Loading, failure and
 * absence always say which of the three they are.
 */
export interface DocumentPageActions {
  /** Project a deferred page again, or its table's `more`. Absent when the Session cannot read. */
  readonly loadPage?: (blockIndex?: number) => void;
  /** Read one `rows` window. Absent when the Session cannot read. */
  readonly loadRows?: (blockIndex: number, offset: number) => void;
}

export function DocumentRenderer({
  view,
  declared,
  page,
  state,
  landing,
  actions,
}: {
  view: DocumentSessionView;
  /** The page as the document declares it. */
  declared: DocumentPage;
  /** The page to draw: the declared page, or its projection once loaded. */
  page: DocumentPage | null;
  /** The projection state of a deferred page. */
  state: DocumentPageState | null;
  landing: boolean;
  actions: DocumentPageActions;
}) {
  const { t } = useI18n();
  const overview = view.overview;
  const identity = landing
    ? <TargetHeader overview={overview} />
    : (
      <AccountSubjectBar
        icon="page"
        tone="page"
        kind={t("document.pageKind")}
        name={declared.title}
        address={declared.breadcrumbs.join(" / ") || undefined}
      />
    );
  return (
    <AccountGridPage className="document-page" identity={identity}>
      {page === null
        ? <DeferredPageCard declared={declared} state={state} actions={actions} />
        : page.blocks.length === 0
          ? (
            <AccountCard
              id="document-empty"
              icon="page"
              tone="page"
              title={page.title}
              bodyKind="none"
              coverage={{ kind: "notApplicable", reason: t("document.pageEmpty") }}
            />
          )
          : page.blocks.map((block, index) => (
            <DocumentBlockCard
              key={`${page.id}/${index}`}
              pageId={page.id}
              index={index}
              block={block}
              rows={view.rows[documentRowsKey(page.id, index)] ?? null}
              actions={actions}
              targetIcon={targetKindIcon(overview.targetKind)}
            />
          ))}
    </AccountGridPage>
  );
}

function DeferredPageCard({ declared, state, actions }: {
  declared: DocumentPage;
  state: DocumentPageState | null;
  actions: DocumentPageActions;
}) {
  const { t } = useI18n();
  if (state?.status === "failed") {
    return (
      <AccountCard
        id="document-deferred"
        icon="error"
        tone="page"
        title={declared.title}
        bodyKind="facts"
        coverage={{ kind: "unavailable", reason: t("document.pageFailed") }}
        wide
      >
        <div className="document-state is-failed" role="alert">
          <p className="document-state__evidence">{state.error}</p>
          {actions.loadPage && (
            <button type="button" className="document-action" onClick={() => actions.loadPage?.()}>
              {t("document.retry")}
            </button>
          )}
        </div>
      </AccountCard>
    );
  }
  return (
    <AccountCard
      id="document-deferred"
      icon="page"
      tone="page"
      title={declared.title}
      bodyKind="facts"
      coverage={{ kind: "pending" }}
      wide
    >
      <div className="document-state" role="status" aria-busy="true">
        <Spinner /> <span>{t("document.pageLoading")}</span>
      </div>
    </AccountCard>
  );
}

function blockTitle(block: DocumentBlock, t: ReturnType<typeof useI18n>["t"]): string {
  switch (block.type) {
    case "keyValues": return block.title ?? t("document.blockFacts");
    case "table": return block.title ?? t("document.blockTable");
    case "tree": return block.title ?? t("document.blockTree");
    case "code": return block.title ?? t("document.blockCode");
    case "badges": return t("document.blockBadges");
    case "warnings": return t("document.blockWarnings");
    case "rows": return block.title ?? t("document.blockRows");
    case "custom": return t("document.blockCustom");
  }
}

export function DocumentBlockCard({
  pageId,
  index,
  block,
  rows,
  actions,
  targetIcon,
}: {
  pageId: string;
  index: number;
  block: DocumentBlock;
  rows: DocumentRowsState | null;
  actions: DocumentPageActions;
  targetIcon: ReturnType<typeof targetKindIcon>;
}) {
  const { t, formats } = useI18n();
  const id = `document-${pageId}-${index}`;
  const title = blockTitle(block, t);
  switch (block.type) {
    case "keyValues":
      return (
        <AccountCard id={id} icon="evidence" tone="file" title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.rows.length }} provenance="decoderNative">
          <AccountFacts
            label={title}
            rows={block.rows.map((row) => ({ term: row.label, value: documentEvidenceValue(row.value, t, formats) }))}
          />
        </AccountCard>
      );
    case "badges":
      return (
        <AccountCard id={id} icon="evidence" tone="file" title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.items.length }} provenance="decoderNative">
          <ul className="document-badges" aria-label={title}>
            {block.items.map((item, badge) => (
              <li key={`${badge}:${item.label}`} className={`document-badge is-${item.tone}`}>{item.label}</li>
            ))}
          </ul>
        </AccountCard>
      );
    case "warnings":
      return (
        <AccountCard id={id} icon="error" tone="file" title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.items.length }} provenance="decoderNative">
          <ul className="document-warnings" role="list" aria-label={title}>
            {block.items.map((warning, item) => <li key={item}>{warning}</li>)}
          </ul>
        </AccountCard>
      );
    case "code":
      return (
        <AccountCard id={id} icon="evidence" tone="data" title={title} bodyKind="raw"
          coverage={{ kind: "complete", retained: 1 }} provenance="decoderNative">
          <pre className="document-code" data-language={block.language} tabIndex={0} aria-label={title}>
            <code>{block.text}</code>
          </pre>
        </AccountCard>
      );
    case "tree":
      return (
        <AccountCard id={id} icon="schema" tone="schema" title={title} bodyKind="fields"
          coverage={{ kind: "complete", retained: countTree(block.root) }} provenance="decoderNative">
          <ul className="document-tree" role="tree" aria-label={title}>
            <DocumentTreeItem node={block.root} depth={1} />
          </ul>
        </AccountCard>
      );
    case "table":
      return <DocumentTableCard id={id} title={title} block={block} index={index} actions={actions} />;
    case "rows":
      return <DocumentRowsCard id={id} title={title} block={block} index={index} rows={rows}
        actions={actions} targetIcon={targetIcon} />;
    case "custom": {
      const render = documentBlockRenderer(block.kind);
      return (
        <AccountCard id={id} icon="evidence" tone="data" title={title} bodyKind={render ? "fields" : "none"}
          coverage={render
            ? { kind: "complete", retained: 1 }
            : { kind: "notImplemented", reason: t("document.customUnknown", { kind: block.kind }) }}
          provenance="decoderNative">
          {render ? render({ payload: block.payload, blockKey: `${pageId}/${index}` }) : undefined}
        </AccountCard>
      );
    }
  }
}

function countTree(node: DocumentTreeNode): number {
  return 1 + node.children.reduce((sum, child) => sum + countTree(child), 0);
}

function DocumentTreeItem({ node, depth }: { node: DocumentTreeNode; depth: number }) {
  const { t, formats } = useI18n();
  const value = node.value;
  return (
    <li role="treeitem" aria-level={depth} aria-expanded={node.children.length > 0 ? true : undefined}
      aria-selected={false} className="document-tree__item">
      <span className="document-tree__label">{node.label}</span>
      {value && <span className="document-tree__value">{documentValueText(value, t, formats)}</span>}
      {node.children.length > 0 && (
        <ul role="group">
          {node.children.map((child, index) => (
            <DocumentTreeItem key={`${index}:${child.label}`} node={child} depth={depth + 1} />
          ))}
        </ul>
      )}
    </li>
  );
}

type TableBlock = Extract<DocumentBlock, { type: "table" }>;
type IndexedRow = { readonly index: number; readonly cells: readonly DocumentValue[] };

function DocumentTableCard({ id, title, block, index, actions }: {
  id: string;
  title: string;
  block: TableBlock;
  index: number;
  actions: DocumentPageActions;
}) {
  const { t, formats } = useI18n();
  const total = block.total ?? block.rows.length;
  const items = useMemo(
    () => block.rows.map((cells, row): IndexedRow => ({ index: row, cells })),
    [block.rows],
  );
  const columns = useMemo((): VirtualColumn<IndexedRow>[] => block.columns.map((column, position) => ({
    key: `${position}:${column.id}`,
    label: column.label,
    width: position === 0 ? "200px" : "160px",
    minWidth: 72,
    maxWidth: 480,
    grow: position === block.columns.length - 1 ? 1 : undefined,
    align: column.kind === "number" || column.kind === "bytes" || column.kind === "duration" ? "end" : undefined,
    sortValue: (row) => documentValueSortKey(row.cells[position]!),
    render: (row) => <DocumentCell value={row.cells[position]!} />,
  })), [block.columns]);
  void formats;
  const coverage: AccountCoverage = total > block.rows.length
    ? { kind: "complete", retained: block.rows.length, of: total }
    : { kind: "complete", retained: block.rows.length };
  const more = block.more && actions.loadPage
    ? (
      <button type="button" className="document-action" onClick={() => actions.loadPage?.(index)}>
        {t("document.tableMore")}
      </button>
    )
    : undefined;
  return (
    <AccountCard id={id} icon="schema" tone="schema" title={title} bodyKind="collection"
      coverage={coverage} provenance="decoderNative" actions={more} wide>
      {block.rows.length > 0 ? (
        <AccountCollection
          ariaLabel={title}
          page={{ offset: 0, limit: block.rows.length, total: block.rows.length, items }}
          columns={columns}
          rowKey={(row) => row.index}
          emptyLabel={t("document.tableEmpty")}
        />
      ) : <p className="document-state" role="status">{t("document.tableEmpty")}</p>}
    </AccountCard>
  );
}

function DocumentCell({ value }: { value: DocumentValue }) {
  const { t, formats } = useI18n();
  const text = documentValueText(value, t, formats);
  if (value.kind === "absent") return <span className="document-cell is-absent">{text}</span>;
  if (value.kind === "path" || value.kind === "revision") return <code className="document-cell" title={text}>{text}</code>;
  return <span className={`document-cell is-${value.kind}`} title={text}>{text}</span>;
}

type RowsBlock = Extract<DocumentBlock, { type: "rows" }>;

function DocumentRowsCard({ id, title, block, index, rows, actions, targetIcon }: {
  id: string;
  title: string;
  block: RowsBlock;
  index: number;
  rows: DocumentRowsState | null;
  actions: DocumentPageActions;
  targetIcon: ReturnType<typeof targetKindIcon>;
}) {
  const { t, formats } = useI18n();
  const data = rows?.data ?? null;
  const read = actions.loadRows;
  const load = (offset: number) => read?.(index, offset);
  const hint = block.columnsHint ?? [];
  let coverage: AccountCoverage;
  let body: ReactNode;
  if (data !== null) {
    const shown = data.table.numRows;
    const total = data.total ?? data.offset + shown;
    coverage = shown === 0 && total === 0
      ? { kind: "complete", retained: 0 }
      : { kind: "window", offset: data.offset, limit: data.limit, total };
    body = (
      <div className="document-rows" aria-busy={rows?.loading ? true : undefined}>
        <ArrowGrid
          ariaLabel={title}
          table={data.table}
          columns={data.columns}
          cellCharacterLimit={data.cellCharacterLimit}
          rowKey={(row) => data.offset + row}
          height={Math.min(Math.max(shown, 3), 12) * 32 + 34}
          emptyLabel={t("document.rowsEmpty")}
          windowControls={read && (
            <Pager
              offset={data.offset}
              limit={data.limit}
              total={total}
              totalIsExact={data.total !== null}
              itemCount={shown}
              disabled={rows?.loading === true}
              subject={t("document.rowsSubject")}
              onPageChange={load}
            />
          )}
        />
        {rows?.error && <p className="document-state is-failed" role="alert">{rows.error}</p>}
        <DocumentRowsNotes window={data} />
      </div>
    );
  } else if (rows?.loading) {
    coverage = { kind: "pending" };
    body = (
      <div className="document-state" role="status" aria-busy="true">
        <Spinner /> <span>{t("document.rowsLoading")}</span>
      </div>
    );
  } else {
    coverage = rows?.error
      ? { kind: "unavailable", reason: t("document.rowsFailed") }
      : { kind: "onDemand", reason: t("document.rowsOnDemand") };
    body = (
      <div className={rows?.error ? "document-state is-failed" : "document-state"}
        role={rows?.error ? "alert" : "status"}>
        {rows?.error && <p className="document-state__evidence">{rows.error}</p>}
        <p>
          {hint.length > 0
            ? t("document.rowsHint", { count: formats.number(hint.length) })
            : t("document.rowsNotRead")}
        </p>
        {hint.length > 0 && (
          <ul className="document-rows__hint" aria-label={t("document.rowsHintAria")}>
            {hint.slice(0, 24).map((column) => <li key={column.id}>{column.label}</li>)}
            {hint.length > 24 && <li>{t("document.rowsHintMore", { count: formats.number(hint.length - 24) })}</li>}
          </ul>
        )}
        {read && (
          <button type="button" className="document-action" onClick={() => load(0)}>
            {rows?.error ? t("document.retry") : t("document.rowsRead")}
          </button>
        )}
      </div>
    );
  }
  return (
    <AccountCard id={id} icon={targetIcon} tone="data" title={title} bodyKind="collection"
      coverage={coverage} provenance="observedRead" wide>
      {body}
    </AccountCard>
  );
}

function DocumentRowsNotes({ window }: { window: NonNullable<DocumentRowsState["data"]> }) {
  const { t, formats } = useI18n();
  const notes = [
    ...(window.capturedColumns < window.totalColumns
      ? [t("document.rowsColumnsCut", {
          captured: formats.number(window.capturedColumns),
          total: formats.number(window.totalColumns),
        })]
      : []),
    ...(window.byteLimited ? [t("document.rowsByteLimited")] : []),
    ...(window.truncatedCells > 0
      ? [t("document.rowsCellsCut", {
          count: formats.number(window.truncatedCells),
          limit: formats.number(window.cellCharacterLimit),
        })]
      : []),
    ...(window.evidenceOrigin === "browserMock" ? [t("document.rowsBrowserMock")] : []),
    ...window.warnings,
  ];
  if (notes.length === 0) return null;
  return (
    <ul className="document-rows__notes">
      {notes.map((note, index) => <li key={index}>{note}</li>)}
    </ul>
  );
}
